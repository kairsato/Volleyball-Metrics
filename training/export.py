"""Converts published PyTorch weights to the ONNX files the app runs. Development only.

    training/.venv/Scripts/python training/export.py wasb rfdetr yolo old-ball gfpgan osnet gem-x

`old-ball` needs --old-ball PATH, the earlier project's own ball detector.
`gem-x` needs an environment of its own: see requirements-gem-x.txt.
"""

from __future__ import annotations

import os
import argparse
import hashlib
import importlib.util
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Weights to convert from stay in the repository; the models themselves live in the app's library.
SOURCE = ROOT / "models" / "source"
_APP = Path(os.environ.get("LOCALAPPDATA", "")) / "org.vball.analytics" / "library" / "models"
MODELS = _APP if (_APP / "manifest.toml").is_file() else ROOT / "models"
THIRD_PARTY = ROOT / "training" / "third_party"

WASB_REPO = "https://github.com/nttcom/WASB-SBDT.git"
WASB_COMMIT = "923462cacdeb3353b84ddebdedb3f4b7a8553b0f"
WASB_DRIVE_ID = "1M9y4wPJqLc0K-z-Bo5DP8Ft5XwJuLqIS"
OSNET_SOURCE = "https://raw.githubusercontent.com/KaiyangZhou/deep-person-reid/f8cd150fdf77e8d9e1ed143b7f308c2c609ded50/torchreid/models/osnet_ain.py"
OSNET_WEIGHTS = ("https://huggingface.co/kaiyangzhou/osnet/resolve/a5c5cc037c24235cda3b21085b93ad77c9616224/"
                 "osnet_ain_x1_0_msmt17_256x128_amsgrad_ep50_lr0.0015_coslr_b64_fb10_softmax_labsmth_flip_jitter.pth")
GFPGAN_URL = "https://github.com/TencentARC/GFPGAN/releases/download/v1.3.0/GFPGANv1.4.pth"


def report(path: Path) -> None:
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    print(f"{path.name}  {path.stat().st_size / 1e6:.1f} MB  sha256={digest}")


def wasb() -> None:
    import gdown
    import torch
    import yaml

    repo = THIRD_PARTY / "WASB-SBDT"
    if not repo.exists():
        subprocess.run(["git", "clone", "-q", WASB_REPO, str(repo)], check=True)
        subprocess.run(["git", "-C", str(repo), "checkout", "-q", WASB_COMMIT], check=True)
    weights = SOURCE / "wasb_volleyball_best.pth.tar"
    weights.parent.mkdir(parents=True, exist_ok=True)
    if not weights.exists():
        gdown.download(id=WASB_DRIVE_ID, output=str(weights))
    report(weights)

    # Load only the network definition, not the whole repository.
    spec = importlib.util.spec_from_file_location("wasb_hrnet", repo / "src" / "models" / "hrnet.py")
    hrnet = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(hrnet)
    class Config(dict):
        """WASB reads its settings both as `cfg["x"]` and as `cfg.x`."""

        __getattr__ = dict.__getitem__

    def config(value):
        return Config({k: config(v) for k, v in value.items()}) if isinstance(value, dict) else value

    cfg = config(yaml.safe_load((repo / "src" / "configs" / "model" / "wasb.yaml").read_text()))
    model = hrnet.HRNet(cfg)
    state = torch.load(weights, map_location="cpu", weights_only=True)["model_state_dict"]
    model.load_state_dict({k.removeprefix("module."): v for k, v in state.items()})
    model.eval()

    class Heatmaps(torch.nn.Module):
        def __init__(self, net):
            super().__init__()
            self.net = net

        def forward(self, frames):
            return self.net(frames)[0]

    out = MODELS / "wasb_volleyball.onnx"
    torch.onnx.export(
        Heatmaps(model),
        torch.zeros(1, 9, 288, 512),
        str(out),
        input_names=["frames"],
        output_names=["heatmaps"],
        opset_version=17,
        dynamo=False,
    )
    report(out)


def rfdetr() -> None:
    from rfdetr import RFDETRLarge

    work = SOURCE / "rfdetr"
    work.mkdir(parents=True, exist_ok=True)
    weights = work / "rf-detr-large-2026.pth"
    model = RFDETRLarge(pretrain_weights=str(weights))
    model.export(output_dir=str(work))
    out = MODELS / "rfdetr_large.onnx"
    shutil.move(max(work.glob("*.onnx"), key=lambda p: p.stat().st_mtime), out)
    report(out)


