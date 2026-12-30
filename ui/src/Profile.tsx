/** Everything about one player: from one match, or over all of them. */
import { type ReactNode, useState } from "react";
import { ActionMix, AttackPanel, DefencePanel, HowScores, playerScope, ReceivePanel, ServePanel, SetPanel, SkillRadar, TipList, WinByAction } from "./Analysis";
import type { Action } from "./bindings/Action";
import type { Figure } from "./bindings/Figure";
import type { Note } from "./bindings/Note";
import type { OnTeam } from "./bindings/OnTeam";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { Report } from "./bindings/Report";
import type { Season } from "./bindings/Season";
import { Graph, type Names, pct, type Play } from "./charts";
import { against, many, signed, SKILLS, type Subject, touchesOf } from "./skills";
import { SortTable } from "./SortTable";
import { namedOpponents, type Played, record, UNNAMED } from "./squads";
import { TechniqueView } from "./Technique";
import { date, tall } from "./units";
import { Avatar, type Kind, show, type Slice, Stat, TrendChart, Donut } from "./viz";

const TABS = ["Overview", "Attack", "Receive", "Set", "Serve", "Defence", "Technique", "Matches"] as const;
type Tab = (typeof TABS)[number];

/** The tab each profile was last on, so that coming back from watching a clip finds it again. */
const remembered = new Map<number, Tab>();

type Props = {
  report: Report;
  player: PlayerReport;
  /** The team the figures are for, or several. */
  teamName: string;
  /** Their place on each of those teams; nothing when the report is of one match. */
  teams?: OnTeam[];
  /** Over all matches; nothing when the report is of one match. */
  season?: Played;
  /** What the figures cover, when there is no season. */
  span?: string;
  play: Play;
  /** The videos they played in, for looking at technique. */
  videos: number[];
  /** Chooses which team's matches are counted, shown beside the tabs. */
  limit?: ReactNode;
  /** Opens a match from the list of them. */
  onOpenMatch?: (video: number) => void;
};

/** Where someone plays, and how tall they are. */
function placesOf(teams: OnTeam[]) {
  const role = ({ entry: e }: OnTeam) => [e.number && `No. ${e.number}`, e.position, e.libero && "Libero", e.captain && "Captain"].filter(Boolean);
  const height = teams.find((t) => t.entry.height_cm)?.entry.height_cm;
  const places = teams.length > 1 ? teams.map((t) => [t.team.name, role(t).length > 0 && `(${role(t).join(", ")})`].filter(Boolean).join(" ")) : teams.flatMap((t) => [t.team.name, ...role(t)]);
  return [...places, height && tall(height)].filter(Boolean).join(" · ");
}

export function Profile({ report, player, teamName, teams, season, span, play, videos, limit, onOpenMatch }: Props) {
  const [tab, setTab] = useState<Tab>(() => remembered.get(player.key) ?? "Overview");
  const choose = (next: Tab) => {
    remembered.set(player.key, next);
    setTab(next);
  };
  const who = new Map(report.members.map((m) => [m.key, m.name]));
  const names: Names = (key) => (key === 0 ? "nobody named" : (who.get(key) ?? `#${key}`));
  const scope = playerScope(report, player);
  const matches = season?.matches.filter((m) => m.players.some((p) => p.key === player.key)) ?? [];
  const net = player.scored.count - player.gave.count;
  const about = teams ? placesOf(teams) : teamName;

  return (
    <div className="flex flex-col gap-4">
      <header className="card flex flex-wrap items-center gap-4">
        <Avatar name={player.name} size={64} />
        <div className="min-w-0 flex-1">
          <h1 className="title">{player.name}</h1>
          <p className="text-dim">{about}</p>
          <p className="text-xs text-dim">
            {many(player.touches, "touch", "touches")} {season ? `in ${matches.length} ${matches.length === 1 ? "match" : "matches"}` : (span ?? "in this match")}, read from video by software.
            {player.touches < 30 && " That is few, so read the shares as a first look."}
          </p>
        </div>
      </header>

      <div className="stats">
        <Stat label="Points won" value={player.scored.count} sub="aces, kills and blocks" onClick={player.scored.clips.length ? () => play(`${player.name}: points won`, player.scored.clips) : undefined} />
        <Stat label="Given away" value={player.gave.count} sub="errors and blocked attacks" onClick={player.gave.clips.length ? () => play(`${player.name}: points given away`, player.gave.clips) : undefined} />
        <Stat label="Balance" value={net > 0 ? `+${net}` : net} sub="won less given away" />
        <Stat label="Points added" value={player.points_added.of ? signed(player.points_added.value) : "–"} hint="How much each touch changed the chance of winning the rally, added up" />
        <Stat label="Won when involved" value={pct(player.involved.value)} sub={`${player.involved.count} of ${player.involved.of} rallies`} onClick={player.involved.clips.length ? () => play(`${player.name}: rallies won`, player.involved.clips) : undefined} />
      </div>

      <div className="no-print flex flex-wrap items-center gap-2">
        <div role="tablist" aria-label="What to analyse" className="tabs mr-auto">
          {TABS.filter((t) => t !== "Matches" || season).map((t) => (
            <button key={t} role="tab" aria-selected={tab === t} className="tab" onClick={() => choose(t)}>{t}</button>
          ))}
        </div>
        {limit}
      </div>

      <div role="tabpanel" aria-label={tab} className="flex flex-col gap-4">
        {tab === "Overview" && <Overview report={report} player={player} teamName={teamName} play={play} />}
        {tab === "Attack" && <AttackPanel scope={scope} names={names} play={play} />}
        {tab === "Receive" && <ReceivePanel scope={scope} names={names} play={play} />}
        {tab === "Set" && <SetPanel scope={scope} names={names} play={play} />}
        {tab === "Serve" && <ServePanel scope={scope} names={names} play={play} />}
        {tab === "Defence" && <DefencePanel scope={scope} names={names} play={play} />}
        {tab === "Technique" && <TechniqueView videos={videos} playerKeys={teams?.map((t) => t.key) ?? [player.key]} play={play} />}
        {tab === "Matches" && season && onOpenMatch && <Matches season={season} player={player} play={play} onOpenMatch={onOpenMatch} />}
      </div>
    </div>
  );
}

