// Court points as the camera saw them, for drawing over the video: in picture
// widths across and down, so a picture 1 wide is `aspect` tall.

import type { Body } from "../bindings/Body";
import type { Lens } from "../bindings/Lens";
import { emptyPose, poseAt, sole, type Pose } from "../reconstruction/motion";

export type Point = [number, number];
export type P3 = [number, number, number];

/** Turns `v` about the axis-angle `r`. */
function turn(v: P3, r: P3): P3 {
  const angle = Math.hypot(...r);
  if (angle < 1e-12) return v;
  const k = r.map(x => x / angle) as P3;
  const [c, s] = [Math.cos(angle), Math.sin(angle)];
  const d = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
  const cross: P3 = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]];
  return [0, 1, 2].map(i => v[i] * c + cross[i] * s + k[i] * d * (1 - c)) as P3;
}

/** Where `p` shows in the picture, or null behind the camera. */
export function seen(lens: Lens, p: P3): Point | null {
  const c = turn([p[0] - lens.eye[0], p[1] - lens.eye[1], p[2] - lens.eye[2]], lens.rotation);
  if (c[2] <= 0.1) return null;
  const [x, y] = [c[0] / c[2], c[1] / c[2]];
  const d = 1 + lens.k1 * (x * x + y * y);
  return [lens.focal * d * x + 0.5, lens.focal * d * y + lens.aspect / 2];
}

/** The body's points at `ms` in court metres, or null if it wasn't there. */
export function bodyAt(body: Body, ms: number, pose: Pose = emptyPose()): P3[] | null {
  if (!poseAt(body, ms, pose)) return null;
  const z = pose.lift - sole(pose.joints);
  return Array.from({ length: 27 }, (_, i) => [
    pose.at[0] + pose.joints[i * 3], pose.at[1] + pose.joints[i * 3 + 1], z + pose.joints[i * 3 + 2],
  ] as P3);
}

/** The bones, by the order the analyser keeps points in. */
export const BONES: [number, number][] = [
  [0, 1], [0, 2], [1, 3], [2, 4], [5, 6], [5, 7], [7, 9], [6, 8], [8, 10], [9, 21], [10, 22],
  [5, 11], [6, 12], [11, 12], [11, 13], [13, 15], [12, 14], [14, 16], [15, 17], [15, 19], [16, 18], [16, 20],
];
/** Points on the body's left. */
export const LEFT = new Set([1, 3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25]);

/** The part of the picture to show, in the shape of the box it goes in. */
export function framing(points: Point[], shape: number, aspect: number) {
  if (!points.length) return { x: 0, y: 0, w: 1, h: aspect };
  let [x0, x1, y0, y1] = [Math.min(...points.map(p => p[0])), Math.max(...points.map(p => p[0])),
    Math.min(...points.map(p => p[1])), Math.max(...points.map(p => p[1]))];
  const pad = 0.18 * Math.max(x1 - x0, y1 - y0);
  [x0, x1, y0, y1] = [x0 - pad, x1 + pad, y0 - pad, y1 + pad];
  let w = Math.max(x1 - x0, (y1 - y0) * shape);
  let h = w / shape;
  if (w > 1) [w, h] = [1, 1 / shape];
  if (h > aspect) [w, h] = [aspect * shape, aspect];
  const x = Math.max(0, Math.min(1 - w, (x0 + x1 - w) / 2));
  const y = Math.max(0, Math.min(aspect - h, (y0 + y1 - h) / 2));
  return { x, y, w, h };
}

/** The whole picture, fitted to the box with bands either side. */
export function wholeOf(shape: number, aspect: number) {
  const w = Math.max(1, aspect * shape), h = w / shape;
  return { x: (1 - w) / 2, y: (aspect - h) / 2, w, h };
}

/** Zoomed by hand: the middle of what is shown and how wide it is, as shares of the picture's width. */
export type Zoom = { x: number; y: number; w: number };
/** No closer than this share of the picture's width. */
const CLOSEST = 0.05;

/** The part of the picture a zoom shows, never past the picture's edges when it fits inside them. */
export function viewOf(z: Zoom, shape: number, aspect: number): { x: number; y: number; w: number; h: number } {
  const w = Math.min(wholeOf(shape, aspect).w, Math.max(CLOSEST, z.w)), h = w / shape;
  const within = (middle: number, part: number, all: number) => (part >= all ? (all - part) / 2 : Math.min(all - part, Math.max(0, middle - part / 2)));
  return { x: within(z.x, w, 1), y: within(z.y, h, aspect), w, h };
}

/** `area` zoomed by `by`, with what is at (u, v) of the box, as fractions, kept where it is. */
export function zoomed(area: { x: number; y: number; w: number; h: number }, by: number, u: number, v: number, shape: number, aspect: number): Zoom {
  const w = Math.min(wholeOf(shape, aspect).w, Math.max(CLOSEST, area.w / by)), h = w / shape;
  const at = viewOf({ x: area.x + area.w * u + w * (0.5 - u), y: area.y + area.h * v + h * (0.5 - v), w }, shape, aspect);
  return { x: at.x + at.w / 2, y: at.y + at.h / 2, w };
}
