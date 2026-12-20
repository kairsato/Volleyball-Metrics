import { open as pick, save } from "@tauri-apps/plugin-dialog";
import { Architecture } from "./Architecture";
import { JsonStructure } from "./JsonStructure";
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Figure } from "./bindings/Figure";
import type { Note } from "./bindings/Note";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { Report as Data } from "./bindings/Report";
import type { TeamReport } from "./bindings/TeamReport";
import { AttackPanel, DefencePanel, HowScores, ReceivePanel, ServePanel, SetPanel, SkillRadar, teamScope, WinByAction } from "./Analysis";
import { Graph, type Names, pct, type Play, Rotations, ScoreLine } from "./charts";
import { Lead, PlayerGraphs, TeamAndPlayers, TeamsSideBySide } from "./PlayerCharts";
import { Profile } from "./Profile";
import { HowScored } from "./Scored";
import { TeamNames, useTeamName } from "./teams";
import { many } from "./skills";
import { Bars } from "./viz";

type Kind = "share" | "rating" | "efficiency";
const show = (v: number | null, kind: Kind) =>
  v == null ? "–" : kind === "share" ? pct(v) : kind === "rating" ? v.toFixed(2) : `${v >= 0 ? "+" : ""}${v.toFixed(2)}`;

/** A number that plays what it was counted from, with its sample and range. */
function Number_({ label, figure, kind = "share", play }: { label: string; figure: Figure; kind?: Kind; play: Play }) {
  const share = kind === "share";
  if (figure.of === 0) return <span className="text-dim">–</span>;
  return (
    <span>
      <button className="link font-semibold" disabled={!figure.clips.length} onClick={() => play(label, figure.clips)} title="Play what was counted">
        {show(figure.value, kind)}
      </button>{" "}
      <button className="link text-xs text-dim" onClick={() => play(`${label}: all`, [...figure.clips, ...figure.rest])} title="Play all of them">
        {share ? `${figure.count}/${figure.of}` : `n = ${figure.of}`}
      </button>
      {figure.low != null && figure.high != null && (
        <span className="ml-1 text-xs text-dim">
          ({show(figure.low, kind)} to {show(figure.high, kind)})
        </span>
      )}
    </span>
  );
}

type Line = { label: string; kind?: Kind; of: (t: TeamReport) => Figure; help: string };
const KEY: Line[] = [
  { label: "Points won", of: (t) => t.points, help: "Rallies won of those with a winner" },
  { label: "Side-out", of: (t) => t.side_out, help: "Rallies won while receiving" },
  { label: "First-ball side-out", of: (t) => t.first_ball, help: "Rallies won with the first attack after the serve was received" },
  { label: "Break point", of: (t) => t.break_point, help: "Rallies won while serving" },
  { label: "Attack efficiency", kind: "efficiency", of: (t) => t.attacking.efficiency, help: "(Kills − errors − blocked) ÷ attacks" },
  { label: "Pass rating", kind: "rating", of: (t) => t.pass, help: "0 is aced, 3 gives the setter every choice" },
];
const MORE: Line[] = [
  { label: "Aces", of: (t) => t.serving.aces, help: "Share of serves" },
  { label: "Serve errors", of: (t) => t.serving.errors, help: "Share of serves" },
  { label: "Pass rating forced", kind: "rating", of: (t) => t.serving.forced, help: "How the other side passed this team's serves; lower is better" },
  { label: "Kills", of: (t) => t.attacking.kills, help: "Share of attacks" },
  { label: "Attack errors", of: (t) => t.attacking.errors, help: "Share of attacks" },
  { label: "Attacks blocked", of: (t) => t.attacking.blocked, help: "Share of attacks" },
  { label: "Digs kept in play", of: (t) => t.digs, help: "Of digs made" },
];

