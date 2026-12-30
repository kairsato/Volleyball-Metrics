// Build a player directly from their tracked joints and several views in the
// recording. No rig, mesh or material is loaded from the avatar library.
import {
  BufferAttribute, BufferGeometry, Color, Group, MathUtils, Mesh,
  MeshLambertMaterial, Quaternion, SRGBColorSpace, Vector2 as Pixel, Vector3 as V,
} from "three";
import type { Body } from "../bindings/Body";
import type { Lens } from "../bindings/Lens";
import { emptyPose, hipHeight, J, point, type Pose } from "./motion";
import { steadied, withinBody, type Shape } from "./limits";
import { playerScan, type PlayerPicture } from "./scan";
import { fuseFaces, measureFace } from "./portrait";
import { textureSampler } from "./upscale";

const { clamp } = MathUtils;
const mix = (a: V, b: V, t = 0.5) => a.clone().lerp(b, t);
const diff = (a: V, b: V) => a.clone().sub(b);
const up = new V(0, 0, 1);
const around = 96;
// Spend the extra vertices of a restored portrait around the eyes and mouth.
const angle = (k: number, count = around) => {
  const a = 2 * Math.PI * k / count;
  return count === around ? a : a - 0.62 * Math.sin(a);
};
const upperLimbs = [4, 7, 10, 13];

// Each surface follows a pair of landmarks. The width near each end bounds
// the edge search. Lengths are in court metres, including the joint overlap.
function segment(a: V, b: V, direction: V, r0: number, r1: number, depth: number, rows: number, cap = 0.045) {
  const axis = diff(a, b).normalize();
  const left = axis.clone().cross(direction);
  if (left.lengthSq() < 0.001) left.crossVectors(axis, Math.abs(axis.z) < 0.9 ? up : new V(0, 1, 0));
  left.normalize();
  const front = left.clone().cross(axis);
  return { a: a.clone().addScaledVector(axis, cap), b: b.clone().addScaledVector(axis, -cap),
    axis, left, front, r0, r1, depth, rows, cap };
}
type Segment = ReturnType<typeof segment>;

/** Distances in metres relative to the eye line. */
type Layout = { span: number; drop: number; rise: number; above: number };

function skeleton(pose: Pose, height: number, face?: Layout) {
  const origin = new V(...pose.at, hipHeight(pose));
  const p = (i: number) => point(pose, i).add(origin);
  const shoulders = mix(p(J.lShoulder), p(J.rShoulder));
  const hips = mix(p(J.lHip), p(J.rHip));
  const spine = diff(shoulders, hips).normalize();
  const across = diff(p(J.lShoulder), p(J.rShoulder));
  const chest = across.clone().cross(spine).normalize();
  const width = clamp(across.length(), height * 0.204, height * 0.26);
  const ears = mix(p(J.lEar), p(J.rEar));
  const eyes = mix(p(J.lEye), p(J.rEye));
  const gaze = diff(p(J.nose), ears);
  gaze.z *= 0.45;
  if (gaze.lengthSq() < 0.001) gaze.copy(chest);
  gaze.normalize();
  const headUp = diff(ears, shoulders).normalize().lerp(up, 0.84).normalize();
  const size = clamp(p(J.lEar).distanceTo(p(J.rEar)) * 0.59, height * 0.045, height * 0.053);
  // Keep the eye plane normal to the head axis. Pushing the chin forward
  // here tilts every ring, lifting the face and lowering the back of the skull.
  const level = face ? ears.clone().addScaledVector(headUp, face.rise) : ears;
  const top = level.clone().addScaledVector(headUp, face?.above ?? 1.44 * size);
  const chin = level.clone().addScaledVector(headUp, -(face?.drop ?? 1.32 * size));
  if (!face) chin.addScaledVector(gaze, 0.25 * size);
  const torso = segment(shoulders, hips, chest, width * 0.54, width * 0.5, 0.65, 76, width * 0.2);
  // The collar sits above the shoulder joints. Keep the waist at the
  // measured hips while letting the shirt overlap the top of each sleeve.
  torso.a.addScaledVector(spine, width * 0.055);
  const head = segment(top, chin, gaze, size, size * 0.91, 1.08, 72, 0);
  const neck = face ? clamp(face.span, size * 0.55, size * 0.72) : size * 0.58;
  const parts = [
    head,
    segment(mix(ears, shoulders, 0.27), shoulders, chest, neck * 0.9, neck * 1.15, 1, 16),
    torso,
    segment(hips, mix(hips, mix(p(J.lKnee), p(J.rKnee)), 0.29), chest, width * 0.51, width * 0.42, 0.62, 24),
  ];
  for (const l of [true, false]) {
    const shoulder = p(l ? J.lShoulder : J.rShoulder), elbow = p(l ? J.lElbow : J.rElbow);
    const wrist = p(l ? J.lWrist : J.rWrist), fingers = p(l ? J.lMiddle : J.rMiddle);
    const knuckles = diff(p(l ? J.lIndex : J.rIndex), p(l ? J.lPinky : J.rPinky));
    const hand = diff(fingers, wrist);
    const length = clamp(hand.length(), height * 0.048, height * 0.063);
    if (hand.lengthSq() < 0.0001) hand.copy(diff(wrist, elbow));
    hand.normalize();
    const palm = hand.clone().cross(knuckles);
    if (palm.lengthSq() < 0.0001) palm.copy(chest);
    const end = wrist.clone().addScaledVector(hand, length);
    const hip = p(l ? J.lHip : J.rHip), knee = p(l ? J.lKnee : J.rKnee);
    const ankle = p(l ? J.lAnkle : J.rAnkle), toe = p(l ? J.lToe : J.rToe);
    const heel = p(l ? J.lHeel : J.rHeel);
    toe.z = Math.max(toe.z, pose.lift + width * 0.125);
    heel.z = Math.max(heel.z, pose.lift + width * 0.125);
    const foot = diff(toe, heel).normalize();
    parts.push(
      segment(shoulder, elbow, chest, width * 0.22, width * 0.147, 1, 36, width * 0.14),
      segment(elbow, wrist, chest, width * 0.155, width * 0.093, 1, 32),
      segment(wrist, end, palm, width * 0.098, width * 0.12, 0.58, 20, 0.021),
      segment(hip, knee, foot, width * 0.33, width * 0.19, 1, 44, 0.06),
      segment(knee, ankle, foot, width * 0.19, width * 0.116, 1, 44),
      segment(mix(heel, ankle, 0.25), toe, up, width * 0.16, width * 0.155, 0.96, 26, 0.035),
    );
  }
  const nose = diff(p(J.nose), ears);
  return { parts, eyes, gaze, chest, tip: p(J.nose), landmarks: [p(J.lEye), p(J.rEye), ears], nose: {
    reach: nose.dot(head.front),
    t: clamp(diff(top, p(J.nose)).dot(head.axis) / top.distanceTo(chin), 0.35, 0.65),
  } };
}

function camera(lens: Lens) {
  const axis = new V(...lens.rotation), angle = axis.length(), eye = new V(...lens.eye);
  axis.normalize();
  function project(at: V) {
    const v = diff(at, eye).applyAxisAngle(axis, angle);
    const xy = new Pixel(v.x / v.z, v.y / v.z);
    const d = lens.k1 * xy.lengthSq();
    if (v.z <= 0.1 || 1 + 3 * d <= 0) return new Pixel(-1, -1);
    return xy.multiplyScalar(lens.focal * (1 + d)).add(new Pixel(0.5, lens.aspect / 2));
  }
  return { eye, project, aspect: lens.aspect };
}
type Camera = ReturnType<typeof camera>;

function candidates(body: Body, cam: Camera, head?: Layout) {
  const pose = emptyPose();
  return body.frames.flatMap((f, index) => {
    if (f.sure <= 0 || f.joints.length !== 81) return [];
    // These poses are independent. Preserve the measured floor offset,
    // including negative calibration residuals, for pixel registration.
    pose.at = f.at;
    pose.lift = f.lift;
    pose.joints.set(f.joints.map(v => v / 1000));
    const { parts, chest, gaze, nose, tip, landmarks } = skeleton(pose, body.height, head);
    const centre = mix(parts[2].a, parts[2].b);
    const view = diff(cam.eye, centre).normalize();
    const visible = parts.flatMap(s => [s.a, s.b]).map(cam.project)
      .filter(p => p.x > 0 && p.x < 1 && p.y > 0 && p.y < cam.aspect).length / (parts.length * 2);
    if (visible < 0.65) return [];
    const front = chest.dot(view), face = gaze.dot(view);
    // A wrist across the shirt can otherwise become part of its texture.
    const torso = parts[2], top = cam.project(torso.a), bottom = cam.project(torso.b);
    const along = bottom.clone().sub(top);
    const blocked = [parts[5], parts[11]].some(arm => [0, 0.5, 1].some(t => {
      const d = cam.project(mix(arm.a, arm.b, t)).sub(top);
      const u = d.dot(along) / along.lengthSq();
      return u > 0 && u < 1 && d.addScaledVector(along, -u).length() < along.length() * 0.32;
    }));
    const quality = visible ** 3 * f.sure ** 2 * (blocked ? 0.08 : 1) / centre.distanceTo(cam.eye);
    return [{ index, ms: f.t_ms, parts, front, face, quality, nose, tip, landmarks }];
  });
}

