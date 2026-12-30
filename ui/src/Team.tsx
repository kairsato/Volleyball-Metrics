import { open as choose } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api } from "./api";
import { SkillRadar } from "./Analysis";
import { Coach } from "./Coach";
import type { Figure } from "./bindings/Figure";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { RosterEntry } from "./bindings/RosterEntry";
import type { Season } from "./bindings/Season";
import type { Team as TeamData } from "./bindings/Team";
import { pct, type Play } from "./charts";
import { Metrics } from "./Metrics";
import { Scout } from "./Scout";
import { namedOpponents, record } from "./squads";
import { type Kind, show, TrendChart, type TrendPoint } from "./viz";
import { centimetres, date, formats, tall } from "./units";

const TABS = ["Recommendations", "Metrics", "Trends", "Roster", "Compare", "Game plan"] as const;
export type Tab = (typeof TABS)[number];

const field = "min-w-0 text-sm";

type Props = { id: number; tab: Tab; onTab: (t: Tab) => void; onBack: () => void; play: Play };

export function Team({ id, tab, onTab, onBack, play }: Props) {
  const [season, setSeason] = useState<string | null>(null);
  const [data, setData] = useState<Season | null>(null);
  const [trouble, setTrouble] = useState<string | null>(null);
  const [changes, setChanges] = useState(0);
  const fail = (e: unknown) => setTrouble(String(e));

  useEffect(() => {
    let live = true;
    api.seasonReport(id, season).then((s) => live && setData(s), (e) => live && fail(e));
    return () => {
      live = false;
    };
  }, [id, season, changes]);

  const names = [data?.team.name ?? "…", "Opponents"];

  return (
    <main className="flex h-full flex-col gap-3 p-4">
      <header className="no-print flex flex-wrap items-center gap-2">
        <button className="button" onClick={onBack}>← Teams</button>
        <h1 className="title mr-auto">{data?.team.name ?? "Team"}</h1>
        {(season !== null || !!data?.seasons.length) && (
          <label className="flex items-center gap-1 text-sm">
            Season
            <select className="button" value={season ?? "*"} onChange={(e) => setSeason(e.target.value === "*" ? null : e.target.value)}>
              <option value="*">all</option>
              {data?.seasons.map((s) => <option key={s} value={s}>{s}</option>)}
            </select>
          </label>
        )}
        <div role="tablist" className="tabs">
          {TABS.map((t) => (
            <button key={t} role="tab" aria-selected={tab === t} className="tab" onClick={() => onTab(t)}>{t}</button>
          ))}
        </div>
      </header>
      {trouble && <p role="alert" className="text-bad">{trouble}</p>}
      {data && data.waiting.length > 0 && (
        <p className="no-print text-sm text-warn">Not counted yet (no confirmed court, or still being analysed): {data.waiting.join(", ")}</p>
      )}
      <div className="frame-content relative min-h-0 flex-1 overflow-auto">
        {!data ? (
          <p className="text-dim" role="status">Adding up the matches…</p>
        ) : tab === "Recommendations" ? (
          <Coach team={id} season={season} play={play} />
        ) : tab === "Metrics" ? (
          <Metrics title={data.team.name} data={data.report} teams={names} videos={data.matches.flatMap((m) => m.videos)} play={play} onClose={onBack} span="over the matches counted">
            <MatchTable data={data} play={play} />
            <Opponents data={data} />
            <p className="text-xs text-dim">Players are listed once you have named them, and compared with each other: who someone unnamed is can't be carried from one match to the next.</p>
          </Metrics>
        ) : tab === "Trends" ? (
          <Trends data={data} play={play} />
        ) : tab === "Roster" ? (
          <Roster team={data.team} season={season ?? data.seasons.at(-1) ?? ""} changed={() => setChanges((n) => n + 1)} />
        ) : tab === "Compare" ? (
          <Compare data={data} play={play} />
        ) : (
          <Scout data={data} play={play} />
        )}
      </div>
    </main>
  );
}

