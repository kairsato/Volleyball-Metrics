import { useEffect, useMemo, useRef, useState } from "react";
import { ACTIONS, type RallyFilter, rallyPasses, rallyWithin } from "./actionFilter";
import type { Action } from "./bindings/Action";
import type { Edit } from "./bindings/Edit";
import type { Flight } from "./bindings/Flight";
import type { Period } from "./bindings/Period";
import type { Range } from "./bindings/Range";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Shot } from "./bindings/Shot";
import type { Why } from "./bindings/Why";
import { AutoPlay } from "./controls";
import { clock, lasting } from "./format";
import { before, partAt, setsOf } from "./group";
import { Icon } from "./icons";
import { label } from "./overlay";
import { covered } from "./Shell";
import { rallyShot } from "./shots";
import { TEAM_COLOURS, useIgnored, useTeamName, useTeamSide } from "./teams";
import { WHYS, whyText } from "./why";
import { distances, paces } from "./units";

/** Worth asking the user about. */
export const doubtful = (r: Rally) => !r.void && !r.checked && (r.won === 0 || r.won_sure < 0.8 || r.sure < 0.7);

/** The reason for the point hasn't been seen to by anyone, and may be wrong. */
const unsure = (r: Rally) => !r.void && r.won !== 0 && !r.why_sure;

/** What a team is called, or "nobody". */
function useTeam() {
  const name = useTeamName();
  return (n: number) => (n === 0 ? "nobody" : name(n));
}
/** A mark in the team's colour and shape, as on the video. */
export function Mark({ team }: { team: number }) {
  return <span className={`mr-1 inline-block size-2 align-middle ${team === 2 ? "" : "rounded-full"}`} style={{ background: TEAM_COLOURS[team - 1] }} aria-hidden="true" />;
}

type Change = { served?: number; won?: number; void?: boolean; why?: Why };

const rallyEdit = (r: Rally, change: Change): Edit => ({
  kind: "rally",
  at_ms: Math.round((r.from_ms + r.to_ms) / 2),
  served: change.served ?? null,
  won: change.won ?? null,
  // Naming a winner or server of a rally shown as live also says it is one, so it
  // still counts if Custom holds an earlier "Not a rally" that this view doesn't.
  void: change.void ?? (!r.void && (change.won !== undefined || change.served !== undefined) ? false : null),
  why: change.why ?? null,
});

/** What each stretch outside the match is called. */
const PERIODS = { before: "Warm-up", break: "Break", after: "After the match" };

/** A stretch that isn't the match, where it falls among the rallies. */
function Outside({ p, show, edit }: { p: Period; show: (ms: number) => void; edit: (c: Edit) => void }) {
  const name = PERIODS[p.kind];
  return (
    <li className="period" data-period={p.kind}>
      <button className="row-time" onClick={() => show(p.from_ms)} aria-label={`Show the start of: ${name}`}>{clock(p.from_ms / 1000)}</button>
      <span className="min-w-0 flex-1 py-1.5">
        <span className="font-medium">{name}</span> <span className="text-dim">· {lasting(p.to_ms - p.from_ms)}</span>
        {p.left_out > 0 && <span className="block text-xs text-dim">{p.left_out === 1 ? "1 false rally" : `${p.left_out} false rallies`} not counted</span>}
      </span>
      {p.left_out > 0 && (
        <button className="button mr-1.5 px-2.5 text-xs" title="This is part of the match: count what was found in it"
          onClick={() => edit({ kind: "period", from_ms: p.from_ms, to_ms: p.to_ms, counts: true })}>Count {p.left_out === 1 ? "it" : "them"}</button>
      )}
    </li>
  );
}

/** Where one video of a match starts on its timeline, and what is said there. */
export type Heading = { ms: number; name: string; says: string };

/** Where the next video of the match starts, among the rallies. */
function Video({ n, v, show }: { n: number; v: Heading; show: (ms: number) => void }) {
  return (
    <li className="video-start" data-video={n}>
      <button className="row-time" onClick={() => show(v.ms)} aria-label={`Show the start of video ${n}`}>{clock(v.ms / 1000)}</button>
      <span className="part-number">{n}</span>
      <span className="min-w-0 flex-1 truncate py-1.5" title={v.name}><span className="font-medium">{v.name}</span>{v.says && <span className="text-dim"> · {v.says}</span>}</span>
    </li>
  );
}

