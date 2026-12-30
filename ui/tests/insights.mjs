// Which flight the ball is in through a play, which decides the lines drawn
// and where the side-on camera stands. No video or browser needed.
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { createServer } from "vite";

const server = await createServer({ configFile: false, server: { middlewareMode: true }, appType: "custom" });
after(() => server.close());
// All before the first test: the server closes once those started so far are done.
const { flightAt, flights, flying, sideOnly, spans, touchAt } = await server.ssrLoadModule("/src/setter/moments.ts");
const { because, fixesOf, markOf, numbers, scoreOf, scoresOf, stagesOf, standingOf, tally, versus, weakest, worth } = await server.ssrLoadModule("/src/setter/insight.ts");
const traces = await server.ssrLoadModule("/src/setter/traces.ts");

const track = (from, to) => Array.from({ length: (to - from) / 20 + 1 }, (_, i) => [from + 20 * i, [i / 10, 9, 3]]);
/** Struck at 1000, received at 2000, set at 3000, hit at 4000, down at 4600. */
const play = (receive = true, attack = true) => ({
  from_ms: 700, to_ms: 5200,
  set: { t_ms: 3000, arrival_ms: 3900, ball: track(700, 5200), ideal: track(3060, 4300), scene: { pass_ms: 2000 } },
  receive: receive ? { t_ms: 2000, struck: { t_ms: 1000 }, ideal: track(1980, 3400) } : null,
  attack: attack ? { t_ms: 4000, landed_ms: 4600, ideal: track(4300, 4900) } : null,
});
const at = (p, ms, better) => flights(p).filter(f => f.better === better && flying(f, ms)).map(f => f.flight);

test("one real flight at a time, and none before the ball is struck or after it is down", () => {
  const p = play();
  for (const [ms, want] of [[900, []], [1000, ["incoming"]], [1999, ["incoming"]], [2000, ["receive"]], [3000, ["set"]], [4000, ["attack"]], [4600, []]]) {
    assert.deepEqual(at(p, ms, false), want, `at ${ms}`);
  }
});

test("each part runs from the hit before its touch to the hit after it", () => {
  const span = (p, tab) => [spans(p)[tab].from, spans(p)[tab].to];
  for (const [tab, want] of [["receive", [1000, 3000]], ["set", [2000, 4000]], ["attack", [3000, 4600]], ["overview", [1000, 4600]]]) {
    assert.deepEqual(span(play(), tab), want, tab);
  }
  // Nothing after the set: it ends where the set got to.
  for (const tab of ["set", "attack", "overview"]) assert.equal(span(play(true, false), tab)[1], 3900, tab);
  assert.deepEqual(span(play(false), "overview"), [2000, 4600]);
});

test("a better flight shows only while its own ball is in it", () => {
  const p = play();
  for (const [ms, want] of [[1970, []], [1980, ["receive"]], [3000, []], [3059, []], [3060, ["set"]], [4299, ["set"]], [4300, ["attack"]], [4900, []]]) {
    assert.deepEqual(at(p, ms, true), want, `at ${ms}`);
  }
});

test("a quick set stays the set for half its flight", () => {
  const p = play();
  for (const [ms, want] of [[2549, "receive"], [2550, "set"], [3499, "set"], [3500, "attack"]]) assert.equal(touchAt(p, ms), want);
  p.attack.t_ms = 3400;
  for (const [ms, want] of [[3000, "set"], [3199, "set"], [3200, "attack"]]) assert.equal(touchAt(p, ms), want);
});

test("the map follows the play unless kept on the full court or one side", () => {
  for (const [cover, want] of [["auto", [false, true, false]], ["court", [false, false, false]], ["side", [true, true, true]]]) {
    assert.deepEqual(["receive", "set", "attack"].map(touch => sideOnly(cover, touch)), want, cover);
  }
});

test("the side-on camera is always on a real flight", () => {
  for (const [ms, want] of [[700, "incoming"], [2500, "receive"], [3000, "set"], [5200, "attack"]]) assert.equal(flightAt(flights(play()), ms), want);
  assert.equal(flightAt([], 0), null);
  assert.equal(flightAt(flights(play(false, false)), 2500), "incoming");
  assert.equal(flightAt(flights(play(false, false)), 5000), "set");
});

