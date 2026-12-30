// A player's movement as the analyser read it whole: which way every bone is
// turned, fingers included, rather than where a few points were. Turns are from
// a body with its arms straight out to the sides, palms down, y up and facing
// z, which is where each figure's own bones are first brought (see `rigged`).

import { Matrix4, Quaternion, Vector3 as V } from "three";
import type { Body } from "../bindings/Body";
import { J, type Pose } from "./motion";

/** How many bones' turns are kept, in the analyser's order: hips, two of the
 *  spine, chest, neck, head; then for each side shoulder, arm, forearm, hand,
 *  thigh, shin, foot, toes; then each side's fingers, thumb first, three each. */
export const TURNED = 52;
const FINE = 10_000;
const ARM = { L: 6, R: 14 }, LEG = { L: 10, R: 18 }, FINGERS = { L: 22, R: 37 };
/** Where the hands' and the chest's turns are. */
export const CHEST = 3, HEAD = 5;

export type Side = "L" | "R";
type Frame = Body["frames"][number];
/** A frame with its bones' turns, four numbers each. */
export type Turned = Frame & { quats?: Float32Array };

const cache = new WeakMap<Frame, Float32Array>();
/** The turns of a frame that has them. */
export function turnsOf(frame: Frame): Float32Array | undefined {
  const kept = frame.turns;
  if (!kept || kept.length !== TURNED * 3) return undefined;
  let out = cache.get(frame);
  if (!out) {
    out = new Float32Array(TURNED * 4);
    for (let i = 0; i < TURNED; i++) {
      const x = kept[i * 3] / FINE, y = kept[i * 3 + 1] / FINE, z = kept[i * 3 + 2] / FINE;
      const w = Math.sqrt(Math.max(0, 1 - x * x - y * y - z * z));
      const n = Math.hypot(x, y, z, w);
      out.set([x / n, y / n, z / n, w / n], i * 4);
    }
    cache.set(frame, out);
  }
  return out;
}

/** The turn of a frame with x along `primary` and y as near `secondary` as it can be. */
function frame(primary: V, secondary: V) {
  const x = primary.clone().normalize();
  const y = secondary.clone().addScaledVector(x, -secondary.dot(x)).normalize();
  return new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, y, new V().crossVectors(x, y)));
}

/** A bone, whose turn moves it, and the turn from how the figure has it at rest
 *  to how it is with the arms straight out. */
export type Rigged = { bone: string; slot: number; fix: Quaternion; back: Quaternion };

/** How a figure's bones follow the turns, from where they are at rest. */
export function rigged(rest: (bone: string) => V): Rigged[] {
  const out: Rigged[] = [];
  const put = (bone: string, slot: number, fix = new Quaternion()) =>
    out.push({ bone: `Bip01_${bone}`, slot, fix, back: fix.clone().invert() });
  // Bones that rest as they are with the arms out.
  ["Pelvis", "Spine", "Spine1", "Spine2", "Neck", "Head"].forEach((bone, slot) => put(bone, slot));
  const X = new V(1, 0, 0), Y = new V(0, 1, 0), Z = new V(0, 0, 1);
  for (const side of ["L", "R"] as const) {
    const s = side === "L" ? 1 : -1;
    const name = (part: string) => `${side}_${part}`;
    const along = (a: string, b: string) => rest(`Bip01_${name(b)}`).clone().sub(rest(`Bip01_${name(a)}`));
    const bring = (part: string, slot: number, was: [V, V], to: [V, V]) =>
      put(name(part), slot, frame(...to).multiply(frame(...was).invert()));
    const arm = ARM[side], leg = LEG[side], out = new V(s, 0, 0);
    put(name("Clavicle"), arm);
    // Elbows bend forwards: about the line a hanging arm bends about.
    const upper = along("UpperArm", "Forearm"), bend = upper.clone().cross(Z), bent = new V(0, -s, 0);
    bring("UpperArm", arm + 1, [upper, bend], [out, bent]);
    bring("Forearm", arm + 2, [along("Forearm", "Hand"), bend], [out, bent]);
    // From the little finger's knuckle to the first's.
    const across = along("Finger4", "Finger1"), knuckles = new V(0.02 * s, 0.009, 0.057);
    bring("Hand", arm + 3, [along("Hand", "Finger2"), across], [new V(0.084 * s, 0, -0.001), knuckles]);
    for (let f = 0; f < 5; f++) {
      const bones = [`Finger${f}`, `Finger${f}1`, `Finger${f}2`];
      bones.forEach((bone, i) => {
        const was = i < 2 ? along(bones[i], bones[i + 1]) : along(bones[1], bones[2]);
        const to = f === 0 && i === 0 ? new V(0.033 * s, -0.015, 0.014) : out;
        bring(bone, FINGERS[side] + f * 3 + i, [was, across], [to, knuckles]);
      });
    }
    const down = new V(0, -1, 0), ahead = along("Foot", "Toe0").setY(0);
    bring("Thigh", leg, [along("Thigh", "Calf"), X], [down, X]);
    bring("Calf", leg + 1, [along("Calf", "Foot"), X], [down, X]);
    bring("Foot", leg + 2, [ahead, Y], [Z, Y]);
    bring("Toe0", leg + 3, [ahead, Y], [Z, Y]);
  }
  // A bone after the one it hangs from.
  return out;
}

