// An attack through time, this one and the better one, for its graphs: how
// hard they sped up and how fast they came in, how high their feet were, and
// how fast the hitting hand went. Times are in seconds from the ball being hit.

import type { Timing } from "../bindings/Timing";
import type { Trace } from "../bindings/Trace";
import { distance, pace, push } from "../units";

/** What each point holds after its time. */
const HELD = { speed: 1, push: 2, feet: 3, hand: 4 } as const;
export type Of = keyof typeof HELD;
export type Part = "run" | "jump";

/** The points of one line between two times. */
export const between = (trace: Trace, of: Of, from: number, to: number): [number, number][] =>
  trace.points.filter(p => p[0] >= from - 1e-6 && p[0] <= to + 1e-6).map(p => [p[0], p[HELD[of]]]);

/** The value at a time, between the points either side of it; nothing before the first or after the last. */
export function valueAt(trace: Trace, of: Of, t: number): number | null {
  const p = trace.points, k = HELD[of];
  const i = p.findIndex(x => x[0] >= t);
  if (i < 0 || (i === 0 && p[0][0] > t + 1e-6)) return null;
  if (i === 0) return p[0][k];
  const [a, b] = [p[i - 1], p[i]];
  return a[k] + (b[k] - a[k]) * (t - a[0]) / (b[0] - a[0] || 1);
}

/** The highest of a line between two times, and when. */
export function most(trace: Trace, of: Of, from: number, to: number): [number, number] | null {
  return between(trace, of, from, to).reduce<[number, number] | null>((a, b) => (a && a[1] >= b[1] ? a : b), null);
}

/** Round numbers from just under `low` to just over `high`, about `about` of them. */
export function ticks(low: number, high: number, about = 4): number[] {
  const rough = Math.max(1e-6, high - low) / about;
  const ten = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].find(m => m * ten >= rough - 1e-9)! * ten;
  const first = Math.floor(low / step + 1e-6), last = Math.ceil(high / step - 1e-6);
  return Array.from({ length: last - first + 1 }, (_, i) => (first + i) * step);
}

/** From when to when each graph runs, for both lines. The run-up goes on to the hit, though each line stops as they leave the floor: from there on they can't speed up. */
export function spanOf(part: Part, timing: Timing): [number, number] {
  const both = [timing.better, ...(timing.real ? [timing.real] : [])];
  return part === "run"
    ? [Math.min(...both.map(t => t.go)) - 0.05, 0]
    : [Math.min(...both.map(t => t.takeoff)) - 0.25, Math.max(...both.map(t => t.landing)) + 0.05];
}
/** And from when to when one line is drawn: the run-up from starting in, as what they did while waiting isn't part of it. */
export const drawn = (part: Part, trace: Trace, [from, to]: [number, number]): [number, number] => (part === "run" ? [trace.go, trace.takeoff] : [from, to]);

/** The moment on each line that is marked. */
export const marked = (of: Of, trace: Trace): number => (of === "feet" ? trace.top : of === "hand" ? trace.swing : trace.takeoff);

export const when = (t: number) => (Math.abs(t) < 0.005 ? "at the hit" : `${Math.abs(t).toFixed(2)} s ${t < 0 ? "before" : "after"}`);
export const written: Record<Of, (v: number) => string> = { speed: pace, hand: pace, push, feet: v => distance(v, 2) };

/** What there is to compare, in the order it happens. */
export function moments(part: Part, timing: Timing): { name: string; real: string | null; better: string }[] {
  const at = (t: [number, number] | null, of: Of) => (t ? `${written[of](t[1])}, ${when(t[0])}` : "–");
  const rows: [string, (t: Trace) => string][] = part === "run"
    ? [
      ["Ball set", t => when(t.set)],
      ["Starts in", t => when(t.go)],
      ["Speeds up hardest", t => at(most(t, "push", t.go, t.takeoff), "push")],
      ["Fastest", t => at([t.fastest_at, t.fastest], "speed")],
      ["Going into the jump", t => pace(t.plant_speed)],
      ["Leaves the floor", t => when(t.takeoff)],
    ]
    : [
      ["Leaves the floor", t => when(t.takeoff)],
      ["Top of the jump", t => when(t.top)],
      ["Feet off the floor", t => written.feet(most(t, "feet", t.takeoff, t.landing)?.[1] ?? t.jump)],
      ["Hand fastest", t => at([t.swing, valueAt(t, "hand", t.swing) ?? 0], "hand")],
    ];
  return rows.map(([name, say]) => ({ name, real: timing.real && say(timing.real), better: say(timing.better) }));
}
