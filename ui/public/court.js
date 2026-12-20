"use strict";
// Inside the app, the page around this one answers. Under `vball label`, a local server does.
const server = (window.parent !== window && window.parent.courtHost) || {
  load: () => fetch("/api/court").then(r => r.json()),
  save: body => fetch("/api/court", { method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body) }).then(r => r.ok ? r.json() : Promise.reject(r.status)),
  picture: id => Promise.resolve(`/court-frame/${id}`),
};
if (window.parent !== window) {
  document.body.classList.add("inside");
  // The theme chosen in the app.
  try {
    const theme = window.parent.document.documentElement.dataset.theme;
    if (theme) document.documentElement.dataset.theme = theme;
  } catch {
    // The system's theme then.
  }
}
const $ = id => document.getElementById(id);
const view = $("view"), g = view.getContext("2d"), zg = $("zoom").getContext("2d");
let finding = false, videos = [], marks = [], video = null, active = null, dragging = null, image = new Image();
// Guide lines help find corners outside the picture. They are aids only and are not saved.
const guides = {};
let guiding = false, pending = null, gripped = null, margin = 0.25, held = "";
const lines = () => guides[video.id] ||= [];

// What is asked for, in order: ONE half of the court (its two end corners and the two ends of
// the centre line) and one net top, which fixes the heights. The rest of the court is predicted.
// Both ends of a half are needed: a 3 m attack line is too short to fix how far away the court is.
// The corners may be outside the picture; the space around it is for that. The later ones stand
// in for any that can't be seen, and are less exact.
const FLOOR = ["near_left", "near_right", "mid_left", "mid_right", "near3_left", "near3_right",
  "far3_left", "far3_right", "far_left", "far_right"];
const NET = ["net_left", "net_right", "netb_left", "netb_right"];
const skipped = new Set();
const half = () => $("half").value;
const allowed = id => half() === "all" || id.startsWith(half()) || id.startsWith("mid_") || id.startsWith("net_");
const corner = id => allowed(id) && (half() === "all" || !id.includes("3_") || id === active);
let original, beforeDrag, revision = 0;

// The opposite end is a projection, never a constraint on the edited half.
// Borrow missing corners from the old camera only when switching sides on an
// already solved court. Later edits keep the actual clicks on this side.
function anchors() {
  const points = video.entry.points;
  if (half() === "all") return points;
  const opposite = half() === "near" ? "far" : "near";
  const switching = Object.keys(points).some(id => id.startsWith(opposite));
  const source = switching ? { ...video.result?.predicted, ...points } : points;
  return Object.fromEntries(Object.entries(source).filter(([id]) =>
    allowed(id) && (!switching || !id.includes("3_") || id === active)));
}

// The point to ask for next, or null once there are four on the floor and one on the net.
function wanted() {
  const placed = Object.keys(anchors());
  const floor = placed.filter(id => marks.find(m => m.id === id)?.floor).length;
  const free = id => allowed(id) && !placed.includes(id) && !skipped.has(id);
  if (floor < 4) {
    const order = half() === "far" ? ["far_left", "far_right", "mid_left", "mid_right", "far3_left", "far3_right"] : FLOOR;
    return order.find(free) || null;
  }
  return floor === placed.length ? NET.find(free) || null : null;
}

function ask() {
  const m = !guiding && marks.find(x => x.id === active);
  const count = Math.min(Object.keys(anchors()).length + 1, 5);
  $("skip").hidden = !m || !!video.entry.points[m.id];
  $("ask").textContent = guiding ? ""
    : m && !video.entry.points[m.id] ? `Point ${count} of 5: click the ${m.label.toLowerCase()}`
    : video.result && video.result.lines && !video.result.rejected
      ? video.entry.confirmed ? "Court in use. Drag a dot to override it." : "Check both halves, then select Confirm court."
    : video.result && video.result.rejected ? "That doesn't fit. Drag the dot that is on the wrong spot, or Clear points."
    : "Mark one half of the court: pick a dot on the diagram, then click that spot in the picture.";
}

