import { useEffect, useMemo, useRef, useState } from "react";
import { type ActionFilter, filtering, moments, NO_FILTER, passes } from "./actionFilter";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import { clock } from "./format";
import { label } from "./overlay";
import { ACTIONS } from "./Rallies";
import { TEAM_COLOURS, useTeamName, useTeamSide } from "./teams";

type Props = {
  rallies: Rally[];
  people: Person[];
  /** Where the video is, in ms. */
  now: number;
  filter: ActionFilter;
  setFilter: (f: ActionFilter) => void;
  /** Seeks. */
  show: (ms: number) => void;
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
export function Actions({ rallies, people, now, filter, setFilter, show }: Props) {
  const name = useTeamName();
  const side = useTeamSide();
  const all = useMemo(() => moments(rallies, people), [rallies, people]);
  const shown = useMemo(() => all.filter((m) => passes(m, filter)), [all, filter]);
  const players = people.filter((p) => p.player && (filter.team === 0 || p.team === filter.team));
  const who = (id: number) => people.find((p) => p.id === id);

  /** The last one at or before the moment on screen. */
  let current = -1;
  while (current + 1 < shown.length && shown[current + 1].touch.t_ms <= now + 50) current++;

  const [follow, setFollow] = useState(true);
  const list = useRef<HTMLOListElement>(null);
  useEffect(() => {
    if (follow) list.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "center" });
  }, [current, follow, shown.length]);

  const next = shown.find((m) => m.touch.t_ms > now + 50);
  const before = [...shown].reverse().find((m) => m.touch.t_ms < now - 50);
  const toggle = (a: (typeof ACTIONS)[number][0]) =>
    setFilter({ ...filter, actions: filter.actions.includes(a) ? filter.actions.filter((x) => x !== a) : [...filter.actions, a] });

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <div className="flex flex-wrap gap-1 text-xs" role="group" aria-label="Which actions">
        {ACTIONS.map(([a, text]) => (
          <button key={a} className="button px-2 py-0.5" aria-pressed={filter.actions.includes(a)} onClick={() => toggle(a)}>{text}</button>
        ))}
      </div>
      <div className="flex items-center gap-1 text-xs" role="group" aria-label="Which team and player">
        <select
          className="button min-w-0 flex-1 px-1"
          aria-label="Team"
          value={filter.team}
          onChange={(e) => {
            const team = Number(e.target.value);
            // A player of the other team no longer fits.
            const keep = filter.person !== 0 && (team === 0 || who(filter.person)?.team === team);
            setFilter({ ...filter, team, person: keep ? filter.person : 0 });
          }}
        >
          <option value={0}>both teams</option>
          <option value={1}>{name(1)}{side(1) ? ` (${side(1)})` : ""}</option>
          <option value={2}>{name(2)}{side(2) ? ` (${side(2)})` : ""}</option>
        </select>
        <select className="button min-w-0 flex-1 px-1" aria-label="Player" value={filter.person} onChange={(e) => setFilter({ ...filter, person: Number(e.target.value) })}>
          <option value={0}>anyone</option>
          {players.map((p) => <option key={p.id} value={p.id}>{label(p)}</option>)}
        </select>
      </div>
      <div className="flex items-center justify-between text-xs text-dim">
        <span role="status">{filtering(filter) ? `${shown.length} of ${all.length} actions` : `${all.length} actions`}</span>
        <span className="flex items-center gap-2">
          {filtering(filter) && <button className="underline" onClick={() => setFilter(NO_FILTER)}>Clear</button>}
          <label className="flex items-center gap-1"><input type="checkbox" checked={follow} onChange={(e) => setFollow(e.target.checked)} />follow</label>
        </span>
      </div>
      <div className="flex gap-1 text-xs">
        <button className="button flex-1" disabled={!before} onClick={() => before && show(Math.max(0, before.touch.t_ms - 800))}>◀ Previous</button>
        <button className="button flex-1" disabled={!next} onClick={() => next && show(Math.max(0, next.touch.t_ms - 800))}>Next ▶</button>
      </div>

      <ol ref={list} className="min-h-0 flex-1 overflow-y-auto" aria-label="Actions">
        {shown.map((m, i) => {
          const t = m.touch;
          const p = who(t.person);
          const speed = t.flight && (t.action === "serve" || t.action === "attack") ? ` ≈ ${Math.round(t.flight.speed_mps.mid * 3.6)} km/h` : "";
          const text = ACTIONS.find(([a]) => a === t.action)?.[1] ?? t.action;
          return (
            <li key={t.t_ms} data-action={t.action} className={`border-b border-line text-sm ${t.t_ms > now + 50 ? "opacity-50" : ""}`} aria-current={i === current}>
              <button
                className={`flex w-full items-center gap-2 px-1 py-1 text-left ${i === current ? "bg-panel" : ""}`}
                onClick={() => show(Math.max(0, t.t_ms - 800))}
                aria-label={`${text} at ${clock(t.t_ms / 1000, true)}`}
              >
                <span className="w-14 shrink-0 text-xs underline">{clock(t.t_ms / 1000)}</span>
                <span className="w-16 shrink-0 font-semibold">{text}</span>
                <span className="min-w-0 flex-1 truncate">
                  <Mark team={m.team} />{p ? label(p) : m.team ? name(m.team) : "unknown"}
                  {speed && <span className="text-xs text-dim">{speed}</span>}
                </span>
                {t.sure < 0.5 && <span className="text-warn" title="The app is unsure about this touch">?</span>}
              </button>
            </li>
          );
        })}
        {shown.length === 0 && <li className="p-2 text-xs text-dim">{all.length === 0 ? "No touches were found in this match." : "Nothing matches. Clear the filter to see every action."}</li>}
      </ol>
    </div>
  );
}
