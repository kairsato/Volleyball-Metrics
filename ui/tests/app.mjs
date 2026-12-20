// Drives the real app window (Windows, WebView2) and checks what it shows.
//   npm run check-app                         generated videos: import, timing, keys, layouts
//   npm run check-app -- --video <file>       also: a real match, scrubbing while it is analysed,
//                                             and killing the analyser part way
//   ... --court <courts.json> --court-id <id>  also: the court screen, people, names and joining
// Needs `npm run build`, then `cargo build --release --features vball-app/testing`,
// the models, and FFmpeg.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const argument = (name) => (process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : null);
const real = argument("--video");
const shots = argument("--shots") ?? mkdtempSync(join(tmpdir(), "vball-shots-"));
mkdirSync(shots, { recursive: true });
const work = mkdtempSync(join(tmpdir(), "vball-app-"));
const PORT = 9333;
let failed = 0;
const check = (what, ok, detail = "") => {
  if (!ok) failed++;
  console.log(`${ok ? "PASS" : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// A video whose top strip spells each picture's number in binary.
const CODE = "geq=lum='if(lt(Y,80)*lt(X,960),16+219*mod(floor(N/pow(2,floor(X/80))),2),90)':cb=128:cr=128";
function generate(name, extra, seconds = 10) {
  const file = join(work, name);
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", `color=c=gray:s=1280x720:r=60:d=${seconds}`,
    "-vf", `format=yuv420p,${CODE}${extra}`, "-fps_mode", "passthrough", "-c:v", "libx264", "-pix_fmt", "yuv420p", file]);
  return file;
}

const output = [];
let app;
async function start() {
  const began = Date.now();
  let ready;
  const readied = new Promise((r) => (ready = r));
  app = spawn(join(process.env.CARGO_TARGET_DIR || join(repo, "target"), "release", "vball-app.exe"), [], {
    // A profile of its own, so that a copy of the app that is already open doesn't get in the way.
    env: { ...process.env, VBALL_LIBRARY: join(work, "library"), VBALL_TEST_PORT: String(PORT), WEBVIEW2_USER_DATA_FOLDER: join(work, "profile") },
    stdio: ["ignore", "ignore", "pipe"],
  });
  app.stderr.on("data", (d) => {
    output.push(String(d));
    if (String(d).includes("interface ready")) ready(Date.now() - began);
  });
  const ms = await Promise.race([readied, sleep(20000).then(() => null)]);
  let last = "";
  for (let i = 0; i < 160; i++) {
    try {
      const browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
      const page = browser.contexts()[0].pages()[0];
      return { browser, page, ms };
    } catch (e) {
      last = e.message;
      await sleep(250);
    }
  }
  throw new Error(`could not connect to the app: ${last}\n${output.join("")}`);
}
async function stop(browser) {
  await browser.close().catch(() => {});
  const gone = new Promise((r) => app.once("exit", r));
  app.kill();
  await gone;
  await sleep(500);
}

const invoke = (page, command, args) =>
  page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);
const entry = async (page, name) => (await invoke(page, "list_videos")).find((e) => e.video.name === name);
async function until(what, test, seconds) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(200)) if (await test()) return true;
  check(what, false, "timed out");
  return false;
}

/** Seeks and waits for the new picture to be presented; returns the time taken. */
const seek = (page, to) =>
  page.evaluate((t) => new Promise((done) => {
    const v = document.querySelector("video");
    const began = performance.now();
    const limit = setTimeout(() => done(null), 3000);
    v.requestVideoFrameCallback(() => { clearTimeout(limit); done(performance.now() - began); });
    v.currentTime = t;
  }), to);

/** Reads the picture number from a screenshot of the video. */
async function number(page) {
  const png = (await page.locator("video").screenshot()).toString("base64");
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/png;base64,${data}`;
    await image.decode();
    const c = document.createElement("canvas");
    c.width = image.width; c.height = image.height;
    const g = c.getContext("2d");
    g.drawImage(image, 0, 0);
    const v = document.querySelector("video");
    const fit = Math.min(v.clientWidth / 1280, v.clientHeight / 720) * (image.width / v.clientWidth);
    const left = (image.width - 1280 * fit) / 2, top = (image.height - 720 * fit) / 2;
    let n = 0;
    for (let bit = 0; bit < 12; bit++) {
      if (g.getImageData(left + (bit * 80 + 40) * fit, top + 40 * fit, 1, 1).data[0] > 128) n |= 1 << bit;
    }
    return n;
  }, png);
}

async function openMatch(page, name) {
  await page.getByRole("button", { name, exact: true }).click();
  await page.waitForFunction(() => document.querySelector("video")?.readyState >= 2, null, { timeout: 30000 });
}

/** One named side can be on either end of the court. The generated videos have no final score. */
async function previewResults(page) {
  const matches = await invoke(page, "match_lines");
  const team = await invoke(page, "add_team", { name: "Kites" });
  const refresh = async () => {
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByRole("button", { name: "Matches", exact: true }).click();
  };
  for (const [i, { info }] of matches.entries()) {
    await invoke(page, "save_match_info", { info: { ...info, [i ? "team2" : "team1"]: team } });
  }
  await refresh();
  for (const [i, { info }] of matches.entries()) {
    const row = page.locator(`[data-preview="${info.video}"]`);
    const result = i ? "Lost" : "Won";
    const set = row.getByRole("button", { name: /Set result/ });
    await set.waitFor();
    check("an unnamed opponent and an unknown result are omitted", !/Team [12]|\b(won|lost)\b/i.test(await row.innerText()));
    await set.click();
    await row.getByRole("button", { name: result, exact: true }).click();
    await row.getByText(result.toLowerCase(), { exact: true }).waitFor();
    check(`the preview says Kites ${result.toLowerCase()}`, (await row.textContent()).includes(`Kites ${result.toLowerCase()}`));
  }
  await refresh();
  for (const [i, { info }] of matches.entries()) {
    const row = page.locator(`[data-preview="${info.video}"]`);
    await row.getByText(i ? "lost" : "won", { exact: true }).waitFor();
    await row.getByRole("button", { name: "Match details" }).click();
    await row.getByRole("button", { name: "Auto" }).click();
    await row.getByRole("button", { name: /Set result/ }).waitFor();
    await invoke(page, "save_match_info", { info });
  }
  await invoke(page, "remove_team", { id: team });
  await refresh();
}

