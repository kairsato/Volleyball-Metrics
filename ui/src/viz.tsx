/** The smaller pieces of a chart: tiles, radar, donut, bars, court dots and trends. */
import { type MouseEvent, type ReactNode, useState } from "react";
import type { Clip } from "./bindings/Clip";
import type { Figure } from "./bindings/Figure";
import type { PlayedAt } from "./bindings/PlayedAt";
import { CourtLines, Graph, type Names, pct, place, type Play, Table } from "./charts";
import { many } from "./skills";

export const every = (f: Figure) => [...f.clips, ...f.rest];

/** A small box that follows the pointer over a mark. */
export function useTip() {
  const [at, setAt] = useState<{ x: number; y: number; body: ReactNode } | null>(null);
  return {
    tip: at && (
      <div className="tooltip" role="tooltip" style={{ left: Math.min(at.x + 14, window.innerWidth - 270), top: at.y + 14 }}>
        {at.body}
      </div>
    ),
    hover: (body: ReactNode) => ({
      onMouseMove: (e: MouseEvent) => setAt({ x: e.clientX, y: e.clientY, body }),
      onMouseLeave: () => setAt(null),
    }),
  };
}

export function Avatar({ name, size = 40 }: { name: string; size?: number }) {
  const initials = name.trim().split(/\s+/).slice(0, 2).map((w) => w[0]?.toUpperCase() ?? "").join("") || "?";
  return (
    <span className="avatar bg-panel-2" style={{ width: size, height: size, fontSize: size * 0.36, boxShadow: "inset 0 0 0 1px var(--line-2)" }} aria-hidden="true">
      {initials}
    </span>
  );
}

/** One headline number; a button when there is something to watch behind it. */
export function Stat({ label, value, sub, hint, onClick }: { label: string; value: ReactNode; sub?: ReactNode; hint?: string; onClick?: () => void }) {
  const body = (
    <>
      <span className="eyebrow">{label}</span>
      <span className="stat-value">{value}</span>
      {sub != null && <span className="text-xs text-dim">{sub}</span>}
    </>
  );
  return onClick ? (
    <button className="stat" title={hint ?? "Watch"} onClick={onClick}>{body}</button>
  ) : (
    <div className="stat" title={hint}>{body}</div>
  );
}

export function Legend({ items }: { items: { label: string; colour: string; dashed?: boolean }[] }) {
  return (
    <p className="flex flex-wrap justify-center gap-x-4 gap-y-1 text-xs text-dim">
      {items.map((i) => (
        <span key={i.label} className="flex items-center gap-1.5">
          <svg width="16" height="8" aria-hidden="true">
            <line x1="1" x2="15" y1="4" y2="4" stroke={i.colour} strokeWidth="3" strokeDasharray={i.dashed ? "4 3" : undefined} />
          </svg>
          {i.label}
        </span>
      ))}
    </p>
  );
}

export type Series = {
  name: string;
  colour: string;
  dashed?: boolean;
  values: (number | null)[];
  /** Spokes whose score rests on too few touches to lean on. */
  thin?: boolean[];
};

type RadarProps = {
  axes: { label: string; colour: string }[];
  /** The first is the one being looked at and is drawn on top. */
  series: Series[];
  says?: (axis: number) => ReactNode;
  onPick?: (axis: number) => void;
  /** Smaller, names only, for a card. */
  small?: boolean;
};

/**
 * Scores out of 100, one spoke for each kind of touch. A thin score is a hollow
 * point that the shape isn't drawn through; a spoke with no touches has none.
 */
