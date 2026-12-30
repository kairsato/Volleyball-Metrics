/** Predictive insights: one play looked at closely, from the ball struck over
 *  the net to the attack. The video with each player's skeleton over them,
 *  the play recreated in 3D, and in gold a better play worked out touch by
 *  touch from the one before it as it really was: where the receiver could
 *  best have met this serve, the setter this pass, the hitter this set; and
 *  the open court past the other side from where it was hit. */
import * as Slider from "@radix-ui/react-slider";
import * as Switch from "@radix-ui/react-switch";
import { useEffect, useMemo, useRef, useState } from "react";
import { Color, SRGBColorSpace } from "three";
import { api } from "./api";
import type { Aim } from "./bindings/Aim";
import type { Actor } from "./bindings/Actor";
import type { Body } from "./bindings/Body";
import type { Building } from "./bindings/Building";
import type { Check } from "./bindings/Check";
import type { Lens } from "./bindings/Lens";
import type { Play } from "./bindings/Play";
import type { PlanStep } from "./bindings/PlanStep";
import type { Trait } from "./bindings/Trait";
import type { PlayItem } from "./bindings/PlayItem";
import type { SetterView } from "./bindings/SetterView";
import type { Stat } from "./bindings/Stat";
import type { Study } from "./bindings/Study";
import { Choice, MoveHint } from "./controls";
import { clock } from "./format";
import { Icon, type IconName } from "./icons";
import type { PlayRef } from "./plays";
import { rolled, steering, steers, useSteered } from "./steer";
import { TEAM_COLOURS, useIgnored, useTeamName } from "./teams";
import { DEFAULT_BODY } from "./reconstruction/avatars";
import { AttackGraphs } from "./setter/Graphs";
import { Judged, Numbers, Points, Score, Tally, Versus } from "./setter/Judged";
import LayoutsOf from "./setter/Layouts";
import { fixesOf, scoreOf, scoresOf, weakest } from "./setter/insight";
import { ballSeen, ballSpeed, flights, flying, spans, touchAt, type Cover, type Touch } from "./setter/moments";
import { BONES, bodyAt, framing, LEFT, seen, viewOf, wholeOf, zoomed, type P3, type Point, type Zoom } from "./setter/picture";
import { GOLD, studio, THEIRS, type Dressed, type Look, type Role, type Shown, type Tab } from "./setter/scene";
import { pace, said } from "./units";

const TABS: [Tab, string][] = [["overview", "Overview"], ["receive", "Receive"], ["set", "Set"], ["attack", "Attack"]];
const ROLE_OF: Record<Exclude<Tab, "overview">, Role> = { receive: "receiver", set: "setter", attack: "hitter" };
const TAB_OF: Record<Role, Tab> = { receiver: "receive", setter: "set", hitter: "attack" };
const AIMS: [Aim, string][] = [
  ["auto", "Where it went"],
  ["outside", "Outside (left front)"],
  ["middle", "Middle, quick"],
  ["highmiddle", "Middle, high"],
  ["opposite", "Opposite (right front)"],
  ["back", "Back row (pipe)"],
];
const AIM_NAME: Record<Aim, string> = {
  auto: "where it went", outside: "the outside hitter", middle: "a quick to the middle", highmiddle: "a high ball to the middle",
  opposite: "the opposite", back: "a back-row hitter",
};
const PLAYER: Record<Role, string> = { receiver: "Receiver's eyes", setter: "Setter's eyes", hitter: "Hitter's eyes" };
const LOOKS = (role: Role): [Look, string, string][] => [
  ["flight", "Side-on to the flight", "Parallel to the flight the ball is in: its peak in the middle, a player either side, with its heights"],
  ["baseline", "Behind the end line", "From behind the team's end line, just above the net's height"],
  ["behind", "Behind the player", "From behind the player, looking along their touch"],
  ["side", "Beside the player", "From the side, across the line of the touch"],
  ["front", "In front of the player", "Facing the player"],
  ["above", "Above", "From overhead, the net across the picture"],
  ["first", PLAYER[role], "Through the player's eyes, following the ball"],
  ["blocker", "Opposing blocker", "From the opposing middle blocker at the middle of the net, following the ball"],
  ["free", "Fly about", "Fly about: click the view, then W A S D, Space and Ctrl, with Shift to go faster"],
  ["filmed", "As filmed", "From where the camera stood"],
];
/** What the video shows, in the slider's order. */
type Frame = "whole" | "team" | "manual";
const FRAMES: [Frame, string, string][] = [
  ["whole", "Whole", "The whole picture"],
  ["team", "Team", "Close in on the team making this play"],
  ["manual", "Manual", "Yours to move: click the video, then W A S D, Space and Ctrl, with Shift to go faster, or drag and scroll"],
];
/** How much of the court the map shows, in the slider's order. */
const COVERS: [Cover, string, string][] = [
  ["auto", "Follow play", "Changes with the play: your side as the ball is set, the full court as it is received and attacked"],
  ["court", "Full court", "Both sides of the net, all the way through"],
  ["side", "Your side", "Only the side of the team making this play, all the way through"],
];
/** What the map shows for each touch while it follows the play. */
const FOLLOWING: Record<Touch, string> = {
  receive: "Following the play: the full court as the ball comes over and is received",
  set: "Following the play: your side as the ball is set",
  attack: "Following the play: the full court as the ball is attacked",
};
const STRUCK: Record<string, string> = { serve: "Serve", attack: "Attack", block: "Block" };

/** A kit colour as seen in the video, pale greys lifted towards white. */
function paint(colour: [number, number, number] | null, otherwise: string) {
  if (!colour) return new Color(otherwise);
  const out = new Color().setRGB(colour[0] / 255, colour[1] / 255, colour[2] / 255, SRGBColorSpace);
  const { s, l } = out.getHSL({ h: 0, s: 0, l: 0 }, SRGBColorSpace);
  return s < 0.2 && l > 0.45 ? out.lerp(new Color("#ffffff"), Math.min(0.6, (l - 0.45) * 1.6)) : out;
}

/** What can be shown on the video and in 3D, as on the match screen. */
const SHOWN: [keyof Shown, string, string, IconName][] = [
  ["better", "Better play", "In gold: where each touch could best be made from, and the pass, set and attack from there", "star"],
  ["skeleton", "Skeletons", "Their skeletons, over the video and in 3D: blue on their left, orange on their right", "players"],
  ["body", "Bodies", "Their bodies in 3D", "cube"],
  ["paths", "Flight", "The ball's real flight, in white", "trail"],
  ["zones", "Court cover", "As it is received, green is covered in time and red is not. As it is attacked, green is open and red is a defender's", "zones"],
];

const signed = (ms: number) => `${ms >= 0 ? "+" : "−"}${(Math.abs(ms) / 1000).toFixed(2)} s`;

const struckWord = (p: Play) => {
  const a = p.receive?.struck?.action;
  return a ? STRUCK[a] ?? "Free ball" : "Struck";
};

