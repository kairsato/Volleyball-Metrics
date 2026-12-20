import { type ReactNode, useState } from "react";
import type { Clip } from "./bindings/Clip";
import type { Grade } from "./bindings/Grade";
import type { Path } from "./bindings/Path";
import type { PointLine } from "./bindings/PointLine";
import type { SetChoice } from "./bindings/SetChoice";
import type { Stand } from "./bindings/Stand";
import type { TeamReport } from "./bindings/TeamReport";
import { useTeamName } from "./teams";

/** Plays the moments behind a number or a mark. */
export type Play = (title: string, clips: Clip[]) => void;
export type Names = (key: number) => string;

const colour = (team: number) => `var(--chart${team === 2 ? 2 : 1})`;
export const pct = (v: number | null | undefined) => (v == null ? "–" : `${Math.round(v * 100)}%`);

/** A card holding one graph, the number of events behind it, and the same numbers as a table. */
export function Graph({ title, events, note, table, children }: { title: string; events: string; note?: string; table?: ReactNode; children: ReactNode }) {
  return (
    <figure className="card">
      <figcaption className="mb-2 flex flex-wrap items-baseline gap-x-2">
        <span className="font-semibold">{title}</span>
        <span className="text-xs text-dim">{events}</span>
        {note && <span className="w-full text-xs text-dim">{note}</span>}
      </figcaption>
      {children}
      {table && (
        <details className="no-print mt-2 text-xs">
          <summary className="cursor-pointer text-dim">Numbers</summary>
          <div className="mt-1 max-h-60 overflow-auto">{table}</div>
        </details>
      )}
    </figure>
  );
}

