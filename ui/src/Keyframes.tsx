/** The keyframe controls under the video. */
import { useState } from "react";
import type { Key } from "./bindings/Key";
import { clock } from "./format";
import { keyAt, SPAN_MS, type Target } from "./keyframing";

type Props = {
  target: Target;
  setTarget: (t: Target) => void;
  players: { id: number; name: string }[];
  /** The chosen thing's keyframes, in time order. */
  list: Key[];
  /** The time of the picture on screen. */
  t: number;
  /** Whether the chosen player has no box on this picture. */
  missing: boolean;
  said: string | null;
  seek: (ms: number) => void;
  /** Adds a keyframe here as things are shown, or removes the one here. */
  toggle: () => void;
  curve: (on: boolean) => void;
  clear: () => void;
  done: () => void;
};

export function KeyframeBar({ target, setTarget, players, list, t, missing, said, seek, toggle, curve, clear, done }: Props) {
  const [asking, setAsking] = useState(false);
  const chosen = target.kind === "ball" || target.person !== null;
  const here = chosen ? keyAt(list, t) : undefined;
  const before = [...list].reverse().find((k) => k.t_ms < t && k !== here);
  const after = list.find((k) => k.t_ms > t && k !== here);
  const hint = !chosen
    ? "Click a player’s box on the picture, or pick a name."
    : missing
      ? "Their box is missing here: drag one over them, or click at their feet."
      : list.length === 1
        ? here
          ? "Keyframe set. Now go to a later picture (within 10 s) and place it again: the pictures between are filled in."
          : "One keyframe moves only its own picture. Place it again here (within 10 s) to fill the pictures between."
        : target.kind === "ball"
          ? "Click or drag on the picture where the ball is: that sets a keyframe. The pictures between two keyframes are filled in."
          : "Drag their box, or a corner to resize it: that sets a keyframe. The pictures between two keyframes are filled in.";
  return (
    <section aria-label="Keyframes" className="flex flex-col gap-1 rounded-md border border-accent p-2 text-sm">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h2 className="font-semibold">Keyframes</h2>
        <div role="radiogroup" aria-label="What to keyframe" className="flex gap-1">
          {(["ball", "player"] as const).map((kind) => (
            <button
              key={kind}
              role="radio"
              aria-checked={target.kind === kind}
              className={`button ${target.kind === kind ? "primary" : ""}`}
              onClick={() => target.kind !== kind && setTarget(kind === "ball" ? { kind } : { kind, person: null })}
            >
              {kind === "ball" ? "Ball" : "Player"}
            </button>
          ))}
        </div>
        {target.kind === "player" && (
          <select className="button max-w-48" aria-label="Player" value={target.person ?? ""} onChange={(e) => setTarget({ kind: "player", person: e.target.value ? Number(e.target.value) : null })}>
            <option value="">Pick a player…</option>
            {players.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        )}
        <span className="flex items-center gap-1">
          <button className="button" aria-label="Previous keyframe" title="Previous keyframe (<)" disabled={!before} onClick={() => before && seek(before.t_ms)}>◀</button>
          <button className="button" disabled={!chosen} aria-pressed={!!here} onClick={toggle}>◆ {here ? "Remove keyframe" : "Add keyframe"}</button>
          <button className="button" aria-label="Next keyframe" title="Next keyframe (>)" disabled={!after} onClick={() => after && seek(after.t_ms)}>▶</button>
        </span>
        <label className="flex items-center gap-1.5" title="The path goes through this keyframe in a curve, as for the top of a ball’s arc">
          <input type="checkbox" disabled={!here} checked={!!here?.curved} onChange={(e) => curve(e.target.checked)} />
          Curved
        </label>
        {list.length > 0 &&
          (asking ? (
            <span className="flex items-center gap-1">
              Remove all {list.length}?
              <button
                className="button"
                onClick={() => {
                  setAsking(false);
                  clear();
                }}
              >
                Remove
              </button>
              <button className="button" onClick={() => setAsking(false)}>Keep</button>
            </span>
          ) : (
            <button className="button" onClick={() => setAsking(true)}>Remove all</button>
          ))}
        <button className="button primary ml-auto" onClick={done}>Done</button>
      </div>
      {/* Five seconds either side of this picture. */}
      <div className="relative h-5 rounded bg-line/40">
        {list.map((k, i) => {
          const next = list[i + 1];
          if (!next || next.t_ms - k.t_ms > SPAN_MS) return null;
          const [a, b] = [k.t_ms, next.t_ms].map((ms) => Math.min(100, Math.max(0, 50 + (ms - t) / 100)));
          return <span key={k.t_ms} className="absolute top-1/2 h-0.5 bg-accent/70" style={{ left: `${a}%`, width: `${b - a}%` }} />;
        })}
        <span className="absolute inset-y-0 left-1/2 w-px bg-text" />
        {list
          .filter((k) => Math.abs(k.t_ms - t) <= 5000)
          .map((k) => (
            <button
              key={k.t_ms}
              aria-label={`Keyframe at ${clock(k.t_ms / 1000, true)}`}
              className={`absolute top-1/2 -translate-x-1/2 -translate-y-1/2 px-1 leading-none ${k === here ? "text-lg text-accent" : "text-sm"}`}
              style={{ left: `${50 + (k.t_ms - t) / 100}%` }}
              onClick={() => seek(k.t_ms)}
            >
              ◆
            </button>
          ))}
      </div>
      <p className="text-xs text-dim" role="status">{said ?? hint}</p>
    </section>
  );
}