function Comparison({ title, lines, teams, play }: { title: string; lines: Line[]; teams: TeamReport[]; play: Play }) {
  const teamName = useTeamName();
  return (
    <section className="card overflow-x-auto">
      <h2 className="heading mb-2">{title}</h2>
      <table className="data text-sm">
        <thead>
          <tr>
            <th />
            {teams.map((t) => (
              <th key={t.team}>
                <span className="mr-1 inline-block size-2 rounded-full" style={{ background: `var(--chart${t.team})` }} />
                {teamName(t.team)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {lines.map((l) => (
            <tr key={l.label}>
              <th scope="row" className="font-normal" title={l.help}>{l.label}</th>
              {teams.map((t) => (
                <td key={t.team}>
                  <Number_ label={`${teamName(t.team)}: ${l.label.toLowerCase()}`} figure={l.of(t)} kind={l.kind} play={play} />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

function Notes({ title, notes, player, play }: { title: string; notes: Note[]; player: string; play: Play }) {
  if (!notes.length) return null;
  const say = (n: Note, v: number) => (n.percent ? pct(v) : v.toFixed(2));
  return (
    <div>
      <h4 className="text-xs font-semibold text-dim">{title}</h4>
      <ul>
        {notes.map((n) => (
          <li key={n.measure}>
            <button className="link text-left" onClick={() => play(`${player}: ${n.measure.toLowerCase()}`, n.clips)}>
              {n.measure} <strong>{say(n, n.value)}</strong>
              <span className="text-dim"> · others {say(n, n.others)} · n = {n.from}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function PlayerCard({ p, open, play }: { p: PlayerReport; open: () => void; play: Play }) {
  const teamName = useTeamName();
  const jumps = p.load.reduce((n, l) => n + l.jumps, 0);
  const moved = p.load.reduce((n, l) => n + l.distance_m, 0);
  const fastest = Math.max(0, ...p.load.map((l) => l.top_speed_mps));
  const rows: [string, Figure, Kind?][] = [
    ["Pass rating", p.pass, "rating"],
    ["Attack efficiency", p.attacking.efficiency, "efficiency"],
    ["Aces", p.serving.aces],
    ["Serve errors", p.serving.errors],
    ["Digs kept", p.digs],
  ];
  return (
    <article className="card text-sm" aria-label={p.name}>
      <h3 className="mb-1 flex items-baseline gap-2 font-semibold">
        <span className="size-2 self-center rounded-full" style={{ background: `var(--chart${p.team})` }} />
        <button className="link no-print" onClick={open}>{p.name}</button>
        <span className="hidden print:inline">{p.name}</span>
        <span className="text-xs font-normal text-dim">
          {teamName(p.team)} · {many(p.touches, "touch", "touches")}
        </span>
      </h3>
      {p.points_added.of > 0 && (
        <p title="How much each touch changed the team's chance of winning the rally, added up">
          Points added{" "}
          <button className="link font-semibold" onClick={() => play(`${p.name}: every touch`, p.points_added.clips)}>
            {show(p.points_added.value, "efficiency")}
          </button>
        </p>
      )}
      <Notes title="Strengths" notes={p.strengths} player={p.name} play={play} />
      <Notes title="To work on" notes={p.work_on} player={p.name} play={play} />
          <dl className="mt-1 grid grid-cols-[auto_1fr] gap-x-3">
            {rows
              .filter(([, f]) => f.of > 0)
              .map(([label, f, kind]) => (
                <div key={label} className="contents">
                  <dt className="text-dim">{label}</dt>
                  <dd><Number_ label={`${p.name}: ${label.toLowerCase()}`} figure={f} kind={kind} play={play} /></dd>
                </div>
              ))}
          </dl>
          {p.load.length > 0 && (
            <p className="mt-1 text-xs text-dim">
              <button className="link" disabled={!jumps} onClick={() => play(`${p.name}: jumps`, p.load.flatMap((l) => l.clips))}>
                about {jumps} jumps
              </button>{" "}
              · about {Math.round(moved)} m moved · up to {(fastest * 3.6).toFixed(0)} km/h
            </p>
          )}
      <button className="button no-print mt-2" onClick={open} aria-label={`Analyse ${p.name}`}>Analyse</button>
    </article>
  );
}

const PARTS = ["Overview", "Attack", "Receive", "Set", "Serve and defence", "Players"] as const;
type Part = (typeof PARTS)[number];

/** Where each report was last, so that "Back to report" returns to the same place. */
const kept = new Map<string, { part: Part; picked: number | null; top: number }>();

type Props = {
  /** What the report is of. */
  title: string;
  data: Data | null;
  teams: string[];
  /** Writes the touches to the file chosen. */
  write: (file: string) => Promise<unknown>;
  /** Taking what was found out as the shared JSON file, and bringing another tool's file in. */
  findings?: { exportTo: (file: string) => Promise<unknown>; importFrom: (file: string) => Promise<string>; structure: () => Promise<string> };
  play: Play;
  onClose: () => void;
  /** Shown above the figures. */
  children?: ReactNode;
  /** What a player's figures cover, if not one match. */
  span?: string;
  /** The videos the figures are from, for looking at technique in them. */
  videos: number[];
};

export function Report(props: Props) {
  return (
    <TeamNames.Provider value={props.teams}>
      <Sheet {...props} />
    </TeamNames.Provider>
  );
}

/** One part of the report. All are there for printing; only the chosen one is shown on screen. */
function Panel({ name, shown, children }: { name: Part; shown: Part; children: ReactNode }) {
  return (
    <div role="tabpanel" aria-label={name} className="tabpanel flex flex-col gap-3" data-active={name === shown}>
      {children}
    </div>
  );
}

function Sheet({ title, data, write, findings, play: watch, onClose, children, span, videos }: Props) {
  const teamName = useTeamName();
  const box = useRef<HTMLDivElement>(null);
  const [part, setPart] = useState<Part>(() => kept.get(title)?.part ?? "Overview");
  /** The player whose own page is open in the Players part. */
  const [picked, setPicked] = useState<number | null>(() => kept.get(title)?.picked ?? null);
  const restore = useRef(kept.get(title)?.top ?? 0);
  const choose = (next: Part, player: number | null = picked) => {
    setPart(next);
    setPicked(player);
    kept.set(title, { part: next, picked: player, top: 0 });
  };
  const play: Play = (name, clips) => {
    kept.set(title, { part, picked, top: box.current?.scrollTop ?? 0 });
    watch(name, clips);
  };
  useEffect(() => {
    if (data && box.current && restore.current) {
      box.current.scrollTop = restore.current;
      restore.current = 0;
    }
  }, [data]);
  const [said, setSaid] = useState<string | null>(null);
  const [explaining, setExplaining] = useState(false);
  const [brought, setBrought] = useState<string | null>(null);
  const [shape, setShape] = useState<string | null>(null);
  const exportTo = async () => {
    const file = await save({
      title: "Save the touches",
      defaultPath: `${title.replace(/\.[^.]+$/, "")}.csv`,
      filters: [
        { name: "Table (CSV)", extensions: ["csv"] },
        { name: "Table (Parquet)", extensions: ["parquet"] },
        { name: "DataVolley", extensions: ["dvw"] },
      ],
    });
    if (!file) return;
    write(file).then(() => setSaid(`Saved to ${file}`), (e) => setSaid(String(e)));
  };
  const exportFindings = async () => {
    if (!findings) return;
    const file = await save({
      title: "Save what was found, as JSON",
      defaultPath: `${title.replace(/\.[^.]+$/, "")}.findings.json`,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!file) return;
    setBrought(null);
    findings.exportTo(file).then(() => setSaid(`Saved to ${file}`), (e) => setSaid(String(e)));
  };
  const importFindings = async () => {
    if (!findings) return;
    const file = await pick({ title: "Bring in another tool's findings", multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
    if (typeof file !== "string") return;
    setSaid(null);
    findings.importFrom(file).then(setBrought, (e) => setBrought(String(e)));
  };
  const showShape = () => {
    if (!findings) return;
    findings.structure().then(setShape, (e) => setSaid(String(e)));
  };
  const who = new Map(data?.members.map((m) => [m.key, m.name]));
  const names: Names = (key) => (key === 0 ? "nobody named" : (who.get(key) ?? `#${key}`));
  const sets = [...new Set(data?.points.map((p) => p.set))];
  const teams = data?.teams ?? [];
  const players = [...(data?.players ?? [])].sort((a, b) => a.team - b.team || b.touches - a.touches);
  const chosen = players.find((p) => p.key === picked);
  const scopes = data ? teams.map((t) => teamScope(data, t, teamName(t.team))) : [];
  const heading = (name: string, what: string) => (
    <h2 className="heading mt-2 flex items-center gap-2">
      <span className="size-2 rounded-full" style={{ background: `var(--chart${scopes.find((x) => x.name === name)?.team ?? 1})` }} />
      {name}: {what}
    </h2>
  );

  return (
    <div ref={box} className="report absolute inset-0 z-20 overflow-auto bg-bg p-4">
      <div className="flex flex-col gap-3">
        <header className="flex flex-wrap items-center gap-2">
          <h1 className="title mr-auto">Report · {title}</h1>
          <div className="no-print flex flex-wrap gap-2">
            <button className="button" onClick={() => window.print()}>Print or PDF</button>
            <button className="button" onClick={() => void exportTo()} disabled={!data}>Export…</button>
            {findings && <button className="button" onClick={() => void exportFindings()}>Export JSON…</button>}
            {findings && <button className="button" onClick={() => void importFindings()}>Import JSON…</button>}
            {findings && <button className="button" onClick={showShape}>JSON structure</button>}
            <button className="button" onClick={() => setExplaining(true)}>How it works</button>
            <button className="button primary" onClick={onClose}>Close</button>
          </div>
        </header>
        {explaining && <Architecture onClose={() => setExplaining(false)} />}
        {said && <p role="status" className="no-print text-sm">{said}</p>}
        {shape !== null && <JsonStructure text={shape} onClose={() => setShape(null)} />}
        {brought && <pre role="status" aria-label="Another tool's findings" className="no-print overflow-auto whitespace-pre-wrap rounded-xl border border-line p-2 text-xs">{brought}</pre>}
        {children}
        {!data ? (
          <p className="text-dim" role="status">Nothing to report yet. The report appears once the rallies have been worked out.</p>
        ) : (
          <>
            <p className="text-xs text-dim">
              {data.rallies} rallies, {data.doubtful} of them with a winner worth checking. {data.touches} touches, {data.unattributed} with
              nobody's name against them. Everything is estimated from video by software; ranges would hold the true value nine times in ten
              if the rallies were a fair sample. Click any number to watch it.
            </p>
            <div role="tablist" aria-label="Parts of the report" className="tabs no-print sticky -top-4 z-10 self-start">
              {PARTS.map((p) => (
                <button key={p} role="tab" aria-selected={part === p} className="tab" onClick={() => choose(p)}>{p}</button>
              ))}
            </div>

            <Panel name="Overview" shown={part}>
              <section className="card">
                <h2 className="heading mb-2">{sets.length ? "The story of the match" : "What stands out"}</h2>
                <ul className="mb-2 flex flex-wrap gap-6">
                  {sets.map((set) => {
                    const last = data.points.filter((p) => p.set === set).at(-1)!;
                    return (
                      <li key={set}>
                        <span className="eyebrow block">Set {set}</span>
                        <span className="text-3xl font-semibold">{last.score[0]}–{last.score[1]}</span>
                      </li>
                    );
                  })}
                </ul>
                {data.insights.length === 0 ? (
                  <p className="text-sm text-dim">Nothing stands out far enough, on enough rallies, to be worth saying.</p>
                ) : (
                  <ol className="list-decimal pl-5 text-sm">
                    {[...data.insights]
                      .sort((a, b) => Math.abs(b.points) - Math.abs(a.points))
                      .map((i) => (
                        <li key={i.text}>
                          {i.text}{" "}
                          <button className="link no-print" onClick={() => play(i.text, i.clips)}>Watch {i.clips.length}</button>
                        </li>
                      ))}
                  </ol>
                )}
              </section>

              <div className="grid items-start gap-3 lg:grid-cols-2">
                <Comparison title="The six that matter most" lines={KEY} teams={teams} play={play} />
                <Comparison title="Serving, attacking and defence" lines={MORE} teams={teams} play={play} />
              </div>
              <HowScored scored={data.scored} teams={teams} play={play} />
              <div className="grid items-start gap-3 grid-cols-[repeat(auto-fit,minmax(min(100%,48rem),1fr))]">
                {sets.map((set) => <ScoreLine key={set} points={data.points} set={set} play={play} />)}
              </div>

              <div className="grid items-start gap-3 lg:grid-cols-2">
                {teams.length > 0 && (
                  <section className="card flex flex-col gap-2" aria-label="Skills compared">
                    <h2 className="heading">Skills, out of 100</h2>
                    <SkillRadar who={teams.map((t) => ({ name: teamName(t.team), subject: t, colour: `var(--chart${t.team})` }))} play={play} />
                    <HowScores />
                  </section>
                )}
                <div className="flex flex-col gap-3">
                  {teams.map((t, i) => (
                    <Graph
                      key={t.team}
                      title={`${teamName(t.team)}: rallies won by action`}
                      events="of the rallies with each"
                      note={teams[1 - i] ? `The upright mark is ${teamName(teams[1 - i].team)}.` : undefined}
                    >
                      <WinByAction subject={t} against={teams[1 - i]} name={teamName(t.team)} play={play} />
                    </Graph>
                  ))}
                  <Graph title="Rallies won by length" events="touches by both sides" note="Who wins the short rallies and who the long ones.">
                    {teams.map((t) => (
                      <div key={t.team} className="mb-2 last:mb-0">
                        <p className="eyebrow mb-1">{teamName(t.team)}</p>
                        <Bars rows={t.lengths.map((l) => ({
                          label: l.label,
                          colour: `var(--chart${t.team})`,
                          value: l.won.value,
                          note: `${l.won.count} of ${l.won.of}`,
                          onPick: l.won.clips.length ? () => play(`${teamName(t.team)}: won in ${l.label}`, l.won.clips) : undefined,
                        }))} />
                      </div>
                    ))}
                  </Graph>
                </div>
              </div>

              <TeamsSideBySide teams={teams} play={play} />
              <div className="grid items-start gap-3 grid-cols-[repeat(auto-fit,minmax(min(100%,48rem),1fr))]">
                {sets.map((set) => <Lead key={set} points={data.points} set={set} play={play} />)}
              </div>
              <div className="grid gap-3 md:grid-cols-2">
                {teams.map((t) => <Rotations key={t.team} report={t} play={play} />)}
              </div>
            </Panel>

            <Panel name="Attack" shown={part}>
              {scopes.map((x) => (
                <div key={x.team} className="flex flex-col gap-3">
                  {heading(x.name, "attack")}
                  <AttackPanel scope={x} names={names} play={play} />
                </div>
              ))}
            </Panel>

            <Panel name="Receive" shown={part}>
              <p className="text-sm">
                {teams.map((t) => (
                  <span key={t.team} className="mr-6">
                    {teamName(t.team)}: side-out expected from its passing {pct(t.expected_side_out)}, actual {pct(t.side_out.value)}.
                  </span>
                ))}
              </p>
              {scopes.map((x) => (
                <div key={x.team} className="flex flex-col gap-3">
                  {heading(x.name, "receive")}
                  <ReceivePanel scope={x} names={names} play={play} />
                </div>
              ))}
            </Panel>

            <Panel name="Set" shown={part}>
              {scopes.map((x) => (
                <div key={x.team} className="flex flex-col gap-3">
                  {heading(x.name, "set")}
                  <SetPanel scope={x} names={names} play={play} />
                </div>
              ))}
            </Panel>

            <Panel name="Serve and defence" shown={part}>
              {scopes.map((x, i) => (
                <div key={x.team} className="flex flex-col gap-3">
                  {heading(x.name, "serve")}
                  <ServePanel scope={x} names={names} play={play} />
                  {heading(x.name, "block and dig")}
                  <p className="text-sm">
                    <button className="link" disabled={!teams[i].block_points.of} onClick={() => play(`${x.name}: block points`, teams[i].block_points.clips)}>
                      {many(teams[i].block_points.count, "block point")}
                    </button>
                    {teams[i].blocks_per_set == null ? "" : ` (${teams[i].blocks_per_set!.toFixed(1)} blocks a set)`}
                  </p>
                  <DefencePanel scope={x} names={names} play={play} />
                </div>
              ))}
            </Panel>

            <Panel name="Players" shown={part}>
              {chosen ? (
                <>
                  <button className="button no-print self-start" onClick={() => choose("Players", null)}>← All players</button>
                  <Profile report={data} player={chosen} teamName={teamName(chosen.team)} play={play} span={span} videos={videos} />
                </>
              ) : (
                <>
                  <div className="grid gap-3 grid-cols-[repeat(auto-fill,minmax(min(100%,21rem),1fr))]">
                    {players.map((p) => <PlayerCard key={p.key} p={p} open={() => choose("Players", p.key)} play={play} />)}
                  </div>
                  <h2 className="heading">Players against their team</h2>
                  {teams.map((t) => {
                    const mine = players.filter((p) => p.team === t.team);
                    return mine.length > 0 && <TeamAndPlayers key={t.team} team={t} players={mine} play={play} />;
                  })}
                  <h2 className="heading">Players side by side</h2>
                  <PlayerGraphs players={players} play={play} />
                  {players.some((p) => p.load.length) && (
                    <Graph title="Jumps by set" events="estimated from the video">
                      <table className="data text-sm">
                        <thead>
                          <tr>
                            <th>Player</th>
                            {sets.map((s) => <th key={s}>Set {s}</th>)}
                          </tr>
                        </thead>
                        <tbody>
                          {players.map((p) => (
                            <tr key={p.key}>
                              <th scope="row" className="font-normal">{p.name}</th>
                              {sets.map((s) => {
                                const l = p.load.find((l) => l.set === s);
                                return (
                                  <td key={s}>
                                    {l ? (
                                      <button className="link" disabled={!l.jumps} onClick={() => play(`${p.name}: jumps in set ${s}`, l.clips)}>
                                        {l.jumps}
                                        {l.jump_m == null ? "" : ` · ${Math.round(l.jump_m * 100)} cm`}
                                      </button>
                                    ) : (
                                      "–"
                                    )}
                                  </td>
                                );
                              })}
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </Graph>
                  )}
                </>
              )}
            </Panel>
          </>
        )}
      </div>
    </div>
  );
}
