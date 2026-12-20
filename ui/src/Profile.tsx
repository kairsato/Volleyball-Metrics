/** Everything about one player: from one match, or over all of them. */
import { useState } from "react";
import { ActionMix, AttackPanel, DefencePanel, HowScores, playerScope, ReceivePanel, ServePanel, SetPanel, SkillRadar, TipList, WinByAction } from "./Analysis";
import type { Action } from "./bindings/Action";
import type { Note } from "./bindings/Note";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { Report } from "./bindings/Report";
import type { RosterEntry } from "./bindings/RosterEntry";
import type { Season } from "./bindings/Season";
import { Graph, type Names, pct, type Play } from "./charts";
import { against, many, signed, SKILLS, type Subject, touchesOf } from "./skills";
import { record } from "./squads";
import { TechniqueView } from "./Technique";
import { Avatar, type Kind, show, type Slice, Stat, TrendChart, Donut } from "./viz";

const TABS = ["Overview", "Attack", "Receive", "Set", "Serve", "Defence", "Technique", "Matches"] as const;
type Tab = (typeof TABS)[number];

/** The tab each profile was last on, so that coming back from watching a clip finds it again. */
const remembered = new Map<number, Tab>();

type Props = {
  report: Report;
  player: PlayerReport;
  teamName: string;
  entry?: RosterEntry;
  /** Over all matches; nothing when the report is of one match. */
  season?: Season;
  /** What the figures cover, when there is no season. */
  span?: string;
  play: Play;
  /** The videos they played in, for looking at technique. */
  videos: number[];
};

export function Profile({ report, player, teamName, entry, season, span, play, videos }: Props) {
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
  const about = [teamName, entry?.number && `No. ${entry.number}`, entry?.position, entry?.libero && "Libero", entry?.captain && "Captain", entry?.height_cm && `${entry.height_cm} cm`]
    .filter(Boolean)
    .join(" · ");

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

      <div role="tablist" aria-label="What to analyse" className="tabs no-print self-start">
        {TABS.filter((t) => t !== "Matches" || season).map((t) => (
          <button key={t} role="tab" aria-selected={tab === t} className="tab" onClick={() => choose(t)}>{t}</button>
        ))}
      </div>

      <div role="tabpanel" aria-label={tab} className="flex flex-col gap-4">
        {tab === "Overview" && <Overview report={report} player={player} teamName={teamName} play={play} />}
        {tab === "Attack" && <AttackPanel scope={scope} names={names} play={play} />}
        {tab === "Receive" && <ReceivePanel scope={scope} names={names} play={play} />}
        {tab === "Set" && <SetPanel scope={scope} names={names} play={play} />}
        {tab === "Serve" && <ServePanel scope={scope} names={names} play={play} />}
        {tab === "Defence" && <DefencePanel scope={scope} names={names} play={play} />}
        {tab === "Technique" && <TechniqueView videos={videos} playerKey={player.key} play={play} />}
        {tab === "Matches" && season && <Matches season={season} player={player} play={play} />}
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

function Matches({ season, player, play }: { season: Season; player: PlayerReport; play: Play }) {
  const [measure, setMeasure] = useState(0);
  const mine = season.matches.flatMap((m) => {
    const me = m.players.find((p) => p.key === player.key);
    return me ? [{ match: m, me }] : [];
  });
  const m = MEASURES[measure];
  const points = mine.map(({ match, me }) => ({ label: match.date || match.name, figure: m.of(me) }));
  const opponents = record({ ...season, matches: mine.map((x) => x.match) });
  return (
    <>
      <section className="card overflow-x-auto" aria-label="Match by match">
        <h2 className="heading mb-2">Match by match</h2>
        <table className="data text-sm">
          <thead>
            <tr>{["Date", "Match", "Against", "Touches", "Won", "Given away", "Won when involved", "Pass", "Attack eff."].map((h) => <th key={h}>{h}</th>)}</tr>
          </thead>
          <tbody>
            {mine.map(({ match, me }) => (
              <tr key={match.video}>
                <td>{match.date || "–"}</td>
                <td>{match.name}</td>
                <td>{match.opponent || "–"}</td>
                <td>{me.touches}</td>
                <td>{me.scored.count}</td>
                <td>{me.gave.count}</td>
                <td>{pct(me.involved.value)}</td>
                <td>{me.pass.of ? show(me.pass.value, "rating") : "–"}</td>
                <td>{me.efficiency.of ? show(me.efficiency.value, "number") : "–"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      <div className="flex flex-col gap-2">
        <label className="no-print flex items-center gap-1.5 self-start text-sm text-dim">
          Trend of
          <select className="button" aria-label="Trend of" value={measure} onChange={(e) => setMeasure(Number(e.target.value))}>
            {MEASURES.map((x, i) => <option key={x.name} value={i}>{x.name}</option>)}
          </select>
        </label>
        <TrendChart title={`${player.name}: ${m.name.toLowerCase()}`} points={points} kind={m.kind} average={null} play={play} />
      </div>
      <section className="card overflow-x-auto" aria-label="Against each opponent">
        <h2 className="heading mb-1">Against each opponent</h2>
        <p className="mb-2 text-xs text-dim">Rallies the team won in the matches this player touched the ball in. Scores are the last seen in each set.</p>
        <table className="data text-sm">
          <thead>
            <tr>{["Opponent", "Matches", "Set scores", "Rallies won"].map((h) => <th key={h}>{h}</th>)}</tr>
          </thead>
          <tbody>
            {opponents.map((o) => (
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
    </>
  );
}
