/** Every player, each once however many teams they are on, and one player's own page. */
import { useEffect, useState } from "react";
import { api } from "./api";
import type { Career } from "./bindings/Career";
import type { Player } from "./bindings/Player";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { Players } from "./bindings/Players";
import type { Team } from "./bindings/Team";
import { pct, type Play } from "./charts";
import { Icon } from "./icons";
import { Profile } from "./Profile";
import { drawnScore, many, signed, SKILLS } from "./skills";
import { Avatar, Radar, Stat } from "./viz";

/** Fewer than this and a share is not put at the top of a list. */
const ENOUGH = 3;

/** Under a set of cards, so a hollow point is not taken for a settled score. */
export const HOLLOW = "On the cards' charts, a hollow point is a score from only one or two touches.";

/** A player's teams, in one line. */
const teamsOf = (p: Player) => p.teams.map((t) => t.team.name).join(", ");

/** A player's skills in a shape, their name and three figures; opens their page. */
export function PlayerTile({ player, onOpen }: { player: Player; onOpen: () => void }) {
  const r = player.report;
  const [on, ...others] = player.teams;
  // A number and position are for one team, so with several only the teams are said.
  const about = others.length ? teamsOf(player) : [on.team.name, on.entry.number && `No. ${on.entry.number}`, on.entry.position].filter(Boolean).join(" · ");
  const drawn = r ? SKILLS.map((s) => drawnScore(r, s.action)) : [];
  return (
    <button className="card flex cursor-pointer flex-col gap-2 text-left transition-colors hover:border-accent" aria-label={`${player.name}, ${teamsOf(player)}`} onClick={onOpen}>
      <span className="flex items-center gap-3">
        <Avatar name={player.name} />
        <span className="min-w-0">
          <span className="heading block truncate">{player.name}</span>
          <span className="block truncate text-xs text-dim" title={about}>{about}</span>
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

/** What was last read for each team, or for all of them, shown while it is read again. */
const kept = new Map<number, Players>();

export function PlayersPage({ onOpen }: { onOpen: (key: number) => void }) {
  const [search, setSearch] = useState("");
  const [team, setTeam] = useState(0);
  const [teams, setTeams] = useState<Team[]>([]);
  const [read, setRead] = useState<{ team: number; data: Players } | null>(null);
  const [trouble, setTrouble] = useState<string | null>(null);
  useEffect(() => void api.teams().then(setTeams, () => {}), []);
  useEffect(() => {
    let live = true;
    api.players(team || null).then(
      (data) => {
        kept.set(team, data);
        if (live) setRead({ team, data });
      },
      (e) => live && setTrouble(String(e)),
    );
    return () => {
      live = false;
    };
  }, [team]);
  const data = read?.team === team ? read.data : kept.get(team);
  const [sort, setSort] = useState(0);
  const [table, setTable] = useState(false);
  const all = data?.players ?? [];
  const shown = all
    .filter((p) => p.name.toLowerCase().includes(search.trim().toLowerCase()))
    .sort((a, b) => {
      const value = (p: Player) => (p.report ? (COLUMNS[sort].value(p.report) ?? -Infinity) : -Infinity);
      return value(b) - value(a) || a.name.localeCompare(b.name);
    });
  const counted = all.filter((p) => p.report);
  const mixed = team === 0 && teams.length > 1;
  const waiting = data?.waiting ?? [];
  // Their page starts with all their teams, whichever is chosen here.
  const open = (p: Player) => onOpen(p.key);

  return (
    <main className="page">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="title mr-auto">Players</h1>
        <label className="flex items-center gap-1.5 text-dim">
          <Icon name="search" />
          <input type="search" aria-label="Search the players" placeholder="Search by name" value={search} onChange={(e) => setSearch(e.target.value)} />
        </label>
        {teams.length > 1 && (
          <select className="button" aria-label="Team" value={team} onChange={(e) => setTeam(Number(e.target.value))}>
            <option value={0}>All teams</option>
            {teams.map((t) => <option key={t.id} value={t.id}>{t.name}</option>)}
          </select>
        )}
      </header>
      {trouble && <p role="alert" className="text-bad">{trouble}</p>}
      {!data && !trouble && <p role="status" className="text-dim">Adding up the matches…</p>}
      {data && all.length === 0 && (
        <div className="card text-center">
          <p className="heading">No players yet</p>
          <p className="text-dim">Open a match, press “Teams” beside the video, and say who is who. Each name becomes a player here.</p>
        </div>
      )}

      {counted.length > 0 && (
        <section aria-label="Leaders" className="stats">
          {LEADERS.map((l) => {
            const best = counted.filter((p) => l.of(p.report!) != null).sort((a, b) => l.of(b.report!)! - l.of(a.report!)!)[0];
            return best ? (
              <Stat key={l.label} label={l.label} value={<span className="block truncate text-lg">{best.name}</span>} sub={[l.say(best.report!), mixed && teamsOf(best)].filter(Boolean).join(" · ")} hint={`Open ${best.name}`} onClick={() => open(best)} />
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
                <th>{mixed ? "Teams" : "Team"}</th>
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
                <tr key={p.key}>
                  <td><button className="link font-medium" onClick={() => open(p)}>{p.name}</button></td>
                  <td>{mixed ? teamsOf(p) : p.teams.find((t) => !team || t.team.id === team)?.team.name}</td>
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
            <li key={p.key} className="grid">
              <PlayerTile player={p} onOpen={() => open(p)} />
            </li>
          ))}
        </ul>
      )}
      {!table && shown.some((p) => p.report) && <p className="text-sm text-dim">{HOLLOW}</p>}
      {waiting.length > 0 && <p className="text-sm text-warn">Not counted yet (no confirmed court, or still being analysed): {waiting.join(", ")}</p>}
    </main>
  );
}

type PageProps = {
  playerKey: number;
  /** The team whose matches are counted, or nothing for all of theirs. */
  team: number | null;
  onTeam: (team: number | null) => void;
  onBack: () => void;
  onOpenMatch: (video: number) => void;
  play: Play;
};

export function PlayerPage({ playerKey, team, onTeam, onBack, onOpenMatch, play }: PageProps) {
  const [read, setRead] = useState<{ team: number | null; career: Career | null } | null>(null);
  const [trouble, setTrouble] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.career(playerKey, team).then((career) => live && setRead({ team, career }), (e) => live && setTrouble(String(e)));
    return () => {
      live = false;
    };
  }, [playerKey, team]);
  // Until another team's figures are in, those on screen stay, under their own name.
  const career = read?.career;
  const player = career?.player;
  const shown = player?.teams.filter((t) => read!.team == null || t.team.id === read!.team) ?? [];
  const called = shown.map((t) => t.team.name).join(" and ");
  const limit = player && player.teams.length > 1 && (
    <label className="flex items-center gap-1.5 text-sm text-dim">
      Playing for
      <select className="button" value={team ?? 0} onChange={(e) => onTeam(Number(e.target.value) || null)}>
        <option value={0}>All their teams</option>
        {player.teams.map((t) => <option key={t.team.id} value={t.team.id}>{t.team.name}</option>)}
      </select>
    </label>
  );
  return (
    <main className="report page">
      <button className="button no-print self-start" onClick={onBack}>← Players</button>
      {trouble && <p role="alert" className="text-bad">{trouble}</p>}
      {!read && !trouble && <p role="status" className="text-dim">Adding up the matches…</p>}
      {read && !career && <p className="text-dim">This player is no longer on the roster.</p>}
      {career && player &&
        (player.report ? (
          <Profile
            report={career.report}
            player={player.report}
            teamName={called}
            teams={shown}
            season={career}
            play={play}
            limit={limit}
            onOpenMatch={onOpenMatch}
            videos={career.matches.filter((m) => m.players.some((p) => p.key === player.key)).flatMap((m) => m.videos.map((v) => v.id))}
          />
        ) : (
          <div className="card flex flex-col items-start gap-2">
            <h1 className="title">{player.name}</h1>
            {limit}
            <p className="text-dim">No touches counted yet. Name {player.name} in a match of {called} with its court confirmed, and their figures appear here.</p>
          </div>
        ))}
    </main>
  );
}