export function Radar({ axes, series, says, onPick, small }: RadarProps) {
  const { tip, hover } = useTip();
  const R = 100;
  // 0 is drawn a little way out, so that noughts on two spokes are two points.
  const R0 = 14;
  const polar = (i: number, r: number): [number, number] => {
    const a = (i / axes.length) * 2 * Math.PI - Math.PI / 2;
    return [Math.cos(a) * r, Math.sin(a) * r];
  };
  const at = (i: number, v: number) => polar(i, R0 + ((R - R0) * v) / 100);
  const ring = (v: number) => axes.map((_, i) => at(i, v).join(",")).join(" ");
  const anchorAt = (x: number) => (Math.abs(x) < 20 ? "middle" : x > 0 ? "start" : "end");
  const spoken = (s: Series | undefined, i: number) => {
    const v = s?.values[i];
    return v == null ? "no touches" : `${Math.round(v)}${s?.thin?.[i] ? " from very few touches" : ""}`;
  };
  const title = `Scores out of 100: ${axes.map((a, i) => `${a.label} ${spoken(series[0], i)}`).join(", ")}`;
  // Beside each name go the scores of everyone drawn solid, in the legend's order.
  const labelled = series.filter((s) => !s.dashed);
  return (
    <>
      <svg viewBox={small ? "-166 -130 332 260" : "-172 -142 344 290"} className="mx-auto w-full" style={{ maxWidth: small ? 210 : 460 }} role="img" aria-label={title}>
        {(small ? [0, 50, 100] : [0, 25, 50, 75, 100]).map((v) => (
          <polygon key={v} points={ring(v)} fill="none" stroke="var(--line)" strokeWidth={small ? 2 : 1} />
        ))}
        {axes.map((_, i) => (
          <line key={i} x1={at(i, 0)[0]} y1={at(i, 0)[1]} x2={at(i, 100)[0]} y2={at(i, 100)[1]} stroke="var(--line)" strokeWidth={small ? 2 : 1} />
        ))}
        {[...series].reverse().map((s) => {
          const points = (thin: boolean) => s.values.flatMap((v, i) => (v == null || !!s.thin?.[i] !== thin ? [] : [at(i, v)]));
          const solid = points(false);
          const main = s === series[0];
          const r = small ? 6 : main ? 4.5 : 3;
          return (
            <g key={s.name}>
              {solid.length > 2 && (
                <polygon
                  points={solid.map((p) => p.join(",")).join(" ")}
                  fill={main ? s.colour : "none"}
                  fillOpacity={0.16}
                  stroke={s.colour}
                  strokeWidth={small ? 3.5 : 2}
                  strokeDasharray={s.dashed ? "5 4" : undefined}
                  strokeLinejoin="round"
                />
              )}
              {(!small || solid.length <= 2) && solid.map((p, k) => <circle key={k} cx={p[0]} cy={p[1]} r={r} fill={s.colour} stroke="var(--panel)" strokeWidth={1.5} />)}
              {points(true).map((p, k) => <circle key={k} cx={p[0]} cy={p[1]} r={r} fill="var(--panel)" stroke={s.colour} strokeWidth={small ? 3 : 2} />)}
            </g>
          );
        })}
        {small &&
          axes.map((a, i) => {
            const [x, y] = polar(i, 116);
            return <text key={a.label} x={x} y={y + 6} textAnchor={anchorAt(x)} fill="var(--dim)" fontSize={17}>{a.label}</text>;
          })}
        {!small &&
          axes.map((a, i) => {
            const [x, y] = polar(i, 118);
            const anchor = anchorAt(x);
            const dy = y < -90 ? -10 : y > 90 ? 6 : -4;
            return (
              <g
                key={a.label}
                className={onPick ? "mark" : undefined}
                role={onPick ? "button" : undefined}
                tabIndex={onPick ? 0 : undefined}
                aria-label={onPick ? `Watch ${a.label.toLowerCase()} touches` : undefined}
                onClick={onPick && (() => onPick(i))}
                onKeyDown={onPick && ((e) => e.key === "Enter" && onPick(i))}
                {...(says ? hover(says(i)) : {})}
              >
                <rect x={anchor === "start" ? x - 6 : anchor === "end" ? x - 66 : x - 36} y={y + dy - 12} width={72} height={34} fill="transparent" />
                <circle cx={anchor === "start" ? x + 3 : anchor === "end" ? x - 3 : x - 24} cy={y + dy - 4} r={3.5} fill={a.colour} />
                <text x={anchor === "start" ? x + 10 : anchor === "end" ? x - 10 : x - 17} y={y + dy} textAnchor={anchor === "middle" ? "start" : anchor} className="tick">{a.label}</text>
                <text x={x} y={y + dy + 16} textAnchor={anchor} className="value">
                  {labelled.map((s, k) => (
                    <tspan key={s.name} style={s.thin?.[i] ? { fill: "var(--dim)", fontWeight: 400 } : undefined}>
                      {k > 0 && " · "}
                      {s.values[i] == null ? "–" : Math.round(s.values[i]!)}
                    </tspan>
                  ))}
                </text>
              </g>
            );
          })}
      </svg>
      {tip}
    </>
  );
}

