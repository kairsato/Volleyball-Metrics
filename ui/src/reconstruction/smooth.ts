// Movement as smooth as a body's, over the whole of a rally.
//
// The readings are already free of frame-to-frame noise, but they still
// wobble a few times a second: a head that shakes a few degrees as it turns,
// a body that shudders a few centimetres as it runs, hands that waver. Bodies
// don't do that. Each point is fitted here with a curve that stays close to
// its readings and changes its acceleration as little as it can (a Whittaker
// smoother on third differences), which takes out the wobble, and keeps a
// jump's arc through the air exactly as it was, since a falling body's
// acceleration doesn't change. A reading far off the curve on its own counts
// for less, so a moment's misreading is dropped instead of spread round.
//
// Each part is smoothed as much as it can be: the head most, as it turns
// slowest; the hands least, as they move fastest. The feet are smoothed where
// they are on the floor, not about the hips, so that a planted foot stays put
// however much more the body is smoothed.
import type { Body } from "../bindings/Body";
import { J, sole } from "./motion";

/** The fastest movement of each part kept as it was, in cycles a second. */
const HEAD = 2.5, TRUNK = 4, PLACE = 3, ELBOW = 5, HAND = 5.5, GRIP = 3, KNEE = 4.5, FOOT = 5, LIFT = 6, HEIGHT = 3.5;
/** Readings further apart than this, in milliseconds, are smoothed apart. */
const APART = 100;

const made = new WeakMap<Body, Body>();

/** `body` with its movement smoothed. Kept for as long as `body` is. */
export function smoothed(body: Body): Body {
  let done = made.get(body);
  if (!done) made.set(body, done = smooth(body));
  return done;
}

const LEGS = [J.lKnee, J.rKnee, J.lAnkle, J.rAnkle, J.lToe, J.rToe, J.lHeel, J.rHeel];
const HAND_POINTS = [[J.lWrist, [J.lMiddle, J.lIndex, J.lPinky]], [J.rWrist, [J.rMiddle, J.rIndex, J.rPinky]]] as const;

function smooth(body: Body): Body {
  const frames = body.frames.map(f => ({ ...f, at: [...f.at] as [number, number], joints: f.joints.slice() }));
  let start = 0;
  for (let i = 1; i <= frames.length; i++) {
    if (i < frames.length && frames[i].t_ms - frames[i - 1].t_ms <= APART) continue;
    if (i - start >= 6) run(frames.slice(start, i));
    start = i;
  }
  // Movement read whole is smooth already, and its feet are held to the floor.
  return { ...body, frames: frames.map((f, i) => body.frames[i].turns ? body.frames[i] : f) };
}

type Frame = Body["frames"][number];