/** The moments to jump to in each part. */
function momentsOf(p: Play, tab: Tab): { name: string; t_ms: number }[] {
  const s = p.set, r = p.receive, a = p.attack;
  const out: { name: string; t_ms: number }[] = [];
  if (tab === "overview") {
    if (r?.struck) out.push({ name: struckWord(p), t_ms: r.struck.t_ms });
    if (r) out.push({ name: "Receive", t_ms: r.t_ms });
    out.push({ name: "Set", t_ms: s.t_ms });
    if (a) out.push({ name: "Attack", t_ms: a.t_ms });
    if (a?.landed_ms) out.push({ name: "Next touch", t_ms: a.landed_ms });
  } else if (tab === "receive" && r) {
    if (r.struck) out.push({ name: struckWord(p), t_ms: r.struck.t_ms });
    out.push(...r.steps.filter(x => x.title !== "Struck").map(x => ({ name: `Better: ${x.title}`, t_ms: x.t_ms })));
    out.push({ name: "Receive", t_ms: r.t_ms });
  } else if (tab === "attack" && a) {
    out.push({ name: "Set", t_ms: s.t_ms });
    out.push(...s.scene.steps.filter(x => ["Hitter off", "Approach"].includes(x.title)).map(x => ({ name: `Better: ${x.title}`, t_ms: x.t_ms })));
    out.push({ name: "Hit", t_ms: a.t_ms });
    if (a.landed_ms) out.push({ name: "Next touch", t_ms: a.landed_ms });
  } else out.push(...s.moments);
  // Only those in the part being shown: one outside it can't be jumped to.
  const { from, to } = spans(p)[tab];
  return out.filter(m => m.t_ms >= from && m.t_ms <= to).sort((x, y) => x.t_ms - y.t_ms);
}

/** What someone who hasn't been read yet wears, standing in a made-up stance. */
const STAND_IN = "#59626f";

/** A picture of the play: three side by side where they fit. */
const PANE = "stage h-[46vh] min-h-72 w-full !flex-none !bg-[#0e141d]";

/** One of the three, its name over it and what it shows under it. */
const WINDOW = "flex min-w-0 flex-[1_1_24rem] flex-col gap-1.5";
const UNDER = "flex min-h-9 flex-wrap items-center justify-center gap-2";

const kitOf = (body: Body, tint: string) => ({
  shirt: paint(body.shirt, tint), shorts: paint(body.shorts, "#1d222b"), hair: paint(body.hair, "#2a1d14"),
});

const rolesOf = (item: PlayItem, name: string): Role[] =>
  ([["receiver", item.receiver], ["setter", item.setter], ["hitter", item.hitter]] as [Role, Actor | null][])
    .filter(([, a]) => a?.name === name).map(([r]) => r);

