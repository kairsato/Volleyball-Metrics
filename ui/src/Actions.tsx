import { useEffect, useMemo, useRef, useState } from "react";
import { ACTIONS, type ActionFilter, filtering, type Moment, moments, NO_FILTER, passes, within } from "./actionFilter";
import { ACTION_AFTER_MS } from "./auto";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Shot } from "./bindings/Shot";
import { AutoPlay } from "./controls";
import { clock } from "./format";
import { before } from "./group";
import { Icon } from "./icons";
import { label } from "./overlay";
import { actionShot } from "./shots";
import { TEAM_COLOURS, useIgnored, useTeamName, useTeamSide } from "./teams";
import { pace } from "./units";

type Props = {
  video: number;
  rallies: Rally[];
  people: Person[];
  /** Where each video of the match starts, in ms. */
  begins: number[];
  /** Where the video is, in ms. */
  now: number;
  filter: ActionFilter;
  setFilter: (f: ActionFilter) => void;
  /** Whether they play one after another. */
  auto: boolean;
  setAuto: (on: boolean) => void;
  /** Seeks, and plays from there up to `until` if they play by themselves. */
  show: (ms: number, until: number) => void;
  /** Asks which playlist to put moments in, beside the button pressed. */
  add: (what: string, shots: Shot[], from: Element) => void;
};

/** A mark in the team's colour and shape, as on the video. */
function Mark({ team }: { team: number }) {
  if (team === 0) return <span className="mr-1 inline-block size-2 align-middle" aria-hidden="true" />;
  return <span className={`mr-1 inline-block size-2 align-middle ${team === 2 ? "" : "rounded-full"}`} style={{ background: TEAM_COLOURS[team - 1] }} aria-hidden="true" />;
}

/**
 * Every serve, set, attack and so on in the match, in order, with the one just
 * played marked as the video goes. The filter also chooses which labels the
 * video shows.
 */
