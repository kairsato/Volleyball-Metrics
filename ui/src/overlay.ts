/** Decoding a segment's tracks and drawing them over the picture. */
import type { CourtLines } from "./bindings/CourtLines";
import type { Rally } from "./bindings/Rally";
import type { Touch } from "./bindings/Touch";
import { pace } from "./units";

export type Ball = { x: number; y: number; votes: number; estimated: boolean };
export type Box = { x1: number; y1: number; x2: number; y2: number; person: number; sure: number; filled: boolean; predicted: boolean };
/** What is known about a person, enough to draw their box. */
export type Known = { id: number; name: string | null; team: number; player: boolean };

/** Below this the name is a guess, and is shown as one. */
const GUESS = 40;
export const colour = (p: Known) => (!p.player ? "#9aa0a8" : p.team === 2 ? "#ff8fd0" : "#38e1ff");
export const label = (p: Known) => p.name ?? `#${p.id}`;
export type SegmentData = {
  times: Float64Array;
  balls: Map<number, Ball>;
  people: Map<number, Box[]>;
  /** How long a box stays up. */
  holdMs: number;
};
export type Layers = { ball: boolean; trail: boolean; players: boolean; zones: boolean; actions: boolean };

const TRAIL_MS = 500;
/** Players are looked for about 12 times a second, so a box is at most this old. */
const PLAYER_HOLD_MS = 100;

/** The layout is described beside the `tracks` command in the app. */
export function parseSegment(buffer: ArrayBuffer): SegmentData {
  const [frames, balls, people, hold] = new Uint32Array(buffer, 0, 4);
  const times = new Float64Array(buffer, 16, frames);
  const floats = new Float32Array(buffer, 16 + frames * 8);
  const out: SegmentData = { times, balls: new Map(), people: new Map(), holdMs: hold || PLAYER_HOLD_MS };
  for (let i = 0; i < balls; i++) {
    const [frame, x, y, votes, estimated] = floats.subarray(i * 6, i * 6 + 6);
    out.balls.set(frame, { x, y, votes, estimated: estimated > 0 });
  }
  for (let i = 0; i < people; i++) {
    const at = balls * 6 + i * 8;
    const [frame, x1, y1, x2, y2, score, person, sure] = floats.subarray(at, at + 8);
    const list = out.people.get(frame) ?? [];
    // A score below zero marks a box filled in between sightings, and one of -2
    // a guess at where someone unseen is.
    list.push({ x1, y1, x2, y2, person, sure, filled: score < 0, predicted: score < -1.5 });
    out.people.set(frame, list);
  }
  return out;
}

/** The boxes shown on picture `index`: those of the newest look no older than a box stays up. */
export function boxesAt(data: SegmentData, index: number): Box[] {
  const now = data.times[index];
  for (let i = index; i >= 0 && now - data.times[i] <= data.holdMs; i--) {
    const boxes = data.people.get(i);
    if (boxes) return boxes;
  }
  return [];
}

/** The picture whose time is closest to `ms`. */
export function nearest(times: Float64Array, ms: number): number {
  let lo = 0;
  let hi = times.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (times[mid] < ms) lo = mid + 1;
    else hi = mid;
  }
  return lo > 0 && ms - times[lo - 1] <= times[lo] - ms ? lo - 1 : lo;
}

/** The court's lines and zone numbers, as the camera sees them. */
export function drawCourt(g: CanvasRenderingContext2D, court: CourtLines, scale: number) {
  const { width: W, height: H } = g.canvas;
  g.strokeStyle = "rgba(255,255,255,0.7)";
  g.lineWidth = 1.5 * scale;
  for (const line of court.lines) {
    g.beginPath();
    line.forEach(([x, y], i) => (i ? g.lineTo(x * W, y * H) : g.moveTo(x * W, y * H)));
    g.stroke();
  }
  g.font = `600 ${13 * scale}px system-ui, sans-serif`;
  g.textAlign = "center";
  g.textBaseline = "middle";
  for (const [zone, [x, y]] of court.zones) {
    g.fillStyle = "rgba(0,0,0,0.55)";
    g.beginPath();
    g.arc(x * W, y * H, 10 * scale, 0, 7);
    g.fill();
    g.fillStyle = "#fff";
    g.fillText(String(zone), x * W, y * H);
  }
  g.textAlign = "start";
}

/** How long a touch's label stays up. */
const LABEL_MS = 700;

