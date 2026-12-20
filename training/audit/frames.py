"""Builds the pictures a checking model is shown, from `vball audit-dump` files.

For every touch the pipeline found: the whole frame at the moment of the touch with the
ball circled in red and the person it named boxed in green, and a close crop of the two.
For every serve marked by hand: two frames either side of the serve.

    python training/audit/frames.py --videos g4 g5 g6 --stress

`--stress` also writes the same touches made dim, tinted warm, blurred and small, so the
checker is tried on bad footage and not only clean footage.
"""

import argparse
import json
import subprocess
import zlib
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[2]
AUDIT = ROOT / "data" / "audit"
OUT = AUDIT / "items"


def frame(video: str, t_ms: int) -> Image.Image:
    """One full-size picture, at the time given."""
    out = subprocess.run(
        ["ffmpeg", "-v", "error", "-ss", f"{max(t_ms, 0) / 1000:.3f}", "-i", video,
         "-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"],
        capture_output=True, check=True,
    ).stdout
    from io import BytesIO
    return Image.open(BytesIO(out)).convert("RGB")


def mark(img: Image.Image, ball, box) -> Image.Image:
    w, h = img.size
    img = img.copy()
    d = ImageDraw.Draw(img)
    bx, by = ball[0] * w, ball[1] * h
    r = 0.022 * w
    d.ellipse([bx - r, by - r, bx + r, by + r], outline=(255, 0, 0), width=4)
    if box:
        d.rectangle([box[0] * w, box[1] * h, box[2] * w, box[3] * h], outline=(0, 255, 0), width=4)
    return img


def crop(img: Image.Image, ball, box) -> Image.Image:
    w, h = img.size
    xs, ys = [ball[0] * w], [ball[1] * h]
    if box:
        xs += [box[0] * w, box[2] * w]
        ys += [box[1] * h, box[3] * h]
    pad = 0.05 * w
    x0, x1 = max(min(xs) - pad, 0), min(max(xs) + pad, w)
    y0, y1 = max(min(ys) - pad, 0), min(max(ys) + pad, h)
    # at least 400 px each way, so the ball is not blown up out of recognition
    if x1 - x0 < 400:
        c = (x0 + x1) / 2
        x0, x1 = max(c - 200, 0), min(c + 200, w)
    if y1 - y0 < 400:
        c = (y0 + y1) / 2
        y0, y1 = max(c - 200, 0), min(c + 200, h)
    c = img.crop((int(x0), int(y0), int(x1), int(y1)))
    scale = 720 / max(c.size)
    return c.resize((max(int(c.width * scale), 1), max(int(c.height * scale), 1)), Image.LANCZOS)


def degrade(img: Image.Image, how: str) -> Image.Image:
    a = np.asarray(img).astype(np.float32) / 255
    if how == "dim":
        a = a ** 1.8 * 0.55
    elif how == "warm":
        a = np.clip(a * np.array([1.18, 1.0, 0.72]), 0, 1)
    elif how == "blur":
        return img.filter(ImageFilter.GaussianBlur(2.2))
    elif how == "small":
        return img.resize((img.width // 3, img.height // 3), Image.BILINEAR).resize(img.size, Image.BILINEAR)
    return Image.fromarray((a * 255).astype(np.uint8))


def save(img: Image.Image, name: str, width: int | None = None) -> str:
    if width and img.width > width:
        img = img.resize((width, int(img.height * width / img.width)), Image.LANCZOS)
    path = OUT / name
    img.save(path, quality=92)
    return name


def touches(args) -> list[dict]:
    items = []
    for vid in args.videos:
        d = json.loads((AUDIT / f"{vid}.json").read_text())
        for r in d["rallies"]:
            for k, t in enumerate(r["touches"]):
                items.append((vid, d["video"], r, k, t))
    out = []
    for vid, video, r, k, t in items:
        iid = f"{vid}-r{r['n']:02d}-t{k:02d}"
        full = frame(video, t["t_ms"])
        marked = mark(full, t["ball"], t["box"])
        rec = {
            "id": iid, "kind": "touch", "video": vid, "t_ms": t["t_ms"], "rally": r["n"],
            "pipeline": {"side": t["side"], "action": t["action"], "sure": t["sure"],
                         "person": t["person"], "has_box": t["box"] is not None},
            "whole": save(marked, f"{iid}.whole.jpg", 1536),
            "close": save(crop(marked, t["ball"], t["box"]), f"{iid}.close.jpg"),
        }
        if args.stress and zlib.crc32(iid.encode()) % 4 == 0:
            rec["stress"] = {}
            for how in ("dim", "warm", "blur", "small"):
                bad = mark(degrade(full, how), t["ball"], t["box"])
                rec["stress"][how] = {
                    "whole": save(bad, f"{iid}.{how}.whole.jpg", 1536),
                    "close": save(crop(bad, t["ball"], t["box"]), f"{iid}.{how}.close.jpg"),
                }
        out.append(rec)
        print(iid, flush=True)
    return out


def serves(args) -> list[dict]:
    truth = json.loads((ROOT / "data" / "m2" / "serves.json").read_text())
    out = []
    for vid in args.videos:
        if vid not in truth:
            continue
        d = json.loads((AUDIT / f"{vid}.json").read_text())
        for n, s in enumerate(truth[vid], 1):
            # the serve is the first touch of the pipeline's rally that overlaps this one
            mine = [r for r in d["rallies"] if r["from_ms"] < s["to_ms"] and r["to_ms"] > s["from_ms"]]
            first = next((t["t_ms"] for r in mine for t in r["touches"]), None)
            t0 = first if first is not None else s["from_ms"] + 2000
            iid = f"{vid}-serve{n:02d}"
            a = frame(d["video"], t0 - 900)
            b = frame(d["video"], t0 + 100)
            ps = mine[0]["near_serve"] if mine else None
            out.append({
                "id": iid, "kind": "serve", "video": vid, "t_ms": t0, "truth_near": s["near"],
                "pipeline_near_serve": ps,
                "a": save(a, f"{iid}.a.jpg", 1536), "b": save(b, f"{iid}.b.jpg", 1536),
            })
            print(iid, flush=True)
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--videos", nargs="+", default=["g4", "g5", "g6"])
    p.add_argument("--serve-videos", nargs="+", default=["g2", "g4", "g5"])
    p.add_argument("--stress", action="store_true")
    args = p.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    t = touches(args)
    args.videos = args.serve_videos
    s = serves(args)
    (AUDIT / "items.json").write_text(json.dumps({"touches": t, "serves": s}, indent=1))
    print(len(t), "touches,", len(s), "serves")


if __name__ == "__main__":
    main()