/** Smooths a run of readings close together, in place. */
function run(frames: Frame[]) {
  const n = frames.length;
  const rate = 1000 * (n - 1) / Math.max(1, frames[n - 1].t_ms - frames[0].t_ms);
  const trust = frames.map(f => 0.25 + 0.75 * f.sure);
  const get = (i: number, c: number) => frames.map(f => f.joints[i * 3 + c]);
  const neck = [0, 1, 2].map(c => get(J.lShoulder, c).map((v, k) => (v + frames[k].joints[J.rShoulder * 3 + c]) / 2));
  const raw = frames.map(f => f.joints.slice());
  const was = (k: number, i: number, c: number) => raw[k][i * 3 + c];

  // Where they stand, and how high: the feet below are smoothed on the floor
  // against this.
  const place = fit([0, 1].map(c => frames.map(f => f.at[c] * 1000)), PLACE, rate, trust);
  const lift = fit([frames.map(f => f.lift * 1000)], LIFT, rate, trust)[0];

  // The trunk, about the hips.
  for (const i of [J.lShoulder, J.rShoulder, J.lHip, J.rHip, J.lElbow, J.rElbow]) {
    const out = fit([0, 1, 2].map(c => get(i, c)), i === J.lElbow || i === J.rElbow ? ELBOW : TRUNK, rate, trust);
    frames.forEach((f, k) => { for (let c = 0; c < 3; c++) f.joints[i * 3 + c] = out[c][k]; });
  }
  const neckNow = (k: number, c: number) => (frames[k].joints[J.lShoulder * 3 + c] + frames[k].joints[J.rShoulder * 3 + c]) / 2;
  // The head, about the neck, so it turns smoothly without lagging the body.
  for (let i = J.nose; i <= J.rEar; i++) {
    const out = fit([0, 1, 2].map(c => get(i, c).map((v, k) => v - neck[c][k])), HEAD, rate, trust);
    frames.forEach((f, k) => { for (let c = 0; c < 3; c++) f.joints[i * 3 + c] = out[c][k] + neckNow(k, c); });
  }
  // The hands, and the fingers about the wrist, which turn slower than it moves.
  for (const [w, fingers] of HAND_POINTS) {
    const out = fit([0, 1, 2].map(c => get(w, c)), HAND, rate, trust);
    frames.forEach((f, k) => { for (let c = 0; c < 3; c++) f.joints[w * 3 + c] = out[c][k]; });
    for (const i of fingers) {
      const grip = fit([0, 1, 2].map(c => get(i, c).map((v, k) => v - was(k, w, c))), GRIP, rate, trust);
      frames.forEach((f, k) => { for (let c = 0; c < 3; c++) f.joints[i * 3 + c] = grip[c][k] + f.joints[w * 3 + c]; });
    }
  }
  // The legs on the floor: across and along as on the court, up about the hips.
  for (const i of LEGS) {
    const knee = i === J.lKnee || i === J.rKnee;
    const ground = fit([0, 1].map(c => get(i, c).map((v, k) => v + frames[k].at[c] * 1000)), knee ? KNEE : FOOT, rate, trust);
    const up = fit([get(i, 2)], knee ? KNEE : FOOT, rate, trust)[0];
    frames.forEach((f, k) => {
      for (const c of [0, 1]) f.joints[i * 3 + c] = ground[c][k] - place[c][k];
      f.joints[i * 3 + 2] = up[k];
    });
  }
  frames.forEach((f, k) => {
    f.at = [place[0][k] / 1000, place[1][k] / 1000];
    f.lift = Math.max(0, lift[k] / 1000);
    keepLengths(f.joints, raw[k]);
  });
  // How high the hips are is the legs' reading of where the floor is, and a
  // few readings of the legs off by a little can throw the whole body up or
  // down. The height is smoothed on its own, and the legs then bend, or
  // straighten, to reach the floor from it.
  const height = frames.map(f => f.lift * 1000 - sole(f.joints, 1000));
  const steady = fit([height], HEIGHT, rate, trust)[0];
  frames.forEach((f, k) => reach(f, steady[k] - height[k], raw[k]));
}

/** Raises the hips of `f` by `by` millimetres over its feet: the feet go
 *  further down from the hips, as far as the legs reach, and what they don't
 *  reach lifts them off the floor; lowering the hips bends the knees. */
