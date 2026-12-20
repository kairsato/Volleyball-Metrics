"""A page for you to judge the checkers' disagreements by eye.

    python training/audit/review.py        # then open http://127.0.0.1:8770/

It shows each item the checking models and the pipeline disagree on, plus a random sample
where they all agree (to find what everyone missed). For each you say what is true. Your
answers are saved to data/audit/review.json as you press them. Nothing is sent anywhere.
"""

import json
import random
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
AUDIT = ROOT / "data" / "audit"
PORT = 8770


def load_results() -> dict[str, dict[str, dict]]:
    out = {}
    for f in sorted((AUDIT / "results").glob("*.jsonl")):
        out[f.stem] = {}
        for line in f.read_text().splitlines():
            r = json.loads(line)
            out[f.stem][r["id"]] = r["answer"]
    return out


def flags(touch: dict, a: dict) -> list[str]:
    """What a model's answer disagrees with in what the pipeline claimed."""
    f = []
    if a.get("circled_is_volleyball") == "no":
        f.append("not a ball")
    if a.get("boxed_player_touching") == "no" and touch["pipeline"]["has_box"]:
        f.append("not touching")
    side = touch["pipeline"]["side"]
    if side and a.get("boxed_player_side") in ("near", "far") and a["boxed_player_side"] != side:
        f.append(f"side {a['boxed_player_side']}")
    return f


def queue(per_video=15, sample_agree=15) -> list[dict]:
    """Touches several checkers doubt, spread over the videos, then a random few they all accepted."""
    items = json.loads((AUDIT / "items.json").read_text())
    results = {m: r for m, r in load_results().items() if "@" not in m}
    rows = []
    for t in items["touches"]:
        by = {m: r.get(t["id"], {}) for m, r in results.items()}
        fl = {m: flags(t, a) for m, a in by.items() if a}
        strong = sum(1 for v in fl.values() if any(x == "not a ball" or x.startswith("side") for x in v))
        rows.append({"item": t, "answers": by, "flags": fl, "n": sum(1 for v in fl.values() if v), "strong": strong})
    rng = random.Random(7)
    chosen = []
    for vid in sorted({r["item"]["video"] for r in rows}):
        pool = [r for r in rows if r["item"]["video"] == vid and r["strong"] >= 3]
        rng.shuffle(pool)
        seen, picked = set(), []
        for r in pool:  # one per rally, so the items differ from each other
            if r["item"]["rally"] not in seen:
                seen.add(r["item"]["rally"])
                picked.append(r)
        chosen += picked[:per_video]
    calm = [r for r in rows if r["n"] == 0]
    rng.shuffle(calm)
    out = chosen + calm[:sample_agree]
    rng.shuffle(out)  # so you are not told which kind each one is
    return out


