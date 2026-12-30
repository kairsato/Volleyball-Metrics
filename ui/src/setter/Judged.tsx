/** One touch, judged: the one thing to work on first, everything checked in the
 *  order it happens, and this time against the better play. */
import type { ReactNode } from "react";
import type { Check } from "../bindings/Check";
import type { Play } from "../bindings/Play";
import { said } from "../units";
import { AS_GOOD, because, fixesOf, markOf, numbers, stagesOf, standingOf, tally, versus, worth, type Mark, type Row, type Scored, type Standing } from "./insight";
import type { Touch } from "./moments";

const MARKS: Record<Mark, { sign: string; word: string; counted: string; colour: string }> = {
  fix: { sign: "✕", word: "To fix", counted: "to fix", colour: "var(--critical)" },
  nearly: { sign: "≈", word: "Nearly", counted: "only just missed", colour: "var(--warn)" },
  good: { sign: "✓", word: "Good", counted: "good", colour: "var(--good)" },
  unseen: { sign: "?", word: "Not judged", counted: "not judged", colour: "var(--dim)" },
};

function Chip({ mark }: { mark: Mark }) {
  const m = MARKS[mark];
  return <span className="chip shrink-0" style={{ color: m.colour }}><span aria-hidden="true">{m.sign}</span> {m.word}</span>;
}

const STANDINGS: Record<Standing, { sign: string; word: string; colour: string }> = {
  good: { sign: "✓", word: "Good", colour: "var(--good)" },
  fair: { sign: "≈", word: "Fair", colour: "var(--warn)" },
  poor: { sign: "✕", word: "Needs work", colour: "var(--critical)" },
};

function Meter({ score, thin, rough }: { score: number; thin?: boolean; rough: boolean }) {
  const colour = rough ? "var(--dim)" : STANDINGS[standingOf(score)].colour;
  return (
    <span className={`block w-full overflow-hidden rounded-full ${thin ? "h-1" : "h-2"}`} style={{ background: `color-mix(in srgb, ${colour} 22%, var(--panel))` }} aria-hidden="true">
      <span className="block h-full rounded-full" style={{ width: `${score}%`, background: colour }} />
    </span>
  );
}

/** How well a touch went, out of 100, and each part of it. */
export function Points({ scored }: { scored: Scored | null }) {
  if (!scored) return <p className="text-dim">Too little of it could be judged to give it a score.</p>;
  const standing = STANDINGS[standingOf(scored.score)];
  return (
    <div className="flex flex-col gap-1.5">
      <p className="flex items-baseline gap-2">
        <span className="stat-value">{scored.score}</span><span className="text-dim">out of 100</span>
        {scored.rough ? <span className="chip ml-auto shrink-0 self-center">Rough: little seen</span>
          : <span className="chip ml-auto shrink-0 self-center" style={{ color: standing.colour }}><span aria-hidden="true">{standing.sign}</span> {standing.word}</span>}
      </p>
      <Meter score={scored.score} rough={scored.rough} />
      <dl className="mt-1 grid grid-cols-[auto_1fr_auto] items-center gap-x-3 gap-y-0.5 text-xs">
        {scored.parts.map(p => (
          <div key={p.stage} className="contents">
            <dt className="text-dim">{p.name}</dt>
            <dd className="contents"><Meter score={p.score} rough={scored.rough} thin /><span className="text-right tabular-nums">{p.score}</span></dd>
          </div>
        ))}
      </dl>
      <p className="text-xs text-dim">From {scored.judged === scored.of ? `all ${scored.of}` : `the ${scored.judged} of ${scored.of}`} things checked{scored.judged === scored.of ? "" : " that could be judged"}.</p>
    </div>
  );
}

/** How many of the checks went each way. */
export function Tally({ checks }: { checks: Check[] }) {
  const n = tally(checks);
  return (
    <span className="flex flex-wrap gap-x-3 text-xs text-dim">
      {(Object.keys(MARKS) as Mark[]).filter(m => n[m]).map(m => (
        <span key={m} className="whitespace-nowrap"><span aria-hidden="true" style={{ color: MARKS[m].colour }}>{MARKS[m].sign}</span> {n[m]} {MARKS[m].counted}</span>
      ))}
    </span>
  );
}

