// What a body can't do, put right as it is drawn.
//
// The analyser already keeps limbs their length, knees bending one way and
// hands out of a slim core about the spine (see reconstruct/limits.rs). It
// doesn't know how wide the drawn body is, so a hand it allows can still sink
// into the shirt, and it lets a foot turn further on the knee than an ankle
// does. Each correction here grows continuously from nothing as a pose
// nears its limit. A reading that is badly wrong for a moment still needs a
// big correction for that moment, so `steadied` works the corrections out
// for every reading and spreads them over the readings around, and the
// figure then only puts right what little is left as it is drawn.
import { MathUtils, Quaternion, Vector3 as V } from "three";
import type { Body } from "../bindings/Body";
import { J, emptyPose, type Pose } from "./motion";
import { smoothed } from "./smooth";

const { clamp, smoothstep, degToRad } = MathUtils;

/** The drawn body's sizes, in metres: half-width and half-depth of the chest
 *  and the waist, the thighs' radius and the arm's at the elbow, wrist and hand. */
export type Shape = {
  chest: [number, number]; waist: [number, number]; thigh: number;
  elbow: number; wrist: number; hand: number;
};

/** Proportions of an ordinary adult of `height`, for a figure without measurements. */
export function usualShape(height: number): Shape {
  const k = height / 1.8;
  return { chest: [0.15 * k, 0.11 * k], waist: [0.14 * k, 0.1 * k], thigh: 0.075 * k, elbow: 0.042 * k, wrist: 0.032 * k, hand: 0.03 * k };
}

const at = (pose: Pose, i: number, out = new V()) => out.fromArray(pose.joints, i * 3);
const put = (pose: Pose, i: number, v: V) => v.toArray(pose.joints, i * 3);

/** Brings `pose` within what joints allow and outside the drawn body. */
export function withinBody(pose: Pose, shape: Shape) {
  const hips = at(pose, J.lHip).add(at(pose, J.rHip)).multiplyScalar(0.5);
  const shoulders = at(pose, J.lShoulder).add(at(pose, J.rShoulder)).multiplyScalar(0.5);
  const spine = shoulders.clone().sub(hips);
  const trunk = spine.length();
  if (trunk < 0.2) return;
  const up = spine.clone().normalize();
  const across = at(pose, J.lShoulder).sub(at(pose, J.rShoulder));
  const forward = across.clone().cross(up).normalize();
  if (forward.lengthSq() < 0.5) return;
  const left = up.clone().cross(forward).normalize();
  const pelvis = at(pose, J.lHip).sub(at(pose, J.rHip)).cross(up).normalize();
  if (pelvis.lengthSq() < 0.5) pelvis.copy(forward);
  for (const side of [0, 1]) {
    knee(pose, side, pelvis);
    foot(pose, side, forward);
  }
  for (const side of [0, 1]) {
    shoulder(pose, side, up, left, forward);
    arm(pose, side, { hips, up, left, forward, trunk }, shape);
  }
}

/** How far round the upper arm goes, seen from above: from out to the side
 *  (0) it reaches back behind the shoulders to BACK, and forward and across the
 *  chest to ACROSS. Between those, across and behind the back, no shoulder goes. */
const BACK = degToRad(-65), ACROSS = degToRad(145);

/** Turns the arm about the shoulder to within what the shoulder allows. A
 *  reading deep in what it doesn't is taken towards overhead (or down, for an
 *  arm pointing down), where every way round is allowed, so that the arm never
 *  swaps from one side of the body to the other. */
function shoulder(pose: Pose, side: number, up: V, left: V, forward: V) {
  const [s, e] = side ? [J.rShoulder, J.rElbow] : [J.lShoulder, J.lElbow];
  const rest = side ? [J.rWrist, J.rMiddle, J.rIndex, J.rPinky] : [J.lWrist, J.lMiddle, J.lIndex, J.lPinky];
  const top = at(pose, s);
  const dir = at(pose, e).sub(top).normalize();
  const out = side ? -1 : 1;
  const l = dir.dot(left) * out, f = dir.dot(forward), u = dir.dot(up);
  const flat = Math.hypot(l, f);
  if (flat < 1e-3) return;
  const angle = Math.atan2(f, l);
  // Measured from ACROSS on round past behind the back, in (0, 2 pi).
  const past = (angle - ACROSS + 4 * Math.PI) % (2 * Math.PI);
  const width = 2 * Math.PI - (ACROSS - BACK);
  if (past <= 0 || past >= width) return;
  const deep = Math.min(past, width - past) / (width / 2);
  const to = past < width / 2 ? ACROSS : BACK;
  // Deeper in, less of the arm stays out level and more goes up or down.
  const level = flat * (1 - deep);
  const lift = Math.sqrt(Math.max(0, 1 - level * level)) * clamp((u + 0.2) / 0.3, -1, 1);
  const want = left.clone().multiplyScalar(out * level * Math.cos(to))
    .addScaledVector(forward, level * Math.sin(to)).addScaledVector(up, lift);
  if (want.lengthSq() < 1e-6) return;
  const turn = new Quaternion().setFromUnitVectors(dir, want.normalize());
  for (const i of [e, ...rest]) put(pose, i, at(pose, i).sub(top).applyQuaternion(turn).add(top));
}