function Overview({ report, player, teamName, play }: { report: Report; player: PlayerReport; teamName: string; play: Play }) {
  const [other, setOther] = useState(0);
  const team = report.teams.find((t) => t.team === player.team);
  const teammates = report.players.filter((p) => p.team === player.team && p.key !== player.key);
  const compared = teammates.find((p) => p.key === other);
  return (
    <>
      <div className="grid items-start gap-4 lg:grid-cols-2">
        <section className="card flex flex-col gap-2" aria-label="Skills">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="heading mr-auto">Skills, out of 100</h2>
            {teammates.length > 0 && (
              <label className="no-print flex items-center gap-1.5 text-sm text-dim">
                Compare with
                <select className="button" aria-label="Compare with" value={other} onChange={(e) => setOther(Number(e.target.value))}>
                  <option value={0}>nobody</option>
                  {teammates.map((p) => <option key={p.key} value={p.key}>{p.name}</option>)}
                </select>
              </label>
            )}
          </div>
          <SkillRadar
            who={[
              { name: player.name, subject: player, colour: "var(--accent)" },
              ...(team ? [{ name: `${teamName} average`, subject: team, colour: "var(--dim)", dashed: true }] : []),
              ...(compared ? [{ name: compared.name, subject: compared, colour: "var(--chart2)" }] : []),
            ]}
            play={play}
          />
          <HowScores />
        </section>
        <div className="flex flex-col gap-4">
          {team && <ProsAndCons player={player} team={team} play={play} />}
          <section className="flex flex-col gap-2" aria-label="What to practise">
            <h2 className="heading">What to practise</h2>
            <div className="flex flex-col gap-3 [&>ul]:grid-cols-1">
              <TipList tips={player.tips} play={play} limit={3} />
            </div>
          </section>
        </div>
      </div>

      <div className="grid items-start gap-4 xl:grid-cols-3 lg:grid-cols-2">
        <Graph title={`${player.name}: what they do`} events="their touches by kind">
          <ActionMix subject={player} name={player.name} play={play} />
        </Graph>
        <ShareOfTeam report={report} me={player} play={play} />
        <Graph
          title={`${player.name}: rallies won by action`}
          events="of the rallies they did each in"
          note="How often the team won the rallies in which this player did each thing."
        >
          <WinByAction subject={player} against={team} markName="the whole team" name={player.name} play={play} />
        </Graph>
      </div>
    </>
  );
}

