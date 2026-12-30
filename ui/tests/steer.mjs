// Which way the keys move a window. No browser needed.
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { createServer } from "vite";

const server = await createServer({ configFile: false, server: { middlewareMode: true }, appType: "custom" });
after(() => server.close());
const { rolled, steers, wayOf } = await server.ssrLoadModule("/src/steer.ts");

test("space goes up and either Ctrl goes down, and both at once go nowhere", () => {
  assert.equal(wayOf(["Space"], false).rise, 1);
  for (const ctrl of ["ControlLeft", "ControlRight"]) assert.equal(wayOf([ctrl], false).rise, -1);
  assert.equal(wayOf(["Space", "ControlLeft"], false).rise, 0);
  assert.equal(wayOf(["Space", "KeyE"], false).rise, 1);
  assert.equal(wayOf([], false), null);
});

test("Shift goes three times as fast, and nowhere by itself", () => {
  assert.equal(wayOf(["KeyW"], false).pace, 1);
  assert.equal(wayOf(["KeyW"], true).pace, 3);
  assert.equal(wayOf([], true), null);
});

test("the keys still move the view with Ctrl held to go down, and other letters aren't taken", () => {
  assert.equal(steers({ code: "KeyW" }), true);
  assert.equal(steers({ code: "KeyW", ctrlKey: true }), true);
  assert.equal(steers({ code: "KeyW", altKey: true }), false);
  assert.equal(steers({ code: "KeyL" }), false);
});

test("the wheel turns as far with Shift, which makes it sideways", () => {
  assert.equal(rolled({ deltaX: 0, deltaY: 100, shiftKey: false }), 100);
  assert.equal(rolled({ deltaX: 100, deltaY: 0, shiftKey: true }), 100);
  assert.equal(rolled({ deltaX: 100, deltaY: 0, shiftKey: false }), 0);
});
