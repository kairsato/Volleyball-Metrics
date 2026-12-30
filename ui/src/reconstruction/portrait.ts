// Reconstruct a front-facing colour patch from native video pixels. Work
// in eye spacings so frames from different parts of the court can agree.
import { MathUtils } from "three";
import type { PlayerPicture } from "./scan";

const { clamp, lerp, smoothstep } = MathUtils;
const median = (v: number[]) => v.sort((a, b) => a - b)[Math.floor(v.length / 2)];
type Point = [number, number];

export function measureFace(crop: PlayerPicture, ms: number) {
  const { original: { data, width, height }, face } = crop;
  if (face.length !== 68) return;
  const confidence = Math.min(...[30, 36, 39, 42, 45, 48, 54].map(i => face[i][2]));
  if (confidence < 0.44) return;
  const eye = (i: number, c: number) => (face[i][c] + face[i + 3][c]) / 2;
  const dx = eye(42, 0) - eye(36, 0), dy = eye(42, 1) - eye(36, 1);
  const span = Math.hypot(dx, dy);
  if (span < 3.6 || dx < span * 0.75) return;
  const cx = eye(36, 0) + dx / 2 - crop.x, cy = eye(36, 1) + dy / 2 - crop.y;
  const normalise = (x: number, y: number): Point => [
    ((x - cx) * dx + (y - cy) * dy) / span ** 2,
    ((y - cy) * dx - (x - cx) * dy) / span ** 2,
  ];
  const points = face.map(([x, y]) => normalise(x - crop.x, y - crop.y));
  const turn = Math.abs(points[0][0] + points[16][0]) / 2 + Math.abs(points[30][0]);
  if (turn > 0.6 || points[8][1] < 1.35 || points[8][1] > 2.15 || points[30][1] < 0.23) return;
  const light = (u: number, v: number) => {
    const x = clamp(Math.floor(cx + dx * u - dy * v), 0, width - 1);
    const y = clamp(Math.floor(cy + dy * u + dx * v), 0, height - 1);
    const j = 4 * (x + width * y);
    return (data[j] + 2 * data[j + 1] + data[j + 2]) / 4;
  };
  // Reject the net tape and other bright bands crossing the face.
  const levels: number[] = [];
  for (let i = -5; i <= 11; i++) {
    const row = [-0.7, -0.35, 0, 0.35, 0.7].map(x => light(x, i / 10));
    if (row.filter(v => v > 190).length >= 3) return;
    levels.push(median(row));
  }
  const exposure = median(levels.slice());
  const stripe = Math.max(...levels.slice(1, -1).map((v, i) => v - (levels[i] + levels[i + 2]) / 2));
  if (stripe > 40 || exposure < 22) return;
  const detail = Math.min(...[-0.5, 0.5].map(x =>
    (light(x, -0.45) + light(x, 0.45)) / 2 - light(x, 0)));
  const quality = span ** 2 * confidence * (1 + clamp(detail, 0, 32) / 12) / (1 + 2 * turn);
  // Locate the upper silhouette across several columns. A single column
  // often sees the net, or still sees hair at the edge of the crop.
  const edges: number[] = [];
  for (const u of [-0.5, -0.25, 0, 0.25, 0.5]) {
    let best = 24, top = 0;
    const step = 0.75 / span;
    for (let v = 1.35; v <= 3; v += 0.05) {
      const x = cx + dx * u + dy * (v + step), y = cy + dy * u - dx * (v + step);
      if (x < 0 || y < 0 || x >= width || y >= height) break;
      const contrast = Math.abs(light(u, -v - step) - light(u, -v + step));
      if (contrast > best) { best = contrast; top = v; }
    }
    if (top) edges.push(top);
  }
  const peak = edges.length ? median(edges) : 0;
  const crown: Point | undefined = edges.filter(v => Math.abs(v - peak) < 0.35).length >= 3
    ? [(cx + crop.x + dy * peak) / crop.w, (cy + crop.y - dx * peak) / crop.w] : undefined;
  return { crop, ms, points, cx, cy, span, normalise, exposure, quality, crown };
}

