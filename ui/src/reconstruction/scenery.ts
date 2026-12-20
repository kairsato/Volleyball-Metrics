// What stands still: the hall the video was filmed in (its floor, walls and
// whatever stands about, as cut from the video), the net, and the ball.

import {
  BackSide, BoxGeometry, BufferGeometry, CanvasTexture, CylinderGeometry, DoubleSide, Float32BufferAttribute, Group,
  Line, LineBasicMaterial, LineSegments, Mesh, MeshBasicMaterial, MeshStandardMaterial, Object3D, RepeatWrapping,
  RingGeometry, ShadowMaterial, Shape, ShapeGeometry, Sprite, SpriteMaterial, SRGBColorSpace, Texture, Vector2,
  Vector3 as V,
} from "three";
import type { Hall } from "../bindings/Hall";

/** The hall's pictures, by name, turned the way WebGL wants them. */
export async function pictures(hall: Hall, read: (name: string) => Promise<ArrayBuffer>) {
  const names = [hall.floor.file, ...hall.walls.map(w => w.file), ...hall.cards.map(c => c.file)];
  const loaded = await Promise.all(names.map(async name => {
    const blob = new Blob([await read(name)], { type: "image/png" });
    return [name, await createImageBitmap(blob, { imageOrientation: "flipY", premultiplyAlpha: "none" })] as const;
  }));
  return new Map(loaded);
}

function filmed(bitmap: ImageBitmap, anisotropy: number) {
  const map = new Texture(bitmap);
  map.flipY = false;
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = anisotropy;
  map.needsUpdate = true;
  return map;
}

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

const colour = ([r, g, b]: number[], k = 1) => `rgb(${r * k}, ${g * k}, ${b * k})`;

/**
 * The hall. Its walls and roof face inwards only, so looking in from outside
 * sees through the nearest of them.
 */
export function hallModel(hall: Hall, seen: Map<string, ImageBitmap>, anisotropy: number) {
  const out = new Group();
  // The pictures are shown as they were filmed, unlit.
  const flat = (name: string) => new MeshBasicMaterial({ map: filmed(seen.get(name)!, anisotropy), toneMapped: false });

  const round = corners(hall);
  const floor = new ShapeGeometry(new Shape(round.map(([x, y]) => new Vector2(x, y))));
  const at = floor.getAttribute("position"), uv = floor.getAttribute("uv");
  const { x0, y0, x1, y1 } = hall.floor;
  for (let i = 0; i < at.count; i++) uv.setXY(i, (at.getX(i) - x0) / (x1 - x0), (y1 - at.getY(i)) / (y1 - y0));
  out.add(new Mesh(floor, flat(hall.floor.file)));
  // Only the shadows show: the floor's picture stays as it is.
  const shade = new Mesh(floor.clone(), new ShadowMaterial({ opacity: 0.3, depthWrite: false }));
  shade.position.z = 0.003;
  shade.receiveShadow = true;
  out.add(shade);

  // What is over the pictured walls, for a roof that has to go higher: each
  // picture's top row carried up into plain paint.
  const above = new Group();
  above.name = "above";
  above.position.z = hall.height;
  above.visible = false;
  const [r, g, b] = hall.upper_colour;
  for (const wall of hall.walls) {
    const [from, to] = [new V(...wall.a, 0), new V(...wall.b, 0)];
    const top = new V(0, 0, hall.height);
    out.add(new Mesh(face(from, to, to.clone().add(top), from.clone().add(top)), flat(wall.file)));
    const picture = seen.get(wall.file)!;
    const paint = painted(512, 64, ctx => {
      // The pictures are held upside down, so the last row is the top one.
      ctx.drawImage(picture, 0, picture.height - 1, picture.width, 1, 0, 0, 512, 64);
      const fade = ctx.createLinearGradient(0, 64, 0, 0);
      fade.addColorStop(0, `rgba(${r}, ${g}, ${b}, 0)`);
      fade.addColorStop(0.5, `rgba(${r}, ${g}, ${b}, 1)`);
      ctx.fillStyle = fade;
      ctx.fillRect(0, 0, 512, 64);
    });
    const one = new V(0, 0, 1);
    above.add(new Mesh(face(from, to, to.clone().add(one), from.clone().add(one)),
      new MeshBasicMaterial({ map: paint, toneMapped: false })));
  }
  out.add(above);

  // The roof was never filmed, so it is a plain one with lights.
  const roof = painted(256, 256, ctx => {
    ctx.fillStyle = colour(hall.upper_colour, 0.62);
    ctx.fillRect(0, 0, 256, 256);
    ctx.fillStyle = colour(hall.upper_colour, 0.45);
    ctx.fillRect(0, 0, 256, 14);
    ctx.fillRect(0, 0, 8, 256);
    ctx.fillStyle = "#fdfbf2";
    ctx.fillRect(84, 112, 88, 30);
  });
  roof.wrapS = roof.wrapT = RepeatWrapping;
  roof.repeat.set(1 / 4.5, 1 / 4.5);
  const lid = new Mesh(floor.clone(), new MeshBasicMaterial({ map: roof, side: BackSide, toneMapped: false }));
  lid.geometry.setAttribute("uv", new Float32BufferAttribute(
    Array.from({ length: at.count }, (_, i) => [at.getX(i), at.getY(i)]).flat(), 2));
  lid.position.z = hall.height;
  lid.name = "roof";
  out.add(lid);

  for (const card of hall.cards) {
    const [fx, fy] = card.facing;
    const across = new V(-fy, fx, 0).multiplyScalar(card.width / 2);
    const middle = new V(...card.at, 0), top = new V(0, 0, card.top);
    const [a, b] = [middle.clone().sub(across), middle.clone().add(across)];
    const material = flat(card.file);
    material.alphaTest = 0.5;
    material.side = DoubleSide;
    const standing = new Mesh(face(a, b, b.clone().add(top), a.clone().add(top)), material);
    standing.castShadow = true;
    out.add(standing);
  }
  return out;
}

