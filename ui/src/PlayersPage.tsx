/** Every player on every team, and one player's own page. */
import { useState } from "react";
import type { PlayerReport } from "./bindings/PlayerReport";
import { pct, type Play } from "./charts";
import { Icon } from "./icons";
import { Profile } from "./Profile";
import { drawnScore, many, signed, SKILLS } from "./skills";
import { playersOf, type SquadPlayer, useSquads } from "./squads";
import { Avatar, Radar, Stat } from "./viz";

/** Fewer than this and a share is not put at the top of a list. */
const ENOUGH = 3;

/** Under a set of cards, so a hollow point is not taken for a settled score. */
export const HOLLOW = "On the cards' charts, a hollow point is a score from only one or two touches.";

/** A player's skills in a shape, their name and three figures; opens their page. */
export function PlayerTile({ player, onOpen }: { player: SquadPlayer; onOpen: () => void }) {
  const r = player.report;
  const about = [player.team.name, player.entry.number && `No. ${player.entry.number}`, player.entry.position].filter(Boolean).join(" · ");
  const drawn = r ? SKILLS.map((s) => drawnScore(r, s.action)) : [];
  return (
    <button className="card flex cursor-pointer flex-col gap-2 text-left transition-colors hover:border-accent" aria-label={`${player.name}, ${player.team.name}`} onClick={onOpen}>
      <span className="flex items-center gap-3">
        <Avatar name={player.name} />
        <span className="min-w-0">
          <span className="heading block truncate">{player.name}</span>
          <span className="block truncate text-xs text-dim">{about}</span>
        </span>
      </span>
      {r ? (
        <>
          <Radar small axes={SKILLS.map((s) => ({ label: s.name, colour: s.colour }))} series={[{ name: player.name, colour: "var(--accent)", values: drawn.map((d) => d?.score ?? null), thin: drawn.map((d) => !!d?.thin) }]} />
          <span className="grid grid-cols-3 gap-2 text-center">
            {([["Touches", r.touches], ["Points won", r.scored.count], ["Given away", r.gave.count]] as const).map(([label, value]) => (
              <span key={label} className="flex flex-col">
                <span className="text-lg font-semibold">{value}</span>
                <span className="text-xs text-dim">{label}</span>
              </span>
            ))}
          </span>
        </>
      ) : (
        <span className="text-sm text-dim">No touches counted yet.</span>
      )}
    </button>
  );
}

type Column = { name: string; value: (p: PlayerReport) => number | null; say: (p: PlayerReport) => string };
const COLUMNS: Column[] = [
  { name: "Touches", value: (p) => p.touches, say: (p) => String(p.touches) },
  { name: "Points won", value: (p) => p.scored.count, say: (p) => String(p.scored.count) },
  { name: "Given away", value: (p) => p.gave.count, say: (p) => String(p.gave.count) },
  { name: "Won when involved", value: (p) => p.involved.value, say: (p) => pct(p.involved.value) },
  { name: "Points added", value: (p) => (p.points_added.of ? p.points_added.value : null), say: (p) => (p.points_added.of ? signed(p.points_added.value) : "–") },
  { name: "Aces", value: (p) => p.serving.aces.count, say: (p) => `${p.serving.aces.count} of ${p.serving.total}` },
  { name: "Pass rating", value: (p) => (p.pass.of ? p.pass.value : null), say: (p) => (p.pass.of ? p.pass.value!.toFixed(2) : "–") },
  { name: "Attack eff.", value: (p) => (p.attacking.attempts ? p.attacking.efficiency.value : null), say: (p) => (p.attacking.attempts ? signed(p.attacking.efficiency.value) : "–") },
];

/** Who leads each of a few measures, with enough behind it to count. */
const LEADERS: { label: string; of: (p: PlayerReport) => number | null; say: (p: PlayerReport) => string }[] = [
  { label: "Most points won", of: (p) => p.scored.count || null, say: (p) => many(p.scored.count, "point") },
  { label: "Best passer", of: (p) => (p.pass.of >= ENOUGH ? p.pass.value : null), say: (p) => `${p.pass.value!.toFixed(2)} of 3 from ${p.pass.of}` },
  { label: "Best attacker", of: (p) => (p.attacking.attempts >= ENOUGH ? p.attacking.efficiency.value : null), say: (p) => `${signed(p.attacking.efficiency.value)} from ${p.attacking.attempts}` },
  { label: "Most aces", of: (p) => p.serving.aces.count || null, say: (p) => `${p.serving.aces.count} in ${many(p.serving.total, "serve")}` },
  { label: "Busiest", of: (p) => p.touches || null, say: (p) => many(p.touches, "touch", "touches") },
];

