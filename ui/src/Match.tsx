import * as Slider from "@radix-ui/react-slider";
import * as Switch from "@radix-ui/react-switch";
import { open as choosePath, save as chooseFile } from "@tauri-apps/plugin-dialog";
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Reel } from "./App";
import type { Clip } from "./bindings/Clip";
import type { CourtLines } from "./bindings/CourtLines";
import type { Edit } from "./bindings/Edit";
import type { Entry } from "./bindings/Entry";
import type { Key } from "./bindings/Key";
import type { Keyframes } from "./bindings/Keyframes";
import type { Mark } from "./bindings/Mark";
import type { MatchState } from "./bindings/MatchState";
import type { Rally } from "./bindings/Rally";
import type { People } from "./bindings/People";
import type { Playback } from "./bindings/Playback";
import type { Report as ReportData } from "./bindings/Report";
import type { Segment } from "./bindings/Segment";
import type { StepInfo } from "./bindings/StepInfo";
import type { VersionInfo } from "./bindings/VersionInfo";
import { clock, describe } from "./format";
import { Court } from "./Court";
import { draw, drawActions, drawCourt, type Known, type Layers, nearest, parseSegment, type SegmentData } from "./overlay";
import { KeyframeBar } from "./Keyframes";
import { type Drag, drawKeyframes, keyAt, keysOf, kept, move, press, shownValue, type Target } from "./keyframing";
import { Players } from "./Players";
import { Actions } from "./Actions";
import { type ActionFilter, NO_FILTER, passes, teamOf } from "./actionFilter";
import { Rallies, scoreAt, Timeline } from "./Rallies";
import { LiveMap, Replay, useCamera } from "./Replay";
import { Report } from "./Report";
import { TechniqueView } from "./Technique";
import { modelName, Versions } from "./Versions";
import { Naming } from "./Naming";
import { keep, Saved } from "./Saved";
import { TEAM_COLOURS, TeamNames, TeamSides, teamSides, useTeamName, useTeamSide } from "./teams";

const Reconstruction = lazy(() => import("./Reconstruction"));
const SPEEDS = [0.25, 0.5, 1, 1.5, 2];
const LAYERS: [keyof Layers, string, string][] = [
  ["ball", "Ball", "B"],
  ["trail", "Ball trail", "T"],
  ["players", "People", "P"],
  ["actions", "Actions", "A"],
  ["zones", "Zones", "Z"],
];