PAGE = """<!doctype html><meta charset=utf-8><title>Review checkers</title>
<style>body{font:14px system-ui;margin:0;background:#111;color:#eee}header{padding:8px 16px;background:#222;position:sticky;top:0}
main{display:grid;grid-template-columns:3fr 2fr;gap:12px;padding:12px}img{max-width:100%;border:1px solid #444}
.b{padding:6px 12px;margin:2px;border:1px solid #666;background:#2a2a2a;color:#eee;cursor:pointer;border-radius:4px}
.b.on{background:#2d6cdf;border-color:#6aa0ff}table{border-collapse:collapse}td,th{padding:3px 8px;border-bottom:1px solid #333;text-align:left}
.bad{color:#ff8a6a}kbd{background:#333;padding:1px 5px;border-radius:3px}</style>
<header><b id=pos></b> &nbsp; <kbd>←</kbd><kbd>→</kbd> move &nbsp; <kbd>1</kbd> touch <kbd>2</kbd> not a touch <kbd>3</kbd> can't tell
&nbsp; <kbd>N</kbd> near <kbd>F</kbd> far &nbsp; <kbd>W</kbd> boxed player is the toucher <kbd>X</kbd> someone else &nbsp; <span id=done></span></header>
<main><div><img id=whole><img id=close></div><div id=side></div></main>
<script>
let Q=[],R={},i=0;
const $=id=>document.getElementById(id);
async function init(){Q=await (await fetch('/queue')).json();R=await (await fetch('/review')).json();show()}
function show(){const q=Q[i],t=q.item,r=R[t.id]||{};
 $('pos').textContent=(i+1)+' of '+Q.length+'  '+t.id+'  t='+(t.t_ms/1000).toFixed(1)+'s';
 $('whole').src='/img/'+t.whole;$('close').src='/img/'+t.close;
 let h='<p>The pipeline said: <b>'+(t.pipeline.action)+'</b>, player on the <b>'+(t.pipeline.side||'?')+'</b> side, sure '+t.pipeline.sure.toFixed(2)+(t.pipeline.has_box?'':' (no player named)')+'</p>';
 h+='<p>Red circle = the ball it saw; green box = who it named.</p>';
 h+='<p>Is that a real touch of a ball in play? '+['touch','not a touch','cannot tell'].map((l,k)=>`<button class="b ${r.touch==l?'on':''}" onclick="set('touch','${l}')">${k+1} ${l}</button>`).join('')+'</p>';
 h+='<p>Which side is the boxed player on? '+['near','far','cannot tell'].map(l=>`<button class="b ${r.side==l?'on':''}" onclick="set('side','${l}')">${l}</button>`).join('')+'</p>';
 h+='<p>Is the green-boxed player the one touching the ball? '+['yes','someone else','cannot tell'].map(l=>`<button class="b ${r.who==l?'on':''}" onclick="set('who','${l}')">${l}</button>`).join('')+'</p>';
 h+='<table><tr><th>checker</th><th>ball?</th><th>touching?</th><th>side</th><th></th></tr>';
 for(const[m,a] of Object.entries(q.answers)){const f=q.flags[m]||[];
  h+=`<tr><td>${m}</td><td>${a.circled_is_volleyball||'-'}</td><td>${a.boxed_player_touching||'-'}</td><td>${a.boxed_player_side||'-'}</td><td class=bad>${f.join(', ')}</td></tr>`}
 $('side').innerHTML=h+'</table>';
 $('done').textContent=Object.keys(R).length+' judged'}
async function set(k,v){const id=Q[i].item.id;R[id]=Object.assign(R[id]||{},{[k]:v});
 await fetch('/review',{method:'POST',body:JSON.stringify(R)});show()}
document.onkeydown=e=>{if(e.key=='ArrowRight'&&i<Q.length-1){i++;show()}else if(e.key=='ArrowLeft'&&i>0){i--;show()}
 else if(e.key=='1')set('touch','touch');else if(e.key=='2')set('touch','not a touch');else if(e.key=='3')set('touch','cannot tell');
 else if(e.key.toLowerCase()=='n')set('side','near');else if(e.key.toLowerCase()=='f')set('side','far');
 else if(e.key.toLowerCase()=='w')set('who','yes');else if(e.key.toLowerCase()=='x')set('who','someone else')};
init()</script>"""


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, body: bytes, kind: str):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/":
            self.send(PAGE.encode(), "text/html; charset=utf-8")
        elif self.path == "/queue":
            self.send(json.dumps(QUEUE).encode(), "application/json")
        elif self.path == "/review":
            f = AUDIT / "review.json"
            self.send(f.read_bytes() if f.exists() else b"{}", "application/json")
        elif self.path.startswith("/img/"):
            f = AUDIT / "items" / Path(self.path[5:]).name
            self.send(f.read_bytes(), "image/jpeg") if f.exists() else self.send_error(404)
        else:
            self.send_error(404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        json.loads(body)
        (AUDIT / "review.json").write_bytes(body)
        self.send(b"{}", "application/json")


if __name__ == "__main__":
    QUEUE = queue()
    print(f"{len(QUEUE)} items to judge: http://127.0.0.1:{PORT}/")
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
