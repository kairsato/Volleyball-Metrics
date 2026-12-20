// A rally recreated in 3D from the video: the hall it was filmed in, the net,
// everyone as they moved, and the ball. Watch it from where the camera stood,
// from anywhere, or from a player's eyes.

import { useEffect, useMemo, useRef, useState } from "react";
import { Color, SRGBColorSpace } from "three";
import { api } from "./api";
import type { Building } from "./bindings/Building";
import type { Looks } from "./bindings/Looks";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Reconstruction as Data } from "./bindings/Reconstruction";
import { clock } from "./format";
import { TEAM_COLOURS, useTeamName } from "./teams";
import { BODIES, DEFAULT_BODY } from "./reconstruction/avatars";
import { pictures } from "./reconstruction/scenery";
import { world, type Member, type Options, type View } from "./reconstruction/world";

type Props = {
  id: number; fps: number; now: number; rallies: Rally[]; people: Person[];
  onClose: (ms: number) => void;
};

const VIEWS: [View, string, string][] = [
  ["filmed", "As filmed", "From where the camera stood"],
  ["free", "Free look", "Move anywhere: drag to look, WASD to move"],
  ["first", "First person", "See the rally through a player's eyes"],
  ["sideline", "Sideline", "From the other side of the court"],
  ["end", "End line", "From behind one end"],
  ["above", "Above", "From overhead"],
];

/** A kit colour as seen in the video. Pale greys are lifted towards white, as
 * the eye reads a white shirt there though the picture has it grey. */
function paint(colour: [number, number, number] | null, otherwise: string) {
  if (!colour) return new Color(otherwise);
  const out = new Color().setRGB(colour[0] / 255, colour[1] / 255, colour[2] / 255, SRGBColorSpace);
  const { s, l } = out.getHSL({ h: 0, s: 0, l: 0 }, SRGBColorSpace);
  return s < 0.2 && l > 0.45 ? out.lerp(new Color("#ffffff"), Math.min(0.6, (l - 0.45) * 1.6)) : out;
}

/** Players nobody is named on are numbered from here by the analyser. */
const UNNAMED = 10000;