async function frameSync(page, name, label) {
  await openMatch(page, name);
  await page.waitForFunction(() => document.querySelector("canvas").dataset.frame !== undefined, null, { timeout: 15000 });
  let wrong = [], checked = 0;
  // Includes both sides of the join between saved segments, at 9 s.
  const times = [0.5, 1.234, 2.05, 3.3333, 4.9, 6.001, 7.77, 8.983, 9.0, 9.017, 9.5];
  for (const t of times) {
    await seek(page, t);
    await sleep(120);
    const shown = await number(page);
    const drawn = Number(await page.evaluate(() => document.querySelector("canvas").dataset.frame ?? NaN));
    checked++;
    if (!(Math.abs(drawn - (shown * 1000) / 60) <= 1.5)) wrong.push(`t=${t}: picture ${shown}, overlay ${drawn} ms`);
  }
  check(`${label}: after seeking, the overlay uses the picture on screen`, wrong.length === 0, wrong.join("; ") || `${checked} seeks`);
  await seek(page, 2);
  const before = await number(page);
  await page.keyboard.press(".");
  await sleep(300);
  const after = await number(page);
  await page.keyboard.press(",");
  await sleep(300);
  check(`${label}: . and , step one picture`, after > before && after - before <= 2 && (await number(page)) === before, `${before} -> ${after}`);

  // While playing: does the time the webview reports for a picture match the picture?
  const played = await page.evaluate(() => new Promise((done) => {
    const app = document.querySelector("video");
    const v = document.createElement("video");
    v.crossOrigin = "anonymous"; v.muted = true; v.src = app.src;
    const c = document.createElement("canvas");
    c.width = 1280; c.height = 80;
    const g = c.getContext("2d", { willReadFrequently: true });
    let seen = 0, newer = 0, older = 0, worst = 0;
    const frame = (_, meta) => {
      g.drawImage(v, 0, 0, 1280, 80, 0, 0, 1280, 80);
      let n = 0;
      for (let bit = 0; bit < 12; bit++) if (g.getImageData(bit * 80 + 40, 40, 1, 1).data[0] > 128) n |= 1 << bit;
      // Positive: the picture had already moved on from the one the callback described.
      const gap = (n * 1000) / 60 - meta.mediaTime * 1000;
      seen++; worst = Math.max(worst, Math.abs(gap));
      if (gap > 1.5) newer++;
      if (gap < -1.5) older++;
      if (seen < 450) v.requestVideoFrameCallback(frame); else { v.pause(); done({ seen, newer, older, worst }); }
    };
    v.requestVideoFrameCallback(frame);
    v.onerror = () => done({ error: v.error?.message });
    void v.play();
    setTimeout(() => done({ seen, newer, older, worst }), 12000);
  }));
  // The callback is best-effort and can run one picture late, so a rare miss by
  // one is allowed here. The count is printed, and recorded in RESULTS.md.
  const late = played.newer + played.older;
  const [most, allowed] = [played.worst, Math.ceil(played.seen / 100)];
  check(`${label}: while playing, pictures are timed to within one, nearly all exactly`,
    played.seen > 300 && most < 1000 / 50 && late <= allowed, JSON.stringify(played));
  await page.getByRole("button", { name: "← Matches" }).click();
}

/** Rallies, the score, review by keyboard, corrections and undo. */
async function rallies(page, name, id) {
  const read = async () => (await invoke(page, "game", { id, have: 0 }));
  await until("the match is worked out", async () => ((await read()).game?.rallies.length ?? 0) > 0, 120);
  await openMatch(page, name);
  const first = (await read()).game.rallies;
  const rows = page.locator('ol[aria-label="Rallies"] > li');
  await rows.first().waitFor({ timeout: 20000 });
  check("the rallies are listed", (await rows.count()) === first.length, `${first.length}`);
  check("each rally is on the timeline", (await page.locator('[aria-label="Rally timeline"] button').count()) === first.length);
  const unsure = first.filter((r) => !r.void && !r.checked && (r.won === 0 || r.won_sure < 0.8 || r.sure < 0.7)).length;
  console.log(`     ${first.length} rallies, ${unsure} to check, ${first.reduce((n, r) => n + r.touches.length, 0)} touches`);

  await seek(page, first[2].from_ms / 1000 + 1);
  await sleep(500);
  const score = await page.getByTestId("score").innerText();
  check("the score is shown over the video", /Set 1/.test(score), score.replace(/\s+/g, " "));
  await page.screenshot({ path: join(shots, "rallies.png") });

  await page.getByRole("button", { name: "Play rally 2", exact: true }).click();
  await until("playing a rally starts just before it", async () => {
    const at = await page.evaluate(() => document.querySelector("video").currentTime * 1000);
    return at >= first[1].from_ms - 1100 && at <= first[1].to_ms;
  }, 10);

  await page.getByRole("button", { name: /Check \d+ doubtful/ }).click();
  const review = page.locator('section[aria-label="Review"]');
  await review.waitFor();
  await page.screenshot({ path: join(shots, "review.png") });
  const asked = Number((await review.locator("h2").innerText()).match(/Rally (\d+)/)[1]) - 1;
  const other = first[asked].won === 1 ? 2 : 1;
  const began = Date.now();
  await page.keyboard.press(String(other));
  await until("a key settles who won", async () => (await read()).game.rallies[asked].won === other, 20);
  console.log(`     a correction was applied in ${Date.now() - began} ms`);
  const fixed = (await read()).game.rallies;
  check("the winner serves the next rally", fixed[asked + 1] === undefined || fixed[asked + 1].served === other);
  check("review moves on to the next doubtful rally", (await review.count()) === 0 || !(await review.locator("h2").innerText()).startsWith(`Rally ${asked + 1} `));
  await page.keyboard.press("u");
  await until("undo takes it back", async () => (await read()).game.rallies[asked].won === first[asked].won, 20);
  check("nothing is left to take back", (await read()).undoable === 0);

  await page.keyboard.press("Escape");
  // The estimates: a range beside a touch, and the rally redrawn in 3D.
  const flown = first.findIndex((r) => r.touches.some((t) => t.flight));
  check("some ball paths are fitted", flown >= 0, `${first.flatMap((r) => r.touches).filter((t) => t.flight).length} paths`);
  if (flown >= 0) {
    await rows.nth(flown).locator("button[aria-expanded]").click();
    const estimate = rows.nth(flown).getByTestId("estimate").first();
    await estimate.waitFor();
    check("a touch shows its estimate as a range", /\d+(\.\d)?–\d+/.test(await estimate.innerText()), await estimate.innerText());
    const touch = first[flown].touches.find((t) => t.flight);
    await seek(page, (touch.t_ms + touch.flight.duration_s * 500) / 1000);
    await page.keyboard.press("d");
    const replay = page.locator('section[aria-label="3D replay"]');
    await replay.locator("canvas").waitFor();
    await until("the 3D replay says what is estimated", async () => /paths, estimated/.test(await replay.innerText()), 5);
    await sleep(500);
    await page.screenshot({ path: join(shots, "replay.png") });
    await replay.getByRole("button", { name: "Side" }).click();
    await sleep(200);
    await page.screenshot({ path: join(shots, "replay-side.png") });
    await page.keyboard.press("d");
    check("the 3D replay closes", (await replay.count()) === 0);
    await rows.nth(flown).locator("button[aria-expanded]").click();
  }
  await rows.nth(0).locator("button[aria-expanded]").click();
  const touches = rows.nth(0).locator('ul[aria-label="Touches"] li');
  const had = first[0].touches.length;
  if (had > 0) {
    await rows.nth(0).locator('select[aria-label="Action"]').first().selectOption("free_ball");
    await until("a touch's action can be changed", async () => (await read()).game.rallies[0].touches[0]?.action === "free_ball", 20);
    await rows.nth(0).getByRole("button", { name: "Remove this touch" }).first().click();
    await until("a touch can be removed", async () => (await read()).game.rallies[0].touches.length === had - 1, 20);
    await page.screenshot({ path: join(shots, "touches.png") });
    await page.keyboard.press("u");
    await page.keyboard.press("u");
    await until("both changes to touches are undone", async () => (await read()).undoable === 0, 20);
    check("the touches are back as they were", (await touches.count()) === had);
  }
  await page.getByRole("button", { name: "← Matches" }).click();
}

