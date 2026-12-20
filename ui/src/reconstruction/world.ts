// The 3D view: the hall, net, ball and players, seen from the real camera's
// place, from anywhere, or from a player's eyes.

import {
  Box2, BufferAttribute, BufferGeometry, Color, DirectionalLight, Group, HemisphereLight, Line, LineBasicMaterial,
  MathUtils, Matrix4, PCFSoftShadowMap, PerspectiveCamera, PMREMGenerator, Raycaster, Scene, Sprite, Vector2,
  Vector3 as V, WebGLRenderer,
} from "three";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import type { Body } from "../bindings/Body";
import type { Hall } from "../bindings/Hall";
import type { Lens } from "../bindings/Lens";
import { Figure, type Kit } from "./avatars";
import { ballAt, emptyPose, flown, poseAt, type Ball } from "./motion";
import { ballModel, corners, discard, hallModel, labelModel, netModel, plainCourt, raiseRoof, ringModel } from "./scenery";

export type View = "filmed" | "free" | "first" | "sideline" | "end" | "above";
export type Options = { names: boolean; trail: boolean; eyes: boolean };
/** A player as they should be shown. */
export type Member = { person: number; name: string; tint: string; height: number; look: string; kit: Kit };
export type Events = {
  lost(): void;
  /** A player was clicked on, or the floor. */
  pick(person: number | null): void;
  /** Looking about moved the view off its preset. */
  view(view: View): void;
  /** Bodies still being loaded. */
  loading(left: number): void;
  failed(error: unknown): void;
};

type Player = {
  member: Member;
  /** What the figure was made with, to know when to make another. */
  made: string;
  figure: Figure | null;
  label: Sprite;
  seen: boolean;
  at: V;
};

const { clamp, radToDeg } = MathUtils;
const UP = new V(0, 0, 1);
const movement = ["KeyW", "KeyS", "KeyA", "KeyD", "KeyE", "KeyQ", "ShiftLeft", "ShiftRight",
  "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"];
const heading = (yaw: number, pitch: number) =>
  new V(Math.sin(yaw) * Math.cos(pitch), Math.cos(yaw) * Math.cos(pitch), Math.sin(pitch));
const TRAIL = 14;