function reach(f: Frame, by: number, was: number[]) {
  const before = f.lift * 1000 - sole(f.joints, 1000);
  // In the air, the height is how high they are.
  const air = Math.min(f.lift * 1000, Math.max(0, -by));
  const rest = by + air;
  f.lift -= air / 1000;
  for (const [h, k, a, t, e] of [[J.lHip, J.lKnee, J.lAnkle, J.lToe, J.lHeel], [J.rHip, J.rKnee, J.rAnkle, J.rToe, J.rHeel]]) {
    const P = (i: number) => [0, 1, 2].map(c => f.joints[i * 3 + c]);
    const hip = P(h);
    const thigh = dist(P(h), P(k)), shin = dist(P(k), P(a));
    const ankle = P(a);
    ankle[2] -= rest;
    // No further than the leg reaches, nor so close that it folds flat.
    const d = dist(hip, ankle), far = 0.995 * (thigh + shin), near = Math.abs(thigh - shin) + 0.25 * Math.min(thigh, shin);
    const to = Math.min(far, Math.max(near, d));
    for (let c = 0; c < 3; c++) ankle[c] = hip[c] + (ankle[c] - hip[c]) * (to / Math.max(d, 1e-6));
    const move = [0, 1, 2].map(c => ankle[c] - f.joints[a * 3 + c]);
    for (const i of [a, t, e]) for (let c = 0; c < 3; c++) f.joints[i * 3 + c] += move[c];
    // The knee where it can be between hip and ankle, nearest where it was.
    const line = ankle.map((v, c) => v - hip[c]), length = Math.hypot(...line);
    const unit = line.map(v => v / length);
    const along = (thigh * thigh - shin * shin + length * length) / (2 * length);
    const round = Math.sqrt(Math.max(0, thigh * thigh - along * along));
    const off = P(k).map((v, c) => v - hip[c]);
    const dot = off.reduce((s, v, c) => s + v * unit[c], 0);
    for (let c = 0; c < 3; c++) off[c] -= dot * unit[c];
    let size = Math.hypot(...off);
    if (size < 1e-3) {
      // A straight leg: bend it the way the knee was read to point.
      const was3 = [0, 1, 2].map(c => was[k * 3 + c] - was[h * 3 + c]);
      const d2 = was3.reduce((s, v, c) => s + v * unit[c], 0);
      for (let c = 0; c < 3; c++) off[c] = was3[c] - d2 * unit[c];
      size = Math.hypot(...off);
      if (size < 1e-3) {
        // Read straight too: forward, the way the hips face.
        const across = P(J.lHip).map((v, c) => v - f.joints[J.rHip * 3 + c]);
        const ahead = [across[1], -across[0], 0];
        const d3 = ahead.reduce((s, v, c) => s + v * unit[c], 0);
        for (let c = 0; c < 3; c++) off[c] = ahead[c] - d3 * unit[c];
        size = Math.hypot(...off);
        if (size < 1e-3) continue;
      }
    }
    for (let c = 0; c < 3; c++) f.joints[k * 3 + c] = hip[c] + unit[c] * along + off[c] / size * round;
  }
  // What the legs didn't reach, the feet leave the floor by.
  const now = f.lift * 1000 - sole(f.joints, 1000);
  f.lift = Math.max(0, f.lift + (before + by - now) / 1000);
}

const dist = (a: number[], b: number[]) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

/** Bones back to their lengths in `was`, from the hips and shoulders out. */
function keepLengths(joints: number[], was: number[]) {
  const chains: [number, number][] = [
    [J.lHip, J.lKnee], [J.lKnee, J.lAnkle], [J.lAnkle, J.lToe], [J.lAnkle, J.lHeel],
    [J.rHip, J.rKnee], [J.rKnee, J.rAnkle], [J.rAnkle, J.rToe], [J.rAnkle, J.rHeel],
    [J.lShoulder, J.lElbow], [J.lElbow, J.lWrist], [J.rShoulder, J.rElbow], [J.rElbow, J.rWrist],
  ];
  const length = (a: number[], i: number, j: number) =>
    Math.hypot(a[j * 3] - a[i * 3], a[j * 3 + 1] - a[i * 3 + 1], a[j * 3 + 2] - a[i * 3 + 2]);
  for (const [i, j] of chains) {
    const want = length(was, i, j), now = length(joints, i, j);
    if (now < 1e-3) continue;
    // Move the end and everything beyond it together.
    const shift = [0, 1, 2].map(c => (joints[j * 3 + c] - joints[i * 3 + c]) * (want / now - 1));
    for (const k of beyond(j)) for (let c = 0; c < 3; c++) joints[k * 3 + c] += shift[c];
  }
}