def _ultralytics(source: Path | str, imgsz: list[int], out: Path) -> None:
    from ultralytics import YOLO

    source_dir = SOURCE
    source_dir.mkdir(parents=True, exist_ok=True)
    local = source_dir / Path(source).name
    if Path(source).is_file():
        shutil.copyfile(source, local)
    # A bare official name is downloaded by Ultralytics to the path given.
    model = YOLO(str(local))
    made = Path(model.export(format="onnx", imgsz=imgsz, simplify=True))
    shutil.move(made, out)
    print("classes:", {k: v for k, v in list(model.names.items())[:3]})
    report(out)


def yolo() -> None:
    _ultralytics("yolo26l.pt", [736, 1280], MODELS / "yolo26l.onnx")


def gfpgan() -> None:
    """Face restoration for the player built from footage (see bodies/views.rs)."""
    import urllib.request

    import torch
    from spandrel import ModelLoader

    weights = SOURCE / "GFPGANv1.4.pth"
    weights.parent.mkdir(parents=True, exist_ok=True)
    if not weights.exists():
        urllib.request.urlretrieve(GFPGAN_URL, weights)
    report(weights)
    net = ModelLoader().load_from_file(weights).model.eval()

    class Restore(torch.nn.Module):
        """A 512x512 RGB face in [0, 1], aligned to FFHQ's five points, to the same.
        Without the random noise StyleGAN adds, so the same face gives the same result."""

        def __init__(self, net):
            super().__init__()
            self.net = net

        def forward(self, face):
            out = self.net(face * 2 - 1, return_rgb=False, randomize_noise=False)[0]
            return ((out + 1) / 2).clamp(0, 1)

    out = MODELS / "gfpgan_v1.4.onnx"
    with torch.no_grad():
        torch.onnx.export(Restore(net), torch.rand(1, 3, 512, 512), str(out), input_names=["face"],
                          output_names=["restored"], opset_version=17, dynamo=False)
    report(out)


def osnet() -> None:
    """Knowing a player again by their body and clothes (see crates/vision/src/face.rs)."""
    import urllib.request

    import torch

    code, weights = THIRD_PARTY / "osnet_ain.py", SOURCE / "osnet_ain_x1_0_msmt17.pth"
    for url, to in [(OSNET_SOURCE, code), (OSNET_WEIGHTS, weights)]:
        to.parent.mkdir(parents=True, exist_ok=True)
        if not to.exists():
            urllib.request.urlretrieve(url, to)
    report(weights)
    spec = importlib.util.spec_from_file_location("osnet_ain", code)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    net = module.osnet_ain_x1_0(num_classes=1, pretrained=False)
    state = torch.load(weights, map_location="cpu", weights_only=False)
    state = state.get("state_dict", state)
    # The last layer names the people it was taught on, which isn't used.
    net.load_state_dict({k.replace("module.", ""): v for k, v in state.items() if "classifier" not in k}, strict=False)
    out = MODELS / "osnet_ain_x1_0.onnx"
    with torch.no_grad():
        torch.onnx.export(net.eval(), torch.rand(16, 3, 256, 128), str(out), input_names=["input"],
                          output_names=["body"], opset_version=17, dynamo=False)
    report(out)


def gem_x() -> None:
    """What moves the players in Reconstruction and Predictive insights (see gem_x.py)."""
    import gem_x as gem

    for out in gem.export(SOURCE, THIRD_PARTY, MODELS):
        report(out)


def old_ball(path: Path) -> None:
    _ultralytics(path, [544, 960], MODELS / "previous_ball_yolo26x.onnx")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("what", nargs="+", choices=["wasb", "rfdetr", "yolo", "old-ball", "gfpgan", "osnet", "gem-x"])
    parser.add_argument("--old-ball", type=Path, help="path to the earlier project's ball weights")
    args = parser.parse_args()
    MODELS.mkdir(exist_ok=True)
    for what in args.what:
        print(f"--- {what}")
        if what == "old-ball":
            if not args.old_ball:
                parser.error("old-ball needs --old-ball PATH")
            old_ball(args.old_ball)
        else:
            {"wasb": wasb, "rfdetr": rfdetr, "yolo": yolo, "gfpgan": gfpgan, "osnet": osnet, "gem-x": gem_x}[what]()


if __name__ == "__main__":
    main()