test("everyone on court is there throughout, stood as they were last seen", async () => {
  const { emptyPose, heldAt, poseAt } = await server.ssrLoadModule("/src/reconstruction/motion.ts");
  const frame = (t_ms, x) => ({ t_ms, at: [x, 5], lift: 0, joints: Array(81).fill(0), sure: 1 });
  // Read from 1000 to 1100, and again from 3000, too long after to be joined.
  const body = { person: 1, height: 1.8, frames: [frame(1000, 2), frame(1100, 2.1), frame(3000, 4), frame(3100, 4)] };
  const pose = emptyPose();
  for (const [ms, x] of [[0, 2], [1050, 2.05], [1900, 2.1], [2200, 4], [9000, 4]]) {
    assert.ok(poseAt(body, heldAt(body, ms), pose), `at ${ms}`);
    assert.ok(Math.abs(pose.at[0] - x) < 0.02, `at ${ms}: ${pose.at[0]}`);
  }
});

test("the video zooms about the pointer and stays on the picture", async () => {
  const { viewOf, wholeOf, zoomed } = await server.ssrLoadModule("/src/setter/picture.ts");
  const shape = 1.2, aspect = 9 / 16, near = (a, b) => assert.ok(Math.abs(a - b) < 1e-9, `${a} ${b}`);
  const area = viewOf({ x: 0.5, y: 0.3, w: 0.4 }, shape, aspect);
  const next = viewOf(zoomed(area, 1.5, 0.7, 0.4, shape, aspect), shape, aspect);
  near(next.w, 0.4 / 1.5);
  near(next.x + next.w * 0.7, area.x + area.w * 0.7);
  near(next.y + next.h * 0.4, area.y + area.h * 0.4);
  // Right out is the whole picture, and right in stops.
  const out = viewOf(zoomed(area, 1e-3, 0.1, 0.9, shape, aspect), shape, aspect);
  for (const k of ["x", "y", "w", "h"]) near(out[k], wholeOf(shape, aspect)[k]);
  near(zoomed(area, 1e6, 0.5, 0.5, shape, aspect).w, 0.05);
  const corner = viewOf({ x: 2, y: 2, w: 0.2 }, shape, aspect);
  near(corner.x + corner.w, 1);
  near(corner.y + corner.h, aspect);
});

const check = (key, verdict, miss = null) => ({ key, title: key, verdict, miss, found: "", target: "", advice: "", drill: "", at_ms: 0, ghost: [] });
const keys = list => list.map(c => c.key);

test("what to work on first is the earliest that is clearly out, never one that only just missed", () => {
  const checks = [
    check("along_net", "fix", 0.9), check("square", "fix", 0.08), check("above_forehead", "fix", 0.5), check("legs", "good"),
    check("hands_early", "fix", 0.6), check("still", "fix", 0.3), check("height", "unseen"),
  ];
  assert.deepEqual(keys(fixesOf("set", checks)), ["hands_early", "still", "above_forehead", "along_net", "square"]);
  assert.deepEqual(tally(checks), { fix: 4, nearly: 1, good: 1, unseen: 1 });
  assert.deepEqual(stagesOf("set", checks).map(s => [s.stage, keys(s.checks)]), [
    ["there", ["hands_early", "still"]], ["contact", ["above_forehead", "square", "legs"]], ["result", ["along_net", "height"]],
  ]);
  // As far out as each other, the feet come before the hands.
  assert.deepEqual(keys(fixesOf("set", [check("hands_early", "fix", 1), check("still", "fix", 1)])), ["still", "hands_early"]);
  // One that isn't measured finely is taken as clearly out.
  assert.equal(markOf(check("legs", "fix")), "fix");
  assert.equal(markOf(check("legs", "fix", 0.25)), "fix");
  assert.deepEqual(fixesOf("set", [check("legs", "good")]), []);
});

test("a height is where the receive was met, but how high the set went", () => {
  assert.equal(stagesOf("receive", [check("height", "good")])[0].stage, "contact");
  assert.equal(stagesOf("set", [check("height", "good")])[0].stage, "result");
});

/** A set 0.89 s late in going, on the half where y is under 9. */
const judged = (open = 0.31, ideal = 0.43) => ({
  set_stats: [{ key: "speed", name: "Set speed", value: "9.6 m/s", ideal: "", score: null }],
  set: {
    t_ms: 3000, side: -1, net_m: 2.43, ball: [[2980, [6, 8, 1.71]], [3020, [6, 8, 1.71]]],
    scene: { pass_ms: 500, leave_ms: 750, arrive_ms: 2160, contact_ms: 2970, reach: "best", contact: [6, 8, 1.96], apex: 4.93, flight_s: 1.44, steps: [{ title: "Go" }] },
    measures: [["reacted", 0.89, "s"], ["stopped", 0.15, "s"], ["hands_early", 0, "s"], ["speed", 9.6, "m/s"], ["peak", 2.76, "m"], ["tempo", 1.6, "s"], ["square", 44, "°"]]
      .map(([key, value, unit]) => ({ key, name: key, value, unit, ideal: "" })),
  },
  receive: null,
  attack: { hit: [1.8, 8.32, 2.5], ideal_hit: [0.6, 8, 2.71], open: { share: open }, ideal_open: { share: ideal }, stats: [] },
});

