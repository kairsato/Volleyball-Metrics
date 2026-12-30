// What stands still: the hall the video was filmed in, drawn clean from its
// measured shape and colours, the net, and the ball.

import {
  BoxGeometry, BufferGeometry, CanvasTexture, Color, CylinderGeometry, Float32BufferAttribute, Group, InstancedMesh,
  Line, LineBasicMaterial, LineSegments, Matrix4, Mesh, MeshBasicMaterial, MeshStandardMaterial, Object3D,
  RingGeometry, ShadowMaterial, Shape, ShapeGeometry, Sprite, SpriteMaterial, SRGBColorSpace, Vector2, Vector3 as V,
} from "three";
import type { Hall } from "../bindings/Hall";
import { cleaned, floorMaterial, roofMaterial, wallMaterial, type FloorLook } from "./surfaces";

function painted(width: number, height: number, paint: (ctx: CanvasRenderingContext2D) => void) {
  const image = document.createElement("canvas");
  image.width = width;
  image.height = height;
  paint(image.getContext("2d")!);
  const map = new CanvasTexture(image);
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 8;
  return map;
}

/** A flat four-sided face, textured; `a` to `d` go anticlockwise from its bottom left. */
function face(a: V, b: V, c: V, d: V) {
  const out = new BufferGeometry().setFromPoints([a, b, c, d]);
  out.setAttribute("uv", new Float32BufferAttribute([0, 0, 1, 0, 1, 1, 0, 1], 2));
  out.setIndex([0, 1, 2, 0, 2, 3]);
  out.computeVertexNormals();
  return out;
}

/** The floor's corners, in order round it. */
export function corners(hall: Hall) {
  const found: [number, number][] = [];
  for (const [x, y] of hall.walls.flatMap(w => [w.a, w.b])) {
    if (!found.some(([u, v]) => Math.hypot(x - u, y - v) < 0.05)) found.push([x, y]);
  }
  const cx = found.reduce((s, p) => s + p[0], 0) / found.length;
  const cy = found.reduce((s, p) => s + p[1], 0) / found.length;
  return found.sort((a, b) => Math.atan2(a[1] - cy, a[0] - cx) - Math.atan2(b[1] - cy, b[0] - cx));
}

/** The floor, and the shadows on it. */
function floorModel(round: [number, number][], look: FloorLook, anisotropy: number) {
  const shape = new ShapeGeometry(new Shape(round.map(p => new Vector2(...p))));
  const floor = new Mesh(shape, floorMaterial(look, anisotropy));
  floor.name = "floor";
  const shade = new Mesh(shape.clone(), new ShadowMaterial({ opacity: 0.3, depthWrite: false }));
  shade.position.z = 0.003;
  shade.receiveShadow = true;
  // Left out of what the floor reflects.
  floor.userData.laid = shade.userData.laid = true;
  return [floor, shade];
}

/** Where a line across the hall, at `value` on `axis`, meets its walls: the least and most on the other axis. */
function chord(round: [number, number][], axis: 0 | 1, value: number): [number, number] | null {
  const met: number[] = [];
  round.forEach((a, i) => {
    const b = round[(i + 1) % round.length];
    if ((a[axis] <= value) === (b[axis] <= value)) return;
    met.push(a[1 - axis] + (value - a[axis]) / (b[axis] - a[axis]) * (b[1 - axis] - a[1 - axis]));
  });
  return met.length < 2 ? null : [Math.min(...met), Math.max(...met)];
}

/**
 * The roof was hardly ever filmed, so it is a plain one: sheeting in a shade of
 * the walls, beams across the hall's shorter way, and lamps between them. Its
 * underside is at 0.
 */
