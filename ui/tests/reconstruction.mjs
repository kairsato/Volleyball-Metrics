// No video, model weights or browser required. Exercise the same capture
// and mesh code the replay uses, with a known camera and synthetic pixels.
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { Bone, Group, Quaternion, Vector3 } from "three";
import { createServer } from "vite";

const server = await createServer({ configFile: false, server: { middlewareMode: true }, appType: "custom" });
after(() => server.close());
const { capture, hallLight, RecordedPlayer } = await server.ssrLoadModule("/src/reconstruction/fit.ts");
const { emptyPose } = await server.ssrLoadModule("/src/reconstruction/motion.ts");
globalThis.window = { setTimeout };
globalThis.ImageData = class {
  constructor(width, height) {
    this.width = width;
    this.height = height;
    this.data = new Uint8ClampedArray(width * height * 4);
  }
};

// Looking along +y. At the ears one metre is 120 pixels. The eye plane
// is at row 76 and the hair ends 18 pixels above it. Use an offset crop.
const lens = { eye: [0, -4, 1], rotation: [Math.PI / 2, 0, 0], focal: 1.5, aspect: 1, k1: 0 };
const joints = [[0, -100, 670], ...[
  [32, -80, 700], [75, 0, 680], [180, 0, 470], [250, 0, 215], [300, -20, -60],
  [90, 0, 0], [110, 0, -450], [120, 0, -920], [125, -170, -980], [120, 50, -970],
  [320, 0, -150], [340, 0, -145], [300, 0, -145],
].flatMap(([x, y, z]) => [[x, y, z], [-x, y, z]])].flat();

function packet(tops, portrait = false) {
  const [x, y, w, h] = [76, 22, 168, 276];
  const frames = tops.map((_, i) => ({ t_ms: 100 * i, at: [0, 0], lift: 0, sure: 1, joints }));
  const face = Array.from({ length: 68 }, () => [160, 76, 1]);
  for (let i = 0; i <= 16; i++) {
    const a = i * Math.PI / 16;
    face[i] = [160 - 9 * Math.cos(a), 76 + 14 * Math.sin(a), 1];
  }
  face[36] = face[39] = [156, 76, 1];
  face[42] = face[45] = [164, 76, 1];
  face[30] = [160, 81, 1];
  face[62] = [160, 84, 1];
  const stride = w * h * 3;
  const crops = tops.map((_, i) => ({ rect: [x, y, w, h], offset: i * stride, face }));
  const head = { body: { height: 1.85, frames }, crops, size: [320, 320] };
  if (portrait) head.portrait = { offset: stride * frames.length, size: 512 };
  const bytes = new TextEncoder().encode(JSON.stringify(head));
  const out = new Uint8Array(4 + bytes.length + stride * frames.length + (portrait ? 512 * 512 * 3 : 0));
  new DataView(out.buffer).setUint32(0, bytes.length, true);
  out.set(bytes, 4);
  const rgb = out.subarray(4 + bytes.length);
  rgb.fill(112);
  tops.forEach((top, i) => {
    if (top !== null) rgb.fill(28, stride * i + 3 * w * (top - y), stride * i + 3 * w * (68 - y));
  });
  return out.buffer;
}

const scan = (tops, restored) => capture(packet(tops, restored), lens, new AbortController().signal);

