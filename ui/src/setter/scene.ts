// Predictive insights in 3D: the hall (or a plain court), the net, everyone on
// court as they moved, and over the receiver, setter and hitter in gold a better
// play: each player's better body, starting from where and how they really
// were and gone once their touch is done; the better pass and set and their
// flights; where each touch could best have been made from. The court too:
// how much of it the team covered as the ball came over, the other side as it
// was attacked, and the open court past them, red and green.
//
// Two screens show it. One, the map, is always from above: the whole court as the
// ball is received, only the team's half as it is set, the whole court again as it
// is attacked, unless the viewer keeps it on one of the two. The other is the viewer's own: side-on to whichever flight the ball
// is in to begin with, its peak in the middle and a player either
// side, or from behind the team's end line, round one player, from overhead,
// through a player's eyes or the opposing middle blocker's, from where the
// camera stood, or flown about freely.

import {
  BufferGeometry, CircleGeometry, Color, CylinderGeometry, DirectionalLight, DoubleSide, Float32BufferAttribute, Group, HemisphereLight,
  Line, LineBasicMaterial, LineDashedMaterial, type Material, MathUtils, Mesh, MeshBasicMaterial, MeshStandardMaterial, type Object3D,
  PCFSoftShadowMap, PerspectiveCamera, PMREMGenerator, Quaternion, RingGeometry, Scene, SphereGeometry, Vector3 as V,
  WebGLRenderer,
} from "three";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import type { Body } from "../bindings/Body";
import type { Hall } from "../bindings/Hall";
import type { Lens } from "../bindings/Lens";
import type { Play } from "../bindings/Play";
import type { Placed } from "../bindings/Placed";
import type { OnCourt } from "../bindings/OnCourt";
import type { Zones } from "../bindings/Zones";
import { Figure, type Kit } from "../reconstruction/avatars";
import { ballAt, emptyPose, heldAt, poseAt } from "../reconstruction/motion";
import { ballModel, corners, discard, hallModel, netModel, openRoof, plainCourt, raiseRoof } from "../reconstruction/scenery";
import { mirror } from "../reconstruction/surfaces";
import { FASTER, rolled, steering } from "../steer";
import { ballSeen, ballSpeed, flightAt, flights, flying, LEAD, sideOnly, touchAt, type Cover, type Flight, type Flown, type Touch } from "./moments";
import { BONES, bodyAt, LEFT, type P3 } from "./picture";
import { distance, pace } from "../units";

export type Look = "flight" | "baseline" | "behind" | "side" | "front" | "above" | "first" | "blocker" | "free" | "filmed";
export type Role = "receiver" | "setter" | "hitter";
export type Tab = "overview" | "receive" | "set" | "attack";
export type Shown = { body: boolean; skeleton: boolean; better: boolean; paths: boolean; zones: boolean };
export type Dressed = { look: string; kit: Kit };
export const GOLD = "#ffc94d";
export const THEIRS = { left: "#38e1ff", right: "#ffb454" };
export const OURS_MARK = "#7fd3ff";
export const THEIRS_MARK = "#ff8a7a";
const ROLES: Role[] = ["receiver", "setter", "hitter"];
const ROLE_OF: Record<Touch, Role> = { receive: "receiver", set: "setter", attack: "hitter" };

const UP = new V(0, 0, 1);
const { clamp } = MathUtils;
const ease = (f: number) => {
  const k = clamp(f, 0, 1);
  return k * k * (3 - 2 * k);
};
/** How long a better body takes to come and go. */
const FADE_MS = 200;
/** How long a camera takes to go from one view to the next, on the viewer's own clock. */
const TURN_MS = 650;
/** The most the side-on camera looks down, in degrees. */
const STEEPEST = 24;

/** Goes smoothly to each new view whenever `key` changes: from where it had got
 *  to and as fast as it was going, so a view changed on the way never jerks. */
function glide() {
  let key: string | null = null, start: number[] = [], pace: number[] = [], now: number[] = [], going: number[] = [], since = 0, last = 0;
  return {
    /** Where the view is now on its way to `to`, and whether it has got there. */
    towards(next: string, to: number[], turning = -1): [number[], boolean] {
      const t = performance.now();
      if (key === null) since = -Infinity;
      // Already moving, it goes on from the picture before without a stop.
      else if (key !== next) [start, pace, since] = [[...now], [...going], going.some(v => v !== 0) ? last : t];
      [key, last] = [next, t];
      const k = (t - since) / TURN_MS;
      if (k >= 1) {
        [now, going] = [to, to.map(() => 0)];
        return [now, true];
      }
      // Starts and ends with no jolt: the speed and its change both run out at the end.
      const k2 = k * k, k3 = k2 * k;
      const left = 1 - 10 * k3 + 15 * k2 * k2 - 6 * k2 * k3, carried = k - 6 * k3 + 8 * k2 * k2 - 3 * k2 * k3;
      const leaving = -30 * k2 * (1 - k) ** 2, carrying = 1 - 18 * k2 + 32 * k3 - 15 * k2 * k2;
      now = to.map((v, i) => {
        // An angle goes the short way round.
        const from = i === turning ? v - Math.atan2(Math.sin(v - start[i]), Math.cos(v - start[i])) : start[i];
        going[i] = (from - v) * leaving + pace[i] * carrying;
        return v + (from - v) * left + pace[i] * carried;
      });
      return [now, false];
    },
    /** The next view is cut to. */
    cut() {
      key = null;
    },
  };
}

/** A point on a half of the court: across from that team's left, back from the net. */
export function onHalf(side: number, across: number, off: number): [number, number] {
  return [side < 0 ? across : 9 - across, 9 + side * off];
}

/** The colour of a square of court: green good for the team looked at, red not, dark red behind the block. */
export function zoneColour(good: number): [number, number, number, number] {
  if (good <= -1) return [0.55, 0.08, 0.1, 0.55];
  if (good > 0) return [0.18, 0.8, 0.44, 0.22 + 0.4 * Math.min(1, good)];
  return [0.91, 0.3, 0.24, 0.22 + 0.4 * Math.min(1, -good)];
}

