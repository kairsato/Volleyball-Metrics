// How measurements, speeds and dates are written. No browser needed.
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { createServer } from "vite";

const server = await createServer({ configFile: false, server: { middlewareMode: true }, appType: "custom" });
after(() => server.close());
const u = await server.ssrLoadModule("/src/units.ts");
const metric = () => u.setFormats({ lengths: "metric", speeds: "km/h" });
const imperial = () => u.setFormats({ lengths: "imperial", speeds: "mph" });

test("metric leaves lengths as they are, and speeds follow their own choice", () => {
  metric();
  assert.equal(u.said("Hit from zone 4, 1.20 m off the net, 16 cm up, at 18 m/s"), "Hit from zone 4, 1.20 m off the net, 16 cm up, at 65 km/h");
  assert.equal(u.said("floats 12-16 m/s"), "floats 43-58 km/h");
  assert.equal(u.said("Within a metre of the target"), "Within a metre of the target");
  u.setFormats({ speeds: "m/s" });
  assert.equal(u.said("Hips moving 0.6 m/s"), "Hips moving 0.6 m/s");
  assert.equal(u.pace(18.06), "18.1 m/s");
});

test("how hard someone speeds up isn't taken for a speed", () => {
  metric();
  assert.equal(u.said("about 3.6 m/s², at 5 m/s"), "about 3.6 m/s², at 18 km/h");
  assert.deepEqual(u.axisOf("push"), [1, "m/s²"]);
  imperial();
  assert.equal(u.said("about 3.6 m/s²"), "about 12 ft/s²");
  assert.equal(u.axisOf("height")[1], "in");
});

test("imperial changes every measure in a sentence, and nothing else", () => {
  imperial();
  assert.equal(u.said("Met 16 cm above the forehead, 2.43 m up."), "Met 6.3″ above the forehead, 8 ft up.");
  assert.equal(u.said("1.85 m"), "6′ 1″");
  assert.equal(u.said("0.76 m in from the left"), "2′ 6″ in from the left");
  assert.equal(u.said("aim 1 to 2 m off the net"), "aim 3 to 7 ft off the net");
  assert.equal(u.said("about 8-9 m/s"), "about 18-20 mph");
  assert.equal(u.said("stopped 0.25 s before it, 3 of 5 in time, set 30 in a row, at 64°"), "stopped 0.25 s before it, 3 of 5 in time, set 30 in a row, at 64°");
  assert.equal(u.said("half a metre to a metre off the net"), "two to three feet off the net");
  assert.equal(u.said("Within a metre of where"), "Within three feet of where");
  assert.deepEqual([u.distance(4.5), u.distance(0.1, 2), u.distance(-0.12, 2), u.distances(2.6, 3), u.tall(178)], ["14.8 ft", "4″", "-5″", "8.5–9.8 ft", "5′ 10″"]);
  assert.equal(u.pace(18), "40 mph");
});

test("choosing the measurements takes the speed with it, unless both are chosen", () => {
  u.setFormats({ lengths: "metric", speeds: "m/s" });
  u.setFormats({ lengths: "imperial" });
  assert.equal(u.formats().speeds, "mph");
  u.setFormats({ speeds: "km/h" });
  u.setFormats({ dates: "y-m-d" });
  assert.equal(u.formats().speeds, "km/h");
});

test("a height is read however it is typed", () => {
  metric();
  for (const t of ["178", "178 cm", "1.78", "1,78 m", "5'10\"", "5 ft 10 in", "5’10”", "5-10", "70 in"]) assert.equal(u.centimetres(t), 178, t);
  for (const t of ["", "tall", "17", "5'14", "900"]) assert.equal(u.centimetres(t), null, t);
  imperial();
  assert.equal(u.centimetres("70"), 178);
  // What is shown reads back as the same height.
  for (let cm = 150; cm <= 260; cm++) assert.ok(Math.abs(u.centimetres(u.tall(cm)) - cm) <= 1, `${cm}`);
});

test("dates and times are written as chosen, and a date that isn't one is left alone", () => {
  const as = (dates) => { u.setFormats({ dates }); return u.date("2026-01-31"); };
  assert.deepEqual(["d mon y", "mon d y", "d/m/y", "m/d/y", "y-m-d"].map(as), ["31 Jan 2026", "Jan 31, 2026", "31/01/2026", "01/31/2026", "2026-01-31"]);
  for (const t of ["", "last week", "2026-02-31"]) assert.equal(u.date(t), t);
  const at = (h, m) => new Date(2026, 0, 31, h, m).getTime();
  u.setFormats({ times: "24" });
  assert.equal(u.moment(at(9, 5)), "2026-01-31, 09:05");
  u.setFormats({ times: "12" });
  assert.deepEqual([at(0, 5), at(12, 0), at(18, 30)].map(u.moment), ["2026-01-31, 12:05 AM", "2026-01-31, 12:00 PM", "2026-01-31, 6:30 PM"]);
});