/** The limbs' lengths, in metres: thigh, shin, upper arm and forearm; and the
 *  trunk's, from between the hips to between the shoulders. */
export type Limbs = [number, number, number, number, number];

export function limbsOf(body: Body): Limbs | null {
  const frames = body.frames.filter(f => f.turns);
  if (!frames.length) return null;
  const long = (f: Frame, a: number, b: number) =>
    Math.hypot(...[0, 1, 2].map(c => f.joints[a * 3 + c] - f.joints[b * 3 + c])) / 1000;
  const pairs = [[J.lHip, J.lKnee, J.rHip, J.rKnee], [J.lKnee, J.lAnkle, J.rKnee, J.rAnkle],
    [J.lShoulder, J.lElbow, J.rShoulder, J.rElbow], [J.lElbow, J.lWrist, J.rElbow, J.rWrist]];
  const middle = (all: number[]) => all.sort((x, y) => x - y)[all.length >> 1];
  const trunk = (f: Frame) => Math.hypot(...[0, 1, 2].map(c =>
    f.joints[J.lShoulder * 3 + c] + f.joints[J.rShoulder * 3 + c] - f.joints[J.lHip * 3 + c] - f.joints[J.rHip * 3 + c])) / 2000;
  return [
    ...pairs.map(([a, b, c, d]) => middle(frames.map(f => (long(f, a, b) + long(f, c, d)) / 2))),
    middle(frames.map(trunk)),
  ] as Limbs;
}

/** From the ball of the foot to the toe point that is kept, with the foot flat. */
const TOE = new V(0, -0.013, 0.045);
/** How high the ankle and the ball of a foot are when it stands flat, as the
 *  analyser has them. */
export const FLAT = { ankle: 0.085, ball: 0.036 };
/** How high the points of a foot are off the floor under it, as the analyser
 *  stands bodies by them. */
const soles = () => [[J.lAnkle, 90], [J.rAnkle, 90], [J.lToe, 20], [J.rToe, 20], [J.lHeel, 30], [J.rHeel, 30]] as const;

/** How high the middle of the hips is, in metres. */
export function hipsAt(joints: ArrayLike<number>, lift: number, unit = 1) {
  return lift - Math.min(...soles().map(([i, up]) => joints[i * 3 + 2] * unit - up / 1000));
}

/** Where a pose has the ball of a foot, about the middle of the hips, in the
 *  court's axes. */
export function ballOf(joints: ArrayLike<number>, quats: ArrayLike<number>, side: Side, unit = 1, out = new V()) {
  const toe = (side === "L" ? J.lToe : J.rToe) * 3, turn = (LEG[side] + 3) * 4;
  out.copy(TOE).applyQuaternion(new Quaternion(quats[turn], quats[turn + 1], quats[turn + 2], quats[turn + 3]));
  return out.set(joints[toe] * unit - out.x, joints[toe + 1] * unit + out.z, joints[toe + 2] * unit - out.y);
}

/** Where the hips, the balls of the feet, the shoulders and the wrists of a pose
 *  are, in the court. */