/** A skeleton of rods and balls, moved each frame, faded in and out. */
function skeleton(colour: (bone: [number, number]) => string, radius: number, overall: boolean) {
  const group = new Group();
  const rod = new CylinderGeometry(radius, radius, 1, 8, 1);
  const knob = new SphereGeometry(radius * 1.6, 10, 8);
  const base = overall ? 0.95 : 0.85;
  const materials = new Map<string, MeshBasicMaterial>();
  const material = (c: string) => {
    let m = materials.get(c);
    if (!m) {
      // Seen through everything, so it can be held against the body it covers.
      m = new MeshBasicMaterial({ color: c, transparent: true, opacity: base, depthTest: !overall });
      materials.set(c, m);
    }
    return m;
  };
  const rods = BONES.map(bone => {
    const mesh = new Mesh(rod, material(colour(bone)));
    mesh.renderOrder = overall ? 5 : 3;
    group.add(mesh);
    return mesh;
  });
  const knobs = [5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16].map(i => {
    const mesh = new Mesh(knob, material(colour([i, i])));
    mesh.renderOrder = overall ? 5 : 3;
    group.add(mesh);
    return [i, mesh] as const;
  });
  const head = new Mesh(new SphereGeometry(1, 16, 12), material(colour([0, 0])));
  head.renderOrder = overall ? 5 : 3;
  group.add(head);
  // Nothing to see till it is given a body.
  group.visible = false;
  const along = new V(0, 1, 0), a = new V(), b = new V(), q = new Quaternion();
  return {
    group,
    set(points: P3[] | null, headless = false, alpha = 1) {
      group.visible = !!points && alpha > 0.01;
      if (!points || !group.visible) return;
      for (const m of materials.values()) m.opacity = base * alpha;
      BONES.forEach(([i, j], k) => {
        a.fromArray(points[i]);
        b.fromArray(points[j]);
        const length = a.distanceTo(b);
        const mesh = rods[k];
        mesh.visible = !headless || i > 4;
        mesh.position.copy(a).add(b).multiplyScalar(0.5);
        mesh.scale.set(1, Math.max(length, 1e-4), 1);
        q.setFromUnitVectors(along, b.sub(a).normalize());
        mesh.quaternion.copy(q);
      });
      for (const [i, mesh] of knobs) mesh.position.fromArray(points[i]);
      // The head, round the ears and nose.
      head.visible = !headless;
      a.fromArray(points[3]).add(b.fromArray(points[4])).multiplyScalar(0.5);
      const size = Math.max(0.07, a.distanceTo(b.fromArray(points[3])) * 1.25);
      head.position.copy(a).lerp(b.fromArray(points[0]), 0.35);
      head.scale.setScalar(size);
    },
    dispose() {
      rod.dispose();
      knob.dispose();
      head.geometry.dispose();
      for (const m of materials.values()) m.dispose();
      group.removeFromParent();
    },
  };
}

function pathLine(points: P3[], colour: string, dashed: boolean, opacity = 0.85) {
  const geometry = new BufferGeometry().setAttribute("position", new Float32BufferAttribute(points.flat(), 3));
  const material = dashed
    ? new LineDashedMaterial({ color: colour, dashSize: 0.22, gapSize: 0.14, transparent: true, opacity, depthTest: false })
    : new LineBasicMaterial({ color: colour, transparent: true, opacity });
  const line = new Line(geometry, material);
  if (dashed) line.computeLineDistances();
  line.renderOrder = 4;
  line.frustumCulled = false;
  return line;
}

/** A ring on the floor. */
function ringAt(p: P3 | number[], size: number, colour = GOLD, opacity = 0.9) {
  const ring = new Mesh(new RingGeometry(size * 0.78, size, 48),
    new MeshBasicMaterial({ color: colour, transparent: true, opacity, depthWrite: false }));
  ring.position.set(p[0], p[1], 0.014);
  ring.renderOrder = 2;
  return ring;
}

/** A circle drawn round `p` on the floor, dashed. */
function circleAt(p: P3 | number[], radius: number, colour: string) {
  const points: P3[] = [];
  for (let i = 0; i <= 64; i++) {
    const a = (i / 64) * Math.PI * 2;
    points.push([p[0] + Math.cos(a) * radius, p[1] + Math.sin(a) * radius, 0.02]);
  }
  return pathLine(points, colour, true, 0.75);
}

/** The squares of a half of the court, coloured by how they went. */
function zonesModel(z: Zones) {
  const positions: number[] = [];
  const colours: number[] = [];
  const gap = 0.03;
  for (let j = 0; j < z.deep; j++) {
    for (let i = 0; i < z.across; i++) {
      const c = zoneColour(z.good[j * z.across + i]);
      const corners = [
        onHalf(z.side, i * z.cell + gap, j * z.cell + gap), onHalf(z.side, (i + 1) * z.cell - gap, j * z.cell + gap),
        onHalf(z.side, (i + 1) * z.cell - gap, (j + 1) * z.cell - gap), onHalf(z.side, i * z.cell + gap, (j + 1) * z.cell - gap),
      ];
      for (const k of [0, 1, 2, 0, 2, 3]) {
        positions.push(corners[k][0], corners[k][1], 0.011);
        colours.push(...c);
      }
    }
  }
  const geometry = new BufferGeometry()
    .setAttribute("position", new Float32BufferAttribute(positions, 3))
    .setAttribute("color", new Float32BufferAttribute(colours, 4));
  const mesh = new Mesh(geometry, new MeshBasicMaterial({ vertexColors: true, transparent: true, depthWrite: false, side: DoubleSide }));
  mesh.renderOrder = 1;
  return mesh;
}

/** Players stood on the court, as discs. */
function markers(players: Placed[], colour: string) {
  const group = new Group();
  const disc = new CircleGeometry(0.3, 32);
  const fill = new MeshBasicMaterial({ color: colour, transparent: true, opacity: 0.55, depthWrite: false });
  for (const p of players) {
    const mesh = new Mesh(disc, fill);
    mesh.position.set(p.at[0], p.at[1], 0.016);
    mesh.renderOrder = 2;
    group.add(mesh, ringAt([p.at[0], p.at[1], 0], p.blocking ? 0.42 : 0.36, colour, 0.95));
  }
  return group;
}

/** A figure dressed for one player, made again when how they look changes. */
function dresser(scene: Scene, events: { failed(error: unknown): void }, redraw: () => void) {
  let figure: Figure | null = null;
  let made = "";
  let disposed = false;
  return {
    get figure() {
      return figure;
    },
    dress(body: Body | null, dressed: string, kit: Kit) {
      const wanted = body ? `${dressed}|${body.height.toFixed(2)}|${[kit.shirt, kit.shorts, kit.hair].map(c => c.getHexString())}` : "";
      if (wanted === made) return;
      made = wanted;
      if (!body) {
        figure?.dispose();
        figure = null;
        return;
      }
      Figure.load(dressed, body.height, kit).then(f => {
        if (disposed || made !== wanted) return f.dispose();
        figure?.dispose();
        figure = f;
        scene.add(f.root);
        redraw();
      }).catch(error => events.failed(error));
    },
    dispose() {
      disposed = true;
      figure?.dispose();
    },
  };
}

/** One player in the play: as they were, and as the better play has them. */
type Actor = {
  real: Body | null;
  better: Body | null;
  /** When the better body is shown: from, to. */
  window: [number, number];
  /** Where their touch is, and which way it goes from there, along the floor. */
  at: V;
  line: V;
};

/** A flight, side-on: the middle of the picture on the floor, square across the
 *  flight, how far it goes either way from the middle, and its highest. */
type Arc = { middle: V; across: V; half: number; top: number };

/** A canvas shown on the page, drawn on from the one renderer. */
type Screen = { canvas: HTMLCanvasElement; ink: CanvasRenderingContext2D; w: number; h: number; polish: ReturnType<typeof mirror> };

