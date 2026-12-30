import { lazy, type ReactNode, Suspense, useEffect, useRef, useState } from "react";
import type { Figure } from "./bindings/Figure";
import type { Insight } from "./bindings/Insight";
import type { Note } from "./bindings/Note";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { Report as Data } from "./bindings/Report";
import type { Scored } from "./bindings/Scored";
import type { TeamReport } from "./bindings/TeamReport";
import type { Why } from "./bindings/Why";
import { TipList } from "./Analysis";
import { pct, type Play, ScoreLine } from "./charts";
import { type PlayRef, playsOf } from "./plays";
import { Profile } from "./Profile";
import { HowScored } from "./Scored";
import { TeamNames, useTeamName } from "./teams";
import { type At, startOf, TechniqueHighlights } from "./Technique";
import { many, signed } from "./skills";

const Insights = lazy(() => import("./Insights"));

type Kind = "share" | "rating" | "efficiency";
const show = (v: number | null, kind: Kind) =>
  v == null ? "–" : kind === "share" ? pct(v) : kind === "rating" ? v.toFixed(2) : signed(v);

/** A number that plays what it was counted from, with its sample and range. */
function Number_({ label, figure, kind = "share", range = true, play }: { label: string; figure: Figure; kind?: Kind; range?: boolean; play: Play }) {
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
      {range && figure.low != null && figure.high != null && (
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

const Dot = ({ team }: { team: number }) => <span className="mr-1.5 inline-block size-2 flex-none rounded-full" style={{ background: `var(--chart${team})` }} />;

/** The findings with most at stake, each with the moments behind it. A short match
 *  has few or none, so what is left is where the two sides' points differed most. */
const FINDINGS = 5;
const POINTS: Record<Why, string> = {
  ace: "from serves not received",
  kill: "from attacks not dug",
  block: "from blocks",
  serve_error: "from serves the other side missed",
  attack_error: "from attacks the other side hit out or into the net",
  ball_error: "from balls the other side lost",
  net_touch: "from the other side touching the net",
  fault: "from other faults by the other side",
  unclear: "",
};
function Decided({ insights, scored, sets, play }: { insights: Insight[]; scored: Scored[]; sets: { set: number; score: [number, number] }[]; play: Play }) {
  const teamName = useTeamName();
  const [all, setAll] = useState(false);
  const found = [...insights].sort((a, b) => Math.abs(b.points) - Math.abs(a.points));
  const gaps = scored
    .filter((s) => s.why !== "unclear")
    .map((s) => {
      const [one, two] = s.clips.map((c) => c.length);
      const team = one >= two ? 1 : 2;
      return { why: s.why, team, more: Math.max(one, two), fewer: Math.min(one, two), clips: s.clips[team - 1] };
    })
    .filter((g) => g.more - g.fewer >= 2)
    .sort((a, b) => b.more - b.fewer - (a.more - a.fewer))
    .slice(0, Math.max(0, 3 - found.length));
  return (
    <section className="card" aria-label={sets.length ? "What decided it" : "What stands out"}>
      <h2 className="heading mb-2">{sets.length ? "What decided it" : "What stands out"}</h2>
      {sets.length > 0 && (
        <ul className="mb-3 flex flex-wrap gap-6">
          {sets.map(({ set, score }) => (
            <li key={set}>
              <span className="eyebrow block">Set {set}</span>
              <span className="text-3xl font-semibold">{score[0]}–{score[1]}</span>
            </li>
          ))}
        </ul>
      )}
      {found.length + gaps.length === 0 ? (
        <p className="text-sm text-dim">Nothing stands out far enough, on enough rallies, to be worth saying.</p>
      ) : (
        <ol className="flex flex-col gap-2 text-sm">
          {(all ? found : found.slice(0, FINDINGS)).map((i) => (
            <li key={`${i.team} ${i.text}`} className="border-l-2 pl-3" style={{ borderColor: `var(--chart${i.team})` }}>
              <span className="font-semibold">{teamName(i.team)}: </span>
              {i.text}{" "}
              {i.clips.length > 0 && <button className="link no-print" onClick={() => play(i.text, i.clips)}>Watch {i.clips.length}</button>}
            </li>
          ))}
          {gaps.map((g) => {
            const what = POINTS[g.why];
            return (
              <li key={g.why} className="border-l-2 pl-3" style={{ borderColor: `var(--chart${g.team})` }}>
                <span className="font-semibold">{teamName(g.team)}: </span>
                {many(g.more, "point")} {what}, against {g.fewer} for {teamName(3 - g.team)}.{" "}
                <button className="link no-print" onClick={() => play(`${teamName(g.team)}: points ${what}`, g.clips)}>Watch {g.clips.length}</button>
              </li>
            );
          })}
        </ol>
      )}
      {found.length > FINDINGS && (
        <button className="link no-print mt-2 text-sm" onClick={() => setAll(!all)}>{all ? "Show fewer" : `Show all ${found.length}`}</button>
      )}
    </section>
  );
}

/** Who changed the match most, the best first. A name opens everything about them. */
const STANDOUTS = 8;
function Standouts({ players, open, play }: { players: PlayerReport[]; open: (key: number) => void; play: Play }) {
  const teamName = useTeamName();
  const [all, setAll] = useState(false);
  const ranked = [...players].sort((a, b) => (b.points_added.value ?? 0) - (a.points_added.value ?? 0) || b.touches - a.touches);
  if (!ranked.length) return null;
  // Only where someone was judged on enough to say: in a short match nobody is.
  const shown = all ? ranked : ranked.slice(0, STANDOUTS);
  const best = shown.some((p) => p.strengths.length);
  const worst = shown.some((p) => p.work_on.length);
  const note = (p: PlayerReport, n: Note | undefined) =>
    n ? (
      <button className="link text-left" disabled={!n.clips.length} onClick={() => play(`${p.name}: ${n.measure.toLowerCase()}`, n.clips)}>
        {n.measure} {n.percent ? pct(n.value) : n.value.toFixed(2)} <span className="text-xs text-dim">others {n.percent ? pct(n.others) : n.others.toFixed(2)}</span>
      </button>
    ) : (
      <span className="text-dim">–</span>
    );
  return (
    <section className="card overflow-x-auto" aria-label="Who stood out">
      <h2 className="heading">Who stood out</h2>
      <p className="mb-2 text-xs text-dim">In order of points added: how much each touch changed their team's chance of winning the rally, added up. Click a name for everything about them.</p>
      <table className="data text-sm">
        <thead>
          <tr>{["Player", "Points added", "Won", "Given away", "Attack efficiency", "Pass rating", ...(best ? ["Better than others at"] : []), ...(worst ? ["To work on"] : [])].map((h) => <th key={h} scope="col">{h}</th>)}</tr>
        </thead>
        <tbody>
          {shown.map((p) => (
            <tr key={p.key}>
              <th scope="row" className="whitespace-nowrap font-normal">
                <Dot team={p.team} />
                <button className="link font-semibold" onClick={() => open(p.key)}>{p.name}</button>{" "}
                <span className="text-xs text-dim">{teamName(p.team)} · {many(p.touches, "touch", "touches")}</span>
              </th>
              <td>
                {p.points_added.of > 0 ? (
                  <button className="link font-semibold" onClick={() => play(`${p.name}: every touch`, p.points_added.clips)}>{signed(p.points_added.value)}</button>
                ) : "–"}
              </td>
              <td><button className="link" disabled={!p.scored.clips.length} onClick={() => play(`${p.name}: points won`, p.scored.clips)}>{p.scored.count}</button></td>
              <td><button className="link" disabled={!p.gave.clips.length} onClick={() => play(`${p.name}: points given away`, p.gave.clips)}>{p.gave.count}</button></td>
              <td><Number_ label={`${p.name}: attack efficiency`} figure={p.attacking.efficiency} kind="efficiency" range={false} play={play} /></td>
              <td><Number_ label={`${p.name}: pass rating`} figure={p.pass} kind="rating" range={false} play={play} /></td>
              {best && <td>{note(p, p.strengths[0])}</td>}
              {worst && <td>{note(p, p.work_on[0])}</td>}
            </tr>
          ))}
        </tbody>
      </table>
      {ranked.length > STANDOUTS && (
        <button className="link no-print mt-2 text-sm" onClick={() => setAll(!all)}>{all ? "Show fewer" : `Show all ${ranked.length}`}</button>
      )}
    </section>
  );
}

/** Predictive insights over these videos, as part of the page. */
function Predicted({ videos, at }: { videos: Video[]; at: At }) {
  const [plays, setPlays] = useState<PlayRef[] | null>(null);
  const [trouble, setTrouble] = useState<string | null>(null);
  const list = JSON.stringify(videos);
  useEffect(() => {
    let live = true;
    playsOf(JSON.parse(list) as Video[]).then((p) => live && setPlays(p), (e) => live && setTrouble(String(e)));
    return () => {
      live = false;
    };
  }, [list]);
  if (trouble) return <p className="card text-bad" role="alert">{trouble}</p>;
  const opening = <p className="card text-dim" role="status">Opening Predictive insights…</p>;
  if (!plays) return opening;
  if (!plays.length) return <p className="card text-dim">No play with a set in it was found, so there is nothing to look at yet.</p>;
  return (
    <Suspense fallback={opening}>
      <Insights plays={plays} start={startOf(plays, at)} tab={at.tab} />
    </Suspense>
  );
}

const PARTS = ["Highlights", "Insights"] as const;
type Part = (typeof PARTS)[number];
type Video = { id: number; name: string };

/** Where each was last, so that "Back to metrics" returns to the same place. */
const kept = new Map<string, { part: Part; picked: number | null; top: number }>();

type Props = {
  /** What the figures are of. */
  title: string;
  data: Data | null;
  teams: string[];
  play: Play;
  onClose: () => void;
  /** Shown below the highlights. */
  children?: ReactNode;
  /** What a player's figures cover, if not one match. */
  span?: string;
  /** The videos the figures are from, for looking at the plays in them. */
  videos: Video[];
  /** Whether to say what technique to work on. Asking has any of the videos not yet read for it read. */
  technique?: boolean;
};

/** Metrics: what mattered most in a match, or over a team's matches, and Predictive insights into its plays. */
export function Metrics(props: Props) {
  return (
    <TeamNames.Provider value={props.teams}>
      <Sheet {...props} />
    </TeamNames.Provider>
  );
}

function Sheet({ title, data, play: watch, onClose, children, span, videos, technique }: Props) {
  const teamName = useTeamName();
  const box = useRef<HTMLDivElement>(null);
  const [part, setPart] = useState<Part>(() => kept.get(title)?.part ?? "Highlights");
  /** The player whose own page is open over the highlights. */
  const [picked, setPicked] = useState<number | null>(() => kept.get(title)?.picked ?? null);
  const restore = useRef(kept.get(title)?.top ?? 0);
  const choose = (next: Part, player: number | null = picked) => {
    setPart(next);
    setPicked(player);
    kept.set(title, { part: next, picked: player, top: 0 });
    if (box.current) box.current.scrollTop = 0;
  };
  /** The play Insights opens on. */
  const [at, setAt] = useState<At>({ tab: "overview" });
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
  const sets = [...new Set(data?.points.map((p) => p.set))].map((set) => ({ set, score: data!.points.filter((p) => p.set === set).at(-1)!.score }));
  const teams = data?.teams ?? [];
  const chosen = data?.players.find((p) => p.key === picked);

  return (
    <div ref={box} className="report absolute inset-0 z-20 overflow-auto bg-bg p-4">
      <div className="flex flex-col gap-3">
        <header className="flex flex-wrap items-center gap-2">
          <h1 className="title mr-auto">Metrics · {title}</h1>
          <button className="button primary no-print" onClick={onClose}>Close</button>
        </header>
        {!data ? (
          <p className="text-dim" role="status">Nothing to show yet. The figures appear once the rallies have been worked out.</p>
        ) : (
          <>
            <div role="tablist" aria-label="Parts of metrics" className="tabs no-print sticky -top-4 z-10 self-start">
              {PARTS.map((p) => (
                <button key={p} role="tab" aria-selected={part === p} className="tab" onClick={() => {
                  setAt({ tab: "overview" });
                  choose(p);
                }}>{p}</button>
              ))}
            </div>
            <div role="tabpanel" aria-label={part} className="flex flex-col gap-3">
              {part === "Insights" ? (
                <Predicted videos={videos} at={at} />
              ) : chosen ? (
                <>
                  <button className="button no-print self-start" onClick={() => choose("Highlights", null)}>← Highlights</button>
                  <Profile report={data} player={chosen} teamName={teamName(chosen.team)} play={play} span={span} videos={videos.map((v) => v.id)} />
                </>
              ) : (
                <>
                  <p className="text-xs text-dim">
                    {data.rallies} rallies, {data.doubtful} of them with a winner worth checking. {data.touches} touches, {data.unattributed} with
                    nobody's name against them. Everything is estimated from video by software; ranges would hold the true value nine times in ten
                    if the rallies were a fair sample. Click any number to watch it.
                  </p>
                  <div className="grid items-start gap-3 lg:grid-cols-2">
                    <Decided insights={data.insights} scored={data.scored} sets={sets} play={play} />
                    <Comparison title="The six that matter most" lines={KEY} teams={teams} play={play} />
                  </div>
                  <Standouts players={data.players} open={(key) => choose("Highlights", key)} play={play} />
                  <div className="grid items-start gap-3 grid-cols-[repeat(auto-fit,minmax(min(100%,40rem),1fr))]">
                    <HowScored scored={data.scored} teams={teams} play={play} />
                    {sets.map(({ set }) => <ScoreLine key={set} points={data.points} set={set} play={play} />)}
                  </div>
                  {teams.filter((t) => t.tips.length > 0).map((t) => (
                    <section key={t.team} className="flex flex-col gap-2" aria-label={`${teamName(t.team)}: what to work on`}>
                      <h2 className="heading"><Dot team={t.team} />{teamName(t.team)}: what to work on</h2>
                      <TipList tips={[...t.tips].sort((a, b) => b.points - a.points)} play={play} limit={2} />
                    </section>
                  ))}
                  {technique && (
                    <TechniqueHighlights videos={videos.map((v) => v.id)} play={play} study={(to) => {
                      setAt(to);
                      choose("Insights");
                    }} />
                  )}
                  {children}
                </>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
