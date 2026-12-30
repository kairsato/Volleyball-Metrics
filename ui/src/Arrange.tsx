/** Puts several videos together as one match: their order, where a set goes on, and which team is which. */
import { type PointerEvent, useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Draft } from "./bindings/Draft";
import type { Entry } from "./bindings/Entry";
import type { Part } from "./bindings/Part";
import { clock } from "./format";
import { byTime, joins } from "./group";
import { Icon } from "./icons";
import { TEAM_COLOURS } from "./teams";
import { moment } from "./units";

type Props = {
  videos: Entry[];
  /** The videos to put together, or those of a match that already is. */
  chosen: number[];
  /** Has the list read again. */
  onSaved: () => Promise<void>;
  onClose: () => void;
};

type Way = Pick<Part, "turned" | "said">;
const pairOf = (a: number, b: number) => `${a}>${b}`;

/** A picture from a quarter of the way in, as on the video's card. */
export function Still({ id, length }: { id: number; length: number }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.playback(id).then((p) => live && setSrc(api.url(p.path)), () => {});
    return () => void (live = false);
  }, [id]);
  return src ? <video src={src} muted playsInline preload="metadata" aria-hidden="true" tabIndex={-1} onLoadedMetadata={(e) => (e.currentTarget.currentTime = length * 0.25)} /> : null;
}

