"""Asks one local vision model the narrow questions about every item, blind to what the
pipeline decided, and writes its answers to data/audit/results/<model>.jsonl.

    python training/audit/ask.py qwen3.5-9b            # starts its own llama-server, stops it after
    python training/audit/ask.py qwen3.5-9b --limit 20 # a try-out

It only stops the server it started. Answers are kept as they come, so a stopped run
carries on where it left off.
"""

import argparse
import base64
import json
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
AUDIT = ROOT / "data" / "audit"
ITEMS = AUDIT / "items"
VLM = ROOT / "models" / "vlm"
PORT = 8091

TOUCH_PROMPT = """These are two pictures of the same moment in a volleyball match. The first is the whole \
court; the second is a close crop of the same place. A RED CIRCLE is drawn where software thinks the ball is. \
A GREEN BOX is drawn around the player software thinks is touching it. The circle is a marker, not part of the \
scene: look at what is INSIDE it. A volleyball here may be yellow, blue, white or multicoloured, and is small.

Answer in this order:
- inside_circle: in a few words, what is inside the red circle (for example "a yellow ball in a hand", \
"a ceiling light", "nothing", "a ball in the air").
- circled_is_volleyball: "yes" if it is a volleyball, in play or being played, on this court. "no" if it is a \
light, a logo, a ball on another court, a ball resting on a bench or floor, or nothing. If you cannot tell, "unsure".
- boxed_player_touching: "yes" if the ball is in or at the boxed player's hands or body (hitting, setting, \
serving, tossing for a serve, blocking, digging). "no" if the ball is clearly in flight and apart from them.
- boxed_player_side: "near" if the boxed player stands between the net and the camera, "far" if beyond the net, \
away from the camera. A player right at the net is placed by which side of the net their feet are on."""

TOUCH_NO_BOX = """These are two pictures of the same moment in a volleyball match. The first is the whole \
court; the second is a close crop of the same place. A RED CIRCLE is drawn where software thinks the ball is. \
The circle is a marker, not part of the scene: look at what is INSIDE it. A volleyball may be yellow, blue, \
white or multicoloured, and is small.

- inside_circle: in a few words, what is inside the red circle.
- circled_is_volleyball: "yes" if it is a volleyball, in play or being played, on this court. "no" if it is a \
light, a logo, a ball on another court, a ball resting on a bench or floor, or nothing. If you cannot tell, "unsure".
- boxed_player_touching: always "unsure" (no player is marked).
- boxed_player_side: always "unsure"."""

SERVE_PROMPT = """These are two pictures a moment apart, at the start of a rally in a volleyball match. \
One team is about to serve, or is serving.

Which end of the court is the server at: the NEAR end (the end closest to the camera) or the FAR end \
(away from the camera)? The server stands behind the end line. Answer "unsure" only if no server is visible."""

SERVE_PROMPT_V2 = """These are two pictures a moment apart, at the start of a rally in a volleyball match.

The camera looks at the court from behind one end line, or from a corner. The NEAR end of the court is the \
end closest to the camera: players there appear lower in the picture and larger. The FAR end is the end \
away from the camera: players there appear higher in the picture, smaller, near the back wall. The net is \
between the two ends.

Answer in this order:
- server_description: in one short sentence, who is holding or hitting the ball to start the rally, and where \
they stand (for example "a player in a white shirt at the bottom of the picture, behind the near end line").
- server_end: "near" if that player is at the NEAR end, "far" if at the FAR end, "unsure" if no server is visible."""

YN = {"type": "string", "enum": ["yes", "no", "unsure"]}
TOUCH_SCHEMA = {
    "type": "object",
    "properties": {
        "inside_circle": {"type": "string", "maxLength": 80},
        "circled_is_volleyball": YN,
        "boxed_player_touching": YN,
        "boxed_player_side": {"type": "string", "enum": ["near", "far", "unsure"]},
    },
    "required": ["inside_circle", "circled_is_volleyball", "boxed_player_touching", "boxed_player_side"],
}
SERVE_SCHEMA = {
    "type": "object",
    "properties": {"server_end": {"type": "string", "enum": ["near", "far", "unsure"]}},
    "required": ["server_end"],
}


SERVE_SCHEMA_V2 = {
    "type": "object",
    "properties": {
        "server_description": {"type": "string", "maxLength": 160},
        "server_end": {"type": "string", "enum": ["near", "far", "unsure"]},
    },
    "required": ["server_description", "server_end"],
}


