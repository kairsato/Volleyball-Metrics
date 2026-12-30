// Auto play: what is played of the rallies and actions listed, what comes next, and the ball drawn only during a rally.
// No video or browser needed.
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { createServer } from "vite";

const server = await createServer({ configFile: false, server: { middlewareMode: true }, appType: "custom" });
after(() => server.close());
const { actionStretches, covers, following, rallyStretches } = await server.ssrLoadModule("/src/auto.ts");
const { EVERY_RALLY, moments, rallyPasses, rallyWithin } = await server.ssrLoadModule("/src/actionFilter.ts");
const { draw, playAt } = await server.ssrLoadModule("/src/overlay.ts");

const touch = (t_ms, action = "dig", person = 0) => ({ t_ms, action, person, side: null });
const rally = (from_ms, to_ms, more = {}) => ({ from_ms, to_ms, set: 1, void: false, near_team: 0, touches: [], ...more });

test("each rally that counts plays from just before it until just after, within its own video", () => {
  const rallies = [rally(400, 9000), rally(20000, 25000, { void: true }), rally(30000, 39500), rally(40200, 50000)];
  assert.deepEqual(rallyStretches(rallies, [0], 100000), [{ from: 0, to: 11000 }, { from: 29000, to: 41500 }, { from: 39200, to: 52000 }]);
  // The second video starts at 40 s: neither rally beside the join is played into the other video.
  assert.deepEqual(rallyStretches(rallies, [0, 40000], 51000), [{ from: 0, to: 11000 }, { from: 29000, to: 40000 }, { from: 40000, to: 51000 }]);
});

test("between those listed it goes on to the next, and after the last there is none", () => {
  const list = rallyStretches([rally(10000, 15000), rally(30000, 35000)], [0], 60000);
  assert.ok(!covers(list, 5000));
  assert.equal(following(list, 5000).from, 9000);
  assert.ok(covers(list, 12000));
  assert.ok(covers(list, 16999));
  assert.ok(!covers(list, 17000));
  assert.equal(following(list, 17000).from, 29000);
  // Sent to 29 s, the picture shown can be the one before it: that is there already, not still on the way.
  assert.ok(covers(list, 29000 - 1000 / 24));
  assert.equal(following(list, 37000), undefined);
});

test("actions close together play as one, and a filter leaves out the play between", () => {
  const rallies = [rally(10000, 24000, { touches: [touch(11000, "serve"), touch(12500), touch(14000, "attack"), touch(22000, "attack")] })];
  const all = moments(rallies, []);
  const every = actionStretches(all, [0], 60000);
  assert.ok([9000, 12000, 16400].every((ms) => covers(every, ms)));
  const attacks = actionStretches(all.filter((m) => m.touch.action === "attack"), [0], 60000);
  assert.deepEqual(attacks, [{ from: 12000, to: 16500 }, { from: 20000, to: 24500 }]);
  assert.ok(!covers(attacks, 18000));
  assert.equal(following(attacks, 18000).from, 20000);
});

test("rallies are listed by set, action and player, and someone in an ignored team isn't looked for", () => {
  const people = [{ id: 1, team: 1, player: true }, { id: 2, team: 2, player: true }];
  const r = rally(0, 1000, { set: 2, touches: [touch(100, "serve", 1), touch(500, "dig", 2)] });
  const passes = (f, only = 0) => rallyPasses(r, { ...EVERY_RALLY, ...f }, people, only);
  assert.ok(passes({}));
  assert.ok(passes({ set: 2 }) && !passes({ set: 1 }));
  assert.ok(passes({ action: "serve" }) && !passes({ action: "block" }));
  assert.ok(passes({ action: "serve", person: 1 }) && !passes({ action: "serve", person: 2 }));
  assert.ok(!passes({ action: "serve" }, 2));
  const wanted = { set: 2, action: "", person: 2 };
  assert.equal(rallyWithin(wanted, people, () => false), wanted);
  assert.deepEqual(rallyWithin(wanted, people, (team) => team === 2), { ...wanted, person: 0 });
});

/** Which circles are drawn on picture `index`: the size says ball (11) or trail (3). */
function circles(index, play) {
  const times = Float64Array.from({ length: 100 }, (_, i) => i * 40);
  const balls = new Map([...times].map((_, i) => [i, { x: i / 100, y: 0.5, votes: 3, estimated: false }]));
  const drawn = [];
  const g = new Proxy({ canvas: { width: 100, height: 100 } }, { get: (o, k) => (k in o ? o[k] : k === "arc" ? (x, _, r) => drawn.push([Math.round(x), r]) : () => {}), set: () => true });
  draw(g, { times, balls, people: new Map(), holdMs: 100 }, index, { ball: true, trail: true, players: true, zones: false, actions: true }, 1, new Map(), () => false, play);
  return drawn;
}

test("the ball and its trail are drawn during a rally only", () => {
  const rallies = [rally(1000, 2000), rally(3000, 3600, { void: true })];
  const at = (index) => circles(index, playAt(rallies, index * 40));
  const size = (list, r) => list.filter(([, s]) => s === r).length;
  assert.deepEqual(at(10), []);
  assert.deepEqual(at(51), []);
  // Not a rally after all.
  assert.deepEqual(at(80), []);
  assert.equal(size(at(40), 11), 1);
  assert.equal(size(at(40), 3), 12);
  // 0.12 s into the rally: only where the ball was since it began.
  assert.deepEqual(at(28), [[27, 3], [26, 3], [25, 3], [28, 11]]);
  // Both ends belong to it.
  assert.ok(playAt(rallies, 1000) && playAt(rallies, 2000));
});

test("where no rallies are known yet the ball is still drawn", () => {
  assert.equal(circles(40, playAt([], 1600)).length, 13);
  // Looked at, and all of it is warm-up.
  assert.equal(playAt([], 1600, true), null);
});