export function ends(pose: Pose) {
  const hips = new V(pose.at[0], pose.at[1], hipsAt(pose.joints, pose.lift));
  const joint = (i: number) => new V().fromArray(pose.joints, i * 3).add(hips);
  return {
    hips,
    balls: { L: ballOf(pose.joints, pose.quats, "L").add(hips), R: ballOf(pose.joints, pose.quats, "R").add(hips) },
    shoulders: { L: joint(J.lShoulder), R: joint(J.rShoulder) },
    wrists: { L: joint(J.lWrist), R: joint(J.rWrist) },
  };
}

/** A foot this near the floor and this slow is put down, until it is this
 *  quick (metres, metres a second); and stays within this of one spot. */
const LOW = 0.03, SLOW = 0.16, QUICK = 0.3, SPOT = 0.05;
/** How long a foot is down at least, and takes to come to its spot and leave it. */
const DOWN_MS = 90, SETTLE_MS = 110;

/** `frames` with each foot that is put down staying in one place on the floor
 *  until it is lifted: what is left of the reading's wobble would show as the
 *  shoe sliding about. */
export function rooted(frames: Turned[]): Turned[] {
  const out = frames.map(f => ({ ...f }));
  const n = out.length;
  for (const side of ["L", "R"] as const) {
    const points = side === "L" ? [J.lAnkle, J.lToe, J.lHeel] : [J.rAnkle, J.rToe, J.rHeel];
    const at = frames.map(f => ballOf(f.joints, f.quats!, side, 0.001).add(new V(f.at[0], f.at[1], hipsAt(f.joints, f.lift, 0.001))));
    const speed = frames.map((f, i) => {
      let a = i, b = i;
      while (a > 0 && f.t_ms - frames[a - 1].t_ms <= 35) a--;
      while (b + 1 < n && frames[b + 1].t_ms - f.t_ms <= 35) b++;
      return a === b ? Infinity : Math.hypot(at[b].x - at[a].x, at[b].y - at[a].y) / ((frames[b].t_ms - frames[a].t_ms) / 1000);
    });
    const down = (i: number, most: number) => speed[i] < most && at[i].z < FLAT.ball + LOW;
    const shifts: ([number, number] | null)[] = Array(n).fill(null);
    for (let i = 0; i < n; i++) {
      if (!down(i, SLOW)) continue;
      let end = i;
      while (end + 1 < n && frames[end + 1].t_ms - frames[end].t_ms <= 100 && down(end + 1, QUICK)) end++;
      const mid = (c: "x" | "y") => at.slice(i, end + 1).map(p => p[c]).sort((a, b) => a - b)[(end - i) >> 1];
      const spot = [mid("x"), mid("y")];
      // A foot that goes further than this is being slid, and is let.
      if (frames[end].t_ms - frames[i].t_ms >= DOWN_MS
        && at.slice(i, end + 1).every(p => Math.hypot(p.x - spot[0], p.y - spot[1]) < SPOT)) {
        for (let k = i; k <= end; k++) shifts[k] = [spot[0] - at[k].x, spot[1] - at[k].y];
      }
      i = end;
    }
    let before = -1;
    for (let i = 0; i < n; i++) {
      if (shifts[i]) before = i;
      let after = i;
      while (after < n && !shifts[after] && frames[after].t_ms - frames[i].t_ms < SETTLE_MS) after++;
      const move = [0, 0];
      if (shifts[i]) [move[0], move[1]] = shifts[i]!;
      else for (const k of [before, after]) {
        if (k < 0 || k >= n || !shifts[k]) continue;
        const u = Math.max(0, 1 - Math.abs(frames[k].t_ms - frames[i].t_ms) / SETTLE_MS), w = u * u * (3 - 2 * u);
        for (const c of [0, 1]) move[c] += shifts[k]![c] * w;
      }
      if (!move[0] && !move[1]) continue;
      if (out[i].joints === frames[i].joints) out[i].joints = frames[i].joints.slice();
      for (const p of points) for (const c of [0, 1]) out[i].joints[p * 3 + c] += move[c] * 1000;
    }
  }
  return out;
}

/** The turns that bring a limb's end to `to`: of its upper bone, and then of its
 *  lower. The joint between keeps to the side it is on, or goes to `side` if
 *  the limb is straight. A limb doesn't stretch. */
