/** Keyframing over the video: what can be dragged, what dragging makes, and how it is drawn. */
import type { Key } from "./bindings/Key";
import type { Keyframes } from "./bindings/Keyframes";
import { type Box, boxesAt, type SegmentData } from "./overlay";

/** Keyframes farther apart than this aren't joined; as the analyser has it. */
export const SPAN_MS = 10_000;
/** How far a picture may be from a keyframe's time and still be that picture. */
const SAME_MS = 8;

/** What is being placed. A player is chosen by clicking their box or by name. */
export type Target = { kind: "ball" } | { kind: "player"; person: number | null };

/** A drag under way, in fractions of the picture. */
export type Drag = {
  t: number;
  person: number | null;
  mode: "ball" | "move" | "resize" | "draw";
  /** The ball's place, or the box. */
  at: number[];
  /** Where the drag began, and the box or ball as it was then. */
  from: [number, number];
  was: number[];
  /** For a resize, which sides follow the pointer. */
  sides: [boolean, boolean, boolean, boolean];
  moved: boolean;
};

export const keysOf = (keys: Keyframes, target: Target): Key[] =>
  target.kind === "ball" ? keys.ball : (keys.people.find((p) => p.person === target.person)?.keys ?? []);

export const keyAt = (list: Key[], t: number) => list.find((k) => Math.abs(k.t_ms - t) <= SAME_MS);

const within = (v: number) => Math.min(1, Math.max(0, v));

/** What the chosen thing shows on picture `index`, keyframed or found. */
export function shownValue(data: SegmentData, index: number, target: Target): number[] | null {
  if (target.kind === "ball") {
    const b = data.balls.get(index);
    return b ? [b.x, b.y] : null;
  }
  const b = boxesAt(data, index).find((b) => b.person === target.person);
  return b ? [b.x1, b.y1, b.x2, b.y2] : null;
}

/**
 * What pressing at `p` starts, or a player it chooses instead. `near` is how
 * close to a corner counts, as fractions across and down.
 */
export function press(
  data: SegmentData,
  index: number,
  target: Target,
  p: [number, number],
  near: [number, number],
  players: (b: Box) => boolean,
): Drag | null {
  const t = data.times[index];
  const base = { t, from: p, moved: false, sides: [false, false, false, false] as Drag["sides"] };
  if (target.kind === "ball") return { ...base, person: null, mode: "ball", at: [...p], was: [...p] };
  const all = boxesAt(data, index).filter(players);
  const boxOf = (b: Box) => [b.x1, b.y1, b.x2, b.y2];
  const inside = (b: Box) => p[0] >= b.x1 - near[0] && p[0] <= b.x2 + near[0] && p[1] >= b.y1 - near[1] && p[1] <= b.y2 + near[1];
  const mine = all.find((b) => b.person === target.person);
  if (mine && inside(mine)) {
    const sides: Drag["sides"] = [Math.abs(p[0] - mine.x1) <= near[0], Math.abs(p[1] - mine.y1) <= near[1], Math.abs(p[0] - mine.x2) <= near[0], Math.abs(p[1] - mine.y2) <= near[1]];
    const corner = (sides[0] || sides[2]) && (sides[1] || sides[3]);
    return { ...base, sides, person: target.person, mode: corner ? "resize" : "move", at: boxOf(mine), was: boxOf(mine) };
  }
  // The smallest box there is the nearest to what was meant.
  const hit = all.filter(inside).sort((a, b) => (a.x2 - a.x1) * (a.y2 - a.y1) - (b.x2 - b.x1) * (b.y2 - b.y1))[0];
  if (hit) return { ...base, person: hit.person, mode: "move", at: boxOf(hit), was: boxOf(hit) };
  if (target.person === null || mine) return null;
  return { ...base, person: target.person, mode: "draw", at: [p[0], p[1], p[0], p[1]], was: [] };
}

