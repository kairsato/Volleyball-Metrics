import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Clip } from "./bindings/Clip";
import type { Entry } from "./bindings/Entry";
import { clock } from "./format";

type Props = {
  clips: [Clip, Clip];
  videos: Entry[];
  onClose: () => void;
};

const SPEEDS = [0.25, 0.5, 1, 2];

/** Two moments side by side, played together from their own starts. */
export function Compare({ clips, videos, onClose }: Props) {
  const elements = [useRef<HTMLVideoElement>(null), useRef<HTMLVideoElement>(null)];
  const [sources, setSources] = useState<(string | null)[]>([null, null]);
  const [trouble, setTrouble] = useState<string | null>(null);
  /** How far each side's start has been moved to line the two up, in seconds. */
  const [shift, setShift] = useState([0, 0]);
  /** Seconds since the starts. */
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(0.5);
  const [loop, setLoop] = useState(true);

  const about = clips.map((c) => videos.find((v) => v.video.id === c.video)?.video);
  const fps = about.map((v) => v?.fps ?? 30);
  const starts = clips.map((c, i) => Math.max(0, c.from_ms / 1000 + shift[i]));
  const lengths = clips.map((c) => Math.max(0, (c.to_ms - c.from_ms) / 1000));
  const total = Math.max(...lengths);

  useEffect(() => {
    clips.forEach((c, i) =>
      api.playback(c.video).then(
        (p) => setSources((s) => s.map((old, j) => (j === i ? api.url(p.path) : old))),
        (e) => setTrouble(String(e)),
      ),
    );
  }, [clips]);

  /** Puts both sides at this many seconds past their starts. */
  const go = (to: number) => {
    const t = Math.max(0, Math.min(to, total));
    setAt(t);
    elements.forEach((v, i) => {
      if (v.current) v.current.currentTime = starts[i] + Math.min(t, lengths[i]);
    });
  };
  const stop = () => {
    setPlaying(false);
    elements.forEach((v) => v.current?.pause());
  };
  const start = (from: number) => {
    go(from);
    elements.forEach((v, i) => {
      if (!v.current) return;
      v.current.playbackRate = speed;
      if (from < lengths[i]) v.current.play().catch((e: DOMException) => e.name !== "AbortError" && setTrouble(String(e)));
    });
    setPlaying(true);
  };
  const toggle = () => (playing ? stop() : start(at >= total - 0.05 ? 0 : at));
  const step = (by: number) => {
    stop();
    go(at + by / fps[0]);
  };

  // Follow the videos while they play; each side holds still at its own end.
  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    const look = () => {
      let furthest = 0;
      let running = false;
      elements.forEach((v, i) => {
        const e = v.current;
        if (!e) return;
        const past = e.currentTime - starts[i];
        furthest = Math.max(furthest, Math.min(past, lengths[i]));
        if (!e.paused && past >= lengths[i]) e.pause();
        if (!e.paused || e.seeking) running = true;
      });
      setAt(furthest);
      if (!running && furthest >= total - 0.1) {
        if (loop) start(0);
        else setPlaying(false);
      }
      frame = requestAnimationFrame(look);
    };
    frame = requestAnimationFrame(look);
    return () => cancelAnimationFrame(frame);
  });

  useEffect(() => {
    elements.forEach((v) => v.current && (v.current.playbackRate = speed));
  }, [speed]);

  // Taken before the screen underneath sees them.
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      e.stopPropagation();
      const tag = (e.target as HTMLElement).tagName;
      if (e.key === "Escape") onClose();
      else if (tag === "SELECT" || tag === "INPUT" || (tag === "BUTTON" && e.key === " ")) return;
      else if (e.key === " ") toggle();
      else if (e.key === ",") step(-1);
      else if (e.key === ".") step(1);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", press, true);
    return () => window.removeEventListener("keydown", press, true);
  });

  /** Moves one side's start, keeping both where they are against the clock. */
  const nudge = (side: number, by: number) => {
    stop();
    const moved = Math.max(-clips[side].from_ms / 1000, shift[side] + by);
    setShift((s) => s.map((old, i) => (i === side ? moved : old)));
    const v = elements[side].current;
    if (v) v.currentTime = clips[side].from_ms / 1000 + moved + Math.min(at, lengths[side]);
  };

  return (
    <div role="dialog" aria-label="Two moments side by side" className="screen z-20 flex flex-col gap-2 bg-[var(--bg)] p-3">
      <header className="flex flex-wrap items-center gap-3">
        <h2 className="mr-auto font-semibold">Compare</h2>
        <button className="button" onClick={onClose}>Close</button>
      </header>
      {trouble && <p role="alert" className="text-sm text-warn">{trouble}</p>}
      <div className="grid min-h-0 flex-1 grid-cols-1 gap-2 md:grid-cols-2">
        {clips.map((_, i) => (
          <figure key={i} className="flex min-h-0 flex-col gap-1">
            <figcaption className="truncate text-sm">
              {about[i]?.name ?? "A video that is gone"} · {clock(starts[i], true)}
            </figcaption>
            <div className="min-h-0 flex-1 bg-black">
              {sources[i] && (
                <video
                  ref={elements[i]}
                  src={sources[i]!}
                  className="h-full w-full object-contain"
                  muted
                  playsInline
                  preload="auto"
                  onLoadedMetadata={(e) => (e.currentTarget.currentTime = starts[i] + Math.min(at, lengths[i]))}
                  onClick={toggle}
                />
              )}
            </div>
            <div className="flex flex-wrap items-center gap-1 text-sm">
              <span className="text-dim">Line up:</span>
              <button className="button" onClick={() => nudge(i, -0.5)} aria-label={`Side ${i + 1} half a second earlier`}>−0.5 s</button>
              <button className="button" onClick={() => nudge(i, -1 / fps[i])} aria-label={`Side ${i + 1} a picture earlier`}>‹ Frame</button>
              <button className="button" onClick={() => nudge(i, 1 / fps[i])} aria-label={`Side ${i + 1} a picture later`}>Frame ›</button>
              <button className="button" onClick={() => nudge(i, 0.5)} aria-label={`Side ${i + 1} half a second later`}>+0.5 s</button>
            </div>
          </figure>
        ))}
      </div>
      <input type="range" aria-label="Position in both" min={0} max={total} step={0.01} value={at} onChange={(e) => { stop(); go(Number(e.target.value)); }} />
      <div className="flex flex-wrap items-center gap-2">
        <button className="button primary w-24" onClick={toggle}>{playing ? "Pause" : "Play"}</button>
        <button className="button" onClick={() => step(-1)} aria-label="Both back one picture">‹ Frame</button>
        <button className="button" onClick={() => step(1)} aria-label="Both forward one picture">Frame ›</button>
        <label className="flex items-center gap-1 text-sm">
          Speed
          <select className="button" value={speed} onChange={(e) => setSpeed(Number(e.target.value))}>
            {SPEEDS.map((s) => <option key={s} value={s}>{s}×</option>)}
          </select>
        </label>
        <label className="flex items-center gap-1.5 text-sm">
          <input type="checkbox" checked={loop} onChange={(e) => setLoop(e.target.checked)} />
          Loop
        </label>
        <span className="text-sm">{at.toFixed(2)} s of {total.toFixed(2)} s</span>
      </div>
    </div>
  );
}
