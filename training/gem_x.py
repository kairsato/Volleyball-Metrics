"""NVIDIA's GEM-X as the three ONNX files that move the players (see bodies/motion.rs).

    points  a picture of a player      -> where 77 joints are in it
    look    a picture of a player      -> what the player seems to be doing, as 1,024 numbers
    motion  a whole stretch of the two -> each joint's own turn, the hips' place, what stands still

Run through export.py, in an environment of its own (requirements-gem-x.txt). It needs a graphics
card with 8 GB, 7 GB of downloads and about ten minutes.
"""

from __future__ import annotations

import subprocess
import sys
import urllib.request
from pathlib import Path

REPO = "https://github.com/NVlabs/GEM-X.git"
COMMIT = "4aef1452e5df171deff4f293c08e643eb450981e"
WEIGHTS = "https://huggingface.co/nvidia/GEM-X/resolve/b111f2dcf3ebcf57965fd53499cb645dfa5ba25c/"
BODY = "https://huggingface.co/nvidia/SOMA-X/resolve/v0.3.3/"
JOINTS = 77
# Where the body's build is in what the motion net gives: 128 for the shape, 56 for the scales.
SHAPE, SCALES = slice(456, 584), slice(584, 640)


def fetch(url: str, into: Path, names: list[str]) -> Path:
    into.mkdir(parents=True, exist_ok=True)
    for name in names:
        if not (into / name).exists():
            print(f"fetching {name}")
            part = into / (name + ".part")
            urllib.request.urlretrieve(url + name, part)
            part.replace(into / name)
    return into


def points(weights: Path):
    import torch
    from gem.common.backbones import DinoV3Backbone, dinov3_vith16plus_config
    from gem.common.pose2d import load_native77_detector

    net = load_native77_detector(str(weights / "vitpose.pth"), release_id="native77", device="cpu", batch_size=1).model
    # The released attention rounds its positions to bfloat16, which ONNX devices don't have. The
    # same weights go in the plain one.
    config = dinov3_vith16plus_config()
    config.layer_norm_eps, config.pos_embed_rescale, config._attn_implementation = 1e-6, None, "eager"
    plain = DinoV3Backbone(config=config)
    state = net.backbone.state_dict()
    periods = state.pop("encoder.rope_embeddings.periods")
    state["encoder.rope_embeddings.inv_freq"] = periods.float().reciprocal()
    plain.load_state_dict(state, strict=True)
    net.backbone = plain

    class Points(torch.nn.Module):
        def __init__(self):
            super().__init__()
            self.net = net.half()

        def forward(self, picture):
            return self.net(picture.half()).float()

    return Points().eval().cuda(), (torch.randn(2, 3, 256, 192).cuda(),), ["picture"], ["maps"]


def look(weights: Path):
    import torch
    from gem.pose.api import body_config, load_pose_checkpoint

    net = load_pose_checkpoint(str(weights / "body_s240000.ckpt"), body_config(), device="cpu").eval()
    net.backbone.encoder.config._attn_implementation = "eager"

    class Half(torch.nn.Module):
        def __init__(self, net):
            super().__init__()
            self.net = net.half()

        def forward(self, x):
            return self.net(x.half()).float()

    net.backbone = Half(net.backbone)

    class Look(torch.nn.Module):
        def __init__(self):
            super().__init__()
            self.net = net

        def forward(self, picture, box, camera):
            return self.net({"img": picture, "bbx_xys": box, "K_fullimg": camera, "img_size": camera[:, :2, 2] * 2}).token

    camera = torch.tensor([[1500.0, 0, 960], [0, 1500, 540], [0, 0, 1]]).expand(2, 3, 3).clone()
    example = (torch.randn(2, 3, 256, 256), torch.tensor([[900.0, 500, 300]] * 2), camera)
    return Look().eval().cuda(), tuple(x.cuda() for x in example), ["picture", "box", "camera"], ["token"]