function picture(crop: PlayerPicture, cam: Camera) {
  const { original, x, y, w, h } = crop;
  const project = (p: V) => cam.project(p).multiply(new Pixel(w, h / cam.aspect));
  const { data, width, height } = original;
  const pixel = (p: Pixel) => {
    const u = clamp(Math.floor(p.x) - x, 0, width - 1), v = clamp(Math.floor(p.y) - y, 0, height - 1);
    return 4 * (u + v * width);
  };
  // Find the dominant background colour on either side of the crop. Ignore
  // outlying lines and spectators when estimating the floor.
  const border: number[][] = [[], [], []];
  for (let y = Math.floor(height / 3); y < height; y += 3) {
    for (const u of [0, width - 1]) {
      for (let c = 0; c < 3; c++) border[c].push(data[4 * (u + y * width) + c]);
    }
  }
  const floor = border.map(values => values.sort((a, b) => a - b)[Math.floor(values.length / 2)]);
  const background = (j: number) => floor.every((v, c) => Math.abs(data[j + c] - v) < 31);
  // Only enlarge the views that actually supply colour to a surface.
  // Keep detection, silhouette fitting and view ranking at native resolution.
  const sampleColour = textureSampler(original);
  const texture = (p: Pixel) => sampleColour(p.x - x, p.y - y);
  return { project, pixel, data, w, h, background, texture, floor };
}
type Picture = ReturnType<typeof picture>;

// Register the face independently of the shirt. A player can turn their
// head, and a clear torso can still have the net directly across the eyes.
function portrait(pic: Picture, landmarks: V[], tip: V, facing: number) {
  const [left, right, ears] = landmarks.map(pic.project);
  const eyes = left.clone().lerp(right, 0.5);
  const across = left.clone().sub(right);
  const span = across.length();
  if (span < 3 || facing < 0.65 || across.x < span * 0.65) return;
  const down = new Pixel(-across.y, across.x);
  const nose = pic.project(tip).sub(eyes);
  const pitch = nose.dot(down) / span ** 2;
  if (pitch < 0.12 || pitch > 0.95) return;
  const at = (x: number, y: number) => eyes.clone().addScaledVector(across, x).addScaledVector(down, y);
  const light = (x: number, y: number) => {
    const j = pic.pixel(at(x, y));
    return (pic.data[j] + 2 * pic.data[j + 1] + pic.data[j + 2]) / 4;
  };
  let asymmetry = 0, glare = 0;
  for (let row = -4; row <= 6; row++) {
    const y = row / 6;
    const line = [-0.75, -0.4, 0, 0.4, 0.75].map(x => light(x, y));
    asymmetry += Math.abs(line[0] - line[4]) + Math.abs(line[1] - line[3]);
    if (line.filter(v => v > 185).length >= 3) glare++;
  }
  const turn = Math.abs(eyes.clone().sub(ears).dot(across)) / span ** 2;
  const eyeContrast = [-0.5, 0.5].map(x => (light(x, 0.42) + light(x, -0.4)) / 2 - light(x, 0));
  const detail = clamp(Math.min(...eyeContrast), 0, 24);
  const clarity = span * facing ** 3 * (1 + detail / 6) / (1 + turn + asymmetry / 320 + 4 * glare);
  // Trace the change from the crown into the background in eye spacings.
  let crown = 1.55, strongest = 18;
  for (let y = 1.25; y < 2.55; y += 0.1) {
    const edge = [-0.4, 0, 0.4].map(x => light(x, -y - 0.12) - light(x, -y + 0.12));
    const contrast = Math.abs(edge.sort((a, b) => a - b)[1]);
    if (contrast > strongest) { strongest = contrast; crown = y; }
  }
  return { at, clarity, crown };
}

// Locate the strongest silhouette edge on a short ray across a limb.
// A weak gradient leaves the measured joint span as the estimate.
function edge(pic: Picture, centre: Pixel, ray: Pixel) {
  const length = ray.length();
  let best = 0.11, radius = 1;
  for (let i = Math.ceil(length * 0.62); i <= length * 1.5; i++) {
    const a = pic.pixel(centre.clone().addScaledVector(ray, (i - 1) / length));
    const b = pic.pixel(centre.clone().addScaledVector(ray, (i + 1) / length));
    let contrast = 0;
    for (let c = 0; c < 3; c++) contrast += Math.abs(pic.data[a + c] - pic.data[b + c]);
    const score = contrast / 765 - 0.5 * (i / length - 1) ** 2;
    if (score > best) { best = score; radius = i / length; }
  }
  return radius;
}

// Keep the edge search close to the anatomy between measured joints.
// The two sides share a profile, but are measured independently.
function contour(index: number, t: number) {
  const bump = (centre: number, spread: number) => Math.exp(-(((t - centre) / spread) ** 2));
  const kind = index >= 10 ? index - 6 : index;
  switch (kind) {
    case 0: return 1 + 0.08 * bump(0.25, 0.16) - 0.21 * MathUtils.smoothstep(t, 0.65, 0.94);
    case 2: return 1 + 0.075 * bump(0.12, 0.09) + 0.04 * bump(0.26, 0.19) - 0.055 * bump(0.7, 0.15);
    case 3: return 1 - 0.38 * MathUtils.smoothstep(t, 0.43, 1);
    case 4: return 1 + 0.12 * bump(0.23, 0.17) - 0.08 * bump(0.79, 0.13);
    case 5: return 0.87 + 0.16 * bump(0.32, 0.21);
    case 7: return 1 + 0.1 * bump(0.31, 0.27) - 0.08 * bump(0.8, 0.1);
    case 8: return 0.9 + 0.29 * bump(0.38, 0.19) - 0.13 * bump(0.8, 0.14);
    case 9: return 0.92 + 0.15 * bump(0.73, 0.16);
    default: return 1;
  }
}

function sample(part: Segment, index: number, pic: Picture, cam: Camera, quality: number, tip: V) {
  const { a, b, axis, left, front, rows, depth } = part;
  const centre = mix(a, b);
  const view = diff(cam.eye, centre).normalize();
  const x = left.dot(view), z = front.dot(view);
  const side = axis.clone().cross(view).normalize();
  const ratio = Math.hypot(side.dot(left), depth * side.dot(front));
  const span = pic.project(a).distanceTo(pic.project(b));
  if (span < 3 || ratio < 0.1) return;
  const line = pic.project(centre);
  if (line.x < 0 || line.y < 0 || line.x >= pic.w || line.y >= pic.h) return;
  const slices = Array.from({ length: rows }, (_, i) => {
    const t = i / (rows - 1);
    const cap = index === 0 ? (t < 0.5 ? 0.23 : 0.4) : index === 2 ? (t < 0.5 ? 0.13 : 0.065) : 0.14;
    const taper = Math.min(1, Math.min(t, 1 - t) / cap);
    const r = MathUtils.lerp(part.r0, part.r1, t) * contour(index, t) * Math.sqrt(taper * (2 - taper));
    const at = mix(a, b, t);
    const mid = pic.project(at);
    const ray = pic.project(at.clone().addScaledVector(side, r * ratio)).sub(mid);
    const l = edge(pic, mid, ray), h = edge(pic, mid, ray.clone().negate());
    return { at, r: r * (l + h) / 2, shift: ray.multiplyScalar((l - h) / 2), r0: r };
  });
  return { pic, x, z, slices, part, index, tip, quality: quality * (1 - Math.abs(axis.dot(view)) * 0.65) };
}
type Sample = NonNullable<ReturnType<typeof sample>>;
type Surface = { radii: number[]; depth: number; rgb: Float32Array; nose?: { reach: number; t: number }; hair?: number; crown?: number; face?: Layout; mouth?: number; hem?: number;
  /** Where the head carries hair volume, per vertex, and how thick it is in metres. */
  scalp?: Float32Array; thick?: number };
export type Capture = { ms: number; views: number; faces: number; restored: boolean; surfaces: Surface[]; head?: Layout;
  /** The hall's light, divided out of the surfaces' colours. The replay puts it back. */
  light?: Light };

