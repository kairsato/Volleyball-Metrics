// Where everyone and the ball are at any moment of a rally, between the
// readings made from the video. Court metres: x across, y along, z up.

import { Vector3 } from "three";
import type { Body } from "../bindings/Body";
import { TURNED, type Turned } from "./turns";

/** The points of a pose, in the order they are kept (see the analyser). */
export const J = {
  nose: 0, lEye: 1, rEye: 2, lEar: 3, rEar: 4, lShoulder: 5, rShoulder: 6, lElbow: 7, rElbow: 8, lWrist: 9, rWrist: 10,
  lHip: 11, rHip: 12, lKnee: 13, rKnee: 14, lAnkle: 15, rAnkle: 16, lToe: 17, rToe: 18, lHeel: 19, rHeel: 20,
  lMiddle: 21, rMiddle: 22, lIndex: 23, rIndex: 24, lPinky: 25, rPinky: 26,
} as const;
const POINTS = 27;

export type Pose = {
  /** Points around the middle of the hips, in metres: x, y, z each. */
  joints: Float32Array;
  /** Where they stand, under the hips. */
  at: [number, number];
  /** How far their feet are off the floor. */
  lift: number;
  /** Which way each bone is turned, where that is known (see turns.ts). */
  quats: Float32Array;
  turned: boolean;
  /** Not seen then: their movement is worked out from around it. */
  predicted: boolean;
};

export const emptyPose = (): Pose => ({ joints: new Float32Array(POINTS * 3), quats: new Float32Array(TURNED * 4), turned: false, at: [0, 0], lift: 0, predicted: false });

/** Readings further apart than this aren't bridged. */
const GAP = 700;
/** A body is held this long before its first reading and after its last. */
const HOLD = 250;

type Frame = Turned;
/** Whether the movement between two readings can be filled in: close enough in
 *  time, and no further than anyone gets (else one number is on two people). */
const joined = (a: Frame, b: Frame) =>
  b.t_ms - a.t_ms <= GAP && Math.hypot(b.at[0] - a.at[0], b.at[1] - a.at[1]) <= 1 + (8 * (b.t_ms - a.t_ms)) / 1000;