// Where each landmark sits on the diagram. Net and antenna points are stacked beside the centre line.
const height = m => m.id.startsWith("netb") ? 10.6 : m.id.startsWith("ant") ? 7.4 : 9;
const spot = m => m.floor ? [m.x, 18 - m.y] : [m.x === 0 ? -1.5 : 10.5, height(m)];

function plan() {
  const svg = $("plan");
  const line = (x1, y1, x2, y2) => `<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="#778" stroke-width=".08"/>`;
  let out = line(0,0,9,0) + line(0,18,9,18) + line(0,0,0,18) + line(9,0,9,18) + line(0,6,9,6) + line(0,12,9,12)
    + `<line x1="0" y1="9" x2="9" y2="9" stroke="#ff5fb0" stroke-width=".25"/>`
    + `<text x="4.5" y="19.6">near end</text><text x="4.5" y="-0.7">far end</text>`
    + [-1.5, 10.5].map(x => half() === "all"
      ? `<text x="${x}" y="6.6">antenna</text><text x="${x}" y="11.9">net foot</text>`
      : `<text x="${x}" y="8.2">net</text>`).join("");
  for (const m of marks) {
    if (!allowed(m.id)) continue;
    const [x, y] = spot(m);
    const cls = (video.entry.points[m.id] ? "set " : "") + (active === m.id ? "active" : "");
    out += `<circle cx="${x}" cy="${y}" r=".42" class="${cls}" data-id="${m.id}" tabindex="0"><title>${m.label}</title></circle>`;
  }
  svg.innerHTML = out;
  const m = marks.find(x => x.id === active);
  $("name").textContent = m ? m.label : "No point selected";
}

// Points are kept as fractions of the picture, and may lie outside it (below 0 or above 1).
// `render` draws the scene with picture pixel (u, v) at (ox + u*s, oy + v*s), sizes scaled by `k`.
function render(c, s, ox, oy, k) {
  const W = image.naturalWidth, H = image.naturalHeight, r = video.result || {};
  const X = p => ox + p[0] * W * s, Y = p => oy + p[1] * H * s;
  c.fillStyle = "#000"; c.fillRect(0, 0, c.canvas.width, c.canvas.height);
  c.drawImage(image, ox, oy, W * s, H * s);
  c.strokeStyle = "#555c68"; c.lineWidth = k; c.strokeRect(ox, oy, W * s, H * s);

  c.strokeStyle = "#7CFC9A"; c.lineWidth = 1.5 * k;
  for (const [a, b] of lines()) {
    const dx = X(b) - X(a), dy = Y(b) - Y(a), t = 1e5 / (Math.hypot(dx, dy) || 1);
    c.beginPath(); c.moveTo(X(a) - dx * t, Y(a) - dy * t); c.lineTo(X(a) + dx * t, Y(a) + dy * t); c.stroke();
    for (const p of [a, b]) { c.beginPath(); c.arc(X(p), Y(p), 4 * k, 0, 7); c.stroke(); }
  }
  if (pending) { c.beginPath(); c.arc(X(pending), Y(pending), 4 * k, 0, 7); c.stroke(); }
  c.strokeStyle = "#fff";
  for (const p of crossings()) { c.beginPath(); c.arc(X(p), Y(p), 7 * k, 0, 7); c.stroke(); }

  for (const l of r.lines || []) {
    c.strokeStyle = l.kind === "line" ? "#38e1ff" : "#ff5fb0"; c.lineWidth = 2 * k; c.beginPath();
    let pen = false;
    for (const p of l.points) {
      if (!p || Math.abs(p[0]) > 4 || Math.abs(p[1]) > 4) { pen = false; continue; }
      if (pen) c.lineTo(X(p), Y(p)); else c.moveTo(X(p), Y(p));
      pen = true;
    }
    c.stroke();
  }
  for (const [id, p] of Object.entries(r.predicted || {})) {
    // Antennae and the foot of the net only get in the way here.
    if (!corner(id) || video.entry.points[id] || id.startsWith("ant") || id.startsWith("netb")) continue;
    c.strokeStyle = "#ffd84d"; c.lineWidth = 1.5 * k; c.beginPath(); c.arc(X(p), Y(p), 5 * k, 0, 7); c.stroke();
  }
  for (const [id, p] of Object.entries(video.entry.points)) {
    if (!corner(id)) continue;
    c.fillStyle = id === active ? "#38e1ff" : "#ffd84d"; c.strokeStyle = "#000"; c.lineWidth = 2 * k;
    c.beginPath(); c.arc(X(p), Y(p), 6 * k, 0, 7); c.stroke(); c.fill();
    c.font = `${13 * k}px system-ui`; c.lineWidth = 3 * k;
    if (half() === "all" || id === active) {
      const label = id.replace("_", " ");
      const x = Math.min(X(p) + 8 * k, c.canvas.width - c.measureText(label).width - 4 * k);
      c.strokeText(label, x, Y(p) - 6 * k); c.fillText(label, x, Y(p) - 6 * k);
    }
  }
}