// Wrap the clearest observed views around an elliptical section. Use adjacent
// observed colours for unseen angles, never paint a second face on the back.
function surface(samples: Sample[], portraitView?: { face: NonNullable<ReturnType<typeof portrait>>; sample: Sample }): Surface {
  const { rows } = samples[0].part;
  const index = samples[0].index;
  const broad = index === 0 || index === 2 || index === 3;
  const medianOf = (values: number[]) => values.sort((a, b) => a - b)[Math.floor(values.length / 2)];
  const faceOn = samples.filter(s => Math.abs(s.z) > 0.75);
  const sideOn = samples.filter(s => Math.abs(s.x) > 0.75);
  const widths = (views: Sample[]) => Array.from({ length: rows }, (_, i) => medianOf(views.map(s => s.slices[i].r)));
  const raw = widths(broad && faceOn.length >= 5 ? faceOn : samples);
  // A side ray can hit the floor or the net outside the head. Bound that
  // estimate with the ear span in the frontal views.
  if (index === 0 && faceOn.length >= 5) {
    const span = medianOf(faceOn.map(s => s.part.r0));
    for (let i = 0; i < rows; i++) raw[i] = Math.min(raw[i], span * contour(0, i / (rows - 1)));
  }
  let depth = samples[0].part.depth;
  if (faceOn.length > 1 && sideOn.length > 1) {
    const front = widths(faceOn);
    const ratios = widths(sideOn).slice(1, -1).map((r, i) => r / front[i + 1]);
    depth *= clamp(medianOf(ratios), 0.8, 1.25);
  }
  const radii = raw.map((r, i) => {
    if (!i || i === rows - 1) return 0;
    const window = raw.slice(Math.max(0, i - 2), i + 3);
    return window.reduce((a, b) => a + b, r) / (window.length + 1);
  });
  // Where a hand crosses another player or a projected joint misses by a
  // few pixels, prefer colours seen repeatedly at that point on the limb.
  const typical = raw.map((_, i) => {
    const pixels = samples.map(({ pic, slices }) => {
      const { at, shift } = slices[i];
      const j = pic.pixel(pic.project(at).add(shift));
      return pic.data.subarray(j, j + 3);
    });
    return [0, 1, 2].map(c => medianOf(pixels.map(p => p[c])));
  });
  const rgb = new Float32Array(around * rows * 3);
  const colour = new Color();
  for (let k = 0; k < around; k++) {
    const x = Math.sin(angle(k)), z = Math.cos(angle(k));
    const ranked = samples.map(s => {
      const facing = x * s.x + z * s.z;
      // Keep a continuous view across the face and across any shirt lettering.
      const score = s.quality * (1.01 + facing) ** 2 * (broad ? (1.1 + Math.sign(z) * s.z) ** 4 : 1);
      return { s, facing, score };
    }).sort((a, b) => b.score - a.score);
    const frontal = portraitView && z > 0.28 ? portraitView : undefined;
    const chosen = frontal ? { s: frontal.sample, score: 1, facing: z } : ranked[0];
    const other = ranked[1];
    const blend = other && !broad ? 0.5 * MathUtils.smoothstep(other.score / chosen.score, 0.8, 1) : 0;
    function paint({ s, facing }: typeof chosen, weight: number) {
      const { part, pic } = s;
      const offset = part.left.clone().multiplyScalar(x).addScaledVector(part.front, z * depth);
      // A sector with no direct view borrows the nearest visible rim.
      if (facing < 0) {
        const side = part.left.clone().multiplyScalar(s.z).addScaledVector(part.front, -s.x).normalize();
        offset.copy(side).multiplyScalar(x * s.z - z * s.x >= 0 ? 1 : -1);
      }
      s.slices.forEach(({ at, r, shift, r0 }, i) => {
        const size = broad ? r0 * (index === 0 ? 0.78 : 0.94) : r * 0.71;
        const centre = pic.project(at);
        const p = pic.project(at.clone().addScaledVector(offset, size));
        if (frontal) {
          const t = i / (rows - 1);
          const y = t < 0.51 ? (t / 0.51 - 1) * frontal.face.crown * 0.92 : (t - 0.51) * 2.95;
          p.copy(frontal.face.at(x * 1.15, y));
        } else if (index === 0 && s.z > 0.7 && z > 0) {
          // Anchor the front to the measured nose. Projecting a round skull
          // directly onto a tilted face stretches the eyes around the sides.
          const down = pic.project(part.b).sub(pic.project(part.a));
          const across = new Pixel(down.y, -down.x).normalize();
          if (across.dot(pic.project(at.clone().add(part.left)).sub(centre)) < 0) across.negate();
          p.copy(pic.project(s.tip)).addScaledVector(down, i / (rows - 1) - 0.56)
            .addScaledVector(across, x * down.length() * 0.39);
        } else if (index === 2) {
          p.lerp(pic.project(at.clone().addScaledVector(part.left, x * size)), 0.8);
        } else if (!broad) p.addScaledVector(shift, 0.65);
        let j = pic.pixel(p);
        if (pic.background(j)) {
          for (let step = 0; step < 5 && pic.background(j); step++) {
            p.lerp(centre, 0.38);
            j = pic.pixel(p);
          }
        }
        const median = typical[i];
        const difference = Math.max(...median.map((v, c) => Math.abs(v - pic.data[j + c])));
        const unseen = 1 - MathUtils.smoothstep(facing, 0, 0.42);
        const reject = index === 0 && !frontal ? Math.max(unseen, MathUtils.smoothstep(difference, 32, 72))
          : index === 8 || index === 14 || index === 5 || index === 11 ? Math.max(unseen, 0.64)
          : index === 9 || index === 15 ? Math.max(0.72, unseen)
          : index === 0 && i < rows * 0.28 ? Math.max(unseen, MathUtils.smoothstep(difference, 30, 75))
          : index === 2 ? Math.max(unseen, MathUtils.smoothstep(Math.abs(x), 0.62, 0.92) * MathUtils.smoothstep(difference, 18, 50))
          : broad ? unseen : Math.max(unseen, MathUtils.smoothstep(difference, 18, 64));
        const texel = pic.texture(p);
        const channel = (c: number) => MathUtils.lerp(texel[c], median[c], reject) / 255;
        colour.setRGB(channel(0), channel(1), channel(2), SRGBColorSpace);
        const base = (i * around + k) * 3;
        rgb[base] += colour.r * weight;
        rgb[base + 1] += colour.g * weight;
        rgb[base + 2] += colour.b * weight;
      });
    }
    paint(chosen, 1 - blend);
    if (blend) paint(other, blend);
  }
  // Soften seams where neighbouring vertices use different source frames.
  const smooth = rgb.slice();
  for (let i = 0; i < rows; i++) {
    for (let k = 0; k < around; k++) {
      for (let c = 0; c < 3; c++) {
        const j = (i * around + k) * 3 + c;
        const a = j - 3 + (k === 0 ? around * 3 : 0);
        const b = j + 3 - (k === around - 1 ? around * 3 : 0);
        const previous = i ? j - around * 3 : j;
        const next = i < rows - 1 ? j + around * 3 : j;
        const weight = index === 2 || index === 0 ? 16 : 4;
        smooth[j] = (weight * rgb[j] + rgb[a] + rgb[b] + rgb[previous] + rgb[next]) / (weight + 4);
      }
    }
  }
  if (index === 0) {
    // How far the crown colour continues down either side of the face.
    // A short haircut leaves the jaw and the back of the neck exposed.
    const lengths = samples.filter(s => s.z > 0.75).map(({ pic, slices, part }) => {
      const colour = (p: V) => {
        const j = pic.pixel(pic.project(p));
        return pic.data.subarray(j, j + 3);
      };
      const crown = colour(slices[Math.floor(rows * 0.24)].at);
      let length = 0;
      for (let i = Math.floor(rows * 0.5); i < rows; i++) {
        const sides = [-1, 1].map(sign => colour(slices[i].at.clone().addScaledVector(part.left, sign * part.r0 * 0.75)));
        if (sides.every(c => c.every((v, k) => Math.abs(v - crown[k]) < 40))) length = i / rows;
      }
      return length;
    });
    const hair = lengths.length ? MathUtils.smoothstep(medianOf(lengths), 0.55, 0.9) : 0;
    // Near the collar a side view often picks up the jersey. Extend the
    // observed strand colour down the sides where we measured long hair.
    for (let k = 0; k < around; k++) {
      const side = 1 - MathUtils.smoothstep(Math.cos(angle(k)), 0.1, 0.7);
      const from = Math.floor(rows * 0.48);
      for (let i = from + 1; i < rows; i++) {
        const weight = side * hair * MathUtils.smoothstep(i / rows, 0.48, 0.75);
        for (let c = 0; c < 3; c++) {
          const j = (i * around + k) * 3 + c;
          smooth[j] = MathUtils.lerp(smooth[j], smooth[(from * around + k) * 3 + c], weight);
        }
      }
    }
    return { radii, depth: clamp(depth, 0.91, 1.12), rgb: smooth, hair, crown: portraitView?.face.crown };
  }
  if (index === 4 || index === 10 || index === 7 || index === 13) {
    // The centreline is behind the fabric. Use pixels from the visible
    // surface to avoid shifting the hem down a leg in overhead footage.
    const visible = raw.map((r, i) => [0, 1, 2].map(c => medianOf(samples.map(s => {
      const { at } = s.slices[i];
      const outward = s.part.left.clone().multiplyScalar(s.x).addScaledVector(s.part.front, s.z).normalize();
      const pixel = s.pic.pixel(s.pic.project(at.clone().addScaledVector(outward, r * 0.85)));
      return s.pic.data[pixel + c];
    }))));
    const hem = fitClothing(index === 4 || index === 10, visible, radii, smooth);
    return { radii, depth, rgb: smooth, hem: hem === undefined ? undefined : hem / (rows - 1) };
  }
  return { radii, depth, rgb: smooth };
}

// Locate the fabric-to-skin transition in the median colours along a limb.
// Preserve a distinct cuff instead of tapering the cloth into the joint.
function fitClothing(sleeve: boolean, typical: number[][], radii: number[], rgb: Float32Array): number | undefined {
  const n = radii.length;
  let hem = 0, contrast = 18;
  for (let i = Math.round(n * (sleeve ? 0.24 : 0.45)); i < n * (sleeve ? 0.67 : 0.89); i++) {
    const change = Math.hypot(...typical[i].map((_, c) => typical[i + 2][c] - typical[i - 2][c]));
    if (change > contrast) { contrast = change; hem = i; }
  }
  if (!hem) return undefined;
  const mid = Math.round(hem * 0.55);
  const base = radii[mid];
  for (let i = 1; i < hem; i++) {
    const t = i / hem;
    const fit = sleeve ? 0.94 + 0.12 * t : 1.08 + 0.025 * t;
    const cap = MathUtils.smoothstep(t, 0, sleeve ? 0.48 : 0.28);
    radii[i] = MathUtils.lerp(radii[i] * (sleeve ? 1 : 0.62), base * fit, cap);
  }
  // Fill the top of the shorts with cloth from just below the waistband.
  // Those rows project onto the shirt when seen from above.
  const stride = around * 3;
  for (let i = 0; i < n; i++) {
    const from = (sleeve && i > mid && i < hem) || (!sleeve && i < mid / 2) ? mid
      : Math.abs(i - hem) <= 2 ? (i < hem ? hem - 3 : Math.min(n - 1, hem + 3)) : i;
    if (from !== i) rgb.copyWithin(i * stride, from * stride, (from + 1) * stride);
  }
  return hem;
}