type Props = {
  video: number;
  rallies: Rally[];
  /** The warm-up, breaks and time after the match. */
  periods: Period[];
  duration_ms: number;
  people: Person[];
  /** The videos the match is in, one after another; nothing if there is just the one. */
  videos: Heading[];
  /** Who can have played the ball at a moment. */
  near: (ms: number) => Person[];
  /** Where the video is, in ms. */
  now: number;
  undoable: number;
  filter: RallyFilter;
  setFilter: (f: RallyFilter) => void;
  /** Whether those listed play one after another. */
  auto: boolean;
  setAuto: (on: boolean) => void;
  /** Told whether a rally is being checked. */
  onCheck: (on: boolean) => void;
  /** Seeks, and if `until` is given plays up to it. */
  show: (ms: number, until?: number) => void;
  edit: (change: Edit) => void;
  undo: () => void;
  /** Asks which playlist to put moments in, beside the button pressed. */
  add: (what: string, shots: Shot[], from: Element) => void;
};

export function Rallies({ video, rallies, periods, duration_ms, people, videos, near, now, undoable, filter: asked, setFilter, auto, setAuto, onCheck, show, edit, undo, add }: Props) {
  const team = useTeam();
  const side = useTeamSide();
  /** Name, and where the team is in the picture just now. */
  const where = (n: number) => (n === 0 ? "nobody" : `${team(n)}${side(n) ? ` (${side(n)})` : ""}`);
  /** The rally under review, by its start, which corrections don't move. */
  const [reviewing, setReviewing] = useState<number | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  /** Whether the review asks why each point was won, not who won it. */
  const [asking, setAsking] = useState(false);
  const [starts, setStarts] = useState<number | null>(null);
  const { ignored, only } = useIgnored();
  const players = people.filter((p) => p.player && !ignored(p.team));
  // Someone whose team has since been ignored is no longer looked for.
  const wanted = rallyWithin(asked, people, ignored);
  const matches = (r: Rally) => rallyPasses(r, wanted, people, only);
  const counted = rallies.filter((r) => !r.void).length;
  const shotOf = (r: Rally) => rallyShot(video, r, rallies.indexOf(r) + 1, team);
  /** Those listed that count. */
  const listed = rallies.filter((r) => !r.void && matches(r));
  const list = useRef<HTMLOListElement>(null);
  const current = rallies.findIndex((r) => r.from_ms === reviewing);
  const left = rallies.filter(doubtful).length;
  const playing = rallies.findIndex((r) => now >= r.from_ms - 500 && now <= r.to_ms + 500);

  const unexplained = rallies.filter(unsure).length;
  const filtered = wanted.set !== 0 || wanted.action !== "" || wanted.person !== 0;
  const checking = reviewing !== null;
  useEffect(() => {
    onCheck(checking);
    return () => onCheck(false);
  }, [checking, onCheck]);
  /** The videos and stretches that start before rally `i`, or after the last. */
  const outside = (i: number) => {
    const here = (ms: number) => (i === 0 || ms >= rallies[i - 1].from_ms) && (i === rallies.length || ms < rallies[i].from_ms);
    // A video can start with a rally, and one that ended the video before is done by then.
    const opens = (ms: number) => (i === 0 || ms > rallies[i - 1].from_ms) && (i === rallies.length || ms <= rallies[i].from_ms);
    return filtered ? [] : [
      ...videos.flatMap((v, n) => (opens(v.ms) ? [{ ms: v.ms, row: <Video key={`video${n}`} n={n + 1} v={v} show={show} /> }] : [])),
      ...periods.filter((p) => here(p.from_ms)).map((p) => ({ ms: p.from_ms, row: <Outside key={`${p.kind}${p.from_ms}`} p={p} show={show} edit={edit} /> })),
    ].sort((a, b) => a.ms - b.ms).map((x) => x.row);
  };
  const begins = videos.length ? videos.map((v) => v.ms) : [0];
  /** The start and end of the video a moment is in. */
  const around = (ms: number): [number, number] => {
    const n = partAt(begins, ms);
    return [begins[n], begins[n + 1] ?? duration_ms];
  };
  /** Whether the set is worth saying beside each rally. */
  const sets = rallies.some((r) => r.set !== rallies[0].set);

  const look = (i: number, why = asking) => {
    const r = rallies[i];
    if (!r) return setReviewing(null);
    setReviewing(r.from_ms);
    // The reason is in the last few seconds.
    if (why) return show(before(begins, r.to_ms, 5000), r.to_ms + 3000);
    // The next serve shows who won, so it plays on into it.
    const next = rallies[i + 1];
    const until = next ? Math.min(next.from_ms + 3000, r.to_ms + 15000) : r.to_ms + 4000;
    show(before(begins, r.from_ms, 1000), until);
  };
  const onward = (from: number, by: 1 | -1, why = asking) => {
    const due = why ? unsure : doubtful;
    for (let i = from + by; i >= 0 && i < rallies.length; i += by) if (due(rallies[i])) return look(i, why);
    setReviewing(null);
  };
  const start = (why: boolean) => {
    setAsking(why);
    onward(-1, 1, why);
  };
  const answer = (change: Change) => {
    edit(rallyEdit(rallies[current], change));
    onward(current, 1);
  };

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      const on = e.target as HTMLElement;
      if (e.ctrlKey || e.metaKey || e.altKey || ["SELECT", "INPUT", "TEXTAREA"].includes(on.tagName)) return;
      // Heard before anything else, so a key meant for Metrics or Help would otherwise correct a rally out of sight.
      if (covered()) return;
      const key = e.key.toLowerCase();
      if (key === "u" && undoable > 0) undo();
      else if (current < 0) return;
      else if (!asking && (key === "1" || key === "2")) answer({ won: Number(key) });
      else if (key === "x") answer({ void: true });
      else if (key === "enter" && asking && rallies[current].why !== "unclear") answer({ why: rallies[current].why });
      else if (key === "enter" && !asking && rallies[current].won !== 0) answer({ won: rallies[current].won });
      else if (key === "n") onward(current, e.shiftKey ? -1 : 1);
      else if (key === "r") look(current);
      else if (key === "escape") setReviewing(null);
      else return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", press, true);
    return () => window.removeEventListener("keydown", press, true);
  });

  useEffect(() => {
    list.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  }, [playing, reviewing]);
  // Going on to another video of the match brings its rallies into view, before the first of them is played.
  const shown = partAt(begins, now);
  useEffect(() => {
    const l = list.current;
    const heading = l?.querySelector(`[data-video="${shown + 1}"]`);
    if (l && heading && !l.querySelector('[aria-current="true"]')) l.scrollTop += heading.getBoundingClientRect().top - l.getBoundingClientRect().top;
  }, [shown]);

  const r = rallies[current];
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      {r && asking ? (
        <section className="review" aria-label="Why the point was won">
          <h2 className="text-sm font-semibold">Rally {current + 1} · {clock(r.from_ms / 1000)} <span className="font-normal text-dim">({unexplained} unsure)</span></h2>
          <p className="mt-1 text-sm">{r.won === 0 ? "Who won isn't known yet." : <><Mark team={r.won} /><strong>{where(r.won)}</strong> won the point. Why?</>}</p>
          <div className="mt-2 grid grid-cols-2 gap-1.5 text-xs [&_.button]:whitespace-normal [&_.button]:px-2 [&_.button]:leading-tight" role="group" aria-label="Reasons">
            {WHYS.map(([why, text]) => (
              <button key={why} className={`button ${r.why === why ? "primary" : ""}`} aria-pressed={r.why === why} onClick={() => answer({ why })}>{text}</button>
            ))}
          </div>
          <div className="mt-2 grid grid-cols-3 gap-1 text-sm">
            <button className="button" disabled={r.why === "unclear"} onClick={() => answer({ why: r.why })}>Right <kbd>Enter</kbd></button>
            <button className="button" onClick={() => look(current)}>Again <kbd>R</kbd></button>
            <button className="button" onClick={() => onward(current, 1)}>Skip <kbd>N</kbd></button>
          </div>
          <button className="mt-2 text-xs underline" onClick={() => setReviewing(null)}>Stop (Esc)</button>
        </section>
      ) : r ? (
        <section className="review" aria-label="Review">
          <h2 className="text-sm font-semibold">Rally {current + 1} · {clock(r.from_ms / 1000)} <span className="font-normal text-dim">({left} to check)</span></h2>
          <p className="mt-1 text-sm">
            {r.served !== 0 && <Mark team={r.served} />}{where(r.served)} served. {r.won === 0 ? "Who won the point?" : <>Did <Mark team={r.won} /><strong>{where(r.won)}</strong> win the point?</>}
          </p>
          <div className="mt-2 grid grid-cols-2 gap-1 text-sm">
            <button className="button" onClick={() => answer({ won: 1 })}><Mark team={1} />{team(1)}{side(1) && <span className="text-xs text-dim"> ({side(1)})</span>} won <kbd>1</kbd></button>
            <button className="button" onClick={() => answer({ won: 2 })}><Mark team={2} />{team(2)}{side(2) && <span className="text-xs text-dim"> ({side(2)})</span>} won <kbd>2</kbd></button>
            <button className="button primary" disabled={r.won === 0} onClick={() => answer({ won: r.won })}>Looks right <kbd>Enter</kbd></button>
            <button className="button" onClick={() => answer({ void: true })}>Not a rally <kbd>X</kbd></button>
            <button className="button" onClick={() => look(current)}>Again <kbd>R</kbd></button>
            <button className="button" onClick={() => onward(current, 1)}>Skip <kbd>N</kbd></button>
          </div>
          <button className="mt-2 text-xs underline" onClick={() => setReviewing(null)}>Stop reviewing (Esc)</button>
        </section>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          {left === 0 ? (
            <p className="flex flex-1 items-center gap-1.5 text-sm font-medium"><span className="text-good"><Icon name="check" size={16} /></span>Winners checked</p>
          ) : (
            <button className="button primary flex-1" onClick={() => start(false)}>Check {left} doubtful {left === 1 ? "rally" : "rallies"}</button>
          )}
          {unexplained > 0 && (
            <button className="button" onClick={() => start(true)} title="Go through why each point was won">
              Check why <span className="count">{unexplained}</span>
            </button>
          )}
        </div>
      )}
      <div className="flex flex-wrap items-center justify-between text-xs text-dim">
        <span role="status" className="whitespace-nowrap">{filtered ? `${listed.length} of ${counted} rallies` : `${counted} rallies`}</span>
        <span className="ml-auto mr-1.5"><AutoPlay on={auto} set={setAuto} /></span>
        <button className="tool small" disabled={!listed.length} title="Add every rally listed to a playlist"
          onClick={(e) => add(listed.length === 1 ? "1 rally" : `${listed.length} rallies`, listed.map(shotOf), e.currentTarget)}>
          <Icon name="playlist" size={14} />Add all
        </button>
        <button className="tool small" disabled={undoable === 0} onClick={undo} title="Undo the last correction (U)"><Icon name="undo" size={14} />Undo</button>
      </div>

      <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Filter the rallies">
        {sets && (
          <select className="picker min-w-0 flex-[1_0_100%]" aria-label="In the set" value={wanted.set} onChange={(e) => setFilter({ ...wanted, set: Number(e.target.value) })}>
            <option value={0}>Every set</option>
            {[...new Set(rallies.map((r) => r.set))].sort((a, b) => a - b).map((s) => <option key={s} value={s}>Set {s}</option>)}
          </select>
        )}
        <select className="picker min-w-0 flex-1" aria-label="With the action" value={wanted.action} onChange={(e) => setFilter({ ...wanted, action: e.target.value as RallyFilter["action"] })}>
          <option value="">Any action</option>
          {ACTIONS.map(([a, text]) => <option key={a} value={a}>{text}</option>)}
        </select>
        <select className="picker min-w-0 flex-1" aria-label="By the player" value={wanted.person} onChange={(e) => setFilter({ ...wanted, person: Number(e.target.value) })}>
          <option value={0}>{only ? `By ${team(only)}` : "By anyone"}</option>
          {players.map((p) => <option key={p.id} value={p.id}>{label(p)}</option>)}
        </select>
      </div>

      <ol ref={list} className="rows" aria-label="Rallies">
        {rallies.map((x, i) => !matches(x) ? outside(i) : [...outside(i), (
          <li key={x.from_ms} data-rally={i + 1} className={`row ${x.void ? "opacity-50" : ""}`} aria-current={i === playing || x.from_ms === reviewing}>
            <div className="flex items-center gap-1">
              <button className="row-time" onClick={() => show(before(begins, x.from_ms, 1000), x.to_ms + 2000)} aria-label={`Play rally ${i + 1}`}>
                {clock(x.from_ms / 1000)}
              </button>
              <button className="row-main" onClick={() => setOpen(open === x.from_ms ? null : x.from_ms)} aria-expanded={open === x.from_ms}>
                {x.void ? "Not a rally" : x.won === 0 ? "Winner unknown" : <><Mark team={x.won} />{team(x.won)} won</>}
                {doubtful(x) && <span className="ml-1 text-warn" title="Worth checking">?</span>}
                {!x.void && x.won !== 0 && x.why !== "unclear" && (
                  <span className="block pl-3 text-xs text-dim">{whyText(x.why)}{x.why_sure ? "" : " (guess)"}</span>
                )}
              </button>
              {sets && <span className="text-xs text-dim" title={`Set ${x.set}`}>S{x.set}</span>}
              <span className="row-score">
                <span className={x.won === 1 && !x.void ? "font-semibold text-text" : ""}>{x.score[0]}</span>–<span className={x.won === 2 && !x.void ? "font-semibold text-text" : ""}>{x.score[1]}</span>
              </span>
              {!x.void && (
                <button className="row-add" aria-label={`Add rally ${i + 1} to a playlist`} title="Add to a playlist" onClick={(e) => add(`rally ${i + 1}`, [shotOf(x)], e.currentTarget)}>
                  <Icon name="plus" size={14} />
                </button>
              )}
            </div>
            {open === x.from_ms && <Details r={x} people={near(x.from_ms)} now={now} show={show} edit={edit} video={around(x.from_ms)} several={videos.length > 1}
              first={!rallies.slice(0, i).some((r) => !r.void && r.from_ms >= around(x.from_ms)[0])} last={!rallies.slice(i + 1).some((r) => !r.void && r.from_ms < around(x.from_ms)[1])} />}
          </li>
        )])}
        {outside(rallies.length)}
      </ol>

      <div className="flex items-center gap-2 border-t border-line pt-2.5 text-xs" role="group" aria-label="Add a missed rally">
        <span className="mr-auto text-dim">Missed one?</span>
        <button className="button px-2.5" aria-pressed={starts !== null} aria-label="Missed rally starts here" title="Go to where the missed rally starts, then press this" onClick={() => setStarts(now)}>Starts here</button>
        <button
          className="button px-2.5"
          aria-label="Missed rally ends here"
          title="Then go to where it ends, and press this"
          disabled={starts === null || now <= starts || starts < around(now)[0]}
          onClick={() => {
            edit({ kind: "span", from_ms: Math.round(starts!), to_ms: Math.round(now) });
            setStarts(null);
          }}
        >
          Ends here
        </button>
      </div>
    </div>
  );
}