export function world(canvas: HTMLCanvasElement, events: Events) {
  const renderer = new WebGLRenderer({ canvas, antialias: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 1.75));
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = PCFSoftShadowMap;
  const anisotropy = renderer.capabilities.getMaxAnisotropy();
  const scene = new Scene();
  scene.background = new Color("#0e141d");
  const camera = new PerspectiveCamera(50, 1, 0.03, 300);
  camera.up.copy(UP);

  // A hall's light: much of it from all round, the rest from above. White, as
  // the kit colours already carry the video's own colour cast, and bright
  // enough that they look as they did in it.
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

  let setting: Group = plainCourt();
  let net = netModel(2.43), netHeight = 2.43;
  const ball = ballModel(), ring = ringModel();
  const trailAt = new BufferAttribute(new Float32Array(TRAIL * 3), 3);
  const trailShade = new BufferAttribute(new Float32Array(TRAIL * 4), 4);
  for (let i = 0; i < TRAIL; i++) trailShade.setXYZW(i, 1, 0.82, 0.3, 0.75 * (1 - i / (TRAIL - 1)));
  const trail = new Line(new BufferGeometry().setAttribute("position", trailAt).setAttribute("color", trailShade),
    new LineBasicMaterial({ vertexColors: true, transparent: true, depthWrite: false }));
  trail.frustumCulled = false;
  scene.add(setting, net, ball, ring, trail);

  let hall: Hall | null = null;
  let lens: Lens | null = null;
  let bodies = new Map<number, Body>();
  let path: Ball = [], travelled = new Float32Array();
  const players = new Map<number, Player>();
  let options: Options = { names: false, trail: false, eyes: true };
  let selected: number | null = null;
  let pending = 0, disposed = false;

  let mode: View = "filmed";
  let follow: number | null = null;
  const free = { eye: new V(-8, 9, 4), yaw: Math.PI / 2, pitch: -0.25, fov: 55 };
  /** Where the player's own head is turned from where they are looking. */
  const glance = { yaw: 0, pitch: 0 };
  const aimed = new V(0, 1, 0), own = new V(4.5, 0, 1.7);
  let aimedAt = NaN;
  const spin = new V(1, 0, 0);
  let dirty = true, drawn = NaN;

  function aspect() {
    return camera.aspect || 1;
  }

  /** The camera that filmed the match: the video's picture fits the view. */
  function asFilmed() {
    if (!lens) return;
    const axis = new V(...lens.rotation), angle = axis.length();
    axis.normalize();
    const toCourt = (v: V) => v.applyAxisAngle(axis, -angle);
    const right = toCourt(new V(1, 0, 0)), down = toCourt(new V(0, 1, 0)), ahead = toCourt(new V(0, 0, 1));
    camera.quaternion.setFromRotationMatrix(new Matrix4().makeBasis(right, down.negate(), ahead.negate()));
    camera.position.set(...lens.eye);
    const wide = 0.5 / lens.focal, tall = wide * lens.aspect;
    zoom(2 * radToDeg(Math.atan(aspect() >= wide / tall ? tall : wide / aspect())));
  }

  function zoom(fov: number) {
    if (Math.abs(camera.fov - fov) < 0.01) return;
    camera.fov = fov;
    camera.updateProjectionMatrix();
  }

  /** The floor's extent, to keep preset views indoors. */
  function indoors() {
    const box = new Box2();
    if (hall) for (const p of corners(hall)) box.expandByPoint(new Vector2(...p));
    else box.set(new Vector2(-9, -9), new Vector2(18, 27));
    return box;
  }

  /** Sets the free camera to one of the fixed views, the whole court in it. */
  function preset(which: "sideline" | "end" | "above") {
    const box = indoors();
    // From the side of the court the camera wasn't on.
    const side = lens && lens.eye[0] < 4.5 ? 1 : -1;
    const eye = which === "sideline" ? new V(clamp(4.5 + side * 11.5, box.min.x + 0.4, box.max.x - 0.4), 9, 4.2)
      : which === "end" ? new V(4.5, Math.max(box.min.y + 0.4, -8), 4) : new V(4.5, 9, 24);
    const target = which === "end" ? new V(4.5, 10, 0.4) : new V(4.5, 9, 0.6);
    const to = target.clone().sub(eye);
    free.eye.copy(eye);
    free.yaw = Math.atan2(to.x, to.y);
    free.pitch = Math.atan2(to.z, Math.hypot(to.x, to.y));
    if (which === "above") {
      // The same way up as the video.
      free.yaw = lens ? Math.atan2(4.5 - lens.eye[0], 9 - lens.eye[1]) : Math.PI / 2;
      free.pitch = -1.565;
    }
    const ahead = heading(free.yaw, free.pitch);
    const right = new V(Math.cos(free.yaw), -Math.sin(free.yaw), 0);
    const up = right.clone().cross(ahead);
    let tangent = 0;
    for (const x of [-0.6, 9.6]) {
      for (const y of [-0.6, 18.6]) {
        for (const z of [0, 2.5]) {
          const p = new V(x, y, z).sub(eye), depth = p.dot(ahead);
          if (depth > 1) tangent = Math.max(tangent, Math.abs(p.dot(up)) / depth, Math.abs(p.dot(right)) / depth / aspect());
        }
      }
    }
    free.fov = clamp(2 * radToDeg(Math.atan(tangent * 1.05)), 30, 95);
    dirty = true;
  }

  /** Takes over from the current view, to move freely from there. */
  function takeOver() {
    const ahead = new V(0, 0, -1).applyQuaternion(camera.quaternion);
    free.eye.copy(camera.position);
    free.yaw = Math.atan2(ahead.x, ahead.y);
    free.pitch = Math.asin(clamp(ahead.z, -1, 1));
    free.fov = camera.fov;
  }

  function roam() {
    if (mode === "free" || mode === "first") return;
    takeOver();
    mode = "free";
    events.view("free");
  }

  function turn(yaw: number, pitch: number) {
    if (mode === "first") {
      glance.yaw = clamp(glance.yaw + yaw, -Math.PI, Math.PI);
      glance.pitch = clamp(glance.pitch + pitch, -1.3, 1.3);
    } else {
      roam();
      free.yaw += yaw;
      free.pitch = clamp(free.pitch + pitch, -1.565, 1.565);
    }
    dirty = true;
  }

  function resize() {
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (!w || !h) return;
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    if (mode === "sideline" || mode === "end" || mode === "above") preset(mode);
    dirty = true;
  }
  resize();
  const observer = new ResizeObserver(resize);
  observer.observe(canvas);

  const listeners = new AbortController();
  const on = { signal: listeners.signal };
  let drag: { x: number; y: number; far: number } | null = null;
  canvas.addEventListener("pointerdown", e => {
    canvas.focus();
    canvas.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, y: e.clientY, far: 0 };
  }, on);
  canvas.addEventListener("pointermove", e => {
    if (!drag || !canvas.hasPointerCapture(e.pointerId)) return;
    const [dx, dy] = [e.clientX - drag.x, e.clientY - drag.y];
    drag = { x: e.clientX, y: e.clientY, far: drag.far + Math.abs(dx) + Math.abs(dy) };
    if (drag.far > 4) turn(dx * 0.004, -dy * 0.004);
  }, on);
  canvas.addEventListener("pointerup", e => {
    if (drag && drag.far <= 4) events.pick(under(e.clientX, e.clientY));
    drag = null;
  }, on);
  canvas.addEventListener("lostpointercapture", () => { drag = null; }, on);
  canvas.addEventListener("wheel", e => {
    e.preventDefault();
    if (mode === "first") return;
    roam();
    free.eye.addScaledVector(heading(free.yaw, free.pitch), -clamp(e.deltaY * (e.deltaMode ? 0.2 : 0.01), -2.5, 2.5));
    dirty = true;
  }, { ...on, passive: false });
  canvas.addEventListener("webglcontextlost", () => events.lost(), on);
  const held = new Set<string>();
  window.addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || !movement.includes(e.code)) return;
    if ((e.target as HTMLElement)?.matches?.("select,input")) return;
    e.preventDefault();
    held.add(e.code);
  }, on);
  window.addEventListener("keyup", e => held.delete(e.code), on);
  window.addEventListener("blur", () => held.clear(), on);

  function move(dt: number) {
    if (!held.size) return;
    const axis = (a: string, b: string) => Number(held.has(a)) - Number(held.has(b));
    const yaw = axis("ArrowRight", "ArrowLeft"), pitch = axis("ArrowUp", "ArrowDown");
    if (yaw || pitch) turn(yaw * dt * 1.6, pitch * dt * 1.4);
    const ahead = axis("KeyW", "KeyS"), across = axis("KeyD", "KeyA"), rise = axis("KeyE", "KeyQ");
    if (mode === "first" || !(ahead || across || rise)) return;
    roam();
    const speed = dt * (held.has("ShiftLeft") || held.has("ShiftRight") ? 11 : 4);
    const [s, c] = [Math.sin(free.yaw), Math.cos(free.yaw)];
    free.eye.addScaledVector(new V(ahead * s + across * c, ahead * c - across * s, rise), speed);
    free.eye.z = Math.max(0.08, free.eye.z);
    dirty = true;
  }

  /** The player under the pointer. */
  function under(x: number, y: number) {
    const box = canvas.getBoundingClientRect();
    const ray = new Raycaster();
    ray.setFromCamera(new Vector2((x - box.left) / box.width * 2 - 1, 1 - (y - box.top) / box.height * 2), camera);
    let best: number | null = null, nearest = Infinity;
    const onRay = new V();
    for (const [person, player] of players) {
      if (!player.seen) continue;
      const top = player.at.clone().setZ(player.at.z + player.member.height);
      if (ray.ray.distanceSqToSegment(player.at, top, onRay) > 0.4 ** 2) continue;
      const far = onRay.distanceTo(camera.position);
      if (far < nearest) [best, nearest] = [person, far];
    }
    return best;
  }

  const pose = emptyPose();
  /** Puts everyone and the ball where they were at `ms`. */
  function place(ms: number) {
    ball.visible = ballAt(path, ms, ball.position);
    for (const [person, player] of players) {
      const body = bodies.get(person);
      player.seen = !!body && poseAt(body, ms, pose);
      const mine = mode === "first" && person === follow;
      if (player.seen) player.at.set(pose.at[0], pose.at[1], pose.lift);
      if (player.figure) {
        player.figure.root.visible = player.seen;
        if (player.seen) {
          player.figure.headless(mine);
          player.figure.pose(pose, ball.visible ? ball.position : null);
        }
      }
      player.label.visible = options.names && player.seen && !mine;
      // A faded name: out of the camera's sight, their movement worked out.
      player.label.material.opacity = player.seen && pose.predicted ? 0.45 : 1;
      if (player.seen) player.label.position.copy(player.at).setZ(player.at.z + player.member.height + 0.15);
    }
    const chosen = selected != null ? players.get(selected) : undefined;
    ring.visible = !!chosen?.seen && !(mode === "first" && selected === follow);
    if (ring.visible) ring.position.set(chosen!.at.x, chosen!.at.y, 0.012);

    if (ball.visible) {
      const before = new V(), after = new V();
      ballAt(path, ms - 40, before);
      ballAt(path, ms + 40, after);
      const way = after.sub(before).setZ(0);
      if (way.length() > 0.05) spin.crossVectors(UP, way).normalize();
      const i = Math.min(path.length - 1, Math.max(0, Math.round((ms - path[0][0]) / 20)));
      ball.quaternion.setFromAxisAngle(spin, travelled[i] / 0.105 * 0.18);
    }
    trail.visible = options.trail && ball.visible;
    if (trail.visible) {
      const p = new V();
      for (let i = 0; i < TRAIL; i++) {
        ballAt(path, ms - i * 25, p);
        trailAt.setXYZ(i, p.x, p.y, p.z);
      }
      trailAt.needsUpdate = true;
    }
  }

  /** Looks out of the followed player's eyes. */
  function fromTheirEyes(ms: number, dt: number, playing: boolean) {
    const player = follow != null ? players.get(follow) : undefined;
    if (player?.seen && player.figure) {
      const aim = player.figure.facing.clone();
      player.figure.eyes(own);
      const target = new V();
      if (options.eyes && ballAt(path, ms, target)) {
        const to = target.sub(own);
        // Heads only turn so far from the chest.
        const chest = Math.atan2(player.figure.chest.x, player.figure.chest.y);
        const off = Math.atan2(to.x, to.y) - chest;
        const yaw = chest + clamp(Math.atan2(Math.sin(off), Math.cos(off)), -1.75, 1.75);
        aim.copy(heading(yaw, Math.atan2(to.z, Math.hypot(to.x, to.y))));
      }
      // Eased while playing, so the view doesn't twitch with each reading.
      if (playing && Math.abs(ms - aimedAt) < 200) aimed.lerp(aim, 1 - Math.exp(-dt / 0.12)).normalize();
      else aimed.copy(aim);
      aimedAt = ms;
    }
    const yaw = Math.atan2(aimed.x, aimed.y) + glance.yaw;
    // A wide view, kept low enough for the players to stay in it, as peripheral
    // vision would keep them, unless the ball is so high it would leave it.
    const up = Math.asin(clamp(aimed.z, -1, 1));
    const pitch = clamp(Math.max(Math.min(up, 0.42), up - 0.6) + glance.pitch, -1.5, 1.5);
    camera.position.copy(own);
    camera.lookAt(heading(yaw, pitch).add(own));
    zoom(80);
  }

  /** Keeps the rally's ball under the roof. */
  function overBall() {
    if (hall) raiseRoof(setting, hall.height, path.reduce((high, [, p]) => Math.max(high, p[2]), 0) + 1);
  }

  return {
    setHall(next: Hall | null, seen: Map<string, ImageBitmap> | null) {
      discard(setting);
      hall = next && seen ? next : null;
      setting = hall ? hallModel(hall, seen!, anisotropy) : plainCourt();
      overBall();
      scene.add(setting);
      if (mode === "sideline" || mode === "end" || mode === "above") preset(mode);
      dirty = true;
    },
    setMatch(camera: Lens | null, height: number) {
      lens = camera;
      if (height > 1 && height < 3 && height !== netHeight) {
        discard(net);
        netHeight = height;
        net = netModel(height);
        scene.add(net);
      }
      dirty = true;
    },
    setRally(people: Body[], at: Ball) {
      bodies = new Map(people.map(b => [b.person, b]));
      path = at;
      travelled = flown(at);
      overBall();
      aimedAt = NaN;
      dirty = true;
    },
    /** Makes a figure for each player, again if their look has changed. */
    cast(members: Member[]) {
      const wanted = new Set(members.map(m => m.person));
      for (const [person, player] of players) {
        if (wanted.has(person)) continue;
        player.figure?.dispose();
        discard(player.label);
        players.delete(person);
      }
      for (const member of members) {
        let player = players.get(member.person);
        if (!player) {
          player = { member, made: "", figure: null, label: labelModel(member.name, member.tint), seen: false, at: new V() };
          players.set(member.person, player);
          scene.add(player.label);
        } else if (player.member.name !== member.name || player.member.tint !== member.tint) {
          discard(player.label);
          player.label = labelModel(member.name, member.tint);
          scene.add(player.label);
        }
        player.member = member;
        const { kit } = member;
        const made = [member.look, member.height.toFixed(2), ...[kit.shirt, kit.shorts, kit.hair].map(c => c.getHexString())].join();
        if (player.made === made) continue;
        player.made = made;
        const entry = player;
        events.loading(++pending);
        Figure.load(member.look, member.height, kit).then(figure => {
          if (disposed || players.get(member.person) !== entry || entry.made !== made) return figure.dispose();
          entry.figure?.dispose();
          entry.figure = figure;
          figure.root.visible = false;
          scene.add(figure.root);
          dirty = true;
        }).catch(error => events.failed(error)).finally(() => { if (!disposed) events.loading(--pending); });
      }
      dirty = true;
    },
    setOptions(next: Options) {
      options = next;
      dirty = true;
    },
    select(person: number | null) {
      selected = person;
      dirty = true;
    },
    view(next: View, person: number | null) {
      if (next === "free" && mode !== "free") takeOver();
      mode = next;
      follow = person;
      if (next === "sideline" || next === "end" || next === "above") preset(next);
      glance.yaw = glance.pitch = 0;
      aimedAt = NaN;
      dirty = true;
    },
    /** Puts the current view back as it started. */
    reset() {
      glance.yaw = glance.pitch = 0;
      if (mode === "free") {
        mode = lens ? "filmed" : "sideline";
        events.view(mode);
        if (mode === "sideline") preset("sideline");
      } else if (mode === "sideline" || mode === "end" || mode === "above") preset(mode);
      dirty = true;
    },
    /** Draws `ms`, `dt` seconds after the last time; says who is out of sight. */
    frame(ms: number, dt: number, playing: boolean) {
      move(Math.min(dt, 0.05));
      if (dirty || ms !== drawn) {
        place(ms);
        if (mode === "first") fromTheirEyes(ms, dt, playing);
        else if (mode === "filmed" && lens) asFilmed();
        else {
          camera.position.copy(free.eye);
          camera.lookAt(heading(free.yaw, free.pitch).add(free.eye));
          zoom(free.fov);
        }
        renderer.render(scene, camera);
        drawn = ms;
        dirty = false;
      }
      const followed = follow != null ? players.get(follow) : undefined;
      return { lost: mode === "first" && !!followed && !followed.seen };
    },
    dispose() {
      disposed = true;
      listeners.abort();
      observer.disconnect();
      for (const player of players.values()) {
        player.figure?.dispose();
        discard(player.label);
      }
      for (const model of [setting, net, ball, ring, trail]) discard(model);
      environment.dispose();
      room.dispose();
      pmrem.dispose();
      renderer.dispose();
    },
  };
}