type Showing = { chosen: string | null; show: (c: Check) => void };

function Show({ check, chosen, show }: Showing & { check: Check }) {
  return <button className="link shrink-0 text-xs" aria-pressed={chosen === check.key} onClick={() => show(check)} aria-label={`Show ${check.title}`}>Show</button>;
}

/** What to work on first, whole; and what comes after it, by name. */
function First({ play, touch, checks, chosen, show }: Showing & { play: Play; touch: Touch; checks: Check[] }) {
  const [first, ...rest] = fixesOf(touch, checks);
  if (!first) {
    const judged = checks.some(c => c.verdict === "good");
    return (
      <section className="card flex flex-col gap-1.5 text-sm" aria-label="Work on this first">
        <h3 className="text-lg font-semibold">{judged ? "Nothing to fix here" : "Nothing could be judged here"}</h3>
        <Tally checks={checks} />
      </section>
    );
  }
  const nearly = markOf(first) === "nearly";
  const clear = rest.filter(c => markOf(c) === "fix"), close = rest.filter(c => markOf(c) === "nearly");
  const why = because(play, touch, first);
  const names = (list: Check[]) => list.map((c, i) => (
    <span key={c.key}>{i > 0 && ", "}<button className="link" onClick={() => show(c)}>{c.title}</button></span>
  ));
  return (
    <section className="card flex flex-col gap-3 text-sm" aria-label="Work on this first" style={{ borderColor: `color-mix(in srgb, ${MARKS[markOf(first)].colour} 55%, var(--line))` }}>
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <p className="eyebrow">{nearly ? "Nothing clearly to fix. Nearest to it" : "Work on this first"}</p>
        <Tally checks={checks} />
      </div>
      <div>
        <div className="flex items-baseline gap-3">
          <h3 className="text-lg font-semibold">{first.title}</h3>
          <Show check={first} chosen={chosen} show={show} />
        </div>
        <p>{said(first.found)} <span className="text-dim">Aim: {said(first.target)}.</span></p>
        {why && <p>{said(why)}</p>}
      </div>
      <div className="grid gap-x-6 gap-y-3 [grid-template-columns:repeat(auto-fit,minmax(16rem,1fr))]">
        <div><h4 className="eyebrow">Change</h4><p>{said(first.advice)}</p></div>
        <div><h4 className="eyebrow">Drill</h4><p>{said(first.drill)}</p></div>
      </div>
      {rest.length > 0 && (
        <p className="border-t border-line pt-2.5 text-dim">
          {clear.length > 0 && <>Then: {names(clear)}. </>}
          {close.length > 0 && <>Only just missed: {names(close)}.</>}
        </p>
      )}
    </section>
  );
}

/** One thing checked: whole when there is something to change, else a line. */
function Checked({ check: c, first, chosen, show }: Showing & { check: Check; first: boolean }) {
  const mark = markOf(c);
  const on = chosen === c.key;
  const fix = c.verdict === "fix";
  return (
    <li className={`flex flex-col gap-1 border-t border-line pt-2.5 ${on ? "shadow-[-10px_0_0_-7px_var(--accent)]" : ""}`} aria-current={on || undefined}>
      <div className="flex items-baseline gap-2">
        {fix ? <Chip mark={mark} /> : <span aria-hidden="true" style={{ color: MARKS[mark].colour }}>{MARKS[mark].sign}</span>}
        <h4 className="mr-auto min-w-0 font-semibold">{c.title}{!fix && <span className="sr-only">: {MARKS[mark].word}</span>}</h4>
        <Show check={c} chosen={chosen} show={show} />
      </div>
      <p className={fix ? "" : "text-dim"} title={fix ? undefined : `Aim: ${said(c.target)}`}>{said(c.found)}</p>
      {fix && (first ? <p className="text-dim">Work on this first: see above.</p> : (
        <>
          <p>{said(c.advice)}</p>
          <p className="text-dim">Drill: {said(c.drill)}</p>
          <p className="text-xs text-dim">Aim: {said(c.target)}</p>
        </>
      ))}
    </li>
  );
}

