// How moments are cut for playlists and videos. No video or browser needed.
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { createServer } from "vite";

const server = await createServer({ configFile: false, server: { middlewareMode: true }, appType: "custom" });
after(() => server.close());
const { actionShot, length, rallyShot, widened } = await server.ssrLoadModule("/src/shots.ts");

const team = (n) => ["Hawks", "Owls"][n - 1];
const shot = (from_ms, to_ms, title = "", video = 1) => ({ video, from_ms, to_ms, title });

test("a rally or an action is named, and starts no earlier than the video", () => {
  assert.deepEqual(rallyShot(1, { from_ms: 500, to_ms: 9000, won: 2 }, 3, team), shot(0, 10500, "Rally 3 · Owls won"));
  assert.equal(rallyShot(1, { from_ms: 500, to_ms: 9000, won: 0 }, 3, team).title, "Rally 3");
  const attack = (person, side) => actionShot(1, { team: side, touch: { t_ms: 5000, action: "attack", person } }, [{ id: 7, name: "Ana" }], team);
  assert.deepEqual(attack(7, 1), shot(3000, 7500, "Attack · Ana"));
  assert.equal(attack(0, 2).title, "Attack · Owls");
  assert.equal(attack(0, 0).title, "Attack");
});

test("moments that run into each other become one, and only then", () => {
  const all = [shot(1000, 3000, "Reception"), shot(2500, 5000, "Set"), shot(9000, 9500, "Attack")];
  assert.deepEqual(widened(all, 0, 0, true), [shot(1000, 5000, "Reception, Set"), shot(9000, 9500, "Attack")]);
  assert.deepEqual(widened(all, 0, 0, false), all);
  // What is added to each counts too.
  assert.equal(widened(all, 2000, 2000, true).length, 1);
  assert.equal(length(widened(all, 2000, 2000, true)), 11.5);
  // Another video, or a list put in another order, isn't joined up.
  assert.equal(widened([shot(0, 3000), shot(1000, 4000, "", 2)], 0, 0, true).length, 2);
  assert.equal(widened([shot(2000, 4000), shot(1000, 3000)], 0, 0, true).length, 2);
  // What it was given is left as it was.
  assert.equal(all[0].to_ms, 3000);
});