/** Where the player stands above or below the team, in scores and in single figures. */
function ProsAndCons({ player, team, play }: { player: PlayerReport; team: Report["teams"][number]; play: Play }) {
  const say = (n: Note, v: number) => (n.percent ? pct(v) : v.toFixed(2));
  const column = (title: string, sign: 1 | -1, notes: Note[]) => {
    const gaps = against(player, team, sign);
    return (
      <div className="flex min-w-0 flex-col gap-1.5">
        <h3 className="flex items-center gap-1.5 text-sm font-semibold">
          <span className="size-2 rounded-full" style={{ background: sign > 0 ? "var(--good)" : "var(--critical)" }} aria-hidden="true" />
          {title}
        </h3>
        {gaps.map((g) => (
          <button key={g.skill.action} className="cursor-pointer text-left text-sm" onClick={() => play(`${player.name}: ${g.skill.many.toLowerCase()}`, g.clips)}>
            <span className="font-medium">{g.skill.name}</span> <strong>{g.gap > 0 ? "+" : ""}{Math.round(g.gap)}</strong>
            <span className="block text-xs text-dim">{g.detail}</span>
          </button>
        ))}
        {notes.map((n) => (
          <button key={n.measure} className="cursor-pointer text-left text-sm" onClick={() => play(`${player.name}: ${n.measure.toLowerCase()}`, n.clips)}>
            <span className="font-medium">{n.measure}</span> <strong>{say(n, n.value)}</strong>
            <span className="block text-xs text-dim">teammates {say(n, n.others)} · from {n.from}</span>
          </button>
        ))}
        {gaps.length + notes.length === 0 && <p className="text-sm text-dim">Nothing far from the team yet.</p>}
      </div>
    );
  };
  return (
    <section className="card" aria-label="Pros and cons">
      <h2 className="heading mb-2">Pros and cons, against the team</h2>
      <div className="grid grid-cols-2 gap-4">
        {column("Pros", 1, player.strengths)}
        {column("Cons", -1, player.work_on)}
      </div>
    </section>
  );
}

/** How much of the team's work the player did, of every kind or of one. */
function ShareOfTeam({ report, me, play }: { report: Report; me: PlayerReport; play: Play }) {
  const [action, setAction] = useState<Action | "all">("all");
  const team = report.teams.find((t) => t.team === me.team);
  const count = (s: Subject) => (action === "all" ? s.doing.reduce((n, d) => n + d.touches.count, 0) : touchesOf(s, action));
  const clips = (s: Subject) => s.doing.filter((d) => action === "all" || d.action === action).flatMap((d) => d.touches.clips);
  const mates = report.players.filter((p) => p.team === me.team && p.key !== me.key).sort((a, b) => count(b) - count(a));
  const unnamed = team ? Math.max(0, count(team) - count(me) - mates.reduce((n, p) => n + count(p), 0)) : 0;
  const slices: Slice[] = [
    { label: me.name, value: count(me), colour: "var(--accent)", clips: clips(me) },
    ...mates.map((p) => ({ label: p.name, value: count(p), colour: "color-mix(in srgb, var(--dim) 65%, var(--panel))", clips: clips(p) })),
    { label: "Nobody named", value: unnamed, colour: "var(--line-2)" },
  ];
  const total = slices.reduce((n, s) => n + s.value, 0);
  const what = action === "all" ? "touches" : `${SKILLS.find((s) => s.action === action)!.many.toLowerCase()}`;
  return (
    <Graph title={`${me.name}: share of the team's work`} events={`${total} by the team`}>
      <label className="no-print mb-2 flex items-center gap-1.5 text-sm text-dim">
        Of
        <select className="button" aria-label="Share of" value={action} onChange={(e) => setAction(e.target.value as Action | "all")}>
          <option value="all">all touches</option>
          {SKILLS.map((s) => <option key={s.action} value={s.action}>{s.many.toLowerCase()}</option>)}
        </select>
      </label>
      <Donut slices={slices} centre={{ value: total ? pct(count(me) / total) : "–", label: "theirs" }} label={`${me.name}: share of the team's ${what}`} onPick={(s) => play(`${s.label}: ${what}`, s.clips!)} />
    </Graph>
  );
}

const MEASURES: { name: string; kind: Kind; of: (p: Season["matches"][number]["players"][number]) => Season["matches"][number]["points"] }[] = [
  { name: "Won when involved", kind: "share", of: (p) => p.involved },
  { name: "Attack efficiency", kind: "number", of: (p) => p.efficiency },
  { name: "Pass rating", kind: "rating", of: (p) => p.pass },
  { name: "Points added", kind: "number", of: (p) => p.points_added },
];

type Mine = { match: Season["matches"][number]; me: Season["matches"][number]["players"][number] };
const sum = <T,>(rows: T[], of: (row: T) => number) => rows.reduce((n, r) => n + of(r), 0);
/** A share or a mean over several matches, each counting for as much as is behind it. */
const over = <T,>(rows: T[], of: (row: T) => Figure) => {
  const had = rows.map(of).filter((f) => f.of > 0 && f.value != null);
  return had.length ? sum(had, (f) => f.value! * f.of) / sum(had, (f) => f.of) : null;
};
const won = (o: { won: number; of: number }) => (
  <><strong>{pct(o.of ? o.won / o.of : null)}</strong> <span className="text-xs text-dim">{o.won} of {o.of}</span></>
);