type Props = {
  entry: Entry;
  onBack: () => void;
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

export function Match({ entry, onBack, reel, setReel, goTo, onReturn, pinned, compare }: Props) {
  const { id, fps, duration_s } = entry.video;
  const video = useRef<HTMLVideoElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [source, setSource] = useState<Playback | null>(null);
  const [segments, setSegments] = useState<Segment[]>([]);
  const [layers, setLayers] = useState<Layers>({ ball: true, trail: true, players: true, actions: true, zones: false });
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [trouble, setTrouble] = useState<string | null>(null);
  const [people, setPeople] = useState<People | null>(null);
  const [marking, setMarking] = useState(false);
  /** The panel asked for; until one is, rallies if there are any and people if not. */
  const [asked, setPanel] = useState<"rallies" | "actions" | "people" | "saved" | null>();
  /** What the actions list and the labels on the video are limited to. */
  const [pick, setPick] = useState<ActionFilter>(NO_FILTER);
  const [rallies, setRallies] = useState<Rally[]>([]);
  const [undoable, setUndoable] = useState(0);
  const [score, setScore] = useState(true);
  const [replay, setReplay] = useState(false);
  const [reconstructing, setReconstructing] = useState(false);
  const [map, setMap] = useState(false);
  const [onlyRallies, setOnlyRallies] = useState(false);
  const [loop, setLoop] = useState(false);
  const court = useRef<CourtLines | null>(null);
  const [reporting, setReporting] = useState(false);
  /** Technique, over the match. */
  const [studying, setStudying] = useState(false);
  const [report, setReport] = useState<ReportData | null>(null);
  const [teams, setTeams] = useState(["Team 1", "Team 2"]);
  const [naming, setNaming] = useState(false);
  const [versions, setVersions] = useState<VersionInfo[]>([]);
  const [steps, setSteps] = useState<StepInfo[]>([]);
  const camera = useCamera(id, [people?.court, people?.version, marking, steps.find(s => s.id === "court")?.choice].join());
  const [choosing, setChoosing] = useState(false);
  const [marks, setMarks] = useState<Mark[]>([]);
  /** The kept moment being drawn on. */
  const [drawing, setDrawing] = useState<number | null>(null);
  const stroke = useRef<[number, number][] | null>(null);
  /** What is being keyframed over the video, if anything is. */
  const [keying, setKeying] = useState<Target | null>(null);
  const [keys, setKeys] = useState<Keyframes>({ ball: [], people: [] });
  const [said, setSaid] = useState<string | null>(null);
  /** Counts the times the tracks were thrown away, so that the 3D view and map are read again too. */
  const [drawn, setDrawn] = useState(0);
  const drag = useRef<Drag | null>(null);
  /** Set once a dragged keyframe is saved, until the tracks with it arrive. */
  const settled = useRef(false);
  /** The time of the picture the overlay is showing. */
  const picture = useRef<number | null>(null);
  /** Whether the moment this screen was opened to show has been started. */
  const started = useRef(false);
  const reportVersion = useRef("");
  const gameVersion = useRef(0);
  const stopAt = useRef<number | null>(null);
  const vertical = useRef(false);
  const reached = useRef<() => void>(() => {});

  // What the drawing code reads. Refs, so that it never waits for React.
  const cache = useRef(new Map<number, SegmentData | "loading">());
  /** Tracks as they were, drawn while those read again are on their way. */
  const previous = useRef(new Map<number, SegmentData>());
  const shown = useRef(0);
  const known = useRef(new Map<number, Known>());
  const version = useRef(0);
  const state = useRef({ segments, layers, rallies, marks, pick, people, keying, keys });
  state.current = { segments, layers, rallies, marks, pick, people, keying, keys };
  /** The stretch last asked to play, for playing it round again. */
  const lastPlayed = useRef<[number, number] | null>(null);
  const playWhat = useRef({ onlyRallies, loop });
  playWhat.current = { onlyRallies, loop };
  const wanted = useRef<number | null>(null);
  const resume = useRef<{ time: number; playing: boolean } | null>(null);
  const panel = asked !== undefined ? asked : rallies.length > 0 ? "rallies" : "people";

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
    const { segments, layers, rallies, marks, pick, people, keying, keys } = state.current;
    for (const mark of marks) {
      // The picture on screen at a moment began up to a picture earlier.
      if (mark.drawing && ms >= mark.from_ms - 2 * half && ms <= mark.to_ms + half) drawStrokes(g, mark.drawing, ratio);
    }
    if (stroke.current) drawStrokes(g, JSON.stringify([stroke.current]), ratio);
    if (layers.zones && court.current) drawCourt(g, court.current, ratio);
    if (layers.actions) drawActions(g, rallies, ms, ratio, (t, r) => passes({ touch: t, team: teamOf(t, r, people?.people ?? []) }, pick));
    const at = segments.findIndex((s) => ms >= s.first_ms - half && ms <= s.last_ms + half);
    // Load this segment and the next before they are needed.
    for (const s of at < 0 ? [] : segments.slice(at, at + 2)) {
      if (cache.current.has(s.n)) continue;
      cache.current.set(s.n, "loading");
      api.tracks(id, s.n).then(
        (buffer) => {
          cache.current.set(s.n, parseSegment(buffer));
          paint();
        },
        (e) => setTrouble(String(e)),
      );
    }
    const read = at < 0 ? undefined : cache.current.get(segments[at].n);
    const fresh = read !== undefined && read !== "loading";
    const data = fresh ? read : at < 0 ? undefined : previous.current.get(segments[at].n);
    c.dataset.media = ms.toFixed(2);
    delete c.dataset.frame;
    picture.current = null;
    if (!data) return;
    const index = nearest(data.times, ms);
    if (Math.abs(data.times[index] - ms) > half) return;
    draw(g, data, index, layers, ratio, known.current);
    picture.current = data.times[index];
    c.dataset.frame = String(data.times[index]);
    if (fresh && settled.current) {
      settled.current = false;
      drag.current = null;
    }
    if (keying && (keying.kind === "ball" || keying.person !== null)) {
      const held = drag.current?.t === data.times[index] ? drag.current : null;
      drawKeyframes(g, data, index, keying, keysOf(keys, keying), held, ratio);
    }
  }, [id, fps]);
  /** Reads the tracks again, drawing the old ones until the new arrive. */
  const reload = useCallback(() => {
    setDrawn((n) => n + 1);
    for (const [n, data] of cache.current) if (data !== "loading") previous.current.set(n, data);
    cache.current = new Map();
    paint();
  }, [paint]);

  // Draw each picture as it is presented, using that picture's own timestamp.
  useEffect(() => {
    const v = video.current;
    if (!v) return;
    let handle = 0;
    const presented = (_: number, meta: VideoFrameCallbackMetadata) => {
      shown.current = meta.mediaTime;
      paint();
      setTime(meta.mediaTime);
      const ms = meta.mediaTime * 1000;
      if (stopAt.current !== null && ms >= stopAt.current) {
        stopAt.current = null;
        v.pause();
        reached.current();
      } else if (stopAt.current === null && !v.paused && !v.seeking && playWhat.current.onlyRallies) {
        // Between rallies, jump to just before the next one.
        const live = state.current.rallies.filter((r) => !r.void);
        if (live.length && !live.some((r) => ms >= r.from_ms - 1200 && ms <= r.to_ms + 1500)) {
          const next = live.find((r) => r.from_ms > ms);
          if (next) v.currentTime = Math.max(0, next.from_ms - 1000) / 1000;
          else v.pause();
        }
      }
      handle = v.requestVideoFrameCallback(presented);
    };
    handle = v.requestVideoFrameCallback(presented);
    const resized = new ResizeObserver(paint);
    resized.observe(v);
    return () => {
      v.cancelVideoFrameCallback(handle);
      resized.disconnect();
    };
  }, [paint, source]);
  useEffect(paint, [paint, segments, layers, rallies, marks, pick, people, keying, keys]);
  useEffect(() => {
    void api.courtLines(id).then(
      (found) => {
        court.current = found;
        paint();
      },
      (e) => setTrouble(String(e)),
    );
    // The steps: the court and the boxes follow the version chosen for them.
  }, [id, marking, paint, steps, people?.court]);

  const lookAtPeople = useCallback(async () => {
    try {
      const now = await api.people(id);
      // New answers mean the boxes must be read again.
      if (now.version !== version.current) {
        version.current = now.version;
        known.current = new Map(now.people.map((p) => [p.id, p]));
        reload();
      }
      setPeople((old) => (JSON.stringify(old) === JSON.stringify(now) ? old : now));
    } catch (e) {
      setTrouble(String(e));
    }
  }, [id, reload]);

  const takeMatch = useCallback((now: MatchState) => {
    setUndoable(now.undoable);
    if (now.game) {
      gameVersion.current = now.version;
      setRallies(now.game.rallies);
      // The ball shown is the match's, so it is read again with it.
      reload();
    }
  }, [reload]);
  const lookAtMatch = useCallback(async () => {
    try {
      takeMatch(await api.game(id, gameVersion.current));
    } catch (e) {
      setTrouble(String(e));
    }
  }, [id, takeMatch]);
  const refreshVersions = useCallback(
    () =>
      Promise.all([api.versions(id), api.versionSteps(id)]).then(
        ([versions, steps]) => {
          setVersions(versions);
          setSteps(steps);
        },
        (e) => setTrouble(String(e)),
      ),
    [id],
  );
  useEffect(() => void refreshVersions(), [refreshVersions]);
  /** Reads everything again from the version chosen, for one step or (without one) all. */
  const chooseVersion = async (version: string, step?: string) => {
    try {
      await (step ? api.chooseStep(id, step, version) : api.selectVersion(id, version));
      reportVersion.current = "";
      await Promise.all([refreshVersions(), lookAtMatch(), lookAtPeople()]);
      // The ball and boxes drawn are read again from the version now chosen.
      reload();
    } catch (e) {
      setTrouble(String(e));
    }
  };
  /** Fills in between sightings, or stops, and draws the match again. */
  const interpolate = async (step: string, on: boolean) => {
    // Ticked at once; what is saved is read back below.
    setSteps((had) => had.map((s) => (s.id === step ? { ...s, interpolate: on } : s)));
    try {
      await api.setInterpolation(id, step, on);
      await refreshVersions();
      reload();
    } catch (e) {
      setTrouble(String(e));
    }
  };
  /** Turns smoothing or predicting on or off, and draws the match again. */
  const showMoving = async (what: "smooth" | "predict", on: boolean) => {
    setSteps((had) => had.map((s) => (s.id === "people" ? { ...s, [what]: on } : s)));
    try {
      await api.setMoving(id, what, on);
      await refreshVersions();
      reload();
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
  // A change can make, or use up, a manual adjustment, which the version names.
  const changed = (now: MatchState) => {
    takeMatch(now);
    void refreshVersions();
  };
  const correct = (change: Edit) => void api.gameEdit(id, change).then(changed, (e) => setTrouble(String(e)));
  const undo = () => void api.gameUndo(id).then(changed, (e) => setTrouble(String(e)));

  // Follow the analysis: new segments, and the playback copy when it is ready.
  useEffect(() => {
    let live = true;
    const look = async () => {
      try {
        const [list, play] = await Promise.all([api.segments(id), api.playback(id)]);
        if (!live) return;
        setSegments((old) => (old.length === list.length ? old : list));
        setSource((old) => {
          if (old?.path === play.path) return old;
          const v = video.current;
          if (old && v) resume.current = { time: v.currentTime, playing: !v.paused };
          return play;
        });
      } catch (e) {
        if (live) setTrouble(String(e));
      }
    };
    void look();
    void lookAtPeople();
    void lookAtMatch();
    const timer = setInterval(() => {
      void look();
      void lookAtPeople();
      void lookAtMatch();
    }, 1000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [id, lookAtPeople, lookAtMatch]);

  const readKeys = useCallback(() => api.keyframes(id).then(setKeys, (e) => setTrouble(String(e))), [id]);
  // Which keyframes are in use follows the versions chosen.
  const isKeying = keying !== null;
  useEffect(() => {
    if (isKeying) void readKeys();
  }, [isKeying, steps, readKeys]);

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

  /** Goes to a moment, and if `until` is given plays up to it. */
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
    setReel({ title, clips, at, back: reel?.back ?? null });
    if (clip.video === id) show(clip.from_ms, clip.to_ms);
    else goTo(clip.video);
  };
  const playClips = (title: string, clips: Clip[]) => {
    if (!clips.length) return;
    setReporting(false);
    setStudying(false);
    const sorted = [...clips].sort((a, b) => a.video - b.video || a.from_ms - b.from_ms);
    setReel({ title, clips: sorted, at: 0, back: null });
    if (sorted[0].video === id) show(sorted[0].from_ms, sorted[0].to_ms);
    else goTo(sorted[0].video);
  };
  reached.current = () => {
    if (loop && lastPlayed.current) show(...lastPlayed.current);
    else if (reel && reel.at + 1 < reel.clips.length) watch(reel.title, reel.clips, reel.at + 1);
  };
  const backToReport = () => {
    video.current?.pause();
    if (reel?.back) onReturn();
    else setReporting(true);
  };

  const readNames = useCallback(() => {
    void api.matchLines().then(
      (lines) => {
        const line = lines.find((l) => l.info.video === id);
        if (line) setTeams(line.teams);
      },
      (e) => setTrouble(String(e)),
    );
  }, [id]);
  useEffect(readNames, [readNames]);

  /** The kept moments with every change made here, saved or not yet. */
  const latest = useRef<Mark[]>([]);
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  const unsaved = useRef(0);
  const readMarks = useCallback(
    () =>
      void api.marks(id).then(
        (found) => {
          // A read that crossed with a change is older than what is on screen.
          if (unsaved.current) return;
          latest.current = found;
          setMarks(found);
        },
        (e) => setTrouble(String(e)),
      ),
    [id],
  );
  useEffect(readMarks, [readMarks]);
  /** Saves one at a time and in order, then reads back once nothing is waiting. */
  const save = (write: () => Promise<unknown>) => {
    unsaved.current++;
    saving.current = saving.current
      .then(write)
      .catch((e) => setTrouble(String(e)))
      .then(() => {
        if (--unsaved.current === 0) readMarks();
      });
  };
  /** Changes part of a kept moment, on top of whatever else has just been changed. */
  const changeMark = (mark: number, change: Partial<Mark>) => {
    const old = latest.current.find((m) => m.id === mark);
    if (!old) return;
    const now = { ...old, ...change };
    latest.current = latest.current.map((m) => (m.id === mark ? now : m));
    setMarks(latest.current);
    save(() => api.saveMark(now));
  };
  /** Keeps the rally on screen, or a few seconds around this moment. */
  const keepNow = () => {
    const ms = shown.current * 1000;
    const r = rallies.find((r) => !r.void && ms >= r.from_ms - 1500 && ms <= r.to_ms + 1500);
    save(() => api.saveMark(keep(id, r ? r.from_ms - 1000 : ms - 4000, r ? r.to_ms + 1500 : ms + 4000)));
    setPanel("saved");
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
  const saveVideo = async (title: string, clips: Clip[]) => {
    const file = await chooseFile({ title: "Save these moments as a video", defaultPath: `${title}.mp4`, filters: [{ name: "Video", extensions: ["mp4"] }] });
    if (!file) return;
    setTrouble("Making the video…");
    api.highlights(clips, file, vertical.current, true).then(
      (blurred) =>
        setTrouble(`Saved to ${file}.${blurred ? " Faces are blurred where a person was found. Watch it before you share it: someone can be missed." : ""}`),
      (e) => setTrouble(String(e)),
    );
  };

  /** Where the pointer is, as fractions of the picture. */
  const spot = (e: React.PointerEvent): [number, number] => {
    const box = canvas.current!.getBoundingClientRect();
    return [(e.clientX - box.left) / box.width, (e.clientY - box.top) / box.height];
  };

  // The report is read while it is open, so that corrections show in it.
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
    if (v.paused) play(v);
    else v.pause();
  };

  const step = (by: number) => {
    const v = video.current;
    if (!v) return;
    v.pause();
    const ms = shown.current * 1000;
    let next = shown.current + by / fps;
    // Where the tracks are loaded, step to the real time of the neighbouring picture.
    for (const data of cache.current.values()) {
      if (data === "loading" || ms < data.times[0] - 1 || ms > data.times[data.times.length - 1] + 1) continue;
      const t = data.times[nearest(data.times, ms) + by];
      if (t !== undefined) next = t / 1000;
    }
    // To the middle of the picture, as a playback copy may stamp it up to half a
    // picture either way.
    seek(next + 0.49 / fps);
  };

  /** The tracks of the picture on screen, and where it is in them. */
  const onScreen = () => {
    const t = picture.current;
    for (const data of t === null ? [] : [...cache.current.values(), ...previous.current.values()]) {
      if (data === "loading") continue;
      const index = nearest(data.times, t!);
      if (data.times[index] === t) return { data, index };
    }
    return null;
  };
  const keyedPerson = keying?.kind === "player" ? keying.person : null;
  const keyedList = keying ? keysOf(keys, keying) : [];
  const goToKey = (ms: number) => {
    const v = video.current;
    if (!v) return;
    v.pause();
    stopAt.current = null;
    seek(ms / 1000 + 0.49 / fps);
  };
  const afterKeys = async () => {
    await Promise.all([readKeys(), refreshVersions()]);
    reload();
  };
  const setKey = (person: number | null, key: Key) => api.setKeyframe(id, person, key).then(afterKeys, (e) => setTrouble(String(e)));
  const removeKey = (person: number | null, t: number | null) => api.removeKeyframe(id, person, t).then(afterKeys, (e) => setTrouble(String(e)));
  const toggleKey = () => {
    const shot = onScreen();
    if (!keying || !shot || (keying.kind === "player" && keyedPerson === null)) return;
    const t = shot.data.times[shot.index];
    const here = keyAt(keyedList, t);
    setSaid(null);
    if (here) return void removeKey(keyedPerson, here.t_ms);
    const value = shownValue(shot.data, shot.index, keying);
    if (value) void setKey(keyedPerson, { t_ms: t, at: value, curved: false });
    else setSaid(keying.kind === "ball" ? "No ball is shown here: click where it is instead." : "Their box isn’t shown here: drag one over them, or click at their feet.");
  };
  /** Starts dragging the ball or a box, or chooses the player pressed on. */
  const grab = (e: React.PointerEvent) => {
    video.current?.pause();
    stopAt.current = null;
    const shot = onScreen();
    if (!keying || !shot) return;
    const box = canvas.current!.getBoundingClientRect();
    const playing = (p: number) => known.current.get(p)?.player ?? false;
    const started = press(shot.data, shot.index, keying, spot(e), [10 / box.width, 10 / box.height], (b) => playing(b.person));
    setSaid(null);
    if (!started) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = started;
    settled.current = false;
    if (keying.kind === "player" && started.person !== keyedPerson) setKeying({ kind: "player", person: started.person });
    paint();
  };
  const drop = () => {
    const d = drag.current;
    if (!d || settled.current) return;
    const list = keysOf(keys, d.person === null ? { kind: "ball" } : { kind: "player", person: d.person });
    const at = kept(d, list);
    if (!at) {
      drag.current = null;
      paint();
      return;
    }
    // Kept on screen where it was let go until it is read back.
    drag.current = { ...d, at, moved: true };
    paint();
    void setKey(d.person, { t_ms: d.t, at, curved: keyAt(list, d.t)?.curved ?? false }).then(() => {
      settled.current = true;
      paint();
    });
  };

  const rate = (to: number) => {
    setSpeed(to);
    if (video.current) video.current.playbackRate = to;
  };

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (reconstructing) return;
      const on = e.target as HTMLElement;
      if (reporting || naming || studying) {
        if (e.key === "Escape") {
          setReporting(false);
          setNaming(false);
          setStudying(false);
        }
        return;
      }
      if (marking || e.ctrlKey || e.metaKey || e.altKey || on.tagName === "SELECT" || on.tagName === "INPUT" || on.tagName === "TEXTAREA" || on.getAttribute("role") === "slider") return;
      if (e.key === " " && on.tagName === "BUTTON") return;
      if (keying) {
        const t = picture.current ?? shown.current * 1000;
        const to = e.key === "<" ? [...keyedList].reverse().find((k) => k.t_ms < t - 8) : e.key === ">" ? keyedList.find((k) => k.t_ms > t + 8) : undefined;
        const here = keyAt(keyedList, t);
        if (e.key === "Escape") setKeying(null);
        else if (e.key === "Delete" && here) void removeKey(keyedPerson, here.t_ms);
        else if (to) goToKey(to.t_ms);
        if (e.key === "Escape" || e.key === "Delete" || e.key === "<" || e.key === ">") return e.preventDefault();
      }
      const layer = LAYERS.find(([, , key]) => key.toLowerCase() === e.key.toLowerCase());
      if (layer) setLayers((l) => ({ ...l, [layer[0]]: !l[layer[0]] }));
      else if (e.key.toLowerCase() === "s") setScore((on) => !on);
      else if (e.key.toLowerCase() === "d") setReplay((on) => !on);
      else if (e.key.toLowerCase() === "m") setMap((on) => !on);
      else if (e.key.toLowerCase() === "o") setOnlyRallies((on) => !on);
      else if (e.key.toLowerCase() === "l") setLoop((on) => !on);
      else if (e.key.toLowerCase() === "k") keepNow();
      else if (e.key.toLowerCase() === "c") compareNow();
      else if (e.key === " ") toggle();
      else if (e.key === "ArrowLeft") seek(shown.current - 5);
      else if (e.key === "ArrowRight") seek(shown.current + 5);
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
    window.addEventListener("keydown", press);
    return () => window.removeEventListener("keydown", press);
  });

  const loaded = () => {
    const v = video.current;
    if (!v) return;
    setTrouble(null);
    v.playbackRate = speed;
    if (resume.current) {
      v.currentTime = resume.current.time;
      if (resume.current.playing) play(v);
      resume.current = null;
    }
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

  const bases = new Set(steps.map((s) => s.choice.replace("manual:", "")));
  const versionName = steps.some((s) => s.choice.startsWith("manual:"))
    ? bases.size === 1
      ? `Custom · based on ${modelName(versions.find((v) => bases.has(v.id)))}`
      : "Custom · mixed by step"
    : (versions.find((v) => v.active)?.label ?? "Mixed by step");

  return (
    <TeamNames.Provider value={teams}>
    <TeamSides.Provider value={sides}>
    <main className="relative flex h-full flex-col gap-2 p-3 max-lg:gap-1.5 max-lg:p-2 max-lg:text-[13px] max-lg:[&_.button]:px-2 max-lg:[&_.button]:py-1 max-lg:[&_kbd]:hidden">
      <header className="flex flex-wrap items-center gap-3 max-lg:gap-1.5">
        <button className="button" onClick={onBack}>← Matches</button>
        <h1 className="mr-auto font-semibold">{entry.video.name}</h1>
        <span className="text-sm text-dim" role="status">{describe(entry)}</span>
        {people?.working && <span className="text-sm text-warn" role="status">Working out who is who…</span>}
        <button className={`button ${people && !people.court && !people.finding ? "primary" : ""}`}
          onClick={() => { video.current?.pause(); setMarking(true); }} title="Check or override court detection">
          {people?.finding ? "Finding court…" : people?.court ? (people.automatic ? "Court · Auto" : "Court ✓")
            : people?.review_court ? "Review court" : "Mark the court"}
        </button>
        <button
          className={`button ${keying ? "primary" : ""}`}
          aria-pressed={!!keying}
          onClick={() => {
            video.current?.pause();
            setDrawing(null);
            setSaid(null);
            drag.current = null;
            setKeying(keying ? null : { kind: "ball" });
          }}
        >
          Keyframes
        </button>
        <button className="button min-w-0 max-w-full" onClick={() => setChoosing(true)} aria-haspopup="dialog" title={versionName}>
          <span className="truncate">Version: {versionName}</span>
        </button>
        {rallies.some(r => !r.void && r.to_ms > r.from_ms) && (
          <button className="button" aria-haspopup="dialog" onClick={() => {
            video.current?.pause();
            stopAt.current = null;
            setReconstructing(true);
          }}>
            Reconstruction
          </button>
        )}
        {rallies.length > 0 && (
          <button
            className="button"
            onClick={() => {
              video.current?.pause();
              setReporting(true);
            }}
          >
            Report
          </button>
        )}
        {rallies.some((r) => r.touches.length > 0) && (
          <button
            className="button"
            onClick={() => {
              video.current?.pause();
              setStudying(true);
            }}
          >
            Technique
          </button>
        )}
        {rallies.length > 0 && (
          <button className="button" onClick={() => setPanel(panel === "rallies" ? null : "rallies")} aria-pressed={panel === "rallies"}>Rallies</button>
        )}
        {rallies.some((r) => r.touches.length > 0) && (
          <button className="button" onClick={() => setPanel(panel === "actions" ? null : "actions")} aria-pressed={panel === "actions"}>Actions</button>
        )}
        {people && people.people.length > 0 && (
          <button className="button" onClick={() => setPanel(panel === "people" ? null : "people")} aria-pressed={panel === "people"}>People</button>
        )}
        {people && people.people.some((p) => p.player) && (
          <button
            className="button"
            onClick={() => {
              video.current?.pause();
              setNaming(true);
            }}
          >
            Teams & names
          </button>
        )}
        <button className="button" onClick={() => setPanel(panel === "saved" ? null : "saved")} aria-pressed={panel === "saved"}>Kept{marks.length ? ` (${marks.length})` : ""}</button>
      </header>

      {people && !people.court && !people.finding && (
        <p className="text-sm text-warn">{people.review_court
          ? "The court fit is uncertain. Review the lines or adjust one half to use it."
          : "Mark the court to tell players apart and leave out spectators and other courts."}</p>
      )}
      <div className="flex min-h-0 flex-1 gap-2">
      <div className="relative min-w-0 flex-1 bg-black">
        {source && (
          <video
            ref={video}
            src={api.url(source.path)}
            className="h-full w-full object-contain"
            preload="auto"
            onLoadedMetadata={loaded}
            onSeeked={seeked}
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
            onError={failed}
            onClick={toggle}
          />
        )}
        <canvas
          ref={canvas}
          className={`absolute ${drawing === null && !keying ? "pointer-events-none" : "cursor-crosshair touch-none"}`}
          aria-hidden="true"
          onPointerDown={(e) => {
            if (keying) return grab(e);
            if (drawing === null) return;
            e.currentTarget.setPointerCapture(e.pointerId);
            stroke.current = [spot(e)];
          }}
          onPointerMove={(e) => {
            if (keying) {
              if (!drag.current || settled.current || !e.buttons) return;
              drag.current = move(drag.current, spot(e));
              return paint();
            }
            if (!stroke.current) return;
            stroke.current.push(spot(e));
            paint();
          }}
          onPointerUp={() => {
            if (keying) return drop();
            const mark = latest.current.find((m) => m.id === drawing);
            const line = stroke.current;
            stroke.current = null;
            if (!mark || !line || line.length < 2) return;
            const had: [number, number][][] = mark.drawing ? JSON.parse(mark.drawing) : [];
            changeMark(mark.id, { drawing: JSON.stringify([...had, line]) });
          }}
        />
        {score && rallies.length > 0 && <Score at={scoreAt(rallies, time * 1000)} />}
        {replay && rallies.length > 0 && <Replay id={id} ms={time * 1000} rally={current} stamp={drawn} />}
        {map && rallies.length > 0 && <LiveMap id={id} ms={time * 1000} rally={current} stamp={drawn} />}
        {trouble && <p role="alert" className="absolute inset-x-0 top-0 bg-panel p-2 text-warn">{trouble}</p>}
      </div>
      {panel === "rallies" && rallies.length > 0 && (
        <aside className="flex w-[clamp(15rem,28vw,20rem)] shrink-0 flex-col" aria-label="Rallies in this match">
          <Rallies rallies={rallies} people={people?.people ?? []} now={time * 1000} undoable={undoable} show={show} edit={correct} undo={undo} />
        </aside>
      )}
      {panel === "actions" && rallies.length > 0 && (
        <aside className="flex w-[clamp(15rem,28vw,20rem)] shrink-0 flex-col" aria-label="Actions in this match">
          <Actions rallies={rallies} people={people?.people ?? []} now={time * 1000} filter={pick} setFilter={setPick} show={show} />
        </aside>
      )}
      {panel === "saved" && (
        <Saved
          marks={marks}
          drawing={drawing}
          show={show}
          change={changeMark}
          remove={(mark) => save(() => api.removeMark(mark))}
          draw={(m) => {
            if (m) setKeying(null);
            setDrawing(m?.id ?? null);
          }}
          save={(title, clips) => void saveVideo(title, clips)}
        />
      )}
      {panel === "people" && source && people && people.people.length > 0 && (
        <Players
          id={id}
          src={api.url(source.path)}
          people={people}
          onChanged={() => Promise.all([lookAtPeople(), refreshVersions()]).then(() => {})}
          onSeek={(t) => {
            video.current?.pause();
            seek(t);
          }}
          onError={setTrouble}
        />
      )}
      </div>
      {reel && (
        <div className="flex flex-wrap items-center gap-2 rounded border border-accent px-2 py-1 text-sm" role="status" data-testid="reel">
          <span className="min-w-0 flex-1 truncate">
            {reel.title} · {reel.at + 1} of {reel.clips.length}
          </span>
          <button className="button" disabled={reel.at === 0} onClick={() => watch(reel.title, reel.clips, reel.at - 1)}>Previous</button>
          <button className="button" onClick={() => watch(reel.title, reel.clips, reel.at)}>Again</button>
          <button className="button" disabled={reel.at + 1 >= reel.clips.length} onClick={() => watch(reel.title, reel.clips, reel.at + 1)}>
            Next <kbd>N</kbd>
          </button>
          <button className="button" onClick={backToReport}>{reel.back === "player" ? "Back to player" : reel.back === "team" ? "Back to team" : "Back to report"}</button>
          <label className="flex items-center gap-1">
            <input type="checkbox" onChange={(e) => (vertical.current = e.target.checked)} />
            9:16
          </label>
          <button className="button" onClick={() => void saveVideo("highlights", reel.clips)}>Save video…</button>
          <button className="button" onClick={() => setReel(null)} aria-label="Stop watching these">×</button>
        </div>
      )}
      {choosing && (
        <Versions versions={versions} steps={steps} choose={chooseVersion} remove={removeVersion} interpolate={interpolate} move={showMoving} importFile={importFile} onClose={() => setChoosing(false)} />
      )}
      {reconstructing && (
        <Suspense fallback={<div className="screen z-30 grid place-items-center bg-bg">Loading reconstruction…</div>}>
          <Reconstruction id={id} fps={fps} now={time * 1000} rallies={rallies} people={people?.people ?? []}
            onClose={ms => { setReconstructing(false); seek(ms / 1000); }} />
        </Suspense>
      )}
      {studying && (
        <div className="no-print screen z-30 overflow-auto bg-bg" role="dialog" aria-label="Technique">
          <main className="page">
            <header className="flex flex-wrap items-center gap-3">
              <h1 className="title mr-auto">Technique · {entry.video.name}</h1>
              <button className="button primary" onClick={() => setStudying(false)}>Close</button>
            </header>
            <TechniqueView videos={[id]} playerKey={null} play={playClips} />
          </main>
        </div>
      )}
      {reporting && (
        <Report videos={[id]} title={entry.video.name} data={report} teams={teams} write={(file) => api.exportStats(id, file)} findings={{ exportTo: (file) => api.exportExternal(id, file), importFrom: (file) => api.importExternal(id, file).then((said) => refreshVersions().then(() => said)), structure: () => api.externalStructure() }} play={playClips} onClose={() => setReporting(false)} />
      )}
      {naming && source && people && (
        <Naming
          id={id}
          name={entry.video.name}
          src={api.url(source.path)}
          people={people.people}
          onClose={() => setNaming(false)}
          onSaved={() => {
            setNaming(false);
            reportVersion.current = "";
            void lookAtPeople();
            void lookAtMatch();
            void refreshVersions();
            readNames();
          }}
        />
      )}
      {marking && <Court id={id} onClose={() => { setMarking(false); void lookAtPeople(); void refreshVersions(); }} />}

      {keying && (
        <KeyframeBar
          target={keying}
          setTarget={(t) => {
            drag.current = null;
            setSaid(null);
            setKeying(t);
          }}
          players={(people?.people ?? [])
            .filter((p) => p.player)
            .sort((a, b) => a.team - b.team || (a.name ?? "~").localeCompare(b.name ?? "~") || a.id - b.id)
            .map((p) => ({ id: p.id, name: p.name ?? `#${p.id}` }))}
          list={keyedList}
          t={picture.current ?? time * 1000}
          missing={keyedPerson !== null && picture.current !== null && !!onScreen() && !shownValue(onScreen()!.data, onScreen()!.index, keying)}
          said={said}
          seek={goToKey}
          toggle={toggleKey}
          curve={(on) => {
            const here = keyAt(keyedList, picture.current ?? time * 1000);
            if (!here) return;
            // Ticked at once; the pictures follow when it has been saved.
            const flip = (list: Key[]) => list.map((k) => (k.t_ms === here.t_ms ? { ...k, curved: on } : k));
            setKeys((k) => (keyedPerson === null ? { ...k, ball: flip(k.ball) } : { ...k, people: k.people.map((p) => (p.person === keyedPerson ? { ...p, keys: flip(p.keys) } : p)) }));
            void setKey(keyedPerson, { ...here, curved: on });
          }}
          clear={() => void removeKey(keyedPerson, null)}
          done={() => setKeying(null)}
        />
      )}

      <Slider.Root
        className="relative flex h-5 w-full cursor-pointer touch-none items-center"
        min={0}
        max={duration_s}
        step={0.01}
        value={[Math.min(time, duration_s)]}
        onValueChange={([t]) => {
          setTime(t);
          seek(t);
        }}
      >
        <Slider.Track className="relative h-2 grow rounded bg-line">
          {/* The analysed part of the video. */}
          <span
            className="absolute inset-y-0 left-0 rounded bg-dim/60"
            style={{ width: `${Math.min(100, ((segments.at(-1)?.last_ms ?? 0) / 1000 / duration_s) * 100)}%` }}
          />
          <Slider.Range className="absolute h-full rounded bg-accent/70" />
        </Slider.Track>
        <Slider.Thumb className="block size-4 rounded-full border-2 border-accent bg-panel" aria-label="Position in the video" />
      </Slider.Root>

      {rallies.length > 0 && <Timeline rallies={rallies} duration_ms={duration_s * 1000} show={show} />}

      <div className="flex flex-wrap items-center gap-2">
        <button className="button primary w-24" onClick={toggle}>{playing ? "Pause" : "Play"}</button>
        <button className="button" onClick={() => step(-1)} aria-label="Back one picture">‹ Frame</button>
        <button className="button" onClick={() => step(1)} aria-label="Forward one picture">Frame ›</button>
        <label className="flex items-center gap-1 text-sm">
          Speed
          <select className="button" value={speed} onChange={(e) => rate(Number(e.target.value))}>
            {SPEEDS.map((s) => <option key={s} value={s}>{s}×</option>)}
          </select>
        </label>
        <span className="text-sm">{clock(time, true)} / {clock(duration_s)}</span>
        <button className="button" onClick={compareNow}>
          {pinned ? "Compare with held" : "Hold to compare"} <kbd>C</kbd>
        </button>
        {pinned && (
          <button className="button" onClick={() => compare(null)} aria-label="Let go of the held moment">
            Held {clock(pinned.from_ms / 1000)} ×
          </button>
        )}
        <span className="ml-auto flex flex-wrap items-center gap-4 max-lg:ml-0 max-lg:gap-x-3 max-lg:gap-y-1">
          {LAYERS.map(([name, label, key]) => (
            <label key={name} className="flex items-center gap-1.5 text-sm">
              <Switch.Root
                className="relative h-5 w-9 cursor-pointer rounded-full border border-line bg-panel data-[state=checked]:bg-accent"
                checked={layers[name]}
                onCheckedChange={(on) => setLayers((l) => ({ ...l, [name]: on }))}
              >
                <Switch.Thumb className="block size-3.5 translate-x-0.5 rounded-full bg-text data-[state=checked]:translate-x-4.5" />
              </Switch.Root>
              {label} <kbd>{key}</kbd>
            </label>
          ))}
          <label className="flex items-center gap-1.5 text-sm">
            <input type="checkbox" checked={score} onChange={(e) => setScore(e.target.checked)} />
            Score <kbd>S</kbd>
          </label>
          {(
            [
              ["3D", "D", replay, setReplay],
              ["Map", "M", map, setMap],
              ["Rallies only", "O", onlyRallies, setOnlyRallies],
              ["Loop", "L", loop, setLoop],
            ] as const
          ).map(([label, key, on, set]) => (
            <label key={key} className="flex items-center gap-1.5 text-sm">
              <input type="checkbox" checked={on} onChange={(e) => set(e.target.checked)} />
              {label} <kbd>{key}</kbd>
            </label>
          ))}
        </span>
      </div>
      {/* Left out where there is no room for it. */}
      <p className="text-xs text-dim max-lg:hidden [@media(max-height:760px)]:hidden">
        <kbd>Space</kbd> play · <kbd>←</kbd><kbd>→</kbd> 5 s · <kbd>,</kbd><kbd>.</kbd> one picture · <kbd>[</kbd><kbd>]</kbd> speed ·{" "}
        <kbd>Esc</kbd> back. A dashed ball is filled in across a short gap. A dashed box with “?” is a guess at who it is. A dotted box is filled in between sightings, and a faded one is a guess at where someone unseen is. The score
        is worked out from who served next: check the rallies marked “?”.
      </p>
    </main>
    </TeamSides.Provider>
    </TeamNames.Provider>
  );
}

/** Starts playing. A pause that arrives before it has started isn't an error. */
function play(v: HTMLVideoElement) {
  v.play().catch((e: DOMException) => {
    if (e.name !== "AbortError") throw e;
  });
}

/** Lines drawn over the picture, kept as fractions of it. */
function drawStrokes(g: CanvasRenderingContext2D, json: string, scale: number) {
  let strokes: [number, number][][] = [];
  try {
    strokes = JSON.parse(json);
  } catch {
    return;
  }
  g.strokeStyle = "#ffd84d";
  g.lineWidth = 3 * scale;
  g.lineCap = g.lineJoin = "round";
  for (const line of strokes) {
    g.beginPath();
    line.forEach(([x, y], i) => (i ? g.lineTo(x * g.canvas.width, y * g.canvas.height) : g.moveTo(x * g.canvas.width, y * g.canvas.height)));
    g.stroke();
  }
}

function Score({ at }: { at: { set: number; score: number[]; serving: number } }) {
  const teamName = useTeamName();
  const side = useTeamSide();
  return (
    <div className="pointer-events-none absolute left-2 top-2 rounded bg-black/70 px-2 py-1 text-sm text-white" aria-label="Score" data-testid="score">
      <span className="mr-2 text-xs opacity-75">Set {at.set}</span>
      {[0, 1].map((i) => (
        <span key={i} className="mr-2">
          <span className={`mr-1 inline-block size-2 ${i ? "" : "rounded-full"}`} style={{ background: TEAM_COLOURS[i] }} />
          {teamName(i + 1)}
          {side(i + 1) && <span className="text-xs opacity-75"> ({side(i + 1)})</span>} <strong>{at.score[i]}</strong>
          {at.serving === i + 1 && <span aria-label="serving"> ●</span>}
        </span>
      ))}
    </div>
  );
}