function draw() {
  if (!image.naturalWidth) return;
  if (view.width !== image.naturalWidth) { view.width = image.naturalWidth; view.height = image.naturalHeight; }
  const s = 1 / (1 + 2 * margin), k = view.width / (view.getBoundingClientRect().width || view.width);
  render(g, s, margin * view.width * s, margin * view.height * s, k);
}

// A magnified view around `p`, sharp however much space is around the picture.
function zoomAt(p) {
  const W = image.naturalWidth, H = image.naturalHeight, s = 272 * 16 / W;
  render(zg, s, 136 - p[0] * W * s, 100 - p[1] * H * s, 1);
  zg.strokeStyle = "#fff"; zg.lineWidth = 1; zg.beginPath();
  zg.moveTo(136, 88); zg.lineTo(136, 112); zg.moveTo(124, 100); zg.lineTo(148, 100); zg.stroke();
}

// Where pairs of guide lines meet, worked in picture pixels.
function crossings() {
  const W = image.naturalWidth, H = image.naturalHeight, all = lines(), out = [];
  for (let i = 0; i < all.length; i++) for (let j = i + 1; j < all.length; j++) {
    const [a, b] = all[i].map(p => [p[0] * W, p[1] * H]), [c, d] = all[j].map(p => [p[0] * W, p[1] * H]);
    const den = (b[0] - a[0]) * (d[1] - c[1]) - (b[1] - a[1]) * (d[0] - c[0]);
    if (Math.abs(den) < 1e-6) continue;
    const t = ((c[0] - a[0]) * (d[1] - c[1]) - (c[1] - a[1]) * (d[0] - c[0])) / den;
    const p = [(a[0] + t * (b[0] - a[0])) / W, (a[1] + t * (b[1] - a[1])) / H];
    if (p.every(v => v > -3 && v < 4)) out.push(p);
  }
  return out;
}

// Screen pixels between two points.
function apart(a, b) {
  const r = view.getBoundingClientRect(), f = 1 + 2 * margin;
  return Math.hypot((a[0] - b[0]) * r.width / f, (a[1] - b[1]) * r.height / f);
}
const snap = p => crossings().find(q => apart(p, q) < 12) || p;

function setMargin(m) {
  margin = m; $("margin").value = String(m); draw();
}

// The least space that shows every placed point.
function fitMargin() {
  // Predicted points count too, so that a dot outside the picture can still be taken hold of.
  const shown = Object.entries({ ...video.result?.predicted, ...video.entry.points }).filter(([id]) => corner(id)).map(([,p]) => p);
  const out = Math.max(0, ...shown.filter(p => p.every(v => v > -2 && v < 3)).map(p => Math.max(-p[0], p[0] - 1, -p[1], p[1] - 1)));
  return out === 0 ? 0 : [0.25, 0.5, 1, 2].find(m => m > out + 0.03) || 2;
}