export function PlayersPage({ onOpen }: { onOpen: (team: number, key: number) => void }) {
  const { squads, trouble } = useSquads();
  const [search, setSearch] = useState("");
  const [team, setTeam] = useState(0);
  const [sort, setSort] = useState(0);
  const [table, setTable] = useState(false);
  const all = squads ? playersOf(squads) : [];
  const shown = all
    .filter((p) => (team === 0 || p.team.id === team) && p.name.toLowerCase().includes(search.trim().toLowerCase()))
    .sort((a, b) => {
      const value = (p: SquadPlayer) => (p.report ? (COLUMNS[sort].value(p.report) ?? -Infinity) : -Infinity);
      return value(b) - value(a) || a.name.localeCompare(b.name);
    });
  const counted = all.filter((p) => p.report && (team === 0 || p.team.id === team));
  const waiting = [...new Set((squads ?? []).flatMap((s) => s.season.waiting))];

  return (
    <main className="page">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="title mr-auto">Players</h1>
        <label className="flex items-center gap-1.5 text-dim">
          <Icon name="search" />
          <input type="search" aria-label="Search the players" placeholder="Search by name" value={search} onChange={(e) => setSearch(e.target.value)} />
        </label>
        {(squads?.length ?? 0) > 1 && (
          <select className="button" aria-label="Team" value={team} onChange={(e) => setTeam(Number(e.target.value))}>
            <option value={0}>All teams</option>
            {squads!.map((s) => <option key={s.team.id} value={s.team.id}>{s.team.name}</option>)}
          </select>
        )}
      </header>
      {trouble && <p role="alert" className="text-bad">{trouble}</p>}
      {!squads && !trouble && <p role="status" className="text-dim">Adding up the matches…</p>}
      {squads && all.length === 0 && (
        <div className="card text-center">
          <p className="heading">No players yet</p>
          <p className="text-dim">Open a match, press “Teams & names”, and say who is who. Each name becomes a player here.</p>
        </div>
      )}

      {counted.length > 0 && (
        <section aria-label="Leaders" className="stats">
          {LEADERS.map((l) => {
            const best = counted.filter((p) => l.of(p.report!) != null).sort((a, b) => l.of(b.report!)! - l.of(a.report!)!)[0];
            return best ? (
              <Stat key={l.label} label={l.label} value={<span className="block truncate text-lg">{best.name}</span>} sub={l.say(best.report!)} hint={`Open ${best.name}`} onClick={() => onOpen(best.team.id, best.key)} />
            ) : null;
          })}
        </section>
      )}

      {all.length > 0 && (
        <div className="flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-1.5 text-sm text-dim">
            Order by
            <select className="button" aria-label="Order by" value={sort} onChange={(e) => setSort(Number(e.target.value))}>
              {COLUMNS.map((c, i) => <option key={c.name} value={i}>{c.name}</option>)}
            </select>
          </label>
          <div role="group" aria-label="How to show them" className="tabs ml-auto">
            <button className="tab" role="tab" aria-selected={!table} onClick={() => setTable(false)}>Cards</button>
            <button className="tab" role="tab" aria-selected={table} onClick={() => setTable(true)}>Table</button>
          </div>
        </div>
      )}

      {table && all.length > 0 ? (
        <section className="card overflow-x-auto" aria-label="All players">
          <table className="data text-sm">
            <thead>
              <tr>
                <th>Player</th>
                <th>Team</th>
                <th>Matches</th>
                {COLUMNS.map((c, i) => (
                  <th key={c.name} aria-sort={sort === i ? "descending" : undefined}>
                    <button className="cursor-pointer uppercase" onClick={() => setSort(i)}>{c.name}{sort === i ? " ▾" : ""}</button>
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {shown.map((p) => (
                <tr key={`${p.team.id}-${p.key}`}>
                  <td><button className="link font-medium" onClick={() => onOpen(p.team.id, p.key)}>{p.name}</button></td>
                  <td>{p.team.name}</td>
                  <td>{p.matches}</td>
                  {COLUMNS.map((c) => <td key={c.name}>{p.report ? c.say(p.report) : "–"}</td>)}
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      ) : (
        <ul className="grid gap-3" style={{ gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))" }} aria-label="Players">
          {shown.map((p) => (
            <li key={`${p.team.id}-${p.key}`} className="grid">
              <PlayerTile player={p} onOpen={() => onOpen(p.team.id, p.key)} />
            </li>
          ))}
        </ul>
      )}
      {!table && shown.some((p) => p.report) && <p className="text-sm text-dim">{HOLLOW}</p>}
      {waiting.length > 0 && <p className="text-sm text-warn">Not counted yet (no confirmed court, or still being analysed): {waiting.join(", ")}</p>}
    </main>
  );
}

export function PlayerPage({ team, playerKey, onBack, play }: { team: number; playerKey: number; onBack: () => void; play: Play }) {
  const { squads, trouble } = useSquads();
  const player = squads && playersOf(squads).find((p) => p.team.id === team && p.key === playerKey);
  return (
    <main className="report page">
      <button className="button no-print self-start" onClick={onBack}>← Players</button>
      {trouble && <p role="alert" className="text-bad">{trouble}</p>}
      {!squads && !trouble && <p role="status" className="text-dim">Adding up the matches…</p>}
      {squads && !player && <p className="text-dim">This player is no longer on the roster.</p>}
      {player &&
        (player.report ? (
          <Profile report={player.season.report} player={player.report} teamName={player.team.name} entry={player.entry} season={player.season} play={play} videos={player.season.matches.filter((m) => m.players.some((p) => p.key === playerKey)).map((m) => m.video)} />
        ) : (
          <div className="card">
            <h1 className="title">{player.name}</h1>
            <p className="text-dim">No touches counted yet. Name {player.name} in a match of {player.team.name} with its court confirmed, and their figures appear here.</p>
          </div>
        ))}
    </main>
  );
}
