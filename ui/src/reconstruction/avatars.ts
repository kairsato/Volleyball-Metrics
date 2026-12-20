// The players: a rigged human model each, posed from the points read off the
// video and wearing the colours seen in it. The models are Microsoft
// Rocketbox's (see public/avatars/LICENSE.txt).

import {
  Bone, BufferGeometry, Color, Group, MathUtils, Matrix4, MeshStandardMaterial, Object3D, Quaternion,
  SkinnedMesh, Texture, TextureLoader, Vector3 as V,
} from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { clone } from "three/addons/utils/SkeletonUtils.js";
import { J, type Pose } from "./motion";

export const BODIES = [
  { id: "tank", name: "Tank top" },
  { id: "jersey", name: "Football shirt" },
  { id: "jersey-locks", name: "Football shirt, long hair" },
  { id: "vest", name: "Vest and trousers" },
  { id: "polo", name: "Polo shirt" },
  { id: "hoodie", name: "Hoodie" },
];
/** What players wear until someone says otherwise; nothing is guessed. */
export const DEFAULT_BODY = "tank";
/** The bodies with see-through parts (hair, mostly). */
const WISPY = new Set(["jersey-locks", "vest", "polo", "hoodie"]);

export type Kit = { shirt: Color; shorts: Color; hair: Color };

type Rest = { turn: Quaternion; at: V };
type Template = {
  scene: Group;
  height: number;
  /** Each bone's turn and place at rest, in the model's own space. */
  rest: Map<string, Rest>;
  masks: { body: Texture; head: Texture; opacity: Texture | null };
};

const templates = new Map<string, Promise<Template>>();

function template(id: string) {
  let loading = templates.get(id);
  if (!loading) {
    loading = load(id);
    templates.set(id, loading);
    loading.catch(() => templates.delete(id));
  }
  return loading;
}

async function load(id: string): Promise<Template> {
  const textures = new TextureLoader();
  const mask = async (part: string) => {
    const map = await textures.loadAsync(`/avatars/${id}-${part}.png`);
    map.flipY = false;
    return map;
  };
  const [gltf, body, head, opacity] = await Promise.all([
    new GLTFLoader().loadAsync(`/avatars/${id}.glb`),
    mask("body"),
    mask("head"),
    WISPY.has(id) ? mask("opacity") : null,
  ]);
  const scene = gltf.scene;
  join(scene);
  scene.updateMatrixWorld(true);
  const rest = new Map<string, Rest>();
  let height = 0;
  const v = new V();
  scene.traverse(node => {
    if (node instanceof Bone) {
      rest.set(node.name, { turn: node.getWorldQuaternion(new Quaternion()), at: node.getWorldPosition(new V()) });
    } else if (node instanceof SkinnedMesh) {
      const points = node.geometry.getAttribute("position").count;
      for (let i = 0; i < points; i++) height = Math.max(height, node.getVertexPosition(i, v).applyMatrix4(node.matrixWorld).y);
    }
  });
  return { scene, height: height || 1.8, rest, masks: { body, head, opacity } };
}

/** Joins the pieces that share a material: some files split one into dozens. */
function join(scene: Group) {
  const groups = new Map<unknown, SkinnedMesh[]>();
  scene.traverse(node => {
    if (node instanceof SkinnedMesh) {
      const same = groups.get(node.material);
      if (same) same.push(node);
      else groups.set(node.material, [node]);
    }
  });
  for (const [first, ...others] of groups.values()) {
    const whole = first.geometry;
    if (!others.length || others.some(m => m.geometry.getAttribute("position") !== whole.getAttribute("position"))) continue;
    const joined = new BufferGeometry();
    for (const [name, attribute] of Object.entries(whole.attributes)) joined.setAttribute(name, attribute);
    const indices: number[] = [];
    for (const mesh of [first, ...others]) for (const i of mesh.geometry.index!.array) indices.push(i);
    joined.setIndex(indices);
    first.geometry = joined;
    for (const mesh of others) mesh.removeFromParent();
  }
}