/**
 * Puts the hall's roof at `top`, or at the pictured walls' own `height` if
 * that is higher. Their height is taken, not measured: a ball seen to go
 * higher shows the real roof was.
 */
export function raiseRoof(model: Object3D, height: number, top: number) {
  const above = model.getObjectByName("above"), roof = model.getObjectByName("roof");
  if (!above || !roof) return;
  const more = Math.max(0, top - height);
  above.visible = more > 0;
  above.scale.z = more || 1;
  roof.position.z = height + more;
}

/** A court on its own, shown until the hall has been made from the video. */
export function plainCourt() {
  const map = painted(1500, 2400, ctx => {
    ctx.fillStyle = "#2f6f86";
    ctx.fillRect(0, 0, 1500, 2400);
    ctx.translate(300, 300);
    ctx.fillStyle = "#c98f55";
    ctx.fillRect(0, 0, 900, 1800);
    ctx.strokeStyle = ctx.fillStyle = "#f4f1ea";
    ctx.lineWidth = 5;
    ctx.strokeRect(2.5, 2.5, 895, 1795);
    for (const y of [600, 900, 1200]) ctx.fillRect(0, y - 2.5, 900, 5);
  });
  const out = new Group();
  const floor = new Mesh(new ShapeGeometry(new Shape([[-3, -3], [12, -3], [12, 21], [-3, 21]].map(p => new Vector2(...p)))),
    new MeshBasicMaterial({ toneMapped: false }));
  const uv = floor.geometry.getAttribute("uv");
  for (let i = 0; i < uv.count; i++) uv.setXY(i, (uv.getX(i) + 3) / 15, (uv.getY(i) + 3) / 24);
  floor.material.map = map;
  const shade = new Mesh(floor.geometry.clone(), new ShadowMaterial({ opacity: 0.3, depthWrite: false }));
  shade.position.z = 0.003;
  shade.receiveShadow = true;
  out.add(floor, shade);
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