export default function Insights({ plays: every, start, tab: opening, player, onClose }: {
  plays: PlayRef[]; start: number; tab: Tab; player?: string | null;
  /** Closes it, when it is over another screen; without one it is part of the page. */
  onClose?: () => void;
}) {
  const teamName = useTeamName();
  const { ignored, only } = useIgnored();
  // Whose plays to go through: everyone's, or those one player took part in.
  const names = useMemo(() => [...new Set(every.flatMap(p => [p.setter, p.receiver, p.hitter].filter((a): a is Actor => !!a && !ignored(a.team)).map(a => a.name)))]
    .sort((a, b) => a.localeCompare(b, undefined, { numeric: true })), [every]);
  const [who, setWho] = useState<string | null>(player ?? null);
  const plays = useMemo(() => (who == null ? every : every.filter(p => rolesOf(p, who).length > 0)), [every, who]);
  const [index, setIndex] = useState(() => {
    if (player == null) return start;
    const wanted = every[start];
    const i = every.filter(p => rolesOf(p, player).length > 0).findIndex(p => p === wanted);
    return Math.max(0, i);
  });
  const item = plays[Math.min(index, plays.length - 1)] ?? every[0];
  const [tab, setTab] = useState<Tab>(opening);
  const [aim, setAim] = useState<Aim>("auto");
  const [data, setData] = useState<SetterView | null>(null);
  const [progress, setProgress] = useState<Building | null>(null);
  const [failure, setFailure] = useState("");
  const [reload, setReload] = useState(0);
  const [src, setSrc] = useState<string | null>(null);
  const [graphics, setGraphics] = useState(true);
  const [ms, setMs] = useState(item.t_ms);
  const cursor = useRef(item.t_ms);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(0.25);
  const [loop, setLoop] = useState(true);
  const [shown, setShown] = useState<Shown>({ body: true, skeleton: false, better: false, paths: true, zones: true });
  const [look, setLook] = useState<Look>("flight");
  const [cover, setCover] = useState<Cover>("auto");
  const [moved, setMoved] = useState(false);
  const [frame, setFrame] = useState<Frame>("team");
  /** The window the keys move: the video or the 3D view, once clicked, until somewhere else is. */
  const [steered, setSteered] = useSteered();
  const [chosen, setChosen] = useState<string | null>(null);
  const above = useRef<HTMLCanvasElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const scene = useRef<ReturnType<typeof studio> | null>(null);
  const film = useRef<HTMLVideoElement>(null);
  const play = data?.play ?? null;
  const parts = useMemo(() => (play ? spans(play) : null), [play]);
  const part = parts?.[tab] ?? { from: item.t_ms - 1500, to: item.t_ms + 1500, at: item.t_ms, name: "the set" };
  const range = useMemo<[number, number]>(() => [part.from, part.to], [part.from, part.to]);
  const where = useRef(range);
  where.current = range;
  // The touch being made now, for the map; and the one the other is of.
  const now: Touch = play ? touchAt(play, ms) : "receive";
  const role: Role = ROLE_OF[tab === "overview" ? now : tab];
  const covering = cover === "auto" ? FOLLOWING[now] : COVERS.find(c => c[0] === cover)![2];

  // Each part starts from the touch before it.
  const started = useRef("");
  useEffect(() => {
    if (!play) return;
    const key = `${item.video}-${play.set.t_ms}-${play.set.person}-${tab}`;
    if (started.current === key) return;
    started.current = key;
    cursor.current = range[0];
    setMs(range[0]);
  }, [play, range, item.video, tab]);

  // The play, read again whenever it changes or something more has been made.
  useEffect(() => {
    let live = true;
    api.setterStudy(item.video, item.t_ms, item.setter.person, aim).then(
      next => {
        if (!live) return;
        setData(next);
        if (!next.building) setProgress(null);
      },
      error => live && setFailure(String(error)),
    );
    return () => { live = false; };
  }, [item.video, item.t_ms, item.setter.person, aim, reload]);

  // While the players or the hall are being made, watch how far it has got.
  useEffect(() => {
    if (!data?.building) return;
    let live = true, timer = 0;
    const had = !!data.play;
    let stage: string | null = null;
    async function ask() {
      try {
        const next = await api.setterProgress(item.video, item.t_ms, item.setter.person);
        if (!live) return;
        setProgress(next);
        if (next.failed) return setFailure(next.failed);
        // The setter is read first: show the play as soon as it is, then again as each more comes.
        const further = !!next.stage && (had ? stage != null && next.stage !== stage : next.stage !== "setter");
        stage = next.stage || stage;
        if (!next.building || further) return setReload(n => n + 1);
        timer = window.setTimeout(ask, 700);
      } catch (error) {
        if (live) setFailure(String(error));
      }
    }
    timer = window.setTimeout(ask, 300);
    return () => { live = false; window.clearTimeout(timer); };
  }, [data, item.video, item.t_ms, item.setter.person]);

  useEffect(() => {
    api.playback(item.video).then(p => setSrc(p.path), () => setSrc(null));
  }, [item.video]);

  useEffect(() => {
    try {
      scene.current = studio({ directed: above.current!, own: canvas.current! }, {
        lost: () => setGraphics(false),
        failed: error => setFailure(String(error)),
        moved: () => setMoved(true),
        flown: () => setLook("free"),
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
    if (!data) return;
    scene.current?.setMatch(data.lens, data.net_m);
    const p = data.play;
    if (!p) return;
    const team = data.setter.team;
    scene.current?.setPlay(p, (who): Dressed => {
      const actor = data.everyone.find(a => a.person === who.person);
      // Someone unnamed plays for whichever team has their end.
      const side = actor?.team || (team ? (who.side === p.set.side ? team : 3 - team) : 0);
      return { look: actor?.look ?? DEFAULT_BODY, kit: kitOf(who.body, who.read ? TEAM_COLOURS[side - 1] ?? "#c9d0da" : STAND_IN) };
    });
  }, [data]);

  const stamp = data?.hall?.stamp;
  useEffect(() => {
    if (data) scene.current?.setHall(data.hall);
    // The hall only changes when made again, which changes its stamp.
  }, [item.video, stamp, !data?.play]);

  useEffect(() => { scene.current?.show(shown); }, [shown]);
  useEffect(() => { scene.current?.setTab(tab); }, [tab]);
  useEffect(() => { scene.current?.setCover(cover); }, [cover]);
  useEffect(() => { scene.current?.steer(steered === "view"); }, [steered]);
  useEffect(() => { scene.current?.look(look); setMoved(false); }, [look, tab, data?.play?.set.t_ms]);

  // The clock: playing moves it on, and the video and 3D follow it.
  useEffect(() => {
    let last = performance.now(), request = 0;
    function tick(now: number) {
      const dt = Math.max(0, now - last);
      last = now;
      const [from, to] = where.current;
      if (playing) {
        let next = cursor.current + dt * speed;
        if (next >= to) {
          if (loop) next = from;
          else {
            next = to;
            setPlaying(false);
          }
        }
        cursor.current = next;
        setMs(next);
      }
      scene.current?.frame(cursor.current);
      const clip = film.current;
      if (clip && clip.readyState >= 1) {
        const at = cursor.current / 1000;
        if (playing) {
          clip.playbackRate = speed;
          if (clip.paused) clip.play().catch(() => {});
          if (Math.abs(clip.currentTime - at) > 0.12) clip.currentTime = at;
        } else {
          if (!clip.paused) clip.pause();
          if (Math.abs(clip.currentTime - at) > 0.004 && !clip.seeking) clip.currentTime = at;
        }
      }
      request = requestAnimationFrame(tick);
    }
    request = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(request);
  }, [playing, speed, loop]);

  function seek(to: number) {
    cursor.current = Math.min(range[1], Math.max(range[0], to));
    setMs(cursor.current);
    setPlaying(false);
  }
  /** Plays and pauses; from the end, again from the start. */
  function toggle() {
    if (!play) return;
    if (!playing && cursor.current >= range[1] - 1) seek(range[0]);
    setPlaying(!playing);
  }
  function step(by: number) {
    seek(cursor.current + by * (1000 / 60));
  }
  function reset(next: PlayItem) {
    setPlaying(false);
    setData(null);
    setProgress(null);
    setFailure("");
    setChosen(null);
    cursor.current = next.t_ms;
    setMs(next.t_ms);
  }
  /** One player's plays, starting from the one showing if they were in it, on their part of it. */
  function choose(name: string | null) {
    const list = name == null ? every : every.filter(p => rolesOf(p, name).length > 0);
    if (!list.length) return;
    const here = list.findIndex(p => p.video === item.video && p.t_ms === item.t_ms);
    setWho(name);
    if (name != null) {
      const role = rolesOf(list[Math.max(0, here)], name)[0];
      if (role) setTab(TAB_OF[role]);
    }
    if (here >= 0) {
      setIndex(here);
      return;
    }
    setIndex(0);
    reset(list[0]);
  }
  function go(to: number) {
    if (!plays[to] || to === index) return;
    setIndex(to);
    reset(plays[to]);
    if (who != null) {
      const role = rolesOf(plays[to], who)[0];
      if (role) setTab(TAB_OF[role]);
    }
  }
  function open(next: Tab) {
    setTab(next);
    setChosen(null);
    setPlaying(false);
  }

  // Keys: space plays, , and . step, Esc closes; arrows up and down change play.
  // Space presses a button reached with Tab; after a click it plays, as on the match screen.
  const tabbed = useRef(false);
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (e.key === "Tab") tabbed.current = true;
      const on = (e.target as HTMLElement).tagName;
      if (e.key === "Escape" && steered) setSteered(null);
      else if (e.key === "Escape") {
        // As part of a page, Escape is for the page.
        if (!onClose) return;
        onClose();
      } else if (steered && steers(e)) return e.stopPropagation();
      else if (on === "SELECT" || on === "INPUT" || on === "TEXTAREA") return;
      else if (e.key === " " && on === "SUMMARY") return;
      else if (e.key === " " && !(on === "BUTTON" && tabbed.current)) toggle();
      else if (e.key === "," || e.key === "ArrowLeft") step(-1);
      else if (e.key === "." || e.key === "ArrowRight") step(1);
      else if (e.key === "ArrowUp") go(index - 1);
      else if (e.key === "ArrowDown") go(index + 1);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    const point = () => { tabbed.current = false; };
    window.addEventListener("keydown", press, true);
    window.addEventListener("pointerdown", point, true);
    return () => {
      window.removeEventListener("keydown", press, true);
      window.removeEventListener("pointerdown", point, true);
    };
  });

  const problem = !graphics ? "3D graphics are unavailable. Enable WebGL 2 or update the graphics driver, then open this again."
    : failure || data?.problem || "";
  const reading = !!data?.building && !play && !failure;
  const coming = !!data?.building && !!play && !failure;
  const portion = progress?.total ? progress.done / progress.total : 0;
  const stage = progress?.held ? "Waiting for the analysis to finish…"
    : progress?.stage === "hall" ? "Recreating the hall from the video…"
    : progress?.stage === "setter" ? "Reading the setter at every picture from the pass…"
    : progress?.stage === "hitter" ? "Reading the hitter through their attack…"
    : progress?.stage === "receiver" ? "Reading the receiver from the serve…"
    : progress?.stage === "bodies" ? "Reading everyone else on court…" : "Preparing…";
  const checks: Check[] = !play ? [] : tab === "receive" ? play.receive?.checks ?? [] : tab === "attack" ? play.attack?.checks ?? [] : tab === "set" ? play.set.checks : [];
  const check = checks.find(c => c.key === chosen) ?? null;
  const score = tab === "overview" ? null : scoreOf(tab, checks);
  const missing = play && ((tab === "receive" && !play.receive) || (tab === "attack" && !play.attack));
  const actorName = (r: Role) => (r === "setter" ? data?.setter : r === "hitter" ? data?.hitter : data?.receiver)?.name
    ?? (r === "setter" ? item.setter : r === "hitter" ? item.hitter : item.receiver)?.name ?? null;

  return (
    <div role={onClose ? "dialog" : "region"} aria-label="Predictive insights"
      className={`no-print flex flex-col gap-3 ${onClose ? "screen z-40 overflow-auto bg-bg p-4" : ""}`}>
      <header className="flex flex-wrap items-center gap-2">
        <div className="mr-auto min-w-0">
          {onClose ? <h1 className="title">Predictive insights</h1> : <h2 className="heading">Predictive insights</h2>}
          <p className="truncate text-xs text-dim">
            {item.videoName} {clock(item.t_ms / 1000)} · {[item.receiver?.name, item.setter.name, item.hitter?.name].filter(Boolean).join(" → ")}
          </p>
        </div>
        {names.length > 1 && (
          <select className="picker" value={who ?? ""} onChange={e => choose(e.target.value || null)} aria-label="Whose plays" title="Whose plays">
            <option value="">{only ? teamName(only) : "Everyone"} ({every.length} plays)</option>
            {names.map(n => <option key={n} value={n}>{n} ({every.filter(p => rolesOf(p, n).length > 0).length})</option>)}
          </select>
        )}
        <div className="flex items-center">
          <button className="tool icon-only" onClick={() => go(index - 1)} disabled={index === 0} aria-label="Previous play" title="Previous play (↑)"><Icon name="back" /></button>
          <span className="px-1 text-sm font-medium">{index + 1} of {plays.length}</span>
          <button className="tool icon-only" onClick={() => go(index + 1)} disabled={index + 1 >= plays.length} aria-label="Next play" title="Next play (↓)"><span className="flex rotate-180"><Icon name="back" /></span></button>
        </div>
        {onClose && <button className="button primary" onClick={onClose} title="Close (Esc)">Close</button>}
      </header>

      <div className="flex flex-wrap items-center gap-2">
        <div role="tablist" aria-label="Parts of the play" className="tabs">
          {TABS.map(([t, name]) => {
            const person = t === "overview" ? null : actorName(ROLE_OF[t]);
            return (
              <button key={t} role="tab" className="tab" aria-selected={tab === t} onClick={() => open(t)}>
                {name}{person && <span className="text-xs font-normal text-dim"> · {person}</span>}
              </button>
            );
          })}
        </div>
        {tab === "set" && (
          <label className="ml-auto flex items-center gap-2 text-sm">
            <span className="whitespace-nowrap text-dim">Judge as a set for</span>
            <select className="picker" value={aim} onChange={e => setAim(e.target.value as Aim)}>
              {AIMS.map(([a, name]) => <option key={a} value={a}>{a === "auto" && play ? `${name}: ${AIM_NAME[play.set.auto]}` : name}</option>)}
            </select>
          </label>
        )}
      </div>

      {problem && (
        <div className="notice flex flex-wrap items-center gap-3" role="alert">
          <span className="mr-auto">{problem}</span>
          {graphics && failure && (
            <button className="button primary" onClick={async () => {
              setFailure("");
              await api.setterRetry(item.video, item.t_ms, item.setter.person).catch(() => {});
              setReload(n => n + 1);
            }}>Try again</button>
          )}
        </div>
      )}

      <div className="flex flex-wrap gap-3">
        <section className={WINDOW} aria-label="The map">
          <h2 className="heading">Map</h2>
          <div className={PANE}>
            <canvas ref={above} role="img" aria-label={`The court from above. ${covering}`} className="absolute inset-0 size-full" />
          </div>
          <div className={UNDER}><Choice name="How much of the court the map shows" stops={COVERS} value={cover} choose={setCover} /></div>
        </section>

        <section className={WINDOW} aria-label="The video">
          <h2 className="heading">The video</h2>
          <Picture src={src} play={play} tab={tab} lens={data?.lens ?? null} ms={ms} shown={shown} frame={frame} setFrame={setFrame} steered={steered === "video"} film={film} range={range} />
          <div className={UNDER}><Choice name="How much of the video is shown" stops={FRAMES} value={frame} choose={setFrame} /></div>
        </section>

        <section className={WINDOW} aria-label="The play in 3D">
          <h2 className="heading">Your view</h2>
          <div className={PANE} data-steer="view" data-steered={steered === "view"}>
            {steered === "view" ? <MoveHint>W A S D to move · Space up, Ctrl down · Shift to go faster · drag or arrows to look · Esc to stop</MoveHint>
              : look === "free" && play && <p className="glass pointer-events-none absolute right-3 bottom-3 z-10 rounded-lg px-3 py-1.5 text-xs">Click the view to move about</p>}
            <canvas ref={canvas} tabIndex={0} aria-label="The play in 3D. Enter to move about in it" onKeyDown={e => { if (e.key === "Enter") setSteered("view"); }} className="absolute inset-0 size-full cursor-grab touch-none outline-none active:cursor-grabbing" />
            {(reading || !data) && !problem && (
              <div className="pointer-events-none absolute inset-x-3 top-4 glass mx-auto grid max-w-80 gap-2 rounded-xl px-5 py-3 text-sm" role="status">
                {reading ? stage : "Loading…"}
                {reading && (
                  <div className="h-1.5 overflow-hidden rounded-full bg-white/20">
                    <div className="h-full rounded-full bg-accent transition-[width]" style={{ width: Math.round(portion * 100) + "%" }} />
                  </div>
                )}
                {reading && <span className="text-xs text-white/70">Made once for this play, then kept.</span>}
              </div>
            )}
            {coming && (
              <div className="pointer-events-none absolute bottom-3 left-3 glass rounded-lg px-3 py-1.5 text-xs" role="status">
                {progress?.stage === "hall" ? `Recreating the hall from the video, ${Math.round(portion * 100)}%. A plain court until then.`
                  : progress?.stage === "hitter" ? `Reading the hitter, ${Math.round(portion * 100)}%. Shown once read.`
                  : progress?.stage === "receiver" ? `Reading the receiver, ${Math.round(portion * 100)}%. Shown once read.`
                  : progress?.stage === "bodies" ? `Reading everyone else on court, ${Math.round(portion * 100)}%. Those in grey stand in until then.` : stage}
              </div>
            )}
          </div>
          <div className={UNDER}>
            <select className="picker" value={look} onChange={e => setLook(e.target.value as Look)} aria-label="Seen from" title={LOOKS(role).find(l => l[0] === look)?.[2]}>
              {LOOKS(role).filter(([l]) => l !== "filmed" || data?.lens).map(([l, name]) => <option key={l} value={l}>{name}</option>)}
            </select>
            {moved && <button className="tool" onClick={() => { scene.current?.look(look); setMoved(false); }}><Icon name="undo" size={16} />Put back</button>}
          </div>
        </section>
      </div>

      <div className="deck">
        <Slider.Root className="scrub" min={range[0]} max={range[1]} step={1} value={[Math.min(range[1], Math.max(range[0], ms))]} onValueChange={([t]) => seek(t)}>
          <Slider.Track className="scrub-track"><Slider.Range className="absolute h-full rounded-full bg-accent" /></Slider.Track>
          <Slider.Thumb className="scrub-thumb" aria-label="Time through the play" />
        </Slider.Root>
        <div className="controls">
          <div className="controls-part">
            <span className="mr-1 whitespace-nowrap text-sm font-medium">{signed(ms - part.at)} <span className="font-normal text-dim">from {part.name}</span></span>
            <select className="picker" value={speed} onChange={e => setSpeed(Number(e.target.value))} aria-label="Speed" title="Speed">
              {SPEEDS.map(s => <option key={s} value={s}>{s}×</option>)}
            </select>
            <Toggle icon="loop" label="Loop" title="Loop" on={loop} set={setLoop} />
          </div>
          <div className="controls-part">
            <button className="tool icon-only" onClick={() => step(-1)} aria-label="Back a sixtieth of a second" title="Back a sixtieth of a second (,)"><Icon name="previous" /></button>
            <button className="play" onClick={toggle} disabled={!play} aria-label={playing ? "Pause" : "Play"} title={playing ? "Pause (Space)" : "Play (Space)"}><Icon name={playing ? "pause" : "play"} size={22} /></button>
            <button className="tool icon-only" onClick={() => step(1)} aria-label="On a sixtieth of a second" title="On a sixtieth of a second (.)"><Icon name="next" /></button>
          </div>
          <div className="controls-part justify-end">
            <div className="toggles named" role="group" aria-label="Shown on the video and in 3D">
              {SHOWN.map(([key, label, about, icon]) => (
                <Toggle key={key} icon={icon} label={label} title={about} on={shown[key]} set={on => setShown(had => ({ ...had, [key]: on }))} />
              ))}
            </div>
          </div>
        </div>
        {play && (
          <div className="mt-2.5 flex flex-wrap gap-1.5 border-t border-line pt-2.5" role="group" aria-label="Go to a moment">
            {momentsOf(play, tab).map(m => (
              <button key={m.name + m.t_ms} className="filter" aria-pressed={Math.abs(ms - m.t_ms) < 9} onClick={() => seek(m.t_ms)}>
                {m.name} {m.t_ms !== part.at && <span className="font-normal text-dim">{signed(m.t_ms - part.at)}</span>}
              </button>
            ))}
          </div>
        )}
      </div>

      {play && (
        <div className="flex flex-wrap items-start gap-3">
          {missing ? (
            <p className="card text-sm">{tab === "receive" ? "No receive was seen before this set: the play starts at the set." : "No attack was seen after this set."}</p>
          ) : tab === "overview" ? (
            <Overview play={play} name={actorName} open={open}>
              <LayoutsOf video={item.video} t_ms={item.t_ms} setter={item.setter.person} show={seek} />
            </Overview>
          ) : (
            <>
              <section className="flex min-w-0 flex-[2_1_32rem] flex-col gap-3" aria-label="What was checked">
                <h2 className="heading">
                  {tab === "receive" && `The receive${actorName("receiver") ? `, by ${actorName("receiver")}` : ""}`}
                  {tab === "set" && <>The set, judged as one for {AIM_NAME[play.set.aim]}
                    {play.set.aim !== play.set.auto && <span className="text-xs font-normal text-dim"> · it went nearest {AIM_NAME[play.set.auto]}</span>}</>}
                  {tab === "attack" && `The attack${actorName("hitter") ? `, by ${actorName("hitter")}` : ""}`}
                  {score && <span className="text-xs font-normal text-dim"> · {score.score} out of 100{score.rough && ", roughly"}</span>}
                </h2>
                {(() => {
                  const note = tab === "receive" ? play.receive?.note : tab === "attack" ? play.attack?.note : play.set.note;
                  return note ? <p className="card text-sm">{said(note)}</p> : null;
                })()}
                <Judged play={play} touch={tab} checks={checks} chosen={chosen} show={c => { setChosen(c.key); seek(c.at_ms); }}>
                  {tab === "attack" && <AttackGraphs play={play} ms={ms} seek={seek} />}
                </Judged>
                {check && <p className="text-xs text-dim">Showing “{check.title}” at {signed(Math.min(part.to, Math.max(part.from, check.at_ms)) - part.at)} from {part.name}.</p>}
              </section>
              <aside className="flex min-w-0 flex-[1_1_18rem] flex-col gap-3">
                <Versus play={play} touch={tab} />
                <Steps
                  title={tab === "receive" ? "The better receive, step by step" : tab === "attack" ? "The better attack, step by step" : "The better set, step by step"}
                  steps={tab === "receive" ? play.receive!.steps : tab === "attack" ? play.set.scene.steps.filter(s => ["Set", "Hitter off", "Approach", "Hit"].includes(s.title)) : play.set.scene.steps}
                  at={part.at} seek={seek}
                />
                <Fitted
                  who={actorName(tab === "receive" ? "receiver" : tab === "attack" ? "hitter" : "setter")}
                  fit={tab === "receive" ? play.receive!.fit : tab === "attack" ? play.set.hitter?.fit ?? [] : play.set.fit}
                />
                <Numbers play={play} touch={tab} />
                <HowJudged tab={tab} />
              </aside>
            </>
          )}
        </div>
      )}
    </div>
  );
}

const SPEEDS = [0.1, 0.25, 0.5, 1];

/** Something that is on or off, as on the match screen. */
function Toggle({ icon, label, title, on, set }: { icon: IconName; label: string; title: string; on: boolean; set: (on: boolean) => void }) {
  return (
    <Switch.Root className="toggle" checked={on} onCheckedChange={set} aria-label={label} title={title}>
      <Icon name={icon} size={16} /><span className="tool-label">{label}</span>
    </Switch.Root>
  );
}

function Steps({ title, steps, at, seek }: { title: string; steps: PlanStep[]; at: number; seek: (ms: number) => void }) {
  if (!steps.length) return null;
  return (
    <section className="card text-sm" aria-label={title}>
      <h2 className="heading">{title}</h2>
      <ol className="mt-1 flex flex-col gap-1.5">
        {steps.map(s => (
          <li key={s.title + s.t_ms} className="flex gap-2">
            <button className="filter shrink-0 self-start" onClick={() => seek(s.t_ms)} title="Show this moment">
              {signed(s.t_ms - at)}
            </button>
            <span><strong className="font-semibold">{s.title}.</strong> {said(s.text)}</span>
          </li>
        ))}
      </ol>
    </section>
  );
}

/** What of this player's own the better play is fitted to, and how it is known. */
function Fitted({ who, fit }: { who: string | null | undefined; fit: Trait[] }) {
  if (!fit.length) return null;
  const guessed = fit.some(t => !t.known);
  return (
    <section className="card text-sm" aria-label="What the better play is fitted to">
      <h2 className="heading">Fitted to {who || "this player"}</h2>
      <table className="data mt-1">
        <tbody>
          {fit.map(t => (
            <tr key={t.key}>
              <th scope="row" className="text-left font-medium">{t.name}</th>
              <td className="tabular-nums">{said(t.value)}</td>
              <td className="text-dim">{said(t.from)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="mt-2 text-xs text-dim">
        {guessed ? "Some of this wasn't seen in this match, so what is usual among those on this court is taken. " : ""}
        A height or standing reach given on the team's roster is used before anything read from the video.
      </p>
    </section>
  );
}

const PART_WORDS: Record<string, string> = { "Getting there": "getting there", "At the ball": "what was done at the ball", "Where it went": "where it went" };

/** Which touch to improve most, in a sentence. */
function Improve({ play, open }: { play: Play; open: (t: Tab) => void }) {
  const scores = scoresOf(play), low = weakest(scores);
  if (scores.every(s => s.rough)) return null;
  const known = (t: Touch, first = false) => <button className="link" onClick={() => open(t)}>{first ? "The" : "the"} {t}</button>;
  return (
    <section className="card text-sm" aria-label="What to improve most">
      <h2 className="heading">What to improve most</h2>
      {low ? (
        <p>
          {known(low.touch, true)}: {low.score} out of 100, held back most by {PART_WORDS[low.part]}.
          {low.level.length > 0 && <> About level with it: {low.level.map((t, i) => <span key={t}>{i > 0 && " and "}{known(t)}</span>)}.</>}
        </p>
      ) : <p>Every touch seen well enough to score went well. What is left to work on is under each.</p>}
    </section>
  );
}

/** The play at a glance: which touch to improve most, then each scored, with a few numbers. */
function Overview({ play, name, open, children }: { play: Play; name: (r: Role) => string | null; open: (t: Tab) => void; children: React.ReactNode }) {
  const low = weakest(scoresOf(play));
  const card = (t: Touch, title: string, who: string | null, stats: Stat[], checks: Check[], keys: string[]) => (
    <section className="card flex min-w-0 flex-[1_1_18rem] flex-col gap-2 text-sm" aria-label={title} style={low?.touch === t ? { borderColor: "color-mix(in srgb, var(--critical) 55%, var(--line))" } : undefined}>
      <div className="flex items-baseline gap-2">
        <h3 className="heading mr-auto">{title}{who && <span className="text-xs font-normal text-dim"> · {who}</span>}</h3>
        {low?.touch === t && <span className="chip shrink-0">Improve this most</span>}
        <button className="link shrink-0 text-sm" onClick={() => open(t)} aria-label={`Look closer at the ${title.toLowerCase()}`}>Look closer</button>
      </div>
      <Points scored={scoreOf(t, checks)} />
      <table className="data">
        <tbody>
          {stats.filter(s => keys.includes(s.key)).sort((a, b) => keys.indexOf(a.key) - keys.indexOf(b.key)).map(s => (
            <tr key={s.key}>
              <th scope="row" className="text-left font-medium">{s.name}</th>
              <td>{said(s.value)}</td>
              <td><Score score={s.score} /></td>
            </tr>
          ))}
        </tbody>
      </table>
      {checks.length > 0 && (
        <div className="mt-auto flex flex-col gap-1 border-t border-line pt-2">
          <p>{fixesOf(t, checks).length ? <>Work on first: <strong className="font-semibold">{fixesOf(t, checks)[0].title}</strong></> : "Nothing to fix."}</p>
          <Tally checks={checks} />
        </div>
      )}
    </section>
  );
  return (
    <div className="flex w-full flex-col gap-3">
      <Improve play={play} open={open} />
      <div className="flex flex-wrap gap-3">
        {play.receive && card("receive", "Receive", name("receiver"), play.receive.stats, play.receive.checks, ["speed", "received", "height", "went", "rating", "cover"])}
        {card("set", "Set", name("setter"), play.set_stats, play.set.checks, ["from", "ready", "speed", "apex", "tempo", "miss"])}
        {play.attack && card("attack", "Attack", name("hitter"), play.attack.stats, play.attack.checks, ["hit", "speed", "went", "open", "ideal_open"])}
      </div>
      <section className="card text-sm" aria-label="How the team stood">
        <h2 className="heading">As the ball came over</h2>
        <p>{said(play.summary)}</p>
      </section>
      {children}
    </div>
  );
}

/** Each player, as they were and as the better play has them, and when the better body shows. */
function peopleOf(play: Play) {
  const s = play.set, r = play.receive, h = s.hitter;
  return [
    { role: "receiver" as Role, real: r?.body ?? null, better: r?.better ?? null, window: r ? [r.struck?.t_ms ?? r.contact_ms - 1200, r.contact_ms + 700] : [0, 0] },
    { role: "setter" as Role, real: s.setter, better: s.better, window: [s.scene.pass_ms ?? s.scene.contact_ms - 1200, s.scene.contact_ms + 900] },
    { role: "hitter" as Role, real: h?.body ?? null, better: h?.better ?? null, window: h ? [s.scene.contact_ms, h.hit_ms + 800] : [0, 0] },
  ];
}

function Picture({ src, play, tab, lens, ms, shown, frame, setFrame, steered, film, range }: {
  src: string | null; play: Play | null; tab: Tab; lens: Lens | null; ms: number; shown: Shown;
  frame: Frame; setFrame: (to: Frame) => void; steered: boolean;
  film: React.RefObject<HTMLVideoElement | null>; range: [number, number];
}) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<[number, number]>([0, 0]);
  const [at, setAt] = useState<number | null>(null);
  useEffect(() => {
    const el = box.current!;
    const see = new ResizeObserver(() => setSize([el.clientWidth, el.clientHeight]));
    see.observe(el);
    return () => see.disconnect();
  }, []);

  // The time of the picture actually on screen, so drawings match it.
  useEffect(() => {
    const v = film.current;
    if (!v) return;
    let handle = 0;
    const presented = (_: number, meta: VideoFrameCallbackMetadata) => {
      setAt(meta.mediaTime * 1000);
      handle = v.requestVideoFrameCallback(presented);
    };
    handle = v.requestVideoFrameCallback(presented);
    return () => v.cancelVideoFrameCallback(handle);
  }, [src, film]);

  const aspect = lens?.aspect ?? 9 / 16;
  const project = (p: P3 | number[]) => (lens ? seen(lens, [p[0], p[1], p[2]]) : null);
  const people = useMemo(() => (play ? peopleOf(play) : []), [play]);
  // Close in on the team making the play, through this part of it.
  const close = useMemo(() => {
    if (!play || !lens) return [] as Point[];
    const out: Point[] = [];
    const team = play.court.filter(c => c.side === play.set.side).map(c => c.body);
    for (const body of team.length ? team : people.flatMap(p => p.real ?? [])) {
      for (let t = range[0]; t <= range[1]; t += 200) {
        for (const q of bodyAt(body, t) ?? []) {
          const x = seen(lens, q);
          // Those by the camera can be out of its picture.
          if (x && x[0] >= 0 && x[0] <= 1 && x[1] >= 0 && x[1] <= aspect) out.push(x);
        }
      }
    }
    return out;
  }, [play, lens, people, range, aspect]);
  const shape = size[1] > 0 ? size[0] / size[1] : 16 / 9;
  // Moved by hand, it starts from what was showing and stays till the video changes.
  const [zoom, setZoom] = useState<Zoom | null>(null);
  const before = useRef<Frame>("team");
  if (frame !== "manual") before.current = frame;
  useEffect(() => setZoom(null), [src]);
  useEffect(() => { if (frame !== "manual") setZoom(null); }, [frame]);
  const area = frame === "manual" && zoom ? viewOf(zoom, shape, aspect)
    : before.current === "whole" || !close.length ? wholeOf(shape, aspect) : framing(close, shape, aspect);
  const seenNow = useRef({ area, shape, aspect });
  seenNow.current = { area, shape, aspect };
  /** Zooms by `by`, keeping what is at (u, v) of the box, as fractions, where it is. */
  const zoomBy = (by: number, u = 0.5, v = 0.5) => zoomTo(zoomed(seenNow.current.area, by, u, v, seenNow.current.shape, seenNow.current.aspect));
  /** Counted from at once, so nothing is lost between one drawing and the next. */
  function zoomTo(z: Zoom) {
    seenNow.current.area = viewOf(z, seenNow.current.shape, seenNow.current.aspect);
    setZoom(z);
    setFrame("manual");
  }
  const middle = (a: { x: number; y: number; w: number; h: number }, by = 1): Zoom => ({ x: a.x + a.w / 2, y: a.y + a.h / 2, w: a.w / by });

  // The keys, as in 3D: nearer and further, across, and up and down.
  const steerNow = useRef((_: number) => {});
  const keys = useRef<ReturnType<typeof steering> | null>(null);
  steerNow.current = dt => {
    const way = keys.current?.way();
    if (!way) return;
    const { area: a, shape, aspect } = seenNow.current;
    const by = Math.min(1, a.w) * 0.5 * way.pace * dt;
    const to = middle(a, Math.exp(way.ahead * way.pace * dt));
    to.x += Math.max(-1, Math.min(1, way.across + way.yaw)) * by;
    to.y -= Math.max(-1, Math.min(1, way.rise + way.pitch)) * by;
    zoomTo(middle(viewOf(to, shape, aspect)));
  };
  useEffect(() => {
    if (!steered) return;
    const held = keys.current = steering();
    held.activate(true);
    let last = performance.now(), request = requestAnimationFrame(function tick(now) {
      steerNow.current(Math.min(0.05, (now - last) / 1000));
      last = now;
      request = requestAnimationFrame(tick);
    });
    return () => {
      cancelAnimationFrame(request);
      held.dispose();
      keys.current = null;
    };
  }, [steered]);
  useEffect(() => {
    const el = box.current!;
    // Until it is clicked, the page scrolls past it.
    if (!steered) return;
    // Not React's own: that can't stop the page scrolling.
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const b = el.getBoundingClientRect();
      // A pinch comes as small turns with Ctrl, which is not the key itself being held.
      const pinch = e.ctrlKey && !keys.current?.way();
      zoomBy(Math.exp(-rolled(e) * (pinch ? 0.01 : 0.0015)), (e.clientX - b.left) / b.width, (e.clientY - b.top) / b.height);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [steered]);
  function drag(e: React.PointerEvent) {
    if (!(e.buttons & 1) || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    const { area: a } = seenNow.current, k = a.w / size[0];
    if (e.movementX || e.movementY) {
      zoomTo(middle(viewOf({ x: a.x + a.w / 2 - e.movementX * k, y: a.y + a.h / 2 - e.movementY * k, w: a.w }, shape, aspect)));
    }
  }
  const scale = size[0] / area.w;
  const when = at != null && Math.abs(at - ms) < 150 ? at : ms;
  const unit = area.w / 160;

  const line = (points: (Point | null)[]) => points.filter((p): p is Point => !!p).map(p => p.join(",")).join(" ");
  const fadeOf = (window: number[]) => Math.max(0, Math.min(1, (when - window[0] + 200) / 200, (window[1] - when) / 200));
  const skeleton = (body: Body, colour: (j: number) => string, dash: boolean, opacity = 1) => {
    const points = bodyAt(body, when);
    if (!points || opacity <= 0.01) return null;
    const flat = points.map(project);
    return BONES.map(([a, b]) => {
      const [p, q] = [flat[a], flat[b]];
      if (!p || !q) return null;
      return (
        <g key={`${a}-${b}`} opacity={opacity}>
          <line x1={p[0]} y1={p[1]} x2={q[0]} y2={q[1]} stroke="#000" strokeOpacity={0.55} strokeWidth={5} vectorEffect="non-scaling-stroke" strokeLinecap="round" />
          <line x1={p[0]} y1={p[1]} x2={q[0]} y2={q[1]} stroke={colour(b)} strokeWidth={2.5} vectorEffect="non-scaling-stroke" strokeLinecap="round" strokeDasharray={dash ? "7 4" : undefined} />
        </g>
      );
    });
  };
  const near = (ball: Study["ball"]) => {
    const b = ball.find(x => x[0] >= when - 10);
    return b && b[0] - when <= 30 ? b[1] : null;
  };
  const s = play?.set, r = play?.receive;
  const real = s ? near(s.ball) : null;
  // Each flight's line only while the ball is in it, by the play's own clock as in 3D.
  const every = useMemo(() => (play ? flights(play) : []), [play]);
  const flown = every.filter(f => flying(f, ms) && (tab === "overview" || f.touches.includes(tab)) && (f.better ? shown.better : shown.paths));
  const dot = (p: P3 | null, colour: string, width: number) => {
    const q = p && project(p);
    return q && <circle cx={q[0]} cy={q[1]} r={unit * 2.2} fill="none" stroke={colour} strokeWidth={width} vectorEffect="non-scaling-stroke" />;
  };
  const floorPath = (points: number[][]) => (
    <polyline points={line(points.map(p => project([p[0], p[1], 0])))} fill="none" stroke={GOLD} strokeOpacity={0.75} strokeWidth={2} strokeDasharray="4 5" vectorEffect="non-scaling-stroke" />
  );
  const ring = (p: number[] | null | undefined, colour: string) => {
    const q = p && project([p[0], p[1], 0]);
    return q && <ellipse cx={q[0]} cy={q[1]} rx={unit * 3} ry={unit * 1.3} fill="none" stroke={colour} strokeWidth={2.5} vectorEffect="non-scaling-stroke" />;
  };
  // One touch at a time, as in 3D: its spots are gone once the next touch is
  // what is happening.
  const on: Touch = tab !== "overview" ? tab : play ? touchAt(play, when) : "receive";
  const a = play?.attack;
  const passed = s?.scene.pass_ms ?? (s ? s.t_ms - 1200 : 0);
  const wanted = (role: Role) => tab === "overview" || role === ROLE_OF[tab] || (tab === "set" && role === "hitter");
  // By the play's own clock, not the picture's, which can be a frame behind: at
  // a touch the two would be either side of it and disagree with the 3D views.
  const speed = play ? ballSpeed(play, ms) : null;
  const ballNow = s ? ballSeen(s.ball, when) : null;
  const ballAt = ballNow && project(ballNow);
  const tag = speed != null && ballAt ? [(ballAt[0] - area.x) * scale, (ballAt[1] - area.y) * scale] : null;

  return (
    <div ref={box} data-steer="video" data-steered={steered} className={`${PANE} cursor-grab touch-none select-none active:cursor-grabbing`} onPointerMove={drag}
      onPointerDown={e => e.button === 0 && !(e.target as HTMLElement).closest("button") && e.currentTarget.setPointerCapture(e.pointerId)}>
      {steered ? <MoveHint>W S nearer and further · A D across · Space up, Ctrl down · Shift to go faster · drag and scroll too · Esc to stop</MoveHint>
        : frame === "manual" && <p className="glass pointer-events-none absolute bottom-3 left-3 z-10 rounded-lg px-3 py-1.5 text-xs">Click the video to move about</p>}
      {src ? (
        <video ref={film} src={api.url(src)} muted playsInline preload="auto" aria-label="The play as filmed" className="absolute max-w-none"
          style={{ width: scale, height: scale * aspect, left: -area.x * scale, top: -area.y * scale }} />
      ) : (
        <p className="absolute inset-0 flex items-center justify-center text-sm text-white/70">The video isn't available.</p>
      )}
      {play && s && lens && size[0] > 0 && (
        <svg className="absolute inset-0 h-full w-full" viewBox={`${area.x} ${area.y} ${area.w} ${area.h}`} preserveAspectRatio="none" aria-hidden="true">
          {flown.map(f => (
            <polyline key={`${f.flight}-${f.better}`} points={line(f.path.map(b => project(b[1])))} fill="none" stroke={f.better ? GOLD : "#fff"}
              strokeOpacity={f.better ? 1 : 0.8} strokeWidth={f.better ? 2.5 : 2} strokeDasharray={f.better ? "8 6" : undefined} vectorEffect="non-scaling-stroke" />
          ))}
          {shown.better && on === "receive" && r && (
            <>
              {floorPath([r.start, r.spot])}
              {ring(r.spot, GOLD)}
            </>
          )}
          {shown.better && (on === "set" || (tab === "overview" && when >= passed)) && when < s.scene.contact_ms + 500 && (
            <>
              {floorPath([s.scene.start, s.scene.spot])}
              {ring(s.scene.spot, GOLD)}
            </>
          )}
          {shown.better && on !== "receive" && ring(s.hitter?.hit ?? s.target, GOLD)}
          {shown.better && on === "attack" && a && (
            <>
              {s.hitter && floorPath([s.hitter.start, s.hitter.from, s.hitter.takeoff])}
              {ring(a.ideal_target, GOLD)}
            </>
          )}
          {people.filter(p => wanted(p.role)).map(p => (
            <g key={p.role}>
              {shown.skeleton && p.real && skeleton(p.real, j => (LEFT.has(j) ? THEIRS.left : THEIRS.right), false)}
              {shown.better && p.better && skeleton(p.better, () => GOLD, true, fadeOf(p.window))}
            </g>
          ))}
          {dot(real, "#fff", 2)}
          {flown.filter(f => f.better).map(f => <g key={f.flight}>{dot(near(f.path), GOLD, 3)}</g>)}
        </svg>
      )}
      {tag && tag[0] > 0 && tag[0] < size[0] && tag[1] > 0 && tag[1] < size[1] && (
        <span className="pointer-events-none absolute rounded bg-black/75 px-1.5 text-xs font-semibold tabular-nums text-[#ffe98a]"
          style={{ left: Math.min(tag[0] + 14, size[0] - 64), top: Math.max(2, tag[1] - 9) }}>{pace(speed!)}</span>
      )}
      <div className="absolute bottom-2 right-2 flex gap-1">
        <button className="glass over" onClick={() => zoomBy(1 / 1.4)} aria-label="Zoom the video out" title="Zoom out">−</button>
        <button className="glass over" onClick={() => zoomBy(1.4)} aria-label="Zoom the video in" title="Zoom in">+</button>
      </div>
    </div>
  );
}

function HowJudged({ tab }: { tab: Tab }) {
  return (
    <details className="card text-sm">
      <summary className="heading cursor-pointer">How this is judged, and what it can't tell</summary>
      <div className="mt-2 flex flex-col gap-2">
        <p>
          Each player's body is read at every picture through their touch, as points in 3D; the ball's flight is the rally's own. Each better touch is
          worked out from the touch before it as it really was, so the advice is about this play and no other.
        </p>
        <p>
          The ball's speed is taken over up to a tenth of a second of its flight, never across a touch. Heights are to the middle of the ball.
        </p>
        {tab === "receive" && (
          <p>
            The gold receiver starts where the receiver stood as the ball was struck, and as they stood. Three tenths of a second to read it, then
            moving at their own pace, speeding up no harder than players here were measured to, to where the ball comes down to their best height
            for a forearm pass, a little above the waist. With nowhere better they could have been in time, they play it where they really did, and only the pass is better. Then as skilled passers were measured (Ridgway &amp; Hamilton): knees about 135° as they start, already
            straightening to 147° as they meet the ball and 159° at the end, so the legs lift it; the trunk about 20° forward; the arms straight,
            swung slowly and never past level; the ball met {said("a few centimetres")} up
            the forearms and sent about 64° up to the setter's target, {said("a metre")} off the net right of the middle. A ball
            that has come lower is met lower, by the legs first. The team's cover: the share of their half someone could be within arm's reach of before the ball came down there, from where
            they stood as it was struck. The pass rating is the usual 0-3 scale.
          </p>
        )}
        {tab === "set" && (
          <p>
            The gold setter leaves three tenths of a second after the pass and runs at this player's own pace, speeding up no harder than players
            here were measured to, to where the ball can be met at its best height for them, stopped in time to set it. With nowhere better they
            could have been in time, they go the way they really went and only the set is better. Then a skilled setter's movement built to their height (Ridgway &amp;
            Wilkerson; Ridgway, Hay &amp; Gench 1985). If they can only be there once it has come lower, they get under it with bent knees, and a ball too
            low for the hands is set off the forearms. A quick set is pushed from the elbows, which finish bent; others finish straight. It is a plain
            set forwards, facing the hitter, unless this player really set backwards to a right-side hitter from near the net, or had no time to turn. It comes down
            directly in front of the hitter at the end of their own run, no more than {said("0.6 m")} from where they really hit it, and high enough for them to
            make that run at their own speed.
          </p>
        )}
        {tab === "attack" && (
          <p>
            The better attack is this hitter's own, as they moved this time, with a small step up: up to about a seventh faster coming in, a fifth
            harder speeding up, and {said("12 cm")} higher or halfway to their best jump, whichever is more, and never past what they have shown they can do. It starts early enough
            that they aren't hurried, and meets the ball in front of the hitting shoulder at the top of the jump. Where their attack wasn't read clearly, one
            built to their size is shown instead, as goes with a high jump in studies of spiking (Fuchs et al. 2019; Wagner et al. 2009): slow to
            fast, a long last step, the arms swung back past level.
          </p>
        )}
        {tab === "attack" && (
          <p>
            The graphs lay the two over each other from the moment the ball is hit. Speed and acceleration are of the middle of the body over the floor, steadied over about a
            tenth of a second, so a single hard push reads a little lower than it was. The hitting hand's speed is of its knuckles.
          </p>
        )}
        {tab === "attack" && (
          <p>
            The open court is
            worked out from where the ball was hit and how quick the attack really was: a square is open if no defender, from where they stood
            as it was hit, could, at their own pace, be within arm's reach of it before the ball came down there, and it isn't behind a blocker's hands ({said("half a metre")}
            above the net, {said("half a metre")} either side of them). The better attack leaves from the better spot as hard as this one was hit, or as they
            hit their better ones if this was softer, clears the net by at least {said("20 cm")} and lands at least {said("a metre")} inside the lines, where the defenders have least chance of it, without turning it far from the way they came in. It is slowed only as far as it must be to
            get over the net and down inside the lines.
          </p>
        )}
        <p>
          What to work on is put in the order of the play: getting there, at the ball, then where it went, as each depends on the one before. Within each,
          what is furthest past its limit comes first. "Nearly" is past the limit by less than a quarter of what matters, so it comes last. What the better {tab === "overview" ? "play" : tab} led
          to is the whole of it going that way, not one thing being put right.
        </p>
        <p>
          The score is out of 100: 30 for getting there, 30 for what was done at the ball and 40 for where it went, shared equally among what was checked in each. Something good earns
          all of its share; something past its limit earns at most 70% of it, and less the further out it is. What couldn't be judged is left out, not counted against them; when less than half could be, the score is
          marked rough and isn't used to say what to improve most. It
          says how this touch went, not how good the player is. 75 and over is good, 50 to 74 fair.
        </p>
        <p>What it can't do:</p>
        <ul className="ml-5 list-disc">
          <li>One camera places things surely across its picture but less surely along its line of sight: from behind an end line, distances off the net can be {said("metres out")}.</li>
          <li>Players' places on the far side come from where their feet are in the picture; a player in the air is placed further off.</li>
          <li>How straight the elbows are, and the wrists' snap, aren't judged: one camera reads them poorly.</li>
          <li>What a player can do is judged from this match alone: their good jumps, runs and hits, drawn towards what is usual while few were seen. They may have more in them than they showed.</li>
          <li>The techniques were measured mostly of college and national team players. They are fitted to this player's size, jump and pace, not to an injury, an age or a coach's own way.</li>
          <li>Tips, rolls and balls hit off the block aren't told apart from hard attacks when the open court is worked out.</li>
        </ul>
      </div>
    </details>
  );
}
