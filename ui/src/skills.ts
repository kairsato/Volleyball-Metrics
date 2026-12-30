/** The kinds of touch: what each is called, its colour, and how it reads in figures. */
import type { Action } from "./bindings/Action";
import type { Figure } from "./bindings/Figure";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { Rating } from "./bindings/Rating";
import type { TeamReport } from "./bindings/TeamReport";
import { pct } from "./charts";

export type Skill = { action: Action; name: string; many: string; colour: string };

/** In the order they are drawn. A kind keeps its colour wherever it is shown. */
export const SKILLS: Skill[] = [
  { action: "serve", name: "Serve", many: "Serves", colour: "var(--s1)" },
  { action: "reception", name: "Receive", many: "Passes", colour: "var(--s2)" },
  { action: "set", name: "Set", many: "Sets", colour: "var(--s3)" },
  { action: "attack", name: "Attack", many: "Attacks", colour: "var(--s4)" },
  { action: "block", name: "Block", many: "Blocks", colour: "var(--s6)" },
  { action: "dig", name: "Dig", many: "Digs", colour: "var(--s5)" },
];

export const skillOf = (action: Action) => SKILLS.find((s) => s.action === action);

/** A player or a team: the figures both have. */
export type Subject = PlayerReport | TeamReport;

/** Touches it takes before a skill's score is shown. */
export const ENOUGH = 3;

/** With its sign, unless it rounds to nothing. */
export const signed = (v: number | null | undefined) => {
  if (v == null) return "–";
  const text = Math.abs(v).toFixed(2);
  return Number(text) === 0 ? text : `${v > 0 ? "+" : "-"}${text}`;
};

/** How many touches of one kind. */
export const touchesOf = (s: Subject, action: Action) => s.doing.find((d) => d.action === action)?.touches.count ?? 0;

export const ratingOf = (s: Subject, action: Action): Rating | undefined => s.ratings.find((r) => r.action === action);

/** A skill's 0 to 100, if it rests on enough to compare anyone by. */
export const scoreOf = (s: Subject, action: Action) => {
  const r = ratingOf(s, action);
  return r && r.n >= ENOUGH ? r.score : null;
};

/** A skill's 0 to 100 as it is drawn: any touch counts, and `thin` says there were too few to lean on. */
export const drawnScore = (s: Subject, action: Action) => {
  const r = ratingOf(s, action);
  return r?.score == null || r.n === 0 ? null : { score: r.score, thin: r.n < ENOUGH, n: r.n };
};

const count = (f: Figure) => `${f.count} of ${f.of}`;

/** The word that goes with a count. */
export const wordFor = (n: number, one: string, more = `${one}s`) => (n === 1 ? one : more);
/** "1 attack", "2 attacks". */
export const many = (n: number, one: string, more?: string) => `${n} ${wordFor(n, one, more)}`;

/** The figure behind a skill's score, in the game's own words. */
export function metric(s: Subject, action: Action): string {
  switch (action) {
    case "serve":
      return s.serving.total ? `${many(s.serving.aces.count, "ace")}, ${many(s.serving.errors.count, "error")} in ${s.serving.total}` : "no serves";
    case "reception":
      return s.pass.of ? `pass ${s.pass.value?.toFixed(2)} of 3, from ${s.pass.of}` : "no passes";
    case "set": {
      const n = touchesOf(s, "set");
      return n ? many(n, "set") : "no sets";
    }
    case "attack":
      return s.attacking.attempts ? `efficiency ${signed(s.attacking.efficiency.value)}, ${many(s.attacking.kills.count, "kill")} in ${s.attacking.attempts}` : "no attacks";
    case "block": {
      const n = touchesOf(s, "block");
      return n ? `${many(s.block_points.count, "point")} from ${many(n, "touch", "touches")}` : "no blocks";
    }
    case "dig":
      return s.digs.of ? `${pct(s.digs.value)} kept in play (${count(s.digs)})` : "no digs";
    default:
      return "";
  }
}

/** Where a player is better or worse than their team, by 10 points or more. */
export function against(p: PlayerReport, team: TeamReport, sign: 1 | -1) {
  return SKILLS.flatMap((skill) => {
    const [mine, theirs] = [scoreOf(p, skill.action), scoreOf(team, skill.action)];
    if (mine == null || theirs == null || (mine - theirs) * sign < 10) return [];
    return [{ skill, gap: mine - theirs, detail: metric(p, skill.action), clips: ratingOf(p, skill.action)!.clips }];
  }).sort((a, b) => (b.gap - a.gap) * sign);
}
