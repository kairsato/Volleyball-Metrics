// What there is to learn from one touch, in the order to take it in: what to
// work on first, everything checked in the order it happens, and this time
// against the better play. In metres, as the analyser writes; shown with `said`.

import type { Check } from "../bindings/Check";
import type { Play } from "../bindings/Play";
import type { Stat } from "../bindings/Stat";
import { ballSeen, type Touch } from "./moments";

/** The parts of a touch, each depending on the one before it. */
export type Stage = "there" | "contact" | "result";
export const STAGES: [Stage, string][] = [["there", "Getting there"], ["contact", "At the ball"], ["result", "Where it went"]];
/** Which part each check is about, in the order they happen: the feet stop, then the hands come up. */
const STAGE_OF: Record<Touch, Record<string, Stage>> = {
  receive: { in_time: "there", platform: "contact", height: "contact", to_target: "result" },
  set: {
    still: "there", hands_early: "there", square: "contact", above_forehead: "contact", legs: "contact", push: "contact",
    height: "result", hitter_time: "result", off_net: "result", along_net: "result",
  },
  attack: { approach: "there", hit_spot: "there", jump_timing: "contact", high: "contact", open_court: "result" },
};
const stageOf = (touch: Touch, c: Check): Stage => STAGE_OF[touch][c.key] ?? "contact";

/** Missed by less than this share of what matters, it only just missed. */
const NEARLY = 0.25;
export type Mark = "fix" | "nearly" | "good" | "unseen";
export const markOf = (c: Check): Mark => (c.verdict === "fix" && c.miss != null && c.miss < NEARLY ? "nearly" : c.verdict);

const MARKS: Mark[] = ["fix", "nearly", "good", "unseen"];
/** What is clearly out before what only just missed, the furthest out first, and as far out as each other, in the order they happen. */
const worst = (touch: Touch) => (a: Check, b: Check) => {
  const order = Object.keys(STAGE_OF[touch]);
  return MARKS.indexOf(markOf(a)) - MARKS.indexOf(markOf(b)) || (b.miss ?? 1) - (a.miss ?? 1) || order.indexOf(a.key) - order.indexOf(b.key);
};

/** What to work on, in order: what is clearly out, the earliest part of the
 *  touch first, as the rest follows from it; then what only just missed. */
export function fixesOf(touch: Touch, checks: Check[]): Check[] {
  const place = (c: Check) => STAGES.findIndex(s => s[0] === stageOf(touch, c)) + (markOf(c) === "nearly" ? STAGES.length : 0);
  return checks.filter(c => c.verdict === "fix").sort((a, b) => place(a) - place(b) || worst(touch)(a, b));
}

/** Everything checked, by the part of the touch it is about; parts with nothing checked are left out. */
export function stagesOf(touch: Touch, checks: Check[]): { stage: Stage; name: string; checks: Check[] }[] {
  return STAGES.map(([stage, name]) => ({ stage, name, checks: checks.filter(c => stageOf(touch, c) === stage).sort(worst(touch)) }))
    .filter(s => s.checks.length > 0);
}

export function tally(checks: Check[]): Record<Mark, number> {
  const out = { fix: 0, nearly: 0, good: 0, unseen: 0 };
  for (const c of checks) out[markOf(c)]++;
  return out;
}

/** How much each part of a touch counts towards its score. Where it went counts
 *  most: it is what the other two are for. */
const COUNTS: Record<Stage, number> = { there: 30, contact: 30, result: 40 };
/** What something only just past its limit still earns, of the 1 that good does; nothing as far out as matters. */
const JUST = 0.7;
const earned = (c: Check) => (c.verdict === "good" ? 1 : JUST * (1 - Math.min(1, c.miss ?? 0.5)));

export type Standing = "good" | "fair" | "poor";
export const standingOf = (score: number): Standing => (score >= 75 ? "good" : score >= 50 ? "fair" : "poor");

/** How well a touch went, out of 100, whole and part by part. `rough`: less than half of it could be judged. */
export type Scored = { touch: Touch; score: number; parts: { stage: Stage; name: string; score: number }[]; judged: number; of: number; rough: boolean };