/** A point and the points that hang from it. */
function beyond(j: number): number[] {
  switch (j) {
    case J.lKnee: return [J.lKnee, J.lAnkle, J.lToe, J.lHeel];
    case J.rKnee: return [J.rKnee, J.rAnkle, J.rToe, J.rHeel];
    case J.lAnkle: return [J.lAnkle, J.lToe, J.lHeel];
    case J.rAnkle: return [J.rAnkle, J.rToe, J.rHeel];
    case J.lElbow: return [J.lElbow, J.lWrist, J.lMiddle, J.lIndex, J.lPinky];
    case J.rElbow: return [J.rElbow, J.rWrist, J.rMiddle, J.rIndex, J.rPinky];
    case J.lWrist: return [J.lWrist, J.lMiddle, J.lIndex, J.lPinky];
    case J.rWrist: return [J.rWrist, J.rMiddle, J.rIndex, J.rPinky];
    default: return [j];
  }
}

/** Fits the series `ys` (one per coordinate of a point, read `rate` times a
 *  second) with the smooth curve that keeps movements up to `cutoff` cycles a
 *  second, readings weighted by `trust`. Readings far from the curve on their
 *  own are trusted less, over a few rounds. */
export function fit(ys: number[][], cutoff: number, rate: number, trust: number[]): number[][] {
  const n = ys[0].length;
  if (n < 6) return ys.map(y => y.slice());
  // Where the smoother passes half of a movement: lambda (2 sin(pi f / rate))^6 = 1.
  const lambda = 1 / (2 * Math.sin(Math.PI * Math.min(cutoff / rate, 0.45))) ** 6;
  let weight = trust.slice();
  let out = solve(ys, weight, lambda);
  for (let round = 0; round < 2; round++) {
    const miss = out[0].map((_, k) => Math.hypot(...ys.map((y, c) => y[k] - out[c][k])));
    const usual = Math.max(median(miss), 1e-3);
    // A reading as far off as usual counts nearly fully; one eight times as
    // far off, about a tenth.
    weight = trust.map((t, k) => t / (1 + (miss[k] / (2.5 * usual)) ** 2));
    out = solve(ys, weight, lambda);
  }
  return out;
}

function median(v: number[]) {
  const s = v.slice().sort((a, b) => a - b);
  return s[s.length >> 1];
}

/** Solves (W + lambda D'D) z = W y for each of `ys`, with D the third
 *  difference: a banded, symmetric, positive system, by Cholesky in its band,
 *  worked out once for all of them. */
function solve(ys: number[][], w: number[], lambda: number): number[][] {
  const n = w.length, B = 3, S = B + 1;
  // The band of A: a[i * S + d] is A(i, i + d).
  const a = new Float64Array(n * S);
  for (let i = 0; i < n; i++) a[i * S] = w[i];
  const D = [-1, 3, -3, 1];
  for (let r = 0; r + 3 < n; r++) {
    for (let p = 0; p < 4; p++) for (let q = p; q < 4; q++) a[(r + p) * S + q - p] += lambda * D[p] * D[q];
  }
  // A = L L', L lower with band B; l[i * S + d] is L(i, i - d).
  const l = new Float64Array(n * S);
  for (let i = 0; i < n; i++) {
    for (let d = B; d >= 1; d--) {
      const j = i - d;
      if (j < 0) continue;
      let s = a[j * S + d];
      for (let k = 1; k + d <= B && j - k >= 0; k++) s -= l[i * S + d + k] * l[j * S + k];
      l[i * S + d] = s / l[j * S];
    }
    let s = a[i * S];
    for (let d = 1; d <= B; d++) s -= l[i * S + d] * l[i * S + d];
    l[i * S] = Math.sqrt(Math.max(s, 1e-12));
  }
  return ys.map(y => {
    const z = new Array<number>(n);
    for (let i = 0; i < n; i++) {
      let s = y[i] * w[i];
      for (let d = 1; d <= B && i - d >= 0; d++) s -= l[i * S + d] * z[i - d];
      z[i] = s / l[i * S];
    }
    for (let i = n - 1; i >= 0; i--) {
      let s = z[i];
      for (let d = 1; d <= B && i + d < n; d++) s -= l[(i + d) * S + d] * z[i + d];
      z[i] = s / l[i * S];
    }
    return z;
  });
}