type View = NonNullable<ReturnType<typeof measureFace>>;
const density = 16, width = 48, height = 72;
const anchors = [0, 4, 8, 12, 16, 19, 24, 30, 36, 39, 42, 45, 48, 54, 62];

// Place each source pixel at its fractional location on the common grid.
// Nearby landmarks correct residual pose and expression after eye alignment.
function observations(view: View, target: Point[], exposure: number, best: number) {
  const { crop, cx, cy, span, points, normalise } = view;
  const { data, width: w, height: h } = crop.original;
  const gain = clamp(exposure / view.exposure, 0.7, 1.4);
  const radius = Math.ceil(3 * span);
  const samples = [];
  for (let y = Math.max(0, Math.floor(cy) - radius); y < Math.min(h, cy + radius); y++) {
    for (let x = Math.max(0, Math.floor(cx) - radius); x < Math.min(w, cx + radius); x++) {
      const [u, v] = normalise(x + 0.5, y + 0.5);
      if (Math.abs(u) > 1.7 || v < -2.7 || v > 2.3) continue;
      let du = 0, dv = 0, sum = 0;
      for (const i of anchors) {
        const [a, b] = points[i];
        const weight = 1 / (0.045 + (a - u) ** 2 + (b - v) ** 2) ** 2;
        du += weight * (target[i][0] - a);
        dv += weight * (target[i][1] - b);
        sum += weight;
      }
      const px = width / 2 + density * (u + du / sum), py = 40 + density * (v + dv / sum);
      const j = 4 * (y * w + x);
      const rgb = [data[j] * gain, data[j + 1] * gain, data[j + 2] * gain];
      const sigma = clamp(0.53 * density / span, 0.65, 2);
      const taps = [];
      let total = 0;
      for (let b = Math.max(0, Math.ceil(py - 2.5 * sigma)); b <= Math.min(height - 1, py + 2.5 * sigma); b++) {
        for (let a = Math.max(0, Math.ceil(px - 2.5 * sigma)); a <= Math.min(width - 1, px + 2.5 * sigma); a++) {
          const weight = Math.exp(-((a - px) ** 2 + (b - py) ** 2) / (2 * sigma ** 2));
          total += weight;
          taps.push({ index: b * width + a, weight });
        }
      }
      if (!total) continue;
      for (const tap of taps) tap.weight /= total;
      samples.push({ rgb, taps, quality: view.quality / best });
    }
  }
  return samples;
}

// A face restored from several frontal views, 512 pixels square, aligned to
// the FFHQ eye positions. In the same eye-spacing units as the fused face.
const PORTRAIT = { x: 255.94, y: 240.07, span: 125.92, size: 512 };
function portraitColour({ data }: ImageData, u: number, v: number) {
  const px = PORTRAIT.x + PORTRAIT.span * u - 0.5, py = PORTRAIT.y + PORTRAIT.span * v - 0.5;
  if (px < 0 || py < 0 || px > PORTRAIT.size - 2 || py > PORTRAIT.size - 2) return;
  const i = Math.floor(py) * PORTRAIT.size + Math.floor(px);
  const at = (j: number, c: number) => data[4 * j + c];
  const row = (j: number, c: number) => lerp(at(j, c), at(j + 1, c), px % 1);
  const rgb = [0, 1, 2].map(c => lerp(row(i, c), row(i + PORTRAIT.size, c), py % 1));
  // Averaging the independently restored frames softens the eyes and
  // mouth. Recover local contrast in luminance only, with bounded overshoot.
  const d = 7;
  if (px >= d && py >= d && px < PORTRAIT.size - d && py < PORTRAIT.size - d) {
    const light = (j: number) => (at(j, 0) + 2 * at(j, 1) + at(j, 2)) / 4;
    const vertical = d * PORTRAIT.size;
    const mean = (light(i - d) + light(i + d) + light(i - vertical) + light(i + vertical)) / 4;
    const strength = 0.5 * (1 - smoothstep(v, 0.25, 0.85));
    const detail = clamp(strength * ((rgb[0] + 2 * rgb[1] + rgb[2]) / 4 - mean), -6, 6);
    for (let c = 0; c < 3; c++) rgb[c] = clamp(rgb[c] + detail, 0, 255);
  }
  return rgb;
}