def build_of(body: Path, stats, people: int = 1200):
    """Where the joints are about the hips, arms straight out, as a linear step from the body's
    build. Fitted to SOMA-X over a thousand made-up people; prints how far off it is for the rest."""
    import numpy as np
    import torch
    from gem.common.soma.body import SomaFixedGs1BodyAdapter, SomaRuntimeConfig

    soma = SomaFixedGs1BodyAdapter(SomaRuntimeConfig(data_root=str(body), lod="xlo", device="cpu"))
    mean = stats[next(k for k in stats.files if "mean" in k)]
    spread = np.maximum(stats[next(k for k in stats.files if "std" in k)], 0.01)
    random = np.random.default_rng(1)
    shape = mean[SHAPE] + spread[SHAPE] * random.standard_normal((people, 128))
    scales = mean[SCALES] + spread[SCALES] * random.standard_normal((people, 56))
    joints = []
    for who, scale in zip(shape, scales):
        scale = torch.tensor(np.exp(scale), dtype=torch.float32)[None, None]
        out = soma(
            global_orient=torch.zeros(1, 1, 3),
            body_pose=torch.zeros(1, 1, (JOINTS - 1) * 3),
            identity_coeffs=torch.tensor(who, dtype=torch.float32)[None, None],
            scale_params=torch.cat([torch.ones(1, 1, 1), scale], -1),
            return_joints_only=True,
        )
        joints.append(out["joints"][0, 0].double().numpy())
    joints = np.array(joints)
    joints -= joints[:, :1]
    given = np.c_[shape, scales, np.ones(people)]
    learn = people * 5 // 6
    fit = np.linalg.lstsq(given[:learn], joints[:learn].reshape(learn, -1), rcond=None)[0]
    off = np.linalg.norm((given[learn:] @ fit).reshape(-1, JOINTS, 3) - joints[learn:], axis=-1) * 1000
    print("body's build off by mm: median %.2f, 95th %.2f, most %.2f" % tuple(np.percentile(off, [50, 95, 100])))
    return torch.from_numpy(fit.astype(np.float32))


def motion(weights: Path, body: Path):
    import numpy as np
    import torch
    from gem.common.camera import compute_bbox_info_bedlam, compute_transl_full_cam
    from gem.common.geometry.rotations import rotation_6d_to_matrix
    from gem.inference.motion import load_predictor
    from gem.motion.frontend.observation import encode_observations, normalize_keypoints
    from gem.motion.network import rotary
    from omegaconf import OmegaConf

    def rotate(self, x, positions=None):
        """The same turning of pairs, in steps ONNX keeps free of the stretch's length."""
        angle = positions[:, None, :, None] * self.inv_freq.float()
        u, v = x.unflatten(-1, (32, 2)).unbind(-1)
        return torch.stack((u * angle.cos() - v * angle.sin(), v * angle.cos() + u * angle.sin()), -1).flatten(-2)

    rotary.ROPE.rotate_queries_or_keys = rotate
    stats = weights / "motion_stats_raw.npz"
    config = OmegaConf.to_container(OmegaConf.load(weights / "body_video_native77.yaml"))["motion"]
    checkpoint = str(weights / "motion_native77_e774_s292175.ckpt")
    whole = load_predictor(checkpoint, config, stats_path=str(stats)).pipeline.pipeline.eval()
    build = build_of(body, np.load(stats))

    class Motion(torch.nn.Module):
        """One player's stretch, `L` moments long, in the picture's own pixels.

        points L,77,3 (x, y, how sure); token L,1024; box L,3 (middle and side); camera is the focal
        length and the picture's middle; time in thirtieths of a second; near L,L is 1 where one
        moment may look at another. Turns are each joint's own, from arms straight out."""

        def __init__(self):
            super().__init__()
            self.whole = whole
            self.build = torch.nn.Parameter(build)

        def forward(self, points, token, box, camera, time, near):
            outer, code = self.whole.denoiser3d, self.whole.endecoder
            net, length = outer.denoiser, points.shape[0]
            points, token, box, time = points[None], token[None], box[None], time[None]
            f, cx, cy = camera[0], camera[1], camera[2]
            none, one = torch.zeros_like(f), torch.ones_like(f)
            k = torch.stack((f, none, cx, none, f, cy, none, none, one)).reshape(1, 1, 3, 3).expand(1, length, 3, 3)
            # The camera stands still.
            still = (torch.tensor([1.0, 0, 0, 0, 1, 0]) - self.whole.cam_angvel_mean) / self.whole.cam_angvel_std
            seen = encode_observations(normalize_keypoints(points, box), outer.learned_pos_linear, outer.learned_pos_params)
            x = outer.embed_noisyobs(seen)
            x = x + net.cliffcam_embedder(compute_bbox_info_bedlam(box, k))
            x = x + net.cam_angvel_embedder(still.expand(1, length, 6)) + net.imgseq_embedder(token)
            x = x + net.embed_timestep(torch.full((1,), 999, dtype=torch.long))
            x = net.add_cond_linear(torch.cat((x, torch.zeros(1, length, 655)), -1))
            for block in net.blocks:
                x = block(x, attn_mask=near < 0.5, positions=time)
            y = (net.final_layer(x) * code.std + code.mean)[0]
            place = net.pred_cam_head(x) * net.pred_cam_std + net.pred_cam_mean
            turns = rotation_6d_to_matrix(torch.cat((y[:, 640:646], y[:, :456]), -1).reshape(length, JOINTS, 6))
            who = torch.cat((y[:, 456:640].mean(0), torch.ones(1)))
            rest = (who @ self.build).reshape(JOINTS, 3)
            return turns, rest, compute_transl_full_cam(place, box, k)[0], torch.sigmoid(net.static_conf_head(x))[0]

    length = 60
    at = torch.rand(length, JOINTS, 2) * torch.tensor([120.0, 300]) + torch.tensor([900.0, 400])
    example = (
        torch.cat((at, torch.full((length, JOINTS, 1), 0.9)), -1),
        torch.randn(length, 1024),
        torch.tensor([[960.0, 550, 330]]).repeat(length, 1),
        torch.tensor([1500.0, 960, 540]),
        torch.arange(length).float(),
        torch.ones(length, length),
    )
    return Motion().eval(), example, ["points", "token", "box", "camera", "time", "near"], ["turns", "rest", "place", "still"]