function setGuiding(on) {
  guiding = on; pending = null;
  $("guide").classList.toggle("primary", on); $("guide").setAttribute("aria-pressed", on);
  active = on ? null : wanted();
  redraw();
}

function report() {
  const r = video.result || {}, e = video.entry;
  let out = "";
  if (r.error) out = `<p class="warn">${r.error}</p>`;
  else if (r.rms_px !== undefined) {
    out = `<p>Points fit to <b>${r.rms_px.toFixed(1)} px</b><br>`
      + (r.net_check_px != null ? `Net predicted from floor alone: <b>${r.net_check_px.toFixed(0)} px</b> off<br>` : "")
      + `Camera ${r.camera_m.map(v => v.toFixed(1)).join(", ")} m (across, along, up)<br>`
      + `Focal ${r.focal_px.toFixed(0)} px, lens ${r.k1.toFixed(3)}</p>`;
  }
  for (const w of r.warnings || []) out += `<p class="warn">⚠ ${w}</p>`;
  if (r.rejected) out += `<p class="warn"><b>${r.rejected}</b></p>`;
  $("result").innerHTML = out;
  $("state").textContent = finding ? "Finding the court in the background…"
    : video.search_error && !Object.keys(e.points).length ? video.search_error
    : guiding
    ? `Guide line: click the ${pending ? "second" : "first"} spot (G or Esc to stop)`
    : e.confirmed ? (e.placed_by.startsWith("automatic search") ? "Automatic court in use" : "✓ confirmed")
    : Object.keys(e.points).length ? `not confirmed, points placed by ${e.placed_by}` : "no points yet";
  $("confirm").disabled = r.rms_px === undefined || !!r.rejected || e.confirmed || saving;
  ask();
}

function redraw() { plan(); draw(); report(); }

let saves = 0, saving = false;
async function save(confirmed) {
  const e = video.entry, n = ++saves;
  revision++;
  saving = true;
  e.confirmed = false;
  $("restore").disabled = false;
  report();
  const saved = await server.save({ video: video.id, points: e.points, net_height: e.net_height, confirmed }).catch(() => null);
  // Clicks come quicker than answers, and only the latest answer counts.
  if (n !== saves || e !== video.entry) return;
  saving = false;
  if (!saved) { $("result").innerHTML = '<p class="warn">Not saved.</p>'; return; }
  video.result = saved;
  e.placed_by = "you";
  e.confirmed = confirmed && video.result.rms_px !== undefined && !video.result.rejected;
  if (e.confirmed) { remember(); $("next").hidden = true; }
  redraw();
}

function remember() {
  original = structuredClone({ entry: video.entry, result: video.result });
  $("restore").disabled = true;
}

function preview(data) {
  revision++; saves++; saving = false;
  Object.assign(video, structuredClone({ entry: data.entry, result: data.result }));
  $("height").value = video.entry.net_height;
  skipped.clear(); active = wanted();
  setMargin(fitMargin());
  redraw();
}

// Moves on to the next point after a change, and saves it.
function changed() {
  active = wanted();
  redraw();
  save(false);
}

// The courts the search offered, best first, and which is on the screen.
let guesses = [], guessAt = 0;
const SURE = {
  good: "fits the picture well",
  unsure: "may be right, check it closely",
  poor: "fits the picture badly, probably wrong: try the next guess or mark it by hand",
};

function showGuess() {
  const g = guesses[guessAt];
  preview(g);
  $("restore").disabled = false;
  video.entry.placed_by = `automatic search, guess ${guessAt + 1} of ${guesses.length}: ${SURE[g.sure] || "check it"}. Check it`;
  margin = fitMargin(); $("margin").value = String(margin);
  skipped.clear(); active = wanted();
  $("next").hidden = guesses.length < 2;
  redraw();
}