/** Choosing where each step of a match is read from. */
async function versionSteps(page, name, id) {
  const file = join(work, "theirs.json");
  await invoke(page, "export_external", { id, file });
  await invoke(page, "import_external", { id, file });
  // Opened after, so that the screen lists the file.
  await openMatch(page, name);
  const theirs = (await invoke(page, "versions", { id })).find((v) => v.source === "imported");
  const live = async () => (await invoke(page, "game", { id, have: 0 })).game.rallies.filter((r) => !r.void).length;
  const before = await live();
  await page.getByRole("button", { name: /^Version:/ }).click();
  const sheet = page.getByRole("dialog", { name: "Versions" });
  const steps = sheet.getByRole("list", { name: "Pipeline steps" });
  const from = (group, name) => group.getByRole("radio", { name });
  const ball = steps.getByRole("radiogroup", { name: "Ball" });
  await ball.waitFor({ timeout: 20000 });
  await page.screenshot({ path: join(shots, "versions.png") });
  await from(ball, /theirs/).click();
  await until("one step can come from a file", async () => {
    const now = await invoke(page, "version_steps", { id });
    return now.every((s) => s.choice === (s.id === "ball" ? theirs.id : "analysed"));
  }, 60);
  await until("the header says the steps differ", () => page.getByRole("button", { name: "Version: Mixed by step" }).isVisible(), 60);
  const mixed = await live();
  check("the match keeps its rallies when the ball is from a file", mixed === before, `${mixed} of ${before}`);
  await page.screenshot({ path: join(shots, "versions-mixed.png") });
  const every = sheet.getByRole("radiogroup", { name: "All steps" });
  await from(every, /theirs/).click();
  await until("a whole file can be taken at once", async () => (await invoke(page, "version_steps", { id })).every((s) => s.choice === theirs.id), 60);
  await from(every, /Local optimised flow/).click();
  await until("all steps can be set back at once", async () => (await invoke(page, "versions", { id }))[0].active, 60);
  await invoke(page, "remove_version", { id, version: theirs.id });
  await sheet.getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "← Matches" }).click();
}

/** The match report: the figures, the graphs, and watching what a number counts. */
async function report(page, name, id) {
  await openMatch(page, name);
  await page.getByRole("button", { name: "Report", exact: true }).click();
  const sheet = page.locator(".report");
  const began = Date.now();
  await sheet.getByRole("heading", { name: "The story of the match" }).waitFor({ timeout: 30000 });
  console.log(`     the report opened in ${Date.now() - began} ms`);
  const data = (await invoke(page, "report", { id, have: "" })).report;
  const game = (await invoke(page, "game", { id, have: 0 })).game;
  check("the report counts every rally", data.rallies === game.rallies.filter((r) => !r.void).length, `${data.rallies}`);
  const kept = await invoke(page, "versions", { id });
  check("the analysis is the first version and the one in use", kept[0]?.id === "analysed" && kept[0].active === true);
  const part = (name) => sheet.getByRole("tab", { name, exact: true });
  const parts = ["Overview", "Attack", "Receive", "Set", "Serve and defence", "Players"];
  await part("Overview").click();
  await page.screenshot({ path: join(shots, "report.png") });
  const missing = [];
  for (const graph of ["The teams side by side", "who was ahead", "Who did what", "chance of winning it", ": rotations", ": side-out by pass", ": setting", ": attacks", ": serves", ": defence"]) {
    if ((await sheet.locator("figcaption", { hasText: graph }).count()) === 0) missing.push(graph);
  }
  check("every graph is there", missing.length === 0, missing.join(", "));
  for (const name of parts.slice(1)) {
    await part(name).click();
    await page.screenshot({ path: join(shots, `report-${name.split(" ")[0].toLowerCase()}.png`) });
  }
  // A player's own page, from the report.
  const analyse = sheet.getByRole("button", { name: /^Analyse / }).first();
  if (await analyse.count()) {
    await analyse.click();
    await sheet.getByRole("heading", { name: "Skills, out of 100" }).last().waitFor();
    await page.screenshot({ path: join(shots, "report-player.png") });
    await sheet.getByRole("button", { name: "← All players" }).click();
    check("a player opens from the report and closes again", (await sheet.getByRole("button", { name: "← All players" }).count()) === 0);
  }
  await part("Overview").click();
  const size = page.viewportSize() ?? (await page.evaluate(() => ({ width: innerWidth, height: innerHeight })));
  await page.setViewportSize({ width: 1366, height: 4200 });
  await sleep(300);
  await page.screenshot({ path: join(shots, "report-all.png") });
  await page.setViewportSize({ width: 390, height: 844 });
  await sleep(300);
  await page.screenshot({ path: join(shots, "report-phone.png") });
  const wide = [];
  for (const name of parts) {
    await part(name).click();
    await sleep(100);
    if (!(await sheet.evaluate((e) => e.scrollWidth <= e.clientWidth + 1))) wide.push(name);
  }
  check("every part of the report fits a phone's width", wide.length === 0, wide.join(", "));
  await part("Overview").click();
  await page.emulateMedia({ media: "print" });
  await page.setViewportSize({ width: 794, height: 1123 });
  await sleep(300);
  await page.screenshot({ path: join(shots, "report-print.png") });
  await page.emulateMedia({ media: "screen" });
  await page.setViewportSize(size);

  // The format to follow, in a popup with a copy button; Escape closes only the popup.
  await sheet.getByRole("button", { name: "JSON structure" }).click();
  const shape = page.getByRole("dialog", { name: "JSON structure" });
  await shape.waitFor();
  const shown = await shape.locator("pre").innerText();
  check("the popup shows the structure the analysis uses", shown.includes("vball-external-2") && shown.includes("keypoints_m"));
  check("the popup has a copy button", await shape.getByRole("button", { name: "Copy" }).isVisible());
  await page.keyboard.press("Escape");
  check("Escape closes the popup and leaves the report", (await shape.count()) === 0 && (await sheet.isVisible()));

  // What the app is made of, in the same kind of popup.
  await sheet.getByRole("button", { name: "How it works" }).click();
  const made = page.getByRole("dialog", { name: "How the app works" });
  await made.waitFor();
  check("the popup explains how the app works", (await made.innerText()).includes("The analyser"));
  await page.keyboard.press("Escape");
  check("Escape closes it and leaves the report", (await made.count()) === 0 && (await sheet.isVisible()));

  // A number plays what it was counted from, one moment after another.
  const clips = [...data.teams[0].points.clips].sort((a, b) => a.from_ms - b.from_ms);
  await sheet.getByTitle("Play what was counted").first().click();
  const reel = page.getByTestId("reel");
  await reel.waitFor();
  const at = () => page.evaluate(() => document.querySelector("video").currentTime * 1000);
  await until("a number plays the first moment behind it", async () => {
    const now = await at();
    return now >= clips[0].from_ms - 100 && now <= clips[0].to_ms + 500;
  }, 10);
  check("it says how many there are", (await reel.innerText()).includes(`1 of ${clips.length}`), (await reel.innerText()).split("\n")[0]);
  if (clips.length > 1) {
    await page.keyboard.press("n");
    await until("the next moment follows", async () => {
      const now = await at();
      return now >= clips[1].from_ms - 100 && now <= clips[1].to_ms + 500;
    }, 10);
  }
  await reel.getByRole("button", { name: "Back to report" }).click();
  await sheet.waitFor();
  check("back to the report", (await sheet.count()) === 1);
  await sheet.getByRole("button", { name: "Close" }).click();

  // The save window can't be driven from here, so the files are asked for directly.
  for (const [kind, starts] of [["csv", /^\uFEFF?[a-z_]+,/], ["dvw", /^\[3DATAVOLLEYSCOUT\]/], ["parquet", /^PAR1/]]) {
    const file = join(shots, `export.${kind}`);
    await invoke(page, "export_stats", { id, file });
    const head = readFileSync(file).subarray(0, 40).toString("utf8");
    check(`the ${kind} export is written`, starts.test(head), head.split(/\r?\n/)[0]);
    rmSync(file);
  }
  await page.getByRole("button", { name: "← Matches" }).click();
}