test("a single bad crown edge cannot set the height, with or without restoration", async () => {
  const tops = [58, 58, 58, 64, null];
  const plain = await scan(tops, false);
  const restored = await scan(tops, true);
  assert.equal(plain.restored, false);
  assert.equal(restored.restored, true);
  assert.deepEqual(plain.head, restored.head);
  assert.ok(Math.abs(plain.head.above - 0.15) < 0.01);
  assert.ok(restored.surfaces[0].rgb.length > plain.surfaces[0].rgb.length);
  for (const fit of [plain, restored]) {
    const player = new RecordedPlayer(1.85, fit);
    const pose = emptyPose();
    pose.joints.set(joints.map(mm => mm / 1000));
    player.pose(pose);
    player.root.updateMatrixWorld();
    const head = player.root.children[0];
    const p = head.geometry.getAttribute("position");
    const crown = new Vector3().fromBufferAttribute(p, 0).applyMatrix4(head.matrixWorld);
    const chin = new Vector3().fromBufferAttribute(p, p.count - 1).applyMatrix4(head.matrixWorld);
    const eye = player.eyes(new Vector3());
    assert.ok(Math.abs(crown.z - eye.z - fit.head.above) < 0.001);
    assert.ok(Math.abs(eye.z - chin.z - fit.head.drop) < 0.001);
    assert.ok(head.geometry.index.array.every(i => i < p.count));
    for (const mesh of player.root.children) {
      for (const attr of Object.values(mesh.geometry.attributes)) assert.ok(attr.array.every(Number.isFinite));
    }
    player.dispose();
  }
});

test("missing hair edges and insufficient frontal views fall back independently", async () => {
  const flat = await scan([null, null, null, 58], false);
  assert.equal(flat.head.above, 1.85 * flat.head.span);
  const sparse = await scan([58, 58], true);
  assert.equal(sparse.head, undefined);
  assert.equal(sparse.restored, false);
});

test("matching skin and crown colours do not extend the sides below the chin", async () => {
  const flat = await scan([null, null, null, null], true);
  assert.equal(flat.surfaces[0].hair, 0);
  const player = new RecordedPlayer(1.85, flat);
  const pose = emptyPose();
  pose.joints.set(joints.map(mm => mm / 1000));
  player.pose(pose);
  const head = player.root.children[0].geometry;
  head.computeBoundingBox();
  assert.ok(head.boundingBox.min.y >= 0);
  player.dispose();
});

test("a dark floor or sparse kits cannot produce an invalid colour correction", () => {
  assert.equal(hallLight([], [0, 0, 0]), undefined);
  assert.equal(hallLight([], [180, 145, 110]).shadeGain, undefined);
  const light = hallLight([...Array(12).fill([150, 150, 150]), ...Array(10).fill([70, 65, 40])]);
  assert.ok(light.shadeGain[2] > light.shadeGain[0]);
  assert.ok(light.shadeGain.every(v => v >= 0.8 && v <= 1.45));
});

const { rigged, shareTwist, wholly, limbsOf, turnsOf, TURNED } = await server.ssrLoadModule("/src/reconstruction/turns.ts");
const { poseAt } = await server.ssrLoadModule("/src/reconstruction/motion.ts");
/** A frame whose every bone is turned by `angle` about the upright. */
const turnedFrame = (t_ms, angle, sure = 1) => ({
  t_ms, at: [0, 0], lift: 0, sure, joints,
  turns: Array.from({ length: TURNED }, () => [0, Math.round(Math.sin(angle / 2) * 1e4), 0]).flat(),
});
const angleOf = (quats, slot = 0) => 2 * Math.atan2(quats[slot * 4 + 1], quats[slot * 4 + 3]);

test("bones' turns are read back, and turn evenly between readings", () => {
  const frames = [0, 0.1, 0.2, 0.3].map((a, i) => turnedFrame(i * 33, a));
  assert.ok(Math.abs(angleOf(turnsOf(frames[2]), 7) - 0.2) < 1e-3);
  const body = wholly({ person: 1, height: 1.8, frames }, { person: 1, height: 1.8, frames }, () => assert.fail("nothing to fill in"));
  const pose = emptyPose();
  assert.ok(poseAt(body, 49.5, pose) && pose.turned);
  assert.ok(Math.abs(angleOf(pose.quats, 3) - 0.15) < 2e-3);
});

