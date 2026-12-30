// Several videos put together as one match: their order, the joins, and one timeline. No video or browser needed.
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { createServer } from "vite";

const server = await createServer({ configFile: false, server: { middlewareMode: true }, appType: "custom" });
after(() => server.close());
const { before, byTime, inOrder, joins, matchesOf, partAt, partsOf, setsOf, whole } = await server.ssrLoadModule("/src/group.ts");
const { scoreAt } = await server.ssrLoadModule("/src/Rallies.tsx");

const entry = (id, group, place = 0) => ({ video: { id, name: `${id}.mp4` }, group: group ? { id: group, place, carries_on: false, turned: false, said: false } : null });
const ids = (parts) => parts.map((e) => e.video.id);

test("a match is where its first video is in the list, and its videos are in playing order", () => {
  const videos = [entry(9), entry(8, 1, 2), entry(7, 1, 0), entry(6, 1, 1), entry(5)];
  assert.deepEqual(matchesOf(videos).map(ids), [[9], [7, 6, 8], [5]]);
  assert.deepEqual(ids(partsOf(videos, 8)), [7, 6, 8]);
  assert.deepEqual(ids(partsOf(videos, 5)), [5]);
  // Moments are gone through in the order they were played, not the one the videos were added in.
  assert.deepEqual([9, 8, 7, 6, 5].sort(inOrder(videos)), [5, 7, 6, 8, 9]);
  assert.deepEqual([3, 1, 2].sort(inOrder([])), [1, 2, 3]);
});

test("videos are ordered by when they were filmed, or by name if one doesn't say", () => {
  const videos = [{ id: 1, name: "10.mp4" }, { id: 2, name: "9.mp4" }, { id: 3, name: "2.mp4" }];
  assert.deepEqual(byTime(videos, [100, 300, 200]), { ids: [1, 3, 2], timed: true });
  assert.deepEqual(byTime(videos, [100, null, 200]), { ids: [3, 2, 1], timed: false });
});

test("a set goes on into the next video only if the score could be that of one set", () => {
  const part = (...sets) => ({ sets: sets.map((s, i) => [i + 1, s]) });
  assert.deepEqual(joins([part([12, 10]), part([13, 9])]), [false, true]);
  // 22–30 is no score for a set, and neither goes on from one that was won.
  assert.deepEqual(joins([part([6, 25], [4, 6]), part([18, 24]), part([19, 19])]), [false, false, false]);
  assert.deepEqual(joins([part([25, 20]), part([3, 2])]), [false, false]);
  // Three short ones: the third counts from what the first two made together.
  assert.deepEqual(joins([part([8, 8]), part([9, 8]), part([8, 7]), part([5, 5])]), [false, true, true, false]);
  // Past 25 the lead can only be two.
  assert.deepEqual(joins([part([24, 24]), part([4, 2])]), [false, true]);
  // Nothing is known of one still to be analysed.
  assert.deepEqual(joins([part([12, 10]), part(), part([5, 5])]), [false, false, true]);
});

const touch = (t_ms, person) => ({ t_ms, person, action: "dig" });
const rally = (from_ms, to_ms, score, more = {}) => ({ from_ms, to_ms, score, set: 1, served: 1, won: 1, void: false, server: 0, touches: [], ...more });
const person = (id, name, team = 1) => ({ id, name, team, seconds: 10, player: true });
const two = () => whole([
  { video: 7, length: 60000, periods: [], people: [person(1, "Ana"), person(2, null)], rallies: [rally(5000, 15000, [1, 0], { touches: [touch(6000, 1)] }), rally(50000, 59000, [2, 0])] },
  { video: 6, length: 30000, periods: [{ kind: "break", from_ms: 20000, to_ms: 25000, left_out: 0 }], people: [person(1, null), person(4, "ana ")], rallies: [rally(500, 9000, [3, 0], { server: 4, touches: [touch(1000, 4), touch(2000, 1)] })] },
]);

test("one video alone is left just as it is", () => {
  const part = { video: 7, length: 60000, rallies: [rally(1, 2, [1, 0])], periods: [], people: [person(1, null)] };
  const w = whole([part]);
  assert.equal(w.rallies, part.rallies);
  assert.equal(w.people, part.people);
  const change = { kind: "rally", at_ms: 5 };
  assert.equal(w.edit(change).change, change);
  assert.equal(w.edit(change).video, 7);
});

test("videos are put end to end, and one name is one player throughout", () => {
  const w = two();
  assert.deepEqual(w.begins, [0, 60000]);
  assert.equal(w.length, 90000);
  assert.deepEqual(w.rallies.map((r) => r.from_ms), [5000, 50000, 60500]);
  assert.deepEqual(w.periods.map((p) => [p.from_ms, p.to_ms]), [[80000, 85000]]);
  const [ana, stranger, other] = w.people;
  assert.equal(w.people.length, 3);
  assert.equal(ana.seconds, 20);
  assert.deepEqual([stranger.name, other.name], ["#2 · video 1", "#1 · video 2"]);
  assert.deepEqual(w.rallies[2].touches.map((t) => [t.t_ms, t.person]), [[61000, ana.id], [62000, other.id]]);
  assert.equal(w.rallies[2].server, ana.id);
  assert.deepEqual(w.near(61000).map((p) => p.id), [ana.id, other.id]);
  assert.deepEqual(w.near(6000).map((p) => p.id), [ana.id, stranger.id]);
});