/** The court screen, then who is who, with names that survive being worked out again. */
async function playback(page, name, id) {
  const game = (await invoke(page, "game", { id, have: 0 })).game;
  const live = game.rallies.filter((r) => !r.void);
  await openMatch(page, name);
  await page.locator('ol[aria-label="Rallies"] > li').first().waitFor({ timeout: 20000 });
  const at = () => page.evaluate(() => document.querySelector("video").currentTime * 1000);
  const paused = () => page.evaluate(() => document.querySelector("video").paused);

  const lines = await invoke(page, "court_lines", { id });
  check("the court can be drawn over the video", (lines?.lines.length ?? 0) >= 5 && lines.zones.length === 12);

  // A serve: its label, the zones and the map, all on one picture.
  const rally = live.find((r) => r.touches.some((t) => t.action === "serve")) ?? live[0];
  const serve = rally.touches.find((t) => t.action === "serve") ?? rally.touches[0];
  await seek(page, (serve.t_ms + 150) / 1000);
  const painted = (r, g, b) =>
    page.evaluate(([r, g, b]) => {
      const c = document.querySelector("canvas");
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i + 3] > 200 && Math.abs(d[i] - r) < 30 && Math.abs(d[i + 1] - g) < 30 && Math.abs(d[i + 2] - b) < 30) n++;
      return n;
    }, [r, g, b]);
  await until("a touch is labelled when it happens", async () => (await painted(255, 216, 77)) > 20, 10);
  const white = await painted(255, 255, 255);
  await page.keyboard.press("z");
  await page.keyboard.press("m");
  await until("court zones are drawn", async () => (await painted(255, 255, 255)) > white + 100, 5);
  const map = page.getByTestId("map");
  await until("the court map shows where the players are", async () => (await map.locator("svg > circle, svg > rect").count()) >= 4, 10);
  await page.screenshot({ path: join(shots, "playback.png") });
  await page.keyboard.press("z");
  await page.keyboard.press("m");
  check("the court map closes", (await map.count()) === 0);

  const rows = page.locator('ol[aria-label="Rallies"] > li');
  await page.locator('select[aria-label="With the action"]').selectOption("attack");
  const attacked = game.rallies.filter((r) => r.touches.some((t) => t.action === "attack")).length;
  check("the rallies can be filtered by action", attacked > 0 && (await rows.count()) === attacked, `${attacked} of ${game.rallies.length} with an attack`);
  await page.locator('select[aria-label="With the action"]').selectOption("");
  check("clearing the filter lists them all", (await rows.count()) === game.rallies.length);

  // The actions list: every touch in order, followed as the video plays, and filtered by action and by team.
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  const acts = page.locator('ol[aria-label="Actions"] > li[data-action]');
  const everyTouch = live.reduce((n, r) => n + r.touches.length, 0);
  check("the actions list shows every touch", everyTouch > 0 && (await acts.count()) === everyTouch, `${everyTouch}`);
  await seek(page, (serve.t_ms + 150) / 1000);
  await until("the action just played is marked", async () =>
    (await page.locator('ol[aria-label="Actions"] > li[aria-current="true"]').first().getAttribute("data-action").catch(() => null)) === serve.action, 10);
  const attacks = live.reduce((n, r) => n + r.touches.filter((t) => t.action === "attack").length, 0);
  await page.getByRole("button", { name: "Attack", exact: true }).click();
  check("the actions can be filtered by what was done", (await acts.count()) === attacks, `${attacks} attacks`);
  await page.locator('select[aria-label="Team"]').selectOption("1");
  const one = await acts.count();
  await page.locator('select[aria-label="Team"]').selectOption("2");
  const two = await acts.count();
  check("the actions can be filtered by team", one <= attacks && two <= attacks && one + two <= attacks, `${one} and ${two} of ${attacks}`);
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  check("clearing the actions filter lists them all", (await acts.count()) === everyTouch);
  await page.getByRole("button", { name: "Rallies", exact: true }).click();

  // Loop: the shortest rally, played at twice the speed, comes round again.
  const short = live.reduce((a, b) => (b.to_ms - b.from_ms < a.to_ms - a.from_ms ? b : a));
  await page.keyboard.press("l");
  await page.keyboard.press("]");
  await page.keyboard.press("]");
  await page.getByRole("button", { name: `Play rally ${game.rallies.indexOf(short) + 1}`, exact: true }).click();
  let furthest = 0;
  await until("a looped rally starts again", async () => {
    const now = await at();
    if (now + 1500 < furthest) return true;
    furthest = Math.max(furthest, now);
    return false;
  }, (short.to_ms - short.from_ms) / 2000 + 15);
  await page.keyboard.press("l");

  // Rallies only: from the gap after a rally, playing jumps to the next one.
  const gap = live.findIndex((r, i) => live[i + 1] && live[i + 1].from_ms - r.to_ms > 8000);
  if (gap >= 0) {
    await page.keyboard.press("o");
    await page.evaluate(() => document.querySelector("video").pause());
    await seek(page, (live[gap].to_ms + 2500) / 1000);
    await page.keyboard.press(" ");
    await until("the time between rallies is skipped", async () => (await at()) >= live[gap + 1].from_ms - 1200, 3);
    await page.keyboard.press(" ");
    await until("and it can still be paused", paused, 5);
    await page.keyboard.press("o");
  }
  await page.keyboard.press("[");
  await page.keyboard.press("[");

  // Two rallies side by side: hold the first, then compare the second with it.
  const [first, second] = live;
  for (const rally of [first, second]) {
    await page.getByRole("button", { name: `Play rally ${game.rallies.indexOf(rally) + 1}`, exact: true }).click();
    await sleep(700);
    await page.keyboard.press("c");
  }
  const beside = page.getByRole("dialog", { name: "Two moments side by side" });
  const times = () => beside.evaluate((d) => [...d.querySelectorAll("video")].map((v) => (v.readyState >= 2 ? v.currentTime * 1000 : -1)));
  await until("two moments are shown side by side, each at its own start", async () => {
    const now = await times();
    return now.length === 2 && Math.abs(now[0] - first.from_ms) < 1800 && Math.abs(now[1] - second.from_ms) < 1800;
  }, 15);
  const before = await times();
  await beside.getByRole("button", { name: "Play", exact: true }).click();
  await until("and they play together", async () => (await times()).every((t, i) => t > before[i] + 500), 10);
  await beside.getByRole("button", { name: "Pause", exact: true }).click();
  const still = await times();
  await beside.getByRole("button", { name: "Side 2 half a second later" }).click();
  await until("one side can be lined up against the other", async () => {
    const now = await times();
    return Math.abs(now[1] - still[1] - 500) < 150 && Math.abs(now[0] - still[0]) < 50;
  }, 5);
  await page.screenshot({ path: join(shots, "compare.png") });
  await page.keyboard.press("Escape");
  check("Escape closes the comparison and leaves the match open", (await beside.count()) === 0 && (await page.locator('ol[aria-label="Rallies"]').count()) === 1);
  await page.getByRole("button", { name: "Let go of the held moment" }).click();
  await page.getByRole("button", { name: "← Matches" }).click();
}