/** A touch's score, from everything that could be judged; nothing with less than two things judged. */
export function scoreOf(touch: Touch, checks: Check[]): Scored | null {
  const seen = checks.filter(c => c.verdict !== "unseen");
  if (seen.length < 2) return null;
  const exact = stagesOf(touch, seen).map(s => ({ stage: s.stage, name: s.name, of: 100 * s.checks.reduce((n, c) => n + earned(c), 0) / s.checks.length }));
  const all = exact.reduce((n, p) => n + COUNTS[p.stage], 0);
  return {
    touch, judged: seen.length, of: checks.length, rough: 2 * seen.length < checks.length,
    score: Math.round(exact.reduce((n, p) => n + p.of * COUNTS[p.stage], 0) / all),
    parts: exact.map(p => ({ stage: p.stage, name: p.name, score: Math.round(p.of) })),
  };
}

/** Each touch of a play that could be scored, in the order they were made. */
export function scoresOf(play: Play): Scored[] {
  return ([["receive", play.receive?.checks], ["set", play.set.checks], ["attack", play.attack?.checks]] as [Touch, Check[] | undefined][])
    .flatMap(([touch, checks]) => scoreOf(touch, checks ?? []) ?? []);
}

/** As near as this many points, two touches went as well as each other. */
const LEVEL = 5;
/** Which touch has the most to gain, its weakest part, and any other about as low; nothing when all of them
 *  went well. A rough score is too little to choose by. */
export function weakest(all: Scored[]): { touch: Touch; score: number; part: string; level: Touch[] } | null {
  const scores = all.filter(s => !s.rough);
  // The first of the lowest: what comes after rests on it.
  const low = scores.reduce<Scored | null>((a, b) => (a && a.score <= b.score ? a : b), null);
  if (!low || low.score >= 75) return null;
  const part = low.parts.reduce((a, b) => (a.score <= b.score ? a : b));
  return { touch: low.touch, score: low.score, part: part.name, level: scores.filter(s => s !== low && s.score - low.score <= LEVEL).map(s => s.touch) };
}

/** One thing as it was and as the better play has it. `outcome`: what it led to, not what they did. */
export type Row = { key: string; name: string; real: string; better: string; outcome: boolean };

const metres = (v: number) => `${v.toFixed(2)} m`;
const seconds = (v: number) => `${v.toFixed(2)} s`;
const percent = (v: number) => `${Math.round(v * 100)}%`;
/** In place of the better one, where they did as well or better themselves. */
export const AS_GOOD = "as good already";
/** How far off the net, for the team on `side`. */
const offNet = (p: number[], side: number) => (p[1] - 9) * side;

