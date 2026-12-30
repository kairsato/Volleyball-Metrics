"""Checks the Rust model ports against each author's own Python steps.

    training/.venv/Scripts/python training/parity.py

Decodes the clips with the same FFmpeg settings as the app, prepares frames with
OpenCV the way each reference does, and compares with data/m0/predictions.json.
The player and earlier-project detectors are compared with the libraries' own
`predict`, run from the original PyTorch weights.
"""

from __future__ import annotations

import os
import json
import subprocess
from pathlib import Path

import cv2
import numpy as np
import onnxruntime as ort

ROOT = Path(__file__).resolve().parent.parent
# Weights to convert from stay in the repository; the models themselves live in the app's library.
SOURCE = ROOT / "models" / "source"
_APP = Path(os.environ.get("LOCALAPPDATA", "")) / "org.vball.analytics" / "library" / "models"
MODELS = _APP if (_APP / "manifest.toml").is_file() else ROOT / "models"
M0 = ROOT / "data" / "m0"
MEAN, STD = np.float32([0.485, 0.456, 0.406]), np.float32([0.229, 0.224, 0.225])


def decode(clip: dict) -> list[np.ndarray]:
    w, h = clip["width"], clip["height"]
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-nostdin", "-hwaccel", "auto", "-ss", f"{clip['start_s']:.4f}", "-copyts",
         "-i", clip["path"], "-map", "0:v:0", "-an", "-fps_mode", "passthrough", "-frames:v", str(clip["frames"]),
         "-vf", f"scale={w}:{h}:flags=bilinear", "-f", "rawvideo", "-pix_fmt", "bgr24", "pipe:1"],
        check=True, capture_output=True,
    ).stdout
    return list(np.frombuffer(raw, np.uint8).reshape(-1, h, w, 3))


def blocks(n: int, length: int):
    done = 0
    while done < n:
        new = min(length, n - done)
        idx = list(range(max(0, done + new - length), done + new))
        yield [0] * (length - len(idx)) + idx, new
        done += new


def sequence(n: int, length: int, run) -> list:
    out = []
    for idx, new in blocks(n, length):
        out += run(idx)[-new:]
    return out


def session(name: str) -> ort.InferenceSession:
    return ort.InferenceSession(str(MODELS / name), providers=["CUDAExecutionProvider"])


