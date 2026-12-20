"""Converts published PyTorch weights to the ONNX files the app runs. Development only.

    training/.venv/Scripts/python training/export.py wasb rfdetr yolo old-ball

`old-ball` needs --old-ball PATH, the earlier project's own ball detector.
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
# Weights to convert from stay in the repository; the models themselves live in the app's folder.
SOURCE = ROOT / "models" / "source"
_APP = Path(os.environ.get("LOCALAPPDATA", "")) / "org.vball.analytics" / "models"
MODELS = _APP if (_APP / "manifest.toml").is_file() else ROOT / "models"
THIRD_PARTY = ROOT / "training" / "third_party"

WASB_REPO = "https://github.com/nttcom/WASB-SBDT.git"
WASB_COMMIT = "923462cacdeb3353b84ddebdedb3f4b7a8553b0f"
WASB_DRIVE_ID = "1M9y4wPJqLc0K-z-Bo5DP8Ft5XwJuLqIS"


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


def old_ball(path: Path) -> None:
    _ultralytics(path, [544, 960], MODELS / "previous_ball_yolo26x.onnx")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("what", nargs="+", choices=["wasb", "rfdetr", "yolo", "old-ball"])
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
            {"wasb": wasb, "rfdetr": rfdetr, "yolo": yolo}[what]()


if __name__ == "__main__":
    main()