/** The number of readings at or before `t`. */
function upTo(length: number, time: (i: number) => number, t: number) {
  let lo = 0, hi = length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (time(mid) <= t) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** Puts `body`'s pose at `ms` in `out`; false if they weren't seen around then. */
export function poseAt(body: Body, ms: number, out: Pose): boolean {
  const frames: Frame[] = body.frames;
  const after = upTo(frames.length, i => frames[i].t_ms, ms);
  const a = frames[after - 1], b = frames[after];
  let from = a, to = b, u = 0;
  if (a && b && joined(a, b)) u = (ms - a.t_ms) / Math.max(1, b.t_ms - a.t_ms);
  else {
    const near = a && (!b || ms - a.t_ms <= b.t_ms - ms) ? a : b;
    if (!near || Math.abs(ms - near.t_ms) > HOLD) return false;
    from = to = near;
  }
  // A curve through the readings either side as well, so movement doesn't turn
  // a corner at each reading.
  let before = frames[after - 2], beyond = frames[after + 1];
  if (!before || !joined(before, from)) before = from;
  if (!beyond || !joined(to, beyond)) beyond = to;
  const span = Math.max(1, to.t_ms - from.t_ms);
  const [m, n] = [span / Math.max(1, to.t_ms - before.t_ms), span / Math.max(1, beyond.t_ms - from.t_ms)];
  const u2 = u * u, u3 = u2 * u;
  const curve = (p: number, x: number, y: number, q: number) =>
    (2 * u3 - 3 * u2 + 1) * x + (u3 - 2 * u2 + u) * (y - p) * m + (3 * u2 - 2 * u3) * y + (u3 - u2) * (q - x) * n;
  for (let i = 0; i < POINTS * 3; i++) {
    out.joints[i] = curve(before.joints[i], from.joints[i], to.joints[i], beyond.joints[i]) / 1000;
  }
  for (const c of [0, 1]) out.at[c] = curve(before.at[c], from.at[c], to.at[c], beyond.at[c]);
  out.lift = Math.max(0, curve(before.lift, from.lift, to.lift, beyond.lift));
  const [q0, q1, q2, q3] = [before.quats, from.quats, to.quats, beyond.quats];
  out.turned = !!(q0 && q1 && q2 && q3);
  if (q0 && q1 && q2 && q3) {
    for (let i = 0; i < TURNED * 4; i += 4) {
      let long = 0;
      for (let c = i; c < i + 4; c++) {
        out.quats[c] = curve(q0[c], q1[c], q2[c], q3[c]);
        long += out.quats[c] ** 2;
      }
      long = Math.sqrt(long) || 1;
      for (let c = i; c < i + 4; c++) out.quats[c] /= long;
    }
  }
  out.predicted = (u < 0.5 ? from : to).sure === 0;
  return true;
}

/** `ms`, or the nearest time to it that `body` was read at, for someone who is
 *  to be there throughout: they stand as they were last seen, or next are. */
export function heldAt(body: Body, ms: number) {
  const { frames } = body;
  const after = upTo(frames.length, i => frames[i].t_ms, ms);
  const a: Frame | undefined = frames[after - 1], b: Frame | undefined = frames[after];
  if (a && b && joined(a, b)) return ms;
  return (a && (!b || ms - a.t_ms <= b.t_ms - ms) ? a : b)?.t_ms ?? ms;
}

export const point = (pose: Pose, i: number, out = new Vector3()) => out.fromArray(pose.joints, i * 3);

/** The height of the middle of the hips, the lowest foot on the floor. */
export function hipHeight(pose: Pose) {
  return pose.lift - sole(pose.joints);
}

/** How far below the middle of the hips the soles are, in the units of
 *  `joints` (`unit` to the metre): the lowest of them, but handed over
 *  gradually from one to the next as the feet roll, so that the body doesn't
 *  bob each time another is lowest. */
export function sole(joints: ArrayLike<number>, unit = 1) {
  const z = (i: number) => joints[i * 3 + 2];
  const soles = [z(J.lAnkle) - 0.08 * unit, z(J.rAnkle) - 0.08 * unit, z(J.lToe) - 0.02 * unit, z(J.rToe) - 0.02 * unit,
    z(J.lHeel) - 0.03 * unit, z(J.rHeel) - 0.03 * unit];
  const low = Math.min(...soles);
  let sum = 0, total = 0;
  for (const s of soles) {
    const w = Math.exp(-(s - low) / (0.012 * unit));
    sum += w * s;
    total += w;
  }
  return sum / total;
}

export type Ball = [number, [number, number, number]][];

/** Puts the ball's place at `ms` in `out`; false if there is none at all. */
export function ballAt(ball: Ball, ms: number, out: Vector3) {
  if (!ball.length) return false;
  const after = upTo(ball.length, i => ball[i][0], ms);
  const a = ball[Math.max(0, after - 1)], b = ball[Math.min(after, ball.length - 1)];
  const u = a[0] === b[0] ? 0 : Math.min(1, Math.max(0, (ms - a[0]) / (b[0] - a[0])));
  out.set(a[1][0] + (b[1][0] - a[1][0]) * u, a[1][1] + (b[1][1] - a[1][1]) * u, a[1][2] + (b[1][2] - a[1][2]) * u);
  return true;
}

/** How far the ball has flown by each of its places, for its spin. */
export function flown(ball: Ball) {
  const out = new Float32Array(ball.length);
  for (let i = 1; i < ball.length; i++) {
    const [p, q] = [ball[i - 1][1], ball[i][1]];
    out[i] = out[i - 1] + Math.hypot(q[0] - p[0], q[1] - p[1], q[2] - p[2]);
  }
  return out;
}