// Keep both legs of the shorts and the waistband in the same fabric.
// The inner thighs often sample the court between the player's feet.
function joinShorts(surfaces: Surface[]) {
  const legs = [surfaces[7], surfaces[13]];
  const fabric = [0, 1, 2].map(c => {
    const colours = legs.flatMap(s => Array.from({ length: around }, (_, k) =>
      s.rgb[3 * (Math.floor(s.radii.length * 0.4) * around + k) + c]));
    return colours.sort((a, b) => a - b)[around];
  });
  for (const part of [surfaces[3], ...legs]) {
    for (let i = 0; i < part.rgb.length; i++) {
      const t = i / part.rgb.length;
      const mix = part === surfaces[3] ? 0.88 : 0.75 * (1 - MathUtils.smoothstep(t, 0.35, 0.65));
      part.rgb[i] = MathUtils.lerp(part.rgb[i], fabric[i % 3], mix);
    }
  }
}

// Around the collar, the same camera ray can meet the chin, neck or shirt
// in different poses. Extend the cloth seen just below the shoulders over
// that join. At the sides, suppress only outliers near the silhouette.
function finishShirt(shirt: Surface) {
  const { rgb, radii } = shirt;
  const band = rgb.subarray(3 * around * Math.floor(radii.length * 0.22), 3 * around * Math.floor(radii.length * 0.38));
  const fabric = [0, 1, 2].map(c => {
    const values = band.filter((_, j) => j % 3 === c).sort();
    return values[values.length >> 1];
  });
  for (let i = 0; i < radii.length; i++) {
    const t = i / (radii.length - 1);
    const collar = 1 - MathUtils.smoothstep(t, 0.09, 0.2);
    for (let k = 0; k < around; k++) {
      const j = 3 * (i * around + k);
      const diff = Math.max(...fabric.map((v, c) => Math.abs(v - rgb[j + c]) / (v + 0.02)));
      const side = MathUtils.smoothstep(Math.abs(Math.sin(angle(k))), 0.48, 0.74);
      const weight = Math.max(collar, side * MathUtils.smoothstep(diff, 0.12, 0.48));
      const seam = 1 - 0.3 * Math.exp(-(((t - 0.022) / 0.016) ** 2));
      for (let c = 0; c < 3; c++) rgb[j + c] = MathUtils.lerp(rgb[j + c], fabric[c] * seam, weight);
    }
  }
}

// Texels near a silhouette mix in what is behind or below them: the court,
// and at a hem the skin of the limb. Model each colour as the garment's own
// fabric, shaded, plus shares of the floor and of skin, and remove those
// shares. Detail in any other direction, such as a number or a stripe, stays.
// Bare skin is compared with its own rows, and with the floor only.
function unbleed(surfaces: Surface[], floor: number[]) {
  const middle = (v: number[]) => v.sort((a, b) => a - b)[Math.floor(v.length / 2)];
  const pool = (part: Surface, from: number, to: number) => {
    const rows = part.radii.length, count = part.rgb.length / (3 * rows);
    return [0, 1, 2].map(c => {
      const values = [];
      for (let i = Math.floor(from * (rows - 1)); i <= to * (rows - 1); i++) {
        for (let k = 0; k < count; k++) values.push(part.rgb[3 * (i * count + k) + c]);
      }
      return middle(values);
    });
  };
  const skin = [0, 1, 2].map(c => (pool(surfaces[5], 0.3, 0.7)[c] + pool(surfaces[11], 0.3, 0.7)[c]) / 2);
  const shirt = pool(surfaces[2], 0.22, 0.38), shorts = pool(surfaces[3], 0.2, 0.8);
  const unmix = (part: Surface, rows: [number, number], reference: (i: number) => number[], others: number[][]) => {
    const n = part.radii.length, count = part.rgb.length / (3 * n);
    for (let i = Math.round(rows[0] * (n - 1)); i <= rows[1] * (n - 1); i++) {
      const basis = [reference(i), ...others];
      const solve = shares(basis);
      if (!solve) continue;
      for (let k = 0; k < count; k++) {
        const j = 3 * (i * count + k);
        const c = [part.rgb[j], part.rgb[j + 1], part.rgb[j + 2]];
        const x = solve(c).slice(1).map(a => clamp(a - 0.02, 0, 0.75));
        const kept = Math.max(0.25, 1 - x.reduce((a, b) => a + b, 0));
        for (let ch = 0; ch < 3; ch++) {
          const removed = x.reduce((a, share, o) => a + share * others[o][ch], 0);
          part.rgb[j + ch] = Math.max(0, (c[ch] - removed) / kept);
        }
      }
    }
  };
  unmix(surfaces[2], [0, 1], () => shirt, [floor, skin]);
  unmix(surfaces[3], [0, 1], () => shorts, [floor, skin]);
  for (const [index, fabric] of [[4, shirt], [10, shirt], [7, shorts], [13, shorts]] as const) {
    const part = surfaces[index];
    if (part.hem === undefined) continue;
    unmix(part, [0, part.hem], () => fabric, [floor, skin]);
    // Right at the hem the camera ray often lands on the shadowed limb.
    // Keep the fabric's hue there and only its shading.
    const n = part.radii.length, count = part.rgb.length / (3 * n), hem = Math.round(part.hem * (n - 1));
    const light = luma(fabric);
    for (let i = Math.max(0, hem - 6); i <= hem; i++) {
      const w = MathUtils.smoothstep(i, hem - 6, hem - 3);
      for (let k = 0; k < count; k++) {
        const j = 3 * (i * count + k);
        const shade = clamp(luma([part.rgb[j], part.rgb[j + 1], part.rgb[j + 2]]) / Math.max(light, 1e-4), 0.3, 1.4);
        for (let c = 0; c < 3; c++) part.rgb[j + c] = MathUtils.lerp(part.rgb[j + c], fabric[c] * shade, w);
      }
    }
  }
  smoothCloth(surfaces[2], [0, 1], shirt);
  smoothCloth(surfaces[3], [0, 1], shorts);
  for (const [index, fabric] of [[4, shirt], [10, shirt], [7, shorts], [13, shorts]] as const) {
    if (surfaces[index].hem !== undefined) smoothCloth(surfaces[index], [0, surfaces[index].hem!], fabric);
  }
  // A sleeve close to the shirt's colour is the same fabric, seen from
  // fewer and more oblique views. Match it to the shirt. Contrasting
  // sleeves keep their own colour.
  for (const index of [4, 10]) {
    const part = surfaces[index];
    if (part.hem === undefined) continue;
    const sleeve = pool(part, 0.05, part.hem * 0.85);
    const off = Math.hypot(...[0, 1, 2].map(c => sleeve[c] - shirt[c])) / (luma(shirt) + 0.02);
    const w = 0.8 * (1 - MathUtils.smoothstep(off, 0.3, 0.55));
    if (w <= 0) continue;
    const gain = [0, 1, 2].map(c => MathUtils.lerp(1, clamp(shirt[c] / Math.max(sleeve[c], 1e-4), 0.5, 2), w));
    const n = part.radii.length, count = part.rgb.length / (3 * n), hem = Math.round(part.hem * (n - 1));
    for (let i = 0; i <= hem; i++) {
      const fade = 1 - MathUtils.smoothstep(i, hem - 2, hem);
      for (let k = 0; k < count; k++) {
        for (let c = 0; c < 3; c++) part.rgb[3 * (i * count + k) + c] *= MathUtils.lerp(1, gain[c], fade);
      }
    }
  }
  for (const index of [4, 5, 7, 8, 10, 11, 13, 14]) {
    const part = surfaces[index], n = part.radii.length, count = part.rgb.length / (3 * n);
    const typical = (i: number) => [0, 1, 2].map(c => {
      const values = [];
      for (let r = Math.max(0, i - 3); r <= Math.min(n - 1, i + 3); r++) {
        for (let k = 0; k < count; k++) values.push(part.rgb[3 * (r * count + k) + c]);
      }
      return middle(values);
    });
    const bare: [number, number] = [part.hem === undefined ? 0 : part.hem + 3 / n, 1];
    unmix(part, bare, typical, [floor]);
    // One person's skin is one colour under the same light. Pull moderate
    // departures in hue back to the limb's own skin, keeping the shading.
    // A knee sleeve, tape or a tattoo departs further and stays.
    const own = pool(part, bare[0], bare[1]);
    const light = Math.max(luma(own), 1e-4);
    for (let i = Math.round(bare[0] * (n - 1)); i < n; i++) {
      for (let k = 0; k < count; k++) {
        const j = 3 * (i * count + k);
        const c = [part.rgb[j], part.rgb[j + 1], part.rgb[j + 2]];
        const s = luma(c) / light;
        if (s <= 0.01) continue;
        const off = Math.hypot(...[0, 1, 2].map(ch => c[ch] / s - own[ch])) / light;
        const w = 0.75 * (1 - MathUtils.smoothstep(off, 0.35, 0.7));
        for (let ch = 0; ch < 3; ch++) part.rgb[j + ch] = MathUtils.lerp(c[ch], own[ch] * s, w);
      }
    }
  }
}

