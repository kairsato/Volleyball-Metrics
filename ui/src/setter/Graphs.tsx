/** The attack through time, this one against the ideal: speeding up into the
 *  jump, and when the jump and the swing came. Both are laid over each other
 *  from the ball being hit, and a click on either goes to that moment. */
import { type MouseEvent, useMemo, useState } from "react";
import type { Play } from "../bindings/Play";
import type { Timing } from "../bindings/Timing";
import type { Trace } from "../bindings/Trace";
import { Graph, Table } from "../charts";
import { axisOf, said } from "../units";
import { Legend } from "../viz";
import { between, drawn, marked, moments, spanOf, ticks, valueAt, when, written, type Of, type Part } from "./traces";

const REAL = { label: "This time", colour: "var(--chart1)" };
const IDEAL = { label: "Ideal", colour: "var(--ideal)", dashed: true };

type Shared = {
  timing: Timing;
  /** Where the play has got to, and what is pointed at, in seconds from the hit. */
  now: number;
  over: number | null;
  point: (t: number | null) => void;
  go: (t: number) => void;
};

const W = 440, H = 178, LEFT = 40, RIGHT = 10, TOP = 10, BOTTOM = 24;

function Panel({ part, of, name, dot, timing, now, over, point, go }: Shared & { part: Part; of: Of; name: string; dot: string }) {
  /** Where the pointer is on this one, for the values beside it. */
  const [mouse, setMouse] = useState<[number, number] | null>(null);
  const axis = of === "push" ? "push" : of === "feet" ? "height" : "speed";
  const [by, unit] = axisOf(axis);
  const { from, to, x, y, across, up, lines } = useMemo(() => {
    const [from, to] = spanOf(part, timing);
    const lines = ([[timing.better, IDEAL], [timing.real, REAL]] as [Trace | null, typeof REAL & { dashed?: boolean }][])
      .filter((l): l is [Trace, typeof REAL & { dashed?: boolean }] => !!l[0])
      .map(([trace, look]) => ({ trace, look, points: between(trace, of, ...drawn(part, trace, [from, to])) }));
    const all = lines.flatMap(l => l.points.map(p => p[1] * by));
    const up = ticks(Math.min(0, ...all), Math.max(...all));
    const [low, high] = [up[0], up[up.length - 1]];
    const x = (t: number) => LEFT + ((t - from) / (to - from)) * (W - LEFT - RIGHT);
    const y = (v: number) => TOP + (1 - (v * by - low) / (high - low)) * (H - TOP - BOTTOM);
    return { from, to, x, y, up, lines, across: ticks(from, to, 5).filter(t => t >= from && t <= to && Math.abs(t) > 1e-6) };
  }, [part, of, timing, by]);
  const at = (e: MouseEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const t = from + (((e.clientX - box.left) / box.width) * W - LEFT) / (W - LEFT - RIGHT) * (to - from);
    return Math.round(Math.min(to, Math.max(from, t)) * 50) / 50;
  };
  /** What a line has at a time, or in words why it has nothing there. */
  const valueOf = (l: (typeof lines)[number], t: number) => {
    const [first, last] = drawn(part, l.trace, [from, to]);
    return t < first - 1e-6 ? "not started" : t > last + 1e-6 ? "in the air" : valueAt(l.trace, of, t) ?? "–";
  };
  const told = over == null ? null : (
    <>
      <span className="text-dim">{when(over)}{Math.abs(over) < 0.005 ? "" : " the hit"}</span>
      {[...lines].reverse().map(l => {
        const v = valueOf(l, over);
        return (
          <span key={l.look.label} className="flex items-center gap-1.5">
            <svg width="16" height="8" aria-hidden="true"><line x1="1" x2="15" y1="4" y2="4" stroke={l.look.colour} strokeWidth="3" strokeDasharray={l.look.dashed ? "4 3" : undefined} /></svg>
            <strong className="font-semibold tabular-nums">{typeof v === "string" ? v : written[of](v)}</strong> <span className="text-dim">{l.look.label}</span>
          </span>
        );
      })}
    </>
  );
  return (
    <div className="min-w-0">
      <p className="text-xs"><strong className="font-semibold">{name}</strong>, {unit} <span className="text-dim">· dot: {dot}</span></p>
      <svg viewBox={`0 0 ${W} ${H}`} className="w-full cursor-pointer" role="img" aria-label={`${name}, ${lines.length > 1 ? "this time and ideal" : "ideal"}. The numbers are in the table under it.`}
        onMouseMove={e => { point(at(e)); setMouse([e.clientX, e.clientY]); }} onMouseLeave={() => { point(null); setMouse(null); }} onClick={e => go(at(e))}>
        <rect width={W} height={H} fill="transparent" />
        {up.map(v => (
          <g key={v}>
            <line x1={LEFT} x2={W - RIGHT} y1={y(v / by)} y2={y(v / by)} className={v === 0 ? "axis" : "grid"} style={v === 0 ? { stroke: "var(--line-2)" } : undefined} />
            <text x={LEFT - 6} y={y(v / by) + 4} textAnchor="end" className="tick">{Number(v.toFixed(2)).toString().replace("-", "−")}</text>
          </g>
        ))}
        {across.filter(t => Math.abs(x(t) - x(0)) > 22).map(t => <text key={t} x={x(t)} y={H - 7} textAnchor="middle" className="tick">{`${t < 0 ? "−" : "+"}${Math.abs(t).toFixed(1)} s`}</text>)}
        <line x1={x(0)} x2={x(0)} y1={TOP} y2={H - BOTTOM} style={{ stroke: "var(--dim)", strokeWidth: 1 }} />
        <text x={x(0)} y={H - 7} textAnchor={to <= 0 ? "end" : "middle"} className="tick" style={{ fill: "var(--text)" }}>hit</text>
        {now >= from && now <= to && <line x1={x(now)} x2={x(now)} y1={TOP} y2={H - BOTTOM} style={{ stroke: "var(--accent)", strokeWidth: 1.5 }} />}
        {over != null && over >= from && over <= to && <line x1={x(over)} x2={x(over)} y1={TOP} y2={H - BOTTOM} className="ref" />}
        {lines.map(l => (
          <polyline key={l.look.label} points={l.points.map(p => `${x(p[0]).toFixed(1)},${y(p[1]).toFixed(1)}`).join(" ")} fill="none"
            stroke={l.look.colour} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" strokeDasharray={l.look.dashed ? "6 5" : undefined} />
        ))}
        {lines.map(l => {
          const t = over ?? marked(of, l.trace), v = valueOf(l, t);
          return typeof v === "number" && t >= from && t <= to && <circle key={l.look.label} cx={x(t)} cy={y(v)} r={4.5} fill={l.look.colour} stroke="var(--panel)" strokeWidth={2} />;
        })}
      </svg>
      {told && mouse && <div className="tooltip flex flex-col" role="tooltip" style={{ left: Math.min(mouse[0] + 14, window.innerWidth - 270), top: mouse[1] + 14 }}>{told}</div>}
    </div>
  );
}