export type Slice = { label: string; value: number; colour: string; clips?: Clip[] };

/** Parts of a whole, with each part's count and share written beside it. */
export function Donut({ slices, centre, label, onPick }: { slices: Slice[]; centre?: { value: ReactNode; label: string }; label: string; onPick?: (s: Slice) => void }) {
  const { tip, hover } = useTip();
  const shown = slices.filter((s) => s.value > 0);
  const total = shown.reduce((n, s) => n + s.value, 0);
  const R = 52;
  const round = 2 * Math.PI * R;
  const gap = shown.length > 1 ? 2 : 0;
  let from = 0;
  if (!total) return <p className="text-sm text-dim">Nothing to show yet.</p>;
  return (
    <div className="flex flex-wrap items-center justify-center gap-5">
      <svg viewBox="-70 -70 140 140" className="size-36 flex-none" role="group" aria-label={label}>
        {shown.map((s) => {
          const length = (s.value / total) * round;
          const start = from;
          from += length;
          const can = onPick && s.clips?.length;
          return (
            <circle
              key={s.label}
              r={R}
              fill="none"
              stroke={s.colour}
              strokeWidth={21}
              strokeDasharray={`${Math.max(0.5, length - gap)} ${round}`}
              strokeDashoffset={-start}
              transform="rotate(-90)"
              className={can ? "mark" : undefined}
              onClick={can ? () => onPick(s) : undefined}
              {...hover(`${s.label}: ${s.value} of ${total} (${pct(s.value / total)})`)}
            />
          );
        })}
        {centre && (
          <>
            <text textAnchor="middle" y={4} fill="var(--text)" fontSize={24} fontWeight={650}>{centre.value}</text>
            <text textAnchor="middle" y={21} className="tick">{centre.label}</text>
          </>
        )}
      </svg>
      <ul className="min-w-40 flex-1 text-sm" style={{ maxWidth: 260 }}>
        {shown.map((s) => (
          <li key={s.label} className="flex items-center gap-2 border-t border-line py-1 first:border-0">
            <span className="size-2.5 flex-none rounded-sm" style={{ background: s.colour }} aria-hidden="true" />
            {onPick && s.clips?.length ? (
              <button className="link min-w-0 flex-1 truncate text-left" onClick={() => onPick(s)} title="Watch">{s.label}</button>
            ) : (
              <span className="min-w-0 flex-1 truncate">{s.label}</span>
            )}
            <span className="font-semibold">{s.value}</span>
            <span className="w-10 text-right text-xs text-dim">{pct(s.value / total)}</span>
          </li>
        ))}
      </ul>
      {tip}
    </div>
  );
}

export const PASSES = ["Aced", "Poor", "Good", "Perfect"];

/** One bar of every pass by its rating, the best first. */
export function PassStack({ passes, onPick }: { passes: Figure[]; onPick: (rating: number) => void }) {
  const total = passes.reduce((n, f) => n + f.count, 0);
  const { tip, hover } = useTip();
  if (!total) return <p className="text-sm text-dim">No passes counted.</p>;
  return (
    <div>
      <div className="flex h-7 gap-0.5 overflow-hidden rounded-md" role="group" aria-label="Passes by rating">
        {[3, 2, 1, 0].map((r) =>
          passes[r]?.count ? (
            <button
              key={r}
              className="h-full cursor-pointer"
              style={{ width: `${(passes[r].count / total) * 100}%`, background: `var(--q${r})` }}
              aria-label={`${PASSES[r]} passes: ${passes[r].count} of ${total}`}
              onClick={() => onPick(r)}
              {...hover(`${PASSES[r]} (${r}): ${passes[r].count} of ${total}`)}
            />
          ) : null,
        )}
      </div>
      <ul className="mt-2 grid grid-cols-4 gap-2 text-xs">
        {[3, 2, 1, 0].map((r) => (
          <li key={r} className="flex flex-col">
            <span className="flex items-center gap-1.5 text-dim">
              <span className="size-2.5 flex-none rounded-sm" style={{ background: `var(--q${r})` }} aria-hidden="true" />
              {r} · {PASSES[r]}
            </span>
            <span className="text-base font-semibold">{pct((passes[r]?.count ?? 0) / total)}</span>
            <span className="text-dim">{passes[r]?.count ?? 0} of {total}</span>
          </li>
        ))}
      </ul>
      {tip}
    </div>
  );
}