function Matches({ season, player, play, onOpenMatch }: { season: Played; player: PlayerReport; play: Play; onOpenMatch: (video: number) => void }) {
  const [measure, setMeasure] = useState(0);
  const mine: Mine[] = season.matches.flatMap((m) => {
    const me = m.players.find((p) => p.key === player.key);
    return me ? [{ match: m, me }] : [];
  });
  const m = MEASURES[measure];
  const teams = [...new Set(mine.map((x) => x.match.team))];
  const points = mine.map(({ match, me }) => ({ label: date(match.date) || match.name, figure: m.of(me) }));
  // Each opponent once for each team that met them, so that neither's record is taken for the other's.
  const met = teams.flatMap((team) => {
    const theirs = { matches: mine.filter((x) => x.match.team === team).map((x) => x.match) };
    return namedOpponents(theirs).length ? record(theirs).map((o) => ({ ...o, team })) : [];
  });
  return (
    <>
      <SortTable title="Match by match" one="match" several="matches" rows={mine} keyOf={(r) => `${r.match.video} ${r.match.team}`}
        groups={[{ name: "Team", of: (r) => r.match.team }, { name: "Against", of: (r) => r.match.opponent || UNNAMED }]}
        columns={[
          ...(mine.some((x) => x.match.date) ? [{ name: "Date", of: (r: Mine) => r.match.date, show: (r: Mine) => date(r.match.date) || "–" }] : []),
          { name: "Match", of: (r) => r.match.name, show: (r) => <button className="link text-left font-medium" title="Open this match" onClick={() => onOpenMatch(r.match.video)}>{r.match.name}</button> },
          { name: "Team", of: (r) => r.match.team },
          { name: "Against", of: (r) => r.match.opponent },
          { name: "Touches", of: (r) => r.me.touches, total: (l) => sum(l, (r) => r.me.touches) },
          { name: "Won", of: (r) => r.me.scored.count, total: (l) => sum(l, (r) => r.me.scored.count) },
          { name: "Given away", of: (r) => r.me.gave.count, total: (l) => sum(l, (r) => r.me.gave.count) },
          { name: "Won when involved", of: (r) => r.me.involved.value, show: (r) => pct(r.me.involved.value), total: (l) => pct(over(l, (r) => r.me.involved)) },
          { name: "Pass", of: (r) => (r.me.pass.of ? r.me.pass.value : null), show: (r) => (r.me.pass.of ? show(r.me.pass.value, "rating") : "–"), total: (l) => show(over(l, (r) => r.me.pass), "rating") },
          { name: "Attack eff.", of: (r) => (r.me.efficiency.of ? r.me.efficiency.value : null), show: (r) => (r.me.efficiency.of ? show(r.me.efficiency.value, "number") : "–"), total: (l) => show(over(l, (r) => r.me.efficiency), "number") },
        ]} />
      <div className="flex flex-col gap-2">
        <label className="no-print flex items-center gap-1.5 self-start text-sm text-dim">
          Trend of
          <select className="button" aria-label="Trend of" value={measure} onChange={(e) => setMeasure(Number(e.target.value))}>
            {MEASURES.map((x, i) => <option key={x.name} value={i}>{x.name}</option>)}
          </select>
        </label>
        <TrendChart title={`${player.name}: ${m.name.toLowerCase()}`} points={points} kind={m.kind} average={null} play={play} />
      </div>
      {met.length > 0 && (
        <SortTable title="Against each opponent" one="opponent" several="opponents" rows={met} keyOf={(o) => `${o.team} ${o.name}`}
          note="Rallies the team won in the matches this player touched the ball in. Scores are the last seen in each set."
          groups={[{ name: "Team", of: (o) => o.team }, { name: "Opponent", of: (o) => o.name, each: ["team", "teams"] }]}
          columns={[
            { name: "Opponent", of: (o) => o.name, show: (o) => <span className="font-medium">{o.name}</span> },
            { name: "Team", of: (o) => o.team },
            { name: "Matches", of: (o) => o.matches, total: (l) => sum(l, (o) => o.matches) },
            { name: "Set scores", of: (o) => o.scores.filter(([a, b]) => a > b).length - o.scores.filter(([a, b]) => a < b).length, show: (o) => o.scores.map(([a, b]) => `${a}–${b}`).join(", ") || "–" },
            { name: "Rallies won", of: (o) => (o.of ? o.won / o.of : null), show: won, total: (l) => won({ won: sum(l, (o) => o.won), of: sum(l, (o) => o.of) }) },
          ]} />
      )}
    </>
  );
}
