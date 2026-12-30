import { type PointerEvent, type RefObject, useEffect, useMemo, useRef, useState } from "react";
import { type Action, api } from "./api";
import type { Entry } from "./bindings/Entry";
import type { Line } from "./bindings/Line";
import type { MatchPreview } from "./bindings/MatchPreview";
import { clock, describe, percent } from "./format";
import { Icon } from "./icons";
import { date } from "./units";

type Props = {
  entry: Entry;
  line?: Line;
  duplicate?: string;
  onOpen: () => void;
  onControl: (action: Action) => void;
  onResult: (winner: number | null) => Promise<void>;
  /** Starts picking videos to make one match with this one. */
  onGroup?: () => void;
  pick?: Picking;
};

/** The match screen fills unnamed sides with "Team 1" and "Team 2". */
export const namedTeams = ({ info, teams }: Line) =>
  [info.team1, info.team2].map((id, i) => id == null ? "" : teams[i].trim());

/** How many rallies a preview goes through, and how long it stays on each, in seconds. */
const SHOWN = 5;
const STAY = 3;
type Moment = { at: number; until: number; label: string };

/** The longest rallies in playing order, or moments spread through an unscored video. */
export function highlights(rallies: MatchPreview["rallies"], length: number): Moment[] {
  const played = rallies
    .flatMap((r, i) => r ? [{ from: r[0] / 1000, length: (r[1] - r[0]) / 1000, number: i + 1 }] : [])
    .sort((a, b) => b.length - a.length)
    .slice(0, SHOWN)
    .sort((a, b) => a.from - b.from)
    .map((r) => ({ at: r.from, until: r.from + Math.min(r.length, STAY), label: `Rally ${r.number} · ${Math.round(r.length)} s` }));
  return played.length ? played : Array.from({ length: SHOWN }, (_, i) => {
    const at = (length * (i + 0.5)) / SHOWN;
    return { at, until: at + STAY, label: "" };
  });
}

/** Won or lost by the team that is named, if just one is: as the user said, or else by the score. */
export function resultOf(line: Line | undefined, preview: MatchPreview | null, done: boolean) {
  const teams = line ? namedTeams(line) : [];
  const side = teams.filter(Boolean).length === 1 && !line?.info.practice ? (teams[0] ? 1 : 2) : null;
  // With its points first.
  const outcome = (winner?: number | null) => (winner ? (winner === side ? "Won" : "Lost") : "");
  const points = (preview?.sets ?? []).map((s) => (side === 2 ? [s[1], s[0]] : s).join("–")).join(", ");
  const counted = !points ? "" : preview?.winner ? `${preview.sure ? "" : "Probably "}${outcome(preview.winner)}`.replace(/ (.)/, (c) => c.toLowerCase()) : "Level";
  const said = line?.winner ?? null;
  const lead = said ?? preview?.winner;
  return {
    side,
    said,
    points,
    counted,
    text: !side || !done ? "" : said ? outcome(said) : counted,
    // A score that says otherwise than the user did is wrong somewhere, so it isn't shown.
    shown: !said || said === preview?.winner ? points : "",
    mark: lead ? (lead === side ? "won" : "lost") : "level",
  };
}
export type Result = ReturnType<typeof resultOf>;

/** Says who won, or leaves it to the score. */
export function ResultPicker({ team, result, done, saving, save }: { team: string; result: Result; done: boolean; saving: boolean; save: (winner: number | null) => void }) {
  const { side, said, counted, points } = result;
  if (!side) return null;
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <strong className="wrap-anywhere">{team}</strong>
        <div className="tabs text-xs text-text" role="group" aria-label="Match result">
          {([["Auto", null], ["Won", side], ["Lost", 3 - side]] as const).map(([text, value]) => (
            <button key={text} className="tab" aria-pressed={said === value} disabled={saving} onClick={() => save(value)}>{text}</button>
          ))}
        </div>
      </div>
      {done && <p className="text-xs text-white/75">{counted ? `By the score: ${counted.toLowerCase()}, ${points}.` : "Auto needs the rallies, and none have been found."}</p>}
    </div>
  );
}