def vball_heatmap(frames, sess):
    x = [cv2.resize(cv2.cvtColor(f, cv2.COLOR_BGR2GRAY), (512, 288)).astype(np.float32) / 255 for f in frames]

    def run(idx):
        out = sess.run(None, {sess.get_inputs()[0].name: np.stack([x[i] for i in idx])[None]})[0]
        found = []
        for hm in out[0, :9]:
            _, binary = cv2.threshold(hm, 0.5, 1.0, cv2.THRESH_BINARY)
            contours, _ = cv2.findContours((binary * 255).astype(np.uint8), cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
            m = cv2.moments(max(contours, key=cv2.contourArea)) if contours else {"m00": 0}
            found.append((m["m10"] / m["m00"] / 512, m["m01"] / m["m00"] / 288) if m["m00"] else None)
        return found

    return sequence(len(frames), 9, run)


def grid_point(planes, threshold):
    conf, dx, dy = planes[0], planes[1], planes[2]
    rows, cols = conf.shape
    row, col = divmod(int(conf.argmax()), cols)
    if conf[row, col] < threshold:
        return None
    return ((col + dx[row, col]) / cols, (row + dy[row, col]) / rows)


def vball_grid(frames, sess):
    x = [cv2.resize(cv2.cvtColor(f, cv2.COLOR_BGR2GRAY), (1024, 576)).astype(np.float32) / 255 for f in frames]

    def run(idx):
        out = sess.run(None, {sess.get_inputs()[0].name: np.stack([x[i] for i in idx])[None]})[0]
        return [grid_point(p, 0.5) for p in out[0].reshape(9, 4, 36, 64)]

    return sequence(len(frames), 9, run)


def ravel(frames, sess):
    x = [cv2.cvtColor(cv2.resize(f, (640, 360), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2RGB)
         .transpose(2, 0, 1).astype(np.float32) / 255 for f in frames]

    def run(idx):
        out = sess.run(["ball_grid"], {"frames": np.stack([x[i] for i in idx])[None]})[0]
        return [grid_point(p, 0.35) for p in out[0]]

    return sequence(len(frames), 9, run)


def wasb(frames, sess):
    h, w = frames[0].shape[:2]
    scale = 512 / max(w, h)
    warp = np.float32([[scale, 0, 256 - scale * w / 2], [0, scale, 144 - scale * h / 2]])
    x = []
    for f in frames:
        small = cv2.warpAffine(cv2.cvtColor(f, cv2.COLOR_BGR2RGB), warp, (512, 288), flags=cv2.INTER_LINEAR)
        x.append(((small.astype(np.float32) / 255 - MEAN) / STD).transpose(2, 0, 1))

    def run(idx):
        out = sess.run(None, {"frames": np.concatenate([x[i] for i in idx])[None]})[0]
        found = []
        for logits in out[0]:
            hm = 1 / (1 + np.exp(-logits))
            n, label = cv2.connectedComponents((hm > 0.5).astype(np.uint8))
            best = None
            for m in range(1, n):
                ys, xs = np.where(label == m)
                weights = hm[ys, xs]
                if best is None or weights.sum() > best[0]:
                    best = (weights.sum(), (xs @ weights / weights.sum(), ys @ weights / weights.sum()))
            found.append(None if best is None else
                         ((best[1][0] - warp[0, 2]) / scale / w, (best[1][1] - warp[1, 2]) / scale / h))
        return found

    return sequence(len(frames), 3, run)


def compare_balls(name, ours, theirs, size, stats):
    w, h = size
    for a, b in zip(ours, theirs, strict=True):
        s = stats.setdefault(name, {"frames": 0, "both": 0, "neither": 0, "only": 0, "off": []})
        s["frames"] += 1
        if a is None and b is None:
            s["neither"] += 1
        elif a is None or b is None:
            s["only"] += 1
        else:
            s["both"] += 1
            s["off"].append(np.hypot((a["x"] - b[0]) * 1920, (a["y"] - b[1]) * 1920 * h / w))


def iou(a, b):
    ix = max(0.0, min(a[2], b[2]) - max(a[0], b[0]))
    iy = max(0.0, min(a[3], b[3]) - max(a[1], b[1]))
    inter = ix * iy
    union = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - inter
    return inter / union if union else 0.0


def main() -> None:
    import torch  # noqa: F401  (loads before onnxruntime picks its libraries)
    from rfdetr import RFDETRLarge
    from ultralytics import YOLO

    ort.preload_dlls()
    ort.set_default_logger_severity(3)
    clips = json.loads((M0 / "clips.json").read_text())
    preds = json.loads((M0 / "predictions.json").read_text())

    ours = {
        "vballnet-v4c": (vball_heatmap, session("VballNetV4c_seq9_grayscale_20260908_213829.onnx")),
        "vballnet-gridv3": (vball_grid, session("VballNetGridV3_seq9_grayscale_20260908_225156.onnx")),
        "ravel-vb-013": (ravel, session("RAVEL-VB-013-9f.onnx")),
        "wasb": (wasb, session("wasb_volleyball.onnx")),
    }
    old = YOLO(str(SOURCE / "ballDetection_yolo26x_best.pt"))
    people = {
        "yolo26l": YOLO(str(SOURCE / "yolo26l.pt")),
        "rfdetr-large": RFDETRLarge(pretrain_weights=str(SOURCE / "rfdetr" / "rf-detr-large-2026.pth")),
    }

    balls, boxes = {}, {}
    for clip in clips:
        frames = decode(clip)
        size = (clip["width"], clip["height"])
        for name, (run, sess) in ours.items():
            compare_balls(name, preds["ball"][name]["clips"][clip["id"]], run(frames, sess), size, balls)
        theirs = []
        for f in frames:
            r = old.predict(f, imgsz=960, conf=0.25, verbose=False)[0].boxes
            if len(r):
                i = int(r.conf.argmax())
                x1, y1, x2, y2 = r.xyxyn[i].tolist()
                theirs.append(((x1 + x2) / 2, (y1 + y2) / 2))
            else:
                theirs.append(None)
        compare_balls("previous-yolo26x", preds["ball"]["previous-yolo26x"]["clips"][clip["id"]], theirs, size, balls)

        # People: the first sampled picture of each clip.
        first = frames[0]
        for name, model in people.items():
            if name == "yolo26l":
                r = model.predict(first, imgsz=[736, 1280], conf=0.25, classes=[0], verbose=False)[0].boxes
                ref = r.xyxyn.tolist()
            else:
                d = model.predict(cv2.cvtColor(first, cv2.COLOR_BGR2RGB), threshold=0.4)
                ref = [[b[0] / size[0], b[1] / size[1], b[2] / size[0], b[3] / size[1]]
                       for b, c in zip(d.xyxy, d.class_id) if c == 1]
            got = [[b["x1"], b["y1"], b["x2"], b["y2"]] for b in preds["players"][name]["clips"][clip["id"]]["0"]]
            s = boxes.setdefault(name, {"ref": 0, "ours": 0, "matched": 0})
            s["ref"] += len(ref)
            s["ours"] += len(got)
            left = list(got)
            for b in ref:
                best = max(left, key=lambda g: iou(b, g), default=None)
                if best is not None and iou(b, best) >= 0.8:
                    left.remove(best)
                    s["matched"] += 1

    print("ball model        frames  both  neither  one only  median off px  95th pct px")
    for name, s in balls.items():
        off = np.array(s["off"]) if s["off"] else np.array([np.nan])
        print(f"{name:17} {s['frames']:6} {s['both']:5} {s['neither']:8} {s['only']:9} "
              f"{np.median(off):14.2f} {np.percentile(off, 95):12.2f}")
    print("\nplayer model      reference boxes  our boxes  matched at IoU 0.8")
    for name, s in boxes.items():
        print(f"{name:17} {s['ref']:15} {s['ours']:10} {s['matched']:19}")


if __name__ == "__main__":
    main()