export function Actions({ video, rallies, people, begins, now, filter: asked, setFilter, auto, setAuto, show, add }: Props) {
  const name = useTeamName();
  const side = useTeamSide();
  const { ignored, only } = useIgnored();
  const filter = useMemo(() => within(asked, only, people), [asked, only, people]);
  /** Whether anything is left out that could be shown. */
  const filtered = filtering(only ? { ...filter, team: 0 } : filter);
  const all = useMemo(() => moments(rallies, people, only), [rallies, people, only]);
  const shown = useMemo(() => all.filter((m) => passes(m, filter)), [all, filter]);
  const players = people.filter((p) => p.player && !ignored(p.team) && (filter.team === 0 || p.team === filter.team));
  const who = (id: number) => people.find((p) => p.id === id);

  /** The last one at or before the moment on screen. */
  let current = -1;
  while (current + 1 < shown.length && shown[current + 1].touch.t_ms <= now + 50) current++;

  const [follow, setFollow] = useState(true);
  const list = useRef<HTMLOListElement>(null);
  useEffect(() => {
    if (follow) list.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "center" });
  }, [current, follow, shown.length]);

  /** Where one is shown from: far enough before it to see it coming. */
  const start = (m: Moment) => before(begins, m.touch.t_ms, 800);
  const go = (m: Moment) => show(start(m), m.touch.t_ms + ACTION_AFTER_MS);
  // The first that isn't already on its way.
  const next = shown.find((m) => start(m) > now + 50);
  const last = [...shown].reverse().find((m) => m.touch.t_ms < now - 50);
  const toggle = (a: (typeof ACTIONS)[number][0]) =>
    setFilter({ ...filter, actions: filter.actions.includes(a) ? filter.actions.filter((x) => x !== a) : [...filter.actions, a] });

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <div className="flex flex-wrap gap-1.5" role="group" aria-label="Which actions">
        {ACTIONS.map(([a, text]) => (
          <button key={a} className="filter" aria-pressed={filter.actions.includes(a)} onClick={() => toggle(a)}>{text}</button>
        ))}
      </div>
      <div className="flex items-center gap-2" role="group" aria-label="Which team and player">
        {!ignored(1) && !ignored(2) && <select
          className="picker min-w-0 flex-1"
          aria-label="Team"
          value={filter.team}
          onChange={(e) => {
            const team = Number(e.target.value);
            // A player of the other team no longer fits.
            const keep = filter.person !== 0 && (team === 0 || who(filter.person)?.team === team);
            setFilter({ ...filter, team, person: keep ? filter.person : 0 });
          }}
        >
          <option value={0}>Both teams</option>
          <option value={1}>{name(1)}{side(1) ? ` (${side(1)})` : ""}</option>
          <option value={2}>{name(2)}{side(2) ? ` (${side(2)})` : ""}</option>
        </select>}
        <select className="picker min-w-0 flex-1" aria-label="Player" value={filter.person} onChange={(e) => setFilter({ ...filter, person: Number(e.target.value) })}>
          <option value={0}>{only ? name(only) : "Anyone"}</option>
          {players.map((p) => <option key={p.id} value={p.id}>{label(p)}</option>)}
        </select>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-y-1 text-xs text-dim">
        <span role="status" className="whitespace-nowrap">{filtered ? `${shown.length} of ${all.length} actions` : `${all.length} actions`}</span>
        <span className="ml-auto flex flex-wrap items-center justify-end gap-x-2">
          <button className="tool small" disabled={!shown.length} title="Add every action listed to a playlist"
            onClick={(e) => add(shown.length === 1 ? "1 action" : `${shown.length} actions`, shown.map((m) => actionShot(video, m, people, name)), e.currentTarget)}>
            <Icon name="playlist" size={14} />Add all
          </button>
          {filtered && <button className="link" onClick={() => setFilter(NO_FILTER)}>Clear</button>}
          <label className="flex items-center gap-1"><input type="checkbox" checked={follow} onChange={(e) => setFollow(e.target.checked)} />Follow</label>
          <AutoPlay on={auto} set={setAuto} />
        </span>
      </div>
      <div className="flex gap-2 text-xs">
        <button className="button flex-1" disabled={!last} onClick={() => last && go(last)}><Icon name="back" size={13} />Previous</button>
        <button className="button flex-1" disabled={!next} onClick={() => next && go(next)}>Next<span className="rotate-180"><Icon name="back" size={13} /></span></button>
      </div>

      <ol ref={list} className="rows" aria-label="Actions">
        {shown.map((m, i) => {
          const t = m.touch;
          const p = who(t.person);
          const speed = t.flight && (t.action === "serve" || t.action === "attack") ? ` ≈ ${pace(t.flight.speed_mps.mid)}` : "";
          const text = ACTIONS.find(([a]) => a === t.action)?.[1] ?? t.action;
          return (
            <li key={t.t_ms} data-action={t.action} className={`row flex items-center ${t.t_ms > now + 50 ? "opacity-55" : ""}`} aria-current={i === current}>
              <button
                className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 py-1.5 pr-1 text-left"
                onClick={() => go(m)}
                aria-label={`${text} at ${clock(t.t_ms / 1000, true)}`}
              >
                <span className="w-11 shrink-0 pl-2 text-xs text-dim">{clock(t.t_ms / 1000)}</span>
                <span className="w-[4.5rem] shrink-0 font-medium">{text}</span>
                <span className="min-w-0 flex-1 truncate">
                  <Mark team={m.team} />{p && !ignored(p.team) ? label(p) : m.team ? name(m.team) : "unknown"}
                  {speed && <span className="text-xs text-dim">{speed}</span>}
                </span>
                {t.sure < 0.5 && <span className="text-warn" title="The app is unsure about this touch">?</span>}
              </button>
              <button className="row-add" aria-label={`Add ${text.toLowerCase()} at ${clock(t.t_ms / 1000, true)} to a playlist`} title="Add to a playlist"
                onClick={(e) => add(`this ${text.toLowerCase()}`, [actionShot(video, m, people, name)], e.currentTarget)}>
                <Icon name="plus" size={14} />
              </button>
            </li>
          );
        })}
        {shown.length === 0 && <li className="p-2 text-xs text-dim">{all.length === 0 ? "No touches were found in this match." : "Nothing matches. Clear the filter to see every action."}</li>}
      </ol>
    </div>
  );
}
