import type { ReactNode } from "react";
import type { Clip } from "./bindings/Clip";
import type { Figure } from "./bindings/Figure";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { PointLine } from "./bindings/PointLine";
import type { TeamReport } from "./bindings/TeamReport";
import { Graph, pct, type Play, Table } from "./charts";
import { useTeamName } from "./teams";

const teamColour = (team: number) => `var(--chart${team === 2 ? 2 : 1})`;
const signed = (v: number) => `${v >= 0 ? "+" : ""}${v.toFixed(2)}`;

type Kind = "share" | "rating" | "efficiency";
/** `good` and `bad` are how it reads as a strength and as something to work on. */
type Measure = { label: string; good?: string; bad?: string; kind: Kind; lower?: boolean; player: (p: PlayerReport) => Figure; team: (t: TeamReport) => Figure };
const MEASURES: Measure[] = [
  { label: "Aces", kind: "share", player: (p) => p.serving.aces, team: (t) => t.serving.aces },
  { label: "Serve errors", good: "Few serve errors", kind: "share", lower: true, player: (p) => p.serving.errors, team: (t) => t.serving.errors },
  { label: "Pass rating forced", good: "Serves hard to pass", bad: "Serves easy to pass", kind: "rating", lower: true, player: (p) => p.serving.forced, team: (t) => t.serving.forced },
  { label: "Pass rating", kind: "rating", player: (p) => p.pass, team: (t) => t.pass },
  { label: "Kills", kind: "share", player: (p) => p.attacking.kills, team: (t) => t.attacking.kills },
  { label: "Attack errors", good: "Few attack errors", kind: "share", lower: true, player: (p) => p.attacking.errors, team: (t) => t.attacking.errors },
  { label: "Attacks blocked", good: "Rarely blocked", bad: "Often blocked", kind: "share", lower: true, player: (p) => p.attacking.blocked, team: (t) => t.attacking.blocked },
  { label: "Attack efficiency", kind: "efficiency", player: (p) => p.attacking.efficiency, team: (t) => t.attacking.efficiency },
  { label: "Digs kept in play", kind: "share", player: (p) => p.digs, team: (t) => t.digs },
];

/** How far from the team a figure has to be to be pointed out. */
const STEP: Record<Kind, number> = { share: 0.1, rating: 0.25, efficiency: 0.15 };
/** Fewer events than this say nothing about a player. */
const ENOUGH = 3;

const say = (v: number | null, kind: Kind) => (v == null ? "–" : kind === "share" ? pct(v) : kind === "rating" ? v.toFixed(2) : signed(v));

/**
 * 1 for better than the team, -1 for worse, 0 for close or too little to tell.
 * `sure` when the team's figure is outside the range the player's is likely in.
 */
function judge(m: Measure, mine: Figure, team: Figure) {
  const none = { side: 0, sure: false, size: 0 };
  if (mine.value == null || team.value == null || mine.of < ENOUGH) return none;
  const better = (mine.value - team.value) * (m.lower ? -1 : 1);
  if (Math.abs(better) < STEP[m.kind] - 1e-6) return none;
  const sure = mine.low != null && mine.high != null && (team.value < mine.low || team.value > mine.high);
  return { side: Math.sign(better), sure, size: Math.abs(better) / STEP[m.kind] };
}

const tint = (side: number, sure: boolean) =>
  side === 0 ? undefined : `color-mix(in srgb, var(${side > 0 ? "--good" : "--critical"}) ${sure ? 34 : 15}%, transparent)`;