$("next").addEventListener("click", () => {
  if (guesses.length < 2) return;
  guessAt = (guessAt + 1) % guesses.length;
  showGuess();
});

// Follow the import job or run an explicit preview. A delayed response must
// never undo a drag, a reset, or a switch to another video.
async function find(background = false) {
  if (!server.find || finding) return;
  finding = true;
  const was = video, button = $("find"), version = revision;
  button.disabled = true;
  report();
  try {
    if (background) {
      while (video === was && revision === version && video.finding) {
        await new Promise(resolve => setTimeout(resolve, 850));
        const found = (await server.load()).videos[0];
        if (video !== was || revision !== version || dragging) return;
        if (!found.finding) {
          video.finding = false;
          guesses = found.guesses || [];
          $("next").hidden = guesses.length < 2;
          preview(found); remember();
          if (found.search_error) throw new Error(found.search_error);
        }
      }
    } else {
      const found = await server.find(video.entry.net_height);
      if (video !== was || revision !== version || dragging) return;
      guesses = found.guesses;
      guessAt = 0;
      showGuess();
    }
  } catch (e) {
    if (video === was) video.search_error = String(e);
  } finally {
    finding = false; button.disabled = false;
    report();
    if (video.search_error) $("state").textContent = video.search_error;
  }
}

function choose(id) {
  revision++; saves++; saving = false;
  video = videos.find(v => v.id === id);
  const placed = video.entry.points;
  $("half").value = placed.far_left && !placed.near_left ? "far" : "near";
  guesses = video.guesses || []; guessAt = 0; $("next").hidden = guesses.length < 2;
  remember();
  active = null; pending = null; skipped.clear();
  // The near corners of a half are often outside the picture, so leave room for them.
  margin = Object.keys(video.entry.points).length ? fitMargin() : 0.5; $("margin").value = String(margin);
  $("height").value = video.entry.net_height;
  image = new Image();
  image.onload = () => { active = wanted(); redraw(); };
  if (video.finding) find(true);
  const requested = image;
  server.picture(video.id).then(url => { if (image === requested) image.src = url; });
  plan(); report();
}