/** The knee bends forward of the line from hip to ankle, never back, and
 *  points within the thigh's turn in the hip of where the pelvis faces. */
function knee(pose: Pose, side: number, pelvis: V) {
  const [h, k, a] = side ? [J.rHip, J.rKnee, J.rAnkle] : [J.lHip, J.lKnee, J.lAnkle];
  const hip = at(pose, h), ankle = at(pose, a), kn = at(pose, k);
  const line = ankle.clone().sub(hip).normalize();
  const ahead = pelvis.clone().addScaledVector(line, -pelvis.dot(line)).normalize();
  if (ahead.lengthSq() < 0.5) return;
  const back = kn.clone().sub(hip).dot(ahead);
  // Mirror the knee across the plane of the leg: lengths stay, and a knee on
  // the line is left where it is.
  if (back < 0) kn.addScaledVector(ahead, -2 * back);
  // Then turn it about the line from hip to ankle, which keeps both lengths.
  const off = kn.clone().sub(hip);
  off.addScaledVector(line, -off.dot(line));
  if (off.length() > 1e-3) {
    const turn = Math.atan2(ahead.clone().cross(off).dot(line), ahead.dot(off));
    const kept = soften(turn, degToRad(45));
    if (kept !== turn) kn.sub(hip).applyAxisAngle(line, kept - turn).add(hip);
  }
  put(pose, k, kn);
}

/** `angle` (radians, -pi to pi) kept within `limit` either way. Readings that
 *  point nearly the opposite way are ambiguous: they are taken towards straight
 *  ahead, so that the result is continuous all the way round. */
function soften(angle: number, limit: number) {
  const kept = clamp(angle, -limit, limit);
  return kept * (1 - smoothstep(Math.abs(angle), degToRad(120), Math.PI));
}

/** The foot points within a natural turn of where its knee points, and tips
 *  on the ankle only between pointed and pulled up. */
function foot(pose: Pose, side: number, forward: V) {
  const [h, k, a, t, e] = side ? [J.rHip, J.rKnee, J.rAnkle, J.rToe, J.rHeel] : [J.lHip, J.lKnee, J.lAnkle, J.lToe, J.lHeel];
  const hip = at(pose, h), kn = at(pose, k), ankle = at(pose, a);
  const toe = at(pose, t), heel = at(pose, e);
  // Where the knee points, when it is bent enough to say; else the chest.
  const line = ankle.clone().sub(hip).normalize();
  const off = kn.clone().sub(hip);
  off.addScaledVector(line, -off.dot(line)).setZ(0);
  const sure = smoothstep(off.length(), 0.02, 0.07);
  const chest = forward.clone().setZ(0).normalize();
  const towards = chest.clone().lerp(off.normalize(), sure).normalize();
  // Feet turn out a little from the knee: to the left for the left foot.
  const out = degToRad(8) * (side ? -1 : 1);
  const ref = Math.atan2(towards.y, towards.x) + out;
  const allowed = degToRad(MathUtils.lerp(55, 35, sure));
  const length = toe.clone().sub(heel).setZ(0);
  if (length.length() > 0.04) {
    const turn = Math.atan2(length.y, length.x) - ref;
    const wrapped = Math.atan2(Math.sin(turn), Math.cos(turn));
    const kept = soften(wrapped, allowed);
    if (kept !== wrapped) {
      const by = kept - wrapped, c = Math.cos(by), s = Math.sin(by);
      for (const p of [toe, heel]) {
        const x = p.x - ankle.x, y = p.y - ankle.y;
        p.x = ankle.x + c * x - s * y;
        p.y = ankle.y + s * x + c * y;
      }
    }
  }
  // Tip on the ankle: the angle between shin and foot stays within 65 to 150 degrees.
  const shin = kn.clone().sub(ankle), along = toe.clone().sub(heel);
  const tip = shin.angleTo(along);
  const kept = clamp(tip, degToRad(65), degToRad(150));
  if (kept !== tip) {
    const axis = shin.clone().cross(along).normalize();
    if (axis.lengthSq() > 0.5) {
      // Turning about shin x foot opens the angle between them.
      for (const p of [toe, heel]) p.sub(ankle).applyAxisAngle(axis, kept - tip).add(ankle);
    }
  }
  put(pose, t, toe);
  put(pose, e, heel);
}