export function fuseFaces(input: View[], portrait?: ImageData) {
  if (portrait && (portrait.width !== PORTRAIT.size || portrait.height !== PORTRAIT.size)) portrait = undefined;
  const ranked = input.slice().sort((a, b) => b.quality - a.quality);
  const views = ranked.slice(0, 16).filter(v => v.quality >= ranked[0].quality * 0.16);
  if (views.length < 3) return;
  const points = views[0].points.map((_, i): Point => [
    median(views.map(v => v.points[i][0])), median(views.map(v => v.points[i][1])),
  ]);
  const exposure = median(views.map(v => v.exposure));
  const samples = views.flatMap(v => observations(v, points, exposure, views[0].quality));
  const image = new Float32Array(width * height * 3);
  const delta = new Float32Array(image.length), support = new Float32Array(width * height);
  // Iterative back-projection. Integrate the current estimate over each
  // original pixel. Only add detail supported by the observed residuals.
  for (let pass = 0; pass < 7; pass++) {
    delta.fill(0);
    support.fill(0);
    for (const { rgb, taps, quality } of samples) {
      const error = rgb.slice();
      for (const { index, weight } of taps) {
        for (let c = 0; c < 3; c++) error[c] -= weight * image[3 * index + c];
      }
      const residual = Math.hypot(...error);
      const trust = pass ? quality / (1 + (residual / 38) ** 2) : quality;
      for (const { index, weight } of taps) {
        support[index] += weight * trust;
        for (let c = 0; c < 3; c++) delta[3 * index + c] += weight * trust * error[c];
      }
    }
    for (let j = 0; j < image.length; j++) {
      const weight = support[Math.floor(j / 3)];
      if (weight > 0) image[j] = clamp(image[j] + delta[j] / weight * (pass ? 0.7 : 1), 0, 255);
    }
  }
  // The measured jaw narrows towards the chin. Stay just inside its
  // silhouette to keep the court behind the player off the cheek.
  const jaw = points.slice(0, 9).map(([x, y], i) => ({
    y: (y + points[16 - i][1]) / 2, r: (points[16 - i][0] - x) / 2,
  }));
  const chin = points[8][1];
  function radius(y: number) {
    const i = jaw.findIndex(p => p.y >= y);
    if (!i) return jaw[0].r;
    if (i < 0) return 0;
    const a = jaw[i - 1], b = jaw[i];
    return lerp(a.r, b.r, (y - a.y) / Math.max(0.001, b.y - a.y));
  }
  // Colour at a point of the face in eye spacings from between the eyes,
  // x across and y down, as a frontal camera would see it.
  function colour(u: number, v: number) {
    if (portrait) {
      const rgb = portraitColour(portrait, u, v);
      if (rgb) return rgb;
    }
    const px = width / 2 + u * density, py = 40 + v * density;
    if (px < 0 || py < 0 || px > width - 1.01 || py > height - 1.01) return;
    const i = Math.floor(py) * width + Math.floor(px);
    if (support[i] < 0.01) return;
    const row = (j: number, c: number) => lerp(image[j * 3 + c], image[(j + 1) * 3 + c], px % 1);
    return [0, 1, 2].map(c => lerp(row(i, c), row(i + width, c), py % 1));
  }
  // How much of the face, rather than hair, ears or background, is there:
  // inside the jaw line and below the hairline, feathered at both.
  function inside(u: number, v: number) {
    const edge = Math.max(radius(clamp(v, jaw[0].y, chin)), 0.01);
    const across = 1 - smoothstep(Math.abs(u) / edge, 0.86, 1.02);
    const below = 1 - smoothstep(v, chin * 0.97, chin * 1.08);
    const brow = smoothstep(v, -1.25, -0.8);
    return across * below * brow;
  }
  return { colour, inside, views: views.length, points, radius, chin, restored: !!portrait, ms: views[0].ms };
}