def export(source: Path, third_party: Path, models: Path) -> list[Path]:
    import onnxruntime
    import torch

    repo = third_party / "GEM-X"
    if not repo.exists():
        subprocess.run(["git", "clone", "-q", REPO, str(repo)], check=True)
        subprocess.run(["git", "-C", str(repo), "checkout", "-q", COMMIT], check=True)
    sys.path.insert(0, str(repo))
    weights = fetch(WEIGHTS, source / "gem-x", [
        "vitpose.pth", "body_s240000.ckpt", "motion_native77_e774_s292175.ckpt", "motion_stats_raw.npz"])
    config = weights / "body_video_native77.yaml"
    if not config.exists():
        config.write_bytes((repo / "docs" / "configs" / config.name).read_bytes())
    body = fetch(BODY, source / "soma-x", [
        "SOMA_neutral.npz", "SOMA_procedural_transforms.json", "SOMA_template_rig.usda", "correctives_model.pt"])

    made = []
    torch.set_grad_enabled(False)
    torch.manual_seed(0)
    for name, make in (("points", lambda: points(weights)), ("look", lambda: look(weights)), ("motion", lambda: motion(weights, body))):
        net, example, given, gives = make()
        want = net(*example)
        want = want if isinstance(want, tuple) else (want,)
        fixed = ("camera", "rest") if name == "motion" else ()
        any_length = {n: ({0: "L", 1: "L"} if n == "near" else {0: "L"}) for n in given + gives if n not in fixed}
        out = models / f"gem_x_{name}.onnx"
        torch.onnx.export(net, example, str(out), input_names=given, output_names=gives, dynamic_axes=any_length,
                          opset_version=18, dynamo=False, do_constant_folding=name == "motion")
        run = onnxruntime.InferenceSession(str(out), providers=["CPUExecutionProvider"])
        got = run.run(None, {n: x.cpu().numpy() for n, x in zip(given, example)})
        for n, a, b in zip(gives, want, got):
            a = a.cpu()
            print(f"{name} {n}: off by at most {float((a - torch.from_numpy(b)).abs().max()):.2g} of {float(a.abs().max()):.2g}")
        made.append(out)
        del net, want, run
        torch.cuda.empty_cache()
    return made
