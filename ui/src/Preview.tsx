import { type PointerEvent, useEffect, useMemo, useRef, useState } from "react";
import { type Action, api } from "./api";
import type { Entry } from "./bindings/Entry";
import type { Line } from "./bindings/Line";
import type { MatchPreview } from "./bindings/MatchPreview";
import { clock, describe, percent } from "./format";
import { Icon } from "./icons";

type Props = {
  entry: Entry;
  line?: Line;
  duplicate?: string;
  onOpen: () => void;
  onControl: (action: Action) => void;
  onResult: (winner: number | null) => Promise<void>;
};

/** The match screen fills unnamed sides with "Team 1" and "Team 2". */
export const namedTeams = ({ info, teams }: Line) =>
  [info.team1, info.team2].map((id, i) => id == null ? "" : teams[i].trim());

/** How many rallies a preview goes through, and how long it stays on each, in seconds. */
const SHOWN = 5;
const STAY = 3;
type Moment = { at: number; until: number; label: string };

/** The longest rallies in playing order, or moments spread through an unscored video. */
function highlights(rallies: MatchPreview["rallies"], length: number): Moment[] {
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

/** Pointing at the picture plays highlights. The bottom strip seeks through the match. */
export function Preview({ entry, line, duplicate, onOpen, onControl, onResult }: Props) {
  const { id, name, duration_s: length, width, height, fps } = entry.video;
  const { state } = entry.job;
  const done = state === "done";
  const active = state === "running" || state === "queued";
  const teams = line ? namedTeams(line) : [];
  const named = teams.filter(Boolean);
  const practice = line?.info.practice;
  const side = named.length === 1 && !practice ? (teams[0] ? 1 : 2) : null;
  const box = useRef<HTMLLIElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const details = useRef<HTMLButtonElement>(null);
  const step = useRef(0);
  const wait = useRef<number>(undefined);
  const [near, setNear] = useState(false);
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

  // Only cards on or near the screen hold a video open.
  useEffect(() => {
    const seen = new IntersectionObserver(([e]) => setNear(e.isIntersecting), { rootMargin: "300px" });
    seen.observe(box.current!);
    return () => seen.disconnect();
  }, []);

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

  // A single named side needs the score even before the first hover.
  const needScore = side !== null && line?.winner == null;
  const loadPreview = done && near && (needScore || on);
  useEffect(() => {
    if (!done) return setPreview(null);
    if (preview || !loadPreview) return;
    let live = true;
    api.matchPreview(id).then(
      (data) => live && setPreview(data),
      () => live && setPreview({ winner: null, rallies: [] }),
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

  useEffect(() => {
    if (!panel) return;
    const outside = (e: Event) => {
      if (!box.current?.contains(e.target as Node)) setPanel(null);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [panel]);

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

  const winner = line?.winner ?? (done ? preview?.winner : null);
  const result = side && winner ? (side === winner ? "won" : "lost") : "";
  const title = named.join(" vs ") || name;
  const format = `${width}×${height} · ${Math.round(fps)} fps`;
  const context = [practice && "Practice", line?.info.date, line?.info.season].filter(Boolean).join(" · ");
  const meta = [context, named.length > 0 && name, !context && format].filter(Boolean).join(" · ");
  const status = describe(entry);
  const offerResult = done && needScore && preview && !winner;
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
        inert={!!panel}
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
              {result && <span className={result === "won" ? "text-emerald-300" : "text-rose-300"}> {result}</span>}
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
        <span id={`job-${id}`} className="preview-status" title={status}>
          {done && !label && <span className="preview-check"><Icon name="check" size={12} /></span>}
          <span className={`truncate ${state === "failed" ? "text-rose-200" : ""}`}>
            {state === "running" ? `Analysing · ${percent(entry)}%` : label || status}
          </span>
        </span>
        {active && <button onClick={() => onControl("pause")}>Pause</button>}
        {active && <button onClick={() => onControl("cancel")}>Cancel</button>}
        {!active && !done && <button onClick={() => onControl("resume")}>Resume</button>}
        <button
          ref={details}
          className={offerResult ? "" : "preview-more"}
          aria-label={offerResult ? "Set result and view match details" : "Match details"}
          title="Match details"
          onClick={() => { setError(""); setPanel("details"); }}
        >
          {offerResult && "Set result"}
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
              {side && (
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <strong className="wrap-anywhere">{named[0]}</strong>
                  <div className="tabs text-xs text-text" role="group" aria-label="Match result">
                    {([["Auto", null], ["Won", side], ["Lost", 3 - side]] as const).map(([text, value]) => (
                      <button key={text} className="tab" aria-pressed={line?.winner === value} disabled={saving} onClick={() => void save(value)}>{text}</button>
                    ))}
                  </div>
                </div>
              )}
              {error && <p className="text-xs text-rose-200" role="alert">{error}</p>}
              <button className="mt-auto flex cursor-pointer items-center gap-1.5 self-start py-1 text-xs text-rose-200 hover:text-rose-100" onClick={() => setPanel("remove")}>
                <Icon name="trash" size={15} /> Remove
              </button>
            </>
          )}
        </div>
      )}
    </li>
  );
}