async function seasons(page, name, id) {
  const people = () => invoke(page, "people", { id });
  const playing = (await people()).people.filter((p) => p.player && !p.name);
  const side = (n) => playing.filter((p) => p.team === n).sort((a, b) => b.seconds - a.seconds);
  const [ana, bo] = side(1);
  const [cy] = side(2);

  // Naming: two teams and three players.
  await openMatch(page, name);
  await page.getByRole("button", { name: "Teams & names" }).click();
  const sheet = page.getByRole("dialog", { name: "Teams and players" });
  await sheet.getByLabel("Name of team 1").fill("Hawks");
  await sheet.getByLabel("Name of team 2").fill("Owls");
  await sheet.locator('input[type="date"]').fill("2026-01-31");
  await sheet.getByLabel("Season").fill("2026");
  for (const [who, called] of [[ana, "Ana"], [bo, "Bo"], [cy, "Cy"]]) await sheet.getByLabel(`Name of person ${who.id}`, { exact: true }).fill(called);
  await sleep(1500);
  await page.screenshot({ path: join(shots, "naming.png") });
  const began = Date.now();
  await sheet.getByRole("button", { name: "Save" }).click();
  await until("saving the names closes the screen", async () => (await sheet.count()) === 0, 90);
  console.log(`     three players and two teams named in ${Date.now() - began} ms`);
  const teams = await invoke(page, "teams");
  const hawks = teams.find((t) => t.name === "Hawks");
  check("the teams are made", !!hawks && teams.some((t) => t.name === "Owls"));
  const roster = async () => (await invoke(page, "roster", { team: hawks.id })).map((p) => p.name).sort();
  check("the named players join the roster", (await roster()).join() === "Ana,Bo", (await roster()).join());
  await until("the score uses the team's name", async () => /Hawks/.test(await page.getByTestId("score").innerText().catch(() => "")), 10);

  // Keeping a moment, with a comment and a line drawn on it.
  const game = (await invoke(page, "game", { id, have: 0 })).game;
  const rally = game.rallies.filter((r) => !r.void)[1];
  await seek(page, rally.from_ms / 1000 + 1);
  await sleep(300);
  await page.keyboard.press("k");
  const kept = page.locator('aside[aria-label="Kept moments"]');
  await kept.locator("li").first().waitFor();
  await kept.getByLabel("Comment").fill("Late block");
  await kept.getByLabel("Playlist name").fill("Blocking");
  await kept.getByRole("button", { name: "Draw" }).click();
  await sleep(500);
  const box = await page.locator("canvas").first().boundingBox();
  await page.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.4);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.6, { steps: 8 });
  await page.mouse.up();
  const marks = () => invoke(page, "marks", { video: id });
  await until("the comment, playlist and drawing are saved", async () => {
    const [m] = await marks();
    return m && m.comment === "Late block" && m.playlist === "Blocking" && m.drawing.length > 20 && m.star;
  }, 10);
  const yellow = () =>
    page.evaluate(() => {
      const c = document.querySelector("canvas");
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i + 3] > 200 && d[i] > 230 && d[i + 1] > 190 && d[i + 1] < 240 && d[i + 2] < 110) n++;
      return n;
    });
  await until("the drawing shows on the video", async () => (await yellow()) > 100, 5);
  await page.screenshot({ path: join(shots, "kept.png") });
  await kept.getByRole("button", { name: "Draw" }).click();

  // Saving moments as video, wide and tall.
  const [m] = await marks();
  const clips = [{ video: id, from_ms: m.from_ms, to_ms: Math.min(m.to_ms, m.from_ms + 6000) }, { video: id, from_ms: rally.from_ms + 8000, to_ms: rally.from_ms + 10000 }];
  const seconds = (clips[0].to_ms - clips[0].from_ms) / 1000 + 2;
  const probe = (file) => JSON.parse(execFileSync("ffprobe", ["-v", "error", "-show_entries", "stream=codec_type,width,height:format=duration", "-of", "json", file]).toString());
  const still = (file, at, png) => execFileSync("ffmpeg", ["-v", "error", "-y", "-ss", String(at), "-i", file, "-frames:v", "1", join(shots, png)]);
  await invoke(page, "save_team", { team: { ...hawks, under18: true } });
  for (const [vertical, label] of [[false, "wide"], [true, "tall"]]) {
    const file = join(shots, `highlights-${label}.mp4`);
    const from = Date.now();
    const blurred = await invoke(page, "highlights", { clips, file, vertical, overlays: true });
    check(`the ${label} video of an under-18 team says faces were blurred`, blurred === true);
    const got = probe(file);
    const picture = got.streams.find((s) => s.codec_type === "video");
    check(
      `the ${label} video is written, with sound`,
      Math.abs(Number(got.format.duration) - seconds) < 0.5 && got.streams.some((s) => s.codec_type === "audio") && (vertical ? picture.width < picture.height : picture.width > picture.height),
      `${picture.width}×${picture.height}, ${Number(got.format.duration).toFixed(1)} of ${seconds.toFixed(1)} s, ${((Date.now() - from) / 1000).toFixed(0)} s to make`,
    );
    still(file, 4, `highlights-${label}.png`);
  }
  await page.getByRole("button", { name: "← Matches" }).click();

  // The team's own screen.
  await page.getByRole("button", { name: "Teams", exact: true }).click();
  await page.getByRole("main").getByRole("button", { name: /^Hawks\b/ }).click();
  await page.getByRole("region", { name: "What to work on" }).waitFor({ timeout: 30000 });
  check("it says where the points went", await page.getByRole("region", { name: "Where the points went" }).isVisible());
  check("there are recommendations and a rotation", await page.getByRole("region", { name: "Ideal rotation" }).isVisible());
  await page.screenshot({ path: join(shots, "team-recommendations.png") });
  await page.getByRole("tab", { name: "Report" }).click();
  await page.getByRole("heading", { name: "Report · Hawks" }).waitFor({ timeout: 30000 });
  check("the team's report counts its match", (await page.locator('section[aria-label="Matches counted"] tbody tr').count()) === 1);
  await page.screenshot({ path: join(shots, "team-report.png") });
  await page.getByRole("tab", { name: "Trends" }).click();
  await page.getByLabel("Who").selectOption({ label: "Ana" });
  await page.getByLabel("Measure").selectOption({ label: "Points added" });
  await page.screenshot({ path: join(shots, "team-trends.png") });
  await page.getByRole("tab", { name: "Compare" }).click();
  await page.screenshot({ path: join(shots, "team-compare.png") });
  await page.getByRole("tab", { name: "Game plan" }).click();
  check("there is a game plan", await page.getByRole("heading", { name: "Game plan against Hawks" }).isVisible());
  await page.screenshot({ path: join(shots, "scout.png") });
  await page.getByRole("tab", { name: "Roster" }).click();
  await page.getByLabel("Pasted roster").fill("name,number,position,height\nZed,9,setter,1.81");
  await page.getByRole("button", { name: "Add these" }).click();
  await until("a pasted roster is read", async () => (await roster()).join() === "Ana,Bo,Zed", 10);
  await page.screenshot({ path: join(shots, "team-roster.png") });

  // A backup puts things back as they were.
  const backup = await invoke(page, "backup", { to: join(work, "backups") });
  await invoke(page, "save_team", { team: { ...hawks, name: "Kites", under18: false } });
  await invoke(page, "restore", { from: backup });
  check("restoring a backup brings the library back", (await invoke(page, "teams")).some((t) => t.name === "Hawks"));

  // Deleting a player takes their name out of the video too.
  await page.locator('tr[data-player="Ana"]').getByRole("button", { name: "Delete" }).click();
  await page.getByRole("button", { name: "Yes, delete" }).click();
  await until("a deleted player leaves the roster", async () => (await roster()).join() === "Bo,Zed", 60);
  check("and their name leaves the video", !(await people()).people.some((p) => p.name === "Ana"));
  await page.getByRole("button", { name: "← Matches" }).click();

  // The players' list and one player's page.
  await page.getByRole("button", { name: "Players", exact: true }).click();
  await page.getByRole("button", { name: "Bo, Hawks" }).waitFor({ timeout: 30000 });
  await page.screenshot({ path: join(shots, "players.png") });
  await page.getByRole("button", { name: "Bo, Hawks" }).click();
  await page.getByRole("heading", { name: "Bo", exact: true }).waitFor({ timeout: 30000 });
  check("a player has their own page", await page.getByRole("heading", { name: "Skills, out of 100" }).isVisible());
  await page.screenshot({ path: join(shots, "player.png") });
  for (const name of ["Attack", "Receive", "Set", "Serve", "Defence", "Matches"]) {
    await page.getByRole("tab", { name, exact: true }).click();
    await page.screenshot({ path: join(shots, `player-${name.toLowerCase()}.png`) });
  }
  await page.getByRole("button", { name: "← Players" }).click();
  await page.getByRole("button", { name: "Matches", exact: true }).click();
}

