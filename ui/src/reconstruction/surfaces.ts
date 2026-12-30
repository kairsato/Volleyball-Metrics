// What the hall is made of: a wooden (or plain) floor with a volleyball court
// painted on it, its walls, and what the polished floor reflects. Everything is
// drawn from the hall's measured colours, never from filmed pixels, so it is
// clean all over and as sharp close up as it is far away.

import {
  CanvasTexture, Color, DoubleSide, HalfFloatType, LinearMipmapLinearFilter, Matrix4, NoColorSpace, type Object3D,
  PerspectiveCamera, RepeatWrapping, type Scene, ShaderMaterial, SRGBColorSpace, type Texture, Vector3, Vector4,
  type WebGLRenderer, WebGLRenderTarget,
} from "three";

export type RGB = [number, number, number];
export const seen = ([r, g, b]: RGB) => new Color().setRGB(r / 255, g / 255, b / 255, SRGBColorSpace);

/** A strip of the floor is this wide, and the picture of strips this long and wide. */
const STRIP = 0.07, TILE = 64 * STRIP;
/** The picture holds shades up to this much lighter than the floor's colour. */
const LIGHTEST = 1.5;

/** The colours are the middle ones filmed, with shade and wear in them: clean, they are this much lighter. */
const CLEAN = 1.14;
export const cleaned = (c: RGB) => seen(c).multiplyScalar(CLEAN);