/** Each of a team's players beside the team, measure by measure. */
export function TeamAndPlayers({ team, players, play }: { team: TeamReport; players: PlayerReport[]; play: Play }) {
  const teamName = useTeamName();
  const judged = players.map((p) => MEASURES.map((m) => ({ m, ...judge(m, m.player(p), m.team(team)) })));
  const best = (i: number, side: number) =>
    judged[i]
      .filter((j) => j.side === side)
      .sort((a, b) => Number(b.sure) - Number(a.sure) || b.size - a.size)
      .slice(0, 3);
  return (
    <section className="card min-w-0" aria-label={`${teamName(team.team)}: players against the team`}>
      <h3 className="flex items-center gap-2 font-semibold">
        <span className="size-2 rounded-full" style={{ background: teamColour(team.team) }} />
        {teamName(team.team)}: each player against the team
      </h3>
      <p className="mb-2 text-xs text-dim">
        <span className="rounded px-1" style={{ background: tint(1, false) }}>▲ better than the team</span>{" "}
        <span className="rounded px-1" style={{ background: tint(-1, false) }}>▼ worse</span> Stronger colour and bold: the
        difference is more than chance would easily give. Nothing is marked under {ENOUGH} events.
      </p>
      {/* relative: the hidden "better"/"worse" words stay inside the scrolling box with their cells */}
      <div className="relative overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead>
            <tr>
              <th />
              <th className="px-2 pb-1 font-semibold">Team</th>
              {players.map((p) => <th key={p.key} className="px-2 pb-1 font-medium">{p.name}</th>)}
            </tr>
          </thead>
          <tbody>
            {MEASURES.map((m, row) => (
              <tr key={m.label} className="border-t border-line">
                <th scope="row" className="py-1 pr-3 font-normal whitespace-nowrap">{m.label}</th>
                <td className="border-r border-line px-2 py-1 whitespace-nowrap">
                  <strong>{say(m.team(team).value, m.kind)}</strong> <span className="text-xs text-dim">n={m.team(team).of}</span>
                </td>
                {players.map((p, i) => {
                  const f = m.player(p);
                  const { side, sure } = judged[i][row];
                  return (
                    <td key={p.key} className="px-2 py-1 whitespace-nowrap" style={{ background: tint(side, sure) }}>
                      {f.of === 0 ? (
                        <span className="text-dim">–</span>
                      ) : (
                        <button
                          className={`cursor-pointer ${f.of < ENOUGH ? "text-dim" : ""} ${sure && side ? "font-bold" : ""}`}
                          title={`${p.name}: ${m.label.toLowerCase()}, from ${f.of}. Click to watch.`}
                          onClick={() => play(`${p.name}: ${m.label.toLowerCase()}`, [...f.clips, ...f.rest])}
                        >
                          {say(f.value, m.kind)} <span className="text-xs font-normal text-dim">{m.kind === "share" ? `${f.count}/${f.of}` : `n=${f.of}`}</span>
                          {side !== 0 && (
                            <>
                              <span aria-hidden="true"> {side > 0 ? "▲" : "▼"}</span>
                              <span className="sr-only">{side > 0 ? " better than the team" : " worse than the team"}</span>
                            </>
                          )}
                        </button>
                      )}
                    </td>
                  );
                })}
              </tr>
            ))}
            {([["Strengths", 1], ["To work on", -1]] as const).map(([label, side]) => (
              <tr key={label} className="border-t border-line align-top">
                <th scope="row" className="py-1 pr-3 font-semibold whitespace-nowrap">{label}</th>
                <td className="border-r border-line" />
                {players.map((p, i) => (
                  <td key={p.key} className="px-2 py-1 text-xs">
                    {best(i, side).length === 0 ? (
                      <span className="text-dim">–</span>
                    ) : (
                      best(i, side).map((j) => <span key={j.m.label} className={`block ${j.sure ? "font-bold" : ""}`}>{(side > 0 ? j.m.good : j.m.bad) ?? j.m.label}</span>)
                    )}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

type Series = { label: string; colour: string };
type Bar = { key: number; name: string; parts: { n: number; clips: Clip[] }[]; end: string };

function Keys({ series }: { series: Series[] }) {
  return (
    <p className="mb-1 flex flex-wrap gap-3 text-xs text-dim">
      {series.map((s) => (
        <span key={s.label} className="flex items-center gap-1">
          <span className="size-2.5 rounded-sm" style={{ background: s.colour }} aria-hidden="true" />
          {s.label}
        </span>
      ))}
    </p>
  );
}

/** A clickable piece of a drawing. */
function Piece({ label, onPick, children }: { label: string; onPick: () => void; children: ReactNode }) {
  return (
    <g
      className="mark"
      role="button"
      tabIndex={0}
      aria-label={label}
      onClick={onPick}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          e.stopPropagation();
          onPick();
        }
      }}
    >
      <title>{label}</title>
      {children}
    </g>
  );
}

/** One bar for each player, made of parts laid end to end. */
function Stacked({ title, events, note, series, bars, play }: { title: string; events: string; note?: string; series: Series[]; bars: Bar[]; play: Play }) {
  const total = (b: Bar) => b.parts.reduce((n, p) => n + p.n, 0);
  const most = Math.max(1, ...bars.map(total));
  const W = 420, left = 84, right = 62, row = 22;
  const scale = (W - left - right) / most;
  return (
    <Graph
      title={title}
      events={events}
      note={note}
      table={<Table head={["Player", ...series.map((s) => s.label)]} rows={bars.map((b) => [b.name, ...b.parts.map((p) => p.n)])} />}
    >
      <Keys series={series} />
      <svg viewBox={`0 0 ${W} ${bars.length * row + 4}`} className="w-full" role="group" aria-label={title}>
        {bars.map((b, i) => {
          let x = left;
          return (
            <g key={b.key}>
              <text x={left - 6} y={i * row + 15} textAnchor="end" className="tick">{b.name}</text>
              {b.parts.map((p, k) => {
                if (!p.n) return null;
                const from = x;
                x += p.n * scale;
                return (
                  <Piece key={k} label={`${b.name}: ${p.n} ${series[k].label.toLowerCase()}`} onPick={() => play(`${b.name}: ${series[k].label.toLowerCase()}`, p.clips)}>
                    <rect x={from} y={i * row + 4} width={Math.max(1, p.n * scale - 2)} height={14} rx={2} fill={series[k].colour} />
                  </Piece>
                );
              })}
              <text x={x + 4} y={i * row + 15} className="value">{b.end}</text>
            </g>
          );
        })}
      </svg>
    </Graph>
  );
}

/** The clips of `all` that are in none of `others`. */
const rest = (all: Clip[], others: Clip[]) => {
  const taken = new Set(others.map((c) => `${c.video}:${c.from_ms}`));
  return all.filter((c) => !taken.has(`${c.video}:${c.from_ms}`));
};
const every = (f: Figure) => [...f.clips, ...f.rest];

/** The graphs that set players beside one another. */
export function PlayerGraphs({ players, play }: { players: PlayerReport[]; play: Play }) {
  const short = (name: string) => (name.length > 12 ? `${name.slice(0, 11)}…` : name);
  const added = players.filter((p) => p.points_added.of > 0).sort((a, b) => (b.points_added.value ?? 0) - (a.points_added.value ?? 0));
  const reach = Math.max(0.1, ...added.map((p) => Math.abs(p.points_added.value ?? 0)));

  const involved: Series[] = ["Serves", "Passes", "Sets", "Attacks", "Digs"].map((label, i) => ({ label, colour: `var(--s${i + 1})` }));
  const touches = [...players]
    .sort((a, b) => b.touches - a.touches)
    .map((p) => {
      const parts = [
        { n: p.serving.total, clips: every(p.serving.aces) },
        { n: p.pass.of, clips: p.pass.clips },
        { n: p.sets.of, clips: every(p.sets) },
        { n: p.attacking.attempts, clips: every(p.attacking.kills) },
        { n: p.digs.of, clips: every(p.digs) },
      ];
      return { key: p.key, name: short(p.name), parts, end: String(parts.reduce((n, x) => n + x.n, 0)) };
    })
    .filter((b) => b.end !== "0");

  const attacks = players
    .filter((p) => p.attacking.attempts > 0)
    .sort((a, b) => b.attacking.attempts - a.attacking.attempts)
    .map((p) => {
      const a = p.attacking;
      const inPlay = rest(every(a.kills), [...a.kills.clips, ...a.errors.clips, ...a.blocked.clips]);
      return {
        key: p.key,
        name: short(p.name),
        parts: [
          { n: a.kills.count, clips: a.kills.clips },
          { n: Math.max(0, a.attempts - a.kills.count - a.errors.count - a.blocked.count), clips: inPlay },
          { n: a.blocked.count, clips: a.blocked.clips },
          { n: a.errors.count, clips: a.errors.clips },
        ],
        end: `${a.kills.count}/${a.attempts} won`,
      };
    });

  const serves = players
    .filter((p) => p.serving.total > 0)
    .sort((a, b) => b.serving.total - a.serving.total)
    .map((p) => {
      const s = p.serving;
      const inPlay = rest(every(s.aces), [...s.aces.clips, ...s.errors.clips]);
      return {
        key: p.key,
        name: short(p.name),
        parts: [
          { n: s.aces.count, clips: s.aces.clips },
          { n: Math.max(0, s.total - s.aces.count - s.errors.count), clips: inPlay },
          { n: s.errors.count, clips: s.errors.clips },
        ],
        end: `${s.aces.count}/${s.total} aces`,
      };
    });

  const moved = players
    .filter((p) => p.load.length)
    .map((p) => ({
      p,
      jumps: p.load.reduce((n, l) => n + l.jumps, 0),
      metres: Math.round(p.load.reduce((n, l) => n + l.distance_m, 0)),
      clips: p.load.flatMap((l) => l.clips),
    }));

  return (
    <div className="grid gap-3 md:grid-cols-2 [&>*]:min-w-0">
      {added.length > 0 && (
        <Graph
          title="Points added"
          events="by player"
          note="How much each player's touches moved their team's chance of winning the rally, added up. Right of the line helped."
          table={<Table head={["Player", "Points added", "Touches"]} rows={added.map((p) => [p.name, signed(p.points_added.value ?? 0), p.points_added.of])} />}
        >
          <svg viewBox={`0 0 420 ${added.length * 22 + 4}`} className="w-full" role="group" aria-label="Points added by player">
            <line x1={240} x2={240} y1={0} y2={added.length * 22 + 4} className="axis" />
            {added.map((p, i) => {
              const v = p.points_added.value ?? 0;
              const long = (Math.abs(v) / reach) * 130;
              return (
                <Piece key={p.key} label={`${p.name}: ${signed(v)} points added`} onPick={() => play(`${p.name}: every touch`, p.points_added.clips)}>
                  <rect x={0} y={i * 22} width={420} height={22} fill="transparent" />
                  <circle cx={8} cy={i * 22 + 11} r={4} fill={teamColour(p.team)} />
                  <text x={18} y={i * 22 + 15} className="tick">{short(p.name)}</text>
                  <rect x={v >= 0 ? 240 : 240 - long} y={i * 22 + 4} width={Math.max(1, long)} height={14} rx={2} fill={v >= 0 ? "var(--good)" : "var(--critical)"} />
                  <text x={v >= 0 ? 244 + long : 236 - long} y={i * 22 + 15} textAnchor={v >= 0 ? "start" : "end"} className="value">{signed(v)}</text>
                </Piece>
              );
            })}
          </svg>
        </Graph>
      )}
      {touches.length > 0 && <Stacked title="Who did what" events="touches by kind" series={involved} bars={touches} play={play} />}
      {attacks.length > 0 && (
        <Stacked
          title="How attacks ended"
          events="by player"
          series={[{ label: "Won the point", colour: "var(--good)" }, { label: "Kept in play", colour: "var(--dim)" }, { label: "Blocked", colour: "var(--warning)" }, { label: "Error", colour: "var(--critical)" }]}
          bars={attacks}
          play={play}
        />
      )}
      {serves.length > 0 && (
        <Stacked
          title="How serves ended"
          events="by player"
          series={[{ label: "Ace", colour: "var(--good)" }, { label: "In play", colour: "var(--dim)" }, { label: "Error", colour: "var(--critical)" }]}
          bars={serves}
          play={play}
        />
      )}
      {([["Jumps", "jumps", ""], ["Distance covered", "metres", " m"]] as const).map(([title, key, unit]) => {
        const rows = [...moved].sort((a, b) => b[key] - a[key]);
        const most = Math.max(1, ...rows.map((r) => r[key]));
        return rows.length === 0 ? null : (
          <Graph key={key} title={title} events="estimated from the video" table={<Table head={["Player", title]} rows={rows.map((r) => [r.p.name, `${r[key]}${unit}`])} />}>
            <svg viewBox={`0 0 420 ${rows.length * 22 + 4}`} className="w-full" role="group" aria-label={title}>
              {rows.map((r, i) => (
                <Piece key={r.p.key} label={`${r.p.name}: ${r[key]}${unit || " jumps"}`} onPick={() => play(`${r.p.name}: jumps`, r.clips)}>
                  <rect x={0} y={i * 22} width={420} height={22} fill="transparent" />
                  <text x={78} y={i * 22 + 15} textAnchor="end" className="tick">{short(r.p.name)}</text>
                  <rect x={84} y={i * 22 + 4} width={Math.max(1, (r[key] / most) * 270)} height={14} rx={2} fill={teamColour(r.p.team)} />
                  <text x={88 + (r[key] / most) * 270} y={i * 22 + 15} className="value">{r[key]}{unit}</text>
                </Piece>
              ))}
            </svg>
          </Graph>
        );
      })}
    </div>
  );
}

const SHARES: { label: string; of: (t: TeamReport) => Figure }[] = [
  { label: "Points won", of: (t) => t.points },
  { label: "Side-out", of: (t) => t.side_out },
  { label: "First-ball side-out", of: (t) => t.first_ball },
  { label: "Break point", of: (t) => t.break_point },
  { label: "Kills", of: (t) => t.attacking.kills },
  { label: "Attack errors", of: (t) => t.attacking.errors },
  { label: "Aces", of: (t) => t.serving.aces },
  { label: "Serve errors", of: (t) => t.serving.errors },
  { label: "Digs kept in play", of: (t) => t.digs },
];

/** The two teams on one scale, with how far each figure can be trusted. */
export function TeamsSideBySide({ teams, play }: { teams: TeamReport[]; play: Play }) {
  const teamName = useTeamName();
  const W = 640, left = 130, right = 20, row = 30;
  const x = (v: number) => left + v * (W - left - right);
  return (
    <Graph
      title="The teams side by side"
      events="shares, 0 to 100%"
      note="A dot is the share; the line through it is the range it is likely in. Where the two lines overlap, the difference may be chance."
      table={<Table head={["Measure", ...teams.map((t) => teamName(t.team))]} rows={SHARES.map((s) => [s.label, ...teams.map((t) => `${pct(s.of(t).value)} (${s.of(t).count}/${s.of(t).of})`)])} />}
    >
      <Keys series={teams.map((t) => ({ label: teamName(t.team), colour: teamColour(t.team) }))} />
      <svg viewBox={`0 0 ${W} ${SHARES.length * row + 18}`} className="w-full" role="group" aria-label="The teams side by side">
        {[0, 0.25, 0.5, 0.75, 1].map((v) => (
          <g key={v}>
            <line x1={x(v)} x2={x(v)} y1={0} y2={SHARES.length * row} className="grid" />
            <text x={x(v)} y={SHARES.length * row + 13} textAnchor="middle" className="tick">{pct(v)}</text>
          </g>
        ))}
        {SHARES.map((s, i) => (
          <g key={s.label}>
            <text x={left - 10} y={i * row + 19} textAnchor="end" className="tick">{s.label}</text>
            {teams.map((t, k) => {
              const f = s.of(t);
              if (f.value == null) return null;
              const y = i * row + 10 + k * 10;
              const label = `${teamName(t.team)}: ${s.label.toLowerCase()} ${pct(f.value)} (${f.count} of ${f.of})`;
              return (
                <Piece key={t.team} label={label} onPick={() => play(`${teamName(t.team)}: ${s.label.toLowerCase()}`, [...f.clips, ...f.rest])}>
                  {f.low != null && f.high != null && <line x1={x(f.low)} x2={x(f.high)} y1={y} y2={y} stroke={teamColour(t.team)} strokeWidth={2} opacity={0.45} />}
                  <circle cx={x(f.value)} cy={y} r={5} fill={teamColour(t.team)} stroke="var(--panel)" strokeWidth={2} />
                </Piece>
              );
            })}
          </g>
        ))}
      </svg>
    </Graph>
  );
}

/** Who was ahead, and by how much, after each rally of a set. */
export function Lead({ points, set, play }: { points: PointLine[]; set: number; play: Play }) {
  const teamName = useTeamName();
  const line = points.filter((p) => p.set === set);
  const leads = line.map((p) => p.score[0] - p.score[1]);
  const most = Math.max(1, ...leads.map(Math.abs));
  const W = 640, H = 140, left = 34, mid = H / 2;
  const slot = (W - left - 8) / Math.max(1, line.length);
  const tall = (v: number) => (Math.abs(v) / most) * (mid - 14);
  return (
    <Graph
      title={`Set ${set}: who was ahead`}
      events={`${line.length} rallies`}
      note={`Points in front after each rally. Above the line, ${teamName(1)}; below it, ${teamName(2)}.`}
      table={<Table head={["Rally", "Score", "Lead"]} rows={line.map((p, i) => [i + 1, `${p.score[0]}–${p.score[1]}`, leads[i] === 0 ? "level" : `${teamName(leads[i] > 0 ? 1 : 2)} by ${Math.abs(leads[i])}`])} />}
    >
      <Keys series={[1, 2].map((t) => ({ label: teamName(t), colour: teamColour(t) }))} />
      <svg viewBox={`0 0 ${W} ${H}`} className="w-full" role="group" aria-label={`Set ${set}: who was ahead`}>
        <text x={left - 6} y={14} textAnchor="end" className="tick">+{most}</text>
        <text x={left - 6} y={mid + 4} textAnchor="end" className="tick">0</text>
        <text x={left - 6} y={H - 6} textAnchor="end" className="tick">+{most}</text>
        {line.map((p, i) => (
          <Piece key={i} label={`Rally ${i + 1}: ${p.score[0]}–${p.score[1]}`} onPick={() => play(`Set ${set}, rally ${i + 1}`, [p.clip])}>
            <rect x={left + i * slot} y={0} width={slot} height={H} fill="transparent" />
            {leads[i] !== 0 && (
              <rect x={left + i * slot + 1} y={leads[i] > 0 ? mid - tall(leads[i]) : mid} width={Math.max(1, slot - 2)} height={tall(leads[i])} rx={1} fill={teamColour(leads[i] > 0 ? 1 : 2)} />
            )}
          </Piece>
        ))}
        <line x1={left} x2={W - 8} y1={mid} y2={mid} className="axis" />
      </svg>
    </Graph>
  );
}
