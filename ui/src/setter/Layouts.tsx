/** How both teams were laid out in a play, and are through the match: each
 *  layout on a small court with where the system has them, the system it is
 *  nearest, and what to put right. */
import { useEffect, useState } from "react";
import { api } from "../api";
import type { Habit } from "../bindings/Habit";
import type { Layout } from "../bindings/Layout";
import type { Layouts } from "../bindings/Layouts";
import type { Stander } from "../bindings/Stander";
import { distance, said } from "../units";

const colourOf = (team: number) => (team ? `var(--team${team})` : "var(--accent)");
/** The court is drawn from behind the team, the net at the top. */
const seenFrom = (side: number) => (p: [number, number]): [number, number] => {
  const [x, y] = [side < 0 ? p[0] : 9 - p[0], (p[1] - 9) * side];
  return [Math.min(9.9, Math.max(-0.9, x)), Math.min(10.1, Math.max(-1.1, y))];
};

/** What each player was doing, and where they should have been. */
const told = (s: Stander) => `${s.name}${s.role ? `, ${s.role}` : ""}${s.out ? ": out of place" : ""}`;

function Court({ layout }: { layout: Layout }) {
  const at = seenFrom(layout.side);
  const colour = colourOf(layout.team);
  const id = `to-${layout.key}-${layout.team}-${layout.t_ms}`;
  const ball = layout.ball && at(layout.ball);
  // Those out of place only, so the arrows left are the ones to act on; none
  // where the places are too rough to send anyone anywhere.
  const moves = layout.rough ? [] : layout.players.filter(s => s.better && s.out);
  return (
    <svg viewBox="-1.4 -1.5 11.8 12.7" className="w-full" role="img"
      aria-label={`${layout.title}: ${layout.players.map(told).join("; ")}`}>
      <defs>
        <marker id={id} viewBox="0 0 6 6" refX="5" refY="3" markerWidth="5" markerHeight="5" orient="auto"><path d="M0 0L6 3L0 6z" fill="var(--warn)" /></marker>
      </defs>
      <rect x="0" y="0" width="9" height="9" fill="var(--panel-2)" stroke="var(--line-2)" strokeWidth="0.06" />
      <line x1="0" y1="3" x2="9" y2="3" stroke="var(--line-2)" strokeWidth="0.05" />
      <line x1="-0.6" y1="0" x2="9.6" y2="0" stroke="var(--text)" strokeWidth="0.12" />
      {moves.map(s => {
        const [a, b] = [at(s.at), at(s.better!)];
        return <line key={`${s.person}-${s.at}`} x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} stroke="var(--warn)" strokeWidth="0.09" strokeDasharray="0.25 0.16" markerEnd={`url(#${id})`} />;
      })}
      {ball && <circle cx={ball[0]} cy={ball[1]} r="0.24" fill="var(--text)" stroke="var(--panel)" strokeWidth="0.08"><title>The ball</title></circle>}
      {layout.players.map(s => {
        const [x, y] = at(s.at);
        return (
          <g key={`${s.person}-${s.at}`}>
            <title>{told(s)}</title>
            <circle cx={x} cy={y} r="0.32" fill={colour} stroke="var(--panel)" strokeWidth="0.08" />
            <text x={x} y={y + 0.86} textAnchor="middle" fontSize="0.52" fill="var(--text)" stroke="var(--panel-2)" strokeWidth="0.14" paintOrder="stroke">
              {s.name.length > 9 ? `${s.name.slice(0, 8)}…` : s.name}
            </text>
          </g>
        );
      })}
    </svg>
  );
}

/** Judged by where they stood; the rest only count who was where. */
const PLACED = new Set(["receive", "defence"]);

function Card({ layout, show }: { layout: Layout; show: (ms: number) => void }) {
  const placed = PLACED.has(layout.key);
  const nearest = placed && layout.system && !layout.plays_it;
  return (
    <section className="card flex min-w-0 gap-3 text-sm" aria-label={layout.title}>
      <div className="w-2/5 max-w-60 shrink-0"><Court layout={layout} /></div>
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <div className="flex items-baseline gap-2">
          <h4 className="mr-auto font-semibold">{layout.title}</h4>
          <button className="link text-xs" onClick={() => show(layout.t_ms)} aria-label={`Show ${layout.title}`}>Show</button>
        </div>
        <p>
          {!layout.system ? <strong className="font-semibold">Not judged</strong>
            : nearest ? <><strong className="font-semibold">No clear system</strong><span className="text-dim"> · nearest to {layout.system.toLowerCase()}</span></>
              : <strong className="font-semibold">{layout.system}</strong>}
          {placed && layout.fit != null && <span className="text-dim tabular-nums" title="How near everyone was to their place in it"> · {Math.round(layout.fit * 100)}% in place</span>}
        </p>
        <p>{said(layout.found)}</p>
        {layout.about && <p className="text-dim">{said(layout.about)}</p>}
        {layout.improve.length > 0 && (
          <div>
            <h5 className="font-medium">To improve</h5>
            <ul className="list-disc pl-4">{layout.improve.map(w => <li key={w}>{said(w)}</li>)}</ul>
          </div>
        )}
        {layout.rough && <p className="text-xs text-dim">Rough: from this camera their distance along the court is hard to tell, so nobody is told where to move.</p>}
      </div>
    </section>
  );
}