export function bendTo(root: V, joint: V, end: V, to: V, side: V): [Quaternion, Quaternion] {
  const upper = joint.clone().sub(root), lower = end.clone().sub(joint), way = to.clone().sub(root);
  const a = upper.length(), b = lower.length();
  const far = Math.min(Math.max(way.length(), Math.abs(a - b) + 0.03 * (a + b)), (a + b) * 0.9995);
  way.normalize();
  // Which side it bends to now, carried round with the limb.
  const was = end.clone().sub(root).normalize(), out = upper.clone().addScaledVector(side, 0.03 * a);
  out.addScaledVector(was, -out.dot(was)).applyQuaternion(new Quaternion().setFromUnitVectors(was, way)).normalize();
  const along = (a * a + far * far - b * b) / (2 * far);
  const middle = way.clone().multiplyScalar(along).addScaledVector(out, Math.sqrt(Math.max(0, a * a - along * along)));
  const first = new Quaternion().setFromUnitVectors(upper.normalize(), middle.clone().normalize());
  const rest = way.multiplyScalar(far).sub(middle).normalize();
  return [first, new Quaternion().setFromUnitVectors(lower.normalize(), rest)];
}

/** Half of the hand's twist about the forearm, for the forearm to take, so that
 *  a turned hand doesn't wring the wrist: `fore` and `hand` are their turns. */
export function shareTwist(fore: Quaternion, hand: Quaternion) {
  const own = fore.clone().invert().multiply(hand);
  if (own.w < 0) own.set(-own.x, -own.y, -own.z, -own.w);
  // The part of it about the arm, which is along x with the arms out.
  const half = Math.atan2(own.x, own.w) * 0.5;
  return fore.clone().multiply(new Quaternion(Math.sin(half), 0, 0, Math.cos(half)));
}
export const FORE = { L: ARM.L + 2, R: ARM.R + 2 };

/** How long a stretch that was filled in takes to come into the seen one. */
const EASE = 350;

/** `body` with turns for every frame: its own where it has them, and `pose`'s
 *  where it was only filled in, eased into those either side. `even` is the
 *  same body made smooth by its points. */
export function wholly(body: Body, even: Body, pose: (frame: Frame) => Float32Array): Body {
  const frames: Turned[] = body.frames.map((f, i) => {
    const quats = turnsOf(f);
    return quats ? { ...f, quats } : { ...even.frames[i], turns: undefined };
  });
  const [q, p, r] = [new Quaternion(), new Quaternion(), new Quaternion()];
  // What a seen frame's turns are beyond what its points alone come to.
  const beyond = (i: number) => {
    const own = frames[i].quats!, plain = pose(body.frames[i]);
    const out = new Float32Array(own.length);
    for (let k = 0; k < own.length; k += 4) {
      q.fromArray(own, k).multiply(p.fromArray(plain, k).invert());
      if (q.w < 0) q.set(-q.x, -q.y, -q.z, -q.w);
      q.toArray(out, k);
    }
    return out;
  };
  for (let i = 0; i < frames.length; i++) {
    if (frames[i].quats) continue;
    let end = i;
    while (end + 1 < frames.length && !frames[end + 1].quats) end++;
    const near: [number, Float32Array][] = [];
    if (i > 0) near.push([frames[i - 1].t_ms, beyond(i - 1)]);
    if (end + 1 < frames.length) near.push([frames[end + 1].t_ms, beyond(end + 1)]);
    for (let k = i; k <= end; k++) {
      const quats = pose(frames[k]);
      for (const [t, off] of near) {
        const u = Math.max(0, 1 - Math.abs(frames[k].t_ms - t) / EASE), w = u * u * (3 - 2 * u);
        if (!w) continue;
        for (let b = 0; b < quats.length; b += 4) {
          r.identity().slerp(p.fromArray(off, b), w).multiply(q.fromArray(quats, b)).toArray(quats, b);
        }
      }
      frames[k] = { ...frames[k], quats };
    }
    i = end;
  }
  // The same turn can be written two ways: keep to the one before's.
  for (let i = 1; i < frames.length; i++) {
    const was = frames[i - 1].quats!, now = frames[i].quats!.slice();
    for (let k = 0; k < now.length; k += 4) {
      if (was[k] * now[k] + was[k + 1] * now[k + 1] + was[k + 2] * now[k + 2] + was[k + 3] * now[k + 3] < 0) {
        for (let c = 0; c < 4; c++) now[k + c] = -now[k + c];
      }
    }
    frames[i] = { ...frames[i], quats: now };
  }
  return { ...body, frames: rooted(frames) };
}