/** A copy of a material that repaints the shirt, shorts and hair. */
function dress(material: MeshStandardMaterial, mask: Texture, kit: Kit) {
  const out = material.clone();
  out.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, {
      kitMask: { value: mask },
      shirt: { value: kit.shirt },
      shorts: { value: kit.shorts },
      hair: { value: kit.hair },
    });
    shader.fragmentShader = shader.fragmentShader
      .replace("#include <map_pars_fragment>",
        "#include <map_pars_fragment>\nuniform sampler2D kitMask; uniform vec3 shirt; uniform vec3 shorts; uniform vec3 hair;")
      .replace("#include <map_fragment>", `#include <map_fragment>
        vec3 painted = texture2D(kitMask, vMapUv).rgb;
        float lum = dot(diffuseColor.rgb, vec3(0.2126, 0.7152, 0.0722));
        float shade = mix(1.0, clamp(lum / 0.2, 0.3, 2.0), 0.15);
        diffuseColor.rgb = mix(diffuseColor.rgb, shorts * shade, painted.g);
        diffuseColor.rgb = mix(diffuseColor.rgb, shirt * shade, painted.r);
        diffuseColor.rgb = mix(diffuseColor.rgb, hair * clamp(lum / 0.05, 0.4, 1.8), painted.b);`);
  };
  out.customProgramCacheKey = () => "kit";
  return out;
}

const X = new V(1, 0, 0), Y = new V(0, 1, 0), Z = new V(0, 0, 1);

/** The turn of a frame with x along `primary` and y as near `secondary` as it can be. */
function frame(primary: V, secondary: V) {
  const x = primary.clone().normalize();
  const y = secondary.clone().addScaledVector(x, -secondary.dot(x));
  if (y.lengthSq() < 1e-8) y.set(x.y, x.z, x.x).addScaledVector(x, -x.dot(y));
  y.normalize();
  return new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, y, new V().crossVectors(x, y)));
}

/** The turn that takes a bone from its rest frame to the one seen. */
const turning = (primary: V, secondary: V, restPrimary: V, restSecondary: V) =>
  frame(primary, secondary).multiply(frame(restPrimary, restSecondary).invert());

/** The axis a joint bends about, a `natural` one while it is nearly straight. */
function hinge(upper: V, lower: V, natural: V) {
  const u = upper.clone().normalize();
  const fallback = natural.clone().addScaledVector(u, -natural.dot(u)).normalize();
  const bent = new V().crossVectors(u, lower.clone().normalize());
  const sine = bent.length();
  if (sine < 1e-4) return fallback;
  bent.divideScalar(sine);
  // A bend the wrong way round is a misread; no elbow or knee does that.
  const weight = bent.dot(fallback) < -0.5 ? 0 : MathUtils.smoothstep(sine, 0.12, 0.4);
  return fallback.multiplyScalar(1 - weight).addScaledVector(bent, weight).normalize();
}

/** `turn` held within `most` radians of `base`. */
function within(base: Quaternion, turn: Quaternion, most: number) {
  const angle = base.angleTo(turn);
  return angle > most ? base.clone().slerp(turn, most / angle) : turn;
}

/** A point of the model's space (y up, z forward) in the court's (z up). */
const inCourt = (v: V) => new V(v.x, -v.z, v.y);

export class Figure {
  /** Placed in the court. */
  readonly root = new Group();
  /** Which way the head and chest point, in the court. */
  readonly facing = new V(0, 1, 0);
  readonly chest = new V(0, 1, 0);
  private turns = new Map<Object3D, Quaternion>();
  private bones = new Map<string, Bone>();
  private materials: MeshStandardMaterial[] = [];

  private constructor(model: Object3D, private from: Template, readonly height: number, kit: Kit) {
    this.root.add(model);
    this.root.rotation.x = Math.PI / 2;
    this.root.scale.setScalar(height / from.height);
    model.traverse(node => {
      if (node instanceof Bone) this.bones.set(node.name, node);
      if (!(node instanceof SkinnedMesh)) return;
      node.castShadow = true;
      // Its bounds are those of the rest pose, not of where it is now.
      node.frustumCulled = false;
      const material = node.material as MeshStandardMaterial;
      const mask = /opacity/.test(material.name) ? from.masks.opacity : /head/.test(material.name) ? from.masks.head : from.masks.body;
      if (material.map && mask) {
        const dressed = dress(material, mask, kit);
        this.materials.push(dressed);
        node.material = dressed;
      }
    });
  }

  static async load(body: string, height: number, kit: Kit) {
    const from = await template(BODIES.some(b => b.id === body) ? body : DEFAULT_BODY);
    return new Figure(clone(from.scene), from, height, kit);
  }

  private turnOf(node: Object3D): Quaternion {
    const set = this.turns.get(node);
    if (set) return set.clone();
    if (node === this.root || !node.parent) return new Quaternion();
    return this.turnOf(node.parent).multiply(node.quaternion);
  }

  /** Turns a bone by `delta` from its rest, whatever its parents have done. */
  private set(name: string, delta: Quaternion) {
    const bone = this.bones.get(name), rest = this.from.rest.get(name);
    if (!bone || !rest) return;
    const world = delta.clone().multiply(rest.turn);
    bone.quaternion.copy(this.turnOf(bone.parent!).invert().multiply(world));
    this.turns.set(bone, world);
  }