export default function Reconstruction({ id, fps, now, rallies, people, onClose }: Props) {
  const [live] = useState(() => rallies.map((r, i) => ({ ...r, number: i + 1 })).filter(r => !r.void && r.to_ms > r.from_ms));
  const [index, setIndex] = useState(() => {
    const i = live.findIndex(r => now < r.to_ms);
    return i < 0 ? live.length - 1 : i;
  });
  const rally = live[index], start = rally.from_ms, end = rally.to_ms;
  const [ms, setMs] = useState(() => now >= start && now < end ? now : start);
  const cursor = useRef(ms);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [loop, setLoop] = useState(false);
  const [data, setData] = useState<Data | null>(null);
  const [looks, setLooks] = useState<Looks>({ everyone: null, people: {} });
  const [progress, setProgress] = useState<Building | null>(null);
  const [failure, setFailure] = useState("");
  const [reload, setReload] = useState(0);
  const [loading, setLoading] = useState(0);
  const [hallLoading, setHallLoading] = useState(false);
  const [graphics, setGraphics] = useState(true);
  const [view, setView] = useState<View>("filmed");
  const [follow, setFollow] = useState<number | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [options, setOptions] = useState<Options>({ names: false, trail: false, eyes: true });
  const [video, setVideo] = useState(false);
  const [source, setSource] = useState<string | null>(null);
  const [dressing, setDressing] = useState(false);
  const [outOfSight, setOutOfSight] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null);
  const film = useRef<HTMLVideoElement>(null);
  const scene = useRef<ReturnType<typeof world> | null>(null);
  const team = useTeamName();

  const members = useMemo(() => {
    const names = new Map(people.map(p => [p.id, p]));
    const who = new Map((data?.who ?? []).map(w => [w.person, w]));
    let unnamed = 0;
    return (data?.bodies?.people ?? []).map((body): Member & { team: number } => {
      const known = who.get(body.person), seen = names.get(body.person);
      // Someone unnamed plays for whichever team has their end.
      const near = body.frames.filter(f => f.at[1] < 9).length * 2 > body.frames.length;
      const end = rally.near_team === 1 || rally.near_team === 2 ? (near ? rally.near_team : 3 - rally.near_team) : 0;
      const side = known?.team || seen?.team || (body.person >= UNNAMED ? end : 0);
      const tint = TEAM_COLOURS[side - 1] ?? "#c9d0da";
      return {
        person: body.person,
        team: side,
        name: seen?.name || known?.name || (body.person >= UNNAMED ? "Unnamed " + ++unnamed : "Player " + body.person),
        tint,
        height: body.height,
        look: looks.people[body.person] ?? looks.everyone ?? DEFAULT_BODY,
        kit: { shirt: paint(body.shirt, tint), shorts: paint(body.shorts, "#1d222b"), hair: paint(body.hair, "#2a1d14") },
      };
    }).sort((a, b) => a.team - b.team || a.name.localeCompare(b.name, undefined, { numeric: true }));
  }, [data, looks, people, rally]);
  const followed = members.find(m => m.person === follow);
  const shown = view === "first" && !followed ? "free" : view;

  const focus = () => canvas.current?.focus({ preventScroll: true });
  function seek(time: number) {
    cursor.current = Math.min(end - 1, Math.max(start, time));
    setMs(cursor.current);
    setPlaying(false);
  }
  function change(i: number) {
    if (!live[i] || i === index) return;
    setPlaying(false);
    setIndex(i);
    cursor.current = live[i].from_ms;
    setMs(cursor.current);
    setData(null);
    setProgress(null);
    setFailure("");
  }
  function toggle() {
    if (cursor.current >= end - 1) seek(start);
    setPlaying(p => !p);
  }
  function choose(next: View) {
    if (next === "first") {
      // Otherwise whoever played the ball first: the first in the list can be a bystander seen for a
      // moment, and the view would sit still.
      const toucher = data?.touches.find(t => members.some(m => m.person === t.person))?.person;
      const person = followed?.person ?? selected ?? toucher ?? members[0]?.person;
      if (person == null) return;
      setFollow(person);
      setSelected(person);
    }
    setView(next);
    focus();
  }
  function step(n: number) {
    seek(cursor.current + n * 1000 / (fps || 30));
  }

  useEffect(() => {
    focus();
    try {
      scene.current = world(canvas.current!, {
        lost: () => setGraphics(false),
        pick: person => setSelected(person),
        view: setView,
        loading: setLoading,
        failed: error => setFailure(String(error)),
      });
    } catch (error) {
      console.error(error);
      setGraphics(false);
    }
    return () => {
      scene.current?.dispose();
      scene.current = null;
    };
  }, []);

  useEffect(() => {
    api.playback(id).then(p => setSource(p.path)).catch(() => setSource(null));
  }, [id]);

  useEffect(() => {
    let active = true;
    api.reconstruction(id, start, end).then(next => {
      if (!active) return;
      setData(next);
      setLooks(next.looks);
      if (!next.building) setProgress(null);
      if (!next.lens) setView(v => v === "filmed" ? "sideline" : v);
    }).catch(error => { if (active) setFailure(String(error)); });
    return () => { active = false; };
  }, [id, start, end, reload]);

  // While it is being made, watch how far it has got, then read it again.
  useEffect(() => {
    if (!data?.building) return;
    let active = true;
    let timer = 0;
    async function ask() {
      try {
        const next = await api.reconstructionProgress(id, start, end);
        if (!active) return;
        setProgress(next);
        if (next.failed) setFailure(next.failed);
        else if (!next.building) return setReload(n => n + 1);
        if (next.building) timer = window.setTimeout(ask, 600);
      } catch (error) {
        if (active) setFailure(String(error));
      }
    }
    timer = window.setTimeout(ask, 300);
    return () => { active = false; window.clearTimeout(timer); };
  }, [data, id, start, end]);

  useEffect(() => {
    if (!data) return;
    scene.current?.setMatch(data.lens, data.net_m);
    scene.current?.setRally(data.bodies?.people ?? [], data.ball);
  }, [data]);

  const stamp = data?.hall?.stamp;
  useEffect(() => {
    const hall = data?.hall;
    if (!hall) {
      if (data) scene.current?.setHall(null, null);
      return;
    }
    let active = true;
    setHallLoading(true);
    pictures(hall, name => api.reconstructionFile(id, name))
      .then(seen => { if (active) scene.current?.setHall(hall, seen); })
      .catch(error => { if (active) setFailure(String(error)); })
      .finally(() => { if (active) setHallLoading(false); });
    return () => { active = false; };
    // The hall only changes when made again, which changes its stamp.
  }, [id, stamp, !data]);

  useEffect(() => { scene.current?.cast(members); }, [members]);
  useEffect(() => { scene.current?.setOptions(options); }, [options]);
  useEffect(() => { scene.current?.select(selected); }, [selected]);
  useEffect(() => { scene.current?.view(shown, shown === "first" ? follow : null); }, [shown, follow]);

  useEffect(() => {
    let last = performance.now(), request = 0;
    function frame(t: number) {
      const dt = Math.max(0, t - last);
      last = t;
      if (playing) {
        let next = cursor.current + dt * speed;
        if (next >= end) {
          if (loop) next = start + (next - start) % (end - start);
          else { next = end - 1; setPlaying(false); }
        }
        cursor.current = next;
        setMs(next);
      }
      const state = scene.current?.frame(cursor.current, dt / 1000, playing);
      if (state) setOutOfSight(state.lost);
      const clip = film.current;
      if (clip) {
        const at = cursor.current / 1000;
        if (playing) {
          clip.playbackRate = speed;
          if (clip.paused) clip.play().catch(() => {});
          if (Math.abs(clip.currentTime - at) > 0.15) clip.currentTime = at;
        } else {
          if (!clip.paused) clip.pause();
          if (Math.abs(clip.currentTime - at) > 0.02 && !clip.seeking) clip.currentTime = at;
        }
      }
      request = requestAnimationFrame(frame);
    }
    request = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(request);
  }, [playing, loop, speed, start, end]);

  /** The nearest moment the followed player is in view. */
  function sighting() {
    const frames = data?.bodies?.people.find(b => b.person === follow)?.frames ?? [];
    let best: number | null = null;
    for (const f of frames) {
      if (f.sure > 0 && f.t_ms >= start && f.t_ms < end && (best == null || Math.abs(f.t_ms - cursor.current) < Math.abs(best - cursor.current))) best = f.t_ms;
    }
    return best;
  }

  async function dress(person: number | null, look: string | null) {
    try {
      await api.setLook(id, person, look);
      setLooks(old => {
        if (person == null) return { ...old, everyone: look };
        const next = { ...old.people };
        if (look) next[person] = look; else delete next[person];
        return { ...old, people: next };
      });
    } catch (error) {
      setFailure(String(error));
    }
  }

  const problem = !graphics
    ? "3D graphics are unavailable. Enable WebGL 2 or update the graphics driver, then reopen Reconstruction."
    : failure || data?.problem || "";
  const stage = progress?.held ? "Waiting for the analysis to finish…"
    : progress?.stage === "hall" ? "Recreating the hall from the video…"
    : progress?.stage === "bodies" ? "Reading the players' movements…"
    : "Preparing…";
  const portion = progress && progress.total ? progress.done / progress.total : 0;
  const making = !!data?.building && !failure;
  const waiting = !data || hallLoading || loading > 0;

  return (
    <div tabIndex={-1} role="dialog" aria-label="Reconstruction"
      onKeyDown={e => {
        if (e.key === "Escape") {
          e.preventDefault();
          if (dressing) { setDressing(false); focus(); } else onClose(cursor.current);
          return;
        }
        if (e.ctrlKey || e.metaKey || e.altKey || (e.target as HTMLElement).matches("select,input")) return;
        if (e.key === " " && e.target === canvas.current) { e.preventDefault(); toggle(); }
        if (e.key === "," || e.key === ".") { e.preventDefault(); step(e.key === "." ? 1 : -1); }
      }}
      className="no-print screen z-30 flex flex-col bg-bg outline-none">
      <header className="flex flex-wrap items-center gap-2 border-b border-line bg-panel px-4 py-2.5">
        <h1 className="mr-3 text-lg font-semibold">Reconstruction</h1>
        <button className="button icon-button" aria-label="Previous rally" disabled={!index} onClick={() => change(index - 1)}>←</button>
        <select aria-label="Rally" value={index} onChange={e => { change(+e.target.value); focus(); }}>
          {live.map((r, i) => <option key={i} value={i}>Rally {r.number} · {clock(r.from_ms / 1000)}</option>)}
        </select>
        <button className="button icon-button" aria-label="Next rally" disabled={index === live.length - 1} onClick={() => change(index + 1)}>→</button>
        <div className="ml-auto flex items-center gap-3 text-xs">
          {[1, 2].map(n => <span key={n} className="flex items-center gap-1.5">
            <span className="size-2.5 rounded-full" style={{ background: TEAM_COLOURS[n - 1] }} />
            <span className="max-w-40 truncate">{team(n)}</span>
          </span>)}
          <button className="button" onClick={() => onClose(cursor.current)}>Back to video <kbd>Esc</kbd></button>
        </div>
      </header>

      <div className="flex flex-wrap items-center gap-2 px-4 py-2">
        <div className="flex flex-wrap gap-1">
          {VIEWS.filter(([v]) => v !== "filmed" || data?.lens).map(([v, name, title]) =>
            <button key={v} className="button" title={title} aria-pressed={shown === v}
              disabled={v === "first" && !members.length} onClick={() => choose(v)}>{name}</button>)}
        </div>
        {shown === "first" && <>
          <select aria-label="View as player" className="max-w-64" value={follow ?? ""}
            onChange={e => { setFollow(+e.target.value); setSelected(+e.target.value); focus(); }}>
            {members.map(m => <option key={m.person} value={m.person}>{m.team ? team(m.team) + " · " : ""}{m.name}</option>)}
          </select>
          <label className="flex items-center gap-1.5 text-sm">
            <input type="checkbox" checked={options.eyes} onChange={e => { setOptions({ ...options, eyes: e.target.checked }); focus(); }} />
            Eyes on the ball
          </label>
        </>}
        {shown !== "first" && selected != null && members.some(m => m.person === selected) &&
          <button className="button primary" onClick={() => { setFollow(selected); setView("first"); focus(); }}>
            See as {members.find(m => m.person === selected)!.name}
          </button>}
        <div className="ml-auto flex flex-wrap items-center gap-3 text-sm">
          <label className="flex items-center gap-1.5" title="A faded name marks a player hidden from the camera just then, whose movement is predicted">
            <input type="checkbox" checked={options.names} onChange={e => { setOptions({ ...options, names: e.target.checked }); focus(); }} />Names
          </label>
          <label className="flex items-center gap-1.5">
            <input type="checkbox" checked={options.trail} onChange={e => { setOptions({ ...options, trail: e.target.checked }); focus(); }} />Ball trail
          </label>
          <label className="flex items-center gap-1.5">
            <input type="checkbox" checked={video} disabled={!source} onChange={e => { setVideo(e.target.checked); focus(); }} />Video
          </label>
          <button className="button" aria-pressed={dressing} disabled={!members.length} onClick={() => setDressing(!dressing)}>Bodies…</button>
          <button className="button" onClick={() => { scene.current?.reset(); focus(); }}>Reset view</button>
        </div>
      </div>

      <div className="relative min-h-44 flex-1 overflow-hidden bg-[#0e141d]">
        <canvas ref={canvas} tabIndex={0} aria-label="The rally in 3D"
          className="absolute inset-0 size-full cursor-grab touch-none outline-none active:cursor-grabbing" />
        {problem ? <div className="absolute inset-x-0 top-4 mx-auto grid w-fit max-w-[90%] justify-items-center gap-2 rounded-xl bg-black/75 px-5 py-4 text-center text-sm text-white" role="alert">
          {problem}
          {graphics && failure && <button className="button primary" onClick={async () => {
            setFailure("");
            await api.reconstructionRetry(id, start, end).catch(() => {});
            setReload(n => n + 1);
          }}>Try again</button>}
        </div> : (making || waiting) && <div className="pointer-events-none absolute inset-x-0 top-4 mx-auto grid w-fit min-w-72 gap-2 rounded-xl bg-black/70 px-5 py-3 text-sm text-white" role="status">
          {making ? stage : "Loading…"}
          {making && <div className="h-1.5 overflow-hidden rounded-full bg-white/20">
            <div className="h-full rounded-full bg-accent transition-[width]" style={{ width: Math.round(portion * 100) + "%" }} />
          </div>}
          {making && <span className="text-xs text-white/70">Made once from the video, then kept.</span>}
        </div>}
        {outOfSight && <button className="button primary absolute bottom-4 left-1/2 -translate-x-1/2" onClick={() => {
          const t = sighting();
          if (t != null) seek(t);
          focus();
        }}>{followed?.name} is out of the camera's view · Jump to when they're seen</button>}
        {video && source && <video ref={film} src={api.url(source)} muted playsInline preload="auto" aria-label="The video at this moment"
          className="absolute bottom-3 left-3 w-[min(34%,30rem)] rounded-lg border border-white/30 bg-black shadow-lg" />}
        {dressing && <aside aria-label="Bodies" className="absolute inset-y-0 right-0 w-96 max-w-full overflow-y-auto border-l border-line bg-panel p-4 text-sm">
          <div className="mb-2 flex items-center">
            <h2 className="heading mr-auto">Bodies</h2>
            <button className="button" onClick={() => { setDressing(false); focus(); }}>Done</button>
          </div>
          <p className="mb-3 text-dim">What each player is modelled as. Their shirt, shorts and hair colours come from the video.</p>
          <BodyRow name="Everyone" chosen={looks.everyone ?? DEFAULT_BODY} pick={look => dress(null, look)} />
          {members.filter(m => m.person < UNNAMED).map(m => <BodyRow key={m.person} name={m.name} tint={m.tint}
            chosen={looks.people[m.person] ?? null} pick={look => dress(m.person, look)} />)}
        </aside>}
      </div>

      <footer className="border-t border-line bg-panel px-4 py-2.5">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
          <button className="button primary w-20" onClick={() => { toggle(); focus(); }}>{playing ? "Pause" : "Play"}</button>
          <button className="button icon-button" aria-label="Previous frame" onClick={() => { step(-1); focus(); }}>‹</button>
          <button className="button icon-button" aria-label="Next frame" onClick={() => { step(1); focus(); }}>›</button>
          <span className="text-xs tabular-nums">{clock(ms / 1000, true)}</span>
          <div className="relative min-w-40 flex-1">
            <input className="w-full accent-accent" aria-label="Rally time" type="range" min={start} max={end - 1}
              step={1} value={Math.floor(ms)} onChange={e => seek(+e.target.value)} onPointerUp={focus} />
            <div className="pointer-events-none absolute inset-x-2 -bottom-1 h-1.5">
              {data?.touches.map(t => <span key={t.t_ms + "-" + t.person} title={t.action} className="absolute top-0 h-1.5 w-0.5 rounded bg-accent"
                style={{ left: (t.t_ms - start) / Math.max(1, end - start) * 100 + "%" }} />)}
            </div>
          </div>
          <span className="text-xs text-dim tabular-nums">{clock(end / 1000, true)}</span>
          <select aria-label="Playback speed" value={speed} onChange={e => { setSpeed(+e.target.value); focus(); }}>
            {[0.1, 0.25, 0.5, 1, 1.5, 2].map(x => <option key={x} value={x}>{x}×</option>)}
          </select>
          <label className="flex items-center gap-1.5 text-sm">
            <input type="checkbox" checked={loop} onChange={e => { setLoop(e.target.checked); focus(); }} />Loop
          </label>
        </div>
        <p className="mt-1.5 text-xs text-dim">
          {shown === "first" ? "Drag to look around · Reset view looks ahead again"
            : "Drag to look · WASD to move · Q/E down and up · Shift faster · Scroll forward and back · Click a player to pick them"}
        </p>
      </footer>
    </div>
  );
}

function BodyRow({ name, tint, chosen, pick }: { name: string; tint?: string; chosen: string | null; pick: (look: string | null) => void }) {
  return (
    <section className="mb-3">
      <div className="mb-1 flex items-center gap-2 font-medium">
        {tint && <span className="size-2.5 rounded-full" style={{ background: tint }} />}
        <span className="mr-auto truncate">{name}</span>
        {tint && chosen && <button className="text-xs text-dim underline" onClick={() => pick(null)}>Same as everyone</button>}
      </div>
      <div className="grid grid-cols-6 gap-1">
        {BODIES.map(b => <button key={b.id} title={b.name} aria-label={`${name}: ${b.name}`} aria-pressed={chosen === b.id}
          onClick={() => pick(b.id)} className="overflow-hidden rounded-md border-2 border-line aria-pressed:border-accent">
          <img src={`/avatars/${b.id}.jpg`} alt="" className="block w-full" />
        </button>)}
      </div>
    </section>
  );
}
