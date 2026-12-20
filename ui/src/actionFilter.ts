/** Which touches to show, by what was done, who did it, or which team. Used by the actions list and the video. */
import type { Action } from "./bindings/Action";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Touch } from "./bindings/Touch";

export type ActionFilter = {
  /** Any of these; none means every action. */
  actions: Action[];
  /** 1 or 2; 0 for both teams. */
  team: number;
  /** A person's id; 0 for anyone. */
  person: number;
};

export const NO_FILTER: ActionFilter = { actions: [], team: 0, person: 0 };
export const filtering = (f: ActionFilter) => f.actions.length > 0 || f.team !== 0 || f.person !== 0;

/** Which team made a touch: the person's team if it is known, otherwise by which end the touch was at. */
export function teamOf(t: Touch, r: Rally, people: Person[]): number {
  const who = t.person ? people.find((p) => p.id === t.person) : undefined;
  if (who && who.team) return who.team;
  if (t.side && r.near_team) return t.side === "near" ? r.near_team : 3 - r.near_team;
  return 0;
}

export type Moment = { rally: number; touch: Touch; team: number };

/** Every touch in rallies that count, in the order they happened. */
export function moments(rallies: Rally[], people: Person[]): Moment[] {
  const out: Moment[] = [];
  rallies.forEach((r, rally) => {
    if (r.void) return;
    for (const touch of r.touches) out.push({ rally, touch, team: teamOf(touch, r, people) });
  });
  return out.sort((a, b) => a.touch.t_ms - b.touch.t_ms);
}

export const passes = (m: { touch: Touch; team: number }, f: ActionFilter) =>
  (f.actions.length === 0 || f.actions.includes(m.touch.action)) &&
  (f.team === 0 || m.team === f.team) &&
  (f.person === 0 || m.touch.person === f.person);