// At 20 to 60 pixels across, blotches in plain fabric are sampling noise,
// not folds. Where a texel has the fabric's hue, give it the local average
// shading and keep its hue. Prints and numbers, in other hues, are untouched.
function smoothCloth(part: Surface, rows: [number, number], fabric: number[]) {
  const n = part.radii.length, count = part.rgb.length / (3 * n);
  const from = Math.round(rows[0] * (n - 1)), to = Math.round(rows[1] * (n - 1));
  if (to - from < 2) return;
  const light = Math.max(luma(fabric), 1e-4);
  const at = (i: number, k: number) => 3 * (i * count + ((k % count) + count) % count);
  const shade = new Float32Array(n * count);
  for (let i = from; i <= to; i++) {
    for (let k = 0; k < count; k++) {
      const j = at(i, k);
      shade[i * count + k] = luma([part.rgb[j], part.rgb[j + 1], part.rgb[j + 2]]) / light;
    }
  }
  const blur = shade.slice();
  const reach = Math.max(2, Math.round(count / 24));
  for (let i = from; i <= to; i++) {
    for (let k = 0; k < count; k++) {
      let sum = 0, weight = 0;
      for (let r = Math.max(from, i - 2); r <= Math.min(to, i + 2); r++) {
        for (let d = -reach; d <= reach; d++) { sum += shade[r * count + ((k + d) % count + count) % count]; weight++; }
      }
      blur[i * count + k] = sum / weight;
    }
  }
  for (let i = from; i <= to; i++) {
    for (let k = 0; k < count; k++) {
      const j = at(i, k), s = shade[i * count + k];
      if (s <= 0.001) continue;
      // Distance from the fabric's hue at the same brightness.
      const off = Math.hypot(...[0, 1, 2].map(c => part.rgb[j + c] / s - fabric[c])) / (light + 0.02);
      const w = 0.85 * (1 - MathUtils.smoothstep(off, 0.25, 0.6));
      const gain = MathUtils.lerp(1, blur[i * count + k] / s, w);
      for (let c = 0; c < 3; c++) part.rgb[j + c] *= gain;
    }
  }
}

// Non-negative least-squares shares of each basis colour. The first, the
// surface's own colour, is always used. Try each set of the others and keep
// the closest fit with no negative share. Pairs too alike are skipped.
function shares(basis: number[][]) {
  const dot = (a: number[], b: number[]) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const sets: { use: number[]; inverse: number[][] }[] = [];
  for (let mask = 0; mask < 1 << (basis.length - 1); mask++) {
    const use = [0, ...basis.slice(1).map((_, i) => i + 1).filter(i => mask & (1 << (i - 1)))];
    const gram = use.map(a => use.map(b => dot(basis[a], basis[b])));
    const n = use.length;
    const det = n === 1 ? gram[0][0] : n === 2 ? gram[0][0] * gram[1][1] - gram[0][1] ** 2
      : gram[0][0] * (gram[1][1] * gram[2][2] - gram[1][2] ** 2) - gram[0][1] * (gram[0][1] * gram[2][2] - gram[1][2] * gram[0][2])
        + gram[0][2] * (gram[0][1] * gram[1][2] - gram[1][1] * gram[0][2]);
    const scale = gram.reduce((p, row, i) => p * row[i], 1);
    if (!(scale > 0) || det < (n === 1 ? 0 : n === 2 ? 0.02 : 0.002) * scale) continue;
    const inverse = n === 1 ? [[1 / det]] : n === 2
      ? [[gram[1][1] / det, -gram[0][1] / det], [-gram[0][1] / det, gram[0][0] / det]]
      : [0, 1, 2].map(i => [0, 1, 2].map(j => {
        const m = (r: number, c: number) => gram[(j + 1 + r) % 3][(i + 1 + c) % 3];
        return (m(0, 0) * m(1, 1) - m(0, 1) * m(1, 0)) / det;
      }));
    sets.push({ use, inverse });
  }
  if (!sets.length) return undefined;
  return (c: number[]) => {
    let best = basis.map(() => 0), error = Infinity;
    for (const { use, inverse } of sets) {
      const b = use.map(i => dot(basis[i], c));
      const x = inverse.map(row => row.reduce((a, v, j) => a + v * b[j], 0));
      if (x.some(v => v < 0)) continue;
      const fit = [0, 1, 2].map(ch => c[ch] - use.reduce((a, i, n) => a + x[n] * basis[i][ch], 0));
      const e = dot(fit, fit);
      if (e < error) { error = e; best = basis.map((_, i) => { const n = use.indexOf(i); return n < 0 ? 0 : x[n]; }); }
    }
    return best;
  };
}

/** The light falling on upright surfaces in the hall, as the camera saw it: the
 *  colour a white shirt takes on, and what even black cloth still shows. sRGB. */
export type Light = { white: RGB; black: RGB; shadeGain?: RGB };
type RGB = [number, number, number];
const linear = (v: number) => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
const encode = (v: number) => Math.round(255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055));
const luma = (c: number[]) => 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];

// Light reaching the side of a player is not the light on the court lines: much
// of it comes back off the wooden floor, warmer. Most kit is white, black, grey
// or navy, so the median colour of everyone's kit gives its tint. Its brightness
// follows the floor's: in the halls measured, a white shirt was 0.83 and 0.86
// times as bright as the floor around it.
export function hallLight(kits: RGB[], floor?: RGB): Light | undefined {
  const seen = kits.map(c => c.map(linear)).filter(c => c[0] > 0.004 && luma(c) > 0.002);
  if (seen.length < 4 && !floor) return;
  const median = (v: number[]) => v.sort((a, b) => a - b)[Math.floor(v.length / 2)];
  let tint: number[];
  if (seen.length >= 4) tint = [1, median(seen.map(c => c[1] / c[0])), median(seen.map(c => c[2] / c[0]))];
  else {
    // A wooden floor, made neutral by the offset measured between it and white kit.
    const f = floor!.map(linear);
    if (f[0] < 0.01) return;
    tint = [1, Math.min(1.1, 1.29 * f[1] / f[0]), Math.min(1.1, 2.55 * f[2] / f[0])];
  }
  const bright = seen.map(luma).sort((a, b) => b - a);
  const fromKit = bright.length >= 4 ? bright[Math.floor(bright.length * 0.05)] : 0;
  const fromFloor = floor ? 0.85 * luma(floor.map(linear)) : 0;
  // Without anyone in light kit the brightest is grey or coloured: trust the floor.
  const level = fromFloor ? (fromKit > fromFloor * 0.7 && fromKit < fromFloor * 1.3 ? fromKit : fromFloor) : fromKit;
  const white = tint.map(t => Math.min(1, t * level / luma(tint)));
  // Black cloth reflects about a twentieth of what white does. Anything the
  // darkest kit shows above that is glare and the floor's colour bleeding in.
  const darkest = seen.reduce((a, b) => luma(b) < luma(a) ? b : a, white);
  const black = white.map((w, c) => encode(clamp(darkest[c] - 0.05 * w, 0, 0.04 * w)));
  // Mid-tones can carry more of the floor's reflected colour than white.
  // Require several observations and limit the influence of coloured kits.
  const mid = seen.filter(c => luma(c) > level * 0.1 && luma(c) < level * 0.4);
  const shadeGain = mid.length >= 8 ? tint.map((t, i) =>
    clamp(t / Math.max(0.05, median(mid.map(c => c[i] / c[0]))), 0.8, 1.45)) as RGB : undefined;
  return { white: white.map(encode) as RGB, black: black as RGB, shadeGain };
}

// Divide out the hall's light: a white shirt becomes 0.8, black cloth 0.04.
// The hall's lights in the replay then shade the true colours again.
function albedo(surfaces: Surface[], light: Light) {
  const white = light.white.map(linear), black = light.black.map(linear);
  const gain = white.map((w, c) => 0.8 / Math.max(0.001, w - black[c]));
  const level = Math.max(0.001, luma(white));
  for (const { rgb } of surfaces) {
    // Decide exposure once per surface. Adjusting each pixel separately
    // can flatten a face or turn a highlight into a dark band.
    const peaks = [];
    for (let i = 0; i < rgb.length; i += 3 * 7) {
      peaks.push(Math.max(gain[0] * rgb[i], gain[1] * rgb[i + 1], gain[2] * rgb[i + 2]));
    }
    const peak = peaks.sort((a, b) => a - b)[peaks.length >> 1];
    const exposure = MathUtils.lerp(1.35, 1, MathUtils.smoothstep(peak, 0.35, 0.55));
    for (let i = 0; i < rgb.length; i += 3) {
      // Keep black and white fixed. Lift intermediate tones that the
      // original lighting shaded once and the replay will shade again.
      const y = (rgb[i] * 0.2126 + rgb[i + 1] * 0.7152 + rgb[i + 2] * 0.0722) / level;
      const shade = MathUtils.smoothstep(y, 0.045, 0.18) * (1 - MathUtils.smoothstep(y, 0.35, 0.88));
      for (let c = 0; c < 3; c++) {
        const factor = MathUtils.lerp(1, exposure * (light.shadeGain?.[c] ?? 1), shade);
        rgb[i + c] = clamp(gain[c] * (rgb[i + c] - black[c]) * factor, 0.004, 0.95);
      }
    }
  }
}

// Camera shading is already present in the sampled colours. Restore some
// midtone detail before the virtual hall lights illuminate them again.
function balance(surfaces: Surface[]) {
  const dark = [0, 1, 2].map(c => {
    const values = surfaces.flatMap(s => {
      const stride = s.rgb.length / s.radii.length;
      return s.radii.map((_, i) => s.rgb[i * stride + c]);
    });
    return values.sort((a, b) => a - b)[Math.floor(values.length * 0.12)];
  });
  const neutral = (dark[0] + dark[1] + dark[2]) / 3;
  const gain = dark.map(v => clamp((neutral + 0.005) / (v + 0.005), 0.8, 1.4));
  for (const { rgb } of surfaces) {
    for (let i = 0; i < rgb.length; i++) {
      const v = rgb[i] * gain[i % 3];
      rgb[i] = 1.65 * v / (1 + 0.65 * v);
    }
  }
}