def b64(name: str) -> str:
    return "data:image/jpeg;base64," + base64.b64encode((ITEMS / name).read_bytes()).decode()


def post(body: dict, timeout=300):
    req = urllib.request.Request(
        f"http://127.0.0.1:{PORT}/v1/chat/completions",
        json.dumps(body).encode(), {"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read())


def ask(images: list[str], prompt: str, schema: dict) -> dict:
    content = [{"type": "image_url", "image_url": {"url": b64(i)}} for i in images]
    content.append({"type": "text", "text": prompt})
    t = time.time()
    r = post({
        "messages": [{"role": "user", "content": content}],
        "temperature": 0, "max_tokens": 200,
        "response_format": {"type": "json_object", "schema": schema},
        "chat_template_kwargs": {"enable_thinking": False},
    })
    text = r["choices"][0]["message"]["content"]
    try:
        ans = json.loads(text)
    except Exception:
        ans = {"error": text[:200]}
    return {"answer": ans, "seconds": round(time.time() - t, 2),
            "tokens_in": r.get("usage", {}).get("prompt_tokens")}


def jobs(items: dict, variant: str | None = None):
    if variant == "v2":
        for s in items["serves"]:
            yield s["id"], [s["a"], s["b"]], SERVE_PROMPT_V2, SERVE_SCHEMA_V2
        return
    for t in items["touches"]:
        prompt = TOUCH_PROMPT if t["pipeline"]["has_box"] else TOUCH_NO_BOX
        yield t["id"], [t["whole"], t["close"]], prompt, TOUCH_SCHEMA
        for how, s in t.get("stress", {}).items():
            yield f"{t['id']}#{how}", [s["whole"], s["close"]], prompt, TOUCH_SCHEMA
    for s in items["serves"]:
        yield s["id"], [s["a"], s["b"]], SERVE_PROMPT, SERVE_SCHEMA


def start(model: str, extra: list[str]) -> subprocess.Popen:
    folder = VLM / model
    exe = VLM / "runtime" / "bin" / "llama-server.exe"
    cmd = [str(exe), "-m", str(folder / "model.gguf"), "--mmproj", str(folder / "mmproj.gguf"),
           "-ngl", "99", "-c", "12288", "--port", str(PORT), "--host", "127.0.0.1", "--no-webui",
           *extra]
    log = open(AUDIT / f"server-{model}.log", "w")
    p = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
    for _ in range(600):
        time.sleep(1)
        if p.poll() is not None:
            sys.exit(f"server stopped early; see {log.name}")
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=2).read()
            return p
        except Exception:
            pass
    p.terminate()
    sys.exit("server did not become ready")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("model")
    ap.add_argument("--limit", type=int)
    ap.add_argument("--duty", type=float, default=1.0,
                    help="share of the time the GPU may be busy, e.g. 0.2: wait 4x as long as each answer took")
    ap.add_argument("--variant", choices=["v2"], help="serving-end prompt v2 only; answers go to <model>@v2.jsonl")
    ap.add_argument("--server-arg", action="append", default=[])
    args = ap.parse_args()
    items = json.loads((AUDIT / "items.json").read_text())
    out = AUDIT / "results"
    out.mkdir(exist_ok=True)
    file = out / (f"{args.model}@{args.variant}.jsonl" if args.variant else f"{args.model}.jsonl")
    done = {json.loads(l)["id"] for l in file.read_text().splitlines()} if file.exists() else set()
    todo = [j for j in jobs(items, args.variant) if j[0] not in done]
    if args.limit:
        todo = todo[: args.limit]
    print(f"{len(todo)} to ask, {len(done)} already answered", flush=True)
    server = start(args.model, args.server_arg)
    try:
        with file.open("a") as f:
            for n, (iid, images, prompt, schema) in enumerate(todo, 1):
                try:
                    r = ask(images, prompt, schema)
                except Exception as e:  # keep going; a bad item is recorded, not fatal
                    r = {"answer": {"error": str(e)[:200]}, "seconds": 0, "tokens_in": None}
                f.write(json.dumps({"id": iid, **r}) + "\n")
                f.flush()
                if args.duty < 1.0:
                    time.sleep(r["seconds"] * (1 / args.duty - 1))
                if n % 25 == 0:
                    print(n, "of", len(todo), flush=True)
    finally:
        server.terminate()


if __name__ == "__main__":
    main()
