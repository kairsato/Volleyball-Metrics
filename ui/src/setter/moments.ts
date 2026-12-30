// What a play is up to at a moment: which touch it is on, and how quick the
// ball is. Shared by the drawings over the video and the 3D views, so that
// they say the same.

import type { Play } from "../bindings/Play";

export type Touch = "receive" | "set" | "attack";
type Ball = Play["set"]["ball"];

/** How long before the setter and the hitter meet the ball the play is on their touch. */
export const LEAD = { set: 450, attack: 500 };

/** The touch being made at `ms`, or about to be. A quick ball is half its flight
 *  the touch that sent it, or a quick set would be over as it was made. */
export function touchAt(p: Play, ms: number): Touch {
  const turn = (before: number, next: number, lead: number) => Math.max(next - lead, (before + next) / 2);
  if (p.attack && ms >= turn(p.set.t_ms, p.attack.t_ms, LEAD.attack)) return "attack";
  if (!p.receive || ms >= turn(p.receive.t_ms, p.set.t_ms, LEAD.set)) return "set";
  return "receive";
}

/** How much of the court the map shows: as the play needs, all of it, or only
 *  the side of the team whose play it is. */
export type Cover = "auto" | "court" | "side";

/** Whether the map shows only the team's side during `touch`. Left to the play, it does as they set. */
export const sideOnly = (cover: Cover, touch: Touch) => cover === "side" || (cover === "auto" && touch === "set");

/** Shown this long where the hit before or after a touch wasn't seen. */
const UNSEEN_MS = { before: 1500, after: 1000 };

/** Each part of the play, from the ball being hit to them to it being hit
 *  again or coming down, and the touch it is timed from. */
export function spans(p: Play): Record<"overview" | Touch, { from: number; to: number; at: number; name: string }> {
  const s = p.set, r = p.receive, a = p.attack;
  const struck = r ? r.struck?.t_ms ?? r.t_ms - UNSEEN_MS.before : null;
  const passed = r?.t_ms ?? s.scene.pass_ms ?? s.t_ms - UNSEEN_MS.before;
  const hit = a?.t_ms ?? s.arrival_ms ?? s.t_ms + UNSEEN_MS.after;
  const down = a ? a.landed_ms ?? a.t_ms + UNSEEN_MS.after : hit;
  const set = { at: s.t_ms, name: "the set" };
  return {
    overview: { from: struck ?? passed, to: down, ...set },
    receive: r ? { from: struck!, to: s.t_ms, at: r.t_ms, name: "the receive" } : { from: passed, to: s.t_ms, ...set },
    set: { from: passed, to: hit, ...set },
    attack: a ? { from: s.t_ms, to: down, at: a.t_ms, name: "the attack" } : { from: s.t_ms, to: hit, ...set },
  };
}

/** A stretch of the ball's way from one touch to the next, by the touch that sent it. */
export type Flight = "incoming" | Touch;
/** One flight, real or the better play's: when the ball is in it, where it
 *  goes, and which touches' tabs it belongs in. */
export type Flown = { flight: Flight; better: boolean; from: number; to: number; path: Ball; touches: Touch[] };

const ALL: Touch[] = ["receive", "set", "attack"];

/** Every flight of the play, the real ones first and in order. */
export function flights(p: Play): Flown[] {
  const s = p.set, r = p.receive, a = p.attack;
  const seenTo = s.ball.length ? s.ball[s.ball.length - 1][0] : -Infinity;
  const real = (flight: Flight, from: number, to: number): Flown =>
    ({ flight, better: false, from, to: Math.min(to, seenTo), path: s.ball.filter(b => b[0] >= from && b[0] <= to), touches: ALL });
  const better = (flight: Flight, path: Ball, touches: Touch[], until = Infinity): Flown =>
    ({ flight, better: true, from: path[0]?.[0] ?? 0, to: Math.min(until, path[path.length - 1]?.[0] ?? 0), path, touches });
  return [
    ...(r ? [real("incoming", r.struck?.t_ms ?? p.from_ms, r.t_ms), real("receive", r.t_ms, s.t_ms)]
      : [real("incoming", s.scene.pass_ms ?? p.from_ms, s.t_ms)]),
    real("set", s.t_ms, a?.t_ms ?? s.arrival_ms ?? s.t_ms + 1500),
    ...(a ? [real("attack", a.t_ms, a.landed_ms ?? a.t_ms + 900)] : []),
    // The real set is played whatever the better pass does, so that ends there.
    ...(r ? [better("receive", r.ideal, ["receive"], s.t_ms)] : []),
    better("set", s.ideal, ["set", "attack"]),
    ...(a ? [better("attack", a.ideal, ["attack"])] : []),
  ];
}

/** Whether the ball is in this flight at `ms`: never in two real ones at once. */
export const flying = (f: Flown, ms: number) => f.path.length > 1 && ms >= f.from && ms < f.to;

/** The real flight the ball is in at `ms`, or was in last; before the first, that one. Null with no play. */
export function flightAt(all: Flown[], ms: number): Flight | null {
  const real = all.filter(f => !f.better);
  return (real.filter(f => f.from <= ms).pop() ?? real[0])?.flight ?? null;
}

/** When each touch of the play was, in order. */
function touches(p: Play) {
  return [p.receive?.struck?.t_ms, p.receive?.t_ms, p.set.t_ms, p.attack?.t_ms, p.attack?.landed_ms]
    .filter((t): t is number => t != null).sort((a, b) => a - b);
}

/** Where the ball was at `ms`, or null outside its flight. */
export function ballSeen(ball: Ball, ms: number): [number, number, number] | null {
  if (!ball.length || !(ms >= ball[0][0] && ms <= ball[ball.length - 1][0])) return null;
  let lo = 0, hi = ball.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (ball[mid][0] <= ms) lo = mid;
    else hi = mid;
  }
  const [a, b] = [ball[lo], ball[hi]];
  const u = b[0] === a[0] ? 0 : Math.min(1, (ms - a[0]) / (b[0] - a[0]));
  return [0, 1, 2].map(i => a[1][i] + (b[1][i] - a[1][i]) * u) as [number, number, number];
}

/** How quick the ball is at `ms`, in metres a second, measured over up to a
 *  tenth of a second of the flight it is on: never across a touch, where it
 *  turns. Null where it wasn't seen. */
export function ballSpeed(p: Play, ms: number): number | null {
  const marks = touches(p);
  const from = Math.max(-Infinity, ...marks.filter(t => t <= ms)), to = Math.min(Infinity, ...marks.filter(t => t > ms));
  // Whole at the touch itself: what it left at.
  let a = Math.max(ms - 50, from + 10), b = Math.min(ms + 50, to - 10);
  if (b - a < 60) [a, b] = ms - from < to - ms ? [from + 10, Math.min(from + 90, to - 10)] : [Math.max(to - 90, from + 10), to - 10];
  if (!(b - a >= 30)) return null;
  const [q, r] = [ballSeen(p.set.ball, a), ballSeen(p.set.ball, b)];
  return q && r ? Math.hypot(r[0] - q[0], r[1] - q[1], r[2] - q[2]) / ((b - a) / 1000) : null;
}