export function Arrange({ videos, chosen, onSaved, onClose }: Props) {
  const entry = new Map(videos.map((e) => [e.video.id, e]));
  const group = entry.get(chosen[0])?.group?.id;
  /** The match as it is, if these are the videos of one. */
  const had = group === undefined ? [] : videos.filter((e) => e.group?.id === group).sort((a, b) => a.group!.place - b.group!.place);
  const same = had.length === chosen.length && had.every((e) => chosen.includes(e.video.id));

  const [order, setOrder] = useState(() => (same ? had.map((e) => e.video.id) : byTime(chosen.map((id) => ({ id, name: entry.get(id)?.video.name ?? "" })), []).ids));
  const [filmed, setFilmed] = useState<Map<number, number | null>>(new Map());
  /** Whether the order is still the one found here. */
  const untouched = useRef(!same);
  /** What the user says of a join, by the videos it is between. */
  const [said, setSaid] = useState<Record<string, boolean>>(() => Object.fromEntries(had.slice(1).map((e, i) => [pairOf(had[i].video.id, e.video.id), e.group!.carries_on])));
  const ways = useRef(new Map<number, Way>(had.map((e) => [e.video.id, { turned: e.group!.turned, said: e.group!.said }])));
  const [draft, setDraft] = useState<{ made: Draft; parts: Part[] } | null>(null);
  const [asked, setAsked] = useState(0);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [dragging, setDragging] = useState<number | null>(null);
  const list = useRef<HTMLOListElement>(null);
  const focus = useRef<{ id: number; by: 1 | -1 } | null>(null);

  useEffect(() => {
    let live = true;
    void api.filmed(chosen).then((at) => {
      if (!live) return;
      setFilmed(new Map(chosen.map((id, i) => [id, at[i]])));
      if (untouched.current) setOrder(byTime(chosen.map((id) => ({ id, name: entry.get(id)?.video.name ?? "" })), at).ids);
    }, () => {});
    return () => void (live = false);
  }, []);
  const timed = byTime(order.map((id) => ({ id, name: entry.get(id)?.video.name ?? "" })), order.map((id) => filmed.get(id) ?? null));

  // What it comes to is worked out again after every change, so that it can be seen before anything is saved.
  useEffect(() => {
    let live = true;
    const parts = (on: (i: number) => boolean): Part[] => order.map((video, i) => ({ video, carries_on: i > 0 && on(i), turned: false, said: false, ...ways.current.get(video) }));
    const key = (i: number) => pairOf(order[i - 1], order[i]);
    void (async () => {
      try {
        const apart = await api.draftGroup(parts(() => false));
        const likely = joins(apart.parts);
        const asked = parts((i) => said[key(i)] ?? likely[i]);
        const made = asked.some((p) => p.carries_on) ? await api.draftGroup(asked) : apart;
        if (!live) return;
        for (const p of made.parts) ways.current.set(p.video, { turned: p.turned, said: p.said });
        setDraft({ made, parts: asked.map((p, i) => ({ ...p, turned: made.parts[i].turned, said: made.parts[i].said })) });
        setError("");
      } catch (e) {
        if (live) setError(String(e));
      }
    })();
    return () => void (live = false);
  }, [order, said, asked]);

  // Heard before the screen beneath, wherever the focus is.
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("keydown", press, true);
    return () => window.removeEventListener("keydown", press, true);
  }, [onClose]);

  const move = (id: number, to: number) => setOrder((now) => {
    const rest = now.filter((x) => x !== id);
    const at = Math.max(0, Math.min(rest.length, to));
    if (now[at] === id) return now;
    untouched.current = false;
    return [...rest.slice(0, at), id, ...rest.slice(at)];
  });
  // Moving a row takes the focus off its button.
  useEffect(() => {
    const at = focus.current;
    focus.current = null;
    if (!at) return;
    const buttons = [at.by, -at.by].map((by) => list.current?.querySelector<HTMLButtonElement>(`[data-video="${at.id}"] [data-by="${by}"]`));
    buttons.find((b) => b && !b.disabled)?.focus();
  }, [order]);

  /** Drags a video among the others: it takes a place once the pointer is past the middle of what is there. */
  const drag = (e: PointerEvent<HTMLElement>, id: number) => {
    if (dragging !== id) return;
    const rows = [...list.current!.querySelectorAll<HTMLElement>("[data-video]")];
    const from = order.indexOf(id);
    let to = from;
    rows.forEach((row, i) => {
      const { top, height } = row.getBoundingClientRect();
      if (i < from && e.clientY < top + height / 2) to = Math.min(to, i);
      if (i > from && e.clientY > top + height / 2) to = Math.max(to, i);
    });
    if (to !== from) move(id, to);
  };

  const swap = (id: number) => {
    const way = ways.current.get(id);
    ways.current.set(id, { turned: !way?.turned, said: true });
    setAsked((n) => n + 1);
  };
  const act = async (work: () => Promise<unknown>) => {
    setSaving(true);
    setError("");
    try {
      await work();
      await onSaved();
      onClose();
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  };

  const made = draft?.made;
  /** What was last worked out about a video, which is kept on screen while it is done again. */
  const about = (id: number) => made?.parts.find((p) => p.video === id);
  const total = order.reduce((all, id) => all + (entry.get(id)?.video.duration_s ?? 0), 0);
  const waiting = order.filter((id) => about(id)?.ready === false).length;
  const dot = (n: number) => <span className={`size-2 flex-none ${n ? "" : "rounded-full"}`} style={{ background: TEAM_COLOURS[n] }} aria-hidden="true" />;
  const winner = made?.winner ? made.teams[made.winner - 1] : null;

  return (
    <div className="no-print fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-2 sm:p-4">
      <div role="dialog" aria-modal="true" aria-label="Videos of one match" className="flex max-h-full w-full max-w-4xl flex-col gap-3 rounded-2xl border border-line bg-panel p-4 shadow-2xl">
        <header className="flex items-start gap-3">
          <div className="mr-auto">
            <h2 className="text-lg font-semibold">{order.length} videos, one match</h2>
            <ul className="mt-1.5 flex flex-col gap-1 text-sm">
              <li className="flex items-center gap-2"><span className="text-accent"><Icon name="play" size={15} /></span><span><strong>Played as one video.</strong> <span className="text-dim">Each runs on into the next, on one timeline.</span></span></li>
              <li className="flex items-center gap-2"><span className="text-accent"><Icon name="report" size={15} /></span><span><strong>Counted as one match.</strong> <span className="text-dim">One score and one set of statistics, for the teams and players too.</span></span></li>
            </ul>
          </div>
          <button className="tool icon-only" aria-label="Close" title="Close (Esc)" onClick={onClose}><Icon name="close" /></button>
        </header>

        <div className="flex flex-wrap items-center gap-2">
          <h3 className="mr-auto text-sm font-semibold">Order of play <span className="font-normal text-dim">· drag, or use the arrows</span></h3>
          {timed.timed && (timed.ids.join() === order.join()
            ? <span className="flex items-center gap-1.5 text-xs text-dim"><span className="text-good"><Icon name="check" size={14} /></span>In the order they were filmed</span>
            : <button className="button text-xs" onClick={() => setOrder(timed.ids)}><Icon name="undo" size={14} />Order by time filmed</button>)}
        </div>

        <ol ref={list} className="arrange" aria-label="Videos in order">
          {order.map((id, i) => {
            const e = entry.get(id);
            if (!e) return null;
            const { name, duration_s } = e.video;
            const part = about(id);
            const at = filmed.get(id);
            const joined = i > 0 ? draft?.parts.find((p) => p.video === id)?.carries_on ?? false : false;
            const unsure = i > 0 && !!part?.ready && !part.sure && !part.said;
            return (
              <li key={id}>
                {i > 0 && (
                  <div className="arrange-join" role="group" aria-label={`From video ${i} to video ${i + 1}`}>
                    <span className="tabs">
                      {([[false, "New set starts"], [true, "Same set, score carries on"]] as const).map(([on, text]) => (
                        <button key={text} className="tab" aria-selected={joined === on} aria-pressed={joined === on} onClick={() => setSaid((had) => ({ ...had, [pairOf(order[i - 1], id)]: on }))}>{text}</button>
                      ))}
                    </span>
                  </div>
                )}
                <div className="arrange-row" data-video={id} data-dragging={dragging === id || undefined}>
                  <span
                    className="arrange-grip" title="Drag to change the order"
                    onPointerDown={(e) => { e.preventDefault(); e.currentTarget.setPointerCapture(e.pointerId); setDragging(id); }}
                    onPointerMove={(e) => drag(e, id)}
                    onPointerUp={() => setDragging(null)}
                    onPointerCancel={() => setDragging(null)}
                  >
                    <span className="arrange-number">{i + 1}</span>
                    <span className="arrange-still"><Still id={id} length={duration_s} /></span>
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="truncate font-medium" title={name}>{name}</p>
                    <p className="truncate text-xs text-dim">{clock(duration_s)}{at ? ` · filmed ${moment(at)}` : ""}</p>
                    {part && !part.ready && <p className="mt-1 text-xs text-dim">Not analysed yet. Its points are added when it is.</p>}
                    {part && part.sets.length > 0 && made && (
                      <p className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-sm">
                        <span className="flex min-w-0 items-center gap-1.5">{dot(0)}<span className="truncate">{made.teams[0]}</span></span>
                        <strong className="whitespace-nowrap">{part.sets.map(([, points]) => points.join("–")).join(", ")}</strong>
                        <span className="flex min-w-0 items-center gap-1.5"><span className="truncate">{made.teams[1]}</span>{dot(1)}</span>
                        {i > 0 && <button className={`button px-2 py-0.5 text-xs ${unsure ? "primary" : ""}`} title="If the points here are the wrong way round" onClick={() => swap(id)}>Swap teams</button>}
                      </p>
                    )}
                    {unsure && <p className="mt-1 text-xs text-warn">Not sure which team is which here. If these points are the wrong way round, swap the teams.</p>}
                  </div>
                  <div className="flex flex-none flex-col gap-1">
                    {([-1, 1] as const).map((by) => (
                      <button key={by} data-by={by} className="tool icon-only !h-7" disabled={by < 0 ? i === 0 : i === order.length - 1} aria-label={`Play ${name} ${by < 0 ? "earlier" : "later"}`} title={by < 0 ? "Earlier" : "Later"}
                        onClick={() => { focus.current = { id, by }; move(id, i + by); }}>
                        <span className={by < 0 ? "rotate-180" : ""}><Icon name="down" size={17} /></span>
                      </button>
                    ))}
                  </div>
                  <button className="tool icon-only !h-7" disabled={order.length < 3} aria-label={`Leave ${name} out`} title={order.length < 3 ? "A match in one video needs no group" : "Leave it out of this match"}
                    onClick={() => setOrder((now) => now.filter((x) => x !== id))}><Icon name="close" size={15} /></button>
                </div>
              </li>
            );
          })}
        </ol>

        <section className="arrange-result" aria-label="As one match" aria-live="polite">
          <div className="min-w-0">
            <h3 className="eyebrow">As one match</h3>
            <p className="text-sm">{clock(total)} · {winner ? <><strong>{winner}</strong> {made!.sure ? "won" : "probably won"}</> : made?.sets.length ? "Level" : "No points counted yet"}
              {waiting > 0 && <span className="text-dim"> · {waiting === 1 ? "1 video still to be analysed" : `${waiting} videos still to be analysed`}</span>}</p>
          </div>
          {made && made.sets.length > 0 && (
            <table className="arrange-score">
              <thead className="sr-only"><tr><th>Team</th>{made.sets.map((_, s) => <th key={s}>Set {s + 1}</th>)}</tr></thead>
              <tbody>
                {[0, 1].map((n) => (
                  <tr key={n}>
                    <th scope="row"><span className="flex items-center gap-1.5">{dot(n)}{made.teams[n]}</span></th>
                    {made.sets.map((s, i) => <td key={i} data-ahead={s[n] > s[1 - n] || undefined}>{s[n]}</td>)}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>

        {(error || made?.problem) && <p role="alert" className="text-sm text-bad">{error || made?.problem}</p>}
        <footer className="flex flex-wrap items-center gap-2">
          {same
            ? <button className="button text-bad" disabled={saving} title="Each video is a match of its own again" onClick={() => void act(() => api.ungroup(group!))}>Ungroup</button>
            : <p className="text-xs text-dim">Your video files stay as they are, and you can ungroup them at any time.</p>}
          <button className="button ml-auto" onClick={onClose}>Cancel</button>
          <button className="button primary" disabled={saving || !draft || !!made?.problem || !!error || draft.parts.map((p) => p.video).join() !== order.join()} onClick={() => void act(() => api.saveGroup(draft!.parts))}>
            <Icon name="group" size={16} />{same ? "Save" : `Make these ${order.length} videos one match`}
          </button>
        </footer>
      </div>
    </div>
  );
}