// How far each ring of the head is raised to make room for the hair: the
// top reaches the crown measured in the frontal views (see portrait).
function lift(surface: Surface, t: number) {
  if (surface.face) return 0;
  const crown = surface.crown ? clamp(surface.crown / 1.5, 0.95, 1.42) - 1 : 0;
  return crown * Math.max(0, 0.52 - t);
}

// Project the restored or fused face onto the front of the head at its own
// size. The measured chin and crown share the same eye plane as the mesh.
//
// The rest of the head is seen at 15 to 20 pixels, mostly from above and
// against the floor, so its sampled colours carry the court and the net. It
// is painted instead in two colours measured from the footage: hair above a
// hairline (the face's own at the front, down to the ears at the sides and
// the nape at the back) and skin below, keeping a little of the measured shading.
function applyFace(head: Surface, neck: Surface, face: NonNullable<ReturnType<typeof fuseFaces>>, layout: Layout) {
  const { points } = face;
  const { span, above, drop } = layout;
  const length = above + drop;
  head.face = layout;
  head.crown = above / span;
  const rows = head.radii.length;
  const down = (t: number) => (t * length - above) / span;
  const row = (i: number) => (above + points[i][1] * span) / length;
  head.mouth = row(62);
  if (head.nose) head.nose.t = row(30);
  const radii = head.radii;
  // Side rays include ears and sometimes the court behind them. Use the
  // measured temples for the skull and the paired jaw landmarks below.
  const temple = span * clamp(face.radius(0), 1, 1.35);
  const centre = radii[Math.round(above / length * (rows - 1))];
  const scale = clamp(temple / Math.max(centre, 0.001), 0.75, 1.1);
  for (let i = 0; i < rows; i++) {
    const v = down(i / (rows - 1));
    const outline = radii[i] * MathUtils.lerp(scale, 1, 0.35 + 0.25 * MathUtils.smoothstep(-v, 0, 1.25));
    const jaw = span * clamp(face.radius(v), 0, 1.35);
    radii[i] = MathUtils.lerp(outline, jaw, 0.85 * MathUtils.smoothstep(v, -0.25, 0.5));
  }
  radii[rows - 1] = 0;
  const colour = new Color();
  const toLinear = (rgb: number[]) => colour.setRGB(rgb[0] / 255, rgb[1] / 255, rgb[2] / 255, SRGBColorSpace).toArray();
  const middle = (v: number[]) => v.sort((a, b) => a - b)[Math.floor(v.length / 2)];
  const pool = (list: number[][]) => [0, 1, 2].map(c => middle(list.map(p => p[c])));
  const cheeks = [];
  for (const u of [-0.7, -0.5, 0.5, 0.7]) {
    for (const v of [0.3, 0.5, 0.7]) {
      const rgb = face.colour(u, v);
      if (rgb) cheeks.push(toLinear(rgb));
    }
  }
  // Hair: the darker part of what was seen on top of the head and above the face.
  const top = [];
  for (let i = 1; i < rows * 0.25; i++) {
    for (let k = 0; k < around; k++) top.push([...head.rgb.subarray(3 * (i * around + k), 3 * (i * around + k) + 3)]);
  }
  const patch = [];
  for (let u = -0.75; u <= 0.75; u += 0.25) {
    for (const v of [-1.8, -1.65, -1.5]) {
      const rgb = face.colour(u, v);
      if (rgb) patch.push(toLinear(rgb));
    }
  }
  top.sort((a, b) => luma(a) - luma(b));
  const skin = cheeks.length >= 4 ? pool(cheeks) : undefined;
  const strands = pool(top.slice(0, Math.ceil(top.length * 0.35)));
  const upper = patch.length >= 8 ? pool(patch) : strands;
  // A continuous headband or lighter hair can extend above the portrait.
  // A low-contrast match to skin at the sides is poor evidence of length.
  const cover = face.restored && luma(upper) > 2.5 * luma(strands) && luma(upper) > 0.05;
  const lightHair = skin && luma(strands) >= 0.45 * luma(skin);
  if (lightHair || cover) head.hair = 0;
  const regular = skin && (!lightHair || (face.restored && luma(upper) < 0.8 * luma(skin)));
  const hair = lightHair && regular ? upper : strands;
  if (skin) {
    // With the chin, jersey and net so close, the neck often carries
    // stray streaks. Retain its shading within the measured skin range.
    for (let i = 0; i < neck.rgb.length; i++) {
      const c = skin[i % 3];
      neck.rgb[i] = clamp(neck.rgb[i], 0.65 * c, 1.25 * c);
    }
  }
  // The hairline at the front, going up the forehead from between the eyes.
  let front = -1.4;
  if (regular) {
    const halfway = (luma(skin) + luma(hair)) / 2;
    for (let v = -0.5; v > -2; v -= 0.05) {
      const seen = [-0.35, 0, 0.35].map(u => face.colour(u, v)).filter(c => c !== undefined);
      if (seen.length && middle(seen.map(c => luma(toLinear(c)))) < halfway) { front = v; break; }
    }
  }
  const ring = (v: number) => (above + v * span) / length;
  const sides = ring(-0.1) + 0.4 * (head.hair ?? 0), nape = ring(1.1);
  const hairline = (z: number) => z >= 0 ? MathUtils.lerp(sides, ring(front), MathUtils.smoothstep(z, 0, 1))
    : MathUtils.lerp(sides, Math.max(sides, nape), MathUtils.smoothstep(-z, 0, 1));
  // The ordinary mesh samples only about ten colours between the eyes.
  // Refine just the restored head before sampling the high-resolution patch.
  const step = face.restored ? 3 : 1, count = face.restored ? 2 * around : around;
  const source = head.rgb;
  // Interpolate squared radius near the poles so the chin and crown close
  // with a rounded end. Smooth the steps between sparse jaw landmarks.
  const area = radii.map((r, i) => !i || i === rows - 1 ? 0
    : (radii[i - 1] ** 2 + 2 * r ** 2 + radii[i + 1] ** 2) / 4);
  head.radii = Array.from({ length: (rows - 1) * step + 1 }, (_, i) => {
    const a = Math.floor(i / step);
    return Math.sqrt(MathUtils.lerp(area[a], area[Math.min(rows - 1, a + 1)], i % step / step));
  });
  head.rgb = new Float32Array(head.radii.length * count * 3);
  // The skull ends about 1.7 eye spacings above the eyes. What the crown
  // measured beyond that is hair, which the side silhouettes already
  // include but the front and back of an elliptical section do not.
  const scalp = new Float32Array(head.radii.length * count);
  head.thick = regular && !cover ? clamp(above - 1.7 * span, 0, 0.06) : 0;
  if (head.thick > 0.004) head.scalp = scalp;
  const texture = clamp(head.thick / 0.04, 0, 1);
  for (const [i, radius] of head.radii.entries()) {
    const t = i / (head.radii.length - 1), v = down(t);
    for (let k = 0; k < count; k++) {
      const theta = angle(k, count), x = Math.sin(theta), z = Math.cos(theta);
      const j = 3 * (i * count + k);
      const column = theta * around / (2 * Math.PI);
      const row = Math.floor(i / step);
      const sample = (r: number, c: number) => {
        const j = Math.floor(column);
        const at = (k: number) => source[3 * (r * around + k % around) + c];
        return MathUtils.lerp(at(j), at(j + 1), column - j);
      };
      const seen = [0, 1, 2].map(c => MathUtils.lerp(sample(row, c), sample(Math.min(row + 1, rows - 1), c), i % step / step));
      let base = seen;
      if (regular) {
        const edge = hairline(z);
        const isHair = 1 - MathUtils.smoothstep(t, edge - 0.025, edge + 0.025);
        // Hair rises over about an eye spacing from its line and lies flat
        // where it ends at the nape and around the ears.
        const ramp = 0.9 * span / length;
        scalp[i * count + k] = (1 - MathUtils.smoothstep(t, edge - ramp, edge + 0.01)) * (1 - MathUtils.smoothstep(v, -1, 0.6));
        const tone = [0, 1, 2].map(c => MathUtils.lerp(skin[c], hair[c], isHair));
        let shade = clamp(luma(seen) / Math.max(1e-4, luma(tone)), 0.9, 1.1);
        // Thick hair gathers in clumps a centimetre or two across.
        if (texture > 0 && isHair > 0) {
          const y = (1 - t) * length;
          const clumps = noise(x * 0.09 / 0.014, y / 0.014, z * 0.09 / 0.014) + 0.5 * noise(x * 0.09 / 0.006, y / 0.006, z * 0.09 / 0.006);
          shade *= 1 + 0.32 * texture * isHair * clumps;
        }
        // Use the restored hair above the forehead for fine shading only.
        // Stay inside the portrait and away from the court at its sides.
        if (face.restored && isHair > 0 && z > 0.2 && front > -1.65 && !cover) {
          const band = MathUtils.lerp(-1.84, front - 0.16, clamp(t / ring(front), 0, 1));
          const patch = face.colour(x * radius / span, band);
          if (patch) {
            const contrast = luma(toLinear(patch)) / Math.max(luma(hair), 0.001);
            shade = MathUtils.lerp(shade, clamp(contrast, 0.42, 1.3), isHair * MathUtils.smoothstep(z, 0.2, 0.75));
          }
        }
        base = tone.map(c => c * shade);
        if (cover && v < -0.55) {
          const band = face.colour(x * radius / span, Math.max(v, -1.8));
          if (band) {
            const tint = toLinear(band);
            const w = MathUtils.smoothstep(z, 0, 0.6) * MathUtils.smoothstep(-v, 0.55, 0.9) * MathUtils.smoothstep(t, 0, 0.12);
            base = base.map((c, i) => MathUtils.lerp(c, tint[i], w));
          }
        }
      }
      let weight = 0, rgb: number[] | undefined;
      if (z > 0.05) {
        const u = x * radius / span;
        weight = face.inside(u, v) * MathUtils.smoothstep(z, 0.05, 0.3);
        if (weight > 0) rgb = face.colour(u, v);
      }
      const shown = rgb ? toLinear(rgb) : base;
      if (!rgb) weight = 0;
      for (let c = 0; c < 3; c++) head.rgb[j + c] = MathUtils.lerp(base[c], shown[c], weight);
    }
  }
}