test("a stretch out of sight eases out of the seen movement and back into it", () => {
  // Seen turned by 0.6; what the points alone come to is no turn at all.
  const frames = [];
  for (let i = 0; i < 60; i++) {
    const seen = i < 10 || i >= 50;
    const f = turnedFrame(i * 33, 0.6, seen ? 1 : 0);
    if (!seen) delete f.turns;
    frames.push(f);
  }
  const still = () => Float32Array.from({ length: TURNED * 4 }, (_, i) => i % 4 === 3 ? 1 : 0);
  const body = { person: 1, height: 1.8, frames };
  const out = wholly(body, body, still).frames;
  let most = 0;
  for (let i = 1; i < 60; i++) most = Math.max(most, Math.abs(angleOf(out[i].quats) - angleOf(out[i - 1].quats)));
  assert.ok(most < 0.12, `a jump of ${most} between readings`);
  assert.ok(Math.abs(angleOf(out[30].quats)) < 1e-3);
});

test("a body read without turns is posed by its points as before", () => {
  const frames = [0, 33, 66].map(t_ms => ({ t_ms, at: [0, 0], lift: 0, sure: 1, joints }));
  assert.equal(limbsOf({ person: 1, height: 1.8, frames }), null);
  const pose = emptyPose();
  assert.ok(poseAt({ person: 1, height: 1.8, frames }, 40, pose));
  assert.equal(pose.turned, false);
});

test("a figure resting with its arms down is brought to arms straight out", () => {
  const spots = {};
  for (const [side, s] of [["L", 1], ["R", -1]]) {
    const at = (part, x, y, z) => { spots[`Bip01_${side}_${part}`] = new Vector3(x * s, y, z); };
    at("UpperArm", 0.18, 1.45, 0); at("Forearm", 0.38, 1.26, 0.01); at("Hand", 0.54, 1.08, 0.1);
    at("Thigh", 0.1, 0.95, 0); at("Calf", 0.11, 0.5, 0.01); at("Foot", 0.12, 0.09, -0.03); at("Toe0", 0.15, 0.02, 0.1);
    for (let f = 0; f < 5; f++) for (let i = 0; i < 3; i++) {
      at(`Finger${f}${i || ""}`, 0.58 + 0.02 * i, 1.02 - 0.025 * i, 0.18 - 0.02 * f + 0.01 * i);
    }
  }
  const rig = rigged(name => spots[name] ?? new Vector3());
  assert.equal(new Set(rig.map(r => r.slot)).size, TURNED);
  for (const [side, s] of [["L", 1], ["R", -1]]) {
    const fix = part => rig.find(r => r.bone === `Bip01_${side}_${part}`).fix;
    const upper = spots[`Bip01_${side}_Forearm`].clone().sub(spots[`Bip01_${side}_UpperArm`]).normalize();
    assert.ok(upper.applyQuaternion(fix("UpperArm")).distanceTo(new Vector3(s, 0, 0)) < 1e-6);
    const thigh = spots[`Bip01_${side}_Calf`].clone().sub(spots[`Bip01_${side}_Thigh`]).normalize();
    assert.ok(thigh.applyQuaternion(fix("Thigh")).distanceTo(new Vector3(0, -1, 0)) < 1e-6);
  }
});

test("a forearm takes half of its hand's twist, and none of its bend", () => {
  const fore = new Quaternion().setFromAxisAngle(new Vector3(0, 1, 0), 0.7);
  const twist = new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), 1.2);
  const bend = new Quaternion().setFromAxisAngle(new Vector3(0, 0, 1), 0.5);
  const half = new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), 0.6);
  assert.ok(shareTwist(fore, fore.clone().multiply(twist)).angleTo(fore.clone().multiply(half)) < 1e-6);
  assert.ok(shareTwist(fore, fore.clone().multiply(bend)).angleTo(fore) < 1e-6);
});