export function studio(
  canvases: { directed: HTMLCanvasElement; own: HTMLCanvasElement },
  events: { lost(): void; failed(error: unknown): void; moved(): void; flown(): void },
) {
  const renderer = new WebGLRenderer({ antialias: true });
  const ratio = Math.min(window.devicePixelRatio, 1.75);
  renderer.setPixelRatio(1);
  renderer.setScissorTest(true);
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = PCFSoftShadowMap;
  renderer.shadowMap.autoUpdate = false;
  const anisotropy = renderer.capabilities.getMaxAnisotropy();
  const scene = new Scene();
  scene.background = new Color("#0e141d");
  const camera = new PerspectiveCamera(45, 1, 0.03, 300);
  camera.up.copy(UP);
  const screenOf = (canvas: HTMLCanvasElement): Screen => ({ canvas, ink: canvas.getContext("2d")!, w: 0, h: 0, polish: mirror(renderer, scene) });
  const directed = screenOf(canvases.directed), own = screenOf(canvases.own);
  const canvas = canvases.own;

  // The same light as the reconstruction's.
  const sky = new HemisphereLight(0xffffff, 0xbdb6ae, 2.4);
  sky.position.copy(UP);
  const lamp = new DirectionalLight(0xffffff, 1.6);
  lamp.position.set(9.5, 5, 16);
  lamp.target.position.set(4.5, 9, 0);
  lamp.castShadow = true;
  lamp.shadow.mapSize.set(2048, 2048);
  lamp.shadow.bias = -0.0004;
  lamp.shadow.normalBias = 0.02;
  Object.assign(lamp.shadow.camera, { left: -13, right: 13, top: 15, bottom: -15, near: 2, far: 40 });
  scene.add(sky, lamp, lamp.target);
  const pmrem = new PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  const environment = pmrem.fromScene(room, 0.04).texture;
  scene.environment = environment;
  scene.environmentIntensity = 0.55;
  scene.environmentRotation.set(Math.PI / 2, 0, 0);

  let setting: Group = plainCourt(anisotropy);
  let net = netModel(2.43), netHeight = 2.43;
  const ball = ballModel();
  const ghostMaterial = new MeshStandardMaterial({ color: GOLD, emissive: GOLD, emissiveIntensity: 0.35, transparent: true, opacity: 0.8 });
  const ghosts = [0, 1, 2].map(() => new Mesh(new SphereGeometry(0.105, 24, 16), ghostMaterial));
  scene.add(setting, net, ball, ...ghosts);
  // No ball until there is a play.
  for (const b of [ball, ...ghosts]) b.visible = false;

  const redraw = () => { dirty = true; };
  const people = Object.fromEntries(ROLES.map(r => [r, {
    better: skeleton(() => GOLD, 0.017, true),
  }])) as Record<Role, { better: ReturnType<typeof skeleton> }>;
  for (const p of Object.values(people)) scene.add(p.better.group);
  // Everyone on court, both teams, there through the whole play.
  type Player = { dress: ReturnType<typeof dresser>; bones: ReturnType<typeof skeleton>; who: OnCourt | null };
  const court: Player[] = [];
  function player(): Player {
    const bones = skeleton(([, j]) => (LEFT.has(j) ? THEIRS.left : THEIRS.right), 0.014, false);
    scene.add(bones.group);
    return { dress: dresser(scene, events, redraw), bones, who: null };
  }

  // What is drawn on the court, for which touch, when it shows, and whether
  // it is the better play's, the real one's, a map of the court, or a mark that
  // only means anything on the map, seen from overhead.
  type Kind = "better" | "real" | "zones" | "marks";
  type Drawn = {
    model: Line | Mesh | Group; from: number; to: number; kind: Kind; touches: Touch[]; inks: [Material, number][]; alpha: number;
    /** The flight this is the line of, if it is one: there only while the ball is in it. */
    flown?: Flown;
  };
  let drawn: Drawn[] = [];

  let play: Play | null = null;
  let lens: Lens | null = null;
  let hall: Hall | null = null;
  let actors: Record<Role, Actor> | null = null;
  let flown: Flown[] = [];
  let arcs: Partial<Record<Flight, Arc>> = {};
  const above = glide(), beside = glide();
  let shown: Shown = { body: true, skeleton: false, better: true, paths: true, zones: true };
  let tab: Tab = "overview";
  let cover: Cover = "auto";

  // Where the viewer's own view looks from. Taken over by dragging, it circles.
  let look: Look | "orbit" = "flight";
  const focus = new V(4.5, 9, 1.2);
  const orbit = { yaw: 0, pitch: 0.25, distance: 4.5, fov: 45 };
  const free = { at: new V(4.5, 0, 3), yaw: 0, pitch: -0.15, fov: 60 };
  const keys = steering();
  /** How far in front of the camera what it looks at is, for taking over. */
  let reach = 8;
  let zoom = 1;
  let facing: Touch = "set";
  let side = -1;
  let dirty = true, drawnAt = NaN, last = performance.now();

  const aspect = () => camera.aspect || 1;
  /** The lens: how wide. */
  function lensed(fov: number, near = 0.03) {
    if (camera.fov === fov && camera.near === near) return;
    camera.fov = fov;
    camera.near = near;
    camera.updateProjectionMatrix();
  }

  function filmed(at: V) {
    if (!lens) return;
    camera.up.copy(UP);
    camera.position.set(...lens.eye);
    const wide = 0.5 / lens.focal, tall = wide * lens.aspect;
    // Closer in on the player: the camera's own view of them, a third as wide.
    lensed(2 * MathUtils.radToDeg(Math.atan(aspect() >= wide / tall ? tall : wide / aspect())) / 3);
    camera.lookAt(at);
    reach = camera.position.distanceTo(at);
  }

  /** The touch the viewer's own view is of. */
  const touch = (ms: number): Touch => (tab !== "overview" ? tab : play ? touchAt(play, ms) : "set");

  /** How each flight, real and better, is taken in from its side. */
  function arcsOf(p: Play): Partial<Record<Flight, Arc>> {
    const s = p.set, a = p.attack;
    const into = onHalf(-side, 4.5, 6);
    // A ball sent off the court or up into the roof doesn't shrink the rest of the view.
    const high = Math.max(3.2, ...(a?.ideal ?? []).map(b => b[1][2])) + 1;
    const near = (q: P3) => q[0] > -1.5 && q[0] < 10.5 && q[1] > -2 && q[1] < 20 && q[2] < high;
    const arc = (flight: Flight): Arc => {
      const pathOf = (better: boolean) => flown.find(f => f.flight === flight && f.better === better)?.path.map(b => b[1]) ?? [];
      let real = pathOf(false);
      const better = pathOf(true);
      const off = flight === "attack" ? real.findIndex(q => !near(q)) : -1;
      if (off >= 0) real = real.slice(0, off);
      // With no flight to go by, where it would have been.
      const otherwise: P3[] = flight === "attack" ? [a?.hit ?? s.target, [into[0], into[1], 0]] : [s.scene.contact, s.target];
      const main = real.length > 1 ? real : better.length > 1 ? better : otherwise;
      const all = [...main, ...better];
      const first = main[0], last = main[main.length - 1];
      const along = new V(last[0] - first[0], last[1] - first[1], 0);
      if (along.length() < 0.8 && better.length > 1) along.set(better[better.length - 1][0] - better[0][0], better[better.length - 1][1] - better[0][1], 0);
      if (along.length() < 0.3) along.set(1, 0, 0);
      along.normalize();
      const spot = (q: P3) => (q[0] - first[0]) * along.x + (q[1] - first[1]) * along.y;
      const spots = all.map(spot), [low, high] = [Math.min(...spots), Math.max(...spots)];
      // Its peak in the middle, when it goes up and comes down between the two
      // players. A ball that only falls is centred between them.
      const top = main.reduce((up, q) => (q[2] > up[2] ? q : up));
      const [end, peak] = [spot(last), spot(top)];
      const arched = top[2] > Math.max(first[2], last[2]) + 0.2 && peak > end * 0.2 && peak < end * 0.8;
      const centre = arched ? peak : (low + high) / 2;
      return {
        middle: new V(first[0], first[1], 0).addScaledVector(along, centre),
        across: new V(-along.y, along.x, 0),
        half: Math.max(centre - low, high - centre),
        top: Math.max(2.6, ...all.map(q => q[2])),
      };
    };
    return Object.fromEntries(flown.filter(f => !f.better).map(f => [f.flight, arc(f.flight)]));
  }

  /** Side-on to `flight`: the picture parallel to it, its peak above the
   *  middle, whoever sends it and whoever it goes to either side. */
  function parallel(flight: Flight | null) {
    const a = flight && arcs[flight];
    // No play yet: the empty court, from its side.
    if (!a) {
      camera.position.set(16, 9, 4);
      camera.lookAt(4.5, 9, 1);
      return lensed(50);
    }
    // From the team's own side, or for a ball going up the court, always from
    // the same sideline: the one with more room.
    const across = a.across.clone(), centre = new V(4.5, 9, 0);
    const roomy = space(centre, new V(1, 0, 0)) >= space(centre, new V(-1, 0, 0)) ? 1 : -1;
    if (Math.abs(across.y) > 0.4 ? across.y * side < 0 : across.x * roomy < 0) across.negate();
    // Half the picture's height, in metres where the ball flies: room for the
    // players at the sides, and for what is written over the peak.
    const tall = Math.max((a.half * 1.06 + 0.9) / aspect(), (a.top + 0.5) / 1.74);
    // A long lens from well back. Without the floor for it, a wider one, then
    // through the wall: they face inwards only, so don't hide the play.
    const back = Math.max(3, tall / Math.tan(MathUtils.degToRad(25)),
      Math.min(tall / Math.tan(MathUtils.degToRad(19)), space(a.middle, across)));
    const [tilt, aim] = framed(a.top, clamp(courtside(a.middle, across), 1.5, 5), tall, back);
    const [[x, y, yaw, half, distance, pitch, up], still] = beside.towards(flight,
      [a.middle.x, a.middle.y, Math.atan2(across.x, across.y), tall, back, tilt, aim], 2);
    if (!still) dirty = true;
    const level = distance * Math.cos(pitch);
    camera.up.copy(UP);
    camera.position.set(x + Math.sin(yaw) * level, y + Math.cos(yaw) * level, up + distance * Math.sin(pitch));
    camera.lookAt(x, y, up);
    lensed(2 * MathUtils.radToDeg(Math.atan(half / distance)));
    reach = distance;
  }

  /** How far down to look at a flight peaking at `top`, and at what height, for
   *  the play to fill the picture. A long flight in a picture that isn't wide
   *  leaves height over, which level with the floor would all be bare boards:
   *  from higher up the court fills it, from the peak down to its edge `near`
   *  metres this side of the flight. The rest is shared above and below. */
  function framed(top: number, near: number, tall: number, back: number): [number, number] {
    const over = tall * 0.26;
    let pitch = 0, aim = 0;
    for (let degrees = 2; degrees <= STEEPEST; degrees++) {
      pitch = MathUtils.degToRad(degrees);
      const [c, s] = [Math.cos(pitch), Math.sin(pitch)];
      const seen = (z: number, off: number) => ((z - aim) * c - off * s) * back / (back - off * c - (z - aim) * s);
      let spare = 0;
      aim = top / 2;
      for (let i = 0; i < 6; i++) {
        spare = 2 * tall - over - (seen(top, 0) - seen(0, near));
        aim += (seen(top, 0) + over + Math.max(0, spare) / 2 - tall) / c;
      }
      // Never under the floor, or down at it.
      if (spare < tall * 0.3 && aim + back * s >= 1.7) break;
    }
    return [pitch, aim];
  }

  /** How far the court goes from `from` along `way`. */
  function courtside(from: V, way: V) {
    return Math.max(...[[0, 0], [9, 0], [9, 18], [0, 18]].map(([x, y]) => (x - from.x) * way.x + (y - from.y) * way.y));
  }

  /** How far the hall's floor goes from `from` along `way`, short of its edge. */
  function space(from: V, way: V) {
    const round = hall ? corners(hall) : [[-7, -7], [16, 25]];
    const [xs, ys] = [0, 1].map(k => round.map(p => p[k]));
    const f = { x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys) };
    const along = (at: number, by: number, low: number, high: number) => (by > 1e-6 ? (high - at) / by : by < -1e-6 ? (low - at) / by : Infinity);
    return Math.min(along(from.x, way.x, f.x0, f.x1), along(from.y, way.y, f.y0, f.y1)) - 0.8;
  }

  /** Straight down, the net across the picture and the team below it, over `cx, cy`, `half` metres either way along the court. */
  function overhead(cx: number, cy: number, half: number, across = 5.6, fov = 50) {
    lensed(fov, 0.5);
    const t = Math.tan(MathUtils.degToRad(fov / 2));
    const z = clamp(Math.max(half / t, across / (t * aspect())), 4, 120);
    camera.position.set(cx, cy, z);
    camera.up.set(0, -side, 0);
    camera.lookAt(cx, cy, 0);
    camera.up.copy(UP);
    reach = z;
  }

  /** Where `body`'s eyes are at `ms`, steadied over a sixth of a second. */
  function eyesOf(body: Body | null | undefined, ms: number) {
    if (!body) return null;
    const out = new V();
    let n = 0;
    for (const off of [-80, -40, 0, 40, 80]) {
      const p = bodyAt(body, ms + off);
      if (!p) continue;
      out.add(new V(...p[1])).add(new V(...p[2]));
      n += 2;
    }
    return n ? out.multiplyScalar(1 / n) : null;
  }

  /** The directed view, always from above: the whole court as the ball is
   *  received and as it is attacked, only the team's half as it is set, or
   *  whichever of the two the viewer chose. */
  function direct(ms: number) {
    const half = !!play && sideOnly(cover, touchAt(play, ms));
    const [[cy, high], still] = above.towards(half ? "team" : "court", half ? [9 + side * 5.1, 5.4] : [9, 10.3]);
    if (!still) dirty = true;
    // A long lens from high up, so a ball in the air is over the floor it is over.
    overhead(4.5, cy, high, 5.6, 24);
  }

  /** The circling views, round this touch's player. */
  function circle(next: "behind" | "front" | "side") {
    const a = actors?.[ROLE_OF[facing]];
    const line = a?.line ?? new V(0, -side, 0);
    const heading = Math.atan2(line.x, line.y);
    if (a) focus.copy(a.at).setZ(1.15);
    if (next === "behind") Object.assign(orbit, { yaw: heading + Math.PI, pitch: 0.28, distance: 4.6, fov: 48 });
    else if (next === "front") Object.assign(orbit, { yaw: heading, pitch: 0.18, distance: 4.2, fov: 45 });
    else Object.assign(orbit, { yaw: heading - Math.PI / 2, pitch: 0.12, distance: 4.4, fov: 45 });
  }

  /** The viewer's own view. */
  function place(ms: number) {
    camera.up.copy(UP);
    const a = actors?.[ROLE_OF[facing]] ?? null;
    if (look === "filmed" && lens) return filmed((a?.at ?? focus).clone().setZ(1.15));
    if (look === "flight") return parallel(flightAt(flown, ms));
    if (look === "above") {
      const arc = arcs[facing];
      if (!arc) return overhead(4.5, 9, 10.3);
      const half = (Math.max(2, arc.half) + 1.5) * zoom;
      return overhead(arc.middle.x, arc.middle.y, half, half);
    }
    if (look === "baseline") {
      // From behind the team's end line, just above the net's height, looking
      // over the team towards the net and this touch.
      const at = a?.at ?? new V(4.5, 9 + side * 3, 0);
      lensed(52);
      camera.position.set(4.5 + (at.x - 4.5) * 0.25, 9 + side * 11.5, netHeight + 0.75);
      camera.lookAt(4.5 + (at.x - 4.5) * 0.6, 9 + side * 2.2 + (at.y - (9 + side * 2.2)) * 0.35, 1);
      reach = 12;
      return;
    }
    if (look === "free") {
      lensed(free.fov);
      camera.position.copy(free.at);
      const ahead = new V(Math.sin(free.yaw) * Math.cos(free.pitch), Math.cos(free.yaw) * Math.cos(free.pitch), Math.sin(free.pitch));
      camera.lookAt(free.at.clone().add(ahead));
      return;
    }
    if ((look === "first" || look === "blocker") && play) {
      const target = ball.visible ? ball.position : focus;
      if (look === "first") {
        // Through this touch's player's eyes, as they were, or the better body's.
        camera.position.copy(eyesOf(a?.real, ms) ?? eyesOf(a?.better, ms) ?? (a?.at ?? focus).clone().setZ(1.7));
        lensed(75);
      } else {
        // The opposing middle blocker, at the middle of the net.
        camera.position.set(4.5, 9 - side * 0.45, 1.78);
        lensed(70);
      }
      camera.lookAt(target);
      reach = clamp(camera.position.distanceTo(target), 2, 30);
      return;
    }
    const p = Math.cos(orbit.pitch);
    camera.position.set(focus.x + Math.sin(orbit.yaw) * p * orbit.distance, focus.y + Math.cos(orbit.yaw) * p * orbit.distance,
      focus.z + Math.sin(orbit.pitch) * orbit.distance);
    camera.position.z = Math.max(0.15, camera.position.z);
    camera.lookAt(focus);
    lensed(orbit.fov);
  }

  /** Circles what the viewer's own view looks at now, from where it is. */
  function takeOver() {
    if (look === "orbit" || look === "free") return;
    camera.aspect = own.w / Math.max(1, own.h);
    place(drawnAt);
    const ahead = new V(0, 0, -1).applyQuaternion(camera.quaternion);
    focus.copy(camera.position).addScaledVector(ahead, look === "behind" || look === "front" || look === "side" ? orbit.distance : reach);
    const from = camera.position.clone().sub(focus);
    orbit.distance = clamp(from.length(), 1.5, 40);
    if (look === "above") orbit.yaw = side < 0 ? Math.PI : 0;
    else orbit.yaw = Math.atan2(from.x, from.y);
    orbit.pitch = Math.min(1.5, Math.asin(clamp(from.z / from.length(), -1, 1)));
    orbit.fov = camera.fov;
    look = "orbit";
    events.moved();
  }

  function resize() {
    for (const s of [directed, own]) {
      s.w = Math.round(s.canvas.clientWidth * ratio);
      s.h = Math.round(s.canvas.clientHeight * ratio);
      if (s.w && s.h && (s.canvas.width !== s.w || s.canvas.height !== s.h)) [s.canvas.width, s.canvas.height] = [s.w, s.h];
    }
    const [w, h] = [Math.max(directed.w, own.w), Math.max(directed.h, own.h)];
    if (w && h) renderer.setSize(w, h, false);
    dirty = true;
  }
  resize();
  const observer = new ResizeObserver(resize);
  observer.observe(directed.canvas);
  observer.observe(own.canvas);

  const listeners = new AbortController();
  const on = { signal: listeners.signal };
  let drag: { x: number; y: number } | null = null;
  canvas.addEventListener("pointerdown", e => {
    canvas.setPointerCapture(e.pointerId);
    canvas.focus();
    drag = { x: e.clientX, y: e.clientY };
  }, on);
  canvas.addEventListener("pointermove", e => {
    if (!drag || !canvas.hasPointerCapture(e.pointerId)) return;
    const [dx, dy] = [e.clientX - drag.x, e.clientY - drag.y];
    if (!dx && !dy) return;
    drag = { x: e.clientX, y: e.clientY };
    dirty = true;
    if (look === "free") {
      free.yaw += dx * 0.004;
      free.pitch = clamp(free.pitch - dy * 0.004, -1.5, 1.5);
      return;
    }
    takeOver();
    orbit.yaw -= dx * 0.008;
    orbit.pitch = clamp(orbit.pitch + dy * 0.006, -0.1, 1.5);
  }, on);
  canvas.addEventListener("pointerup", () => { drag = null; }, on);
  canvas.addEventListener("wheel", e => {
    // Until it is clicked, the page scrolls past it.
    if (!keys.active) return;
    e.preventDefault();
    const by = rolled(e) * (e.deltaMode ? 0.05 : 0.0012);
    dirty = true;
    if (look === "free") {
      const ahead = new V(Math.sin(free.yaw) * Math.cos(free.pitch), Math.cos(free.yaw) * Math.cos(free.pitch), Math.sin(free.pitch));
      free.at.addScaledVector(ahead, -by * 4 * (e.shiftKey ? FASTER : 1));
    } else if (look === "above") zoom = clamp(zoom * Math.exp(by), 0.3, 4);
    else if (look !== "first" && look !== "blocker") {
      takeOver();
      orbit.distance = clamp(orbit.distance * Math.exp(by), 1.2, 40);
    }
  }, { ...on, passive: false });
  renderer.domElement.addEventListener("webglcontextlost", () => events.lost(), on);
  /** Flies off from wherever the view is now. */
  function flyOff() {
    if (look === "free") return;
    camera.aspect = own.w / Math.max(1, own.h);
    place(drawnAt);
    const ahead = new V(0, 0, -1).applyQuaternion(camera.quaternion);
    free.at.copy(camera.position);
    // Straight down has no way ahead: up the court, as the picture has it.
    free.yaw = Math.hypot(ahead.x, ahead.y) > 1e-3 ? Math.atan2(ahead.x, ahead.y) : side < 0 ? 0 : Math.PI;
    free.pitch = clamp(Math.asin(clamp(ahead.z, -1, 1)), -1.5, 1.5);
    free.fov = clamp(camera.fov, 35, 75);
    look = "free";
    events.flown();
  }

  /** Moves with the keys held, while the window is highlighted. */
  function fly(dt: number) {
    const way = keys.way();
    if (!way) return;
    if (way.ahead || way.across || way.rise) {
      flyOff();
      const [s, c] = [Math.sin(free.yaw), Math.cos(free.yaw)];
      free.at.addScaledVector(new V(way.ahead * s + way.across * c, way.ahead * c - way.across * s, way.rise), 3.5 * way.pace * dt);
      free.at.z = Math.max(0.2, free.at.z);
      dirty = true;
    }
    if (way.yaw || way.pitch) {
      if (look === "free") {
        free.yaw += way.yaw * dt * 1.6;
        free.pitch = clamp(free.pitch + way.pitch * dt * 1.4, -1.5, 1.5);
      } else {
        takeOver();
        orbit.yaw -= way.yaw * dt * 1.6;
        orbit.pitch = clamp(orbit.pitch + way.pitch * dt * 1.4, -0.1, 1.5);
      }
      dirty = true;
    }
  }

  const pose = emptyPose();
  const at = new V();

  /** The play's people: as they were, the better play's, when each is shown, and their touches. */
  function cast(p: Play): Record<Role, Actor> {
    const s = p.set, r = p.receive, h = s.hitter;
    const floor = (q: number[]) => new V(q[0], q[1], 0);
    const way = (a: number[], b: number[]) => {
      const v = new V(b[0] - a[0], b[1] - a[1], 0);
      return v.lengthSq() > 1e-6 ? v.normalize() : new V(0, -side, 0);
    };
    const into = onHalf(-side, 4.5, 6);
    // As they are on court: read closely round their touch, and there before and after it.
    const real = (body: Body | null | undefined) => (body && p.court.find(c => c.person === body.person)?.body) ?? body ?? null;
    return {
      receiver: {
        real: real(r?.body),
        better: r?.better ?? null,
        window: r ? [r.struck?.t_ms ?? r.contact_ms - 1200, r.contact_ms + 700] : [0, 0],
        at: floor(r?.spot ?? s.scene.start),
        line: r ? way(r.spot, r.target) : new V(0, -side, 0),
      },
      setter: {
        real: real(s.setter),
        better: s.better,
        window: [s.scene.pass_ms ?? s.scene.contact_ms - 1200, s.scene.contact_ms + 900],
        at: floor(s.scene.spot),
        line: way(s.scene.spot, h?.hit ?? s.target),
      },
      hitter: {
        real: real(h?.body),
        better: h?.better ?? null,
        window: h ? [s.scene.contact_ms, h.hit_ms + 800] : [0, 0],
        at: floor(h?.takeoff ?? s.target),
        line: way(h?.takeoff ?? s.target, [into[0], into[1]]),
      },
    };
  }

  /** What is drawn on the court for the play, touch by touch: each is there
   *  only while its touch is what is happening, and a flight's line only while
   *  the ball is in it, so the court never fills up. */
  function draw(p: Play) {
    for (const d of drawn) discard(d.model);
    drawn = [];
    const s = p.set, r = p.receive, a = p.attack, h = s.hitter;
    const add = (model: Drawn["model"], from: number, to: number, touches: Touch[], kind: Kind, flown?: Flown) => {
      const inks: Drawn["inks"] = [];
      model.traverse(o => {
        const m = (o as Mesh).material as Material | undefined;
        if (m && !inks.some(i => i[0] === m)) inks.push([m, m.opacity]);
      });
      drawn.push({ model, from, to, touches, kind, inks, alpha: 0, flown });
      scene.add(model);
    };
    const floor = (q: number[]): P3 => [q[0], q[1], 0.02];
    // The ball's flights, real and better.
    for (const f of flown) {
      if (f.path.length < 2) continue;
      const line = f.better ? pathLine(f.path.map(b => b[1]), GOLD, true) : pathLine(f.path.map(b => b[1]), "#ffffff", false);
      add(line, f.from, f.to, f.touches, f.better ? "better" : "real", f);
    }
    const plan = s.scene;
    const pass = plan.pass_ms ?? plan.contact_ms - 1200;
    // The receive: the ball in and passed; where they could best have met it and sent it.
    if (r) {
      const from = (r.struck?.t_ms ?? r.contact_ms - 1200) - 300, to = Math.max(r.t_ms, r.contact_ms) + 700;
      if (r.played) add(ringAt(r.played, 0.22, "#ffffff", 0.85), r.t_ms - 100, to, ["receive"], "real");
      add(pathLine([floor(r.start), floor(r.spot)], GOLD, true, 0.7), from, to, ["receive"], "better");
      add(ringAt(r.spot, 0.3), from, to, ["receive"], "better");
      add(ringAt(r.target, 0.4, GOLD, 0.6), from, to, ["receive"], "better");
      add(circleAt(r.start, r.could, GOLD), from, r.t_ms, ["receive"], "marks");
      if (r.cover) add(zonesModel(r.cover), from, r.t_ms + 400, ["receive"], "zones");
      if (r.team.length) add(markers(r.team, OURS_MARK), from, r.t_ms, ["receive"], "marks");
    }
    // The set: from where they met it, and to whom.
    add(pathLine([floor(plan.start), floor(plan.spot)], GOLD, true, 0.7), pass, plan.contact_ms + 500, ["set"], "better");
    add(ringAt(plan.spot, 0.3), pass, plan.contact_ms + 500, ["set"], "better");
    // The attack: where it could best be hit, and where to.
    add(ringAt(h?.hit ?? s.target, 0.4), s.t_ms - LEAD.set, Infinity, ["set", "attack"], "better");
    if (h) add(pathLine([floor(h.start), floor(h.from), floor(h.takeoff)], GOLD, true, 0.7), plan.contact_ms, h.hit_ms + 500, ["attack"], "better");
    if (a) {
      if (a.hit) add(ringAt(a.hit, 0.3, "#ffffff", 0.85), a.t_ms - 100, Infinity, ["attack"], "real");
      if (a.landed) add(ringAt(a.landed, 0.3, "#ffffff", 0.85), a.landed_ms ?? a.t_ms, Infinity, ["attack"], "real");
      if (a.ideal_target) add(ringAt(a.ideal_target, 0.4), s.t_ms, Infinity, ["attack"], "better");
      if (a.open) add(zonesModel(a.open), s.t_ms, Infinity, ["attack"], "zones");
      if (a.defenders.length) add(markers(a.defenders, THEIRS_MARK), s.t_ms, Infinity, ["attack"], "marks");
    }
  }

  /** How much something shows at `ms`, fading in and out of its window. */
  function shownAt(window: [number, number], ms: number) {
    return Math.min(ease((ms - window[0] + FADE_MS) / FADE_MS), ease((window[1] - ms) / FADE_MS));
  }

  /** Whether the camera is in this body's head: then the body is in the way. */
  function inside(q: P3 | V | null) {
    if (!q) return false;
    const [x, y, z] = q instanceof V ? [q.x, q.y, q.z] : q;
    return Math.hypot(x - camera.position.x, y - camera.position.y) < 0.5 && Math.abs(z - camera.position.z) < 1.4;
  }

  /** Writing over a screen, at a place in the court. */
  function writing(s: Screen) {
    const ink = s.ink, v = new V();
    const px = (p: V | P3): [number, number] | null => {
      if (p instanceof V) v.copy(p);
      else v.set(...p);
      v.project(camera);
      return v.z > 1 || v.z < -1 ? null : [(v.x + 1) / 2 * s.w, (1 - v.y) / 2 * s.h];
    };
    ink.textBaseline = "middle";
    const taken: [number, number, number, number][] = [];
    const label = (lines: string[], [x, y]: [number, number], colour: string, where: "right" | "left" | "over" = "right") => {
      const size = Math.round(12.5 * ratio), pad = 5 * ratio, high = size * 1.3;
      ink.font = `600 ${size}px system-ui, sans-serif`;
      const w = Math.max(...lines.map(l => ink.measureText(l).width)) + pad * 2, h = lines.length * high + pad;
      let [left, top] = where === "over" ? [x - w / 2, y - h - 8 * ratio] : [where === "right" ? x + 14 * ratio : x - 14 * ratio - w, y - h / 2];
      left = clamp(left, 4 * ratio, Math.max(4 * ratio, s.w - w - 4 * ratio));
      top = clamp(top, 4 * ratio, Math.max(4 * ratio, s.h - h - 4 * ratio));
      // Clear of what is written already: a little lower, or higher, till it is.
      const clear = (y: number) => y >= 0 && y + h <= s.h && taken.every(([l, t, r, b]) => left > r || left + w < l || y > b || y + h < t);
      for (let i = 0; i < 24 && !clear(top); i++) {
        const y = top + (i % 2 ? -1 : 1) * Math.ceil((i + 1) / 2) * h * 0.4;
        if (clear(y)) top = y;
      }
      taken.push([left, top, left + w, top + h]);
      ink.fillStyle = "rgba(8,12,18,.78)";
      ink.beginPath();
      ink.roundRect(left, top, w, h, 5 * ratio);
      ink.fill();
      ink.fillStyle = colour;
      lines.forEach((l, i) => ink.fillText(l, left + pad, top + pad / 2 + high * (i + 0.5)));
    };
    /** A height, measured up from the floor. */
    const height = (p: P3, colour: string, words: string, where: "right" | "left" | "over") => {
      const [a, b] = [px([p[0], p[1], 0]), px(p)];
      if (!a || !b) return;
      ink.strokeStyle = colour;
      ink.lineWidth = 1.25 * ratio;
      ink.setLineDash([4 * ratio, 4 * ratio]);
      ink.beginPath();
      ink.moveTo(...a);
      ink.lineTo(...b);
      ink.stroke();
      ink.setLineDash([]);
      label([words], where === "over" ? b : [b[0], (a[1] + b[1]) / 2], colour, where);
    };
    return { px, label, height };
  }

  /** Whether a flight belongs in the part of the play looked at. */
  const inTab = (f: Flown) => tab === "overview" || f.touches.includes(tab);

  /** The highest place on a flight. */
  const peakOf = (path: Play["set"]["ball"]) => path.reduce<P3 | null>((top, b) => (!top || b[1][2] > top[2] ? b[1] : top), null);

  /** The ball's speed, and side-on to a flight how high it is met and peaks. */
  function label(s: Screen, ms: number, sideOn: Flight | null) {
    const p = play;
    if (!p) return;
    const { px, label: write, height } = writing(s);
    // The ball's own first: it stays by the ball, and the rest keep clear of it.
    const speed = ball.visible ? ballSpeed(p, ms) : null;
    const spot = speed != null ? px(ball.position) : null;
    if (spot && spot[0] > -20 && spot[0] < s.w + 20 && spot[1] > -20 && spot[1] < s.h + 20) {
      write(sideOn ? [pace(speed!), `${distance(ball.position.z, 2)} up`] : [pace(speed!)], spot, "#ffe98a");
    }
    if (sideOn) {
      const m = (z: number) => distance(z, 2);
      const over = (z: number) => (z > netHeight ? `, ${m(z - netHeight)} over the net` : "");
      const now = (better: boolean) => flown.find(f => f.better === better && f.flight === sideOn && flying(f, ms) && inTab(f));
      const word = sideOn === "receive" ? "Received" : sideOn === "set" ? "Set" : sideOn === "attack" ? "Hit" : p.receive ? "Struck" : "Passed";
      const better = shown.better && now(true), real = shown.paths && now(false);
      if (better) {
        const top = peakOf(better.path)!;
        if (sideOn === "attack") height(better.path[0][1], GOLD, `Better ${m(better.path[0][1][2])}`, "left");
        else height(top, GOLD, `Better peak ${m(top[2])}`, "over");
      }
      if (real) {
        // Where the ball was at the touch itself, as the numbers below have it.
        const met = ballSeen(p.set.ball, real.from) ?? real.path[0][1];
        height(met, "#ffffff", `${word} at ${m(met[2])}`, "right");
        const top = peakOf(real.path)!, q = px(top);
        if (q && sideOn !== "attack" && top[2] > met[2] + 0.3) write([`Peak ${m(top[2])}${over(top[2])}`], q, "#ffffff", "over");
      }
    }
  }

  /** Draws one screen, from where the camera has been put. */
  function render(s: Screen, ms: number, map: boolean, sideOn: Flight | null) {
    if (!s.w || !s.h) return;
    camera.updateMatrixWorld(true);
    // What only makes sense from overhead, and whoever's head this is seen from.
    for (const d of drawn) if (d.kind === "marks") d.model.visible = map && d.alpha > 0.01;
    const back: (() => void)[] = [];
    const without = (o: { visible: boolean } | null | undefined) => {
      if (!o?.visible) return;
      o.visible = false;
      back.push(() => { o.visible = true; });
    };
    if (actors) for (const role of ROLES) {
      const a = actors[role], p = people[role];
      if (inside(eyesOf(a.better, ms))) without(p.better.group);
    }
    for (const o of court) if (o.who && inside(eyesOf(o.who.body, heldAt(o.who.body, ms)))) without(o.dress.figure?.root), without(o.bones.group);
    openRoof(setting, camera.position.z);
    const reflect = new Set<Object3D>([setting, net, ball]);
    for (const { dress } of court) if (dress.figure) reflect.add(dress.figure.root);
    s.polish.draw(camera, setting, reflect, s.w, s.h);
    const H = renderer.domElement.height;
    renderer.setViewport(0, 0, s.w, s.h);
    renderer.setScissor(0, 0, s.w, s.h);
    renderer.render(scene, camera);
    s.ink.drawImage(renderer.domElement, 0, H - s.h, s.w, s.h, 0, 0, s.w, s.h);
    for (const put of back) put();
    label(s, ms, sideOn);
  }

  return {
    setHall(next: Hall | null) {
      discard(setting);
      hall = next;
      setting = hall ? hallModel(hall, anisotropy) : plainCourt(anisotropy);
      if (hall && play) raiseRoof(setting, hall.height, Math.max(...play.set.ball.map(b => b[1][2]), ...play.set.ideal.map(b => b[1][2])) + 1);
      scene.add(setting);
      dirty = true;
    },
    setMatch(next: Lens | null, height: number) {
      lens = next;
      if (height > 1 && height < 3 && height !== netHeight) {
        discard(net);
        netHeight = height;
        net = netModel(height);
        scene.add(net);
      }
      dirty = true;
    },
    /** The play to show, and how to dress everyone in it. */
    setPlay(next: Play, dressed: (who: OnCourt) => Dressed) {
      play = next;
      side = next.set.side;
      flown = flights(next);
      actors = cast(next);
      arcs = arcsOf(next);
      draw(next);
      const bare = { shirt: new Color(), shorts: new Color(), hair: new Color() };
      while (court.length < next.court.length) court.push(player());
      court.forEach((o, i) => {
        o.who = next.court[i] ?? null;
        const d = o.who && dressed(o.who);
        o.dress.dress(o.who?.body ?? null, d?.look ?? "", d?.kit ?? bare);
      });
      if (look === "behind" || look === "front" || look === "side") circle(look);
      dirty = true;
    },
    show(next: Shown) {
      shown = next;
      dirty = true;
    },
    /** Which part of the play is looked at, and so whose touch. */
    setTab(next: Tab) {
      tab = next;
      dirty = true;
    },
    /** How much of the court the map shows. */
    setCover(next: Cover) {
      cover = next;
      dirty = true;
    },
    /** What the viewer's own view looks from. */
    look(next: Look) {
      if (next === "free" && look !== "free") {
        free.fov = 60;
        // Off from where the view is now, or high behind the team's end line.
        if (look === "above" || look === "first" || look === "blocker") {
          const target = (actors?.[ROLE_OF[facing]].at ?? new V(4.5, 9, 0)).clone().setZ(1);
          free.at.set(4.5, 9 + side * 11, 3.2);
          const ahead = target.sub(free.at);
          free.yaw = Math.atan2(ahead.x, ahead.y);
          free.pitch = Math.atan2(ahead.z, Math.hypot(ahead.x, ahead.y));
        } else {
          camera.aspect = own.w / Math.max(1, own.h);
          place(drawnAt);
          free.at.copy(camera.position);
          const ahead = new V(0, 0, -1).applyQuaternion(camera.quaternion);
          free.yaw = Math.atan2(ahead.x, ahead.y);
          free.pitch = Math.asin(clamp(ahead.z, -1, 1));
        }
      }
      look = next;
      beside.cut();
      zoom = 1;
      if (next === "behind" || next === "front" || next === "side") circle(next);
      dirty = true;
    },
    /** Whether the keys and the wheel move the viewer's own view. */
    steer: (on: boolean) => keys.activate(on),
    /** Draws the moment `ms` on both screens. */
    frame(ms: number) {
      const now = performance.now();
      fly(Math.min(0.1, (now - last) / 1000));
      last = now;
      if (!dirty && ms === drawnAt) return;
      drawnAt = ms;
      dirty = false;
      const on = touch(ms);
      if (on !== facing) {
        facing = on;
        if (look === "behind" || look === "front" || look === "side") circle(look);
      }
      if (play && actors) {
        const s = play.set;
        const seenBall = s.ball.length > 0 && ms >= s.ball[0][0] - 50 && ms <= s.ball[s.ball.length - 1][0] + 50;
        ball.visible = seenBall && ballAt(s.ball, ms, ball.position);
        // The better balls: each leaves the better player's hands as they meet it.
        const better = flown.filter(f => f.better);
        ghosts.forEach((ghost, i) => {
          const f = better[i];
          ghost.visible = !!f && shown.better && flying(f, ms) && inTab(f) && ballAt(f.path, ms, ghost.position);
        });
        // In one touch's tab, only those it is about.
        const wanted: Role[] = tab === "overview" ? ROLES : tab === "receive" ? ["receiver"] : tab === "set" ? ["setter", "hitter"] : ["hitter"];
        for (const role of ROLES) {
          const who = actors[role], p = people[role];
          const fade = wanted.includes(role) ? shownAt(who.window, ms) : 0;
          p.better.set(shown.better && who.better && fade > 0 ? bodyAt(who.better, ms) : null, false, fade);
        }
        // Everyone on court, whichever touch is looked at.
        for (const o of court) {
          const figure = o.dress.figure, when = o.who ? heldAt(o.who.body, ms) : ms;
          if (figure) {
            figure.root.visible = !!o.who && shown.body && poseAt(figure.steady(o.who.body), when, pose);
            if (figure.root.visible) figure.pose(pose, ball.visible ? at.copy(ball.position) : null);
          }
          o.bones.set(o.who && shown.skeleton && !shown.body ? bodyAt(o.who.body, when) : null);
        }
        for (const d of drawn) {
          const wanted = d.kind === "zones" ? shown.zones : d.kind === "real" ? shown.paths : d.kind === "better" ? shown.better : shown.zones;
          d.alpha = wanted && (tab === "overview" || d.touches.includes(tab)) ? d.flown ? Number(flying(d.flown, ms)) : shownAt([d.from, d.to], ms) : 0;
          d.model.visible = d.alpha > 0.01;
          for (const [m, full] of d.inks) m.opacity = full * d.alpha;
        }
      }
      renderer.shadowMap.needsUpdate = true;
      const aim = (s: Screen) => {
        camera.aspect = s.w / Math.max(1, s.h);
        camera.updateProjectionMatrix();
      };
      aim(directed);
      direct(ms);
      render(directed, ms, true, null);
      aim(own);
      place(ms);
      render(own, ms, look === "above", look === "flight" ? flightAt(flown, ms) : null);
    },
    dispose() {
      keys.dispose();
      listeners.abort();
      observer.disconnect();
      for (const p of Object.values(people)) p.better.dispose();
      for (const o of court) {
        o.dress.dispose();
        o.bones.dispose();
      }
      for (const d of drawn) discard(d.model);
      for (const model of [setting, net, ball, ...ghosts]) discard(model);
      for (const s of [directed, own]) s.polish.dispose();
      environment.dispose();
      room.dispose();
      pmrem.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
    },
  };
}
