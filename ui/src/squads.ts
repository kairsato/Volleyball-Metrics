/** Every team's roster and figures over all its matches. */
import { useEffect, useState } from "react";
import { api } from "./api";
import type { RosterEntry } from "./bindings/RosterEntry";
import type { Season } from "./bindings/Season";
import type { Team } from "./bindings/Team";

export type Squad = { team: Team; roster: RosterEntry[]; season: Season };

/** What was last read, shown while it is read again. */
let kept: Squad[] | null = null;

export function useSquads() {
  const [squads, setSquads] = useState<Squad[] | null>(kept);
  const [trouble, setTrouble] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const read = async () => {
      const out: Squad[] = [];
      for (const team of await api.teams()) {
        const [roster, season] = await Promise.all([api.roster(team.id), api.seasonReport(team.id, null)]);
        out.push({ team, roster, season });
      }
      kept = out;
      if (live) setSquads(out);
    };
    read().catch((e) => live && setTrouble(String(e)));
    return () => {
      live = false;
    };
  }, []);
  return { squads, trouble };
}

export const UNNAMED = "Unnamed opponents";

/** Matches a team or a player was in. */
export type Played = Pick<Season, "matches">;

export type Opponent = { name: string; matches: number; scores: [number, number][]; won: number; of: number };

/**
 * How a team has done against each side it played. The scores are the last
 * seen in each set, so a video that stops early shows the score at that point.
 */
export function record(season: Played): Opponent[] {
  const by = new Map<string, Opponent>();
  for (const match of season.matches) {
    const name = match.opponent || UNNAMED;
    const had = by.get(name) ?? { name, matches: 0, scores: [], won: 0, of: 0 };
    by.set(name, {
      name,
      matches: had.matches + 1,
      scores: [...had.scores, ...match.scores],
      won: had.won + match.points.count,
      of: had.of + match.points.of,
    });
  }
  // Those with no name aren't one team, so they go last.
  return [...by.values()].sort((a, b) => Number(a.name === UNNAMED) - Number(b.name === UNNAMED) || b.of - a.of);
}

/** The teams played that have a name. */
export const namedOpponents = (season: Played) => record(season).map((o) => o.name).filter((n) => n !== UNNAMED);