test("a planted foot stays in one place, and a slid one is let slide", async () => {
  const { rooted, ballOf, hipsAt, TURNED } = await server.ssrLoadModule("/src/reconstruction/turns.ts");
  const { J } = await server.ssrLoadModule("/src/reconstruction/motion.ts");
  const quats = new Float32Array(TURNED * 4).map((_, i) => i % 4 === 3 ? 1 : 0);
  // The left foot wobbles by most of a centimetre, then steps 40 cm ahead; the right is slid at 0.5 m/s.
  const body = i => {
    const joints = Array(81).fill(0), t = i / 30;
    const put = (p, x, y, z) => { joints[p * 3] = x; joints[p * 3 + 1] = y; joints[p * 3 + 2] = z; };
    const step = Math.min(1, Math.max(0, (i - 20) / 8)), up = Math.sin(step * Math.PI) * 120;
    const left = 4 * Math.sin(i * 1.3) * (step === 0 ? 1 : 0) + 400 * step;
    for (const [p, back, z] of [[J.lAnkle, -100, -811], [J.lToe, 45, -877], [J.lHeel, -140, -866]]) put(p, -100, left + back, z + up);
    for (const [p, back, z] of [[J.rAnkle, -100, -811], [J.rToe, 45, -877], [J.rHeel, -140, -866]]) put(p, 100, 500 * t + back, z);
    return { t_ms: Math.round(t * 1000), at: [1, 2], lift: 0, sure: 1, joints, quats };
  };
  const frames = Array.from({ length: 50 }, (_, i) => body(i)), was = structuredClone(frames), out = rooted(frames);
  const at = (f, side) => ballOf(f.joints, f.quats, side, 0.001).add(new Vector3(...f.at, hipsAt(f.joints, f.lift, 0.001)));
  const went = (list, side) => Math.max(...list.map(f => at(f, side).y)) - Math.min(...list.map(f => at(f, side).y));
  assert.ok(went(frames.slice(0, 19), "L") > 0.007);
  assert.ok(went(out.slice(0, 19), "L") < 1e-6, "planted, so still");
  assert.ok(went(out.slice(32), "L") < 1e-6, "and again after the step");
  assert.ok(Math.abs(at(out[40], "L").y - at(out[5], "L").y - 0.4) < 0.01, "the step is as long as it was");
  assert.ok(Math.abs(went(out, "R") - went(frames, "R")) < 1e-6);
  assert.deepEqual(frames, was, "the reading itself is left alone");
});

test("a limb is bent to reach, without stretching or its joint swapping sides", async () => {
  const { bendTo } = await server.ssrLoadModule("/src/reconstruction/turns.ts");
  const hip = new Vector3(0, 1, 0), knee = new Vector3(0, 0.6, 0.05), ankle = new Vector3(0, 0.2, 0), ahead = new Vector3(0, 0, 1);
  const reach = to => {
    const [first, second] = bendTo(hip, knee, ankle, to, ahead);
    const middle = knee.clone().sub(hip).applyQuaternion(first).add(hip);
    return [middle, ankle.clone().sub(knee).applyQuaternion(second).add(middle)];
  };
  for (const to of [new Vector3(0.05, 0.22, 0.1), new Vector3(0, 0.35, -0.2), new Vector3(-0.1, 0.5, 0.3)]) {
    const [middle, end] = reach(to);
    assert.ok(end.distanceTo(to) < 1e-6);
    // Which side the knee is on, by which way hip, knee and ankle go round.
    const round = middle.clone().sub(hip).cross(end.clone().sub(middle));
    assert.ok(round.x > 0, "the knee bends the way it did");
  }
  // Too far away: straight towards it, as long as it was.
  const [, end] = reach(new Vector3(0, -1, 0));
  assert.ok(Math.abs(end.distanceTo(hip) - (hip.distanceTo(knee) + knee.distanceTo(ankle))) < 1e-3);
});