/** The two side by side, what they come to, and every tenth of a second as numbers. */
function Card({ part, title, about, note, left, right, ...shared }: Shared & { part: Part; title: string; about: string; note?: string; left: [Of, string, string]; right: [Of, string, string] }) {
  const { timing } = shared;
  const [from, to] = spanOf(part, timing);
  const times = Array.from({ length: Math.floor(to * 10 + 1e-6) - Math.ceil(from * 10 - 1e-6) + 1 }, (_, i) => (Math.ceil(from * 10 - 1e-6) + i) / 10);
  const cell = (trace: Trace, of: Of, t: number) => {
    const [first, last] = drawn(part, trace, [from, to]);
    const v = t >= first && t <= last ? valueAt(trace, of, t) : null;
    return v == null ? "–" : written[of](v);
  };
  const both: [string, Trace][] = [...(timing.real ? [["this time", timing.real] as [string, Trace]] : []), ["ideal", timing.better]];
  return (
    <Graph title={title} events={about} note={note}
      table={<Table head={["From the hit", ...[left, right].flatMap(m => both.map(b => `${m[1]}, ${b[0]}`))]}
        rows={times.map(t => [`${t > 0 ? "+" : t < 0 ? "−" : ""}${Math.abs(t).toFixed(1)} s`, ...[left, right].flatMap(m => both.map(b => cell(b[1], m[0], t)))])} />}>
      <div className="grid gap-x-5 gap-y-3 @2xl:grid-cols-2">
        {[left, right].map(([of, name, dot]) => <Panel key={of} part={part} of={of} name={name} dot={dot} {...shared} />)}
      </div>
      <Legend items={timing.real ? [REAL, IDEAL] : [IDEAL]} />
      <table className="data mt-2 text-sm">
        <thead>
          <tr>
            <th scope="col"><span className="sr-only">Moment, from the hit</span></th>
            {timing.real && <th scope="col">This time</th>}
            <th scope="col">Ideal</th>
          </tr>
        </thead>
        <tbody>
          {moments(part, timing).map(m => (
            <tr key={m.name}>
              <th scope="row" className="text-left font-medium">{m.name}</th>
              {timing.real && <td className="tabular-nums">{m.real}</td>}
              <td className="font-medium tabular-nums">{m.better}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Graph>
  );
}

/** Speeding up into the jump, and the timing of the jump and swing, this time against the ideal. */
export function AttackGraphs({ play, ms, seek }: { play: Play; ms: number; seek: (ms: number) => void }) {
  const [over, setOver] = useState<number | null>(null);
  const hitter = play.set.hitter, attack = play.attack, timing = hitter?.timing;
  if (!hitter || !attack || !timing) return null;
  const { t_ms } = attack;
  const shared: Shared = { timing, now: (ms - t_ms) / 1000, over, point: setOver, go: t => seek(t_ms + t * 1000) };
  const found = (key: string) => {
    const c = timing.real && attack.checks.find(c => c.key === key);
    return c ? said(c.found) : undefined;
  };
  return (
    <section className="@container flex flex-col gap-3" aria-label="The attack through time">
      {!timing.real && <p className="card text-sm">Their own run-up and jump {hitter.body ? "weren't read clearly enough to draw this time" : "haven't been read"}, so only the ideal is drawn.</p>}
      <Card part="run" title="Speeding up into the jump" about="from starting in to leaving the floor" note={found("approach")}
        left={["push", "Acceleration", "take-off"]} right={["speed", "Speed", "take-off"]} {...shared} />
      <Card part="jump" title="Timing of the jump and swing" about="from the last step to landing" note={found("jump_timing")}
        left={["feet", "Feet off the floor", "the top"]} right={["hand", "Hitting hand", "fastest"]} {...shared} />
    </section>
  );
}