export function Table({ head, rows }: { head: string[]; rows: (string | number)[][] }) {
  return (
    <table className="w-full text-left">
      <thead>
        <tr>{head.map((h) => <th key={h} className="pr-3 font-medium text-dim">{h}</th>)}</tr>
      </thead>
      <tbody>
        {rows.map((r, i) => (
          <tr key={i} className="border-t border-line">
            {r.map((c, j) => <td key={j} className="pr-3">{c}</td>)}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** A clickable mark in a drawing, reachable by keyboard. */
function Mark({ label, onPick, children }: { label: string; onPick: () => void; children: ReactNode }) {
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

/** Team 1's chance of winning each set, point by point. */
export function ScoreLine({ points, set, play }: { points: PointLine[]; set: number; play: Play }) {
  const teamName = useTeamName();
  const [over, setOver] = useState<number | null>(null);
  const line = points.filter((p) => p.set === set);
  const W = 640, H = 150, left = 34, right = 8, top = 8, bottom = 18;
  const x = (i: number) => left + (line.length < 2 ? 0 : (i / (line.length - 1)) * (W - left - right));
  const y = (v: number) => top + (1 - v) * (H - top - bottom);
  const swings = [...line.keys()]
    .filter((i) => line[i].swing != null)
    .sort((a, b) => Math.abs(line[b].swing!) - Math.abs(line[a].swing!))
    .slice(0, 3);
  const last = line[line.length - 1];
  const path = line
    .map((p, i) => (p.chance == null ? "" : `${i === 0 || line[i - 1].chance == null ? "M" : "L"}${x(i)},${y(p.chance)}`))
    .join(" ");
  const say = (p: PointLine, i: number) =>
    `Rally ${i + 1}: ${p.score[0]}–${p.score[1]}, ${p.won ? teamName(p.won) : "?"} scored${p.chance == null ? "" : `, ${teamName(1)} ${pct(p.chance)} to take the set`}`;
  return (
    <Graph
      title={`Set ${set}: ${teamName(1)}'s chance of winning it`}
      events={`${line.length} rallies · ${last.score[0]}–${last.score[1]}`}
      note="Worked out from each team's share of rallies won while receiving. The three biggest swings are marked."
      table={<Table head={["Rally", "Score", "Point", teamName(1)]} rows={line.map((p, i) => [i + 1, `${p.score[0]}–${p.score[1]}`, p.won ? teamName(p.won) : "?", pct(p.chance)])} />}
    >
      <svg viewBox={`0 0 ${W} ${H}`} className="w-full" role="img" aria-label={`Set ${set} score line`}>
        {[0, 0.5, 1].map((v) => (
          <g key={v}>
            <line x1={left} x2={W - right} y1={y(v)} y2={y(v)} className={v === 0.5 ? "ref" : "grid"} />
            <text x={left - 6} y={y(v) + 3} textAnchor="end" className="tick">{pct(v)}</text>
          </g>
        ))}
        <path d={path} fill="none" stroke={colour(1)} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
        {over != null && <line x1={x(over)} x2={x(over)} y1={top} y2={H - bottom} className="ref" />}
        {line.map((p, i) => (
          <Mark key={i} label={say(p, i)} onPick={() => play(`Set ${set}, rally ${i + 1}`, [p.clip])}>
            <rect x={x(i) - 5} y={top} width={10} height={H - top - bottom} fill="transparent" onMouseEnter={() => setOver(i)} onMouseLeave={() => setOver(null)} />
            {p.chance != null && (swings.includes(i) || over === i) && (
              <circle cx={x(i)} cy={y(p.chance)} r={4} fill={colour(1)} stroke="var(--panel)" strokeWidth={2} pointerEvents="none" />
            )}
          </Mark>
        ))}
        <text x={left} y={H - 4} className="tick">first rally</text>
        <text x={W - right} y={H - 4} textAnchor="end" className="tick">
          {over == null ? "last rally" : say(line[over], over)}
        </text>
      </svg>
    </Graph>
  );
}

type Outcome = { key: string; label: string; colour: string; shape: "dot" | "cross" | "square" | "ring" };
const OUTCOMES: Record<"kill" | "ace" | "error" | "blocked" | "play", Outcome> = {
  kill: { key: "kill", label: "Kill", colour: "var(--good)", shape: "dot" },
  ace: { key: "ace", label: "Ace", colour: "var(--good)", shape: "dot" },
  error: { key: "error", label: "Error", colour: "var(--critical)", shape: "cross" },
  blocked: { key: "blocked", label: "Blocked", colour: "var(--warning)", shape: "square" },
  play: { key: "play", label: "Kept in play", colour: "var(--dim)", shape: "ring" },
};
const outcome = (result: Grade | null, serve: boolean): Outcome =>
  result === "#" ? OUTCOMES[serve ? "ace" : "kill"] : result === "=" ? OUTCOMES.error : result === "/" && !serve ? OUTCOMES.blocked : OUTCOMES.play;

function Shape({ x, y, kind, size = 0.28 }: { x: number; y: number; kind: Outcome; size?: number }) {
  const s = { stroke: kind.colour, strokeWidth: 0.12 };
  if (kind.shape === "dot") return <circle cx={x} cy={y} r={size} fill={kind.colour} stroke="var(--panel)" strokeWidth={0.06} />;
  if (kind.shape === "square") return <rect x={x - size} y={y - size} width={2 * size} height={2 * size} fill={kind.colour} stroke="var(--panel)" strokeWidth={0.06} />;
  if (kind.shape === "ring") return <circle cx={x} cy={y} r={size * 0.85} fill="none" {...s} />;
  return <path d={`M${x - size},${y - size}L${x + size},${y + size}M${x - size},${y + size}L${x + size},${y - size}`} fill="none" {...s} strokeWidth={0.16} />;
}

function Legend({ kinds }: { kinds: Outcome[] }) {
  return (
    <p className="mt-1 flex flex-wrap gap-3 text-xs text-dim">
      {kinds.map((k) => (
        <span key={k.key} className="flex items-center gap-1">
          <svg viewBox="-0.4 -0.4 0.8 0.8" className="size-3" aria-hidden="true"><Shape x={0} y={0} kind={k} /></svg>
          {k.label}
        </span>
      ))}
    </p>
  );
}

/** The court from above, with the team in question playing up the page. */
export function CourtLines({ half = false }: { half?: boolean }) {
  return (
    <g className="court">
      <rect x={0} y={half ? 9 : 0} width={9} height={half ? 9 : 18} />
      <line x1={0} x2={9} y1={9} y2={9} strokeWidth={0.14} />
      {!half && <line x1={0} x2={9} y1={6} y2={6} />}
      <line x1={0} x2={9} y1={12} y2={12} />
    </g>
  );
}

/** Court metres to drawing coordinates, turning the court so that `near` is at the foot. */
export const place = (p: [number, number], turn: boolean): [number, number] => {
  const [x, y] = turn ? [9 - p[0], 18 - p[1]] : p;
  return [Math.min(10.3, Math.max(-1.3, x)), Math.min(21, Math.max(-3, 18 - y))];
};

/** Where attacks or serves landed. */
export function CourtMap({ team, paths, serve, name, play, title }: { team: number; paths: Path[]; serve: boolean; name: Names; play: Play; title?: string }) {
  const teamName = useTeamName();
  const what = serve ? "serve" : "attack";
  const kinds = serve ? [OUTCOMES.ace, OUTCOMES.error, OUTCOMES.play] : [OUTCOMES.kill, OUTCOMES.error, OUTCOMES.blocked, OUTCOMES.play];
  return (
    <Graph
      title={title ?? `${teamName(team)}: ${what}s`}
      events={`${paths.length} with a landing place`}
      note={`Playing up the page. ${serve ? "A number is the pass rating the serve drew, 0 to 3. " : ""}Places are estimated.`}
      table={<Table head={["Player", "Result", "Across", "Along"]} rows={paths.map((p) => [name(p.player), outcome(p.result, serve).label, `${p.to[0].toFixed(1)} m`, `${p.to[1].toFixed(1)} m`])} />}
    >
      {paths.length === 0 ? (
        <p className="text-sm text-dim">No {what} has a known landing place.</p>
      ) : (
        <>
          <svg viewBox="-1.5 -3.2 12 24.4" className="mx-auto h-96" role="group" aria-label={title ?? `${teamName(team)} ${what} map`}>
            <CourtLines />
            {paths.map((p, i) => {
              // The attacker's own end goes at the foot.
              const turn = p.from ? p.from[1] > 9 : p.to[1] < 9;
              const [tx, ty] = place(p.to, turn);
              const from = p.from ? place(p.from, turn) : null;
              const kind = outcome(p.result, serve);
              const label = `${name(p.player)} ${what}: ${kind.label.toLowerCase()}${p.pass == null ? "" : `, passed ${p.pass}`}`;
              return (
                <Mark key={i} label={label} onPick={() => play(label, [p.clip])}>
                  {from && <line x1={from[0]} y1={from[1]} x2={tx} y2={ty} stroke={colour(team)} strokeWidth={0.07} opacity={0.45} />}
                  <circle cx={tx} cy={ty} r={0.6} fill="transparent" />
                  <Shape x={tx} y={ty} kind={kind} />
                  {serve && p.pass != null && <text x={tx + 0.35} y={ty + 0.2} className="court-label">{p.pass}</text>}
                </Mark>
              );
            })}
          </svg>
          <Legend kinds={kinds} />
        </>
      )}
    </Graph>
  );
}

/** Where a team's players stood as the other side attacked. */
export function DefenceMap({ team, stands, name, play, title }: { team: number; stands: Stand[]; name: Names; play: Play; title?: string }) {
  const teamName = useTeamName();
  const mine = stands.filter((s) => s.team === team);
  const flip = (s: Stand) => s.at[1] > 9;
  const by = new Map<number, Stand[]>();
  for (const s of mine) by.set(s.player, [...(by.get(s.player) ?? []), s]);
  const average = [...by.entries()]
    .filter(([, l]) => l.length >= 3)
    .map(([player, l]) => {
      const at = l.map((s) => place(s.at, flip(s)));
      return { player, n: l.length, x: at.reduce((a, p) => a + p[0], 0) / l.length, y: at.reduce((a, p) => a + p[1], 0) / l.length, clips: l.map((s) => s.clip) };
    });
  const attacks = new Set(mine.map((s) => s.clip.from_ms)).size;
  return (
    <Graph
      title={title ?? `${teamName(team)}: defence`}
      events={`${attacks} attacks faced`}
      note="The net is at the top. A small dot is one player at one attack; a numbered dot is where that player stood on average."
      table={<Table head={["Player", "Attacks", "From the left", "From the net"]} rows={average.map((a) => [name(a.player), a.n, `${a.x.toFixed(1)} m`, `${(a.y - 9).toFixed(1)} m`])} />}
    >
      {mine.length === 0 ? (
        <p className="text-sm text-dim">No positions at attacks yet.</p>
      ) : (
        <svg viewBox="-1.5 8 12 12.5" className="mx-auto h-64" role="group" aria-label={title ?? `${teamName(team)} defence positions`}>
          <CourtLines half />
          {mine.map((s, i) => {
            const [x, y] = place(s.at, flip(s));
            return (
              <Mark key={i} label={`${name(s.player)} at an attack`} onPick={() => play(`${name(s.player)} defending`, [s.clip])}>
                <circle cx={x} cy={y} r={0.14} fill={colour(team)} opacity={0.35} />
              </Mark>
            );
          })}
          {average.map((a) => (
            <Mark key={a.player} label={`${name(a.player)}: average over ${a.n} attacks`} onPick={() => play(`${name(a.player)} defending`, a.clips)}>
              <circle cx={a.x} cy={a.y} r={0.45} fill={colour(team)} stroke="var(--panel)" strokeWidth={0.1} />
              <text x={a.x} y={a.y - 0.62} textAnchor="middle" className="court-label">{name(a.player)}</text>
            </Mark>
          ))}
        </svg>
      )}
    </Graph>
  );
}

/** Side-out after each rating of pass, beside the usual side-out for that rating. */
export function PassBars({ report, play }: { report: TeamReport; play: Play }) {
  const teamName = useTeamName();
  const lines = [...report.by_pass].sort((a, b) => b.rating - a.rating);
  const W = 300, H = 160, base = 126, tall = 104, slot = W / 4;
  return (
    <Graph
      title={`${teamName(report.team)}: side-out by pass`}
      events={`${lines.reduce((n, l) => n + l.side_out.of, 0)} passed serves`}
      note="Bar: rallies won after that pass. Dashed line: the share both teams together won after it."
      table={<Table head={["Pass", "Won", "Of", "Share", "Usual"]} rows={lines.map((l) => [l.rating, l.side_out.count, l.side_out.of, pct(l.side_out.value), pct(l.usual)])} />}
    >
      <svg viewBox={`0 0 ${W} ${H}`} className="mx-auto w-full max-w-sm" role="group" aria-label={`${teamName(report.team)} side-out by pass rating`}>
        <line x1={0} x2={W} y1={base} y2={base} className="axis" />
        {lines.map((l, i) => {
          const mid = slot * i + slot / 2;
          const h = (l.side_out.value ?? 0) * tall;
          const all = [...l.side_out.clips, ...l.side_out.rest];
          return (
            <Mark key={l.rating} label={`Pass ${l.rating}: won ${l.side_out.count} of ${l.side_out.of}`} onPick={() => play(`${teamName(report.team)} after a ${l.rating} pass`, all)}>
              <rect x={slot * i} y={0} width={slot} height={H} fill="transparent" />
              {h > 0 && <path d={`M${mid - 12},${base}v${-Math.max(0, h - 4)}q0,-4 4,-4h16q4,0 4,4v${Math.max(0, h - 4)}z`} fill={colour(report.team)} />}
              {l.usual != null && <line x1={mid - 20} x2={mid + 20} y1={base - l.usual * tall} y2={base - l.usual * tall} className="ref" />}
              <text x={mid} y={base - h - 5} textAnchor="middle" className="value">{l.side_out.of ? pct(l.side_out.value) : ""}</text>
              <text x={mid} y={base + 13} textAnchor="middle" className="tick">pass {l.rating}</text>
              <text x={mid} y={base + 26} textAnchor="middle" className="tick">n = {l.side_out.of}</text>
            </Mark>
          );
        })}
      </svg>
    </Graph>
  );
}

/** Which attacker each kind of pass went to. */
export function Setting({ team, sets, name, play, title }: { team: number; sets: SetChoice[]; name: Names; play: Play; title?: string }) {
  const teamName = useTeamName();
  const [rotation, setRotation] = useState(0);
  const shown = sets.filter((s) => rotation === 0 || s.rotation === rotation);
  const counts = new Map<number, number>();
  for (const s of shown) counts.set(s.attacker, (counts.get(s.attacker) ?? 0) + 1);
  const attackers = [...counts.keys()].sort((a, b) => counts.get(b)! - counts.get(a)!).slice(0, 8);
  const passes: (number | null)[] = [3, 2, 1, 0, null];
  const cell = (pass: number | null, attacker: number) => shown.filter((s) => s.pass === pass && s.attacker === attacker);
  const most = Math.max(1, ...passes.flatMap((p) => attackers.map((a) => cell(p, a).length)));
  return (
    <Graph title={title ?? `${teamName(team)}: setting`} events={`${shown.length} sets followed by an attack`} note="Each cell: sets to that attacker after that pass, and how many of them were killed.">
      <label className="no-print mb-1 flex items-center gap-1 text-xs">
        Rotation
        <select className="button" value={rotation} onChange={(e) => setRotation(Number(e.target.value))}>
          <option value={0}>all</option>
          {[1, 2, 3, 4, 5, 6].map((r) => <option key={r} value={r}>{r}</option>)}
        </select>
      </label>
      {shown.length === 0 ? (
        <p className="text-sm text-dim">No set followed by an attack.</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full border-separate border-spacing-0.5 text-center text-xs">
            <thead>
              <tr>
                <th className="text-left font-medium text-dim">Pass</th>
                {attackers.map((a) => <th key={a} className="font-medium text-dim">{name(a)}</th>)}
              </tr>
            </thead>
            <tbody>
              {passes
                .filter((p) => attackers.some((a) => cell(p, a).length))
                .map((p) => (
                  <tr key={String(p)}>
                    <th className="text-left font-medium text-dim">{p ?? "other"}</th>
                    {attackers.map((a) => {
                      const found = cell(p, a);
                      const kills = found.filter((s) => s.result === "#").length;
                      return (
                        <td key={a} style={{ background: found.length ? `color-mix(in srgb, ${colour(team)} ${Math.round(12 + (33 * found.length) / most)}%, transparent)` : undefined }}>
                          {found.length > 0 && (
                            <button className="w-full cursor-pointer py-1" onClick={() => play(`Sets to ${name(a)}`, found.map((s) => s.clip))}>
                              {found.length} <span className="text-dim">({kills} kill{kills === 1 ? "" : "s"})</span>
                            </button>
                          )}
                        </td>
                      );
                    })}
                  </tr>
                ))}
            </tbody>
          </table>
        </div>
      )}
    </Graph>
  );
}

/** Side-out and break points in each of the six rotations. */
export function Rotations({ report, play }: { report: TeamReport; play: Play }) {
  const teamName = useTeamName();
  return (
    <Graph
      title={`${teamName(report.team)}: rotations`}
      events={`${report.rotations.reduce((n, r) => n + r.side_out.of + r.break_point.of, 0)} rallies`}
      note="Rotations are counted from the changes of serve, taking nobody to have been substituted."
    >
      <div className="grid grid-cols-3 gap-0.5">
        {report.rotations.map((r) => (
          <div key={r.rotation} className="rounded p-2 text-xs" style={{ background: `color-mix(in srgb, ${colour(report.team)} ${Math.round(8 + 30 * (r.side_out.value ?? 0))}%, transparent)` }}>
            <p className="font-semibold">Rotation {r.rotation}</p>
            {([["Side-out", r.side_out], ["Break", r.break_point]] as const).map(([label, f]) => (
              <button
                key={label}
                className="block cursor-pointer text-left disabled:cursor-default"
                disabled={f.of === 0}
                onClick={() => play(`${teamName(report.team)} rotation ${r.rotation}, ${label.toLowerCase()}`, [...f.clips, ...f.rest])}
              >
                {label} <strong>{pct(f.value)}</strong> <span className="text-dim">{f.count}/{f.of}</span>
              </button>
            ))}
          </div>
        ))}
      </div>
    </Graph>
  );
}