function roofModel(round: [number, number][], upper: Color) {
  const roof = new Group();
  roof.name = "roof";
  const grey = (upper.r + upper.g + upper.b) / 3;
  const colour = upper.clone().lerp(new Color(grey, grey, grey), 0.5);
  const extent = ([0, 1] as const).map(k => [Math.min(...round.map(p => p[k])), Math.max(...round.map(p => p[k]))]);
  const wide = extent.map(([a, b]) => b - a);
  const axis = wide[0] > wide[1] ? 0 : 1;
  roof.add(new Mesh(new ShapeGeometry(new Shape(round.map(p => new Vector2(...p)))),
    roofMaterial(colour.clone().multiplyScalar(0.72), axis ? "y" : "x")));

  const bays = Math.max(2, Math.round(wide[axis] / 5)), bay = wide[axis] / bays;
  const side = new MeshBasicMaterial({ color: colour.clone().multiplyScalar(0.55), toneMapped: false });
  const foot = new MeshBasicMaterial({ color: colour.clone().multiplyScalar(0.95), toneMapped: false });
  const lamps: [number, number][] = [];
  for (let i = 0; i < bays; i++) {
    const beam = i && chord(round, axis, extent[axis][0] + i * bay);
    if (beam) {
      const mesh = new Mesh(new BoxGeometry(0.22, beam[1] - beam[0], 0.5), [side, side, side, side, side, foot]);
      const middle: [number, number] = [extent[axis][0] + i * bay, (beam[0] + beam[1]) / 2];
      if (axis) mesh.rotation.z = Math.PI / 2;
      mesh.position.set(middle[axis], middle[1 - axis], -0.25);
      roof.add(mesh);
    }
    const at = extent[axis][0] + (i + 0.5) * bay, row = chord(round, axis, at);
    if (!row) continue;
    const count = Math.max(2, Math.round((row[1] - row[0]) / 4.5));
    for (let j = 0; j < count; j++) {
      const p = [at, row[0] + (row[1] - row[0]) * (j + 0.5) / count];
      lamps.push([p[axis], p[1 - axis]]);
    }
  }
  const each = (long: number, short: number, tall: number, z: number, of: MeshBasicMaterial) => {
    const mesh = new InstancedMesh(new BoxGeometry(axis ? long : short, axis ? short : long, tall), of, lamps.length);
    lamps.forEach(([x, y], i) => mesh.setMatrixAt(i, new Matrix4().makeTranslation(x, y, z)));
    roof.add(mesh);
  };
  each(1.5, 0.5, 0.1, -0.3, side);
  // Brighter than white, for the floor to catch.
  each(1.4, 0.4, 0.04, -0.35, new MeshBasicMaterial({ color: new Color(2.8, 2.75, 2.6), toneMapped: false }));
  return roof;
}

/**
 * The hall: its floor with only a volleyball court on it, its walls and a roof,
 * with nothing standing about. The walls face inwards only, so looking in from
 * outside sees through the nearest of them.
 */
export function hallModel(hall: Hall, anisotropy: number) {
  const out = new Group();
  const round = corners(hall);
  out.add(...floorModel(round, { colour: hall.floor_colour, boards: hall.boards, light: hall.upper_colour, walls: hall.walls }, anisotropy));
  const walls = new Group();
  walls.name = "walls";
  for (const wall of hall.walls) {
    const [from, to] = [new V(...wall.a, 0), new V(...wall.b, 0)], top = new V(0, 0, hall.height);
    walls.add(new Mesh(face(from, to, to.clone().add(top), from.clone().add(top)),
      wallMaterial({ length: from.distanceTo(to), bands: wall.bands })));
  }
  const roof = roofModel(round, cleaned(hall.upper_colour));
  roof.position.z = hall.height;
  out.add(walls, roof);
  return out;
}

/**
 * Puts the hall's roof at `top`, or at the walls' own `height` if that is
 * higher. Their height is taken, not measured: a ball seen to go higher shows
 * the real roof was.
 */
export function raiseRoof(model: Object3D, height: number, top: number) {
  const walls = model.getObjectByName("walls"), roof = model.getObjectByName("roof");
  if (!walls || !roof) return;
  const at = Math.max(height, top);
  roof.position.z = at;
  walls.scale.z = at / height;
  for (const wall of walls.children as Mesh<BufferGeometry, ReturnType<typeof wallMaterial>>[]) {
    wall.material.uniforms.roof.value = at;
  }
}

/** Takes the roof off for a camera above it. */
export function openRoof(model: Object3D, eye: number) {
  const roof = model.getObjectByName("roof");
  if (roof) roof.visible = eye < roof.position.z;
}

/** A court on its own, shown until the hall has been made from the video. */
export function plainCourt(anisotropy: number) {
  const out = new Group();
  out.add(...floorModel([[-3, -3], [12, -3], [12, 21], [-3, 21]],
    { colour: [196, 158, 108], boards: "across", light: [235, 235, 232], walls: [] }, anisotropy));
  return out;
}

