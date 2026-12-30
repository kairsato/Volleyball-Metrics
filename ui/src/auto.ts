/** Auto play: the rallies or actions listed play one after another, leaving out what is between them. */
import type { Moment } from "./actionFilter";
import type { Rally } from "./bindings/Rally";
import { partAt } from "./group";

/** A part of the match to play, in ms on its timeline. */
export type Stretch = { from: number; to: number };

/** The picture shown for a moment can be the one before it, which is still that moment. */
const SLACK_MS = 200;

/** From `from` to `to`, as far as the video that `ms` is in goes. */
function within(begins: number[], length: number, ms: number, from: number, to: number): Stretch {
  const n = partAt(begins, ms);
  return { from: Math.max(begins[n], from), to: Math.min(begins[n + 1] ?? length, to) };
}

/** What is played of each rally that counts. `begins` is where each video of the match starts. */
export const rallyStretches = (rallies: Rally[], begins: number[], length: number): Stretch[] =>
  rallies.filter((r) => !r.void).map((r) => within(begins, length, r.from_ms, r.from_ms - 1000, r.to_ms + 2000));

/** How long an action goes on being shown after the ball was touched. */
export const ACTION_AFTER_MS = 2500;
/** What is played of each action: the play into and out of it, as in a playlist. */
export const actionStretches = (moments: Moment[], begins: number[], length: number): Stretch[] =>
  moments.map(({ touch: { t_ms } }) => within(begins, length, t_ms, t_ms - 2000, t_ms + ACTION_AFTER_MS));

/** Whether a moment is in any of them. */
export const covers = (list: Stretch[], ms: number) => list.some((s) => ms >= s.from - SLACK_MS && ms < s.to);

/** The first that starts after a moment. */
export const following = (list: Stretch[], ms: number) => list.find((s) => s.from > ms);