/** This time against the better play. Only what was measured this time is said. */
export function versus(play: Play, touch: Touch): Row[] {
  const s = play.set, r = play.receive, a = play.attack;
  const out: Row[] = [];
  const add = (key: string, name: string, real: string | null | undefined, better: string | null | undefined, outcome = false) => {
    if (real && better) out.push({ key, name, real, better, outcome });
  };
  if (touch === "receive") {
    if (!r) return out;
    const stat = (key: string) => r.stats.find(x => x.key === key);
    // Not scored when the ball or the hands were misread: then it isn't known.
    if (stat("height")?.score != null) add("met", "Ball met", `${metres(r.played![2])} up`, `${metres(r.contact[2])} up`);
    if (r.ideal.length) {
      add("target", "Pass from the setter's target", r.went && metres(Math.hypot(r.went[0] - r.target[0], r.went[1] - r.target[1])), "on it", true);
      add("rating", "Pass rating", stat("rating")?.value, "3 of 3", true);
    }
    return out;
  }
  if (touch === "set") {
    const c = s.scene;
    const measured = (key: string) => s.measures.find(m => m.key === key)?.value;
    const said = (key: string, how: (v: number) => string) => { const v = measured(key); return v == null ? null : how(v); };
    // With no better place to be in time than where they were, there is no better way of getting there.
    if (c.pass_ms != null && c.reach !== "late" && c.reach !== "held") {
      const go = (c.leave_ms - c.pass_ms) / 1000, spare = Math.max(0, c.contact_ms - c.arrive_ms) / 1000;
      if (c.steps.some(x => x.title === "Go")) add("reacted", "Set off after the pass", said("reacted", seconds), (measured("reacted") ?? 0) <= go ? AS_GOOD : seconds(go));
      add("stopped", "Stopped before the ball", said("stopped", seconds), (measured("stopped") ?? 0) >= spare ? AS_GOOD : seconds(spare));
    }
    add("hands", "Hands up before the ball", said("hands_early", seconds), (measured("hands_early") ?? 0) >= 0.2 ? AS_GOOD : "0.20 s or more");
    const met = ballSeen(s.ball, s.t_ms);
    add("met", "Ball met", met && `${metres(met[2])} up`, `${metres(c.contact[2])} up`);
    add("peak", "Peak above the net", said("peak", metres), metres(c.apex - s.net_m));
    if (measured("peak") != null) add("time", "Time to the hitter", said("tempo", seconds), seconds(c.flight_s));
  }
  if (a?.hit && a.ideal_hit) {
    if (touch === "attack") add("off", "Hit from, off the net", metres(offNet(a.hit, s.side)), metres(offNet(a.ideal_hit, s.side)));
    add("high", touch === "set" ? "The hitter met it" : "Ball met", `${metres(a.hit[2])} up`, `${metres(a.ideal_hit[2])} up`, touch === "set");
  }
  if (a?.open && a.ideal_open) add("open", "Court open to the hitter", percent(a.open.share), percent(a.ideal_open.share), true);
  return out;
}

/** What the better play would have been worth, where it was worth something; else nothing.
 *  It is of the whole touch going that way, never of one thing being put right. */
export function worth(play: Play, touch: Touch): string {
  if (touch === "receive") {
    const rating = play.receive?.stats.find(x => x.key === "rating")?.value[0];
    const left: Record<string, string> = { 0: "went over the net", 1: "left only one, or a high ball", 2: "left only some" };
    return rating && left[rating] && play.receive!.ideal.length ? `A pass to the target leaves the setter every set to choose from. This one ${left[rating]}.` : "";
  }
  const real = play.attack?.open?.share, better = play.attack?.ideal_open?.share;
  if (real == null || better == null || better - real < 0.03) return "";
  return touch === "set"
    ? `Set to the better spot, the hitter would have had ${percent(better)} of the court open to them, not ${percent(real)}.`
    : `Hit from the better spot, ${percent(better)} of the court would have been open, not ${percent(real)}.`;
}

/** Where the time went when the hands were late though the feet weren't: setting
 *  off late. When the feet were late too, their own advice says so. */
export function because(play: Play, touch: Touch, c: Check): string {
  const s = play.set, pass = s.scene.pass_ms;
  if (touch !== "set" || c.key !== "hands_early" || pass == null || !s.scene.steps.some(x => x.title === "Go")) return "";
  const off = s.measures.find(m => m.key === "reacted")?.value;
  const late = off == null ? 0 : off - (s.scene.leave_ms - pass) / 1000;
  return late >= 0.2 ? `The time went at the start: you set off ${seconds(off!)} after the pass, ${seconds(late)} later than the better set.` : "";
}

/** Measures of a set its numbers already say. */
const SAID = new Set(["speed", "tempo", "peak", "needed", "miss"]);
const written = (v: number, unit: string) => (unit === "°" ? `${v.toFixed(0)}°` : `${v.toFixed(unit === "m/s" ? 1 : 2)} ${unit}`);

/** Every number about a touch, each once. */
export function numbers(play: Play, touch: Touch): Stat[] {
  if (touch !== "set") return play[touch]?.stats ?? [];
  return [...play.set_stats, ...play.set.measures.filter(m => !SAID.has(m.key))
    .map(m => ({ key: `measure-${m.key}`, name: m.name, value: written(m.value, m.unit), ideal: m.ideal, score: null }))];
}
