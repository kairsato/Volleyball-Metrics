/** One match in several videos, on one card: its picture is split between them, in the order they are played. */
import { useEffect, useMemo, useRef, useState } from "react";
import { type Action, api } from "./api";
import type { Entry } from "./bindings/Entry";
import type { Line } from "./bindings/Line";
import type { MatchPreview } from "./bindings/MatchPreview";
import { clock, describe, percent } from "./format";
import { Icon } from "./icons";
import { highlights, namedTeams, PickOver, type Picking, resultOf, ResultPicker, useNear, useOutside } from "./Preview";
import { date } from "./units";

type Props = {
  /** In order. */
  parts: Entry[];
  line?: Line;
  /** Opens the match at one of its videos. */
  onOpen: (id: number) => void;
  onControl: (id: number, action: Action) => void;
  onResult: (winner: number | null) => Promise<void>;
  onArrange: () => void;
  onUngroup: () => Promise<void>;
  pick?: Picking;
};

/** More than this side by side would be slivers, so they go in two rows. */
const ACROSS = 5;

export function GroupCard({ parts, line, onOpen, onControl, onResult, onArrange, onUngroup, pick }: Props) {
  const box = useRef<HTMLLIElement>(null);
  const details = useRef<HTMLButtonElement>(null);
  const near = useNear(box);
  /** The video pointed at, from 0. */
  const [over, setOver] = useState<number | null>(null);
  const [panel, setPanel] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [preview, setPreview] = useState<MatchPreview | null>(null);
  const first = parts[0].video.id;
  const done = parts.every((e) => e.job.state === "done");
  /** The first still to be finished. */
  const working = parts.find((e) => e.job.state === "running") ?? parts.find((e) => e.job.state !== "done");
  const at = working ? parts.indexOf(working) : -1;
  const active = working?.job.state === "running" || working?.job.state === "queued";
  const length = parts.reduce((all, e) => all + e.video.duration_s, 0);
  const portion = parts.reduce((all, e) => all + percent(e) * e.video.duration_s, 0) / length;
  const names = parts.map((e) => e.video.name);

  // The score of the whole match, which any of its videos has.
  const key = parts.map((e) => `${e.video.id}${e.group?.carries_on}${e.group?.turned}`).join();
  useEffect(() => {
    if (!done || !near) return;
    let live = true;
    api.matchPreview(first).then((p) => live && setPreview(p), () => {});
    return () => void (live = false);
  }, [key, done, near]);
  useOutside(box, panel, () => setPanel(false));

  const named = line ? namedTeams(line).filter(Boolean) : [];
  const title = named.join(" vs ") || names.join(" + ");
  const context = [line?.info.practice && "Practice", date(line?.info.date ?? ""), line?.info.season].filter(Boolean).join(" · ");
  const meta = [context, named.length > 0 && names.join(" + ")].filter(Boolean).join(" · ");
  const result = resultOf(line, preview, done);
  const status = working ? `Video ${at + 1} of ${parts.length}: ${working.job.state === "running" ? `analysing · ${percent(working)}%` : describe(working)}` : "Analysed";
  const shut = () => {
    setPanel(false);
    setError("");
    requestAnimationFrame(() => details.current?.focus({ preventScroll: true }));
  };
  const act = async (work: () => Promise<void>, after = () => {}) => {
    setSaving(true);
    setError("");
    try {
      await work();
      after();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };
  const rows = parts.length > ACROSS ? 2 : 1;
  const columns = Math.ceil(parts.length / rows);

  return (
    <li ref={box} data-group={parts[0].group?.id} data-state={working?.job.state ?? "done"} className="preview preview-group">
      <div
        className="split" data-rows={rows} role="group" aria-label={`${title}, in ${parts.length} videos`} inert={panel || !!pick}
        style={{ gridTemplateColumns: Array.from({ length: columns }, (_, i) => (rows === 1 && over === i ? "2.2fr" : "1fr")).join(" "), gridTemplateRows: `repeat(${rows}, 1fr)` }}
        onPointerLeave={() => setOver(null)}
      >
        {parts.map((e, i) => (
          <Slice key={e.video.id} entry={e} n={i + 1} of={parts.length} near={near} over={over === i && !panel && !pick} point={() => setOver(i)} last={i === parts.length - 1 || (i + 1) % columns === 0} low={i >= columns} open={() => onOpen(e.video.id)} />
        ))}
      </div>

      <div className="preview-caption">
        <button className="preview-start" aria-label={`Play ${title} from the start`} title="Play the match from the start" inert={panel || !!pick} onClick={() => onOpen(first)}><Icon name="play" size={20} /></button>
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="flex items-center gap-1.5 text-xs font-semibold text-cyan-200"><Icon name="group" size={15} />{over === null ? `${parts.length} videos, one match` : `Video ${over + 1} of ${parts.length} · ${names[over]}`}</span>
          <span className="truncate text-lg leading-tight font-semibold tracking-tight" title={title}>{title}</span>
          {meta && <span className="truncate text-xs text-white/80" title={meta}>{meta}</span>}
        </span>
        <span className="preview-time" title="All videos together">{clock(length)}</span>
      </div>

      <div className="preview-tools" inert={panel}>
        <span className={done ? "sr-only" : "preview-status"} title={status}><span className={`truncate ${working?.job.state === "failed" ? "text-rose-200" : ""}`}>{status}</span></span>
        {result.text && (
          <button className="preview-result" data-result={result.mark} title="Change the result" onClick={() => setPanel(true)}>
            <strong>{result.text}</strong>
            {result.shown && <span className="truncate">{result.shown}</span>}
          </button>
        )}
        {working && active && <button onClick={() => onControl(working.video.id, "pause")}>Pause</button>}
        {working && active && <button onClick={() => onControl(working.video.id, "cancel")}>Cancel</button>}
        {working && !active && <button onClick={() => onControl(working.video.id, "resume")}>Resume</button>}
        <button ref={details} className="preview-more ml-auto" aria-label="Match details" title="Match details" onClick={() => setPanel(true)}><Icon name="more" size={19} /></button>
      </div>
      {!done && <progress className="absolute inset-x-0 bottom-0 h-1 w-full accent-cyan-300" max={100} value={portion} aria-label={`${title} analysed`} />}

      {panel && (
        <div role="dialog" aria-label={`Details for ${title}`} className="preview-panel" tabIndex={-1} onKeyDown={(e) => { if (e.key === "Escape") shut(); }}>
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <strong>{parts.length} videos, one match</strong>
              <p className="mt-0.5 text-xs text-white/75">Played as one video, counted as one match · {clock(length)}</p>
            </div>
            <button className="preview-more" aria-label="Close details" autoFocus onClick={shut}><Icon name="close" /></button>
          </div>
          <ol className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
            {parts.map((e, i) => <li key={e.video.id} className="flex min-w-0 items-center gap-1.5"><span className="part-number">{i + 1}</span><span className="truncate" title={e.video.name}>{e.video.name}</span></li>)}
          </ol>
          <ResultPicker team={named[0]} result={result} done={done} saving={saving} save={(value) => void act(() => onResult(value), shut)} />
          {error && <p className="text-xs text-rose-200" role="alert">{error}</p>}
          <div className="mt-auto flex flex-wrap items-center gap-2">
            <button className="button text-text text-xs" onClick={() => { setPanel(false); onArrange(); }}><Icon name="group" size={16} />Order and sets</button>
            <button className="button text-text text-xs" disabled={saving} title="Each video is a match of its own again" onClick={() => void act(onUngroup)}>Ungroup</button>
          </div>
        </div>
      )}
      {pick && <PickOver name={title} pick={pick} />}
    </li>
  );
}

/** One video's share of the picture. Pointing at it widens it and plays its highlights. */
function Slice({ entry, n, of, near, over, last, low, point, open }: { entry: Entry; n: number; of: number; near: boolean; over: boolean; last: boolean; low: boolean; point: () => void; open: () => void }) {
  const { id, name, duration_s: length } = entry.video;
  const done = entry.job.state === "done";
  const video = useRef<HTMLVideoElement>(null);
  const step = useRef(0);
  const [src, setSrc] = useState<string | null>(null);
  const [drawn, setDrawn] = useState(false);
  const [preview, setPreview] = useState<MatchPreview | null>(null);
  /** Pointed at for long enough to mean it. */
  const [on, setOn] = useState(false);
  const still = length * 0.25;

  useEffect(() => {
    if (!near) return void setSrc(null);
    let live = true;
    api.playback(id).then((p) => live && setSrc(api.url(p.path)), () => live && setSrc(null));
    return () => void (live = false);
  }, [id, near, done]);
  useEffect(() => {
    if (!over) return void setOn(false);
    const timer = window.setTimeout(() => setOn(true), 150);
    return () => window.clearTimeout(timer);
  }, [over]);
  useEffect(() => {
    if (!on || preview || !done) return;
    let live = true;
    api.matchPreview(id).then((p) => live && setPreview(p), () => live && setPreview({ winner: null, sure: false, sets: [], rallies: [] }));
    return () => void (live = false);
  }, [on, preview, id, done]);

  const moments = useMemo(() => highlights(preview?.rallies ?? [], length), [preview, length]);
  const playing = on && drawn && (!done || !!preview) && !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const show = (k: number) => {
    const v = video.current;
    if (!v) return;
    step.current = k % moments.length;
    v.currentTime = moments[step.current].at;
    void v.play().catch(() => {});
  };
  useEffect(() => {
    const v = video.current;
    if (!v || !drawn) return;
    if (playing) show(0);
    else {
      v.pause();
      v.currentTime = still;
    }
  }, [playing, drawn, moments]);

  return (
    <button className="slice" data-on={over || undefined} data-last={last || undefined} data-low={low || undefined} aria-label={`Open at video ${n} of ${of}, ${name}`} title={`Open at video ${n}: ${name}`} onClick={open} onPointerEnter={(e) => e.pointerType !== "touch" && point()} onFocus={point}>
      {src && (
        <video
          ref={video} className={drawn ? "opacity-100" : "opacity-0"} src={src} muted playsInline preload="metadata" aria-hidden="true" tabIndex={-1}
          onLoadStart={() => setDrawn(false)}
          onLoadedMetadata={(e) => (e.currentTarget.currentTime = still)}
          onSeeked={() => setDrawn(true)}
          onTimeUpdate={(e) => playing && !e.currentTarget.paused && e.currentTarget.currentTime >= moments[step.current % moments.length].until && show(step.current + 1)}
          onEnded={() => playing && show(step.current + 1)}
          onError={() => setSrc(null)}
        />
      )}
      <span className="slice-number">{n}</span>
    </button>
  );
}