export type BarRow = { label: string; colour: string; value: number | null; note: string; mark?: number | null; onPick?: () => void };

/** Shares from 0 to 100%, each with a tick for what it is measured against. */
export function Bars({ rows, markName }: { rows: BarRow[]; markName?: string }) {
  return (
    <div className="flex flex-col gap-1.5">
      {rows.map((r) => (
        <button
          key={r.label}
          className="grid grid-cols-[6.5rem_1fr_6.5rem] items-center gap-2 text-left text-sm enabled:cursor-pointer"
          disabled={!r.onPick}
          onClick={r.onPick}
          title={`${r.label}: ${pct(r.value)} (${r.note})${markName && r.mark != null ? `; ${markName} ${pct(r.mark)}` : ""}`}
        >
          <span className="truncate">{r.label}</span>
          <span className="relative block h-3.5 rounded bg-panel-2">
            <span className="absolute inset-y-0 left-0 rounded" style={{ width: `${(r.value ?? 0) * 100}%`, background: r.colour }} />
            {r.mark != null && <span className="absolute -inset-y-1 w-0.5 rounded bg-text" style={{ left: `calc(${r.mark * 100}% - 1px)` }} />}
          </span>
          <span className="whitespace-nowrap">
            <strong>{pct(r.value)}</strong> <span className="text-xs text-dim">{r.note}</span>
          </span>
        </button>
      ))}
      {markName && <p className="text-xs text-dim">The upright mark is {markName}.</p>}
    </div>
  );
}

/** Places on a team's own half where a ball was played, the net at the top. */
export function CourtSpots({ title, note, spots, colourOf, sayOf, keys, name, play }: {
  title: string;
  note: string;
  spots: PlayedAt[];
  colourOf: (s: PlayedAt) => string;
  sayOf: (s: PlayedAt) => string;
  keys: { label: string; colour: string }[];
  name: Names;
  play: Play;
}) {
  return (
    <Graph
      title={title}
      events={`${spots.length} with a place`}
      note={note}
      table={<Table head={["Player", "What", "From the left", "From the net"]} rows={spots.map((s) => {
        const [x, y] = place(s.at, s.at[1] > 9);
        return [name(s.player), sayOf(s), `${x.toFixed(1)} m`, `${(y - 9).toFixed(1)} m`];
      })} />}
    >
      {spots.length === 0 ? (
        <p className="text-sm text-dim">No places yet: they need a confirmed court.</p>
      ) : (
        <>
          <svg viewBox="-1.5 8 12 12.5" className="mx-auto h-64" role="group" aria-label={title}>
            <CourtLines half />
            {spots.map((s, i) => {
              const [x, y] = place(s.at, s.at[1] > 9);
              const label = `${name(s.player)}: ${sayOf(s)}`;
              return (
                <g key={i} className="mark" role="button" tabIndex={0} aria-label={label} onClick={() => play(label, [s.clip])} onKeyDown={(e) => e.key === "Enter" && play(label, [s.clip])}>
                  <title>{label}</title>
                  <circle cx={x} cy={y} r={0.55} fill="transparent" />
                  <circle cx={x} cy={y} r={0.28} fill={colourOf(s)} stroke="var(--panel)" strokeWidth={0.08} />
                </g>
              );
            })}
          </svg>
          <p className="mt-1 flex flex-wrap justify-center gap-3 text-xs text-dim">
            {keys.map((k) => (
              <span key={k.label} className="flex items-center gap-1">
                <span className="size-2.5 rounded-full" style={{ background: k.colour }} aria-hidden="true" />
                {k.label}
              </span>
            ))}
          </p>
        </>
      )}
    </Graph>
  );
}

export type Kind = "share" | "rating" | "number";
export const show = (v: number | null | undefined, kind: Kind) =>
  v == null ? "–" : kind === "share" ? pct(v) : kind === "rating" ? v.toFixed(2) : `${v >= 0 ? "+" : ""}${v.toFixed(2)}`;

export type TrendPoint = { label: string; figure: Figure };

