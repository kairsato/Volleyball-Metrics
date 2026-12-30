/** Technique: what the body did on each touch, read from the video as a pose,
 *  with what to change, and each touch to go through picture by picture. */
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import type { Action } from "./bindings/Action";
import type { Check } from "./bindings/Check";
import type { Frame } from "./bindings/Frame";
import type { Reading } from "./bindings/Reading";
import type { TechniqueState } from "./bindings/TechniqueState";
import type { Tried } from "./bindings/Tried";
import type { Verdict } from "./bindings/Verdict";
import type { PoseClip } from "./bindings/PoseClip";
import type { Play } from "./charts";
import { clock } from "./format";
import { many, skillOf } from "./skills";
import { type PlayRef, playsOf } from "./plays";
import { useIgnored, useTeamName } from "./teams";
import type { Tab } from "./setter/scene";
import { said } from "./units";

const Insights = lazy(() => import("./Insights"));

/** The part of a play each skill is. */
const PART: Partial<Record<Action, Tab>> = { reception: "receive", dig: "receive", set: "set", attack: "attack" };

/** Where a play is opened in Predictive insights: on one part of it, at a touch if one is given. */
export type At = { tab: Tab; video?: number; t_ms?: number };

/** The play with this touch in it, or the first. */
export const startOf = (plays: PlayRef[], { tab, video, t_ms }: At) => {
  const at = (p: PlayRef) => (tab === "receive" ? p.receive_ms : tab === "attack" ? p.attack_ms : p.t_ms);
  return Math.max(0, t_ms == null ? -1 : plays.findIndex((p) => p.video === video && at(p) === t_ms));
};

/** The skills with technique to judge, in the order shown. */
const JUDGED: Action[] = ["reception", "set", "attack", "dig"];

const VERDICTS: Record<Verdict, { sign: string; word: string; colour: string }> = {
  good: { sign: "✓", word: "Good", colour: "var(--good)" },
  fix: { sign: "✕", word: "To fix", colour: "var(--critical)" },
  unseen: { sign: "?", word: "Not seen", colour: "var(--dim)" },
};

const nameOf = (action: Action) => skillOf(action)?.name ?? action;
const idOf = (t: Tried) => `${t.video}-${t.touch.t_ms}-${t.touch.person}-${t.touch.action}`;
const checkOf = (t: Tried, key: string) => t.analysis?.checks.find((c) => c.key === key);

/** The touches of these videos, by one player if their keys are given, loaded again
 *  as more of them are read. */
function useTechnique(videos: number[], playerKeys: number[] | null) {
  const [state, setState] = useState<TechniqueState | null>(null);
  const [reading, setReading] = useState<Reading | null>(null);
  const [error, setError] = useState<string | null>(null);
  const list = videos.join(",");
  const keys = playerKeys?.join(",") ?? null;
  const load = useCallback(
    () =>
      api.technique(list ? list.split(",").map(Number) : [], keys == null ? null : keys.split(",").map(Number)).then(
        (s) => {
          setState(s);
          setError(null);
        },
        (e) => setError(String(e)),
      ),
    [list, keys],
  );
  useEffect(() => void load(), [load]);

  const waiting = !!state && !state.problem && state.videos.some((v) => v.unread > 0 && !reading?.failed.some(([id]) => id === v.id));
  useEffect(() => {
    if (!waiting) return;
    let before = "";
    let ticks = 0;
    const timer = window.setInterval(() => {
      api.techniqueProgress().then(
        (r) => {
          setReading(r);
          const now = `${r.video} ${r.waiting.join()}`;
          // Results arrive a stretch of video at a time.
          if (++ticks % 5 === 0 || (before !== "" && now !== before)) void load();
          before = now;
        },
        () => {},
      );
    }, 1000);
    return () => window.clearInterval(timer);
  }, [waiting, load]);

  const retry = (id: number) =>
    api.techniqueRetry(id).then(() => {
      setReading((r) => r && { ...r, failed: r.failed.filter(([f]) => f !== id) });
      return load();
    });
  return { state, reading, error, retry };
}

type Opened = { list: Tried[]; start: number; focus?: string };