/** What each touch was, beside where it happened, with its speed if one was fitted. */
export function drawActions(
  g: CanvasRenderingContext2D,
  rallies: Rally[],
  ms: number,
  scale: number,
  /** Leaves out touches the viewer has filtered away. */
  keep: (t: Touch, r: Rally) => boolean = () => true,
) {
  const { width: W, height: H } = g.canvas;
  g.font = `600 ${13 * scale}px system-ui, sans-serif`;
  g.textBaseline = "middle";
  for (const r of rallies) {
    if (r.void || ms < r.from_ms - LABEL_MS || ms > r.to_ms + LABEL_MS) continue;
    for (const t of r.touches) {
      if (ms < t.t_ms || ms > t.t_ms + LABEL_MS || !keep(t, r)) continue;
      const action = t.action.replace("_", " ");
      let text = action[0].toUpperCase() + action.slice(1) + (t.sure < 0.5 ? " ?" : "");
      if (t.flight && (t.action === "serve" || t.action === "attack")) {
        text += ` ≈ ${pace(t.flight.speed_mps.mid)}`;
      }
      const wide = g.measureText(text).width + 10 * scale;
      const x = Math.min(W - wide, t.x * W + 16 * scale);
      const y = Math.max(10 * scale, t.y * H - 16 * scale);
      g.fillStyle = "rgba(0,0,0,0.7)";
      g.fillRect(x, y - 10 * scale, wide, 20 * scale);
      g.fillStyle = "#ffd84d";
      g.fillText(text, x + 5 * scale, y);
    }
  }
}

/** When the ball is in play, in ms: from the start of a rally to its end. */
export type Play = [from: number, to: number];
const ALWAYS: Play = [-Infinity, Infinity];

/**
 * The rally a moment is in, or none between rallies. As long as it isn't known where they are,
 * everything counts as one.
 */
export function playAt(rallies: Rally[], ms: number, known = rallies.length > 0): Play | null {
  if (!known) return ALWAYS;
  const r = rallies.find((r) => !r.void && ms >= r.from_ms && ms <= r.to_ms);
  return r ? [r.from_ms, r.to_ms] : null;
}

/**
 * Draws what was found in picture `index`. A ball position filled in across a
 * short gap is drawn dashed, so that it isn't taken for one that was seen.
 */
export function draw(
  g: CanvasRenderingContext2D,
  data: SegmentData,
  index: number,
  layers: Layers,
  scale: number,
  known: Map<number, Known>,
  /** Teams whose players aren't boxed. */
  ignored: (team: number) => boolean = () => false,
  /** The rally it is in. Outside one the ball isn't drawn, nor where it was before one. */
  play: Play | null = ALWAYS,
) {
  const { width: W, height: H } = g.canvas;
  const now = data.times[index];

  if (layers.players) {
    g.lineWidth = 1.5 * scale;
    g.font = `600 ${12 * scale}px system-ui, sans-serif`;
    g.textBaseline = "bottom";
    for (const b of boxesAt(data, index)) {
      const who = known.get(b.person);
      // Once people are told apart, only those playing are marked.
      if (known.size > 0 && (!who?.player || ignored(who.team))) continue;
      g.strokeStyle = who ? colour(who) : "#38e1ff";
      const guess = who !== undefined && b.sure < GUESS;
      g.globalAlpha = b.predicted ? 0.55 : 1;
      g.setLineDash(b.filled ? [1.5 * scale, 3 * scale] : guess ? [4 * scale, 4 * scale] : []);
      g.strokeRect(b.x1 * W, b.y1 * H, (b.x2 - b.x1) * W, (b.y2 - b.y1) * H);
      if (!who) continue;
      const text = label(who) + (guess ? " ?" : "");
      const wide = g.measureText(text).width + 6 * scale;
      g.fillStyle = "rgba(0,0,0,0.65)";
      g.fillRect(b.x1 * W, b.y1 * H - 15 * scale, wide, 15 * scale);
      g.fillStyle = colour(who);
      g.fillText(text, b.x1 * W + 3 * scale, b.y1 * H - 1 * scale);
    }
    g.globalAlpha = 1;
    g.setLineDash([]);
  }
  if (layers.trail && play) {
    g.fillStyle = "#ffd84d";
    for (let i = index - 1; i >= 0 && now - data.times[i] <= TRAIL_MS && data.times[i] >= play[0]; i--) {
      const b = data.balls.get(i);
      if (!b) continue;
      g.globalAlpha = 1 - (now - data.times[i]) / TRAIL_MS;
      g.beginPath();
      g.arc(b.x * W, b.y * H, 3 * scale, 0, 7);
      g.fill();
    }
    g.globalAlpha = 1;
  }
  const ball = layers.ball && play ? data.balls.get(index) : undefined;
  if (ball) {
    g.beginPath();
    g.arc(ball.x * W, ball.y * H, 11 * scale, 0, 7);
    g.lineWidth = 5 * scale;
    g.strokeStyle = "#000";
    g.stroke();
    g.lineWidth = 2.5 * scale;
    g.strokeStyle = "#ffd84d";
    g.setLineDash(ball.estimated ? [5 * scale, 4 * scale] : []);
    g.stroke();
    g.setLineDash([]);
  }
}
