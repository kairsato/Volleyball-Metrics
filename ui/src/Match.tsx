import * as Slider from "@radix-ui/react-slider";
import { open as choosePath, save as chooseFile } from "@tauri-apps/plugin-dialog";
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import type { Reel } from "./App";
import type { Clip } from "./bindings/Clip";
import type { CourtLines } from "./bindings/CourtLines";
import type { Edit } from "./bindings/Edit";
import type { Entry } from "./bindings/Entry";
import type { MatchState } from "./bindings/MatchState";
import type { Period } from "./bindings/Period";
import type { Rally } from "./bindings/Rally";
import type { People } from "./bindings/People";
import type { Playback } from "./bindings/Playback";
import type { Playlist } from "./bindings/Playlist";
import type { Report as ReportData } from "./bindings/Report";
import type { Segment } from "./bindings/Segment";
import type { Shot } from "./bindings/Shot";
import type { StepInfo } from "./bindings/StepInfo";
import type { VersionInfo } from "./bindings/VersionInfo";
import { clock, describe, took } from "./format";
import { inOrder, nameOf, partAt, whole as wholeOf } from "./group";
import { Icon, type IconName } from "./icons";
import { Score, Toggle, Tool } from "./controls";
import { Court } from "./Court";
import { draw, drawActions, drawCourt, type Known, type Layers, nearest, parseSegment, playAt, type SegmentData } from "./overlay";
import { Players } from "./Players";
import { Actions } from "./Actions";
import { type ActionFilter, EVERY_RALLY, filtering, moments, NO_FILTER, passes, type RallyFilter, rallyPasses, rallyWithin, teamOf, within } from "./actionFilter";
import { actionStretches, covers, following, rallyStretches } from "./auto";
import { type Heading, Rallies, scoreAt, Sets, Timeline } from "./Rallies";
import { LiveMap, Replay, useCamera } from "./Replay";
import { Metrics } from "./Metrics";
import { modelName, Versions } from "./Versions";
import { type Choice, Export } from "./Export";
import { type Adding, AddToPlaylist, Playlists } from "./Playlists";
import { actionShot, clipShots, hereShot, rallyShot } from "./shots";
import { type Ignoring, onlyTeam, TeamNames, TeamsIgnored, TeamSides, teamSides } from "./teams";

const Reconstruction = lazy(() => import("./Reconstruction"));
const SPEEDS = [0.25, 0.5, 1, 1.5, 2];
const LAYERS: [keyof Layers, string, string, IconName][] = [
  ["ball", "Ball", "B", "ball"],
  ["trail", "Ball trail", "T", "trail"],
  ["players", "People", "P", "players"],
  ["actions", "Actions", "A", "tag"],
  ["zones", "Zones", "Z", "zones"],
];

type Panel = "rallies" | "actions" | "teams" | "playlists" | "export";

/** What is known of one video, read again as it changes. */
type Read = {
  source: Playback | null;
  segments: Segment[];
  people: People | null;
  rallies: Rally[];
  /** The warm-up, breaks and time after the match. */
  periods: Period[];
  undoable: number;
  /** The set and score it starts with. */
  starts: [number, [number, number]];
  versions: VersionInfo[];
  steps: StepInfo[];
};
const UNREAD: Read = { source: null, segments: [], people: null, rallies: [], periods: [], undoable: 0, starts: [1, [0, 0]], versions: [], steps: [] };

/** What drawing over one video needs, outside React so that it never waits for it. */
type Drawn = {
  cache: Map<number, SegmentData | "loading">;
  /** Tracks as they were, drawn while those read again are on their way. */
  previous: Map<number, SegmentData>;
  known: Map<number, Known>;
  court: CourtLines | null;
  /** Which answers these are. */
  version: number;
  gameVersion: number;
  /** How many segments there were when last looked. */
  segments: number;
};

/** Where to go once another video of the match is on screen. */
type Bound = { video: number; /** In seconds. */ time: number; play: boolean; /** In ms. */ until?: number };

/** How long after the last move through the video it counts as having stopped there, in ms. */
const SETTLED = 400;

/** How long before a video ends the next is made ready, in seconds, so that it goes on without a gap. */
const READY = 30;

type Props = {
  /** The video on screen, and all of its match in order: one after another they play as one. */
  entry: Entry;
  parts: Entry[];
  /** Opens the order of the videos, the joins and which team is which. */
  onArrange: () => void;
  /** Something is open over this screen, so keys aren't meant for it. */
  covered: boolean;
  onBack: () => void;
  /** Where that goes: the matches, or the page it was opened from. */
  backTo: "matches" | "player" | "team";
  reel: Reel | null;
  setReel: (r: Reel | null) => void;
  /** Opens another video, for a moment that is in it. */
  goTo: (video: number) => void;
  /** Leaves the video for the screen the moments came from. */
  onReturn: () => void;
  /** The moment held for comparing, if one is. */
  pinned: Clip | null;
  /** Holds this moment, or compares it with the one held; `null` lets go. */
  compare: (now: Clip | null) => void;
};