export function TechniqueView({ videos, playerKeys, play }: { videos: number[]; playerKeys: number[] | null; play?: Play }) {
  const { state, reading, error, retry } = useTechnique(videos, playerKeys);
  const teamName = useTeamName();
  const { only } = useIgnored();
  const [opened, setOpened] = useState<Opened | null>(null);
  const [who, setWho] = useState("");
  const [seenBy, setSeenBy] = useState<{ video: number | null }>({ video: null });
  const [studying, setStudying] = useState<{ plays: PlayRef[]; start: number; tab: Tab; player: string | null } | null>(null);
  const [opening, setOpening] = useState("");

  const all = state?.touches ?? [];
  const names = useMemo(() => [...new Set(all.map((t) => t.name))].sort((a, b) => a.localeCompare(b, undefined, { numeric: true })), [all]);
  const touches = all.filter((t) => (!who || t.name === who) && (seenBy.video == null || t.video === seenBy.video));
  const videoName = (id: number) => state?.videos.find((v) => v.id === id)?.name ?? `video ${id}`;

  // Predictive insights: every play with a set in the matches shown, opened
  // on one skill's part of it, at a touch if one is given.
  const insight = async (tab: Tab, t?: Tried) => {
    setOpening("");
    try {
      const plays = await playsOf((state?.videos ?? []).filter((v) => seenBy.video == null || v.id === seenBy.video));
      if (!plays.length) return setOpening("No play with a set in it was found.");
      const player = who || (playerKeys != null ? names[0] ?? null : null);
      setOpened(null);
      setStudying({ plays, start: startOf(plays, { tab, video: t?.video, t_ms: t?.touch.t_ms }), tab, player });
    } catch (e) {
      setOpening(String(e));
    }
  };
  const study = (t: Tried) => {
    const tab = PART[t.touch.action];
    if (tab) void insight(tab, t);
  };

  if (error) return <p className="card text-bad" role="alert">{error}</p>;
  if (!state) return <p className="card text-dim" role="status">Loading technique…</p>;
  const judged = touches.filter((t) => t.analysis?.checks.length);

  return (
    <div className="flex flex-col gap-4">
      <Progress state={state} reading={reading} retry={retry} />
      {(playerKeys == null && names.length > 1) || state.videos.length > 1 ? (
        <div className="flex flex-wrap items-center gap-2">
          {playerKeys == null && (
            <label className="flex items-center gap-1">
              <span className="text-dim">Player</span>
              <select value={who} onChange={(e) => setWho(e.target.value)}>
                <option value="">{only ? teamName(only) : "Everyone"}</option>
                {names.map((n) => <option key={n}>{n}</option>)}
              </select>
            </label>
          )}
          {state.videos.length > 1 && (
            <label className="flex items-center gap-1">
              <span className="text-dim">Video</span>
              <select value={seenBy.video ?? ""} onChange={(e) => setSeenBy({ video: e.target.value ? Number(e.target.value) : null })}>
                <option value="">All {state.videos.length}</option>
                {state.videos.map((v) => <option key={v.id} value={v.id}>{v.name}</option>)}
              </select>
            </label>
          )}
        </div>
      ) : null}

      {!judged.length ? (
        <p className="card text-dim">
          {all.length
            ? "No touch here could be judged yet."
            : "No touches to look at: technique needs the court confirmed and the match worked out."}
        </p>
      ) : (
        <>
          <WorkOn touches={touches} open={setOpened} />
          {JUDGED.map((action) => (
            <Skill
              key={action}
              action={action}
              touches={touches.filter((t) => t.touch.action === action)}
              open={setOpened}
              study={PART[action] ? () => void insight(PART[action]!) : undefined}
            />
          ))}
        </>
      )}
      {touches.length > 0 && <AllTouches touches={touches} videoName={videoName} open={setOpened} />}
      <HowJudged />
      {opened && <Viewer {...opened} pool={all} videoName={videoName} play={play} study={study} onClose={() => setOpened(null)} />}
      {opening && <p className="card text-sm text-dim" role="status">{opening}</p>}
      {studying != null && (
        <Suspense fallback={<p className="no-print screen z-40 flex items-center justify-center bg-bg text-dim" role="status">Opening Predictive insights…</p>}>
          <Insights plays={studying.plays} start={studying.start} tab={studying.tab} player={studying.player} onClose={() => setStudying(null)} />
        </Suspense>
      )}
    </div>
  );
}

/** The most important of it, for a page about more than technique: the faults
 *  that came up most, each touch of which opens in the viewer. */
export function TechniqueHighlights({ videos, play, study }: { videos: number[]; play: Play; study: (at: At) => void }) {
  const { state, reading, error, retry } = useTechnique(videos, null);
  const [opened, setOpened] = useState<Opened | null>(null);
  if (error) return <p className="card text-bad" role="alert">{error}</p>;
  if (!state) return null;
  return (
    <div className="flex flex-col gap-3">
      <Progress state={state} reading={reading} retry={retry} />
      {state.touches.some((t) => t.analysis?.checks.length) && <WorkOn touches={state.touches} open={setOpened} title="Technique to work on" />}
      {opened && (
        <Viewer
          {...opened}
          pool={state.touches}
          videoName={(id) => state.videos.find((v) => v.id === id)?.name ?? `video ${id}`}
          play={play}
          study={(t) => {
            const tab = PART[t.touch.action];
            if (tab) study({ tab, video: t.video, t_ms: t.touch.t_ms });
          }}
          onClose={() => setOpened(null)}
        />
      )}
    </div>
  );
}

function Progress({ state, reading, retry }: { state: TechniqueState; reading: Reading | null; retry: (id: number) => void }) {
  if (state.problem) return <p className="card text-warn" role="status">{state.problem}, so poses can't be read.</p>;
  const mine = new Map(state.videos.map((v) => [v.id, v]));
  const failed = reading?.failed.filter(([id]) => mine.has(id)) ?? [];
  const unread = state.videos.reduce((n, v) => n + v.unread, 0);
  if (!unread && !failed.length) return null;
  const current = reading?.video != null ? mine.get(reading.video) : undefined;
  return (
    <div className="card flex flex-col gap-2" role="status">
      {unread > 0 && (
        <p>
          <span className="font-semibold">Reading poses from the video. </span>
          {reading?.held
            ? "It waits until the analysis running now has finished."
            : current && reading!.total > 0
              ? `${current.name}: ${reading!.done} of ${reading!.total} touches.`
              : `${many(unread, "touch", "touches")} to go.`}{" "}
          <span className="text-dim">It runs in the background; results appear as they come.</span>
        </p>
      )}
      {current && reading!.total > 0 && <progress className="w-full" max={reading!.total} value={reading!.done} aria-label="Touches read" />}
      {failed.map(([id, why]) => (
        <p key={id} className="flex flex-wrap items-center gap-2 text-bad">
          {mine.get(id)!.name}: {why}
          <button className="button" onClick={() => retry(id)}>Try again</button>
        </p>
      ))}
    </div>
  );
}

