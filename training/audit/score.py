"""Scores each checking model, from data/audit/results/*.jsonl.

    python training/audit/score.py

Serving end: against the ends you and Claude noted by watching (data/m2/serves.json), and
against what the pipeline said, so it shows whether a checker would catch the pipeline's
mistakes and how often it would raise a false alarm.

Touches: against your judgments in data/audit/review.json, once you have made some. The
sample you judged is the disagreements plus a random sample where all agreed, so the
figures for "how many of its flags are real" are per flag, and "what it missed" is only
from the random agreed sample.

Clean and degraded pictures are scored apart: a checker that only works on clean footage
is not one to trust.
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from review import flags, load_results  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
AUDIT = ROOT / "data" / "audit"


def wilson(k: int, n: int, z=1.645) -> str:
    if n == 0:
        return "-"
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * ((p * (1 - p) / n + z * z / (4 * n * n)) ** 0.5) / d
    return f"{100 * p:.0f}% ({100 * max(c - h, 0):.0f}-{100 * min(c + h, 1):.0f})"


def serves(items, results):
    print("## Serving end (truth: noted by watching; not checked by you)\n")
    print("| Model | Answered | Right | Pipeline right on same | Catches pipeline's mistakes | False alarms |")
    print("| --- | --- | --- | --- | --- | --- |")
    # the pipeline alone, for the same rallies
    pipe_right = {s["id"]: ((s["pipeline_near_serve"] or 0.5) >= 0.5) == s["truth_near"] for s in items["serves"]}
    print(f"| pipeline alone | {len(pipe_right)} | {wilson(sum(pipe_right.values()), len(pipe_right))} | | | |")
    for m, res in results.items():
        got = [(s, res[s["id"]].get("server_end")) for s in items["serves"] if s["id"] in res]
        got = [(s, a) for s, a in got if a in ("near", "far")]
        right = [(s, (a == "near") == s["truth_near"]) for s, a in got]
        wrong_pipe = [(s, ok) for s, ok in right if not pipe_right[s["id"]]]
        right_pipe = [(s, ok) for s, ok in right if pipe_right[s["id"]]]
        print(
            f"| {m} | {len(got)}/{len(items['serves'])} | {wilson(sum(ok for _, ok in right), len(right))} "
            f"| {wilson(sum(pipe_right[s['id']] for s, _ in right), len(right))} "
            f"| {sum(ok for _, ok in wrong_pipe)} of {len(wrong_pipe)} | {sum(not ok for _, ok in right_pipe)} of {len(right_pipe)} |"
        )
    print()


def touches(items, results):
    path = AUDIT / "review.json"
    judged = json.loads(path.read_text()) if path.exists() else {}
    byid = {t["id"]: t for t in items["touches"]}
    print(f"## Touches (your judgments so far: {len(judged)})\n")
    if not judged:
        print("Nothing judged yet. Run training/audit/review.py.\n")
        return
    real = {i: j["touch"] for i, j in judged.items() if j.get("touch") in ("touch", "not a touch")}
    side = {i: j["side"] for i, j in judged.items() if j.get("side") in ("near", "far")}
    pipe_side_wrong = sum(1 for i, s in side.items() if byid[i]["pipeline"]["side"] and byid[i]["pipeline"]["side"] != s)
    print(
        f"Of your {len(real)} touch judgments, {sum(v == 'not a touch' for v in real.values())} were not touches; "
        f"of your {len(side)} side judgments, the pipeline was wrong on {pipe_side_wrong}. "
        "(Biased up: the sample is mostly disagreements.)\n"
    )
    print("| Model | Flags that were right | Of those: not a touch | Of those: wrong side | Missed in the agreed sample |")
    print("| --- | --- | --- | --- | --- |")
    for m, res in results.items():
        k = n = nt = ns = 0
        miss = agreed = 0
        for i, t in byid.items():
            if i not in judged or i not in res:
                continue
            fl = flags(t, res[i])
            wrong_touch = real.get(i) == "not a touch"
            wrong_side = i in side and t["pipeline"]["side"] and t["pipeline"]["side"] != side[i]
            if fl:
                n += 1
                good = ("not a ball" in fl or "not touching" in fl) and wrong_touch or any(f.startswith("side") for f in fl) and wrong_side
                k += bool(good)
                nt += bool(("not a ball" in fl or "not touching" in fl) and wrong_touch)
                ns += bool(any(f.startswith("side") for f in fl) and wrong_side)
            else:
                agreed += 1
                miss += bool(wrong_touch or wrong_side)
        print(f"| {m} | {wilson(k, n)} of {n} | {nt} | {ns} | {miss} of {agreed} |")
    print()


def stress(items, results):
    print("## Does it hold up on bad pictures? (same answers as on the clean picture)\n")
    print("| Model | " + " | ".join(("dim", "warm", "blur", "small")) + " |")
    print("| --- | --- | --- | --- | --- |")
    for m, res in results.items():
        row = []
        for how in ("dim", "warm", "blur", "small"):
            same = n = 0
            for t in items["touches"]:
                a, b = res.get(t["id"]), res.get(f"{t['id']}#{how}")
                if a and b and "error" not in a and "error" not in b:
                    n += 1
                    same += a == b
            row.append(f"{wilson(same, n)} of {n}")
        print(f"| {m} | " + " | ".join(row) + " |")
    print()


def speed(results):
    print("## Speed\n")
    for f in sorted((AUDIT / "results").glob("*.jsonl")):
        s = [json.loads(l)["seconds"] for l in f.read_text().splitlines()]
        s = sorted(x for x in s if x > 0)
        if s:
            print(f"- {f.stem}: median {s[len(s) // 2]:.1f} s per question, {len(s)} answered, about {sum(s) / 60:.0f} min in all")
    print()


def main():
    items = json.loads((AUDIT / "items.json").read_text())
    results = load_results()
    if not results:
        print("No answers yet.")
        return
    serves(items, results)
    touches(items, results)
    stress(items, results)
    speed(results)


if __name__ == "__main__":
    main()