/** The drag with the pointer now at `p`. */
export function move(d: Drag, p: [number, number]): Drag {
  const [dx, dy] = [p[0] - d.from[0], p[1] - d.from[1]];
  const moved = d.moved || Math.hypot(dx, dy) > 0.003;
  if (!moved) return d;
  let at = d.at;
  if (d.mode === "ball") at = [within(p[0]), within(p[1])];
  else if (d.mode === "draw") at = [within(Math.min(d.from[0], p[0])), within(Math.min(d.from[1], p[1])), within(Math.max(d.from[0], p[0])), within(Math.max(d.from[1], p[1]))];
  else if (d.mode === "move") {
    const [w, h] = [d.was[2] - d.was[0], d.was[3] - d.was[1]];
    const x = Math.min(1 - w, Math.max(0, d.was[0] + dx));
    const y = Math.min(1 - h, Math.max(0, d.was[1] + dy));
    at = [x, y, x + w, y + h];
  } else {
    const [x1, y1, x2, y2] = d.was.map((v, i) => (d.sides[i] ? within(v + (i % 2 ? dy : dx)) : v));
    at = [Math.min(x1, x2), Math.min(y1, y2), Math.max(x1, x2), Math.max(y1, y2)];
  }
  return { ...d, at, moved };
}

/** What letting go keeps, or nothing if it only chose a player. */
export function kept(d: Drag, list: Key[]): number[] | null {
  if (d.mode === "ball") return d.at;
  if (d.mode === "draw") {
    // A click rather than a drag puts a box of their usual size on their feet.
    if (!d.moved || d.at[3] - d.at[1] < 0.02) {
      const last = list[list.length - 1]?.at;
      const [w, h] = last ? [last[2] - last[0], last[3] - last[1]] : [0.05, 0.22];
      const [x, y] = d.from;
      return [within(x - w / 2), within(y - h), within(x + w / 2), within(y)];
    }
    return d.at;
  }
  return d.moved ? d.at : null;
}

const diamond = (g: CanvasRenderingContext2D, x: number, y: number, r: number, filled: boolean) => {
  g.beginPath();
  g.moveTo(x, y - r);
  g.lineTo(x + r, y);
  g.lineTo(x, y + r);
  g.lineTo(x - r, y);
  g.closePath();
  g.fillStyle = filled ? "#4ade80" : "rgba(0,0,0,0.6)";
  g.fill();
  g.stroke();
};

/** Where a ball or box is marked: the ball itself, or the middle of the box's foot. */
const mark = (at: number[]) => (at.length === 2 ? [at[0], at[1]] : [(at[0] + at[2]) / 2, at[3]]);

/**
 * The chosen thing's path through the keyframed pictures either side of this
 * one, a diamond at each keyframe, and the handle to drag.
 */
export function drawKeyframes(
  g: CanvasRenderingContext2D,
  data: SegmentData,
  index: number,
  target: Target,
  list: Key[],
  drag: Drag | null,
  scale: number,
) {
  const { width: W, height: H } = g.canvas;
  const now = data.times[index];
  const joined = (t: number) => list.some((k, i) => i > 0 && list[i - 1].t_ms <= t && t <= k.t_ms && k.t_ms - list[i - 1].t_ms <= SPAN_MS);
  g.lineWidth = 2 * scale;
  g.strokeStyle = "#4ade80";
  g.setLineDash([4 * scale, 4 * scale]);
  g.beginPath();
  let down = false;
  for (let i = 0; i < data.times.length; i++) {
    const t = data.times[i];
    if (Math.abs(t - now) > 5000 || !joined(t)) {
      down = false;
      continue;
    }
    const value = shownValue(data, i, target);
    if (!value) continue;
    const [x, y] = mark(value);
    if (down) g.lineTo(x * W, y * H);
    else g.moveTo(x * W, y * H);
    down = true;
  }
  g.stroke();
  g.setLineDash([]);
  const here = keyAt(list, now);
  for (const k of list) {
    if (Math.abs(k.t_ms - now) > 5000) continue;
    const [x, y] = mark(k.at);
    diamond(g, x * W, y * H, (k === here ? 8 : 5) * scale, k === here);
  }
  const value = drag?.at ?? shownValue(data, index, target);
  if (!value) return;
  g.strokeStyle = "#4ade80";
  g.lineWidth = 2.5 * scale;
  if (value.length === 2) {
    g.beginPath();
    g.arc(value[0] * W, value[1] * H, 15 * scale, 0, 7);
    g.stroke();
    return;
  }
  const [x1, y1, x2, y2] = [value[0] * W, value[1] * H, value[2] * W, value[3] * H];
  g.strokeRect(x1, y1, x2 - x1, y2 - y1);
  g.fillStyle = "#4ade80";
  for (const [x, y] of [[x1, y1], [x2, y1], [x1, y2], [x2, y2]]) g.fillRect(x - 4 * scale, y - 4 * scale, 8 * scale, 8 * scale);
}