/** What to work on, anything more to show about it, then every check in the order of the touch. */
export function Judged({ play, touch, checks, chosen, show, children }: Showing & { play: Play; touch: Touch; checks: Check[]; children?: ReactNode }) {
  if (!checks.length) return children;
  const first = fixesOf(touch, checks)[0];
  return (
    <div className="@container flex flex-col gap-3">
      <First play={play} touch={touch} checks={checks} chosen={chosen} show={show} />
      {children}
      <div className="grid items-start gap-3 @3xl:grid-cols-3">
        {stagesOf(touch, checks).map((s, i) => (
          <section key={s.stage} className="card flex flex-col gap-2.5 text-sm" aria-label={s.name}>
            <div className="flex flex-wrap items-baseline justify-between gap-x-3">
              <h3 className="heading"><span className="text-dim">{i + 1}</span> {s.name}</h3>
              <Tally checks={s.checks} />
            </div>
            <ul className="flex flex-col gap-2.5">
              {s.checks.map(c => <Checked key={c.key} check={c} first={c === first} chosen={chosen} show={show} />)}
            </ul>
          </section>
        ))}
      </div>
    </div>
  );
}

/** What was done and what it led to, as it was and as the better play has them. */
export function Versus({ play, touch }: { play: Play; touch: Touch }) {
  const rows = versus(play, touch);
  if (!rows.length) return null;
  const told = worth(play, touch);
  const lines = (list: Row[]) => list.map(r => (
    <tr key={r.key}>
      <th scope="row" className="text-left font-medium">{r.name}</th>
      <td className="tabular-nums">{said(r.real)}</td>
      <td className={r.better === AS_GOOD ? "text-dim" : "font-medium tabular-nums"}>{said(r.better)}</td>
    </tr>
  ));
  const [did, led] = [rows.filter(r => !r.outcome), rows.filter(r => r.outcome)];
  return (
    <section className="card text-sm" aria-label="Against the better play">
      <h2 className="heading">Against the better {touch}</h2>
      {told && <p className="mt-1">{told}</p>}
      <table className="data mt-1">
        <thead>
          <tr>
            <th scope="col"><span className="sr-only">Measure</span></th>
            <th scope="col">This time</th>
            <th scope="col">Better</th>
          </tr>
        </thead>
        <tbody>{lines(did)}</tbody>
        {led.length > 0 && (
          <tbody>
            {did.length > 0 && <tr><th scope="rowgroup" colSpan={3} className="eyebrow">What it led to</th></tr>}
            {lines(led)}
          </tbody>
        )}
      </table>
    </section>
  );
}

export function Score({ score }: { score: number | null }) {
  if (score == null) return null;
  const colour = score >= 0.75 ? "var(--good)" : score >= 0.4 ? "var(--warn, #e0a030)" : "var(--critical)";
  return (
    <span className="flex items-center gap-1.5" title="How near the ideal">
      <span className="h-1.5 w-16 overflow-hidden rounded-full bg-line" aria-hidden="true">
        <span className="block h-full rounded-full" style={{ width: `${Math.round(score * 100)}%`, background: colour }} />
      </span>
      <span className="tabular-nums">{Math.round(score * 100)}%</span>
    </span>
  );
}

/** Every number behind it, each once, for those who want them. */
export function Numbers({ play, touch }: { play: Play; touch: Touch }): ReactNode {
  const all = numbers(play, touch);
  if (!all.length) return null;
  return (
    <details className="card text-sm">
      <summary className="heading cursor-pointer">Every number ({all.length})</summary>
      <table className="data mt-1">
        <thead>
          <tr>
            <th scope="col">Measure</th>
            <th scope="col">This time</th>
            <th scope="col">Ideal</th>
          </tr>
        </thead>
        <tbody>
          {all.map(s => (
            <tr key={s.key}>
              <th scope="row" className="text-left font-medium">{s.name}</th>
              <td>{said(s.value)}<Score score={s.score} /></td>
              <td className="text-dim">{said(s.ideal)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
}