// Smooth value noise in -1 to 1, for texture that the footage cannot
// resolve but that every surface of its kind has.
function noise(x: number, y: number, z: number) {
  const hash = (i: number, j: number, k: number) => {
    let h = (i * 374761393 + j * 668265263 + k * 1274126177) | 0;
    h = Math.imul(h ^ (h >>> 13), 1274126177);
    return ((h ^ (h >>> 16)) >>> 0) / 4294967295 * 2 - 1;
  };
  const i = Math.floor(x), j = Math.floor(y), k = Math.floor(z);
  const f = (v: number) => v * v * (3 - 2 * v);
  const u = f(x - i), v = f(y - j), w = f(z - k);
  const lerp = MathUtils.lerp;
  const plane = (kk: number) => lerp(lerp(hash(i, j, kk), hash(i + 1, j, kk), u), lerp(hash(i, j + 1, kk), hash(i + 1, j + 1, kk), u), v);
  return lerp(plane(k), plane(k + 1), w);
}

/** What else is known about the player: the hall's light (see hallLight) and
 *  a face restored from the clearest frontal views. */
export type Extras = { light?: Light; restored?: ImageData };

export async function capture(packet: ArrayBuffer, lens: Lens, signal: AbortSignal, progress?: (i: number, n: number) => void, { light, restored }: Extras = {}): Promise<Capture> {
  const scan = playerScan(packet);
  restored ??= scan.restored;
  const cam = camera(lens);
  const middle = (v: number[]) => v.sort((a, b) => a - b)[Math.floor(v.length / 2)];
  let views = candidates(scan.body, cam);
  if (!views.length) throw new Error("No clear view of this player in the match.");
  // The face first: its size and the eyes' height lay out the head that the
  // rest of the frames are measured with, and the replay draws.
  const faces = [];
  for (const [i, view] of views.entries()) {
    if (i % 32 === 0) {
      await new Promise<void>(resolve => window.setTimeout(resolve, 0));
      signal.throwIfAborted();
    }
    const measured = measureFace(scan.picture(view.index), view.ms);
    if (measured) faces.push(measured);
  }
  const fused = fuseFaces(faces, restored);
  let head: Layout | undefined;
  if (fused) {
    // A profile often collapses the two tracked eyes together. Estimate
    // scale from the same frontal frames that supplied the jaw landmarks.
    const frontal = new Map(faces.map(f => [f.ms, f.crown]));
    const spans = views.filter(v => frontal.has(v.ms)).map(({ landmarks: [left, right] }) => {
      // Depth is much noisier than pixel position at this distance.
      const ray = diff(cam.eye, mix(left, right)).normalize();
      return diff(left, right).projectOnPlane(ray).length();
    });
    const span = clamp(middle(spans), 0.055, 0.072);
    const rise = clamp(middle(views.map(v => mix(v.landmarks[0], v.landmarks[1]).sub(v.landmarks[2]).z)), -0.01, 0.04);
    // The crown sits behind the eyes. In overhead footage that depth alone
    // can add several pixels. Measure along the projected axis at ear depth.
    const heights = views.flatMap(({ ms, landmarks: [, , ears] }) => {
      const crown = frontal.get(ms);
      if (!crown) return [];
      const level = cam.project(ears.clone().addScaledVector(up, rise));
      const axis = cam.project(ears.clone().addScaledVector(up, rise + 2 * span)).sub(level);
      if (axis.lengthSq() < 1e-8) return [];
      const h = new Pixel(...crown).sub(level).dot(axis) * 2 * span / axis.lengthSq();
      return h >= 1.25 * span && h <= 3 * span ? [h] : [];
    });
    const above = heights.length >= 3 ? middle(heights) : 1.85 * span;
    head = { span, above, drop: fused.chin * span, rise };
    views = candidates(scan.body, cam, head);
    if (!views.length) throw new Error("No clear view of this player in the match.");
  }
  const score = (v: typeof views[number]) => v.quality * (1.1 + v.front) * (1.1 + v.face);
  const ms = views.reduce((a,b) => score(a) > score(b) ? a : b).ms;
  let best: { face: NonNullable<ReturnType<typeof portrait>>; sample: Sample; view: typeof views[number] } | undefined;
  const samples: Sample[][] = views[0].parts.map(() => []);
  const floors: number[][] = [];
  for (const [i, view] of views.entries()) {
    if (i % 8 === 0 || i === views.length - 1) {
      progress?.(i + 1, views.length);
      await new Promise<void>(resolve => window.setTimeout(resolve, 0));
      signal.throwIfAborted();
    }
    const crop = scan.picture(view.index);
    const pic = picture(crop, cam);
    floors.push(pic.floor);
    const face = portrait(pic, view.landmarks, view.tip, view.face);
    view.parts.forEach((part, i) => {
      const seen = sample(part, i, pic, cam, view.quality * (view.ms === ms ? 2.5 : 1), view.tip);
      if (seen) samples[i].push(seen);
      if (!i && seen && face && (!best || face.clarity > best.face.clarity)) best = { face, sample: seen, view };
    });
  }
  if (samples.some(s => !s.length)) throw new Error("The recording doesn't show enough of the full body.");
  const surfaces = samples.map((samples, i) => surface(samples, i === 0 ? best : undefined));
  finishShirt(surfaces[2]);
  joinShorts(surfaces);
  const floor = new Color().setRGB(...[0, 1, 2].map(c => middle(floors.map(f => f[c])) / 255) as RGB, SRGBColorSpace);
  unbleed(surfaces, floor.toArray());
  const bestFace = best?.view ?? views.find(v => v.ms === ms)!;
  if (bestFace.face > 0) surfaces[0].nose = bestFace.nose;
  if (fused && head) applyFace(surfaces[0], surfaces[1], fused, head);
  if (light) albedo(surfaces, light);
  else balance(surfaces);
  return { ms: fused?.ms ?? bestFace.ms, faces: fused?.views ?? (best ? 1 : 0),
    restored: fused?.restored ?? false, views: views.length, surfaces, head, light };
}

// Both sides of a bend end on the same circle, normal to the bisector
// of the bones. Blend out the independent cap colours near the seam.
function joint(upper: Surface, lower: Surface) {
  const radius = (upper.radii[upper.radii.length - 7] + lower.radii[6]) / 2;
  const colour = [0, 1, 2].map(c => {
    let sum = 0;
    for (let k = 0; k < around; k++) {
      sum += upper.rgb[upper.rgb.length - 7 * around * 3 + 3 * k + c] + lower.rgb[(6 * around + k) * 3 + c];
    }
    return sum / (around * 2);
  });
  return { radius, colour };
}