const ESTIMATE =
  "Estimated from one camera. The truth should fall inside the range nine times in ten; that has been tested on simulated flights only.";

/** The figures that matter for each kind of touch, as ranges. */
function measures(action: Action, f: Flight) {
  const span = (r: Range) => distances(r.low, r.high);
  const speed = `≈ ${paces(f.speed_mps.low, f.speed_mps.high)}`;
  if (action === "serve") return `${speed}${f.net_m ? ` · over the net at ${span(f.net_m)}` : ""}`;
  if (action === "attack") return `${speed} · contact ${span(f.contact_m)}`;
  if (action === "block") return `contact ≈ ${span(f.contact_m)}`;
  return `rose to ≈ ${span(f.top_m)}`;
}

type DetailsProps = {
  r: Rally;
  people: Person[];
  now: number;
  show: (ms: number) => void;
  edit: (c: Edit) => void;
  /** Start and end of the video it is in, in ms, and whether it is the first or last rally there. */
  video: [number, number];
  /** Whether the match is in more videos than this one. */
  several: boolean;
  first: boolean;
  last: boolean;
};

function Details({ r, people, now, show, edit, video: [begin, end], several, first, last }: DetailsProps) {
  const team = useTeam();
  const { ignored } = useIgnored();
  const players = people.filter((p) => p.player && !ignored(p.team));
  const who = (n: number) => people.find((p) => p.id === n);
  /** What someone not in the list is called: their team, if it is ignored. */
  const other = (n: number) => {
    const p = who(n);
    return !p ? `#${n}` : ignored(p.team) ? team(p.team) : label(p);
  };
  const names = (n: number) => (
    <>
      <option value={0}>Unknown</option>
      {players.map((p) => <option key={p.id} value={p.id}>{label(p)}</option>)}
      {n !== 0 && !players.some((p) => p.id === n) && <option value={n}>{other(n)}</option>}
    </>
  );
  const change = (at_ms: number, c: { person?: number; action?: Action; gone?: boolean }) =>
    edit({ kind: "touch", at_ms, person: c.person ?? null, action: c.action ?? null, gone: c.gone ?? null, spot: null });
  const inside = now >= r.from_ms && now < r.to_ms;
  return (
    <div className="space-y-2.5 px-2 pb-2.5 pt-1.5">
      <div className="grid grid-cols-2 gap-2 text-xs text-dim [&_label]:flex [&_label]:flex-col [&_label]:gap-1">
        <label>Served <select className="picker" value={r.served} onChange={(e) => edit(rallyEdit(r, { served: Number(e.target.value) }))}>
          {r.served === 0 && <option value={0}>?</option>}<option value={1}>{team(1)}</option><option value={2}>{team(2)}</option>
        </select></label>
        <label>Won <select className="picker" value={r.won} onChange={(e) => edit(rallyEdit(r, { won: Number(e.target.value) }))}>
          {r.won === 0 && <option value={0}>?</option>}<option value={1}>{team(1)}</option><option value={2}>{team(2)}</option>
        </select></label>
        <label className="col-span-2">Why <select className="picker" value={r.why} onChange={(e) => edit(rallyEdit(r, { why: e.target.value as Why }))}>
          {WHYS.map(([why, text]) => <option key={why} value={why}>{text}</option>)}
        </select></label>
        <div className="col-span-2 flex flex-wrap gap-x-4 gap-y-1">
          <button className="link" onClick={() => edit(rallyEdit(r, { void: !r.void }))}>{r.void ? "It is a rally" : "Not a rally"}</button>
          {!r.void && !first && (
            <button className="link" title={several ? "What comes before this rally in this video isn't counted" : "Everything before this rally is warm-up, and isn't counted"}
              onClick={() => edit({ kind: "period", from_ms: begin, to_ms: r.from_ms, counts: false })}>{several ? "Play starts here in this video" : "Match starts here"}</button>
          )}
          {!r.void && !last && (
            <button className="link" title={several ? "What comes after this rally in this video isn't counted" : "Nothing after this rally is part of the match, and isn't counted"}
              onClick={() => edit({ kind: "period", from_ms: r.to_ms, to_ms: Math.round(end), counts: false })}>{several ? "Play ends here in this video" : "Match ends here"}</button>
          )}
        </div>
      </div>
      <ul className="space-y-1" aria-label="Touches">
        {r.touches.map((t) => (
          <li key={t.t_ms} className="text-xs">
            <div className="flex items-center gap-1">
            <button className="link w-10 text-left" onClick={() => show(t.t_ms)} aria-label={`Show the touch at ${clock(t.t_ms / 1000, true)}`}>
              +{((t.t_ms - r.from_ms) / 1000).toFixed(1)}
            </button>
            <select className="picker min-w-0 flex-1" aria-label="Action" value={t.action} onChange={(e) => change(t.t_ms, { action: e.target.value as Action })}>
              {ACTIONS.map(([a, text]) => <option key={a} value={a}>{text}</option>)}
            </select>
            <select className="picker min-w-0 flex-1" aria-label="Player" value={t.person} onChange={(e) => change(t.t_ms, { person: Number(e.target.value) })}>
              {names(t.person)}
            </select>
            {t.sure < 0.5 && <span className="text-warn" title="The app is unsure about this touch">?</span>}
            <button className="tool small" onClick={() => change(t.t_ms, { gone: true })} aria-label="Remove this touch" title="Remove"><Icon name="close" size={13} /></button>
            </div>
            {t.flight && (
              <p className="pl-11 text-dim" title={ESTIMATE} data-testid="estimate">
                {measures(t.action, t.flight)}
              </p>
            )}
          </li>
        ))}
        {r.touches.length === 0 && <li className="text-xs text-dim">No touches found: the ball wasn't followed well enough.</li>}
      </ul>
      <button
        className="button text-xs"
        disabled={!inside}
        title={inside ? "" : "Pause inside this rally first"}
        onClick={() => edit({ kind: "new_touch", t_ms: Math.round(now), person: 0, action: "dig", spot: null })}
      >
        Add a touch at the current moment
      </button>
    </div>
  );
}

/** The rallies along the length of the video: a lane for each team's points. */
export function Timeline({ rallies, periods, begins, duration_ms, show }: { rallies: Rally[]; periods: Period[]; /** Where each video starts. */ begins: number[]; duration_ms: number; show: (ms: number) => void }) {
  const team = useTeam();
  return (
    <div className="lanes" aria-label="Rally timeline" role="group">
      {periods.map((p) => (
        <div key={`${p.kind}${p.from_ms}`} className="lane-period" title={`${PERIODS[p.kind]}, ${clock(p.from_ms / 1000)} to ${clock(p.to_ms / 1000)}: not counted`}
          style={{ left: `${(p.from_ms / duration_ms) * 100}%`, width: `${((p.to_ms - p.from_ms) / duration_ms) * 100}%` }}>
          <span>{PERIODS[p.kind]}</span>
        </div>
      ))}
      {rallies.map((r, i) => (
        <button
          key={r.from_ms}
          className={`lane-rally ${r.void ? "bg-dim/40" : r.won === 1 ? "bg-team1" : r.won === 2 ? "bg-team2" : "bg-dim"} ${doubtful(r) ? "outline outline-1 outline-warn" : ""}`}
          style={{
            left: `${(r.from_ms / duration_ms) * 100}%`,
            width: `${((r.to_ms - r.from_ms) / duration_ms) * 100}%`,
            top: r.won === 2 ? "calc(50% + 1px)" : 0,
            height: r.won === 0 || r.void ? "100%" : "calc(50% - 1px)",
          }}
          onClick={() => show(before(begins, r.from_ms, 1000))}
          title={`Rally ${i + 1}, ${clock(r.from_ms / 1000)}: ${r.void ? "not a rally" : `${team(r.won)} won`}`}
          aria-label={`Rally ${i + 1} at ${clock(r.from_ms / 1000)}`}
          tabIndex={-1}
        />
      ))}
    </div>
  );
}

/** Who won each set and by how much, over its rallies on the timeline and in the winner's colour. */
export function Sets({ rallies, begins, duration_ms, show }: { rallies: Rally[]; /** Where each video starts. */ begins: number[]; duration_ms: number; show: (ms: number) => void }) {
  const team = useTeam();
  const sets = useMemo(() => setsOf(rallies), [rallies]);
  return (
    <div className="sets" aria-label="Who won each set" role="group">
      {sets.map((s) => {
        const points = [Math.max(...s.score), Math.min(...s.score)].join("–");
        const outcome = `${s.sure ? "" : "probably "}${s.over ? "won" : "ahead"}`;
        const says = s.winner ? `${team(s.winner)} ${outcome} ${points}` : s.score[0] ? `level ${points}` : "no points known";
        return (
          <button key={s.set} className="set" data-winner={s.winner} data-over={s.over} tabIndex={-1}
            style={{ left: `${(s.from_ms / duration_ms) * 100}%`, width: `${((s.to_ms - s.from_ms) / duration_ms) * 100}%` }}
            title={`Set ${s.set}: ${says}${s.over ? "" : " when the recording ended"}`} aria-label={`Set ${s.set}: ${says}`} onClick={() => show(before(begins, s.from_ms, 1000))}>
            <span className="set-number">Set {s.set}</span>
            {s.winner ? <><span className="set-team"><Mark team={s.winner} />{team(s.winner)}</span><span className="set-outcome">{outcome}</span></> : <span className="set-team">{s.score[0] ? "Level" : "No points known"}</span>}
            {(s.winner > 0 || s.score[0] > 0) && <span className="set-score">{points}</span>}
          </button>
        );
      })}
    </div>
  );
}

/** The score as it stood at `ms`, and who was serving. `starts` is the set and score the video began with, if it goes on from another. */
export function scoreAt(rallies: Rally[], ms: number, starts: [number, number[]] = [1, [0, 0]]) {
  const live = rallies.filter((r) => !r.void);
  let i = -1;
  while (i + 1 < live.length && live[i + 1].from_ms <= ms) i++;
  const opening = (set: number) => (set === starts[0] ? starts[1] : [0, 0]);
  if (i < 0) {
    const set = live[0]?.set ?? starts[0];
    return { set, score: opening(set), serving: live[0]?.served ?? 0 };
  }
  const r = live[i];
  if (ms >= r.to_ms) return { set: r.set, score: r.score, serving: r.won };
  const had = i === 0 ? opening(r.set) : live[i - 1].set === r.set ? live[i - 1].score : [0, 0];
  return { set: r.set, score: had, serving: r.served };
}
