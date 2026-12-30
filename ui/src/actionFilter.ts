/** Which touches to show, by what was done, who did it, or which team. Used by the actions list and the video. */
import type { Action } from "./bindings/Action";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Touch } from "./bindings/Touch";

/** Every action, and what it is called. */
export const ACTIONS: [Action, string][] = [
  ["serve", "Serve"],
  ["reception", "Reception"],
  ["set", "Set"],
  ["attack", "Attack"],
  ["block", "Block"],
  ["dig", "Dig"],
  ["free_ball", "Free ball"],
];

export type ActionFilter = {
  /** Any of these; none means every action. */
  actions: Action[];
  /** 1 or 2; 0 for both teams. */
  team: number;
  /** A person's id; 0 for anyone. */
  person: number;
};

/** The filter with the other team ignored: `only` is the team that counts, or 0. */
export const within = (f: ActionFilter, only: number, people: Person[]): ActionFilter =>
  only ? { ...f, team: only, person: people.some((p) => p.id === f.person && p.team === only) ? f.person : 0 } : f;

export const NO_FILTER: ActionFilter = { actions: [], team: 0, person: 0 };
export const filtering = (f: ActionFilter) => f.actions.length > 0 || f.team !== 0 || f.person !== 0;

/** Which team made a touch: the person's team if it is known, otherwise by which end the touch was at. */
export function teamOf(t: Touch, r: Rally, people: Person[]): number {
  const who = t.person ? people.find((p) => p.id === t.person) : undefined;
  if (who && who.team) return who.team;
  if (t.side && r.near_team) return t.side === "near" ? r.near_team : 3 - r.near_team;
  return 0;
}

/** Which rallies to list: those of a set, with such a touch, or both. 0 and "" are for any. */
export type RallyFilter = { set: number; action: Action | ""; person: number };
export const EVERY_RALLY: RallyFilter = { set: 0, action: "", person: 0 };

/** Whether a rally is one of those. `only` is the team that counts, or 0. */
export const rallyPasses = (r: Rally, f: RallyFilter, people: Person[], only: number) =>
  (!f.set || r.set === f.set) &&
  ((!f.action && !f.person) ||
    r.touches.some((t) => (!f.action || t.action === f.action) && (f.person ? t.person === f.person : !only || teamOf(t, r, people) === only)));

/** The filter without someone who can't be looked for: gone, no player, or in a team that is ignored. */
export const rallyWithin = (f: RallyFilter, people: Person[], ignored: (team: number) => boolean): RallyFilter =>
  !f.person || people.some((p) => p.id === f.person && p.player && !ignored(p.team)) ? f : { ...f, person: 0 };

export type Moment = { rally: number; touch: Touch; team: number };

/** Every touch in rallies that count, in the order they happened, by one team if `only` says so. */
export function moments(rallies: Rally[], people: Person[], only = 0): Moment[] {
  const out: Moment[] = [];
  rallies.forEach((r, rally) => {
    if (r.void) return;
    for (const touch of r.touches) {
      const team = teamOf(touch, r, people);
      if (!only || team === only) out.push({ rally, touch, team });
    }
  });
  return out.sort((a, b) => a.touch.t_ms - b.touch.t_ms);
}

export const passes = (m: { touch: Touch; team: number }, f: ActionFilter) =>
  (f.actions.length === 0 || f.actions.includes(m.touch.action)) &&
  (f.team === 0 || m.team === f.team) &&
  (f.person === 0 || m.touch.person === f.person);