async function people(page, name, id) {
  const court = JSON.parse(readFileSync(argument("--court")))[argument("--court-id") ?? "g4"];
  const read = () => invoke(page, "people", { id });
  await openMatch(page, name);
  await until("court search starts without opening the editor", async () => {
    const state = await read();
    return state.finding || state.automatic;
  }, 10);
  await page.getByTitle("Check or override court detection").click();
  const screen = page.frameLocator('iframe[title="Court screen"]');
  await screen.locator("#plan circle").first().waitFor({ timeout: 20000 });
  await until("the court screen shows a picture", async () => (await screen.locator("#view").evaluate((c) => c.width)) > 1000, 20);
  await until("the automatic court appears", async () => /placed by automatic search|Automatic court in use/.test(await screen.locator("#state").innerText()), 90);
  const proposed = (await invoke(page, "court_get", { id })).videos[0];
  check("the automatic fit is used only when supported", proposed.entry.confirmed === proposed.guesses[0]?.usable);
  await screen.locator("#half").selectOption("far");
  check("only the editable half has corner controls", await screen.locator('#plan [data-id="near_left"]').count() === 0 &&
    await screen.locator('#plan [data-id="far_left"]').count() === 1);
  await screen.locator("#half").selectOption("near");
  {
    const near = ["far_left", "far_right", "near_left", "near_right", "net_left", "net_right"].filter((p) => proposed.entry.points[p]);
    const off = near.map((p) => Math.hypot((proposed.entry.points[p][0] - court.points[p][0]) * proposed.width, (proposed.entry.points[p][1] - court.points[p][1]) * proposed.height));
    console.log(`     found by itself: ${near.length} corner and net points ${off.map((v) => v.toFixed(0)).join(", ")} px from the hand-marked ones`);
  }
  await page.screenshot({ path: join(shots, "court-found.png") });
  await screen.locator("#clear").click();
  await until("clearing asks for the first point", async () => (await screen.locator("#ask").innerText()).startsWith("Point 1"), 10);
  if (proposed.entry.confirmed) {
    check("clearing the preview preserves the active court", (await invoke(page, "court_get", { id })).videos[0].entry.confirmed);
  }
  // Click only what the screen asks for, where the fixture says it is.
  const five = ["near_left", "near_right", "mid_left", "mid_right", "net_left"];
  const names = { near_left: "near end line, left corner", near_right: "near end line, right corner",
    mid_left: "centre line, left end", mid_right: "centre line, right end", net_left: "net top tape, at left sideline" };
  const view = screen.locator("#view");
  for (const [n, point] of five.entries()) {
    await until(`the court screen asks for point ${n + 1} of 5`, async () => (await screen.locator("#ask").innerText()) === `Point ${n + 1} of 5: click the ${names[point]}`, 10);
    const margin = Number(await screen.locator("#margin").inputValue());
    const box = await view.evaluate((c) => ({ w: c.clientWidth, h: c.clientHeight }));
    const [x, y] = court.points[point].map((v) => (v + margin) / (1 + 2 * margin));
    await view.click({ position: { x: x * box.w, y: y * box.h } });
  }
  const last = Date.now();
  await until("five clicks give a court that can be confirmed", async () => screen.locator("#confirm").isEnabled(), 30);
  console.log(`     the court was ready ${Date.now() - last} ms after the fifth click`);
  await page.screenshot({ path: join(shots, "court.png") });
  const began = Date.now();
  await screen.locator("#confirm").click();
  await until("the manual override replaces the automatic court", async () => (await read()).court && !(await read()).automatic, 20);
  const marked = (await invoke(page, "court_get", { id })).videos[0];
  check("only the five manual points are saved", Object.keys(marked.entry.points).length === 5);
  // The points that were not clicked, against where they were marked by hand.
  const { width, height } = marked;
  const off = Object.entries(court.points)
    .filter(([point]) => !five.includes(point) && !/^(ant|netb)/.test(point))
    .map(([point, at]) => Math.hypot((marked.result.predicted[point][0] - at[0]) * width, (marked.result.predicted[point][1] - at[1]) * height));
  check("the points that were not clicked are predicted close to where they are", off.length >= 5 && Math.max(...off) < 25,
    `${off.length} points, worst ${Math.max(...off).toFixed(0)} px`);
  await page.getByRole("button", { name: "Done" }).click();
  const points = Object.fromEntries(five.map((point) => [point, court.points[point]]));
  await until("people are told apart after the court is confirmed", async () => (await read()).people.length > 0, 180);
  console.log(`     people told apart ${((Date.now() - began) / 1000).toFixed(0)} s after confirming the court`);
  const first = await read();
  const playing = first.people.filter((p) => p.player);
  if (process.argv.includes("--only-people")) {
    // For finding out whether working everyone out again gives the same people.
    for (let n = 0; n < 2; n++) {
      await invoke(page, "court_save", { id, input: { points, net_height: court.net_height, confirmed: true } });
      await sleep(500);
      await until("working out again finishes", async () => !(await read()).working, 180);
      console.log(`     again ${n + 1}: ${(await read()).people.length} people, first time ${first.people.length}`);
    }
    app.kill();
    process.exit(0);
  }
  console.log(`     ${playing.length} playing, ${first.people.length - playing.length} others; teams of ${[1, 2].map((n) => playing.filter((p) => p.team === n).length).join(" and ")}`);
  // Once rallies are found the panel opens on them; before that it opens on people.
  const tab = page.getByRole("button", { name: "People", exact: true });
  if ((await tab.getAttribute("aria-pressed")) !== "true") await tab.click();
  await page.locator('aside[aria-label="People in this match"] li').first().waitFor();
  await seek(page, 60);
  await page.waitForFunction(() => [...document.querySelectorAll("aside canvas")].slice(0, 6).every((c) => c.dataset.drawn), null, { timeout: 60000 }).catch(() => {});
  const drawn = await page.evaluate(() => [...document.querySelectorAll("aside canvas")].filter((c) => c.dataset.drawn).length);
  check("the people panel shows pictures of each person", drawn >= 6, `${drawn} drawn`);
  await page.screenshot({ path: join(shots, "people.png") });

  const card = (n) => page.locator(`aside li[data-person="${n}"] input`);
  const [a, b] = playing.filter((p) => p.team === 1);
  await card(a.id).fill("Alex");
  await card(a.id).press("Enter");
  await until("a name is saved", async () => (await read()).people.find((p) => p.id === a.id)?.name === "Alex", 30);
  await card(b.id).fill("alex");
  await card(b.id).press("Enter");
  await until("the same name joins two cards", async () => (await read()).people.length === first.people.length - 1, 30);
  const joined = (await read()).people.find((p) => p.name === "Alex");
  check("joined cards add their time together", Math.abs(joined.seconds - a.seconds - b.seconds) < 2, `${joined.seconds.toFixed(0)} s`);
  await invoke(page, "court_save", { id, input: { points, net_height: court.net_height, confirmed: true } });
  await sleep(500);
  await until("working out again finishes", async () => !(await read()).working, 180);
  const again = (await read()).people.filter((p) => p.name === "Alex");
  check("the name and the join survive working everyone out again", again.length === 1 && Math.abs(again[0].seconds - joined.seconds) < 30,
    again.map((p) => `${p.seconds.toFixed(0)} s`).join(", "));
  // Working everyone out again doesn't always give the same number of people (19, 19, 20 and 18 were
  // seen on the same video and court), so only this is checked: the join is gone and no name is left.
  const joinedNow = (await read()).people.length;
  await invoke(page, "say_about", { id, person: again[0].id, name: "", playing: null });
  const undone = await read();
  check("clearing the name takes the join back", undone.people.length > joinedNow && !undone.people.some((p) => p.name),
    `${undone.people.length} people after, ${joinedNow} before, ${first.people.length} at first`);
  await page.keyboard.press("Escape");
}