export function Match({ entry, parts, onArrange, covered, onBack, backTo, reel, setReel, goTo, onReturn, pinned, compare }: Props) {
  const { id, fps, duration_s } = entry.video;
  const several = parts.length > 1;
  /** Which of the match's videos is on screen, from 0. */
  const at = Math.max(0, parts.findIndex((e) => e.video.id === id));
  const ids = parts.map((e) => e.video.id).join();
  const video = useRef<HTMLVideoElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [read, setRead] = useState<Record<number, Read>>({});
  const put = useCallback((v: number, change: Partial<Read> | ((had: Read) => Partial<Read>)) => setRead((all) => {
    const had = all[v] ?? UNREAD;
    const now = typeof change === "function" ? change(had) : change;
    return Object.entries(now).every(([k, value]) => had[k as keyof Read] === value) ? all : { ...all, [v]: { ...had, ...now } };
  }), []);
  const { source, segments, people, rallies, periods, starts, versions, steps } = read[id] ?? UNREAD;
  /** The whole match on one timeline. Lists, scores and the slider go by it; the picture by its own video. */
  const whole = useMemo(
    () => wholeOf(parts.map((e) => {
      const r = read[e.video.id] ?? UNREAD;
      return { video: e.video.id, length: e.video.duration_s * 1000, rallies: r.rallies, periods: r.periods, people: r.people?.people ?? NOBODY };
    })),
    // The videos' own details don't change, only which there are.
    [ids, read],
  );
  /** When the video on screen starts on that timeline, in ms. */
  const begin = whole.begins[at];
  const undoable = parts.reduce((all, e) => all + (read[e.video.id]?.undoable ?? 0), 0);
  const [layers, setLayers] = useState<Layers>({ ball: true, trail: true, players: true, actions: true, zones: false });
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [trouble, setTrouble] = useState<string | null>(null);
  const [marking, setMarking] = useState(false);
  /** The panel asked for; until one is, the playlist being watched, rallies if there are any, or the teams. */
  const [asked, setPanel] = useState<Panel | null | undefined>(reel?.playlist === undefined ? undefined : "playlists");
  /** The panel to bring back when the side is opened again. */
  const lastPanel = useRef<Panel>("rallies");
  /** What the actions list and the labels on the video are limited to. */
  const [pick, setPick] = useState<ActionFilter>(NO_FILTER);
  /** What the rallies listed are limited to. */
  const [sift, setSift] = useState<RallyFilter>(EVERY_RALLY);
  /** Whether the rallies or actions listed play one after another, leaving out what is between them. */
  const [auto, setAuto] = useState(true);
  /** A rally is being checked, which stops where it should by itself. */
  const [checking, setChecking] = useState(false);
  const [score, setScore] = useState(true);
  const [replay, setReplay] = useState(false);
  const [reconstructing, setReconstructing] = useState(false);
  const [map, setMap] = useState(false);
  const [onlyRallies, setOnlyRallies] = useState(false);
  const [loop, setLoop] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [report, setReport] = useState<ReportData | null>(null);
  const [teams, setTeams] = useState(["Team 1", "Team 2"]);
  const [ignored, setIgnored] = useState<Ignoring>([false, false]);
  const only = onlyTeam(ignored);
  const camera = useCamera(id, [people?.court, people?.version, marking, steps.find(s => s.id === "court")?.choice].join());
  const [choosing, setChoosing] = useState(false);
  const [lists, setLists] = useState<Playlist[]>([]);
  /** The playlist open in its panel. */
  const [list, setList] = useState<number | null>(reel?.playlist ?? null);
  /** Moments waiting to be told which playlist they go in. */
  const [adding, setAdding] = useState<Adding | null>(null);
  /** What to export, once something has been chosen. */
  const [exporting, setExporting] = useState("rallies");
  /** Something just done, said for a few seconds. */
  const [told, setTold] = useState<string | null>(null);
  /** Counts the times the tracks were thrown away, so that the 3D view and map are read again too. */
  const [reloads, setReloads] = useState(0);
  /** Whether the moment this screen was opened to show has been started. */
  const started = useRef(false);
  const reportVersion = useRef("");
  const stopAt = useRef<number | null>(null);
  const reached = useRef<(ended?: boolean) => void>(() => {});
  /** Goes on to what is listed next, once what is on screen isn't. Says whether auto play saw to it. */
  const follow = useRef<(ended?: boolean) => boolean>(() => false);
  /** Set while the viewer is moving through the video, and where to on the match's timeline, in ms. */
  const moving = useRef<{ to: number; timer: number } | null>(null);
  /** The slider is held. */
  const dragging = useRef(false);
  const settled = useRef(() => {});

  // What the drawing code reads. Refs, so that it never waits for React.
  const drawnOf = useRef(new Map<number, Drawn>());
  const drawn = useCallback((v: number) => {
    let d = drawnOf.current.get(v);
    if (!d) drawnOf.current.set(v, (d = { cache: new Map(), previous: new Map(), known: new Map(), court: null, version: 0, gameVersion: 0, segments: 0 }));
    return d;
  }, []);
  /** Where the picture on screen is in its own video, in seconds. */
  const shown = useRef(0);
  const state = useRef({ segments, layers, rallies, periods, pick, ignored, whole, begin });
  state.current = { segments, layers, rallies, periods, pick, ignored, whole, begin };
  /** The stretch last asked to play, for playing it round again. */
  const lastPlayed = useRef<[number, number] | null>(null);
  const playWhat = useRef({ onlyRallies, loop });
  playWhat.current = { onlyRallies, loop };
  const wanted = useRef<number | null>(null);
  const resume = useRef<{ video: number; time: number; playing: boolean } | null>(null);
  /** On its way to another video of the match. */
  const bound = useRef<Bound | null>(null);
  /** The video just left, whose last picture stays until the next one has one. */
  const [left, setLeft] = useState<number | null>(null);
  /** Videos corrected, the latest last, so that undoing starts there. */
  const corrected = useRef<number[]>([]);
  /** Something was found, even if none of it counts. */
  const found = whole.rallies.length > 0 || whole.periods.some((p) => p.left_out > 0);
  const panel = asked !== undefined ? asked : found ? "rallies" : "teams";

  const repaint = useRef(() => {});
  /** Reads where everything is in part of a video. */
  const load = useCallback((v: number, n: number) => {
    // What arrives after everything is read again is the old answer, and is dropped.
    const into = drawn(v).cache;
    if (into.has(n)) return;
    into.set(n, "loading");
    api.tracks(v, n).then(
      (buffer) => {
        into.set(n, parseSegment(buffer));
        if (into === drawn(v).cache) repaint.current();
      },
      (e) => {
        setTrouble(String(e));
        // Tried again, but not at every picture.
        setTimeout(() => {
          into.delete(n);
          if (into === drawn(v).cache) repaint.current();
        }, 2000);
      },
    );
  }, [drawn]);
  const paint = useCallback(() => {
    const v = video.current;
    const c = canvas.current;
    if (!v || !c || !v.videoWidth) return;
    // Cover exactly the part of the element the picture fills.
    const fit = Math.min(v.clientWidth / v.videoWidth, v.clientHeight / v.videoHeight);
    const w = v.videoWidth * fit;
    const h = v.videoHeight * fit;
    const ratio = window.devicePixelRatio;
    Object.assign(c.style, { width: `${w}px`, height: `${h}px`, left: `${(v.clientWidth - w) / 2}px`, top: `${(v.clientHeight - h) / 2}px` });
    if (c.width !== Math.round(w * ratio) || c.height !== Math.round(h * ratio)) {
      c.width = Math.round(w * ratio);
      c.height = Math.round(h * ratio);
    }
    const g = c.getContext("2d")!;
    g.clearRect(0, 0, c.width, c.height);

    const ms = shown.current * 1000;
    const half = 500 / fps + 1;
    const { segments, layers, rallies, periods, ignored, whole, begin } = state.current;
    const { cache, previous, known, court } = drawn(id);
    const pick = within(state.current.pick, onlyTeam(ignored), whole.people);
    if (layers.zones && court) drawCourt(g, court, ratio);
    if (layers.actions) drawActions(g, whole.rallies, begin + ms, ratio, (t, r) => passes({ touch: t, team: teamOf(t, r, whole.people) }, pick));
    const at = segments.findIndex((s) => ms >= s.first_ms - half && ms <= s.last_ms + half);
    // Load this segment and the next before they are needed.
    for (const s of at < 0 ? [] : segments.slice(at, at + 2)) load(id, s.n);
    const read = at < 0 ? undefined : cache.get(segments[at].n);
    const data = read !== undefined && read !== "loading" ? read : at < 0 ? undefined : previous.get(segments[at].n);
    c.dataset.media = ms.toFixed(2);
    delete c.dataset.frame;
    if (!data) return;
    const index = nearest(data.times, ms);
    if (Math.abs(data.times[index] - ms) > half) return;
    draw(g, data, index, layers, ratio, known, (team) => ignored[team - 1] ?? false, playAt(rallies, ms, rallies.length + periods.length > 0));
    c.dataset.frame = String(data.times[index]);
  }, [id, fps, drawn, load]);
  repaint.current = paint;
  /** Reads a video's tracks again, drawing the old ones until the new arrive. */
  const reload = useCallback((v: number) => {
    setReloads((n) => n + 1);
    const d = drawn(v);
    for (const [n, data] of d.cache) if (data !== "loading") d.previous.set(n, data);
    d.cache = new Map();
    repaint.current();
  }, [drawn]);

  // Draw each picture as it is presented, using that picture's own timestamp.
  useEffect(() => {
    const v = video.current;
    if (!v) return;
    let handle = 0;
    const presented = (_: number, meta: VideoFrameCallbackMetadata) => {
      handle = v.requestVideoFrameCallback(presented);
      // On its way elsewhere: where it was no longer matters.
      if (bound.current) return;
      shown.current = meta.mediaTime;
      paint();
      setTime(meta.mediaTime);
      const ms = meta.mediaTime * 1000;
      if (stopAt.current !== null && ms >= stopAt.current) {
        stopAt.current = null;
        reached.current();
      } else if (stopAt.current === null && !v.paused && !v.seeking && !follow.current() && playWhat.current.onlyRallies) {
        // Between rallies, jump to just before the next one.
        const live = state.current.rallies.filter((r) => !r.void);
        if (live.length && !live.some((r) => ms >= r.from_ms - 1200 && ms <= r.to_ms + 1500)) {
          const next = live.find((r) => r.from_ms > ms);
          if (next) v.currentTime = Math.max(0, next.from_ms - 1000) / 1000;
          else if (!goOn.current()) v.pause();
        }
      }
    };
    handle = v.requestVideoFrameCallback(presented);
    const resized = new ResizeObserver(paint);
    resized.observe(v);
    return () => {
      v.cancelVideoFrameCallback(handle);
      resized.disconnect();
    };
  }, [paint, source]);
  useEffect(paint, [paint, segments, layers, whole, pick, ignored]);
  useEffect(() => {
    void api.courtLines(id).then(
      (found) => {
        drawn(id).court = found;
        repaint.current();
      },
      (e) => setTrouble(String(e)),
    );
    // The steps: the court and the boxes follow the version chosen for them.
  }, [id, marking, drawn, steps, people?.court]);

  const lookAtPeople = useCallback(async (v = id) => {
    try {
      const now = await api.people(v);
      const d = drawn(v);
      // New answers mean the boxes must be read again.
      if (now.version !== d.version) {
        d.version = now.version;
        d.known = new Map(now.people.map((p) => [p.id, p]));
        reload(v);
      }
      put(v, (had) => (JSON.stringify(had.people) === JSON.stringify(now) ? {} : { people: now }));
    } catch (e) {
      setTrouble(String(e));
    }
  }, [id, drawn, put, reload]);

  const takeMatch = useCallback((v: number, now: MatchState) => {
    const d = drawn(v);
    put(v, (had) => ({ undoable: now.undoable, starts: JSON.stringify(had.starts) === JSON.stringify(now.starts) ? had.starts : now.starts }));
    if (now.game) {
      d.gameVersion = now.version;
      put(v, { rallies: now.game.rallies, periods: now.game.periods ?? [] });
      // The ball shown is the match's, so it is read again with it.
      reload(v);
    } else if (now.version !== d.gameVersion) {
      // Nothing found, or no longer.
      d.gameVersion = now.version;
      put(v, { rallies: [], periods: [] });
    }
  }, [drawn, put, reload]);
  const lookAtMatch = useCallback(async (v = id) => {
    const had = drawn(v).gameVersion;
    try {
      const now = await api.game(v, had);
      // A correction made meanwhile has already brought something newer.
      if (drawn(v).gameVersion === had) takeMatch(v, now);
    } catch (e) {
      setTrouble(String(e));
    }
  }, [id, drawn, takeMatch]);
  const refreshVersions = useCallback(
    () =>
      Promise.all([api.versions(id), api.versionSteps(id)]).then(
        ([versions, steps]) => put(id, { versions, steps }),
        (e) => setTrouble(String(e)),
      ),
    [id, put],
  );
  // What the local flow has changes as an analysis starts and ends.
  useEffect(() => void refreshVersions(), [refreshVersions, entry.job.state]);
  /** Reads everything again from the version chosen, for one step or (without one) all. */
  const chooseVersion = async (version: string, step?: string) => {
    try {
      await (step ? api.chooseStep(id, step, version) : api.selectVersion(id, version));
      reportVersion.current = "";
      await Promise.all([refreshVersions(), lookAtMatch(), lookAtPeople()]);
      // The ball and boxes drawn are read again from the version now chosen.
      reload(id);
    } catch (e) {
      setTrouble(String(e));
    }
  };
  /** Fills in between sightings, or stops, and draws the match again. */
  const interpolate = async (step: string, on: boolean) => {
    // Ticked at once; what is saved is read back below.
    put(id, (had) => ({ steps: had.steps.map((s) => (s.id === step ? { ...s, interpolate: on } : s)) }));
    try {
      await api.setInterpolation(id, step, on);
      await refreshVersions();
      reload(id);
    } catch (e) {
      setTrouble(String(e));
    }
  };
  /** Turns smoothing or predicting on or off, and draws the match again. */
  const showMoving = async (what: "smooth" | "predict", on: boolean) => {
    put(id, (had) => ({ steps: had.steps.map((s) => (s.id === "people" ? { ...s, [what]: on } : s)) }));
    try {
      await api.setMoving(id, what, on);
      await refreshVersions();
      reload(id);
    } catch (e) {
      setTrouble(String(e));
    }
  };
  const removeVersion = async (version: string) => {
    await api.removeVersion(id, version);
    await Promise.all([refreshVersions(), lookAtMatch(), lookAtPeople()]);
  };
  const importFile = async () => {
    const file = await choosePath({ title: "Bring in another tool's findings", multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
    if (typeof file !== "string") return null;
    const said = await api.importExternal(id, file);
    await refreshVersions();
    return said;
  };
  const exportFile = async () => {
    const file = await chooseFile({
      title: "Save what was found, as JSON",
      defaultPath: `${entry.video.name.replace(/\.[^.]+$/, "")}.findings.json`,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!file) return null;
    await api.exportExternal(id, file);
    return `Saved to ${file}`;
  };
  // A change can make, or use up, a manual adjustment, which the version names.
  const changed = (v: number, now: MatchState) => {
    takeMatch(v, now);
    void refreshVersions();
    // The score goes on through the videos after it.
    for (const e of parts) if (e.video.id !== v) void lookAtMatch(e.video.id);
  };
  /** Corrects the match, in whichever of its videos the moment is. */
  const correct = (asked: Edit) => {
    const { video: v, change } = whole.edit(asked);
    api.gameEdit(v, change).then(
      (now) => {
        corrected.current.push(v);
        changed(v, now);
      },
      (e) => setTrouble(String(e)),
    );
  };
  const undo = () => {
    const can = (v: number | undefined) => v !== undefined && (read[v]?.undoable ?? 0) > 0;
    const last = corrected.current.pop();
    const v = [last, id, ...parts.map((e) => e.video.id)].find(can);
    if (v !== undefined) api.gameUndo(v).then((now) => changed(v, now), (e) => setTrouble(String(e)));
  };

  // Follow the analysis: new segments, and the playback copy when it is ready.
  useEffect(() => {
    let live = true;
    const look = async (v: number) => {
      try {
        const [list, play] = await Promise.all([api.segments(v), api.playback(v)]);
        if (!live) return;
        const d = drawn(v);
        // Fewer than before: it is being analysed again, and what was found is gone.
        if (list.length < d.segments) {
          d.cache = new Map();
          d.previous = new Map();
          setReloads((n) => n + 1);
          // Read again below, for a match that comes from a file.
          d.gameVersion = 0;
          put(v, { rallies: [] });
        }
        d.segments = list.length;
        put(v, (had) => {
          if (had.source?.path === play.path) return had.segments.length === list.length ? {} : { segments: list };
          const now = video.current;
          if (had.source && now && v === id) resume.current = { video: v, time: now.currentTime, playing: !now.paused };
          return { source: play, segments: had.segments.length === list.length ? had.segments : list };
        });
      } catch (e) {
        if (live) setTrouble(String(e));
      }
    };
    const everything = (v: number) => {
      void look(v);
      void lookAtPeople(v);
      void lookAtMatch(v);
    };
    const all = ids.split(",").map(Number);
    all.forEach(everything);
    let turn = 0;
    const timer = setInterval(() => {
      turn++;
      // The videos not on screen can wait a little.
      for (const v of all) if (v === id || turn % 4 === 0) everything(v);
    }, 1000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [id, ids, drawn, put, lookAtPeople, lookAtMatch]);

  /** Seeks, keeping only the latest request while one is under way, so dragging stays smooth. */
  const seek = useCallback((to: number) => {
    const v = video.current;
    if (!v) return;
    const t = Math.max(0, Math.min(to, v.duration || to));
    if (v.seeking) wanted.current = t;
    else v.currentTime = t;
  }, []);
  const seeked = () => {
    const next = wanted.current;
    wanted.current = null;
    if (next !== null && video.current) video.current.currentTime = next;
  };

  /** Does what it came to this video for, once there is a picture to do it with. */
  const arrive = () => {
    const v = video.current;
    const to = bound.current;
    if (!v || !to || to.video !== id || v.readyState < 1) return;
    bound.current = null;
    v.playbackRate = speed;
    stopAt.current = to.until ?? null;
    shown.current = to.time;
    wanted.current = null;
    if (Math.abs(v.currentTime - to.time) > 0.001) v.currentTime = to.time;
    // Already where it should be, so no seek will say that there is a picture.
    else if (v.readyState >= 2) setLeft(null);
    if (to.play) play(v);
    repaint.current();
  };
  useEffect(arrive, [source]);
  useEffect(() => {
    if (bound.current) return arrive();
    // Opened from elsewhere, so it is wherever it is.
    shown.current = video.current?.currentTime ?? 0;
    setTime(shown.current);
  }, [id]);
  /** Goes to a time, in seconds, in any of the match's videos, and if `until` (in ms) is given plays up to it. */
  const hop = (n: number, time: number, playOn: boolean, until?: number) => {
    const to = parts[n].video.id;
    started.current = true;
    lastPlayed.current = until === undefined ? null : [time * 1000, until];
    if (to !== (bound.current?.video ?? id)) {
      video.current?.pause();
      setLeft((had) => had ?? id);
      setPlaying(playOn);
      goTo(to);
    }
    bound.current = { video: to, time, play: playOn, until };
    setTime(time);
    if (to === id) arrive();
  };
  /** The viewer goes to a moment on the match's timeline, in ms. Where they stop decides whether auto play goes on. */
  const moved = (to: number) => {
    // Where the last one listed was to stop no longer matters.
    if (leads && !loop) stopAt.current = null;
    window.clearTimeout(moving.current?.timer);
    moving.current = { to, timer: window.setTimeout(() => settled.current(), SETTLED) };
  };
  useEffect(() => () => window.clearTimeout(moving.current?.timer), []);
  /** Goes to a time on the match's timeline, in seconds. Playing goes on if it was. */
  const goWhole = (t: number) => {
    moved(t * 1000);
    const n = partAt(whole.begins, t * 1000);
    const time = t - whole.begins[n] / 1000;
    if (parts[n].video.id === id && !bound.current) {
      setTime(time);
      seek(time);
    } else hop(n, time, bound.current?.play ?? !video.current?.paused);
  };
  /** Goes on with the next video that has rallies, from just before the first. Says whether there is one. */
  const goOn = useRef<() => boolean>(() => false);
  goOn.current = () => {
    for (let n = at + 1; n < parts.length; n++) {
      const first = read[parts[n].video.id]?.rallies.find((r) => !r.void);
      if (!first) continue;
      hop(n, Math.max(0, first.from_ms - 1000) / 1000, true);
      return true;
    }
    return false;
  };
  const ended = () => {
    // A moment that was to stop after the last picture has been seen.
    if (stopAt.current !== null) {
      stopAt.current = null;
      reached.current(true);
    } else if (follow.current(true)) return;
    else if (onlyRallies && several) goOn.current();
    else if (at + 1 < parts.length) hop(at + 1, 0, true);
  };

  /** Moves by some seconds, from where it is going if it is still on the way, so that quick presses add up. */
  const jump = (by: number, held: boolean) => {
    const v = video.current;
    const to = bound.current;
    const from = to ? to.time : !held && v?.seeking ? (wanted.current ?? v.currentTime) : shown.current;
    if (!several) {
      moved(Math.max(0, from + by) * 1000);
      return seek(from + by);
    }
    const start = to ? whole.begins[parts.findIndex((e) => e.video.id === to.video)] : begin;
    goWhole(Math.min(whole.length / 1000 - 0.1, Math.max(0, start / 1000 + from + by)));
  };

  /** Goes to a moment of the match, and if `until` is given plays up to it. */
  const showWhole = (ms: number, until?: number) => {
    moved(ms);
    const n = partAt(whole.begins, ms);
    showIn(parts[n].video.id, ms - whole.begins[n], until === undefined ? undefined : until - whole.begins[n]);
  };
  /** Goes to a moment of a video, whichever is on screen. */
  const showIn = (v: number, ms: number, until?: number) => {
    const n = parts.findIndex((e) => e.video.id === v);
    if (v === id && !bound.current) show(ms, until);
    else if (n >= 0) hop(n, ms / 1000, until !== undefined, until);
    else goTo(v);
  };

  /** Goes to a moment of the video on screen, and if `until` is given plays up to it. */
  const show = (ms: number, until?: number) => {
    const v = video.current;
    if (!v) return;
    v.pause();
    stopAt.current = until ?? null;
    if (until !== undefined) lastPlayed.current = [ms, until];
    seek(ms / 1000);
    if (until !== undefined) play(v);
  };

  const watch = (title: string, clips: Clip[], at: number) => {
    const clip = clips[at];
    if (!clip) return;
    setReel({ title, clips, at, back: reel?.back ?? null, playlist: reel?.playlist });
    showIn(clip.video, clip.from_ms, clip.to_ms);
  };
  const playClips = (title: string, clips: Clip[]) => {
    if (!clips.length) return;
    setReporting(false);
    const order = inOrder(parts);
    const sorted = [...clips].sort((a, b) => order(a.video, b.video) || a.from_ms - b.from_ms);
    setReel({ title, clips: sorted, at: 0, back: null });
    showIn(sorted[0].video, sorted[0].from_ms, sorted[0].to_ms);
  };
  /** Plays a playlist in its own order, from one of its moments. */
  const playList = (l: Playlist, at: number) => {
    const clips = l.items.map(({ video, from_ms, to_ms }) => ({ video, from_ms, to_ms }));
    if (!clips[at]) return;
    setReel({ title: l.name, clips, at, back: null, playlist: l.id });
    showIn(clips[at].video, clips[at].from_ms, clips[at].to_ms);
  };
  reached.current = (ended) => {
    if (loop && lastPlayed.current) show(...lastPlayed.current);
    else if (reel && reel.at + 1 < reel.clips.length) watch(reel.title, reel.clips, reel.at + 1);
    else if (!follow.current(ended)) video.current?.pause();
  };
  const backToMetrics = () => {
    video.current?.pause();
    if (reel?.back) onReturn();
    else setReporting(true);
  };

  const namesAsked = useRef(0);
  const readNames = useCallback(() => {
    const mine = ++namesAsked.current;
    return api.matchLine(id).then(
      (line) => {
        // Some replies take longer than others: only the newest question's counts.
        if (mine !== namesAsked.current) return;
        setTeams(line.teams);
        setIgnored((had) => (had.join() === line.info.ignored.join() ? had : line.info.ignored));
      },
      (e) => setTrouble(String(e)),
    );
  }, [id]);
  // Which team is ignored can follow from who is on it.
  useEffect(() => void readNames(), [readNames, people?.version]);
  /** Reads everything that says what teams and players are called. Done once the names are here. */
  const renamed = () => {
    reportVersion.current = "";
    void lookAtPeople();
    void lookAtMatch();
    void refreshVersions();
    return readNames();
  };

  const readLists = useCallback(() => api.playlists().then(setLists, (e) => setTrouble(String(e))), []);
  useEffect(() => void readLists(), [readLists]);
  useEffect(() => {
    if (!told) return;
    const timer = setTimeout(() => setTold(null), 4000);
    return () => clearTimeout(timer);
  }, [told]);
  const teamName = (n: number) => teams[n - 1] ?? `Team ${n}`;
  const addTo = (what: string, shots: Shot[], from?: Element) => setAdding({ what, shots, from: from?.getBoundingClientRect() });
  /** The same, for moments on the match's timeline. */
  const addWhole = (what: string, shots: Shot[], from?: Element) => addTo(what, whole.shots(shots), from);
  /** Asks which playlist gets the rally on screen, or a few seconds around this moment. */
  const addNow = () => {
    const ms = shown.current * 1000;
    const n = rallies.findIndex((r) => !r.void && ms >= r.from_ms - 1500 && ms <= r.to_ms + 1500);
    video.current?.pause();
    if (n < 0) addTo(`the moment at ${clock((begin + ms) / 1000)}`, [hereShot(id, ms)]);
    else addTo(`rally ${earlier + n + 1}`, [rallyShot(id, rallies[n], earlier + n + 1, teamName)]);
  };
  /** The stretch being watched: what was last played, the rally on screen, or a few seconds here. */
  const compareNow = () => {
    const ms = shown.current * 1000;
    const played = lastPlayed.current;
    const r = rallies.find((r) => !r.void && ms >= r.from_ms - 1500 && ms <= r.to_ms + 1500);
    const [from, to] = played && ms >= played[0] - 100 && ms <= played[1] + 500 ? played : r ? [r.from_ms - 1000, r.to_ms + 1500] : [ms - 4000, ms + 4000];
    video.current?.pause();
    compare({ video: id, from_ms: Math.max(0, Math.round(from)), to_ms: Math.round(to) });
  };
  /** What there is to make a video of. */
  const choices = (): Choice[] => {
    const { rallies, people } = whole;
    const all = rallies.flatMap((r, i) => (r.void ? [] : [{ set: r.set, shot: rallyShot(id, r, i + 1, teamName) }]));
    const sets = [...new Set(all.map((r) => r.set))].sort((a, b) => a - b);
    const acts = moments(rallies, people, only);
    const listed = within(pick, only, people);
    const everything = only ? `All ${teamName(only)} actions` : "All actions";
    const match = (key: string, name: string, shots: Shot[], all?: boolean): Choice => ({ key, name, shots, group: "This match", whole: all });
    return [
      ...(all.length ? [match("rallies", "All rallies", whole.shots(all.map((r) => r.shot)))] : []),
      ...(sets.length > 1 ? sets.map((s) => match(`set${s}`, `Rallies of set ${s}`, whole.shots(all.filter((r) => r.set === s).map((r) => r.shot)))) : []),
      ...(acts.length ? [match("actions", filtering(only ? { ...listed, team: 0 } : listed) ? "Actions listed under Actions" : everything, whole.shots(acts.filter((m) => passes(m, listed)).map((m) => actionShot(id, m, people, teamName))))] : []),
      ...(reel && reel.playlist === undefined ? [match("reel", reel.title, clipShots(reel.clips, reel.title))] : []),
      match("match", several ? `Whole match, ${parts.length} videos as one` : "Whole match", parts.map((e) => ({ video: e.video.id, from_ms: 0, to_ms: Math.round(e.video.duration_s * 1000), title: "" })), true),
      ...lists.map((l): Choice => ({ key: `list${l.id}`, name: l.name, group: "Playlists", shots: l.items.map(({ video, from_ms, to_ms, title, note }) => ({ video, from_ms, to_ms, title: title || note })) })),
    ];
  };
  const exportOf = (key: string) => {
    setExporting(key);
    setPanel("export");
  };

  // The figures are read while they are open, so that corrections show in them.
  useEffect(() => {
    if (!reporting) return;
    const look = () =>
      api.report(id, reportVersion.current).then(
        (now) => {
          if (now.report) {
            reportVersion.current = now.version;
            setReport(now.report);
          }
        },
        (e) => setTrouble(String(e)),
      );
    void look();
    const timer = setInterval(() => void look(), 2000);
    return () => clearInterval(timer);
  }, [id, reporting]);

  const toggle = () => {
    const v = video.current;
    if (!v) return;
    stopAt.current = null;
    // Between those listed it plays from the next, and after the last from the first.
    const to = v.paused && leads && !bound.current && !moving.current && (v.ended || !covers(line, now)) ? (following(line, now) ?? line[0]) : null;
    if (to) goOnFrom(to.from);
    else if (v.paused) play(v);
    else v.pause();
  };

  const step = (by: number) => {
    const v = video.current;
    if (!v) return;
    v.pause();
    const ms = shown.current * 1000;
    let next = shown.current + by / fps;
    // Where the tracks are loaded, step to the real time of the neighbouring picture.
    for (const data of drawn(id).cache.values()) {
      if (data === "loading" || ms < data.times[0] - 1 || ms > data.times[data.times.length - 1] + 1) continue;
      const t = data.times[nearest(data.times, ms) + by];
      if (t !== undefined) next = t / 1000;
    }
    const over = by > 0 && next >= (v.duration || duration_s) - 0.5 / fps;
    moved(begin + next * 1000);
    if (over && at + 1 < parts.length) return hop(at + 1, 0, false);
    if (next < 0 && at > 0) return hop(at - 1, Math.max(0, parts[at - 1].video.duration_s - 1 / parts[at - 1].video.fps), false);
    // To the middle of the picture, as a playback copy may stamp it up to half a
    // picture either way.
    seek(next + 0.49 / fps);
  };

  const rate = (to: number) => {
    setSpeed(to);
    if (video.current) video.current.playbackRate = to;
  };

  /** Whether what has the focus was reached with Tab rather than clicked. */
  const tabbed = useRef(false);
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (e.key === "Tab") tabbed.current = true;
      if (reconstructing || covered) return;
      if (adding) {
        if (e.key === "Escape") setAdding(null);
        return;
      }
      const on = e.target as HTMLElement;
      if (reporting) {
        if (e.key === "Escape") setReporting(false);
        return;
      }
      if (marking || e.ctrlKey || e.metaKey || e.altKey || on.tagName === "SELECT" || on.tagName === "INPUT" || on.tagName === "TEXTAREA") return;
      // The position slider moves with these; every other key still works after dragging it.
      if (on.getAttribute("role") === "slider" && /^(Arrow|Page|Home|End)/.test(e.key)) return;
      // Space presses a button reached with the keyboard. After a click it plays and pauses.
      if (e.key === " " && on.tagName === "BUTTON" && tabbed.current) return;
      const layer = LAYERS.find(([, , key]) => key.toLowerCase() === e.key.toLowerCase());
      if (layer) setLayers((l) => ({ ...l, [layer[0]]: !l[layer[0]] }));
      else if (e.key.toLowerCase() === "s") setScore((on) => !on);
      else if (e.key.toLowerCase() === "d") setReplay((on) => !on);
      else if (e.key.toLowerCase() === "m") setMap((on) => !on);
      else if (e.key.toLowerCase() === "o") setOnlyRallies((on) => !on);
      else if (e.key.toLowerCase() === "l") setLoop((on) => !on);
      else if (e.key.toLowerCase() === "k") addNow();
      else if (e.key.toLowerCase() === "c") compareNow();
      else if (e.key === " ") toggle();
      else if (e.key === "ArrowLeft") jump(-5, e.repeat);
      else if (e.key === "ArrowRight") jump(5, e.repeat);
      else if (e.key === ",") step(-1);
      else if (e.key === ".") step(1);
      else if (e.key === "[") rate(SPEEDS[Math.max(0, SPEEDS.indexOf(speed) - 1)]);
      else if (e.key === "]") rate(SPEEDS[Math.min(SPEEDS.length - 1, SPEEDS.indexOf(speed) + 1)]);
      else if (e.key === "Escape" && reel) setReel(null);
      else if (e.key === "Escape") onBack();
      else if (e.key.toLowerCase() === "n" && reel) watch(reel.title, reel.clips, reel.at + 1);
      else return;
      e.preventDefault();
    };
    const point = () => {
      tabbed.current = false;
    };
    window.addEventListener("keydown", press);
    window.addEventListener("pointerdown", point, true);
    return () => {
      window.removeEventListener("keydown", press);
      window.removeEventListener("pointerdown", point, true);
    };
  });

  const loaded = () => {
    const v = video.current;
    if (!v) return;
    setTrouble(null);
    v.playbackRate = speed;
    if (bound.current) return arrive();
    if (resume.current?.video === id) {
      v.currentTime = resume.current.time;
      if (resume.current.playing) play(v);
    }
    resume.current = null;
    const clip = reel?.clips[reel.at];
    if (clip && clip.video === id && !started.current) {
      started.current = true;
      show(clip.from_ms, clip.to_ms);
    }
  };

  const failed = () =>
    setTrouble(
      source?.is_copy
        ? "The playback copy couldn't be played."
        : "This computer can't play the original file. It will play once the playback copy is ready.",
    );

  // The rally this moment is in, or else the one it is just before or after.
  const near = (pad: number) => rallies.find((r) => time * 1000 >= r.from_ms - pad && time * 1000 <= r.to_ms + pad);
  const current = near(0) ?? near(1500);
  // Which team is at the near end, from this rally or the last one that knew.
  const nearTeam =
    (current?.near_team ? current : null)?.near_team ??
    ([...rallies].reverse().find((r) => r.from_ms <= time * 1000 && r.near_team) ?? rallies.find((r) => r.near_team))?.near_team ??
    0;
  const sides = teamSides(camera, nearTeam);
  /** Now, on the match's timeline, in ms. */
  const now = begin + time * 1000;
  /** How many rallies the videos before this one have. */
  const earlier = several ? whole.rallies.filter((r) => r.from_ms < begin).length : 0;
  /** What is said where each video starts. */
  const headings: Heading[] = several
    ? parts.map((e, i) => ({ ms: whole.begins[i], name: e.video.name, says: !i ? "" : e.group?.carries_on ? "score carries on" : "a new set" }))
    : [];
  const next = parts[at + 1];
  /** The videos held: the one on screen, the one after as its turn comes, and the one just left until there is a picture. */
  const soon = !!next && duration_s - time < READY;
  const held = parts.filter((e) => e.video.id === id || e.video.id === left || (soon && e === next));
  // Its first boxes too, so that nobody loses theirs on the way.
  const opening = soon ? read[next.video.id]?.segments[0]?.n : undefined;
  useEffect(() => {
    if (next && opening !== undefined) load(next.video.id, opening);
  }, [next?.video.id, opening, load]);

  const bases = new Set(steps.map((s) => s.choice.replace("manual:", "")));
  const versionName = steps.some((s) => s.choice.startsWith("manual:"))
    ? bases.size === 1
      ? `Custom · based on ${modelName(versions.find((v) => bases.has(v.id)))}`
      : "Custom · mixed by step"
    : (versions.find((v) => v.active)?.label ?? "Mixed by step");

  const courtWanted = !!people && !people.court && !people.finding;
  const courtSays = people?.finding ? "Finding court…" : people?.court ? (people.automatic ? "Check court · Auto" : "Check court ✓") : people?.review_court ? "Review court" : "Mark the court";

  const touched = whole.rallies.some((r) => r.touches.length > 0);
  const tabs: [Panel, string][] = [
    ...(found ? [["rallies", "Rallies"] as [Panel, string]] : []),
    ...(touched ? [["actions", "Actions"] as [Panel, string]] : []),
    ...(people && people.people.length > 0 ? [["teams", "Teams"] as [Panel, string]] : []),
    ["playlists", "Playlists"],
    ["export", "Export"],
  ];
  const beside = tabs.find(([p]) => p === panel)?.[0] ?? null;
  if (beside) lastPanel.current = beside;
  /** The list auto play goes through: the one open, or the last one that was once the panel is put away. */
  const going = beside ?? lastPanel.current;
  const line = useMemo(() => {
    const { rallies, people, begins, length } = whole;
    if (going === "rallies") {
      const f = rallyWithin(sift, people, (team) => ignored[team - 1] ?? false);
      return rallyStretches(rallies.filter((r) => rallyPasses(r, f, people, only)), begins, length);
    }
    if (going !== "actions") return [];
    const f = within(pick, only, people);
    return actionStretches(moments(rallies, people, only).filter((m) => passes(m, f)), begins, length);
  }, [going, whole, sift, pick, ignored, only]);
  /** Whether auto play decides what comes next: moments being watched and a rally being checked have their own order. */
  const leads = auto && !reel && !checking && line.length > 0;
  /** Plays on from a moment on the match's timeline, in ms, in whichever video it is. */
  const goOnFrom = (ms: number) => {
    const n = partAt(whole.begins, ms);
    const time = (ms - whole.begins[n]) / 1000;
    if (n !== at) return hop(n, time, true);
    seek(time);
    if (video.current?.paused) play(video.current);
  };
  follow.current = (ended) => {
    if (!leads) return false;
    // Still on the way to somewhere: left alone until it is there.
    if (moving.current) return !ended;
    const ms = begin + shown.current * 1000;
    if (!ended && covers(line, ms)) return true;
    // The next can start right where the video on screen ends.
    const next = following(line, ended ? (whole.begins[at + 1] ?? whole.length) - 1 : ms);
    if (next) goOnFrom(next.from);
    else video.current?.pause();
    return true;
  };
  settled.current = () => {
    if (dragging.current || !moving.current) return;
    const { to } = moving.current;
    moving.current = null;
    if (!auto || checking) return;
    // Where neither list is open, it is the rallies that count.
    const list = line.length ? line : rallyStretches(whole.rallies, whole.begins, whole.length);
    if (!list.length || covers(list, to)) return;
    setAuto(false);
    if (line.length) setTold("Auto play is off: this part isn't listed");
  };
  const title = parts.map((e) => e.video.name).join(" + ") || entry.video.name;
  /** How long it all is, in seconds. */
  const length_s = several ? whole.length / 1000 : duration_s;
  /** Goes to the nearest video before or after that has rallies to look at in 3D. */
  const reconstructable = (by: 1 | -1) => {
    for (let n = at + by; n >= 0 && n < parts.length; n += by) {
      const ready = read[parts[n].video.id]?.rallies.filter((r) => !r.void && r.to_ms > r.from_ms) ?? [];
      const r = by > 0 ? ready[0] : ready.at(-1);
      if (r) return () => hop(n, r.from_ms / 1000, false);
    }
    return undefined;
  };
  /** Opens something over the match, with the video stopped. */
  const over = (open: () => void) => () => {
    video.current?.pause();
    open();
  };

  return (
    <TeamNames.Provider value={teams}>
    <TeamSides.Provider value={sides}>
    <TeamsIgnored.Provider value={ignored}>
    <main className="relative flex h-full flex-col gap-3 p-3 max-lg:gap-2 max-lg:p-2">
      <header className="match-head">
        <button className="tool icon-only" onClick={onBack} aria-label={backTo === "matches" ? "← Matches" : `← Back to ${backTo}`} title={`Back to ${backTo} (Esc)`}><Icon name="back" size={18} /></button>
        <div className="match-title">
          <h1 className="truncate text-[15px] font-semibold leading-tight" title={title}>{title}</h1>
          <p className="truncate text-xs leading-tight text-dim" role="status">
            <span className="status-dot" data-state={entry.job.state} aria-hidden="true" />
            {several && `Video ${at + 1} of ${parts.length}, ${entry.video.name} · `}
            {people?.finding ? "Finding the court…" : people?.working ? "Working out who is who…" : describe(entry)}
          </p>
        </div>
        <div className="tools" role="group" aria-label="Look closer">
          {rallies.some((r) => !r.void && r.to_ms > r.from_ms) && (
            <Tool icon="cube" aria-haspopup="dialog" title="Reconstruction" onClick={over(() => {
              stopAt.current = null;
              setReconstructing(true);
            })}>Reconstruction</Tool>
          )}
          {whole.rallies.length > 0 && <Tool icon="report" title="Metrics" onClick={over(() => setReporting(true))}>Metrics</Tool>}
        </div>
        <div className="tools ml-auto" role="group" aria-label="Set up">
          {several && <Tool icon="group" onClick={over(onArrange)} aria-haspopup="dialog" title="The videos of this match: their order, where a set goes on, and which team is which">{parts.length} videos, one match</Tool>}
          <Tool icon="layers" className={`min-w-0 ${courtWanted ? "wanted" : ""}`} onClick={() => setChoosing(true)} aria-haspopup="dialog" title={`Version: ${versionName}`}>
            Version: {versionName}
          </Tool>
        </div>
        <button className="tool icon-only" aria-label="Side panel" title={beside ? "Hide the side panel" : "Show the side panel"} aria-pressed={!!beside}
          onClick={() => setPanel(beside ? null : tabs.some(([p]) => p === lastPanel.current) ? lastPanel.current : tabs[0][0])}>
          <Icon name="panel" size={18} />
        </button>
      </header>

      {courtWanted && (
        <p className="notice">{several && `Video ${at + 1}, ${entry.video.name}: `}{people?.review_court
          ? "The court fit is uncertain. Open Version, then Review court, to check the lines or adjust one half."
          : "Open Version, then Mark the court, to tell players apart and leave out spectators and other courts."}</p>
      )}
      <div className="flex min-h-0 flex-1 gap-3 max-lg:gap-2">
      <div className="stage isolate">
        {held.map((e) => {
          const from = read[e.video.id]?.source;
          if (!from) return null;
          if (e.video.id !== id)
            return <video key={e.video.id} src={api.url(from.path)} preload="auto" aria-hidden="true" className={`absolute inset-0 -z-10 h-full w-full object-contain ${e.video.id === left ? "" : "invisible"}`} />;
          return (
            <video
              key={e.video.id}
              ref={video}
              src={api.url(from.path)}
              className="h-full w-full object-contain"
              preload="auto"
              onLoadedMetadata={loaded}
              onSeeked={() => {
                seeked();
                setLeft(null);
              }}
              onLoadedData={() => !bound.current && setLeft(null)}
              onPlay={() => setPlaying(true)}
              onPause={(e) => !e.currentTarget.ended && setPlaying(false)}
              onEnded={() => {
                setPlaying(false);
                ended();
              }}
              onError={failed}
              onClick={toggle}
            />
          );
        })}
        <canvas
          ref={canvas}
          className="pointer-events-none absolute"
          aria-hidden="true"
        />
        {score && whole.rallies.length > 0 && <Score at={scoreAt(whole.rallies, now)} />}
        {replay && rallies.length > 0 && <Replay id={id} ms={time * 1000} rally={current} stamp={reloads} />}
        {map && rallies.length > 0 && <LiveMap id={id} ms={time * 1000} rally={current} stamp={reloads} />}
        {trouble && <p role="alert" className="notice absolute inset-x-3 top-3 bg-panel shadow-lg">{trouble}</p>}
        {told && <p role="status" className="absolute inset-x-3 bottom-3 mx-auto w-fit rounded-xl border border-line-2 bg-panel px-4 py-2 text-sm font-medium shadow-lg">{told}</p>}
      </div>
      {/* What went wrong has been read once the next thing is done here. */}
      {beside && (
        <div className="side" onPointerDownCapture={() => setTrouble(null)} onKeyDownCapture={() => setTrouble(null)}>
          <div className="side-tabs" role="group" aria-label="Side panel shows">
            {tabs.map(([p, name]) => (
              <button key={p} aria-pressed={beside === p} onClick={() => setPanel(p)}>{name}</button>
            ))}
          </div>
          {beside === "rallies" && (
            <aside className="side-body" aria-label="Rallies in this match">
              <Rallies video={id} rallies={whole.rallies} periods={whole.periods} duration_ms={several ? whole.length : duration_s * 1000} people={whole.people} videos={headings} near={whole.near} now={now} undoable={undoable} filter={sift} setFilter={setSift} auto={auto} setAuto={setAuto} onCheck={setChecking} show={showWhole} edit={correct} undo={undo} add={addWhole} />
            </aside>
          )}
          {beside === "actions" && (
            <aside className="side-body" aria-label="Actions in this match">
              <Actions video={id} rallies={whole.rallies} people={whole.people} begins={whole.begins} now={now} filter={pick} setFilter={setPick} auto={auto} setAuto={setAuto} show={(ms, until) => showWhole(ms, leads ? until : undefined)} add={addWhole} />
            </aside>
          )}
          {beside === "playlists" && (
            <Playlists
              video={id}
              lists={lists}
              open={list}
              setOpen={setList}
              watching={reel?.playlist === undefined ? null : { list: reel.playlist, at: reel.at }}
              play={playList}
              exportList={(l) => exportOf(`list${l.id}`)}
              onChanged={readLists}
              onError={(e) => setTrouble(String(e))}
            />
          )}
          {beside === "export" && (
            <Export match={nameOf(parts)} choices={choices()} chosen={exporting} choose={setExporting} onError={(e) => setTrouble(String(e))} />
          )}
          {beside === "teams" && several && (
            <div className="part-pick" role="group" aria-label="Whose players">
              <p className="text-xs text-dim">Players are named video by video. The same name is one player for the whole match.</p>
              <div className="flex gap-1.5">
                {parts.map((e, i) => (
                  <button key={e.video.id} className="filter flex min-w-0 flex-1 items-center justify-center gap-1.5" aria-pressed={i === at} title={e.video.name} onClick={() => i !== at && hop(i, 0, false)}>
                    <span className="part-number">{i + 1}</span><span className="truncate">{e.video.name}</span>
                  </button>
                ))}
              </div>
            </div>
          )}
          {beside === "teams" && source && people && (
            <Players
              key={id}
              id={id}
              src={api.url(source.path)}
              people={people}
              onChanged={() => Promise.all([lookAtPeople(), refreshVersions()]).then(() => {})}
              onTeams={renamed}
              onSeek={(t) => {
                video.current?.pause();
                moved(begin + t * 1000);
                seek(t);
              }}
              onError={setTrouble}
            />
          )}
        </div>
      )}
      </div>
      {reel && (
        <div className="reel" role="status" data-testid="reel">
          <span className="min-w-0 flex-1 truncate">
            {reel.title} · {reel.at + 1} of {reel.clips.length}
          </span>
          <button className="button" disabled={reel.at === 0} onClick={() => watch(reel.title, reel.clips, reel.at - 1)}>Previous</button>
          <button className="button" onClick={() => watch(reel.title, reel.clips, reel.at)}>Again</button>
          <button className="button" disabled={reel.at + 1 >= reel.clips.length} onClick={() => watch(reel.title, reel.clips, reel.at + 1)}>
            Next <kbd>N</kbd>
          </button>
          {reel.playlist === undefined && (
            <>
              <button className="button" onClick={backToMetrics}>{reel.back === "player" ? "Back to player" : reel.back === "team" ? "Back to team" : "Back to metrics"}</button>
              <button className="button" onClick={(e) => addTo(reel.clips.length === 1 ? "this moment" : `these ${reel.clips.length} moments`, clipShots(reel.clips, reel.title), e.currentTarget)}>Add to playlist</button>
            </>
          )}
          <button className="button" onClick={() => exportOf(reel.playlist === undefined ? "reel" : `list${reel.playlist}`)}>Export</button>
          <button className="button" onClick={() => setReel(null)} aria-label="Stop watching these">×</button>
        </div>
      )}
      {adding && (
        <AddToPlaylist
          adding={adding}
          lists={lists}
          onAdded={(said) => {
            setAdding(null);
            setTold(said);
            void readLists();
          }}
          onClose={() => setAdding(null)}
          onError={(e) => setTrouble(String(e))}
        />
      )}
      {/* Set aside while the court is open, and back once that is done. */}
      {choosing && !marking && (
        <Versions of={several ? `${entry.video.name}, video ${at + 1} of this match` : undefined} versions={versions} steps={steps} choose={chooseVersion} remove={removeVersion} interpolate={interpolate} move={showMoving} importFile={importFile} exportFile={exportFile} structure={api.externalStructure} court={{ says: courtSays, wanted: courtWanted, open: over(() => setMarking(true)) }} analysis={{ says: describe(entry), busy: entry.job.state === "queued" || entry.job.state === "running", took: took(entry) }} reanalyse={() => api.control(id, "reanalyse")} onClose={() => setChoosing(false)} />
      )}
      {reconstructing && (
        <Suspense fallback={<div className="screen z-30 grid place-items-center bg-bg">Loading reconstruction…</div>}>
          <Reconstruction key={id} id={id} name={entry.video.name} fps={fps} now={time * 1000} rallies={rallies} people={people?.people ?? []}
            from={{ ms: begin, rallies: earlier, score: starts }} back={reconstructable(-1)} onward={reconstructable(1)}
            onClose={ms => { setReconstructing(false); goWhole((begin + ms) / 1000); }} />
        </Suspense>
      )}
      {reporting && (
        <Metrics videos={parts.map((e) => ({ id: e.video.id, name: e.video.name }))} technique title={title} data={report} teams={teams} play={playClips} onClose={() => setReporting(false)} />
      )}
      {marking && <Court id={id} onClose={() => { setMarking(false); void lookAtPeople(); void refreshVersions(); }} />}

      <div className="deck">
        {several && (
          <div className="parts" role="group" aria-label="The videos of this match, in order">
            {parts.map((e, i) => (
              <button key={e.video.id} style={{ width: `${((e.video.duration_s * 1000) / whole.length) * 100}%` }} aria-current={i === at} tabIndex={-1}
                title={`Video ${i + 1} of ${parts.length}: ${e.video.name}${headings[i].says ? `, ${headings[i].says}` : ""}`} onClick={() => goWhole(whole.begins[i] / 1000)}>
                <span className="part-number">{i + 1}</span><span className="truncate">{e.video.name}</span>
                {headings[i].says && <span className="parts-join truncate">{headings[i].says}</span>}
              </button>
            ))}
          </div>
        )}
        {found && <Sets rallies={whole.rallies} begins={whole.begins} duration_ms={length_s * 1000} show={showWhole} />}
        {found && <Timeline rallies={whole.rallies} periods={whole.periods} begins={whole.begins} duration_ms={length_s * 1000} show={showWhole} />}
        <Slider.Root
          className="scrub"
          min={0}
          max={length_s}
          step={0.01}
          value={[Math.min(now / 1000, length_s)]}
          onValueChange={([t]) => goWhole(t)}
          onPointerDown={() => (dragging.current = true)}
          onLostPointerCapture={() => {
            dragging.current = false;
            settled.current();
          }}
        >
          <Slider.Track className="scrub-track">
            {/* The analysed part of the video. */}
            {parts.map((e, i) => (
              <span
                key={e.video.id}
                className="absolute inset-y-0 rounded-full bg-line-2"
                style={{ left: `${(whole.begins[i] / 1000 / length_s) * 100}%`, width: `${(Math.min(e.video.duration_s, ((read[e.video.id] ?? UNREAD).segments.at(-1)?.last_ms ?? 0) / 1000) / length_s) * 100}%` }}
              />
            ))}
            <Slider.Range className="absolute h-full rounded-full bg-accent" />
            {whole.begins.slice(1).map((ms) => <span key={ms} className="scrub-join" style={{ left: `${(ms / 1000 / length_s) * 100}%` }} />)}
          </Slider.Track>
          <Slider.Thumb className={`scrub-thumb ${found ? "with-line" : ""}`} aria-label="Position in the video" />
        </Slider.Root>

        <div className="controls">
          <div className="controls-part">
            <span className="mr-1 whitespace-nowrap text-sm font-medium">{clock(now / 1000, true)} <span className="font-normal text-dim">/ {clock(length_s)}</span></span>
            <select className="picker" aria-label="Speed" title="Speed ([ and ])" value={speed} onChange={(e) => rate(Number(e.target.value))}>
              {SPEEDS.map((s) => <option key={s} value={s}>{s}×</option>)}
            </select>
            <Toggle icon="skip" label="Rallies only" shortcut="O" on={onlyRallies} set={setOnlyRallies} />
            <Toggle icon="loop" label="Loop" shortcut="L" on={loop} set={setLoop} />
          </div>
          <div className="controls-part">
            <button className="tool icon-only" onClick={() => step(-1)} aria-label="Back one picture" title="Back one picture (,)"><Icon name="previous" size={18} /></button>
            <button className="play" onClick={toggle} aria-label={playing ? "Pause" : "Play"} title={playing ? "Pause (Space)" : "Play (Space)"}><Icon name={playing ? "pause" : "play"} size={22} /></button>
            <button className="tool icon-only" onClick={() => step(1)} aria-label="Forward one picture" title="Forward one picture (.)"><Icon name="next" size={18} /></button>
          </div>
          <div className="controls-part justify-end">
            <Tool icon="compare" onClick={compareNow} aria-pressed={!!pinned} title="Hold this moment, then compare it with another (C)">
              {pinned ? "Compare with held" : "Hold to compare"}
            </Tool>
            {pinned && (
              <button className="tool" onClick={() => compare(null)} aria-label="Let go of the held moment" title="Let go of the held moment">
                {clock(pinned.from_ms / 1000)} <Icon name="close" size={13} />
              </button>
            )}
            <div className="toggles" role="group" aria-label="Shown on the video">
              {LAYERS.map(([name, label, key, icon]) => (
                <Toggle key={name} icon={icon} label={label} shortcut={key} on={layers[name]} set={(on) => setLayers((l) => ({ ...l, [name]: on }))} />
              ))}
              <Toggle icon="score" label="Score" shortcut="S" on={score} set={setScore} />
              <Toggle icon="map" label="Map" shortcut="M" on={map} set={setMap} />
              <Toggle icon="cube" label="3D" shortcut="D" on={replay} set={setReplay} />
            </div>
          </div>
        </div>
      </div>
    </main>
    </TeamsIgnored.Provider>
    </TeamSides.Provider>
    </TeamNames.Provider>
  );
}

const NOBODY: People["people"] = [];

/** Starts playing. A pause that arrives before it has started isn't an error. */
function play(v: HTMLVideoElement) {
  v.play().catch((e: DOMException) => {
    if (e.name !== "AbortError") throw e;
  });
}
