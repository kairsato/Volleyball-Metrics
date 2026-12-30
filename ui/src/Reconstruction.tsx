// A rally recreated in 3D from the video: the hall it was filmed in, the net,
// everyone as they moved, and the ball. Watch it from where the camera stood,
// from anywhere, or from a player's eyes.

import * as Slider from "@radix-ui/react-slider";
import { useEffect, useMemo, useRef, useState } from "react";
import { Color, SRGBColorSpace } from "three";
import { ACTIONS } from "./actionFilter";
import { api } from "./api";
import type { Lens } from "./bindings/Lens";
import type { Building } from "./bindings/Building";
import type { Looks } from "./bindings/Looks";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Reconstruction as Data } from "./bindings/Reconstruction";
import { MoveHint, Score, Toggle, Tool } from "./controls";
import { clock } from "./format";
import { Icon, type IconName } from "./icons";
import { Mark, scoreAt } from "./Rallies";
import { steers, useSteered } from "./steer";
import { TEAM_COLOURS, TeamSides, useIgnored, useTeamName } from "./teams";
import { BODIES, DEFAULT_BODY } from "./reconstruction/avatars";
import { capture, hallLight, type Capture, type Light } from "./reconstruction/fit";
import { world, type Member, type Options, type View } from "./reconstruction/world";

type Props = {
  id: number; name: string; fps: number; now: number; rallies: Rally[]; people: Person[];
  /** For one of several videos of a match: when it starts on the whole timeline in ms, the rallies before it, and the set and score then. */
  from?: { ms: number; rallies: number; score: [number, number[]] };
  /** Goes on to the video before or after, where there is one with rallies. */
  back?: () => void;
  onward?: () => void;
  onClose: (ms: number) => void;
};

const ALONE: NonNullable<Props["from"]> = { ms: 0, rallies: 0, score: [1, [0, 0]] };

const VIEWS: [View, string, IconName, string][] = [
  ["filmed", "As filmed", "camera", "From where the camera stood"],
  ["free", "Free look", "move", "Move anywhere: click the view, then W A S D, Space and Ctrl, with Shift to go faster"],
  ["orbit", "Fly around", "orbit", "Circle the court like a plane: drag to take over"],
  ["first", "First person", "eye", "See the rally through a player's eyes"],
  ["sideline", "Sideline", "sideline", "From the other side of the court"],
  ["end", "End line", "endline", "From behind one end"],
  ["above", "Above", "court", "From overhead"],
];
const SPEEDS = [0.1, 0.25, 0.5, 1, 1.5, 2];
/** The score doesn't say which side each team is on, as that depends on where it is seen from. */
const NO_SIDES = ["", ""];

type Panel = "rallies" | "actions" | "players" | "bodies";
const PANELS: [Panel, string][] = [["rallies", "Rallies"], ["actions", "Actions"], ["players", "Players"], ["bodies", "Bodies"]];
const actionName = (action: string) => ACTIONS.find(([a]) => a === action)?.[1] ?? action;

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

// The light on the players in this hall, from everyone's kit and the floor.
function lightOf(data: Data) {
  const kits = (data.bodies?.people ?? []).flatMap(p => [p.shirt, p.shorts]).filter(c => c != null);
  return hallLight(kits, data.hall?.floor_colour);
}