/** One measure, match by match, with the range each rests on. */
export function TrendChart({ title, points, kind, average, play }: { title: string; points: TrendPoint[]; kind: Kind; average: number | null; play: Play }) {
  const W = 600, H = 200, left = 46, right = 12, top = 12, bottom = 30;
  const had = points.flatMap((p) => [p.figure.value, p.figure.low, p.figure.high]).filter((v): v is number => v != null);
  const reach = Math.max(0.5, ...had.map(Math.abs));
  const [low, high] = kind === "share" ? [0, 1] : kind === "rating" ? [0, 3] : [-reach, reach];
  const x = (i: number) => left + ((W - left - right) * (i + 0.5)) / Math.max(1, points.length);
  const y = (v: number) => top + (H - top - bottom) * (1 - (Math.min(high, Math.max(low, v)) - low) / (high - low || 1));
  const line = points.flatMap((p, i) => (p.figure.value == null ? [] : [`${x(i)},${y(p.figure.value)}`]));
  // One value is a number, not a trend: a chart of it would be mostly empty.
  const trend = line.length > 1;
  return (
    <Graph
      title={title}
      events={`${many(points.reduce((n, p) => n + p.figure.of, 0), "event")} in ${many(points.length, "match", "matches")}`}
      note={trend ? `A bar through a point is the range the true value is likely in.${average == null ? "" : " Dashed: the average."}` : undefined}
      table={<Table head={["Match", "Value", "From", "Low", "High"]} rows={points.map((p) => [p.label, show(p.figure.value, kind), p.figure.of, show(p.figure.low, kind), show(p.figure.high, kind)])} />}
    >
      {!trend ? (
        <div className="flex flex-col items-start gap-1">
          {points.filter((p) => p.figure.value != null).map((p, i) => (
            <button key={i} className="flex cursor-pointer flex-col items-start" title="Watch" onClick={() => play(`${title}, ${p.label}`, p.figure.clips)}>
              <span className="stat-value">{show(p.figure.value, kind)}</span>
              <span className="text-xs text-dim">
                {p.label}, from {p.figure.of}
                {p.figure.low != null && p.figure.high != null && `. Likely between ${show(p.figure.low, kind)} and ${show(p.figure.high, kind)}`}
              </span>
            </button>
          ))}
          <p className="text-sm text-dim">{line.length ? "A trend line needs a second match with this figure." : "No match has this figure yet."}</p>
        </div>
      ) : (
      <svg viewBox={`0 0 ${W} ${H}`} className="w-full" role="group" aria-label={title}>
        {[low, (low + high) / 2, high].map((v) => (
          <g key={v}>
            <line x1={left} x2={W - right} y1={y(v)} y2={y(v)} className="grid" />
            <text x={left - 6} y={y(v) + 4} textAnchor="end" className="tick">{show(v, kind)}</text>
          </g>
        ))}
        {average != null && <line x1={left} x2={W - right} y1={y(average)} y2={y(average)} className="ref" />}
        <polyline points={line.join(" ")} fill="none" stroke="var(--chart1)" strokeWidth={2} />
        {points.map((p, i) => (
          <g
            key={i}
            className="mark"
            role="button"
            tabIndex={0}
            aria-label={`${p.label}: ${show(p.figure.value, kind)} from ${p.figure.of}`}
            onClick={() => play(`${title}, ${p.label}`, p.figure.clips)}
            onKeyDown={(e) => e.key === "Enter" && play(`${title}, ${p.label}`, p.figure.clips)}
          >
            <title>{`${p.label}: ${show(p.figure.value, kind)}, n = ${p.figure.of}`}</title>
            <rect x={x(i) - 14} y={top} width={28} height={H - top - bottom} fill="transparent" />
            {p.figure.low != null && p.figure.high != null && <line x1={x(i)} x2={x(i)} y1={y(p.figure.low)} y2={y(p.figure.high)} stroke="var(--chart1)" strokeWidth={1.5} opacity={0.5} />}
            {p.figure.value != null && <circle cx={x(i)} cy={y(p.figure.value)} r={4.5} fill="var(--chart1)" stroke="var(--panel)" strokeWidth={2} />}
            <text x={x(i)} y={H - 12} textAnchor="middle" className="tick">{p.label.slice(0, 10)}</text>
          </g>
        ))}
      </svg>
      )}
    </Graph>
  );
}