function Habits({ habits }: { habits: Habit[] }) {
  return (
    <div className="flex flex-col gap-3">
      {habits.map(h => (
        <div key={h.key} className="flex flex-col gap-1">
          <h5 className="font-medium">{h.title}</h5>
          {h.key !== "setters" && h.tallies.length > 0 && h.judged > 0 && (
            <ul className="flex flex-col gap-0.5" aria-label={`${h.title}, how often`}>
              {h.tallies.map(t => (
                <li key={t.system} className="grid grid-cols-[11rem_1fr] items-center gap-2" title={`${t.system}: ${t.times} of ${h.judged}`}>
                  <span className="truncate text-dim">{t.system}</span>
                  <span className="flex items-center gap-1.5">
                    <span className="h-2 rounded-r" style={{ width: `${(t.times / h.judged) * 85}%`, background: colourOf(h.team) }} aria-hidden="true" />
                    <span className="tabular-nums">{t.times}</span>
                  </span>
                </li>
              ))}
            </ul>
          )}
          <p>{said(h.found)}{h.of > h.judged && <span className="text-dim"> {h.of - h.judged} more couldn't be judged.</span>}</p>
          {h.improve && <p><span className="font-medium">To improve: </span>{said(h.improve)}</p>}
        </div>
      ))}
    </div>
  );
}

export default function LayoutsOf({ video, t_ms, setter, show }: { video: number; t_ms: number; setter: number; show: (ms: number) => void }) {
  const [found, setFound] = useState<Layouts | null>(null);
  const [failure, setFailure] = useState("");
  useEffect(() => {
    let live = true;
    setFound(null);
    setFailure("");
    api.playLayouts(video, t_ms, setter).then(l => live && setFound(l), e => live && setFailure(String(e)));
    return () => { live = false; };
  }, [video, t_ms, setter]);
  if (failure) return <p className="card text-sm" role="alert">The layouts couldn't be worked out: {failure}</p>;
  if (!found) return <p className="card text-sm text-dim">Working out how each team was laid out…</p>;
  const name = (team: number) => found.teams[team - 1] ?? "a team not known";
  const group = (offence: boolean) => {
    const all = found.layouts.filter(l => l.offence === offence);
    if (!all.length) return null;
    // The defence can be of both teams in one play: a dig, then the next attack.
    return (
      <div className="flex flex-col gap-2">
        {[...new Set(all.map(l => l.team))].map(team => (
          <div key={team} className="flex flex-col gap-2">
            <h3 className="heading">{offence ? "Offence" : "Defence"} <span className="text-xs font-normal text-dim">· {name(team)}</span></h3>
            <div className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(min(26rem,100%),1fr))]">{all.filter(l => l.team === team).map(l => <Card key={l.key + l.t_ms} layout={l} show={show} />)}</div>
          </div>
        ))}
      </div>
    );
  };
  return (
    <section className="flex flex-col gap-3" aria-label="Offensive and defensive layouts">
      <div>
        <h2 className="heading">Offensive and defensive layouts</h2>
        <p className="text-xs text-dim">Each court is seen from behind the team, the net at the top. Dashed arrows go from where someone stood to their place in the system it is nearest.</p>
      </div>
      {group(true)}
      {group(false)}
      <h3 className="heading">Through the match</h3>
      <div className="flex flex-wrap items-start gap-3">
        {[1, 2].map(team => (
          <section key={team} className="card flex min-w-0 flex-[1_1_26rem] flex-col gap-3 text-sm" aria-label={`${name(team)} through the match`}>
            <h4 className="font-semibold"><span className={`mr-1.5 inline-block size-2.5 ${team === 2 ? "" : "rounded-full"}`} style={{ background: colourOf(team) }} aria-hidden="true" />{name(team)}</h4>
            <Habits habits={found.habits.filter(h => h.team === team)} />
          </section>
        ))}
      </div>
      <details className="card text-sm">
        <summary className="cursor-pointer font-medium">How the layouts are judged</summary>
        <div className="mt-2 flex flex-col gap-1.5">
          <p>Everyone's place is where they stood on the floor in the video at that moment, held against each system's places. The system whose places they were nearest is named; when they weren't near any, it says no clear system.</p>
          <p>Coaches describe what each system is for, and a few distances: a perimeter's wings about {distance(6.1)} off the net, the player up about {said("3 m")} off it. The other places, and how far off counts as out of place, are this app's own.</p>
          <p>Who is in the front or back row isn't known, so a 6-2 and a 4-2 can't be told apart, nor can players standing in the wrong order.</p>
          <p className="text-dim">Drawn from: Coaches Insider, “Defensive systems”; The Art of Coaching Volleyball, “Breaking down rotation defense”; Human Kinetics, “Creating the W formation” and “Correct positioning key to volleyball defense”; Hileno and others, 2018, on attack coverage.</p>
        </div>
      </details>
    </section>
  );
}