export default function Reconstruction({ id, name, fps, now, rallies, people, from = ALONE, back, onward, onClose }: Props) {
  /** A time in this video, as the whole match has it. */
  const at = (ms: number, exact = false) => clock((from.ms + ms) / 1000, exact);
  const [live] = useState(() => rallies.map((r, i) => ({ ...r, number: from.rallies + i + 1 })).filter(r => !r.void && r.to_ms > r.from_ms));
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
  const [graphics, setGraphics] = useState(true);
  const [view, setView] = useState<View>("filmed");
  const [follow, setFollow] = useState<number | null>(null);
  const [clicked, setSelected] = useState<number | null>(null);
  const [choice, setChoice] = useState<{ person: number; lens: Lens; light?: Light } | null>(null);
  const matched = choice?.person ?? null;
  const [fit, setFit] = useState<{ recording?: Capture; error?: string; status?: string }>({});
  const [options, setOptions] = useState<Options>({ names: false, trail: false, eyes: true });
  const [video, setVideo] = useState(false);
  const [source, setSource] = useState<string | null>(null);
  const captures = useMemo(() => new Map<number, Capture>(), [id]);
  const [panel, setPanel] = useState<Panel | null>("rallies");
  /** The panel to bring back when the side is opened again. */
  const lastPanel = useRef<Panel>("rallies");
  if (panel) lastPanel.current = panel;
  const [score, setScore] = useState(true);
  /** The view, once clicked, until somewhere else is: only then do the keys move it. */
  const [steered, setSteered] = useSteered();
  const root = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLOListElement>(null);
  const [outOfSight, setOutOfSight] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null);
  const film = useRef<HTMLVideoElement>(null);
  const scene = useRef<ReturnType<typeof world> | null>(null);
  const team = useTeamName();
  const { ignored } = useIgnored();

  const subject = data?.bodies?.people.find(b => b.person === matched);
  useEffect(() => {
    if (!choice) return;
    const { person, lens, light } = choice;
    const cached = captures.get(person);
    if (cached) return setFit({ recording: cached });
    const request = new AbortController();
    setFit({ status: "Looking for clear views across the full match…" });
    api.playerViews(id, person, light?.white)
      .then(async scan => {
        if (request.signal.aborted) return;
        const recording = await capture(scan, lens, request.signal,
          (i, n) => setFit({ status: `Measuring the player in frame ${i} of ${n}…` }), { light });
        if (request.signal.aborted) return;
        captures.set(person, recording);
        setFit({ recording });
      })
      .catch(error => {
        if (!request.signal.aborted) setFit({ error: String(error) });
      });
    return () => request.abort();
  }, [choice, id, captures]);

  /** Everyone drawn. An ignored team's players have no name, as nothing is to point them out. */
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
        name: ignored(side) ? "" : seen?.name || known?.name || (body.person >= UNNAMED ? "Unnamed " + ++unnamed : "Player " + body.person),
        tint,
        height: body.height,
        look: looks.people[body.person] ?? looks.everyone ?? DEFAULT_BODY,
        kit: {
          shirt: paint(body.shirt, tint), shorts: paint(body.shorts, "#1d222b"), hair: paint(body.hair, "#2a1d14"),
        },
        recording: subject !== body ? undefined : fit.recording ?? null,
      };
    }).sort((a, b) => a.team - b.team || a.name.localeCompare(b.name, undefined, { numeric: true }));
  }, [data, looks, people, rally, fit.recording, subject, ignored(1), ignored(2)]);
  /** Those who can be listed and picked. */
  const listed = members.filter(m => !ignored(m.team));
  const selected = listed.some(m => m.person === clicked) ? clicked : null;
  const followed = listed.find(m => m.person === follow);
  const shown = view === "first" && !followed ? "free" : view;

  const focus = () => root.current?.focus({ preventScroll: true });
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
      const toucher = data?.touches.find(t => listed.some(m => m.person === t.person))?.person;
      const person = selected ?? followed?.person ?? toucher ?? listed[0]?.person;
      if (person == null) return;
      setFollow(person);
      setSelected(person);
    }
    setView(next);
    focus();
  }
  /** Picks a player out, and in first person looks through their eyes. */
  function pickOut(person: number) {
    setSelected(person);
    if (shown === "first") setFollow(person);
  }
  function seeAs(person: number) {
    setSelected(person);
    setFollow(person);
    setView("first");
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
        // The hall is made first: show it while the players are read.
        else if (next.stage === "bodies" && !data?.hall) return setReload(n => n + 1);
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

  // Once this rally is ready, have the next made while this one is watched.
  const following = live[index + 1];
  useEffect(() => {
    if (!data?.bodies || data.building || data.problem || !following) return;
    api.reconstructionAhead(id, following.from_ms, following.to_ms).catch(() => {});
  }, [data, id, following]);

  const stamp = data?.hall?.stamp;
  useEffect(() => {
    if (data) scene.current?.setHall(data.hall);
    // The hall only changes when made again, which changes its stamp.
  }, [id, stamp, !data]);

  useEffect(() => { scene.current?.cast(members); }, [members]);
  useEffect(() => { scene.current?.setOptions(options); }, [options]);
  useEffect(() => { scene.current?.select(selected); }, [selected]);
  useEffect(() => { scene.current?.view(shown, shown === "first" ? follow : null); }, [shown, follow]);

  useEffect(() => { scene.current?.steer(steered === "view"); }, [steered]);
  useEffect(() => {
    list.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  }, [panel, index, selected]);

  useEffect(() => {
    let last = performance.now(), told = 0, request = 0;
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
        // The page around the view needn't be redrawn as often as a fast screen is.
        if (t - told > 15) {
          told = t;
          setMs(next);
        }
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
    return () => {
      cancelAnimationFrame(request);
      setMs(cursor.current);
    };
  }, [playing, loop, speed, start, end]);

  /** The nearest moment the followed player is in view. */
  function sighting(person = follow) {
    const frames = data?.bodies?.people.find(b => b.person === person)?.frames ?? [];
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
  const waiting = !data || loading > 0;

  const touches = (data?.touches ?? []).map(t => ({ ...t, by: members.find(m => m.person === t.person) }))
    .filter(t => !t.by || !ignored(t.by.team));
  const latest = touches.findLastIndex(t => t.t_ms <= ms + 20);
  const sides = [1, 2, 0].map(n => [n, listed.filter(m => m.team === n)] as const).filter(([, side]) => side.length);
  const picked = listed.find(m => m.person === selected);
  const set = (key: keyof Options) => (on: boolean) => setOptions(o => ({ ...o, [key]: on }));
  const empty = making || waiting ? "Still being made…" : "Nobody was read in this rally.";

  function press(e: React.KeyboardEvent) {
    const on = e.target as HTMLElement;
    if (e.key === "Escape") {
      e.preventDefault();
      // Or the match screen, listening again by then, would close as well.
      e.stopPropagation();
      if (steered) setSteered(null);
      else onClose(cursor.current);
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || on.matches("select,input")) return;
    // While the view is highlighted these move it. In first person only the head turns, so Space still plays.
    if (steered && steers(e.nativeEvent) && !(shown === "first" && e.key === " ")) return;
    // The position slider moves with these, and the view doesn't turn with it.
    if (on.getAttribute("role") === "slider" && /^(Arrow|Page|Home|End)/.test(e.key)) return e.stopPropagation();
    // Space presses a button reached with the keyboard; one clicked on has given the focus back.
    if (e.key === " " && on.tagName === "BUTTON") return;
    const key = e.key.toLowerCase();
    if (key === " ") toggle();
    else if (key === ",") step(-1);
    else if (key === ".") step(1);
    else if (key === "[") setSpeed(SPEEDS[Math.max(0, SPEEDS.indexOf(speed) - 1)]);
    else if (key === "]") setSpeed(SPEEDS[Math.min(SPEEDS.length - 1, SPEEDS.indexOf(speed) + 1)]);
    else if (key === "l") setLoop(!loop);
    else if (key === "n") set("names")(!options.names);
    else if (key === "t") set("trail")(!options.trail);
    else if (key === "b" && shown === "first") set("eyes")(!options.eyes);
    else if (key === "p") setScore(!score);
    else if (key === "v" && source) setVideo(!video);
    else return;
    e.preventDefault();
  }

  return (
    <div ref={root} tabIndex={-1} role="dialog" aria-label="Reconstruction" onKeyDown={press}
      // The keys work again after anything is clicked.
      onClick={e => { if (e.detail > 0 && !(e.target as HTMLElement).closest("select,input,label")) focus(); }}
      className="no-print screen z-30 flex flex-col gap-3 bg-bg p-3 outline-none max-lg:gap-2 max-lg:p-2">
      <header className="match-head flex-wrap">
        <button className="tool icon-only" onClick={() => onClose(cursor.current)} aria-label="Back to video" title="Back to the video (Esc)"><Icon name="back" size={18} /></button>
        <div className="match-title">
          <h1 className="truncate text-[15px] font-semibold leading-tight">Reconstruction</h1>
          <p className="truncate text-xs leading-tight text-dim">
            <span className="status-dot" data-state={problem ? "failed" : making || waiting ? "running" : "done"} aria-hidden="true" />{name}
          </p>
        </div>
        <div className="tools" role="group" aria-label="Which rally">
          <button className="tool icon-only" aria-label="Previous rally" title="Previous rally" disabled={!index && !back} onClick={() => (index ? change(index - 1) : back?.())}><Icon name="back" size={16} /></button>
          <select className="picker max-w-64" aria-label="Rally" value={index} onChange={e => { change(+e.target.value); focus(); }}>
            {live.map((r, i) => <option key={i} value={i}>Rally {r.number} · {at(r.from_ms)} · {r.won ? `${team(r.won)} won` : "Winner unknown"}</option>)}
          </select>
          <button className="tool icon-only" aria-label="Next rally" title="Next rally" disabled={index === live.length - 1 && !onward} onClick={() => (index < live.length - 1 ? change(index + 1) : onward?.())}><span className="rotate-180"><Icon name="back" size={16} /></span></button>
        </div>
        <div className="tools views" role="group" aria-label="Where to watch from">
          {VIEWS.filter(([v]) => v !== "filmed" || data?.lens).map(([v, label, icon, title]) =>
            <Tool key={v} icon={icon} title={`${label}: ${title}`} aria-pressed={shown === v}
              disabled={v === "first" && !listed.length} onClick={() => choose(v)}>{label}</Tool>)}
        </div>
        <button className="tool icon-only ml-auto" aria-label="Side panel" title={panel ? "Hide the side panel" : "Show the side panel"} aria-pressed={!!panel}
          onClick={() => setPanel(panel ? null : lastPanel.current)}>
          <Icon name="panel" size={18} />
        </button>
      </header>

      <div className="flex min-h-0 flex-1 gap-3 max-lg:gap-2">
        <div className="stage" data-steer="view" data-steered={!!steered}>
          {steered && !outOfSight && <MoveHint low key={String(shown === "first")}>
            {shown === "first" ? "Drag or arrows to look around · Reset looks ahead again · Esc to stop"
              : "W A S D to move · Space up, Ctrl down · Shift to go faster · drag or arrows to look · scroll forward and back · Esc to stop"}
          </MoveHint>}
          <canvas ref={canvas} tabIndex={0} aria-label="The rally in 3D. Enter to move about in it" onKeyDown={e => { if (e.key === "Enter") setSteered("view"); }}
            className="absolute inset-0 size-full cursor-grab touch-none outline-none active:cursor-grabbing" />
          {score && <TeamSides.Provider value={NO_SIDES}><Score at={scoreAt(rallies, ms, from.score)} /></TeamSides.Provider>}
          {problem ? <div className="glass absolute inset-x-0 top-14 mx-auto grid w-fit max-w-[90%] justify-items-center gap-2 rounded-xl px-5 py-4 text-center text-sm" role="alert">
            {problem}
            {graphics && failure && <button className="button primary" onClick={async () => {
              setFailure("");
              await api.reconstructionRetry(id, start, end).catch(() => {});
              setReload(n => n + 1);
            }}>Try again</button>}
          </div> : (making || waiting) && <div className="glass pointer-events-none absolute inset-x-0 top-14 mx-auto grid w-fit min-w-72 gap-2 rounded-xl px-5 py-3 text-sm" role="status">
            {making ? stage : "Loading…"}
            {making && <div className="h-1.5 overflow-hidden rounded-full bg-white/20">
              <div className="h-full rounded-full bg-accent transition-[width]" style={{ width: Math.round(portion * 100) + "%" }} />
            </div>}
            {making && <span className="text-xs text-white/70">Made once from the video, then kept.</span>}
          </div>}
          {outOfSight ? <button className="button primary absolute bottom-4 left-1/2 -translate-x-1/2" onClick={() => {
            const t = sighting();
            if (t != null) seek(t);
          }}>{followed?.name} is out of the camera's view · Jump to when they're seen</button>
            : !steered && shown === "free" && !problem && <p className="glass pointer-events-none absolute right-3 bottom-3 rounded-lg px-3 py-1.5 text-xs">Click the view to move about</p>}
          {video && source && <video ref={film} src={api.url(source)} muted playsInline preload="auto" aria-label="The video at this moment"
            className="absolute bottom-3 left-3 w-[min(34%,30rem)] rounded-lg border border-white/30 bg-black shadow-lg" />}
        </div>

        {panel && <div className="side">
          <div className="side-tabs" role="group" aria-label="Side panel shows">
            {PANELS.map(([p, label]) => <button key={p} aria-pressed={panel === p} onClick={() => setPanel(p)}>{label}</button>)}
          </div>
          {panel === "rallies" && <aside className="side-body" aria-label="Rallies in this match">
            <ol ref={list} className="rows" aria-label="Rallies">
              {live.map((r, i) => <li key={r.from_ms} className="row flex items-center gap-1" aria-current={i === index}>
                <button className="flex min-w-0 flex-1 cursor-pointer items-center gap-1 text-left" onClick={() => change(i)} aria-label={`Rally ${r.number} at ${at(r.from_ms)}`}>
                  <span className="w-[50px] flex-none pl-[9px] text-xs text-dim">{at(r.from_ms)}</span>
                  <span className="row-main truncate">
                    Rally {r.number}
                    <span className="block truncate text-xs text-dim">{r.won ? <><Mark team={r.won} />{team(r.won)} won</> : "Winner unknown"}</span>
                  </span>
                  <span className="row-score">
                    <span className={r.won === 1 ? "font-semibold text-text" : ""}>{r.score[0]}</span>–<span className={r.won === 2 ? "font-semibold text-text" : ""}>{r.score[1]}</span>
                  </span>
                </button>
              </li>)}
            </ol>
          </aside>}
          {panel === "actions" && <aside className="side-body" aria-label="Actions in this rally">
            <ol className="rows" aria-label="Actions">
              {touches.map((t, i) => <li key={t.t_ms + "-" + t.person} className={`row flex items-center ${i > latest ? "opacity-55" : ""}`} aria-current={i === latest}>
                <button className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 py-1.5 pr-1 text-left" onClick={() => { seek(t.t_ms); if (t.by) pickOut(t.person); }}
                  aria-label={`${actionName(t.action)} at ${at(t.t_ms, true)}`}>
                  <span className="w-11 shrink-0 pl-2 text-xs text-dim">{at(t.t_ms)}</span>
                  <span className="w-[4.5rem] shrink-0 font-medium">{actionName(t.action)}</span>
                  <span className="min-w-0 flex-1 truncate">{!!t.by?.team && <Mark team={t.by.team} />}{t.by?.name ?? "unknown"}</span>
                </button>
              </li>)}
              {!touches.length && <li className="p-2 text-xs text-dim">{data ? "No touches were found in this rally." : "Loading…"}</li>}
            </ol>
          </aside>}
          {panel === "players" && <aside className="side-body" aria-label="Players in this rally">
            <div className="rows">
              {sides.map(([n, side]) => <section key={n} className="mb-3">
                <h2 className="mb-1 flex items-center px-2 text-xs font-semibold text-dim">{n ? <><Mark team={n} />{team(n)}</> : "No team"}</h2>
                <ul>
                  {side.map(m => <li key={m.person} className="row flex items-center" aria-current={m.person === (shown === "first" ? follow : selected)}>
                    <button className="row-main truncate pl-2" onClick={() => pickOut(m.person)}>{m.name}</button>
                    <button className="row-add" aria-label={`See as ${m.name}`} title={`See the rally through ${m.name}'s eyes`} onClick={() => seeAs(m.person)}><Icon name="eye" size={15} /></button>
                  </li>)}
                </ul>
              </section>)}
              {!listed.length && <p className="p-2 text-xs text-dim">{empty}</p>}
            </div>
          </aside>}
          {panel === "bodies" && <aside className="side-body text-sm" aria-label="Bodies">
            <div className="rows">
              <div className="review mb-4">
                <label className="flex flex-col gap-2 font-medium">
                  Build a player from footage
                  <select className="picker" disabled={!data?.lens} value={matched ?? ""} onChange={e => {
                    const person = e.target.value === "" ? null : Number(e.target.value);
                    setFit({});
                    setChoice(person != null && data?.lens ? { person, lens: data.lens, light: lightOf(data) } : null);
                    setSelected(person);
                  }}>
                    <option value="">Use avatars for everyone</option>
                    {matched != null && !subject && <option value={matched}>Player {matched} (absent this rally)</option>}
                    {listed.filter(m => m.person > 0 && m.person < UNNAMED).map(m => <option key={m.person} value={m.person}>{m.name}</option>)}
                  </select>
                </label>
                <p className="mt-2 text-xs text-dim" role="status">
                  {!choice ? "Choose a tracked player to build their body and clothing from the full match. The result follows them across rallies."
                    : fit.error ? fit.error
                    : !fit.recording ? fit.status
                    : `Built from ${fit.recording.views} video ${fit.recording.views === 1 ? "frame" : "frames"}. ${fit.recording.faces > 1
                        ? `Combined ${fit.recording.faces} views of the face. ` : ""}${fit.recording.restored
                        ? "AI restoration estimates facial details. " : ""}Depth and hidden details are approximate.`}
                </p>
                {subject && fit.recording &&
                  <button className="button mt-2" onClick={() => {
                    seek(sighting(subject.person) ?? cursor.current);
                    scene.current?.closeUp(subject.person, cursor.current);
                  }}>Inspect player up close</button>}
              </div>
              {listed.length ? <>
                <p className="mb-3 text-xs text-dim">Avatar choices apply to the other players.</p>
                <BodyRow name="Everyone" chosen={looks.everyone ?? DEFAULT_BODY} pick={look => dress(null, look)} />
                {listed.filter(m => m.person < UNNAMED && m.person !== matched).map(m => <BodyRow key={m.person} name={m.name} tint={m.tint}
                  chosen={looks.people[m.person] ?? null} pick={look => dress(m.person, look)} />)}
              </> : <p className="text-xs text-dim">{empty}</p>}
            </div>
          </aside>}
        </div>}
      </div>

      <div className="deck">
        <div className="lanes" role="group" aria-label="Touches in this rally">
          {touches.map(t => <button key={t.t_ms + "-" + t.person} tabIndex={-1} onClick={() => seek(t.t_ms)}
            className={`lane-rally -translate-x-1/2 ${t.by?.team === 1 ? "bg-team1" : t.by?.team === 2 ? "bg-team2" : "bg-dim"}`}
            style={{
              left: (t.t_ms - start) / Math.max(1, end - 1 - start) * 100 + "%", width: 10,
              top: t.by?.team === 2 ? "calc(50% + 1px)" : 0, height: t.by?.team ? "calc(50% - 1px)" : "100%",
            }}
            title={`${actionName(t.action)}, ${at(t.t_ms, true)}: ${t.by?.name ?? "unknown"}`}
            aria-label={`Go to the ${actionName(t.action).toLowerCase()} at ${at(t.t_ms, true)}`} />)}
        </div>
        <Slider.Root className="scrub" min={start} max={end - 1} step={1} value={[Math.floor(ms)]} onValueChange={([t]) => seek(t)}>
          <Slider.Track className="scrub-track"><Slider.Range className="absolute h-full rounded-full bg-accent" /></Slider.Track>
          <Slider.Thumb className="scrub-thumb with-line" aria-label="Rally time" />
        </Slider.Root>

        <div className="controls">
          <div className="controls-part">
            <span className="mr-1 whitespace-nowrap text-sm font-medium">{at(ms, true)} <span className="font-normal text-dim">/ {at(end)}</span></span>
            <select className="picker" aria-label="Playback speed" title="Speed ([ and ])" value={speed} onChange={e => { setSpeed(+e.target.value); focus(); }}>
              {SPEEDS.map(x => <option key={x} value={x}>{x}×</option>)}
            </select>
            <Toggle icon="loop" label="Loop" shortcut="L" on={loop} set={setLoop} />
          </div>
          <div className="controls-part">
            <button className="tool icon-only" onClick={() => step(-1)} aria-label="Previous frame" title="Back one picture (,)"><Icon name="previous" size={18} /></button>
            <button className="play" onClick={toggle} aria-label={playing ? "Pause" : "Play"} title={playing ? "Pause (Space)" : "Play (Space)"}><Icon name={playing ? "pause" : "play"} size={22} /></button>
            <button className="tool icon-only" onClick={() => step(1)} aria-label="Next frame" title="Forward one picture (.)"><Icon name="next" size={18} /></button>
          </div>
          <div className="controls-part justify-end">
            {shown === "first" ? <>
              <select aria-label="View as player" title="Whose eyes to see through" className="picker min-w-0 max-w-44" value={follow ?? ""} onChange={e => { seeAs(+e.target.value); focus(); }}>
                {sides.map(([n, side]) =>
                  <optgroup key={n} label={n ? team(n) : "No team"}>{side.map(m => <option key={m.person} value={m.person}>{m.name}</option>)}</optgroup>)}
              </select>
              <Toggle icon="ball" label="Eyes on the ball" shortcut="B" on={options.eyes} set={set("eyes")} />
            </> : picked && <Tool icon="eye" title={`See the rally through ${picked.name}'s eyes`} onClick={() => seeAs(picked.person)}>See as {picked.name}</Tool>}
            <Tool icon="frame" title="Put the view back where it started" onClick={() => scene.current?.reset()}>Reset</Tool>
            <div className="toggles" role="group" aria-label="Shown in 3D">
              <Toggle icon="tag" label="Names" shortcut="N" on={options.names} set={set("names")} />
              <Toggle icon="trail" label="Ball trail" shortcut="T" on={options.trail} set={set("trail")} />
              <Toggle icon="score" label="Score" shortcut="P" on={score} set={setScore} />
              <Toggle icon="matches" label="Video" shortcut="V" on={video} set={setVideo} disabled={!source} />
            </div>
          </div>
        </div>
      </div>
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