  private restAt(name: string) {
    return this.from.rest.get(name)?.at ?? new V();
  }

  private along(from: string, to: string) {
    return this.restAt(to).clone().sub(this.restAt(from));
  }

  /** Poses the figure; `ball` is where the ball is, if there is one. */
  pose(pose: Pose, ball: V | null) {
    this.turns.clear();
    // Into the model's space: x the body's left, y up, z forward.
    const p = Array.from({ length: 27 }, (_, i) =>
      new V(pose.joints[i * 3], pose.joints[i * 3 + 2], -pose.joints[i * 3 + 1]));
    const mid = (a: V, b: V) => a.clone().add(b).multiplyScalar(0.5);
    const from = (a: V, b: V) => b.clone().sub(a);
    const hips = mid(p[J.lHip], p[J.rHip]), shoulders = mid(p[J.lShoulder], p[J.rShoulder]);
    const up = from(hips, shoulders).normalize();
    const square = (v: V) => v.addScaledVector(up, -v.dot(up)).normalize();
    const leftHip = square(from(p[J.rHip], p[J.lHip])), leftShoulder = square(from(p[J.rShoulder], p[J.lShoulder]));
    const forward = new V().crossVectors(leftShoulder, up).normalize();
    const torso = turning(up, leftShoulder, Y, X);

    const pelvisUp = up.clone().add(Y).normalize();
    this.set("Bip01_Pelvis", turning(pelvisUp, leftHip, Y, X));
    this.set("Bip01_Spine", turning(pelvisUp.clone().add(up), leftHip.clone().lerp(leftShoulder, 0.25), Y, X));

    for (const side of ["L", "R"] as const) {
      const l = side === "L";
      const knee = p[l ? J.lKnee : J.rKnee], ankle = p[l ? J.lAnkle : J.rAnkle], hip = p[l ? J.lHip : J.rHip];
      const toe = p[l ? J.lToe : J.rToe], heel = p[l ? J.lHeel : J.rHeel];
      const thigh = from(hip, knee), shin = from(knee, ankle);
      const toes = from(heel, toe).setY(0).normalize().addScaledVector(forward, 0.5);
      const bend = hinge(thigh, shin, new V().crossVectors(thigh, toes.negate()));
      const names = [`Bip01_${side}_Thigh`, `Bip01_${side}_Calf`, `Bip01_${side}_Foot`, `Bip01_${side}_Toe0`];
      const restThigh = this.along(names[0], names[1]);
      const restBend = new V().crossVectors(restThigh, Z.clone().negate()).normalize();
      this.set(names[0], turning(thigh, bend, restThigh, restBend));
      this.set(names[1], turning(shin, bend, this.along(names[1], names[2]), restBend));
      this.set(names[2], turning(from(ankle, toe), bend, this.along(names[2], names[3]), X));
    }

    this.set("Bip01_Spine1", turning(up, leftHip.clone().lerp(leftShoulder, 0.6), Y, X));
    this.set("Bip01_Spine2", torso);

    const ears = mid(p[J.lEar], p[J.rEar]);
    const wide = p[J.lEar].distanceTo(p[J.rEar]);
    const head = wide > 0.06 && wide < 0.26 ? ears : shoulders.clone().addScaledVector(up, 0.24);
    const restShoulders = mid(this.restAt("Bip01_L_UpperArm"), this.restAt("Bip01_R_UpperArm"));
    const restHead = this.restAt("Bip01_Head").clone().add(new V(0, 0.06, 0.02));
    const neckWay = from(shoulders, head).normalize();
    const lean = neckWay.angleTo(up);
    if (lean > 0.8) neckWay.lerp(up, 1 - 0.8 / lean);
    const neck = torso.clone().slerp(turning(neckWay, leftShoulder, from(restShoulders, restHead), X), 0.6);
    this.set("Bip01_Neck", neck);
    let face = neck;
    // Which way they look is where the nose points, level. Which ear is which
    // isn't needed: from the side the model often has them swapped.
    const nose = from(head, p[J.nose]).setY(0);
    if (nose.length() > 0.02) {
      const ahead = nose.normalize();
      // How far a head is tipped one camera can't tell, but players watch the
      // ball, so it tips to the ball when that is in front of them.
      let tip = -0.1;
      if (ball) {
        const to = ball.clone().sub(new V(pose.at[0], pose.at[1], pose.lift + 0.92 * this.height));
        const flat = Math.hypot(to.x, to.y);
        if ((to.x * ahead.x - to.y * ahead.z) > 0.3 * flat) tip = MathUtils.clamp(Math.atan2(to.z, flat), -0.5, 0.6);
      }
      const gaze = ahead.multiplyScalar(Math.cos(tip)).setY(Math.sin(tip));
      face = within(torso, turning(gaze, neckWay, Z, Y), 1.2);
    }
    this.set("Bip01_Head", face);

    for (const side of ["L", "R"] as const) {
      const l = side === "L", s = l ? 1 : -1;
      const shoulder = p[l ? J.lShoulder : J.rShoulder], elbow = p[l ? J.lElbow : J.rElbow];
      const wrist = p[l ? J.lWrist : J.rWrist], middle = p[l ? J.lMiddle : J.rMiddle];
      const across = from(p[l ? J.lPinky : J.rPinky], p[l ? J.lIndex : J.rIndex]);
      const bone = (part: string) => `Bip01_${side}_${part}`;
      const upper = from(shoulder, elbow), fore = from(elbow, wrist);

      // The shoulder rises with an arm raised above it.
      const raise = MathUtils.clamp(Math.asin(MathUtils.clamp(upper.clone().normalize().dot(up), -1, 1)) * 0.35, 0, 0.45);
      this.set(bone("Clavicle"), new Quaternion().setFromAxisAngle(forward, s * raise).multiply(torso));

      const natural = forward.clone().addScaledVector(up, 0.4).addScaledVector(leftShoulder, -0.3 * s);
      const bend = hinge(upper, fore, new V().crossVectors(upper, natural));
      const restUpper = this.along(bone("UpperArm"), bone("Forearm"));
      const restBend = new V().crossVectors(restUpper, Z).normalize();
      this.set(bone("UpperArm"), turning(upper, bend, restUpper, restBend));

      // The forearm takes half the hand's twist about its length.
      const straight = turning(fore, bend, this.along(bone("Forearm"), bone("Hand")), restBend);
      const axis = fore.clone().normalize();
      const restAcross = this.along(bone("Finger4"), bone("Finger1"));
      const flat = (v: V) => v.addScaledVector(axis, -v.dot(axis));
      const expected = flat(restAcross.clone().applyQuaternion(straight)), seen = flat(across.clone());
      let twist = 0;
      if (expected.lengthSq() > 1e-6 && seen.lengthSq() > 1e-5) {
        twist = MathUtils.clamp(Math.atan2(new V().crossVectors(expected, seen).dot(axis), expected.dot(seen)), -1.9, 1.9);
      }
      this.set(bone("Forearm"), new Quaternion().setFromAxisAngle(axis, twist * 0.5).multiply(straight));

      const followed = new Quaternion().setFromAxisAngle(axis, twist).multiply(straight);
      const palm = from(wrist, middle).normalize();
      const flex = palm.angleTo(axis);
      if (flex > 1.3) palm.lerp(axis, 1 - 1.3 / flex);
      const read = turning(palm, across, this.along(bone("Hand"), bone("Finger2")), restAcross);
      this.set(bone("Hand"), across.lengthSq() > 1e-4 ? followed.slerp(read, 0.7) : followed);
    }

    this.facing.copy(inCourt(Z.clone().applyQuaternion(face)));
    this.chest.copy(inCourt(forward));
    this.stand(pose);
  }

