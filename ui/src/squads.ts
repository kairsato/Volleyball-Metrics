/** Every team's roster and figures over all its matches, for the home and player screens. */
import { useEffect, useState } from "react";
import { api } from "./api";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { RosterEntry } from "./bindings/RosterEntry";
import type { Season } from "./bindings/Season";
import type { Team } from "./bindings/Team";

export type Squad = { team: Team; roster: RosterEntry[]; season: Season };

/** One person on one team, however many seasons they are listed in. */
export type SquadPlayer = {
  team: Team;
  season: Season;
  key: number;
  name: string;
  entry: RosterEntry;
  /** Nothing until they have been named in a match that has been counted. */
  report: PlayerReport | null;
  matches: number;
};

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

/**
 * Who is on a roster, one entry a person. A person's key is the lowest roster id
 * under their name, which is what the reports credit their touches to; the
 * newest entry says their number and position now.
 */
export function onRoster(roster: RosterEntry[]): { key: number; name: string; entry: RosterEntry }[] {
  const byName = new Map<string, RosterEntry[]>();
  for (const entry of roster) {
    const name = entry.name.trim().toLowerCase();
    byName.set(name, [...(byName.get(name) ?? []), entry]);
  }
  return [...byName.values()].map((entries) => {
    const entry = entries.reduce((a, b) => (b.id > a.id ? b : a));
    return { key: Math.min(...entries.map((e) => e.id)), name: entry.name, entry };
  });
}

/** The players of every team, with what has been counted for each. */
export function playersOf(squads: Squad[]): SquadPlayer[] {
  return squads.flatMap(({ team, roster, season }) =>
    onRoster(roster).map((p) => ({
      ...p,
      team,
      season,
      report: season.report.players.find((r) => r.team === 1 && r.key === p.key) ?? null,
      matches: season.matches.filter((m) => m.players.some((r) => r.key === p.key)).length,
    })),
  );
}

export type Opponent = { name: string; matches: number; scores: [number, number][]; won: number; of: number };

/**
 * How a team has done against each side it played. The scores are the last
 * seen in each set, so a video that stops early shows the score at that point.
 */
export function record(season: Season): Opponent[] {
  const by = new Map<string, Opponent>();
  for (const match of season.matches) {
    const name = match.opponent || "Unnamed opponents";
    const had = by.get(name) ?? { name, matches: 0, scores: [], won: 0, of: 0 };
    by.set(name, {
      name,
      matches: had.matches + 1,
      scores: [...had.scores, ...match.scores],
      won: had.won + match.points.count,
      of: had.of + match.points.of,
    });
  }
  return [...by.values()].sort((a, b) => b.of - a.of);
}