type Trunk = { hips: V; up: V; left: V; forward: V; trunk: number };

/** Moves `p` out of the drawn trunk, an oval that narrows from chest to waist,
 *  grown by `radius`, and out of both thighs. Returns how far it moved. */
function clear(pose: Pose, p: V, radius: number, body: Trunk, shape: Shape) {
  const start = p.clone();
  const d = p.clone().sub(body.hips);
  const h = d.dot(body.up) / body.trunk;
  // Fade out at the shoulders, where the arm leaves the trunk, and below the
  // hips, where the thighs take over.
  const weight = (1 - smoothstep(h, 0.82, 1.02)) * (1 - smoothstep(-h, 0, 0.15));
  if (weight > 0) {
    const f = clamp(h, 0, 1);
    const half = MathUtils.lerp(shape.waist[0], shape.chest[0], f) + radius;
    const deep = MathUtils.lerp(shape.waist[1], shape.chest[1], f) + radius;
    let x = d.dot(body.left), z = d.dot(body.forward);
    const e = Math.hypot(x / half, z / deep);
    if (e < 1) {
      if (e < 1e-3) { x = half; z = 0; }
      const k = (1 / Math.max(e, 1e-3) - 1) * weight;
      p.addScaledVector(body.left, x * k).addScaledVector(body.forward, z * k);
    }
  }
  for (const [a, b] of [[J.lHip, J.lKnee], [J.rHip, J.rKnee]]) {
    const hip = at(pose, a), kn = at(pose, b);
    const axis = kn.clone().sub(hip), length = axis.length();
    if (length < 0.1) continue;
    axis.divideScalar(length);
    const s = clamp(p.clone().sub(hip).dot(axis), -0.06, length);
    const near = hip.clone().addScaledVector(axis, s);
    const away = p.clone().sub(near), gap = away.length(), room = shape.thigh + radius;
    // The thigh tapers towards the knee.
    const reach = room * (1 - 0.2 * Math.max(0, s) / length);
    if (gap < reach) p.addScaledVector(gap > 1e-4 ? away.divideScalar(gap) : body.left, reach - gap);
  }
  return p.distanceTo(start);
}

/** Elbow, forearm and hand outside the drawn body, with the arm's lengths kept. */
function arm(pose: Pose, side: number, body: Trunk, shape: Shape) {
  const [s, e, w] = side ? [J.rShoulder, J.rElbow, J.rWrist] : [J.lShoulder, J.lElbow, J.lWrist];
  const hand = side ? [J.rMiddle, J.rIndex, J.rPinky] : [J.lMiddle, J.lIndex, J.lPinky];
  const shoulder = at(pose, s), elbow = at(pose, e), wrist = at(pose, w);
  const fingers = hand.map(i => at(pose, i));
  const upper = elbow.distanceTo(shoulder), fore = wrist.distanceTo(elbow);
  const reach = fingers.map(f => f.clone().sub(wrist));
  let moved = 0;
  for (let pass = 0; pass < 3; pass++) {
    let step = clear(pose, elbow, shape.elbow, body, shape);
    // The middle of the forearm can cross the trunk with both ends outside it.
    const middle = elbow.clone().lerp(wrist, 0.5), before = middle.clone();
    step += clear(pose, middle, (shape.elbow + shape.wrist) / 2, body, shape);
    const shift = middle.sub(before);
    elbow.add(shift);
    wrist.add(shift);
    step += clear(pose, wrist, shape.wrist, body, shape);
    const tip = wrist.clone().add(reach[0]), was = tip.clone();
    step += clear(pose, tip, shape.hand, body, shape);
    wrist.add(tip.sub(was));
    // Back to the arm's own lengths, from the shoulder down.
    elbow.sub(shoulder).setLength(upper).add(shoulder);
    wrist.sub(elbow).setLength(fore).add(elbow);
    moved += step;
    if (step < 1e-4) break;
  }
  if (moved < 1e-5) return;
  put(pose, e, elbow);
  put(pose, w, wrist);
  hand.forEach((i, n) => put(pose, i, wrist.clone().add(reach[n])));
}

/** The points `withinBody` may move. */
const MOVED = [J.lKnee, J.rKnee, J.lToe, J.rToe, J.lHeel, J.rHeel, J.lElbow, J.rElbow, J.lWrist, J.rWrist,
  J.lMiddle, J.rMiddle, J.lIndex, J.rIndex, J.lPinky, J.rPinky];
/** How long a correction is spread over either side, in milliseconds. */
const SPREAD = 45;
/** Readings further apart than this are corrected on their own. */
const APART = 150;

const made = new WeakMap<Body, WeakMap<Shape, Body>>();