function mesh(surface: Surface, material: MeshLambertMaterial, index: number, bend?: ReturnType<typeof joint>) {
  const geometry = new BufferGeometry();
  const hand = index === 6 || index === 12;
  const shoe = index === 9 || index === 15;
  const upper = upperLimbs.includes(index);
  const rows = surface.radii.length;
  const count = surface.rgb.length / (3 * rows);
  const digits = hand ? 5 : 0, rings = 9, sides = 12;
  const positions = new BufferAttribute(new Float32Array(surface.rgb.length + digits * rings * sides * 3), 3);
  const colours = new Float32Array(positions.array.length);
  colours.set(surface.rgb);
  geometry.setAttribute("position", positions);
  geometry.setAttribute("color", new BufferAttribute(colours, 3));
  const triangles = [];
  for (let i = 0; i < surface.radii.length - 1; i++) {
    for (let k = 0; k < count; k++) {
      const a = i * count + k, b = i * count + (k + 1) % count;
      triangles.push(a, a + count, b, b, a + count, b + count);
    }
  }
  // Keep the surface in its own joint frame. Only rings near a bend need
  // to be updated during playback.
  surface.radii.forEach((radius, i) => {
    const t = i / (surface.radii.length - 1);
    const face = surface.face;
    const v = face ? (t * (face.above + face.drop) - face.above) / face.span : 0;
    const relief = surface.nose ? clamp(surface.nose.reach - radius * surface.depth, 0.012, 0.024)
      * Math.exp(-(((t - surface.nose.t) / (t < surface.nose.t ? 0.09 : 0.042)) ** 2)) : 0;
    for (let k = 0; k < count; k++) {
      const x = Math.sin(angle(k, count)), z = Math.cos(angle(k, count));
      const nose = z > 0 ? relief * Math.exp(-32 * x * x) : 0;
      const hair = (surface.hair ?? 0) * (1 - MathUtils.smoothstep(z, 0.1, 0.7)) * MathUtils.smoothstep(t, 0.3, 0.95);
      const rise = lift(surface, t);
      let r = radius * (1 + 0.45 * hair);
      const volume = surface.scalp && surface.thick ? surface.scalp[i * count + k] * surface.thick : 0;
      const y = 1 - t + rise - hair * 0.21 * Math.min(1, radius / 0.02);
      let forward = r * z * surface.depth + nose;
      if (volume) {
        // Close the crown smoothly where the rings shrink to a point.
        const pole = Math.min(1, radius / 0.05);
        const lump = 1 + 0.18 * noise(x * 6, (1 - t) * 18, z * 6);
        // Hair stands up from the crown and the front, and lies flatter behind.
        forward += volume * z * (z < 0 ? 0.5 : 1) * pole * lump;
        r += volume * 0.12 * pole * (lump - 1) / 0.18;
      }
      if (face && surface.mouth) {
        // A shallow rim around each tracked ear. Fade it beneath long hair.
        const ear = ((v - face.rise / face.span) / 0.43) ** 2 + ((z - 0.015) / 0.18) ** 2;
        const rim = Math.exp(-2 * ear) + 0.5 * Math.exp(-(((ear - 0.62) / 0.35) ** 2));
        r += face.span * 0.12 * rim * (1 - (surface.hair ?? 0));
        // Carry the narrowing jaw forward towards the chin, keeping the
        // sockets and lips centred on the same landmarks as the texture.
        const depth = surface.depth * face.span * (1.28 - 0.33 * MathUtils.smoothstep(v * face.span / face.drop, 0.88, 1));
        forward += (depth - radius * surface.depth) * MathUtils.smoothstep(v, 0, 1.3);
        if (z > 0) {
          const u = x * radius / face.span;
          const eye = Math.exp(-(((Math.abs(u) - 0.5) / 0.27) ** 2) - (v / 0.17) ** 2);
          const lips = Math.exp(-((u / 0.39) ** 2) - ((t - surface.mouth) / 0.045) ** 2);
          forward += r * z * (0.12 * x * x + 0.055 * lips - 0.065 * eye);
        }
      }
      if (shoe) {
        // The shoe axis points from toe to heel, with front pointing up.
        // Flatten the sole and taper the upper from the ankle to the toe.
        forward = Math.max(-0.044, forward - r * 0.42 * MathUtils.smoothstep(t, 0.32, 0.83));
      }
      positions.setXYZ(i * count + k, r * x, y, forward);
      if (bend) {
        const d = upper ? rows - 1 - i : i;
        const weight = 1 - MathUtils.smoothstep(d, 4, 9);
        for (let c = 0; c < 3; c++) {
          const j = (i * around + k) * 3 + c;
          colours[j] = MathUtils.lerp(colours[j], bend.colour[c], weight);
        }
      }
    }
  });
  // The track ends at the knuckles. Extend the measured palm in its own
  // plane with approximate fingers, using the colour at each finger base.
  const width = Math.max(...surface.radii);
  for (let d = 0; d < digits; d++) {
    const thumb = d === 4, across = thumb ? 0.68 : 0.72 - d * 0.48;
    const row = Math.floor(surface.radii.length * (thumb ? 0.42 : 0.76));
    const colour = 3 * (row * around + Math.round(around * Math.asin(across) / (2 * Math.PI)));
    const base = surface.rgb.length / 3 + d * rings * sides;
    for (let i = 0; i < rings; i++) {
      const t = i / (rings - 1);
      const r = width * (thumb ? 0.3 : 0.236) * Math.min(1, 6 * t, 6 * (1 - t)) * (1 - 0.2 * t);
      for (let k = 0; k < sides; k++) {
        const a = base + i * sides + k, b = base + i * sides + (k + 1) % sides;
        const theta = 2 * Math.PI * k / sides;
        positions.setXYZ(a, width * (across + (thumb ? 0.62 : across * 0.1) * t) + r * Math.sin(theta),
          (thumb ? 0.65 : 0.24) - t * [0.58, 0.62, 0.57, 0.47, 0.61][d],
          width * (thumb ? 0.37 : 0.22) * t * t + r * Math.cos(theta));
        colours.set(surface.rgb.subarray(colour, colour + 3), a * 3);
        if (i < rings - 1) triangles.push(a, a + sides, b, b, a + sides, b + sides);
      }
    }
  }
  geometry.setIndex(triangles);
  geometry.computeVertexNormals();
  const object = new Mesh(geometry, material);
  object.matrixAutoUpdate = false;
  object.castShadow = true;
  const rest = bend ? positions.array.slice() : null;
  const normal = geometry.getAttribute("normal");
  const restingNormals = bend ? normal.array.slice() : null;
  function move({ a, b, left, front, axis, cap }: Segment, adjacent?: Segment) {
    object.matrix.makeBasis(left, diff(a, b), front).setPosition(b);
    object.matrixWorldNeedsUpdate = true;
    if (!bend || !adjacent || !rest || !restingNormals) return;
    const length = Math.max(0.001, a.distanceTo(b));
    const mid = mix(axis, adjacent.axis).normalize();
    if (mid.lengthSq() < 0.01) mid.copy(axis);
    const turn = new Quaternion().setFromUnitVectors(axis, mid);
    const rim = new V();
    for (let k = 0; k < around; k++) {
      rim.copy(left).multiplyScalar(Math.sin(angle(k))).addScaledVector(front, Math.cos(angle(k))).applyQuaternion(turn);
      const x = rim.dot(left), z = rim.dot(front), y = rim.dot(axis);
      const at = (upper ? cap : length - cap) + y * bend.radius;
      for (let d = 0; d < 9; d++) {
        const j = (upper ? rows - 1 - d : d) * around + k;
        const w = MathUtils.smoothstep(d, 0, 9);
        const blend = (v: number, c: number) => MathUtils.lerp(v, rest[3 * j + c], w);
        positions.setXYZ(j, blend(x * bend.radius, 0), blend(at / length, 1), blend(z * bend.radius, 2));
        normal.setXYZ(j, MathUtils.lerp(x, restingNormals[3 * j], w),
          MathUtils.lerp(y * length, restingNormals[3 * j + 1], w), MathUtils.lerp(z, restingNormals[3 * j + 2], w));
      }
    }
    positions.needsUpdate = normal.needsUpdate = true;
  }
  return { object, move, adjacent: upper ? index + 1 : index - 1 };
}

// The drawn body's sizes, for keeping limbs out of it (see limits).
function shapeOf(surfaces: Surface[]): Shape {
  const between = (s: Surface, from: number, to: number) => {
    const n = s.radii.length;
    return s.radii.slice(Math.floor(from * (n - 1)), Math.ceil(to * (n - 1)) + 1);
  };
  const most = (v: number[]) => Math.max(...v);
  const middle = (v: number[]) => v.slice().sort((a, b) => a - b)[v.length >> 1];
  const torso = surfaces[2], chest = most(between(torso, 0.25, 0.45)), waist = middle(between(torso, 0.7, 0.85));
  const arms = [surfaces[5], surfaces[11]];
  return {
    chest: [chest, chest * torso.depth],
    waist: [waist, waist * torso.depth],
    thigh: middle([surfaces[7], surfaces[13]].map(s => most(between(s, 0.2, 0.5)))),
    elbow: middle(arms.map(s => most(between(s, 0.05, 0.2)))),
    wrist: middle(arms.map(s => middle(between(s, 0.8, 0.95)))),
    hand: middle([surfaces[6], surfaces[12]].map(s => most(s.radii))) * 0.6,
  };
}

// What the replay's lights (see world) pass on to an upright surface facing
// the camera, as a share of its colour. Measured over held-out frames.
const LIT = 0.8;

export class RecordedPlayer {
  readonly root = new Group();
  readonly facing = new V();
  readonly chest = new V();
  private eye = new V();
  private material = new MeshLambertMaterial({ vertexColors: true });
  private pieces: ReturnType<typeof mesh>[];
  private head?: Layout;
  private shape: Shape;

  constructor(private height: number, capture: Capture) {
    this.head = capture.head;
    this.shape = shapeOf(capture.surfaces);
    if (capture.light) {
      // The surfaces hold true colours (see albedo). Light them as the hall
      // lit the player: under the replay's lights, which pass on about 0.8
      // of a colour to a typical upright surface, white kit at 0.8 must
      // come out as the white measured in the video, and black as its black.
      const { white, black } = capture.light;
      this.material.color.setRGB(white[0] / 255, white[1] / 255, white[2] / 255, SRGBColorSpace).multiplyScalar(1 / (0.8 * LIT));
      this.material.emissive.setRGB(black[0] / 255, black[1] / 255, black[2] / 255, SRGBColorSpace);
    }
    const bends = new Map<number, ReturnType<typeof joint>>();
    for (const i of upperLimbs) {
      const seam = joint(capture.surfaces[i], capture.surfaces[i + 1]);
      bends.set(i, seam);
      bends.set(i + 1, seam);
    }
    this.pieces = capture.surfaces.map((s, i) => mesh(s, this.material, i, bends.get(i)));
    for (const piece of this.pieces) this.root.add(piece.object);
  }

  /** `body`'s readings brought within this figure's build (see limits). */
  steady(body: Body) {
    return steadied(body, this.shape);
  }

  pose(pose: Pose) {
    withinBody(pose, this.shape);
    const { parts, eyes, gaze, chest } = skeleton(pose, this.height, this.head);
    this.eye.copy(eyes);
    this.facing.copy(gaze);
    this.chest.copy(chest);
    this.pieces.forEach((piece, i) => piece.move(parts[i], parts[piece.adjacent]));
  }

  headless(hide: boolean) {
    this.pieces[0].object.visible = this.pieces[1].object.visible = !hide;
  }

  eyes(out: V) { return out.copy(this.eye); }

  dispose() {
    this.root.removeFromParent();
    for (const piece of this.pieces) piece.object.geometry.dispose();
    this.material.dispose();
  }
}
