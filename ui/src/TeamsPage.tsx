/** The teams, each with how it has done, and making a new one. */
import { useState } from "react";
import { api } from "./api";
import { pct } from "./charts";
import { namedOpponents, useSquads } from "./squads";

export function TeamsPage({ onOpen }: { onOpen: (id: number) => void }) {
  const { squads, trouble } = useSquads();
  const [name, setName] = useState("");
  const [said, setSaid] = useState<string | null>(null);
  return (
    <main className="page">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="title mr-auto">Teams</h1>
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) api.addTeam(name).then(onOpen, (e) => setSaid(String(e)));
          }}
        >
          <input aria-label="New team" placeholder="New team" value={name} onChange={(e) => setName(e.target.value)} />
          <button className="button primary" disabled={!name.trim()}>Add</button>
        </form>
      </header>
      {(trouble || said) && <p role="alert" className="text-bad">{trouble ?? said}</p>}
      {!squads && !trouble && <p role="status" className="text-dim">Adding up the matches…</p>}
      {squads?.length === 0 && <p className="text-dim">No teams yet. Add one here, or name the teams of a match under “Teams” beside its video.</p>}
      <ul className="grid gap-3 grid-cols-[repeat(auto-fill,minmax(min(100%,24rem),1fr))]">
        {squads?.map(({ team, roster, season }) => {
          const won = season.matches.reduce((n, m) => n + m.points.count, 0);
          const of = season.matches.reduce((n, m) => n + m.points.of, 0);
          const opponents = namedOpponents(season);
          return (
            <li key={team.id}>
              <button className="card flex h-full w-full cursor-pointer flex-col gap-2 text-left hover:border-accent" onClick={() => onOpen(team.id)}>
                <span className="flex items-center gap-2">
                  <span className="heading mr-auto">{team.name}</span>
                  {team.under18 && <span className="chip">under 18</span>}
                </span>
                <span className="grid grid-cols-3 gap-2 text-center">
                  {([["Players", new Set(roster.map((p) => p.name.toLowerCase())).size], ["Matches", season.matches.length], ["Rallies won", of ? pct(won / of) : "–"]] as const).map(([label, value]) => (
                    <span key={label} className="flex flex-col">
                      <span className="text-xl font-semibold">{value}</span>
                      <span className="text-xs text-dim">{label}</span>
                    </span>
                  ))}
                </span>
                {opponents.length > 0 && <span className="truncate text-xs text-dim">Played: {opponents.join(", ")}</span>}
              </button>
            </li>
          );
        })}
      </ul>
    </main>
  );
}
