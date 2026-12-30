/** Moments to put in a playlist or a video: how long each is, and what it is called. */
import { ACTIONS, type Moment } from "./actionFilter";
import type { Clip } from "./bindings/Clip";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Shot } from "./bindings/Shot";
import { label } from "./overlay";

const shot = (video: number, from: number, to: number, title: string): Shot => ({ video, from_ms: Math.max(0, Math.round(from)), to_ms: Math.round(to), title });

/** A rally, from just before the serve until just after the ball is down. `n` counts from 1. */
export const rallyShot = (video: number, r: Rally, n: number, team: (n: number) => string) =>
  shot(video, r.from_ms - 1000, r.to_ms + 1500, `Rally ${n}${r.void || !r.won ? "" : ` · ${team(r.won)} won`}`);

/** One touch, with the play into and out of it. */
export function actionShot(video: number, m: Moment, people: Person[], team: (n: number) => string) {
  const who = people.find((p) => p.id === m.touch.person);
  const what = ACTIONS.find(([a]) => a === m.touch.action)?.[1] ?? m.touch.action;
  const by = who ? label(who) : m.team ? team(m.team) : "";
  return shot(video, m.touch.t_ms - 2000, m.touch.t_ms + 2500, by ? `${what} · ${by}` : what);
}

/** The stretch around a moment nothing was found at. */
export const hereShot = (video: number, ms: number) => shot(video, ms - 4000, ms + 4000, "");

export const clipShots = (clips: Clip[], title: string): Shot[] => clips.map((c) => ({ ...c, title }));

/**
 * The moments, each longer by `before` and `after` ms. With `join`, one that runs into the next is
 * made one with it, so that the same play isn't shown twice.
 */
export function widened(shots: Shot[], before: number, after: number, join: boolean): Shot[] {
  const out: Shot[] = [];
  for (const s of shots) {
    const now = { ...s, from_ms: Math.max(0, s.from_ms - before), to_ms: s.to_ms + after };
    const last = out[out.length - 1];
    if (join && last && last.video === now.video && now.from_ms >= last.from_ms && now.from_ms <= last.to_ms) {
      last.to_ms = Math.max(last.to_ms, now.to_ms);
      if (now.title && !last.title.split(", ").includes(now.title)) last.title = [last.title, now.title].filter(Boolean).join(", ");
    } else out.push(now);
  }
  return out;
}

export const length = (shots: Shot[]) => shots.reduce((all, s) => all + s.to_ms - s.from_ms, 0) / 1000;