/** The same numbers every time, so that the floor is. */
function chance(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

let laid: HTMLCanvasElement | null = null;
/** Strips of wood laid end to end, as shades of the floor's colour. */
function strips() {
  if (laid) return laid;
  const size = 2048, wide = size / 64;
  const next = chance(7);
  const image = new ImageData(size, size), out = image.data;
  // Grain runs along the strips: long streaks, a few pixels across.
  const across = 256, along = 64;
  const streaks = Float32Array.from({ length: across * along }, () => next() - 0.5);
  const streak = (x: number, row: number) => {
    const u = (x / size) * along, i = Math.floor(u), f = u - i, k = f * f * (3 - 2 * f);
    const from = (row % across) * along;
    return streaks[from + i % along] * (1 - k) + streaks[from + (i + 1) % along] * k;
  };
  for (let strip = 0; strip < 64; strip++) {
    const start = Math.floor(next() * size);
    for (let x = 0; x < size;) {
      // Pieces 25 to 60 cm long, the last one what is left.
      let long = Math.round((0.25 + next() * 0.35) / TILE * size);
      if (size - x - long < 0.25 / TILE * size) long = size - x;
      const shade = 1 + (next() + next() + next() - 1.5) * 0.12, warm = (next() - 0.5) * 0.07;
      const grain = Math.floor(next() * across), strength = 0.05 + next() * 0.09;
      for (let i = 0; i < long; i++) {
        const px = (start + x + i) % size;
        const end = Math.min(i, long - 1 - i);
        for (let j = 0; j < wide; j++) {
          const side = Math.min(j, wide - 1 - j);
          const joint = (end < 1 ? 0.72 : 1) * (side < 1 ? 0.86 : 1);
          const v = shade * joint * (1 + strength * (streak(px, grain + j) + 0.6 * streak((px * 3) % size, grain + 97 + (j >> 1))));
          const at = ((strip * wide + j) * size + px) * 4;
          out[at] = v * (1 + warm * 0.5) / LIGHTEST * 255;
          out[at + 1] = v / LIGHTEST * 255;
          out[at + 2] = v * (1 - warm) / LIGHTEST * 255;
          out[at + 3] = 255;
        }
      }
      x += long;
    }
  }
  laid = document.createElement("canvas");
  laid.width = laid.height = size;
  laid.getContext("2d")!.putImageData(image, 0, 0);
  return laid;
}

const SHARED = /* glsl */`
  // How much of a pixel w wide, at x, lies between a and b.
  float cover(float x, float a, float b, float w) {
    return (clamp(x + 0.5 * w, a, b) - clamp(x - 0.5 * w, a, b)) / w;
  }
  float hash(float n) { return fract(sin(n * 127.1 + 11.7) * 43758.5453); }
  float wave(float x) {
    float i = floor(x), f = fract(x);
    return mix(hash(i), hash(i + 1.0), f * f * (3.0 - 2.0 * f)) - 0.5;
  }
  // Detail too fine for a pixel w wide fades out instead of shimmering.
  float fine(float x, float often, float w) { return wave(x * often) * (1.0 - smoothstep(0.25, 0.8, w * often)); }
`;
const PLACE = /* glsl */`
  varying vec3 at;
  varying vec2 vUv;
  void main() {
    vUv = uv;
    vec4 world = modelMatrix * vec4(position, 1.0);
    at = world.xyz;
    gl_Position = projectionMatrix * viewMatrix * world;
  }
`;

export type FloorLook = {
  colour: RGB;
  /** Which way the boards run; null for a floor that isn't wood. */
  boards: "across" | "along" | null;
  /** The light's colour, for the white of the lines. */
  light: RGB;
  /** The foot of each wall, as two points. */
  walls: { a: [number, number]; b: [number, number] }[];
};

/** The floor, the same all over, with the lines of a volleyball court and no others. */
export function floorMaterial(look: FloorLook, anisotropy: number) {
  const map: Texture = new CanvasTexture(strips());
  map.colorSpace = NoColorSpace;
  map.wrapS = map.wrapT = RepeatWrapping;
  map.minFilter = LinearMipmapLinearFilter;
  map.anisotropy = anisotropy;
  const light = seen(look.light), most = Math.max(light.r, light.g, light.b, 0.01);
  const material = new ShaderMaterial({
    uniforms: {
      strips: { value: map },
      wood: { value: look.boards ? 1 : 0 },
      along: { value: look.boards === "along" ? 1 : 0 },
      colour: { value: cleaned(look.colour) },
      paint: { value: new Color(1, 1, 1).lerp(light.multiplyScalar(1 / most), 0.4).multiplyScalar(0.86) },
      // Each wall's foot as a line: how far a point is inside it.
      edges: {
        value: Array.from({ length: 4 }, (_, i) => {
          const wall = look.walls[i];
          if (!wall) return new Vector4(0, 0, 0, 100);
          const [x, y] = [wall.b[0] - wall.a[0], wall.b[1] - wall.a[1]], long = Math.hypot(x, y) || 1;
          const [nx, ny] = [y / long, -x / long];
          const inward = nx * (4.5 - wall.a[0]) + ny * (9 - wall.a[1]) < 0 ? -1 : 1;
          return new Vector4(nx * inward, ny * inward, 0, -(nx * wall.a[0] + ny * wall.a[1]) * inward);
        }),
      },
      reflected: { value: null },
      toReflected: { value: new Matrix4() },
      texel: { value: new Vector3() },
    },
    vertexShader: PLACE,
    fragmentShader: /* glsl */`
      uniform sampler2D strips, reflected;
      uniform float wood, along;
      uniform vec3 colour, paint, texel;
      uniform vec4 edges[4];
      uniform mat4 toReflected;
      varying vec3 at;
      ${SHARED}
      void main() {
        vec2 p = at.xy, w = max(fwidth(p), vec2(1e-5));
        // Every few strips are slid along, so the picture of them never shows it repeats.
        vec2 q = mix(p, p.yx, along);
        float few = floor(q.y / ${(STRIP * 4).toFixed(3)});
        vec2 lay = vec2(q.x + hash(few) * 40.0, q.y) / ${TILE.toFixed(3)};
        vec3 shade = textureGrad(strips, lay, dFdx(q) / ${TILE.toFixed(3)}, dFdy(q) / ${TILE.toFixed(3)}).rgb * ${LIGHTEST.toFixed(2)};
        shade = mix(vec3(1.0), shade, wood);
        vec3 base = colour * shade;

        // The court: 9 by 18 m to the outside of its lines, 5 cm wide, the attack
        // lines' far edges 3 m from the middle of the net.
        float inX = cover(p.x, 0.0, 9.0, w.x);
        float lines = inX * cover(p.y, 0.0, 18.0, w.y)
          - cover(p.x, 0.05, 8.95, w.x) * cover(p.y, 0.05, 17.95, w.y);
        lines = max(lines, inX * (cover(p.y, 8.975, 9.025, w.y) + cover(p.y, 6.0, 6.05, w.y) + cover(p.y, 11.95, 12.0, w.y)));
        base = mix(base, paint * mix(1.0, shade.g, 0.25), clamp(lines, 0.0, 1.0) * 0.96);

        // Less light gets into the foot of the walls.
        for (int i = 0; i < 4; i++) {
          float d = dot(edges[i].xy, p) + edges[i].w;
          base *= mix(0.72, 1.0, smoothstep(-0.1, 1.3, d));
        }

        // Varnish: more of a mirror the lower it is looked along, and a rough one.
        if (texel.x > 0.0) {
          vec3 look = normalize(cameraPosition - at);
          float shine = 0.05 + 0.6 * pow(1.0 - clamp(look.z, 0.0, 1.0), 3.5);
          vec4 m = toReflected * vec4(at, 1.0);
          vec2 uv = m.xy / m.w + (shade.rg - 1.0) * 0.012;
          vec3 sum = vec3(0.0);
          for (int i = 0; i < 12; i++) {
            float turn = float(i) * 2.39996, out_ = sqrt((float(i) + 0.5) / 12.0);
            sum += min(textureLod(reflected, uv + vec2(texel.x / texel.y * cos(turn), 3.0 * sin(turn)) * out_ * 0.008, 1.5).rgb, vec3(5.0));
          }
          base = mix(base, sum / 12.0, shine);
        }
        gl_FragColor = vec4(base, 1.0);
        #include <colorspace_fragment>
      }
    `,
    side: DoubleSide,
  });
  material.addEventListener("dispose", () => map.dispose());
  return material;
}

export type WallLook = {
  /** Metres from end to end. */
  length: number;
  /** Its colours from the floor up, each to its `top`. */
  bands: { top: number; colour: RGB }[];
};

/** Orange to yellow-brown: timber panels rather than paint. */
export const timber = ([r, g, b]: RGB) => r > g && g > b && r - b > 0.2 * r;

/** One wall: timber panels or paint, a rail where they meet, a skirting board. */
export function wallMaterial({ length, bands }: WallLook) {
  const low = bands[0], high = bands[bands.length - 1];
  return new ShaderMaterial({
    uniforms: {
      span: { value: length },
      /** Where the roof is. */
      roof: { value: high.top },
      joint: { value: bands.length > 1 ? low.top : 0 },
      low: { value: cleaned(low.colour) },
      high: { value: cleaned(high.colour) },
      timbered: { value: [Number(timber(low.colour)), Number(bands.length === 1 && timber(high.colour))] },
    },
    vertexShader: PLACE,
    fragmentShader: /* glsl */`
      uniform float span, roof, joint, timbered[2];
      uniform vec3 low, high;
      varying vec3 at;
      varying vec2 vUv;
      ${SHARED}
      // A groove this wide every so far, softened to the pixel.
      float groove(float x, float every, float wide, float w) {
        float d = abs(fract(x / every + 0.5) - 0.5) * every;
        return cover(d, -wide, wide * 0.5, w) * min(1.0, 3.0 * wide / w + 0.15);
      }
      vec3 panels(vec3 base, float x, float z, vec2 w) {
        float every = span / max(1.0, floor(span / 1.2 + 0.5));
        float tall = step(2.45, z);
        float tone = 1.0 + 0.07 * (hash(floor(x / every) + tall * 57.0) - 0.5);
        tone += 0.05 * fine(x + 0.02 * wave(z * 1.7), 55.0, w.x) + 0.05 * fine(x, 14.0, w.x);
        float cut = max(groove(x, every, 0.012, w.x), joint > 3.0 ? cover(z, 2.444, 2.456, w.y) : 0.0);
        return base * tone * (1.0 - 0.45 * cut);
      }
      void main() {
        float x = vUv.x * span, z = at.z;
        vec2 w = max(vec2(fwidth(x), fwidth(z)), vec2(1e-5));
        vec3 under = timbered[0] > 0.5 ? panels(low, x, z, w) : low;
        vec3 over = timbered[1] > 0.5 ? panels(high, x, z, w) : high;

        // Lamps by the walls wash down them.
        float lamp = 0.5 + 0.5 * cos(6.28318 * x / (span / max(1.0, floor(span / 3.6 + 0.5))));
        over *= 0.96 + 0.3 * lamp * lamp * exp(-(roof - z) / 2.4);

        vec3 base = mix(over, under, joint > 0.0 ? cover(z, -1.0, joint, w.y) : 0.0);
        if (joint > 0.0) {
          base = mix(base, mix(high, vec3(0.9), 0.3), cover(z, joint - 0.03, joint + 0.03, w.y));
          base *= 1.0 - 0.35 * smoothstep(joint - 0.16, joint - 0.03, z) * step(z, joint - 0.03);
        }
        base = mix(base, low * 0.42, cover(z, -1.0, 0.1, w.y));

        // Less light gets into the corners.
        base *= mix(0.78, 1.0, smoothstep(0.0, 1.8, min(x, span - x)));
        base *= mix(0.84, 1.0, smoothstep(0.0, 1.0, z)) * mix(0.8, 1.0, smoothstep(0.0, 1.0, roof - z));
        gl_FragColor = vec4(base, 1.0);
        #include <colorspace_fragment>
      }
    `,
  });
}

/** The roof's underside: ribbed sheeting, running the way of `ribs`. */
export function roofMaterial(colour: Color, ribs: "x" | "y") {
  return new ShaderMaterial({
    uniforms: { colour: { value: colour } },
    vertexShader: PLACE,
    fragmentShader: /* glsl */`
      uniform vec3 colour;
      varying vec3 at;
      ${SHARED}
      void main() {
        float x = at.${ribs === "x" ? "y" : "x"}, w = max(fwidth(x), 1e-5);
        float rib = cos(6.28318 * x / 0.3) * (1.0 - smoothstep(0.08, 0.2, w));
        gl_FragColor = vec4(colour * (1.0 + 0.09 * rib), 1.0);
        #include <colorspace_fragment>
      }
    `,
    side: DoubleSide,
  });
}

/**
 * What the floor reflects: `scene` drawn from under it, at half size. One for
 * each picture that is drawn, as each has its own size and camera.
 */
export function mirror(renderer: WebGLRenderer, scene: Scene) {
  const target = new WebGLRenderTarget(2, 2, { type: HalfFloatType, minFilter: LinearMipmapLinearFilter, generateMipmaps: true });
  const under = new PerspectiveCamera();
  under.matrixAutoUpdate = under.matrixWorldAutoUpdate = false;
  const flip = new Matrix4().makeScale(1, 1, -1), turned = new Matrix4().makeScale(-1, 1, 1);
  const half = new Matrix4().set(0.5, 0, 0, 0.5, 0, 0.5, 0, 0.5, 0, 0, 0.5, 0.5, 0, 0, 0, 1);
  return {
    /** Draws what is in `reflect` as `camera` would see it in the floor of `setting`. */
    draw(camera: PerspectiveCamera, setting: Object3D, reflect: Set<Object3D>, width: number, height: number) {
      const floor = setting.getObjectByName("floor") as { material: ShaderMaterial } & Object3D | undefined;
      if (!floor || width < 2 || height < 2) return;
      const { uniforms } = floor.material;
      const [w, h] = [Math.ceil(width / 2), Math.ceil(height / 2)];
      if (target.width !== w || target.height !== h) target.setSize(w, h);
      camera.updateMatrixWorld();
      // Mirrored in the floor, and again left to right, so that faces still face the same way.
      under.matrixWorld.copy(flip).multiply(camera.matrixWorld).multiply(turned);
      under.matrixWorldInverse.copy(under.matrixWorld).invert();
      under.projectionMatrix.copy(camera.projectionMatrix);
      under.projectionMatrixInverse.copy(camera.projectionMatrixInverse);
      const hidden = scene.children.filter(o => o.visible && !(o as { isLight?: boolean }).isLight && !reflect.has(o));
      const laid = setting.children.filter(o => o.visible && o.userData.laid);
      for (const o of [...hidden, ...laid]) o.visible = false;
      renderer.setRenderTarget(target);
      renderer.render(scene, under);
      renderer.setRenderTarget(null);
      for (const o of [...hidden, ...laid]) o.visible = true;
      uniforms.reflected.value = target.texture;
      uniforms.toReflected.value.copy(half).multiply(under.projectionMatrix).multiply(under.matrixWorldInverse);
      uniforms.texel.value.set(1 / w, 1 / h, 0);
    },
    dispose() {
      target.dispose();
    },
  };
}