/** Closes a card's panel when something else is pressed. */
export function useOutside(box: RefObject<HTMLElement | null>, open: boolean, close: () => void) {
  useEffect(() => {
    if (!open) return;
    const outside = (e: Event) => {
      if (!box.current?.contains(e.target as Node)) close();
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [open]);
}

/** Whether a card is on or near the screen: only those hold a video open. */
export function useNear(box: RefObject<HTMLElement | null>) {
  const [near, setNear] = useState(false);
  useEffect(() => {
    const seen = new IntersectionObserver(([e]) => setNear(e.isIntersecting), { rootMargin: "300px" });
    seen.observe(box.current!);
    return () => seen.disconnect();
  }, []);
  return near;
}

/** While videos are being picked for a group, the whole card is what picks it. */
export type Picking = { on: boolean; toggle: () => void };
export function PickOver({ name, pick }: { name: string; pick: Picking }) {
  return (
    <button className="preview-pick" aria-pressed={pick.on} aria-label={`Pick ${name}`} onClick={pick.toggle}>
      <span className="preview-tick">{pick.on && <Icon name="check" size={18} />}</span>
    </button>
  );
}

/** Pointing at the picture plays highlights. The bottom strip seeks through the match. */
export function Preview({ entry, line, duplicate, onOpen, onControl, onResult, onGroup, pick }: Props) {
  const { id, name, duration_s: length, width, height, fps } = entry.video;
  const { state } = entry.job;
  const done = state === "done";
  const active = state === "running" || state === "queued";
  const teams = line ? namedTeams(line) : [];
  const named = teams.filter(Boolean);
  const practice = line?.info.practice;
  const box = useRef<HTMLLIElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const details = useRef<HTMLButtonElement>(null);
  const step = useRef(0);
  const wait = useRef<number>(undefined);
  const near = useNear(box);
  const [src, setSrc] = useState<string | null>(null);
  const [drawn, setDrawn] = useState(false);
  const [on, setOn] = useState(false);
  const [preview, setPreview] = useState<MatchPreview | null>(null);
  const [scrub, setScrub] = useState<number | null>(null);
  const [label, setLabel] = useState("");
  const [at, setAt] = useState(0);
  const [panel, setPanel] = useState<"details" | "remove" | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const still = length * 0.25;
  const result = resultOf(line, preview, done);
  const { side } = result;

  useEffect(() => {
    if (!near) return void setSrc(null);
    let wanted = true;
    api.playback(id).then(
      (p) => wanted && setSrc(api.url(p.path)),
      () => wanted && setSrc(null),
    );
    return () => void (wanted = false);
    // A finished analysis may have made a copy to play instead.
  }, [id, near, done]);

  // A single named side shows its result even before the first hover.
  const loadPreview = done && near && (side !== null || on);
  useEffect(() => {
    if (!done) return setPreview(null);
    if (preview || !loadPreview) return;
    let live = true;
    api.matchPreview(id).then(
      (data) => live && setPreview(data),
      () => live && setPreview({ winner: null, sure: false, sets: [], rallies: [] }),
    );
    return () => { live = false; };
  }, [loadPreview, preview, id, done]);

  const moments = useMemo(() => highlights(preview?.rallies ?? [], length), [preview, length]);
  const show = (n: number) => {
    const v = video.current;
    if (!v) return;
    step.current = n % moments.length;
    const moment = moments[step.current];
    v.currentTime = moment.at;
    setLabel(moment.label);
    void v.play().catch(() => {});
  };

  const timeline = on && drawn && !panel;
  const playing = timeline && (!done || !!preview) && !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  useEffect(() => {
    const v = video.current;
    if (!v || !drawn) return;
    if (!timeline) {
      v.pause();
      v.currentTime = still;
      setLabel("");
    } else if (scrub !== null) {
      v.pause();
    } else if (playing) {
      show(step.current);
    }
  }, [timeline, playing, drawn, scrub === null, moments]);

  useEffect(() => () => window.clearTimeout(wait.current), []);

  useOutside(box, !!panel, () => setPanel(null));

  const look = (e: PointerEvent<HTMLSpanElement>) => {
    const strip = e.currentTarget.getBoundingClientRect();
    const t = Math.min(1, Math.max(0, (e.clientX - strip.left) / strip.width)) * length;
    setScrub(t);
    setLabel("");
    if (video.current) {
      video.current.pause();
      video.current.currentTime = t;
    }
  };
  const along = (t: number) => `${(100 * t) / length}%`;

  const title = named.join(" vs ") || name;
  const format = `${width}×${height} · ${Math.round(fps)} fps`;
  const context = [practice && "Practice", date(line?.info.date ?? ""), line?.info.season].filter(Boolean).join(" · ");
  const meta = [context, named.length > 0 && name, !context && format].filter(Boolean).join(" · ");
  const status = describe(entry);
  const closePanel = () => {
    setPanel(null);
    setError("");
    requestAnimationFrame(() => details.current?.focus({ preventScroll: true }));
  };
  const save = async (value: number | null) => {
    setSaving(true);
    try {
      await onResult(value);
      closePanel();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <li ref={box} data-preview={id} data-id={id} data-state={state} className="preview">
      {src && (
        <video
          ref={video}
          className={drawn ? "opacity-100" : "opacity-0"}
          src={src}
          muted
          playsInline
          preload="metadata"
          aria-hidden="true"
          tabIndex={-1}
          onLoadStart={() => setDrawn(false)}
          onLoadedMetadata={(e) => (e.currentTarget.currentTime = still)}
          onSeeked={() => setDrawn(true)}
          onTimeUpdate={(e) => {
            const t = e.currentTarget.currentTime;
            setAt(t);
            if (playing && scrub === null && !e.currentTarget.paused && t >= moments[step.current % moments.length].until) show(step.current + 1);
          }}
          onEnded={() => playing && show(step.current + 1)}
          onError={() => setSrc(null)}
        />
      )}

      <button
        className="preview-open"
        aria-label={name}
        aria-describedby={`match-${id} job-${id}`}
        onClick={onOpen}
        inert={!!panel || !!pick}
        onPointerEnter={(e) => {
          if (e.pointerType !== "touch") wait.current = window.setTimeout(() => setOn(true), 150);
        }}
        onPointerLeave={() => {
          window.clearTimeout(wait.current);
          step.current = 0;
          setOn(false);
          setScrub(null);
        }}
      >
        <span className={`preview-play ${playing || scrub !== null ? "opacity-0" : ""}`}>
          <Icon name="play" size={21} />
        </span>
        <span className="preview-caption" id={`match-${id}`}>
          <span className="flex min-w-0 flex-col gap-0.5">
            {duplicate && <span className="truncate text-xs font-medium text-amber-200" title={duplicate}>Possible duplicate of {duplicate}</span>}
            <span className="flex items-baseline gap-1.5 text-lg leading-tight font-semibold tracking-tight">
              <span className="truncate" title={title}>{title}</span>
            </span>
            <span className="truncate text-xs text-white/80" title={meta}>{meta}</span>
          </span>
          <span className="preview-time">{scrub !== null ? `${clock(scrub)} / ${clock(length)}` : clock(length)}</span>
        </span>
        {timeline && (
          <span className="absolute inset-x-0 bottom-0 flex h-4 items-end" onPointerMove={look} onPointerLeave={() => setScrub(null)}>
            <span className="relative h-1 w-full bg-white/20">
              {preview?.rallies.map((r, i) => r && (
                <span key={i} className="absolute inset-y-0 bg-white/45" style={{ left: along(r[0] / 1000), width: along((r[1] - r[0]) / 1000) }} />
              ))}
              <span className="absolute -inset-y-0.5 w-1 -translate-x-1/2 rounded-full bg-cyan-300" style={{ left: along(scrub ?? at) }} />
            </span>
          </span>
        )}
      </button>

      <div className="preview-tools" inert={!!panel}>
        {/* That it is analysed goes without saying. */}
        <span id={`job-${id}`} className={done ? "sr-only" : "preview-status"} title={status}>
          <span className={`truncate ${state === "failed" ? "text-rose-200" : ""}`}>{state === "running" ? `Analysing · ${percent(entry)}%` : status}</span>
        </span>
        {result.text && (
          <button className="preview-result" data-result={result.mark} title="Change the result" onClick={() => { setError(""); setPanel("details"); }}>
            <strong>{result.text}</strong>
            {result.shown && <span className="truncate">{result.shown}</span>}
          </button>
        )}
        {label && <span className="preview-status" aria-hidden="true"><span className="truncate">{label}</span></span>}
        {active && <button onClick={() => onControl("pause")}>Pause</button>}
        {active && <button onClick={() => onControl("cancel")}>Cancel</button>}
        {!active && !done && <button onClick={() => onControl("resume")}>Resume</button>}
        <button
          ref={details}
          className="preview-more ml-auto"
          aria-label="Match details"
          title="Match details"
          onClick={() => { setError(""); setPanel("details"); }}
        >
          <Icon name="more" size={19} />
        </button>
      </div>
      {!done && <progress className={timeline ? "sr-only" : "absolute inset-x-0 bottom-0 h-1 w-full accent-cyan-300"} max={100} value={percent(entry)} aria-label={`${name} analysed`} />}

      {panel && (
        <div
          role={panel === "remove" ? "alertdialog" : "dialog"}
          aria-label={panel === "remove" ? `Remove ${name}?` : `Details for ${name}`}
          className="preview-panel"
          tabIndex={-1}
          onKeyDown={(e) => { if (e.key === "Escape") closePanel(); }}
        >
          {panel === "remove" ? (
            <>
              <strong className="break-all">Remove {name}?</strong>
              <p className="text-sm text-white/80">This removes the video and its analysis from the library. The video file stays.</p>
              <div className="flex gap-2">
                <button className="button text-text" autoFocus onClick={closePanel}>Keep</button>
                <button className="button text-bad" onClick={() => onControl("remove")}>Yes, remove</button>
              </div>
            </>
          ) : (
            <>
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                  <strong className="break-all">{name}</strong>
                  <p className="mt-0.5 text-xs text-white/75">{format} · {clock(length)}</p>
                </div>
                <button className="preview-more" aria-label="Close details" autoFocus onClick={closePanel}><Icon name="close" /></button>
              </div>
              {named.length > 0 && !side && <strong className="wrap-anywhere">{title}</strong>}
              {context && <p className="text-xs text-white/80">{context}</p>}
              {!done && <p className="text-xs wrap-anywhere">{status}</p>}
              {duplicate && <p className="text-xs wrap-anywhere text-amber-200">Possible duplicate of {duplicate}</p>}
              <ResultPicker team={named[0]} result={result} done={done} saving={saving} save={(value) => void save(value)} />
              {error && <p className="text-xs text-rose-200" role="alert">{error}</p>}
              <div className="mt-auto flex flex-wrap items-center justify-between gap-x-4">
                <button className="flex cursor-pointer items-center gap-1.5 py-1 text-xs text-rose-200 hover:text-rose-100" onClick={() => setPanel("remove")}>
                  <Icon name="trash" size={15} /> Remove
                </button>
                {onGroup && (
                  <button className="flex cursor-pointer items-center gap-1.5 py-1 text-xs text-white/85 hover:text-white" title="Make one match of this video and others: one timeline, one score" onClick={onGroup}>
                    <Icon name="group" size={16} /> Group with other videos
                  </button>
                )}
              </div>
            </>
          )}
        </div>
      )}
      {pick && <PickOver name={name} pick={pick} />}
    </li>
  );
}