// Mouse position as a fraction of the picture.
function point(ev) {
  const r = view.getBoundingClientRect(), f = 1 + 2 * margin;
  return [(ev.clientX - r.left) / r.width * f - margin, (ev.clientY - r.top) / r.height * f - margin];
}
view.addEventListener("mousedown", ev => {
  if (ev.button !== 0) return;
  let p = point(ev);
  if (guiding) {
    gripped = lines().flat().find(q => apart(p, q) < 10) || null;
    if (gripped) return;
    if (!pending) pending = p; else { lines().push([pending, p]); pending = null; }
    redraw(); zoomAt(p);
    return;
  }
  const closest = points => Object.entries(points).filter(([id,q]) => corner(id) && apart(p,q) < 12)
    .sort((a,b) => apart(p,a[1]) - apart(p,b[1]))[0];
  // In a side view the net tape can land within the hit radius of a floor
  // marker. Honour the requested point even when those controls overlap.
  const near = active && !video.entry.points[active] ? null : closest(video.entry.points);
  if (near) active = near[0];
  // With nothing being asked for, a predicted point can be taken hold of and moved.
  const ghost = !active && closest(video.result?.predicted || {});
  if (ghost) active = ghost[0];
  if (!active) return;
  dragging = active;
  beforeDrag = video.entry.points;
  video.entry.points = { ...anchors() };
  held = JSON.stringify(video.entry.points[active]);
  // Picking up a marker must not move it; only a drag or a click elsewhere does.
  if (!near) video.entry.points[active] = snap(p);
  redraw(); zoomAt(video.entry.points[active]);
});
// At most one solve in flight. Previewing never writes a draft or replaces
// the user's calibration. The final mouse-up always requests its own solve.
let solving = false;
async function projectDrag() {
  if (!server.find || solving || Object.keys(video.entry.points).length < 5) return;
  const entry = video.entry, version = revision;
  solving = true;
  try {
    const result = await server.save({ video: video.id, points: entry.points, net_height: entry.net_height, confirmed: false, preview: true });
    if (dragging && video.entry === entry && revision === version && result.lines) {
      video.result = result;
      draw();
    }
  } catch {
    // The final solve reports any problem.
  } finally { solving = false; }
}
addEventListener("mousemove", ev => {
  const p = point(ev);
  if (gripped) { gripped[0] = p[0]; gripped[1] = p[1]; draw(); }
  if (dragging) { video.entry.points[dragging] = snap(p); draw(); projectDrag(); }
  if (image.naturalWidth && (ev.target === view || dragging || gripped)) zoomAt(dragging ? video.entry.points[dragging] : p);
});
addEventListener("mouseup", () => {
  gripped = null;
  if (!dragging) return;
  const moved = JSON.stringify(video.entry.points[dragging]) !== held;
  dragging = null;
  if (moved) changed();
  else { video.entry.points = beforeDrag; active = wanted(); redraw(); }
});
view.addEventListener("wheel", ev => {
  ev.preventDefault();
  const steps = [0, 0.25, 0.5, 1, 2], i = steps.indexOf(margin) + Math.sign(ev.deltaY);
  setMargin(steps[Math.max(0, Math.min(steps.length - 1, i))]);
}, { passive: false });
addEventListener("resize", draw);
$("margin").addEventListener("change", ev => setMargin(Number(ev.target.value)));
$("guide").addEventListener("click", () => setGuiding(!guiding));
$("unguide").addEventListener("click", () => { guides[video.id] = []; pending = null; redraw(); });
$("plan").addEventListener("click", ev => { if (ev.target.dataset.id) pick(ev.target.dataset.id); });
$("plan").addEventListener("keydown", ev => { if (ev.key === "Enter" && ev.target.dataset.id) pick(ev.target.dataset.id); });
function pick(id) { setGuiding(false); active = id; redraw(); }
addEventListener("keydown", ev => {
  if (ev.target.tagName !== "INPUT" && ev.target.tagName !== "SELECT") {
    if (ev.key === "g" || ev.key === "G") setGuiding(!guiding);
    if (ev.key === "Escape" && guiding) setGuiding(false);
  }
  if ((ev.key === "Delete" || ev.key === "Backspace") && active && ev.target.tagName !== "INPUT") {
    video.entry.points = anchors(); delete video.entry.points[active]; changed();
  }
});
$("video").addEventListener("change", ev => choose(ev.target.value));
$("height").addEventListener("change", ev => { video.entry.net_height = Number(ev.target.value); save(false); });
$("skip").addEventListener("click", () => { skipped.add(active); active = wanted(); redraw(); });
$("confirm").addEventListener("click", () => save(true));
$("find").hidden = !server.find;
$("find").addEventListener("click", () => { video.search_error = ""; find(); });
$("half").addEventListener("change", () => {
  skipped.clear(); active = wanted();
  if (video.result?.lines) setMargin(fitMargin());
  redraw();
});
$("restore").addEventListener("click", () => {
  preview(original);
  if (original.entry.confirmed) $("restore").disabled = true;
  else save(false);
});
$("clear").addEventListener("click", () => {
  video.entry.points = {}; video.result = {}; skipped.clear();
  setMargin(Math.max(margin, 0.25)); changed();
});

server.load().then(data => {
  videos = data.videos; marks = data.landmarks;
  $("video").innerHTML = videos.map(v => `<option value="${v.id}">${v.id} · hall ${v.hall} · ${v.view}</option>`).join("");
  const wanted = new URLSearchParams(location.search).get("video");
  const first = videos.some(v => v.id === wanted) ? wanted : videos[0].id;
  $("video").value = first;
  choose(first);
});