test("this time is put against the better set, and what each led to", () => {
  assert.deepEqual(versus(judged(), "set").map(r => [r.key, r.real, r.better, r.outcome]), [
    ["reacted", "0.89 s", "0.25 s", false], ["stopped", "0.15 s", "0.81 s", false], ["hands", "0.00 s", "0.20 s or more", false],
    ["met", "1.71 m up", "1.96 m up", false], ["peak", "2.76 m", "2.50 m", false], ["time", "1.60 s", "1.44 s", false],
    ["high", "2.50 m up", "2.71 m up", true], ["open", "31%", "43%", true],
  ]);
  assert.deepEqual(versus(judged(), "attack").map(r => [r.key, r.real, r.better]), [["off", "0.68 m", "1.00 m"], ["high", "2.50 m up", "2.71 m up"], ["open", "31%", "43%"]]);
  // A pass that couldn't be reached in time has no better way of getting there.
  const late = judged();
  late.set.scene.reach = "late";
  assert.deepEqual(versus(late, "set").slice(0, 2).map(r => r.key), ["hands", "met"]);
  assert.deepEqual(versus(judged(), "receive"), []);
  // Nobody is told to set off later, or to stop later, than they did.
  const early = judged();
  for (const [i, v] of [[0, 0], [1, 0.88], [2, 0.47]]) early.set.measures[i].value = v;
  assert.deepEqual(versus(early, "set").slice(0, 3).map(r => [r.real, r.better]), [["0.00 s", "as good already"], ["0.88 s", "as good already"], ["0.47 s", "as good already"]]);
});

test("the better play is only said to be worth something when it was", () => {
  assert.match(worth(judged(), "set"), /43% of the court open to them, not 31%/);
  assert.equal(worth(judged(0.43, 0.4), "set"), "");
  assert.equal(worth({ ...judged(), attack: null }, "set"), "");
  assert.equal(worth(judged(), "receive"), "");
});

test("late hands are put down to setting off late only when they did", () => {
  assert.match(because(judged(), "set", check("hands_early", "fix", 1)), /set off 0\.89 s after the pass, 0\.64 s later/);
  assert.equal(because(judged(), "set", check("square", "fix", 1)), "");
  const prompt = judged();
  prompt.set.measures[0].value = 0.3;
  assert.equal(because(prompt, "set", check("hands_early", "fix", 1)), "");
});

test("every number of a set is there once", () => {
  assert.deepEqual(keys(numbers(judged(), "set")), ["speed", "measure-reacted", "measure-stopped", "measure-hands_early", "measure-square"]);
  assert.equal(numbers(judged(), "set").at(-1).value, "44°");
  assert.deepEqual(numbers(judged(), "receive"), []);
});

test("a touch is scored by its parts, from what could be judged", () => {
  // All good is full marks, and what couldn't be judged isn't counted against them.
  const all = scoreOf("receive", [check("in_time", "good"), check("platform", "good"), check("height", "unseen"), check("to_target", "good")]);
  assert.deepEqual([all.score, all.judged, all.of], [100, 3, 4]);
  // Where it went counts most, and further out counts for less.
  const out = miss => scoreOf("receive", [check("in_time", "good"), check("platform", "good"), check("to_target", "fix", miss)]);
  assert.deepEqual(out(1).parts.map(p => [p.stage, p.score]), [["there", 100], ["contact", 100], ["result", 0]]);
  assert.equal(out(1).score, 60);
  assert.equal(out(0).score, 88);
  assert.ok(out(0.2).score > out(0.6).score);
  assert.ok(scoreOf("receive", [check("in_time", "fix", 1), check("platform", "good"), check("to_target", "good")]).score > out(1).score);
  // A part with nothing judged leaves the others to make up the whole.
  assert.equal(scoreOf("attack", [check("approach", "good"), check("high", "good"), check("open_court", "unseen")]).score, 100);
  // One thing is too little to go by.
  assert.equal(scoreOf("attack", [check("high", "good"), check("open_court", "unseen")]), null);
  assert.deepEqual([75, 74, 50, 49].map(standingOf), ["good", "fair", "fair", "poor"]);
});

