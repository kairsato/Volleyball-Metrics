import { useEffect, useRef, useState } from "react";
import type { Action } from "./bindings/Action";
import type { Edit } from "./bindings/Edit";
import type { Flight } from "./bindings/Flight";
import type { Range } from "./bindings/Range";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Why } from "./bindings/Why";
import { clock } from "./format";
import { label } from "./overlay";
import { TEAM_COLOURS, useTeamName, useTeamSide } from "./teams";
import { WHYS, whyText } from "./why";

export const ACTIONS: [Action, string][] = [
  ["serve", "Serve"],
  ["reception", "Reception"],
  ["set", "Set"],
  ["attack", "Attack"],
  ["block", "Block"],
  ["dig", "Dig"],
  ["free_ball", "Free ball"],
];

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
function Mark({ team }: { team: number }) {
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

type Props = {
  rallies: Rally[];
  people: Person[];
  /** Where the video is, in ms. */
  now: number;
  undoable: number;
  /** Seeks, and if `until` is given plays up to it. */
  show: (ms: number, until?: number) => void;
  edit: (change: Edit) => void;
  undo: () => void;
};

export function Rallies({ rallies, people, now, undoable, show, edit, undo }: Props) {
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
  /** Lists only the rallies with such a touch: by action, by player, or both. */
  const [wanted, setWanted] = useState<{ action: string; person: number }>({ action: "", person: 0 });
  const matches = (r: Rally) =>
    (!wanted.action && !wanted.person) ||
    r.touches.some((t) => (!wanted.action || t.action === wanted.action) && (!wanted.person || t.person === wanted.person));
  const found = rallies.filter(matches).length;
  const list = useRef<HTMLOListElement>(null);
  const current = rallies.findIndex((r) => r.from_ms === reviewing);
  const left = rallies.filter(doubtful).length;
  const playing = rallies.findIndex((r) => now >= r.from_ms - 500 && now <= r.to_ms + 500);

  const unexplained = rallies.filter(unsure).length;

  const look = (i: number, why = asking) => {
    const r = rallies[i];
    if (!r) return setReviewing(null);
    setReviewing(r.from_ms);
    // The reason is in the last few seconds.
    if (why) return show(Math.max(0, r.to_ms - 5000), r.to_ms + 3000);
    // The next serve shows who won, so it plays on into it.
    const next = rallies[i + 1];
    const until = next ? Math.min(next.from_ms + 3000, r.to_ms + 15000) : r.to_ms + 4000;
    show(Math.max(0, r.from_ms - 1000), until);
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
      if (e.ctrlKey || e.metaKey || e.altKey || on.tagName === "SELECT" || on.tagName === "INPUT") return;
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

  const r = rallies[current];
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      {r && asking ? (
        <section className="rounded border border-accent bg-panel p-2" aria-label="Why the point was won">
          <h2 className="text-sm font-semibold">Rally {current + 1} · {clock(r.from_ms / 1000)} <span className="font-normal text-dim">({unexplained} unsure)</span></h2>
          <p className="mt-1 text-sm">{r.won === 0 ? "Who won isn't known yet." : <><Mark team={r.won} /><strong>{where(r.won)}</strong> won the point. Why?</>}</p>
          <div className="mt-2 grid grid-cols-2 gap-1 text-xs" role="group" aria-label="Reasons">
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
        <section className="rounded border border-accent bg-panel p-2" aria-label="Review">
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
        <div className="flex flex-wrap gap-1">
          <button className="button primary flex-1 text-sm" disabled={left === 0} onClick={() => start(false)}>
            {left === 0 ? "Nothing left to check" : `Check ${left} doubtful ${left === 1 ? "rally" : "rallies"}`}
          </button>
          <button className="button text-sm" disabled={unexplained === 0} onClick={() => start(true)} title="Go through why each point was won">
            Check why ({unexplained})
          </button>
        </div>
      )}
      <div className="flex items-center justify-between text-xs text-dim">
        <span>{rallies.filter((x) => !x.void).length} rallies</span>
        <button className="underline disabled:opacity-40" disabled={undoable === 0} onClick={undo}>Undo <kbd>U</kbd></button>
      </div>

      <div className="flex items-center gap-1 text-xs" role="group" aria-label="Filter the rallies">
        <select className="button min-w-0 flex-1 px-1" aria-label="With the action" value={wanted.action} onChange={(e) => setWanted((w) => ({ ...w, action: e.target.value }))}>
          <option value="">any action</option>
          {ACTIONS.map(([a, text]) => <option key={a} value={a}>{text}</option>)}
        </select>
        <select className="button min-w-0 flex-1 px-1" aria-label="By the player" value={wanted.person} onChange={(e) => setWanted((w) => ({ ...w, person: Number(e.target.value) }))}>
          <option value={0}>by anyone</option>
          {people.filter((p) => p.player).map((p) => <option key={p.id} value={p.id}>{label(p)}</option>)}
        </select>
        {(wanted.action || wanted.person !== 0) && <span className="text-dim" role="status">{found}</span>}
      </div>

      <ol ref={list} className="min-h-0 flex-1 overflow-y-auto" aria-label="Rallies">
        {rallies.map((x, i) => !matches(x) ? null : (
          <li key={x.from_ms} data-rally={i + 1} className={`border-b border-line text-sm ${x.void ? "opacity-50" : ""}`} aria-current={i === playing || x.from_ms === reviewing}>
            <div className={`flex items-center gap-2 px-1 py-1 ${i === playing ? "bg-panel" : ""}`}>
              <button className="w-12 text-left underline" onClick={() => show(Math.max(0, x.from_ms - 1000), x.to_ms + 2000)} aria-label={`Play rally ${i + 1}`}>
                {clock(x.from_ms / 1000)}
              </button>
              <button className="flex-1 text-left" onClick={() => setOpen(open === x.from_ms ? null : x.from_ms)} aria-expanded={open === x.from_ms}>
                {x.void ? "Not a rally" : x.won === 0 ? "Winner unknown" : <><Mark team={x.won} />{team(x.won)} won</>}
                {doubtful(x) && <span className="ml-1 text-warn" title="Worth checking">?</span>}
                {!x.void && x.won !== 0 && x.why !== "unclear" && (
                  <span className="block text-xs text-dim">{whyText(x.why)}{x.why_sure ? "" : " (guess)"}</span>
                )}
              </button>
              <span className="text-dim">S{x.set}</span>
              <span className="w-12 text-right">{x.score[0]}–{x.score[1]}</span>
            </div>
            {open === x.from_ms && <Details r={x} people={people} now={now} show={show} edit={edit} />}
          </li>
        ))}
      </ol>

      <div className="flex flex-wrap gap-1 text-xs">
        <button className="button flex-1" onClick={() => setStarts(now)}>Missed rally starts here</button>
        <button
          className="button flex-1"
          disabled={starts === null || now <= starts}
          onClick={() => {
            edit({ kind: "span", from_ms: Math.round(starts!), to_ms: Math.round(now) });
            setStarts(null);
          }}
        >
          …ends here
        </button>
      </div>
    </div>
  );
}

const ESTIMATE =
  "Estimated from one camera. The truth should fall inside the range nine times in ten; that has been tested on simulated flights only.";

/** The figures that matter for each kind of touch, as ranges. */
function measures(action: Action, f: Flight) {
  const span = (r: Range, d: number) => `${r.low.toFixed(d)}–${r.high.toFixed(d)}`;
  const speed = `≈ ${span({ low: f.speed_mps.low * 3.6, mid: 0, high: f.speed_mps.high * 3.6 }, 0)} km/h`;
  if (action === "serve") return `${speed}${f.net_m ? ` · over the net at ${span(f.net_m, 1)} m` : ""}`;
  if (action === "attack") return `${speed} · contact ${span(f.contact_m, 1)} m`;
  if (action === "block") return `contact ≈ ${span(f.contact_m, 1)} m`;
  return `rose to ≈ ${span(f.top_m, 1)} m`;
}

function Details({ r, people, now, show, edit }: { r: Rally; people: Person[]; now: number; show: (ms: number) => void; edit: (c: Edit) => void }) {
  const team = useTeam();
  const players = people.filter((p) => p.player);
  const who = (n: number) => people.find((p) => p.id === n);
  const names = (n: number) => (
    <>
      <option value={0}>Unknown</option>
      {players.map((p) => <option key={p.id} value={p.id}>{label(p)}</option>)}
      {n !== 0 && !players.some((p) => p.id === n) && <option value={n}>{who(n) ? label(who(n)!) : `#${n}`}</option>}
    </>
  );
  const change = (at_ms: number, c: { person?: number; action?: Action; gone?: boolean }) =>
    edit({ kind: "touch", at_ms, person: c.person ?? null, action: c.action ?? null, gone: c.gone ?? null, spot: null });
  const inside = now >= r.from_ms && now < r.to_ms;
  return (
    <div className="space-y-2 bg-panel px-2 py-2">
      <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
        <label>Served <select className="button" value={r.served} onChange={(e) => edit(rallyEdit(r, { served: Number(e.target.value) }))}>
          {r.served === 0 && <option value={0}>?</option>}<option value={1}>{team(1)}</option><option value={2}>{team(2)}</option>
        </select></label>
        <label>Won <select className="button" value={r.won} onChange={(e) => edit(rallyEdit(r, { won: Number(e.target.value) }))}>
          {r.won === 0 && <option value={0}>?</option>}<option value={1}>{team(1)}</option><option value={2}>{team(2)}</option>
        </select></label>
        <label>Why <select className="button" value={r.why} onChange={(e) => edit(rallyEdit(r, { why: e.target.value as Why }))}>
          {WHYS.map(([why, text]) => <option key={why} value={why}>{text}</option>)}
        </select></label>
        <button className="underline" onClick={() => edit(rallyEdit(r, { void: !r.void }))}>{r.void ? "It is a rally" : "Not a rally"}</button>
      </div>
      <ul className="space-y-1" aria-label="Touches">
        {r.touches.map((t) => (
          <li key={t.t_ms} className="text-xs">
            <div className="flex items-center gap-1">
            <button className="w-10 text-left underline" onClick={() => show(t.t_ms)} aria-label={`Show the touch at ${clock(t.t_ms / 1000, true)}`}>
              +{((t.t_ms - r.from_ms) / 1000).toFixed(1)}
            </button>
            <select className="button min-w-0 flex-1 px-1" aria-label="Action" value={t.action} onChange={(e) => change(t.t_ms, { action: e.target.value as Action })}>
              {ACTIONS.map(([a, text]) => <option key={a} value={a}>{text}</option>)}
            </select>
            <select className="button min-w-0 flex-1 px-1" aria-label="Player" value={t.person} onChange={(e) => change(t.t_ms, { person: Number(e.target.value) })}>
              {names(t.person)}
            </select>
            {t.sure < 0.5 && <span className="text-warn" title="The app is unsure about this touch">?</span>}
            <button className="px-1" onClick={() => change(t.t_ms, { gone: true })} aria-label="Remove this touch" title="Remove">×</button>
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
export function Timeline({ rallies, duration_ms, show }: { rallies: Rally[]; duration_ms: number; show: (ms: number) => void }) {
  const team = useTeam();
  return (
    <div className="relative h-5 w-full rounded bg-panel" aria-label="Rally timeline" role="group">
      {rallies.map((r, i) => (
        <button
          key={r.from_ms}
          className={`absolute min-w-[3px] rounded-sm ${r.void ? "bg-dim/40" : r.won === 1 ? "bg-team1" : r.won === 2 ? "bg-team2" : "bg-dim"} ${doubtful(r) ? "outline outline-1 outline-warn" : ""}`}
          style={{
            left: `${(r.from_ms / duration_ms) * 100}%`,
            width: `${((r.to_ms - r.from_ms) / duration_ms) * 100}%`,
            top: r.won === 2 ? "50%" : 0,
            height: r.won === 0 || r.void ? "100%" : "50%",
          }}
          onClick={() => show(Math.max(0, r.from_ms - 1000))}
          title={`Rally ${i + 1}, ${clock(r.from_ms / 1000)}: ${r.void ? "not a rally" : `${team(r.won)} won`}`}
          aria-label={`Rally ${i + 1} at ${clock(r.from_ms / 1000)}`}
          tabIndex={-1}
        />
      ))}
    </div>
  );
}

/** The score as it stood at `ms`, and who was serving. */
export function scoreAt(rallies: Rally[], ms: number) {
  const live = rallies.filter((r) => !r.void);
  let i = -1;
  while (i + 1 < live.length && live[i + 1].from_ms <= ms) i++;
  if (i < 0) return { set: live[0]?.set ?? 1, score: [0, 0], serving: live[0]?.served ?? 0 };
  const r = live[i];
  if (ms >= r.to_ms) return { set: r.set, score: r.score, serving: r.won };
  const before = i > 0 && live[i - 1].set === r.set ? live[i - 1].score : [0, 0];
  return { set: r.set, score: before, serving: r.served };
}