try {
  const steady = generate("steady.mp4", "");
  const uneven = generate("uneven.mp4", ",select='not(eq(mod(n\\,7)\\,3))'");

  const launches = [];
  for (let i = 0; i < 3; i++) {
    const s = await start();
    launches.push(s.ms);
    if (i < 2) await stop(s.browser);
    else app.session = s;
  }
  check("the app is ready within 2 s of starting", launches.every((ms) => ms && ms < 2000), `${launches.join(", ")} ms`);
  const { browser, page } = app.session;
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));

  await page.screenshot({ path: join(shots, "empty.png") });
  const added = await invoke(page, "add_videos", { paths: [steady, uneven, join(work, "nothing.mp4")] });
  check("a file that isn't there is refused with a reason", added.filter((a) => a.error).length === 1);
  for (const name of ["steady.mp4", "uneven.mp4"]) {
    await until(`${name} is analysed`, async () => ["done", "failed"].includes((await entry(page, name)).job.state), 120);
    const e = await entry(page, name);
    check(`${name} is analysed`, e.job.state === "done", e.job.message ?? "");
  }
  await previewResults(page);
  await frameSync(page, "steady.mp4", "steady frame rate");
  await frameSync(page, "uneven.mp4", "uneven frame rate");

  // Pause, resume, cancel and remove, on a video long enough to catch part way.
  const long = generate("long.mp4", "", 60);
  const job = async () => (await entry(page, "long.mp4")).job;
  const row = page.locator("li", { hasText: "long.mp4" });
  await invoke(page, "add_videos", { paths: [long] });
  await until("the long video starts", async () => (await job()).done_ms > 0, 60);
  await row.getByRole("button", { name: "Pause" }).click();
  await until("it pauses", async () => (await job()).state === "paused", 30);
  const paused = (await job()).done_ms;
  await sleep(3000);
  check("Pause stops the job part way and keeps what was done",
    paused > 0 && paused < 59000 && (await job()).done_ms === paused, `at ${(paused / 1000).toFixed(0)} s of 60`);
  await row.getByRole("button", { name: "Resume" }).click();
  await until("it finishes after resuming", async () => (await job()).state === "done", 90);
  const id = (await entry(page, "long.mp4")).video.id;
  const parts = await invoke(page, "segments", { id });
  check("Resume finishes it with every picture once",
    parts.reduce((n, s) => n + s.frames, 0) === 3600 && parts.every((s, i) => i === 0 || s.first_ms > parts[i - 1].last_ms));
  const askRemove = async () => {
    await row.getByRole("button", { name: "Match details" }).click();
    await row.getByRole("button", { name: "Remove", exact: true }).click();
  };
  const remove = async () => {
    await askRemove();
    await row.getByRole("button", { name: "Yes, remove" }).click();
  };
  await askRemove();
  await sleep(1000);
  await row.getByRole("button", { name: "Keep" }).click();
  await sleep(1000);
  check("Remove asks first, and Keep keeps the video", !!(await entry(page, "long.mp4")));
  await remove();
  await until("it is removed", async () => !(await entry(page, "long.mp4")), 10);
  check("Remove forgets the video and leaves the file", !(await entry(page, "long.mp4")) && existsSync(long));
  await invoke(page, "add_videos", { paths: [long] });
  await until("it starts again", async () => (await job()).state === "running", 30);
  await row.getByRole("button", { name: "Cancel" }).click();
  await until("it is cancelled", async () => (await job()).state === "cancelled", 30);
  check("Cancel stops the job", (await job()).state === "cancelled");
  await remove();
  await until("it is removed again", async () => !(await entry(page, "long.mp4")), 10);

  if (real) {
    const name = real.split(/[\\/]/).pop();
    await invoke(page, "add_videos", { paths: [real] });
    await until("analysis of the real match starts", async () => (await entry(page, name)).job.done_ms > 0, 90);
    const firstSegment = (await entry(page, name)).job.busy_ms;
    console.log(`     first part ready after ${(firstSegment / 1000).toFixed(1)} s of work`);
    await openMatch(page, name);
    const measure = async (label) => {
      const taken = [];
      const analysed = (await entry(page, name)).job.done_ms / 1000;
      for (let i = 0; i < 160; i++) {
        // Spread over what is analysed, in an order that jumps about.
        taken.push(await seek(page, ((i * 17) % 40) * (analysed / 41) + 0.3));
      }
      const sorted = taken.map((t) => t ?? 3000).sort((a, b) => a - b);
      const [median, p95] = [sorted[20], sorted[37]];
      console.log(`     ${label}: seek median ${median.toFixed(0)} ms, 95th percentile ${p95.toFixed(0)} ms, worst ${sorted[39].toFixed(0)} ms`);
      return p95;
    };
    // The original is played until the playback copy exists.
    await measure("original file, while analysing");
    await until("the playback copy is ready", async () => (await invoke(page, "playback", { id: (await entry(page, name)).video.id })).is_copy, 600);
    await sleep(2500);
    await page.waitForFunction(() => document.querySelector("video")?.readyState >= 2);
    const running = (await entry(page, name)).job.state === "running";
    const busy = await measure(running ? "playback copy, while analysing" : "playback copy, analysis finished");
    check("seeking takes under 200 ms (95th percentile)", busy < 200, `${busy.toFixed(0)} ms`);

    // Drag the position slider across the analysed part and count new pictures.
    const slider = await page.locator('[role="slider"]').locator("xpath=..").boundingBox();
    const end = slider.x + slider.width * ((await entry(page, name)).job.done_ms / 1000 / (await entry(page, name)).video.duration_s);
    await page.evaluate(() => {
      const v = document.querySelector("video");
      window.__pictures = 0;
      const count = () => { window.__pictures++; v.requestVideoFrameCallback(count); };
      v.requestVideoFrameCallback(count);
    });
    await page.mouse.move(slider.x + 2, slider.y + slider.height / 2);
    await page.mouse.down();
    const began = Date.now();
    for (let i = 1; i <= 180; i++) {
      await page.mouse.move(slider.x + ((end - slider.x) * i) / 180, slider.y + slider.height / 2);
      await sleep(16);
    }
    const seconds = (Date.now() - began) / 1000;
    await page.mouse.up();
    const rate = (await page.evaluate(() => window.__pictures)) / seconds;
    check("dragging the slider shows at least 10 new pictures a second", rate >= 10, `${rate.toFixed(0)} a second`);

    const click = await page.evaluate(() => new Promise((done) => {
      const s = document.querySelector('[role="switch"]');
      const began = performance.now();
      s.click();
      requestAnimationFrame(() => requestAnimationFrame(() => done(performance.now() - began)));
    }));
    check("a click is answered within 100 ms", click < 100, `${click.toFixed(0)} ms`);
    await page.locator('[role="switch"]').first().click();

    await page.getByRole("button", { name: "Play" }).click();
    await sleep(3000);
    await page.screenshot({ path: join(shots, "match-playing.png") });
    await page.getByRole("button", { name: "Pause" }).click();

    if ((await entry(page, name)).job.state === "running") {
      const pid = Number([...output.join("").matchAll(/analyser started, process (\d+)/g)].at(-1)[1]);
      const had = (await entry(page, name)).job.done_ms;
      process.kill(pid);
      await until("the app starts the analyser again after it is killed", async () => {
        const now = [...output.join("").matchAll(/analyser started, process (\d+)/g)].at(-1)[1];
        return Number(now) !== pid;
      }, 20);
      await until("it carries on", async () => (await entry(page, name)).job.done_ms > had, 60);
      check("killing the analyser loses nothing and the job carries on", (await entry(page, name)).job.done_ms > had);
    }
    await until("the real match is analysed", async () => (await entry(page, name)).job.state === "done", 900);
    const e = await entry(page, name);
    console.log(`     ${name}: ${e.video.duration_s.toFixed(0)} s of video in ${(e.job.busy_ms / 1000).toFixed(0)} s of analysis`);
    await page.screenshot({ path: join(shots, "after-analysis.png") });
    await page.getByRole("button", { name: "← Matches" }).click({ timeout: 10000 }).catch(async (e) => {
      console.log(`     no "← Matches" button: ${(await page.locator("body").innerText()).slice(0, 400)}`);
      throw e;
    });
    if (argument("--court")) {
      await people(page, name, e.video.id);
      await rallies(page, name, e.video.id);
      await report(page, name, e.video.id);
      await versionSteps(page, name, e.video.id);
      await playback(page, name, e.video.id);
      await seasons(page, name, e.video.id);
    }
  }

  // Layouts: a narrow window, a laptop and an ultrawide screen, light and dark.
  for (const [width, height] of [[768, 700], [1366, 768], [2560, 1080]]) {
    for (const colorScheme of ["dark", "light"]) {
      await page.emulateMedia({ colorScheme });
      await page.setViewportSize({ width, height });
      await sleep(300);
      await page.screenshot({ path: join(shots, `library-${width}-${colorScheme}.png`) });
      await openMatch(page, real ? real.split(/[\\/]/).pop() : "steady.mp4");
      await seek(page, 3);
      await sleep(400);
      await page.screenshot({ path: join(shots, `match-${width}-${colorScheme}.png`) });
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
      check(`${width} px ${colorScheme}: nothing is cut off sideways`, !overflow);
      await page.getByRole("button", { name: "← Matches" }).click();
      for (const place of ["Players", "Teams", "Settings"]) {
        await page.getByRole("button", { name: place, exact: true }).click();
        await sleep(300);
        await page.screenshot({ path: join(shots, `${place.toLowerCase()}-${width}-${colorScheme}.png`) });
      }
      await page.getByRole("button", { name: "Matches", exact: true }).click();
    }
  }
  check("no script errors", errors.length === 0, errors.slice(0, 3).join(" | "));
  await stop(browser);
} finally {
  app?.kill();
  await sleep(1000);
  if (!process.argv.includes("--keep")) rmSync(work, { recursive: true, force: true, maxRetries: 5 });
  else console.log(`     kept ${work}`);
}
console.log(`screenshots in ${shots}`);
process.exit(failed ? 1 : 0);