  /** Stands the posed body where they were: hips over `at`, feet at `lift`. */
  private stand(pose: Pose) {
    this.root.position.set(0, 0, 0);
    this.root.updateMatrixWorld(true);
    const where = (name: string) => {
      const bone = this.bones.get(name);
      return bone ? this.root.worldToLocal(bone.getWorldPosition(new V())) : new V();
    };
    const hips = where("Bip01_L_Thigh").add(where("Bip01_R_Thigh")).multiplyScalar(0.5);
    let low = Infinity;
    for (const side of ["L", "R"]) {
      for (const part of ["Foot", "Toe0"]) {
        const name = `Bip01_${side}_${part}`;
        low = Math.min(low, where(name).y - this.restAt(name).y);
      }
    }
    const s = this.root.scale.x;
    this.root.position.set(pose.at[0] - s * hips.x, pose.at[1] + s * hips.z, pose.lift - s * low);
    this.root.updateMatrixWorld(true);
  }

  /** Where their eyes are, in the court. */
  eyes(out: V) {
    const head = this.bones.get("Bip01_Head");
    if (!head) return out.copy(this.root.position).setZ(this.height * 0.93);
    return head.getWorldPosition(out).addScaledVector(this.facing, 0.1).setZ(out.z + 0.07);
  }

  /** The head is left out when looking from inside it. */
  headless(yes: boolean) {
    this.bones.get("Bip01_Head")?.scale.setScalar(yes ? 0.001 : 1);
  }

  dispose() {
    for (const material of this.materials) material.dispose();
    this.root.removeFromParent();
  }
}