test("a straight arm is drawn straight, whatever the figure's own shoulders", async () => {
  const { Figure } = await server.ssrLoadModule("/src/reconstruction/avatars.ts");
  const { J } = await server.ssrLoadModule("/src/reconstruction/motion.ts");
  const { TURNED } = await server.ssrLoadModule("/src/reconstruction/turns.ts");
  // Someone much broader, longer in the body and shorter in the arm than the player.
  const root = new Group(), rest = new Map();
  const put = (name, parent, ...at) => {
    const bone = new Bone();
    bone.name = `Bip01_${name}`;
    const from = rest.get(parent?.name)?.at ?? new Vector3();
    bone.position.set(...at).sub(from);
    (parent ?? root).add(bone);
    rest.set(bone.name, { turn: new Quaternion(), at: new Vector3(...at) });
    return bone;
  };
  let trunk = null;
  for (const [name, y] of [["Pelvis", 0.9], ["Spine", 1.02], ["Spine1", 1.17], ["Spine2", 1.33], ["Neck", 1.54]]) trunk = put(name, trunk, 0, y, 0);
  put("Head", trunk, 0, 1.6, 0);
  for (const [side, s] of [["L", 1], ["R", -1]]) {
    let bone = put(`${side}_Clavicle`, trunk, 0.07 * s, 1.47, 0.05);
    for (const [part, x] of [["UpperArm", 0.23], ["Forearm", 0.47], ["Hand", 0.7]]) bone = put(`${side}_${part}`, bone, x * s, 1.47, 0.05);
    for (let f = 0; f < 5; f++) {
      let finger = bone;
      for (const [k, part] of ["", "1", "2"].entries()) finger = put(`${side}_Finger${f}${part}`, finger, (0.78 + 0.03 * k) * s, 1.47, 0.09 - 0.02 * f);
    }
    bone = rest && root.getObjectByName("Bip01_Spine");
    for (const [part, y, z] of [["Thigh", 0.9, 0], ["Calf", 0.5, 0], ["Foot", 0.1, 0], ["Toe0", 0.04, 0.13]]) bone = put(`${side}_${part}`, bone, 0.09 * s, y, z);
  }
  const figure = new Figure(root, { scene: root, height: 1.8, rest, masks: {} }, 1.8, {});
  // The player stands with both arms straight out to the sides, facing -y.
  const joints = Array(81).fill(0);
  const place = (part, x, y, z) => [["l", 1], ["r", -1]].forEach(([l, s]) => joints.splice(J[l + part] * 3, 3, x * s, y, z));
  place("Hip", 90, 0, 0); place("Knee", 90, 0, -400); place("Ankle", 90, 0, -800); place("Toe", 90, -170, -870); place("Heel", 90, 50, -860);
  place("Shoulder", 170, 0, 450); place("Elbow", 440, 0, 450); place("Wrist", 690, 0, 450);
  const frames = Array.from({ length: 4 }, (_, i) => ({ t_ms: i * 33, at: [2, 3], lift: 0, sure: 1, joints, turns: Array(TURNED * 3).fill(0) }));
  const { emptyPose, poseAt } = await server.ssrLoadModule("/src/reconstruction/motion.ts");
  const pose = emptyPose();
  assert.ok(poseAt(figure.steady({ height: 1.8, frames }), 33, pose));
  figure.pose(pose, null);
  figure.root.updateMatrixWorld(true);
  for (const side of ["L", "R"]) {
    const [shoulder, elbow, wrist] = ["UpperArm", "Forearm", "Hand"].map(part =>
      new Vector3().setFromMatrixPosition(root.getObjectByName(`Bip01_${side}_${part}`).matrixWorld));
    const s = side === "L" ? 1 : -1;
    const up = wrist.z;
    assert.ok(Math.abs(shoulder.x - 2 - 0.17 * s) < 0.005 && Math.abs(shoulder.z - up) < 0.005, `${side} shoulder ${shoulder.toArray()}`);
    assert.ok(Math.abs(elbow.x - 2 - 0.44 * s) < 0.01, `${side} elbow ${elbow.toArray()}`);
    const bent = shoulder.clone().sub(elbow).angleTo(wrist.clone().sub(elbow)) * 180 / Math.PI;
    assert.ok(bent > 172, `${side} arm ${bent}`);
  }
});