/** The net with its tapes, antennas and posts, its top at `height`. */
export function netModel(height: number) {
  const out = new Group();
  const cords: V[] = [];
  for (let i = 0; i <= 95; i++) {
    const x = -0.25 + i * 0.1;
    cords.push(new V(x, 9, height - 1), new V(x, 9, height));
  }
  for (let i = 1; i < 10; i++) cords.push(new V(-0.25, 9, height - i / 10), new V(9.25, 9, height - i / 10));
  for (const z of [height, height - 1]) {
    for (const [a, b] of [[-0.25, -1.1], [9.25, 10.1]]) cords.push(new V(a, 9, z), new V(b, 9, z));
  }
  out.add(new LineSegments(new BufferGeometry().setFromPoints(cords),
    new LineBasicMaterial({ color: "#1c232e", transparent: true, opacity: 0.6 })));

  const material = (color: string, roughness = 0.7) => new MeshStandardMaterial({ color, roughness });
  const white = material("#f4f4f0"), red = material("#d5303c"), padding = material("#1f3560", 0.8), metal = material("#9aa1aa", 0.4);
  const box = (width: number, deep: number, tall: number, x: number, z: number, of: MeshStandardMaterial) => {
    const mesh = new Mesh(new BoxGeometry(width, deep, tall), of);
    mesh.position.set(x, 9, z);
    mesh.castShadow = true;
    out.add(mesh);
  };
  box(9.5, 0.014, 0.07, 4.5, height - 0.035, white);
  box(9.5, 0.014, 0.05, 4.5, height - 0.975, white);
  for (const x of [0, 9]) box(0.05, 0.018, 1, x, height - 0.5, white);
  const pole = (radius: number, x: number, from: number, to: number, of: MeshStandardMaterial) => {
    const mesh = new Mesh(new CylinderGeometry(radius, radius, to - from, 16), of);
    mesh.rotation.x = Math.PI / 2;
    mesh.position.set(x, 9, (from + to) / 2);
    mesh.castShadow = true;
    out.add(mesh);
  };
  // Antennas stand 80 cm above the net, in bands of 10 cm.
  for (const x of [-0.03, 9.03]) {
    for (let i = 0; i < 18; i++) pole(0.006, x, height - 1 + i / 10, height - 0.9 + i / 10, i % 2 ? white : red);
  }
  for (const x of [-1.1, 10.1]) {
    pole(0.04, x, 0, height + 0.12, metal);
    pole(0.11, x, 0, 1.9, padding);
  }
  return out;
}

/** An 18-panel volleyball: a cube's faces, each in three stripes, made round. */
export function ballModel() {
  const radius = 0.105;
  const geometry = new BoxGeometry(1, 1, 1, 12, 12, 12);
  const at = geometry.getAttribute("position"), normal = geometry.getAttribute("normal");
  const v = new V();
  for (let i = 0; i < at.count; i++) {
    v.fromBufferAttribute(at, i).normalize();
    normal.setXYZ(i, v.x, v.y, v.z);
    at.setXYZ(i, v.x * radius, v.y * radius, v.z * radius);
  }
  const yellow = "#f6c527", blue = "#1f4c9e";
  const panels = (bands: string[], upright: boolean) => new MeshStandardMaterial({
    roughness: 0.55,
    map: painted(192, 192, ctx => {
      if (!upright) ctx.setTransform(0, 1, -1, 0, 192, 0);
      bands.forEach((band, i) => {
        ctx.fillStyle = band;
        ctx.fillRect(i * 64, 0, 64, 192);
      });
      ctx.fillStyle = "#53461f";
      for (const x of [0, 63, 127, 189]) ctx.fillRect(x, 0, 3, 192);
      for (const y of [0, 189]) ctx.fillRect(0, y, 192, 3);
    }),
  });
  // Neighbouring faces' stripes cross, as a volleyball's panels do.
  const x = panels([yellow, blue, yellow], true), y = panels([blue, yellow, blue], true), z = panels([yellow, yellow, blue], false);
  const ball = new Mesh(geometry, [x, x, y, y, z, z]);
  ball.castShadow = true;
  return ball;
}

/** A name over a player's head, the same size however far off. */
export function labelModel(text: string, tint: string) {
  const font = "600 30px system-ui, sans-serif";
  const probe = document.createElement("canvas").getContext("2d")!;
  probe.font = font;
  const width = Math.ceil(probe.measureText(text).width) + 48;
  const map = painted(width, 46, ctx => {
    ctx.fillStyle = "rgba(13, 18, 27, 0.78)";
    ctx.beginPath();
    ctx.roundRect(0, 0, width, 46, 10);
    ctx.fill();
    ctx.fillStyle = tint;
    ctx.beginPath();
    ctx.arc(18, 23, 7, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = "#fff";
    ctx.font = font;
    ctx.textBaseline = "middle";
    ctx.fillText(text, 34, 25);
  });
  const sprite = new Sprite(new SpriteMaterial({ map, sizeAttenuation: false, depthTest: false, transparent: true }));
  sprite.scale.set(0.03 * width / 46, 0.03, 1);
  sprite.center.set(0.5, 0);
  sprite.renderOrder = 2;
  return sprite;
}

/** A ring on the floor under the chosen player. */
export function ringModel() {
  const ring = new Mesh(new RingGeometry(0.4, 0.47, 48),
    new MeshBasicMaterial({ color: "#38e1ff", transparent: true, opacity: 0.85, depthWrite: false }));
  ring.position.z = 0.012;
  ring.visible = false;
  return ring;
}

/** Frees what a model holds. Pictures shared with the hall's cache stay. */
export function discard(model: Object3D) {
  model.traverse(node => {
    if (!(node instanceof Mesh || node instanceof Line || node instanceof Sprite)) return;
    if (!(node instanceof Sprite)) node.geometry.dispose();
    for (const material of Array.isArray(node.material) ? node.material : [node.material]) {
      (material as MeshBasicMaterial).map?.dispose();
      material.dispose();
    }
  });
  model.removeFromParent();
}