/** How often each check came out each way over some touches. */
function tally(touches: Tried[]) {
  const out = new Map<string, { key: string; action: Action; title: string; check: Check; good: Tried[]; fix: Tried[]; unseen: number }>();
  for (const t of touches) {
    for (const c of t.analysis?.checks ?? []) {
      const id = `${t.touch.action} ${c.key}`;
      let row = out.get(id);
      if (!row) out.set(id, (row = { key: c.key, action: t.touch.action, title: c.title, check: c, good: [], fix: [], unseen: 0 }));
      if (c.verdict === "good") row.good.push(t);
      else if (c.verdict === "fix") {
        row.fix.push(t);
        row.check = c;
      } else row.unseen++;
    }
  }
  return [...out.values()];
}

/** The faults that came up most, with what to do about them. */
function WorkOn({ touches, open, title = "What to work on" }: { touches: Tried[]; open: (o: Opened) => void; title?: string }) {
  const worst = tally(touches)
    .map((r) => ({ ...r, judged: r.good.length + r.fix.length }))
    .filter((r) => r.fix.length >= 2 && r.judged >= 4 && r.fix.length / r.judged >= 0.2)
    .sort((a, b) => b.fix.length / b.judged - a.fix.length / a.judged || b.fix.length - a.fix.length)
    .slice(0, 3);
  return (
    <section className="card flex flex-col gap-3" aria-label={title}>
      <h3 className="heading">{title}</h3>
      {!worst.length ? (
        <p className="text-dim">No fault came up often enough to single out: that takes at least two, in one in five of four or more judged.</p>
      ) : (
        <ol className="grid gap-4 grid-cols-[repeat(auto-fit,minmax(min(100%,20rem),1fr))]">
          {worst.map((r) => (
            <li key={`${r.action} ${r.key}`} className="flex flex-col gap-1 border-l-2 pl-3" style={{ borderColor: "var(--critical)" }}>
              <p className="flex flex-wrap items-baseline gap-2">
                <span className="chip">{nameOf(r.action)}</span>
                <span className="font-semibold">{r.title}</span>
                <span className="text-dim">to fix on {r.fix.length} of {r.judged} judged</span>
              </p>
              <p>{said(r.check.advice)}</p>
              <p className="text-sm text-dim">Drill: {said(r.check.drill)}</p>
              <p>
                <button className="button" onClick={() => open({ list: r.fix, start: 0, focus: r.key })}>
                  Go through {r.fix.length === 1 ? "it" : `these ${r.fix.length}`}
                </button>
              </p>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

function Skill({ action, touches, open, study }: { action: Action; touches: Tried[]; open: (o: Opened) => void; study?: () => void }) {
  const rows = tally(touches);
  if (!rows.length) return null;
  const not = touches.filter((t) => t.analysis && !t.analysis.checks.length);
  return (
    <section className="card overflow-x-auto" aria-label={`${nameOf(action)} technique`}>
      <h3 className="heading">
        {nameOf(action)}{" "}
        <span className="text-xs font-normal text-dim">
          {many(touches.length, "touch", "touches")}
          {not.length > 0 && `, ${not.length} of a kind not judged`}
        </span>
        {study && (
          <button className="button ml-3 align-middle text-sm font-normal" onClick={study} title="Each play in 3D and on the video, from the serve to the attack, against a better one">
            Predictive insights
          </button>
        )}
      </h3>
      <table className="data mt-1">
        <thead>
          <tr>
            <th scope="col">Check</th>
            {(["good", "fix", "unseen"] as const).map((v) => (
              <th key={v} scope="col">
                <span style={{ color: VERDICTS[v].colour }} aria-hidden="true">{VERDICTS[v].sign}</span> {VERDICTS[v].word}
              </th>
            ))}
            <th scope="col"><span className="sr-only">Share</span></th>
            <th scope="col"><span className="sr-only">Watch</span></th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.key}>
              <th scope="row" className="text-left font-medium" title={said(r.check.target)}>{r.title}</th>
              <td>{r.good.length}</td>
              <td>{r.fix.length}</td>
              <td className="text-dim">{r.unseen}</td>
              <td>
                <Share good={r.good.length} fix={r.fix.length} unseen={r.unseen} />
              </td>
              <td className="whitespace-nowrap text-right">
                {r.fix.length > 0 && (
                  <button className="link mr-3" onClick={() => open({ list: r.fix, start: 0, focus: r.key })} aria-label={`${r.title}: go through those to fix`}>
                    Watch to fix
                  </button>
                )}
                {r.good.length > 0 && (
                  <button className="link" onClick={() => open({ list: r.good, start: 0, focus: r.key })} aria-label={`${r.title}: go through the good ones`}>
                    Watch good
                  </button>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

/** Good and to fix, out of all that were looked at. */
function Share({ good, fix, unseen }: { good: number; fix: number; unseen: number }) {
  const of = good + fix + unseen || 1;
  return (
    <span className="flex h-2 w-32 gap-0.5 overflow-hidden rounded-full bg-panel-2" aria-hidden="true">
      {good > 0 && <span style={{ width: `${(100 * good) / of}%`, background: VERDICTS.good.colour }} />}
      {fix > 0 && <span style={{ width: `${(100 * fix) / of}%`, background: VERDICTS.fix.colour }} />}
    </span>
  );
}

function AllTouches({ touches, videoName, open }: { touches: Tried[]; videoName: (id: number) => string; open: (o: Opened) => void }) {
  const read = touches.filter((t) => t.analysis);
  return (
    <details className="card">
      <summary className="heading cursor-pointer">
        Every touch, picture by picture <span className="text-xs font-normal text-dim">{read.length} of {touches.length} read</span>
      </summary>
      <div className="mt-2 max-h-96 overflow-auto">
        <table className="data">
          <thead>
            <tr>
              <th scope="col">When</th>
              <th scope="col">Who</th>
              <th scope="col">Touch</th>
              <th scope="col">Checks</th>
            </tr>
          </thead>
          <tbody>
            {read.map((t, i) => (
              <tr key={idOf(t)}>
                <td>
                  <button className="link" onClick={() => open({ list: read, start: i })}>
                    {videoName(t.video)} {clock(t.touch.t_ms / 1000)}
                  </button>
                </td>
                <td>{t.name}</td>
                <td>{nameOf(t.touch.action)}</td>
                <td>
                  {t.analysis!.checks.length ? (
                    <span className="flex gap-2">
                      {(["good", "fix", "unseen"] as const).map((v) => {
                        const n = t.analysis!.checks.filter((c) => c.verdict === v).length;
                        return n ? (
                          <span key={v} title={`${n} ${VERDICTS[v].word.toLowerCase()}`}>
                            <span style={{ color: VERDICTS[v].colour }} aria-hidden="true">{VERDICTS[v].sign}</span> {n}
                            <span className="sr-only"> {VERDICTS[v].word}</span>
                          </span>
                        ) : null;
                      })}
                    </span>
                  ) : (
                    <span className="text-dim">{t.analysis!.note || "none"}</span>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  );
}

function HowJudged() {
  return (
    <details className="card text-sm">
      <summary className="heading cursor-pointer">How this is judged, and what it can't tell</summary>
      <div className="mt-2 flex flex-col gap-2">
        <p>
          A model running on this computer finds 26 points of the body of whoever played the ball, in every picture from about a second before the touch to just
          after it (longer before a spike, to see the run-up). Each check looks at one thing at a set moment and compares it with how the skill is done in
          published studies and coaching points:
        </p>
        <ul className="ml-5 list-disc">
          <li>Forearm pass: elbows straight (skilled passers about 172°, beginners 161°), chest tipped forward (20° against 9°), legs doing the work: Ridgway &amp; Hamilton, women's college and junior players.</li>
          <li>Set: taken above the forehead, arms stretching through, legs pushing (knees about 115° going in): Ridgway &amp; Wilkerson.</li>
          <li>Spike: elbow about 34° short of straight at contact, hand above the head, top of the jump, run-up: Reeser et al. 2010; Bari et al. 2023.</li>
        </ul>
        <p>What it can't do:</p>
        <ul className="ml-5 list-disc">
          <li>One camera sees angles flattened. A joint that looks bent is bent, but one that looks straight may be bent towards or away from the camera, so "not bent enough" is only judged from the side.</li>
          <li>Exactly when the ball was met isn't always certain, so a bent hitting arm or a low hand is faulted only if the ball was right at the hand, or it stayed so all round contact. Where the ball wasn't seen at the hands at all, checks that depend on contact are left out.</li>
          <li>Posture is measured from true upright as the marked court gives it. Near the edges of a wide picture that is less exact.</li>
          <li>Fingers and wrist snap are too small to see. Serves and blocks are shown but not judged.</li>
          <li>What kind of touch it was comes from the match analysis. A touch given the wrong kind gets the wrong checks.</li>
        </ul>
        <p className="text-dim">The fairest comparison is a player's own good touches against their own faulty ones: open one and choose "Compare with a good one".</p>
      </div>
    </details>
  );
}

// The body as joined by the model's points (Halpe26).
const BONES: [number, number][] = [
  [0, 17], [17, 18], [18, 5], [18, 6], [5, 7], [7, 9], [6, 8], [8, 10], [18, 19], [19, 11], [19, 12], [11, 13], [13, 15], [12, 14], [14, 16],
  [15, 20], [15, 24], [16, 21], [16, 25],
];
const LEFT = new Set([5, 7, 9, 11, 13, 15, 20, 24]);
const SURE = 0.35;
const SIDE = { left: "#38e1ff", right: "#ffb454", middle: "#ffffff" };
const GHOST = "#ffe14d";

type Point = [number, number];
const sub = (a: Point, b: Point): Point => [a[0] - b[0], a[1] - b[1]];
const angleAt = (a: Point, b: Point, c: Point) => {
  const u = sub(a, b);
  const v = sub(c, b);
  const cos = (u[0] * v[0] + u[1] * v[1]) / (Math.hypot(...u) * Math.hypot(...v) || 1);
  return (Math.acos(Math.max(-1, Math.min(1, cos))) * 180) / Math.PI;
};
/** A joint in picture widths both ways, if the model was sure of it. */
const joint = (frame: Frame, k: number, aspect: number): Point | null => {
  const j = frame.joints[k];
  return j && j[2] >= SURE ? [j[0], j[1] * aspect] : null;
};
const nearest = (frames: Frame[], t: number) => frames.reduce((best, f) => (Math.abs(f.t_ms - t) < Math.abs(best.t_ms - t) ? f : best), frames[0]);

/** The part of the picture that holds the player through the clip, in the shape of the box it goes in. */
function crop(clip: PoseClip, shape: number) {
  const aspect = clip.motion.aspect;
  const xs: number[] = [];
  const ys: number[] = [];
  for (const f of clip.motion.frames) {
    for (let k = 0; k < f.joints.length; k++) {
      const p = joint(f, k, aspect);
      if (p) {
        xs.push(p[0]);
        ys.push(p[1]);
      }
    }
  }
  for (const [t, x, y] of clip.motion.ball) {
    if (Math.abs(t - clip.analysis.contact_ms) < 200) {
      xs.push(x);
      ys.push(y * aspect);
    }
  }
  if (!xs.length) return { x: 0, y: 0, w: 1, h: aspect };
  let [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const pad = 0.12 * Math.max(x1 - x0, y1 - y0);
  [x0, x1, y0, y1] = [x0 - pad, x1 + pad, y0 - pad, y1 + pad];
  let w = Math.max(x1 - x0, (y1 - y0) * shape);
  let h = w / shape;
  // Never more than the picture, and kept inside it.
  if (w > 1) [w, h] = [1, 1 / shape];
  if (h > aspect) [w, h] = [aspect * shape, aspect];
  const x = Math.max(0, Math.min(1 - w, (x0 + x1 - w) / 2));
  const y = Math.max(0, Math.min(aspect - h, (y0 + y1 - h) / 2));
  return { x, y, w, h };
}

type Shown = { touch: Tried; clip: PoseClip; src: string };

function useClip(touch: Tried | null): [Shown | null, string | null] {
  const [got, setGot] = useState<Shown | null>(null);
  const [error, setError] = useState<string | null>(null);
  const id = touch ? idOf(touch) : "";
  const wanted = useRef(touch);
  wanted.current = touch;
  useEffect(() => {
    setGot(null);
    setError(null);
    const t = wanted.current;
    if (!t) return;
    let live = true;
    Promise.all([api.techniqueClip(t.video, t.touch), api.playback(t.video)]).then(
      ([clip, video]) => {
        if (!live) return;
        if (clip) setGot({ touch: t, clip, src: api.url(video.path) });
        else setError("Its pose hasn't been read yet.");
      },
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [id]);
  return [got && idOf(got.touch) === id ? got : null, error];
}

/** One touch's video, cropped to the player, with the skeleton over it. Held
 *  at `offset` ms from contact, or playing round `range`. */
function Pane({ shown, offset, playing, speed, range, ghost, onTime, label }: {
  shown: Shown;
  offset: number;
  playing: boolean;
  speed: number;
  range: [number, number];
  ghost: Check | null;
  onTime?: (offset: number, frame: Frame) => void;
  label: string;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<[number, number]>([0, 0]);
  const [at, setAt] = useState<number | null>(null);
  const { clip, src } = shown;
  const contact = clip.analysis.contact_ms;
  const frames = clip.motion.frames;
  const latest = useRef({ offset, playing, range, onTime });
  latest.current = { offset, playing, range, onTime };

  useEffect(() => {
    const el = box.current!;
    const see = new ResizeObserver(() => setSize([el.clientWidth, el.clientHeight]));
    see.observe(el);
    return () => see.disconnect();
  }, []);

  // Follows the picture actually on screen, so the skeleton matches it.
  useEffect(() => {
    const v = video.current!;
    let handle = 0;
    const presented = (_: number, meta: VideoFrameCallbackMetadata) => {
      const ms = meta.mediaTime * 1000;
      const now = latest.current;
      setAt(ms);
      if (now.playing && ms - contact > now.range[1]) v.currentTime = (contact + now.range[0]) / 1000;
      else if (now.playing) now.onTime?.(ms - contact, nearest(frames, ms));
      handle = v.requestVideoFrameCallback(presented);
    };
    handle = v.requestVideoFrameCallback(presented);
    return () => v.cancelVideoFrameCallback(handle);
  }, [src, contact, frames]);

  const target = nearest(frames, contact + offset);
  // The copy that plays can be stamped up to half a picture either side of the
  // times the poses were read at, so seeking half a picture on from a pose's
  // time always lands on its picture.
  const half = 0.5 / (clip.fps || 30);
  useEffect(() => {
    const v = video.current!;
    if (playing || !target) return;
    const to = target.t_ms / 1000 + half;
    if (Math.abs(v.currentTime - to) > 0.001) v.currentTime = to;
    latest.current.onTime?.(offset, target);
  }, [playing, target, offset, src, half]);

  useEffect(() => {
    const v = video.current!;
    if (!playing) return;
    const from = latest.current.offset;
    v.currentTime = (contact + (from >= latest.current.range[1] - 20 ? latest.current.range[0] : from)) / 1000;
    v.playbackRate = speed;
    void v.play().catch(() => {});
    return () => v.pause();
  }, [playing, speed, contact, src]);

  const area = useMemo(() => (size[1] > 0 ? crop(clip, size[0] / size[1]) : null), [clip, size]);
  const scale = area ? size[0] / area.w : 0;
  const aspect = clip.motion.aspect;
  const frame = at == null ? undefined : nearest(frames, at);
  const near = frame && Math.abs(frame.t_ms - at!) < 60 ? frame : undefined;
  const ghosts = ghost && near && Math.abs(near.t_ms - ghost.at_ms) <= 60 ? new Map(ghost.ghost.map((g) => [g.joint, [g.x, g.y * aspect] as Point])) : null;
  // Marks are sized by how big the player shows.
  const [neck, hip] = near ? [joint(near, 18, aspect), joint(near, 19, aspect)] : [null, null];
  const torso = neck && hip ? Math.hypot(...sub(neck, hip)) : 0.05;

  return (
    <figure className="flex min-w-0 flex-1 flex-col gap-1">
      <div ref={box} className="relative h-[58vh] min-h-64 overflow-hidden rounded-lg bg-black">
        <video
          ref={video}
          src={src}
          muted
          playsInline
          preload="auto"
          className="absolute max-w-none"
          style={area ? { width: scale, height: scale * aspect, left: -area.x * scale, top: -area.y * scale } : { visibility: "hidden" }}
          onLoadedMetadata={(e) => (e.currentTarget.currentTime = target.t_ms / 1000 + half)}
          onSeeked={() => !latest.current.playing && setAt(target.t_ms)}
        />
        {area && near && (
          <svg className="absolute inset-0 h-full w-full" viewBox={`${area.x} ${area.y} ${area.w} ${area.h}`} preserveAspectRatio="none" aria-hidden="true">
            {BONES.map(([a, b]) => {
              const [p, q] = [joint(near, a, aspect), joint(near, b, aspect)];
              if (!p || !q) return null;
              const colour = LEFT.has(b) ? SIDE.left : b > 4 && b < 17 ? SIDE.right : b === 21 || b === 25 ? SIDE.right : SIDE.middle;
              return (
                <g key={`${a}-${b}`}>
                  <line x1={p[0]} y1={p[1]} x2={q[0]} y2={q[1]} stroke="#000" strokeOpacity={0.6} strokeWidth={5} vectorEffect="non-scaling-stroke" strokeLinecap="round" />
                  <line x1={p[0]} y1={p[1]} x2={q[0]} y2={q[1]} stroke={colour} strokeWidth={2.5} vectorEffect="non-scaling-stroke" strokeLinecap="round" />
                </g>
              );
            })}
            {[5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16].map((k) => {
              const p = joint(near, k, aspect);
              return p && <circle key={k} cx={p[0]} cy={p[1]} r={torso * 0.05} fill={LEFT.has(k) ? SIDE.left : SIDE.right} />;
            })}
            {ghosts &&
              BONES.map(([a, b]) => {
                if (!ghosts.has(a) && !ghosts.has(b)) return null;
                const [p, q] = [ghosts.get(a) ?? joint(near, a, aspect), ghosts.get(b) ?? joint(near, b, aspect)];
                if (!p || !q) return null;
                return <line key={`g${a}-${b}`} x1={p[0]} y1={p[1]} x2={q[0]} y2={q[1]} stroke={GHOST} strokeWidth={2.5} strokeDasharray="6 4" vectorEffect="non-scaling-stroke" />;
              })}
          </svg>
        )}
      </div>
      <figcaption className="truncate text-xs text-dim">{label}</figcaption>
    </figure>
  );
}

/** How long the player's torso shows, neck to hips: the middle one over the clip. */
function torsoOf({ motion }: PoseClip) {
  const all = motion.frames
    .flatMap((f) => {
      const [neck, hip] = [joint(f, 18, motion.aspect), joint(f, 19, motion.aspect)];
      return neck && hip ? [Math.hypot(...sub(neck, hip))] : [];
    })
    .sort((a, b) => a - b);
  return all[Math.floor(all.length / 2)] ?? 0;
}

/** Joint angles in one picture, as the camera sees them. */
function Angles({ frame, clip }: { frame: Frame; clip: PoseClip }) {
  const { aspect, tilt } = clip.motion;
  const torso = useMemo(() => torsoOf(clip), [clip]);
  const at = (k: number) => joint(frame, k, aspect);
  // Only where both bones show at enough of their length to mean something, as
  // in the judging: one pointing at the camera can give any angle at all.
  const bend = (a: number, b: number, c: number, first: number, second: number) => {
    const [p, q, r] = [at(a), at(b), at(c)];
    if (!p || !q || !r || Math.hypot(...sub(p, q)) <= first * torso || Math.hypot(...sub(q, r)) <= second * torso) return "–";
    return `${Math.round(angleAt(p, q, r))}°`;
  };
  const elbow = (s: number) => bend(5 + s, 7 + s, 9 + s, 0.35, 0.3);
  const knee = (s: number) => bend(11 + s, 13 + s, 15 + s, 0.4, 0.4);
  const [neck, hip] = [at(18), at(19)];
  // Which way they face, from where the toes point, if the feet say clearly.
  const toes = [0, 1].map((s) => [at(20 + s), at(24 + s)]).reduce((sum, [t, h]) => sum + (t && h ? t[0] - h[0] : 0), 0);
  let lean = "–";
  // Leaning forward only shows from the side.
  if (clip.analysis.side_on && neck && hip && Math.abs(toes) > 0.15 * Math.hypot(...sub(neck, hip))) {
    const turned = ((Math.atan2(neck[0] - hip[0], hip[1] - neck[1]) - tilt) * 180) / Math.PI;
    const forward = turned * Math.sign(toes);
    lean = `${Math.abs(Math.round(forward))}° ${forward < 0 ? "back" : "forward"}`;
  }
  return (
    <dl className="flex flex-wrap gap-x-5 gap-y-1 text-sm">
      {[
        ["Left elbow", elbow(0)],
        ["Right elbow", elbow(1)],
        ["Left knee", knee(0)],
        ["Right knee", knee(1)],
        ["Upper body", lean],
      ].map(([name, value]) => (
        <div key={name} className="flex gap-1.5">
          <dt className="text-dim">{name}</dt>
          <dd className="font-semibold">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Touches to hold a touch against: the same skill, done well. */
function examples(touch: Tried, pool: Tried[], focus: string | null) {
  const score = (t: Tried) => {
    const checks = t.analysis!.checks;
    return (
      checks.filter((c) => c.verdict === "good").length -
      2 * checks.filter((c) => c.verdict === "fix").length +
      (same(t) ? 100 : 0)
    );
  };
  // Their own good ones first.
  const same = (t: Tried) => (touch.key ? t.key === touch.key : t.video === touch.video && t.touch.person === touch.touch.person);
  return pool
    .filter((t) => idOf(t) !== idOf(touch) && t.touch.action === touch.touch.action && t.analysis?.checks.some((c) => c.verdict === "good"))
    .filter((t) => !focus || checkOf(t, focus)?.verdict === "good")
    .sort((a, b) => score(b) - score(a) || a.video - b.video || a.touch.t_ms - b.touch.t_ms)
    .slice(0, 30);
}

function Viewer({ list, start, focus, pool, videoName, play, study, onClose }: Opened & {
  pool: Tried[];
  videoName: (id: number) => string;
  play?: Play;
  study?: (touch: Tried) => void;
  onClose: () => void;
}) {
  const [index, setIndex] = useState(start);
  const touch = list[index];
  const firstFix = (t: Tried) => (focus && checkOf(t, focus) ? focus : (t.analysis?.checks.find((c) => c.verdict === "fix")?.key ?? null));
  const [shownCheck, setShownCheck] = useState<string | null>(() => firstFix(list[start]));
  const [comparing, setComparing] = useState(false);
  const [chosen, setChosen] = useState<string>("");
  const [offset, setOffset] = useState(0);
  const [frame, setFrame] = useState<Frame | null>(null);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(0.25);
  const [shown, error] = useClip(touch);
  const candidates = useMemo(() => examples(touch, pool, shownCheck && checkOf(touch, shownCheck)?.verdict === "fix" ? shownCheck : null), [touch, pool, shownCheck]);
  const other = comparing ? (candidates.find((t) => idOf(t) === chosen) ?? candidates[0] ?? null) : null;
  const [second] = useClip(other);

  const check = shown && shownCheck ? (shown.clip.analysis.checks.find((c) => c.key === shownCheck) ?? null) : null;
  const contact = shown?.clip.analysis.contact_ms ?? 0;
  const frames = shown?.clip.motion.frames ?? [];
  const range: [number, number] = frames.length ? [frames[0].t_ms - contact, frames[frames.length - 1].t_ms - contact] : [0, 0];

  // A touch just opened shows the moment its check was measured at.
  const loaded = shown ? idOf(shown.touch) : "";
  useEffect(() => {
    if (!shown) return;
    const c = shownCheck ? shown.clip.analysis.checks.find((x) => x.key === shownCheck) : null;
    setOffset(c ? c.at_ms - shown.clip.analysis.contact_ms : 0);
  }, [loaded]);

  const go = (to: number) => {
    if (to < 0 || to >= list.length) return;
    setPlaying(false);
    setFrame(null);
    setIndex(to);
    setShownCheck(firstFix(list[to]));
  };
  const step = (by: number) => {
    if (!frames.length) return;
    setPlaying(false);
    const now = nearest(frames, contact + offset);
    const i = Math.max(0, Math.min(frames.length - 1, frames.indexOf(now) + by));
    setOffset(frames[i].t_ms - contact);
  };
  const jump = (ms: number) => {
    setPlaying(false);
    setOffset(ms - contact);
  };

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      // Nothing behind acts on these keys while this is open.
      e.stopPropagation();
      const on = (e.target as HTMLElement).tagName;
      if (e.key === "Escape") onClose();
      else if (on === "SELECT") return;
      else if (e.key === " " && on !== "BUTTON") setPlaying((p) => !p);
      else if (e.key === "ArrowLeft" || e.key === ",") step(-1);
      else if (e.key === "ArrowRight" || e.key === ".") step(1);
      else if (e.key === "ArrowUp") go(index - 1);
      else if (e.key === "ArrowDown") go(index + 1);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", press, true);
    return () => window.removeEventListener("keydown", press, true);
  });

  const dialog = useRef<HTMLDivElement>(null);
  useEffect(() => dialog.current?.focus(), []);
  const number = frames.length ? frames.indexOf(nearest(frames, contact + offset)) + 1 : 0;
  const titleOf = (t: Tried) => `${t.name} · ${videoName(t.video)} ${clock(t.touch.t_ms / 1000)}`;

  return (
    <div ref={dialog} tabIndex={-1} className="no-print screen z-40 flex flex-col gap-2 overflow-auto bg-bg p-3" role="dialog" aria-label="Technique, picture by picture">
      <header className="flex flex-wrap items-center gap-2">
        <h2 className="heading mr-auto">
          {nameOf(touch.touch.action)} · {titleOf(touch)}
        </h2>
        <button className="button" onClick={() => go(index - 1)} disabled={index === 0}>Previous touch</button>
        <span className="text-sm text-dim">{index + 1} of {list.length}</span>
        <button className="button" onClick={() => go(index + 1)} disabled={index + 1 >= list.length}>Next touch</button>
        <button className="button" aria-pressed={comparing} disabled={!comparing && !candidates.length} onClick={() => setComparing(!comparing)}>
          Compare with a good one
        </button>
        {study && PART[touch.touch.action] && (
          <button className="button" onClick={() => study(touch)} title="This play in 3D and on the video, against a better one">
            Predictive insights
          </button>
        )}
        {play && (
          <button
            className="button"
            onClick={() => {
              onClose();
              play(`${nameOf(touch.touch.action)}: ${touch.name}`, [{ video: touch.video, from_ms: touch.touch.t_ms - 2000, to_ms: touch.touch.t_ms + 1500 }]);
            }}
          >
            Watch in the match
          </button>
        )}
        <button className="button primary" onClick={onClose}>Close</button>
      </header>

      <div className="flex flex-wrap items-start gap-3">
        <div className="flex min-w-0 flex-[2_1_32rem] flex-col gap-2">
          <div className="flex gap-2">
            {shown ? (
              <Pane
                key={loaded}
                shown={shown}
                offset={offset}
                playing={playing}
                speed={speed}
                range={range}
                ghost={check}
                onTime={(o, f) => {
                  if (playing) setOffset(o);
                  setFrame(f);
                }}
                label={comparing ? `This one: ${titleOf(touch)}` : check?.ghost.length ? "Dashed yellow: how it would look done as advised, at the moment it was measured" : "Blue is their left side, orange their right"}
              />
            ) : (
              <p className="flex h-[58vh] flex-1 items-center justify-center text-dim" role="status">{error ?? "Loading…"}</p>
            )}
            {comparing && other && second && (
              <Pane key={idOf(second.touch)} shown={second} offset={offset} playing={playing} speed={speed} range={range} ghost={null} label={`Good one: ${titleOf(second.touch)}`} />
            )}
          </div>
          {comparing && (
            <label className="flex flex-wrap items-center gap-2 text-sm">
              <span className="text-dim">Compare with</span>
              {candidates.length ? (
                <select value={other ? idOf(other) : ""} onChange={(e) => setChosen(e.target.value)}>
                  {candidates.map((t) => <option key={idOf(t)} value={idOf(t)}>{titleOf(t)}</option>)}
                </select>
              ) : (
                <span className="text-dim">no good example of this yet</span>
              )}
              <span className="text-dim">Both are lined up at the moment of contact.</span>
            </label>
          )}

          <div className="flex flex-wrap items-center gap-2">
            <button className="button icon-button" onClick={() => step(-1)} aria-label="Back one picture" title="Back one picture (←)">‹</button>
            <button className="button primary min-w-20" onClick={() => setPlaying(!playing)} disabled={!shown}>{playing ? "Pause" : "Play"}</button>
            <button className="button icon-button" onClick={() => step(1)} aria-label="On one picture" title="On one picture (→)">›</button>
            <select value={speed} onChange={(e) => setSpeed(Number(e.target.value))} aria-label="Speed">
              <option value={0.1}>Tenth speed</option>
              <option value={0.25}>Quarter speed</option>
              <option value={0.5}>Half speed</option>
              <option value={1}>Full speed</option>
            </select>
            <span className="text-sm tabular-nums text-dim">
              picture {number} of {frames.length} · {offset >= 0 ? "+" : "−"}{(Math.abs(offset) / 1000).toFixed(2)} s from contact
            </span>
          </div>
          <input
            type="range"
            className="w-full"
            min={range[0]}
            max={range[1]}
            value={offset}
            onChange={(e) => {
              setPlaying(false);
              setOffset(Number(e.target.value));
            }}
            aria-label="Time from contact"
          />
          <div className="flex flex-wrap gap-2">
            {shown?.clip.analysis.moments.map((m) => (
              <button key={m.name} className="chip cursor-pointer hover:border-accent" onClick={() => jump(m.t_ms)}>
                {m.name} {m.t_ms === contact ? "" : `${m.t_ms > contact ? "+" : "−"}${(Math.abs(m.t_ms - contact) / 1000).toFixed(2)} s`}
              </button>
            ))}
          </div>
          {shown && frame && <Angles frame={frame} clip={shown.clip} />}
          {shown && !shown.clip.analysis.side_on && (
            <p className="text-xs text-dim">Facing towards or away from the camera here, so bent joints can look straighter than they are.</p>
          )}
        </div>

        <aside className="flex min-w-0 flex-[1_1_18rem] flex-col gap-2" aria-label="What was checked">
          {shown?.clip.analysis.note && <p className="card text-sm">{shown.clip.analysis.note}</p>}
          {shown?.clip.analysis.checks.map((c) => {
            const v = VERDICTS[c.verdict];
            const theirs = other ? checkOf(other, c.key) : undefined;
            return (
              <section key={c.key} className={`card !p-3 text-sm ${shownCheck === c.key ? "!border-accent" : ""}`}>
                <div className="flex items-baseline gap-2">
                  <span className="chip" style={{ color: v.colour }}>
                    <span aria-hidden="true">{v.sign}</span> {v.word}
                  </span>
                  <h3 className="mr-auto font-semibold">{c.title}</h3>
                  <button
                    className="link text-xs"
                    onClick={() => {
                      setShownCheck(c.key);
                      jump(c.at_ms);
                    }}
                    aria-label={`Show ${c.title}`}
                  >
                    Show
                  </button>
                </div>
                <p>{said(c.found)}</p>
                {c.verdict === "fix" && (
                  <>
                    <p className="mt-1">{said(c.advice)}</p>
                    <p className="text-dim">Drill: {said(c.drill)}</p>
                  </>
                )}
                <p className="text-xs text-dim">Aim: {said(c.target)}</p>
                {theirs && <p className="text-xs text-dim">The other one: {VERDICTS[theirs.verdict].sign} {said(theirs.found)}</p>}
              </section>
            );
          })}
        </aside>
      </div>
    </div>
  );
}