test("a correction goes to the video it is in, by its own times and numbers", () => {
  const w = two();
  const [ana, stranger] = w.people;
  assert.deepEqual(w.edit({ kind: "rally", at_ms: 64750, won: 2 }), { video: 6, change: { kind: "rally", at_ms: 4750, won: 2 } });
  assert.deepEqual(w.edit({ kind: "touch", at_ms: 62000, person: ana.id }), { video: 6, change: { kind: "touch", at_ms: 2000, person: 4 } });
  assert.deepEqual(w.edit({ kind: "touch", at_ms: 6000, person: null }).change, { kind: "touch", at_ms: 6000, person: null });
  assert.equal(w.edit({ kind: "touch", at_ms: 62000, person: stranger.id }).change.person, 0);
  assert.deepEqual(w.edit({ kind: "new_touch", t_ms: 63000, person: 0 }).change, { kind: "new_touch", t_ms: 3000, person: 0 });
  // What runs past the end of a video stops there.
  assert.deepEqual(w.edit({ kind: "period", from_ms: 59000, to_ms: 60000 }), { video: 7, change: { kind: "period", from_ms: 59000, to_ms: 60000 } });
  assert.deepEqual(w.edit({ kind: "span", from_ms: 88000, to_ms: 95000 }).change, { kind: "span", from_ms: 28000, to_ms: 30000 });
});

test("moments know their video, and a lead-in never starts in the one before", () => {
  const w = two();
  const shot = (from_ms, to_ms) => ({ video: 0, from_ms, to_ms, title: "" });
  assert.deepEqual(w.shots([shot(59500, 70500), shot(49000, 60500)]).map((s) => [s.video, s.from_ms, s.to_ms]), [[6, 0, 10500], [7, 49000, 60000]]);
  assert.equal(before(w.begins, 60500, 1000), 60000);
  assert.equal(before(w.begins, 5000, 1000), 4000);
  assert.equal(before([0], 500, 1000), 0);
  assert.deepEqual([0, 59999, 60000, 95000].map((ms) => partAt(w.begins, ms)), [0, 0, 1, 1]);
});

test("the score goes on from one video into the next", () => {
  const w = two();
  assert.deepEqual(scoreAt(w.rallies, 60600), { set: 1, score: [2, 0], serving: 1 });
  // One video shown by itself says what it started with.
  assert.deepEqual(scoreAt([rally(500, 9000, [3, 0])], 600, [1, [2, 0]]).score, [2, 0]);
  assert.deepEqual(scoreAt([rally(500, 9000, [3, 0])], 0, [1, [2, 0]]).score, [2, 0]);
  assert.deepEqual(scoreAt([rally(500, 9000, [1, 0], { set: 2 })], 0, [1, [2, 0]]), { set: 2, score: [0, 0], serving: 1 });
  assert.deepEqual(scoreAt([rally(500, 9000, [1, 0])], 0), { set: 1, score: [0, 0], serving: 1 });
});

test("each set says who won it, and whether that is sure", () => {
  const point = (i, set, won, score, more = {}) => rally(i * 1000, i * 1000 + 500, score, { set, won, won_sure: 1, ...more });
  const run = (from, set, one, two, more) => Array.from({ length: one + two }, (_, i) => point(from + i, set, i < one ? 1 : 2, [Math.min(i + 1, one), Math.max(0, i + 1 - one)], more));
  const say = (rallies) => setsOf(rallies).map((s) => [s.set, s.score.join("-"), s.winner, s.over]);
  // The last was still being played when the recording ended.
  assert.deepEqual(say([...run(0, 1, 25, 20), ...run(50, 2, 23, 25), ...run(100, 3, 8, 4)]), [[1, "25-20", 1, true], [2, "23-25", 2, true], [3, "8-4", 1, false]]);
  // One was stopped before it was won, so they are played to time and the last is over too.
  assert.deepEqual(say([...run(0, 1, 18, 24), ...run(50, 2, 19, 19), ...run(100, 3, 8, 4)]), [[1, "18-24", 2, true], [2, "19-19", 0, true], [3, "8-4", 1, true]]);
  // A fifth is to 15.
  const four = [...run(0, 1, 25, 0), ...run(50, 2, 25, 0), ...run(100, 3, 0, 25), ...run(150, 4, 0, 25)];
  assert.equal(setsOf([...four, ...run(200, 5, 15, 9)])[4].over, true);
  assert.equal(setsOf([...four, ...run(200, 5, 14, 9)])[4].over, false);
  // From its first rally that counts to its last.
  const [only] = setsOf([point(0, 1, 1, [0, 0], { void: true }), point(5, 1, 1, [1, 0]), point(9, 1, 1, [2, 0]), point(12, 1, 1, [2, 0], { void: true })]);
  assert.deepEqual([only.from_ms, only.to_ms], [5000, 9500]);
  // Close and unchecked could have gone the other way; far apart, or checked, could not.
  const sure = (one, two, won_sure) => setsOf(run(0, 1, one, two, { won_sure }))[0].sure;
  assert.deepEqual([sure(25, 23, 0.7), sure(25, 6, 0.9), sure(25, 23, 1), sure(19, 19, 1)], [false, true, true, false]);
  assert.deepEqual(setsOf([]), []);
});