test("the touch to improve most is the lowest, and the first of those as low", () => {
  const good = [check("in_time", "good"), check("to_target", "good")];
  const bad = [check("in_time", "good"), check("platform", "good"), check("to_target", "fix", 1)];
  const of = (receive, set, attack) => scoresOf({ receive: receive && { checks: receive }, set: { checks: set }, attack: attack && { checks: attack } });
  const low = weakest(of(bad, [check("still", "good"), check("square", "good"), check("height", "fix", 1)], [check("hit_spot", "good"), check("high", "good")]));
  assert.deepEqual([low.touch, low.score, low.part, low.level], ["receive", 60, "Where it went", ["set"]]);
  assert.equal(weakest(of(good, [check("still", "good"), check("square", "good")], null)), null);
  assert.deepEqual(of(null, [check("still", "unseen"), check("square", "unseen")], null), []);
  assert.equal(weakest([]), null);
  // One that less than half could be judged of is scored, but not chosen.
  const rough = [check("hit_spot", "fix", 1), check("high", "fix", 1), ...["approach", "jump_timing", "open_court"].map(k => check(k, "unseen"))];
  assert.deepEqual([scoreOf("attack", rough).score, scoreOf("attack", rough).rough, weakest(of(good, good, rough))], [0, true, null]);
});

test("the run-up and the jump are each checked in their own part of an attack", () => {
  assert.deepEqual(stagesOf("attack", ["open_court", "high", "jump_timing", "hit_spot", "approach"].map(k => check(k, "good"))).map(s => [s.stage, keys(s.checks)]), [
    ["there", ["approach", "hit_spot"]], ["contact", ["jump_timing", "high"]], ["result", ["open_court"]],
  ]);
});

test("a setter with nowhere better to be is not told how to get there", () => {
  const held = judged();
  held.set.scene.reach = "held";
  assert.deepEqual(versus(held, "set").slice(0, 2).map(r => r.key), ["hands", "met"]);
});

/** A run from 1.6 s before the hit, off the floor from 0.3 before to 0.3 after, the hand quickest 0.02 before. */
const trace = (go = -1.6) => ({
  set: -1.5, go, takeoff: -0.3, top: 0, landing: 0.3, swing: -0.02, plant_speed: 2.5, fastest: 3, fastest_at: -0.6, jump: 0.44,
  points: Array.from({ length: 111 }, (_, i) => {
    const t = -1.8 + i / 50;
    return [t, Math.max(0, t - go), t < -1 ? 2 : -1, Math.max(0, 0.44 - 4.9 * t * t), 10 - Math.abs(t + 0.02) * 10];
  }),
});

test("a graph runs from the first of the two starting in, and each line of the run-up stops at its take-off", () => {
  const timing = { real: trace(), better: trace(-1.4) };
  const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-6, `${a} ${b}`);
  near(traces.spanOf("run", timing)[0], -1.65);
  assert.equal(traces.spanOf("run", timing)[1], 0);
  near(traces.spanOf("run", { ...timing, real: null })[0], -1.45);
  near(traces.spanOf("jump", timing)[0], -0.55);
  assert.deepEqual(traces.drawn("run", timing.real, [-1.65, 0]), [-1.6, -0.3]);
  assert.deepEqual(traces.drawn("jump", timing.real, [-0.55, 0.35]), [-0.55, 0.35]);
  near(traces.valueAt(timing.real, "speed", -1.01), 0.59);
  assert.equal(traces.valueAt(timing.real, "speed", 2), null);
  assert.equal(traces.valueAt(timing.real, "speed", -3), null);
});

test("an axis is in round numbers that hold every value", () => {
  assert.deepEqual(traces.ticks(-7.7, 6.6), [-10, -5, 0, 5, 10]);
  assert.deepEqual(traces.ticks(0, 48), [0, 20, 40, 60]);
  for (const [low, high] of [[0, 0.5], [-4.4, 7.3], [0, 43], [-25, 21]]) {
    const t = traces.ticks(low, high);
    assert.ok(t[0] <= low && t.at(-1) >= high && t.length >= 3 && t.length <= 7, `${low} ${high}: ${t}`);
  }
});

test("the moments of an attack are put side by side, or the ideal alone", () => {
  const rows = traces.moments("jump", { real: { ...trace(), top: -0.08 }, better: trace() });
  assert.deepEqual(rows[1], { name: "Top of the jump", real: "0.08 s before", better: "at the hit" });
  assert.deepEqual(rows[2].better, "0.44 m");
  assert.ok(traces.moments("run", { real: null, better: trace() }).every(r => r.real === null && r.better));
});