/** `body` smoothed (see smooth), with every reading brought within `shape`, the corrections eased in
 *  and out over the readings around each, so that a hand that the readings put
 *  through the body for a moment swings round it instead of jumping. Kept for
 *  as long as `body` and `shape` are. */
export function steadied(body: Body, shape: Shape): Body {
  let mine = made.get(body);
  if (!mine) made.set(body, mine = new WeakMap());
  let done = mine.get(shape);
  if (!done) mine.set(shape, done = steady(smoothed(body), shape));
  return done;
}

function steady(body: Body, shape: Shape): Body {
  const frames = body.frames, n = frames.length;
  const pose = emptyPose();
  // What withinBody changes in each reading, in millimetres.
  const change = frames.map(f => {
    for (let i = 0; i < pose.joints.length; i++) pose.joints[i] = f.joints[i] / 1000;
    withinBody(pose, shape);
    return MOVED.map(j => [0, 1, 2].map(c => pose.joints[j * 3 + c] * 1000 - f.joints[j * 3 + c]));
  });
  const size = (v: number[]) => Math.hypot(v[0], v[1], v[2]);
  const near = (i: number, k: number) => k >= 0 && k < n && Math.abs(frames[k].t_ms - frames[i].t_ms) <= APART;
  // Hold each correction a reading either side, so that spreading it doesn't
  // lower it where it is needed, then ease it in and out.
  const held = change.map((c, i) => c.map((_, m) => {
    let best = c[m];
    for (const k of [i - 1, i + 1]) if (near(i, k) && size(change[k][m]) > size(best)) best = change[k][m];
    return best;
  }));
  const eased = held.map((c, i) => c.map((_, m) => {
    const sum = [0, 0, 0];
    let total = 0;
    for (let k = i - 4; k <= i + 4; k++) {
      if (!near(i, k)) continue;
      const dt = (frames[k].t_ms - frames[i].t_ms) / SPREAD, w = Math.exp(-0.5 * dt * dt);
      for (let c3 = 0; c3 < 3; c3++) sum[c3] += w * held[k][m][c3];
      total += w;
    }
    return sum.map(v => v / total);
  }));
  const out = frames.map((f, i) => {
    const joints = f.joints.slice();
    MOVED.forEach((j, m) => { for (let c = 0; c < 3; c++) joints[j * 3 + c] += eased[i][m][c]; });
    keepLengths(joints, f.joints);
    return { ...f, joints };
  });
  return { ...body, frames: out };
}

/** Puts the bones of `joints` (moved from `was`) back to their lengths in
 *  `was`, keeping hips, shoulders and ankles where they are. */
function keepLengths(joints: number[], was: number[]) {
  const P = (a: number[], i: number) => new V(a[i * 3], a[i * 3 + 1], a[i * 3 + 2]);
  const set = (i: number, v: V) => { joints[i * 3] = v.x; joints[i * 3 + 1] = v.y; joints[i * 3 + 2] = v.z; };
  for (const [h, k, a, t, e] of [[J.lHip, J.lKnee, J.lAnkle, J.lToe, J.lHeel], [J.rHip, J.rKnee, J.rAnkle, J.rToe, J.rHeel]]) {
    // The knee on the circle it can be on between hip and ankle.
    const hip = P(was, h), ankle = P(was, a);
    const thigh = P(was, k).distanceTo(hip), shin = P(was, k).distanceTo(ankle);
    const line = ankle.clone().sub(hip), d = line.length();
    if (d > 1) {
      line.divideScalar(d);
      const along = (thigh * thigh - shin * shin + d * d) / (2 * d);
      const round = Math.sqrt(Math.max(0, thigh * thigh - along * along));
      const off = P(joints, k).sub(hip);
      off.addScaledVector(line, -off.dot(line));
      if (off.length() > 1e-3) set(k, hip.clone().addScaledVector(line, along).addScaledVector(off.normalize(), round));
    }
    for (const f of [t, e]) set(f, P(joints, f).sub(ankle).setLength(P(was, f).distanceTo(ankle)).add(ankle));
  }
  for (const [s, e, w, hand] of [[J.lShoulder, J.lElbow, J.lWrist, [J.lMiddle, J.lIndex, J.lPinky]],
    [J.rShoulder, J.rElbow, J.rWrist, [J.rMiddle, J.rIndex, J.rPinky]]] as const) {
    const shoulder = P(was, s);
    const elbow = P(joints, e).sub(shoulder).setLength(P(was, e).distanceTo(shoulder)).add(shoulder);
    const wrist = P(joints, w).sub(elbow).setLength(P(was, w).distanceTo(P(was, e))).add(elbow);
    set(e, elbow);
    set(w, wrist);
    for (const f of hand) set(f, P(was, f).sub(P(was, w)).add(wrist));
  }
}