export function Value({ label, figure, kind = "share", play }: { label: string; figure: Figure; kind?: Kind; play: Play }) {
  if (figure.of === 0) return <span className="text-dim">–</span>;
  return (
    <span>
      <button className="link font-semibold" disabled={!figure.clips.length} onClick={() => play(label, figure.clips)}>
        {show(figure.value, kind)}
      </button>{" "}
      <span className="text-xs text-dim">
        {kind === "share" ? `${figure.count}/${figure.of}` : `n = ${figure.of}`}
        {figure.low != null && figure.high != null && ` (${show(figure.low, kind)} to ${show(figure.high, kind)})`}
      </span>
    </span>
  );
}

function MatchTable({ data, play }: { data: Season; play: Play }) {
  const dated = data.matches.some((m) => m.date);
  return (
    <section className="card overflow-x-auto" aria-label="Matches counted">
      <h2 className="heading mb-2">{data.matches.length} {data.matches.length === 1 ? "match" : "matches"}</h2>
      <table className="data text-sm">
        <thead>
          <tr>{[...(dated ? ["Date"] : []), "Video", "Against", "Points won", "Side-out", "Attack efficiency", "Pass rating"].map((h) => <th key={h}>{h}</th>)}</tr>
        </thead>
        <tbody>
          {data.matches.map((m) => (
            <tr key={m.video}>
              {dated && <td>{date(m.date) || "–"}</td>}
              <td>{m.name}</td>
              <td>{m.opponent || "–"}</td>
              <td><Value label={`${m.name}: points won`} figure={m.points} play={play} /></td>
              <td><Value label={`${m.name}: side-out`} figure={m.side_out} play={play} /></td>
              <td><Value label={`${m.name}: attacks`} figure={m.efficiency} kind="number" play={play} /></td>
              <td><Value label={`${m.name}: passes`} figure={m.pass} kind="rating" play={play} /></td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

/** How the team has done against each side it played. */
function Opponents({ data }: { data: Season }) {
  const rows = record(data);
  // With nobody named, it would only say the whole record again.
  if (!namedOpponents(data).length) return null;
  return (
    <section className="card overflow-x-auto" aria-label="Against each opponent">
      <h2 className="heading mb-1">Against each opponent</h2>
      <p className="mb-2 text-xs text-dim">Set scores are the last seen in each set.</p>
      <table className="data text-sm">
        <thead>
          <tr>{["Opponent", "Matches", "Set scores", "Rallies won"].map((h) => <th key={h}>{h}</th>)}</tr>
        </thead>
        <tbody>
          {rows.map((o) => (
            <tr key={o.name}>
              <td className="font-medium">{o.name}</td>
              <td>{o.matches}</td>
              <td>{o.scores.map(([a, b]) => `${a}–${b}`).join(", ") || "–"}</td>
              <td>
                <strong>{pct(o.of ? o.won / o.of : null)}</strong> <span className="text-xs text-dim">{o.won} of {o.of}</span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

const MEASURES = [
  { name: "Attack efficiency", kind: "number", of: (p: Season["matches"][number]["players"][number]) => p.efficiency, team: (m: Season["matches"][number]) => m.efficiency, season: (p: PlayerReport) => p.attacking.efficiency },
  { name: "Pass rating", kind: "rating", of: (p: Season["matches"][number]["players"][number]) => p.pass, team: (m: Season["matches"][number]) => m.pass, season: (p: PlayerReport) => p.pass },
  { name: "Points added", kind: "number", of: (p: Season["matches"][number]["players"][number]) => p.points_added, team: null, season: (p: PlayerReport) => p.points_added },
] as const;

function Trends({ data, play }: { data: Season; play: Play }) {
  const [measure, setMeasure] = useState(0);
  const [who, setWho] = useState(0);
  const m = MEASURES[measure];
  const players = new Map(data.matches.flatMap((x) => x.players.map((p) => [p.key, p.name] as const)));
  const points: TrendPoint[] = data.matches.flatMap((match) => {
    const figure = who === 0 ? m.team?.(match) : (() => {
      const p = match.players.find((p) => p.key === who);
      return p && m.of(p);
    })();
    return figure ? [{ label: date(match.date) || match.name, figure }] : [];
  });
  const squad = data.report.players.filter((p) => p.team === 1).map((p) => m.season(p)).filter((f) => f.of > 0 && f.value != null);
  const weight = squad.reduce((n, f) => n + f.of, 0);
  const average = measure === 2 || !weight ? null : squad.reduce((n, f) => n + f.value! * f.of, 0) / weight;
  return (
    <div className="flex flex-col gap-3">
      <div className="no-print flex flex-wrap gap-2 text-sm">
        <label className="flex items-center gap-1">
          Who
          <select className="button" aria-label="Who" value={who} onChange={(e) => setWho(Number(e.target.value))}>
            <option value={0}>The team</option>
            {[...players].sort((a, b) => a[1].localeCompare(b[1])).map(([key, name]) => <option key={key} value={key}>{name}</option>)}
          </select>
        </label>
        <label className="flex items-center gap-1">
          Measure
          <select className="button" aria-label="Measure" value={measure} onChange={(e) => setMeasure(Number(e.target.value))}>
            {MEASURES.map((x, i) => <option key={x.name} value={i}>{x.name}</option>)}
          </select>
        </label>
      </div>
      {points.length === 0 ? (
        <p className="text-sm text-dim">
          {data.matches.length === 0 ? "No match of this team has been counted yet." : "Nothing to show: choose a player, who must have been named in a match."}
        </p>
      ) : (
        <TrendChart title={`${who === 0 ? data.team.name : players.get(who)}: ${m.name.toLowerCase()}`} points={points} kind={m.kind} average={average} play={play} />
      )}
      <MatchTable data={data} play={play} />
    </div>
  );
}

const blank = (team: number, season: string): RosterEntry => ({
  id: 0, team, season, name: "", number: "", position: "", height_cm: null, reach_cm: null, libero: false, captain: false,
});

/** A height, typed in either system. What can't be a height is put back as it was. */
function Size({ label, cm, set, done }: { label: string; cm: number | null; set: (cm: number | null) => void; done: () => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const metric = formats().lengths === "metric";
  return (
    <input
      className={`${field} w-24`}
      aria-label={label}
      aria-invalid={!!typed?.trim() && centimetres(typed) == null}
      title={metric ? "In centimetres, or feet and inches such as 5'10\"" : "Such as 5'10\", or 178 cm"}
      value={typed ?? (cm == null ? "" : metric ? cm : tall(cm))}
      onChange={(e) => {
        const text = e.target.value;
        setTyped(text);
        const read = centimetres(text);
        if (read != null || !text.trim()) set(read);
      }}
      onBlur={() => { setTyped(null); done(); }}
    />
  );
}

function Entry({ entry, save, forget }: { entry: RosterEntry; save: (e: RosterEntry) => Promise<boolean>; forget: (() => void) | null }) {
  const [now, setNow] = useState(entry);
  const [asking, setAsking] = useState(false);
  useEffect(() => setNow(entry), [JSON.stringify(entry)]);
  const commit = (next = now) => {
    if (next.name.trim() && JSON.stringify(next) !== JSON.stringify(entry)) void save(next);
  };
  const text = (key: "name" | "number" | "position", label: string, width: string) => (
    <td className="pr-1">
      <input className={`${field} ${width}`} aria-label={label} value={now[key]} onChange={(e) => setNow({ ...now, [key]: e.target.value })} onBlur={() => entry.id && commit()} />
    </td>
  );
  const size = (key: "height_cm" | "reach_cm", label: string) => (
    <td className="pr-1"><Size label={label} cm={now[key]} set={(cm) => setNow({ ...now, [key]: cm })} done={() => entry.id && commit()} /></td>
  );
  const tick = (key: "libero" | "captain", label: string) => (
    <td className="pr-1 text-center">
      <input type="checkbox" aria-label={label} checked={now[key]} onChange={(e) => {
        const next = { ...now, [key]: e.target.checked };
        setNow(next);
        if (entry.id) commit(next);
      }} />
    </td>
  );
  const who = entry.name || "new player";
  return (
    <>
      <tr data-player={entry.name}>
        {text("name", `Name of ${who}`, "w-40")}
        {text("number", `Number of ${who}`, "w-16")}
        {text("position", `Position of ${who}`, "w-28")}
        {size("height_cm", `Height of ${who}`)}
        {size("reach_cm", `Standing reach of ${who}`)}
        {tick("libero", `${who} is libero`)}
        {tick("captain", `${who} is captain`)}
        <td>
          {entry.id ? (
            <button className="button" onClick={() => setAsking(true)}>Delete</button>
          ) : (
            <button className="button primary" disabled={!now.name.trim()} onClick={() => void save(now).then((saved) => saved && setNow(entry))}>Add</button>
          )}
        </td>
      </tr>
      {asking && forget && (
        <tr>
          <td colSpan={8}>
            <div role="alertdialog" aria-label={`Delete ${entry.name}?`} className="flex flex-wrap items-center gap-2 rounded border border-warn p-2">
              <span className="mr-auto">
                Delete {entry.name}? Their name and what was saved of how they look go from every video. Backups made before now still hold them.
              </span>
              <button className="button" autoFocus onClick={() => setAsking(false)}>Keep</button>
              <button className="button" onClick={() => { setAsking(false); forget(); }}>Yes, delete</button>
            </div>
          </td>
        </tr>
      )}
    </>
  );
}

function Roster({ team, season, changed }: { team: TeamData; season: string; changed: () => void }) {
  const [list, setList] = useState<RosterEntry[]>([]);
  const [pasted, setPasted] = useState("");
  const [said, setSaid] = useState<string | null>(null);
  const [name, setName] = useState(team.name);
  const unit = formats().lengths === "metric" ? "cm" : "ft in";
  const fail = (e: unknown) => setSaid(String(e));
  const read = () => api.roster(team.id).then(setList, fail);
  useEffect(() => void read(), [team.id]);
  const then = () => {
    void read();
    changed();
  };
  /** Whether it was saved, so that what was typed for a new player isn't lost when it wasn't. */
  const save = (e: RosterEntry) => api.savePlayer(e).then(() => { setSaid(null); then(); return true; }, (e) => { fail(e); return false; });
  const bring = (text: string) =>
    void api.importRoster(team.id, season, text).then((n) => {
      setSaid(`${n} ${n === 1 ? "player" : "players"} read`);
      setPasted("");
      then();
    }, fail);
  return (
    <div className="flex flex-col gap-3 text-sm">
      <section className="card flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-1">
          Team name
          <input className={field} value={name} onChange={(e) => setName(e.target.value)} onBlur={() => name.trim() && name !== team.name && void api.saveTeam({ ...team, name }).then(changed, fail)} />
        </label>
        <label className="flex items-center gap-1.5">
          <input type="checkbox" checked={team.under18} onChange={(e) => void api.saveTeam({ ...team, under18: e.target.checked }).then(changed, fail)} />
          Under 18: faces are never measured, and are blurred in exported video
        </label>
      </section>
      {said && <p role="status">{said}</p>}
      <section className="card overflow-x-auto">
        <h2 className="mb-2 font-semibold">Roster {season && <span className="font-normal text-dim">· new players join season {season}</span>}</h2>
        <table className="text-left">
          <thead>
            <tr>{["Name", "No.", "Position", `Height, ${unit}`, `Reach, ${unit}`, "Libero", "Captain", ""].map((h) => <th key={h} className="pr-1 font-medium text-dim">{h}</th>)}</tr>
          </thead>
          <tbody>
            {list.map((e) => <Entry key={e.id} entry={e} save={save} forget={() => void api.forgetPlayer(e.id).then(then, fail)} />)}
            <Entry entry={blank(team.id, season)} save={save} forget={null} />
          </tbody>
        </table>
      </section>
      <section className="card flex flex-col gap-2">
        <h2 className="font-semibold">Bring in a roster</h2>
        <p className="text-dim">A table with a heading line naming its columns (name, number, position, height, reach, libero, captain), or those columns in that order.</p>
        <textarea className={`${field} h-24 font-mono`} aria-label="Pasted roster" value={pasted} onChange={(e) => setPasted(e.target.value)} placeholder={`name,number,position,height\nAna,7,setter,${unit === "cm" ? "178" : "5'10\""}`} />
        <div className="flex gap-2">
          <button className="button" disabled={!pasted.trim()} onClick={() => bring(pasted)}>Add these</button>
          <button
            className="button"
            onClick={async () => {
              const file = await choose({ filters: [{ name: "Table", extensions: ["csv", "tsv", "txt"] }] });
              if (typeof file === "string") api.readTable(file).then(bring, fail);
            }}
          >
            From a file…
          </button>
        </div>
      </section>
    </div>
  );
}

const COMPARED: [string, Kind, (p: PlayerReport) => Figure][] = [
  ["Attack efficiency", "number", (p) => p.attacking.efficiency],
  ["Kills", "share", (p) => p.attacking.kills],
  ["Attack errors", "share", (p) => p.attacking.errors],
  ["Pass rating", "rating", (p) => p.pass],
  ["Aces", "share", (p) => p.serving.aces],
  ["Serve errors", "share", (p) => p.serving.errors],
  ["Digs kept", "share", (p) => p.digs],
  ["Points added", "number", (p) => p.points_added],
];

function Compare({ data, play }: { data: Season; play: Play }) {
  const players = data.report.players.filter((p) => p.team === 1).sort((a, b) => b.touches - a.touches);
  const [picked, setPicked] = useState<(number | null)[]>([null, null]);
  const two = picked.map((k, i) => players.find((p) => p.key === k) ?? players[i]);
  /** Choosing the player on the other side swaps the two, as nobody is worth comparing with themselves. */
  const pick = (side: number, key: number) => setPicked(two.map((p, i) => (i === side ? key : p.key === key ? two[side].key : p.key)));
  if (players.length < 2) return <p className="text-sm text-dim">Comparing takes two players with touches. Name players in a match first.</p>;
  return (
    <div className="flex flex-col gap-3">
    <section className="card" aria-label="Skills compared">
      <h2 className="heading mb-1">Skills, out of 100</h2>
      <SkillRadar who={two.map((p, i) => ({ name: p.name, subject: p, colour: i ? "var(--chart2)" : "var(--chart1)" }))} play={play} />
    </section>
    <section className="card overflow-x-auto">
      <table className="w-full text-left text-sm">
        <thead>
          <tr>
            <th />
            {two.map((p, i) => (
              <th key={i} className="pb-2 pr-3">
                <select className="button" aria-label={`Player ${i + 1}`} value={p?.key} onChange={(e) => pick(i, Number(e.target.value))}>
                  {players.map((q) => <option key={q.key} value={q.key}>{q.name}</option>)}
                </select>
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          <tr className="border-t border-line">
            <th scope="row" className="py-1 pr-3 font-normal">Touches</th>
            {two.map((p, i) => <td key={i} className="pr-3">{p?.touches}</td>)}
          </tr>
          {COMPARED.map(([label, kind, of]) => (
            <tr key={label} className="border-t border-line">
              <th scope="row" className="py-1 pr-3 font-normal">{label}</th>
              {two.map((p, i) => (
                <td key={i} className="py-1 pr-3">{p && <Value label={`${p.name}: ${label.toLowerCase()}`} figure={of(p)} kind={kind} play={play} />}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      <p className="mt-2 text-xs text-dim">Where two ranges overlap, the video doesn't yet show that one player is better than the other.</p>
    </section>
    </div>
  );
}
