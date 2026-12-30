//! Bodies posed from a few numbers: where the hips are and which way they face,
//! how far the trunk leans, where each foot stands and where each hand is to
//! be. Bones keep the lengths the bodies are fitted with; joints bend the way
//! they bend. Steps are planted feet with a swing between them.

use super::super::bodies::{Body, PoseFrame};
use super::{FEET, UP, V3, add, cross, dot, length, lerp, scale, sub, unit};

/// The bones, as shares of standing height, as the bodies are fitted with.
#[derive(Clone, Copy)]
pub struct Build {
    pub h: f64,
}

impl Build {
    pub fn thigh(&self) -> f64 {
        0.225 * self.h
    }
    pub fn shin(&self) -> f64 {
        0.222 * self.h
    }
    pub fn upper_arm(&self) -> f64 {
        0.162 * self.h
    }
    pub fn forearm(&self) -> f64 {
        0.15 * self.h
    }
    pub fn hand(&self) -> f64 {
        0.052 * self.h
    }
    pub fn arm(&self) -> f64 {
        self.upper_arm() + self.forearm() + self.hand()
    }
    /// The middle of the hips to the middle of the shoulders.
    pub fn trunk(&self) -> f64 {
        0.287 * self.h
    }
    /// How high the hips are over a foot flat on the floor, the knee bent to
    /// `knee` degrees inside, the foot `apart` from under the hip.
    pub fn hips_over(&self, knee: f64, apart: f64) -> f64 {
        let (a, b) = (self.thigh(), self.shin());
        let reach = (a * a + b * b - 2.0 * a * b * knee.to_radians().cos()).sqrt();
        0.09 + (reach * reach - apart * apart).max((0.3 * self.h).powi(2)).sqrt()
    }
}

/// The middle joint of a limb from `root` towards `end`, its bones `a` and `b`
/// long, bent towards `pole`; and where its end gets to.
pub fn bend(root: V3, end: V3, a: f64, b: f64, pole: V3) -> (V3, V3) {
    let d = sub(end, root);
    let reach = length(d).clamp((a - b).abs() + 1e-4, a + b - 1e-4);
    let dir = unit(d);
    let end = add(root, scale(dir, reach));
    let cos = ((a * a + reach * reach - b * b) / (2.0 * a * reach)).clamp(-1.0, 1.0);
    let sin = (1.0 - cos * cos).sqrt();
    let mut side = sub(pole, scale(dir, dot(pole, dir)));
    if length(side) < 1e-6 {
        side = cross(dir, [1.0, 0.0, 0.0]);
        if length(side) < 1e-6 {
            side = cross(dir, [0.0, 1.0, 0.0]);
        }
    }
    let side = unit(side);
    (add(root, add(scale(dir, a * cos), scale(side, a * sin))), end)
}

/// How near straight a leg starts to hold back from it, as a share of its length.
const SOFT: f64 = 0.012;
/// Where to put a foot asked for at `end`, so that a leg `long` from `root`
/// comes to straight gradually: a leg going straight all at once snaps the
/// knee back. Within a centimetre of what was asked wherever it can reach.
fn softly(root: V3, end: V3, long: f64) -> V3 {
    let d = sub(end, root);
    let (far, s) = (length(d), SOFT * long);
    let over = far - (long - s);
    if over <= 0.0 { end } else { add(root, scale(unit(d), long - s * (-over / s).exp())) }
}

/// Turned about the vertical by `a` radians, to the left.
pub fn turn(v: V3, a: f64) -> V3 {
    let (s, c) = a.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

/// Along the floor, made one long.
pub fn level(v: V3) -> V3 {
    unit([v[0], v[1], 0.0])
}

/// Smoothly from 0 to 1 as `f` goes from 0 to 1.
pub fn ease(f: f64) -> f64 {
    let f = f.clamp(0.0, 1.0);
    f * f * (3.0 - 2.0 * f)
}

/// Between two facings along the floor.
pub fn towards(a: V3, b: V3, f: f64) -> V3 {
    let (a, b) = (level(a), level(b));
    let mixed = lerp(a, b, f);
    if length(mixed) < 1e-3 {
        // Opposite ways: turn through the side.
        level(turn(a, std::f64::consts::PI * f))
    } else {
        level(mixed)
    }
}

/// A foot: where the ankle is, and which way the toes point along the floor.
#[derive(Clone, Copy, Debug)]
pub struct Foot {
    pub ankle: V3,
    pub way: V3,
}

/// A hand: where its middle knuckle is to be, the way from wrist to knuckle,
/// and which way the elbow points.
#[derive(Clone, Copy, Debug)]
pub struct Hand {
    pub knuckle: V3,
    pub axis: V3,
    pub elbow: V3,
}

pub fn mix_hands(a: [Hand; 2], b: [Hand; 2], f: f64) -> [Hand; 2] {
    std::array::from_fn(|i| Hand {
        knuckle: lerp(a[i].knuckle, b[i].knuckle, f),
        axis: unit(lerp(a[i].axis, b[i].axis, f)),
        elbow: unit(lerp(a[i].elbow, b[i].elbow, f)),
    })
}

/// The hips and trunk: the middle of the hips, which way the hips face, how
/// far the trunk leans forward and the face turns up, and how far the
/// shoulders are turned left of the hips, in radians; and how far the line of
/// the shoulders is tipped, the right one up, as an arm reaches high.
#[derive(Clone, Copy, Debug)]
pub struct Trunk {
    pub hips: V3,
    pub facing: V3,
    pub lean: f64,
    pub look: f64,
    pub twist: f64,
    pub tilt: f64,
}

/// Where the head and shoulders came to be, for placing the hands.
pub struct Upper {
    pub forehead: V3,
    pub shoulders: V3,
    /// The left and right shoulder.
    pub sides: [V3; 2],
    /// Which way the shoulders face, along the floor, and to their right.
    pub facing: V3,
    pub right: V3,
    /// Up the trunk.
    pub up: V3,
}

/// How far a shoulder rides up as its arm reaches overhead, a share of height.
pub const SHRUG: f64 = 0.03;

/// The upper body alone, to place hands from.
pub fn upper(build: &Build, trunk: &Trunk) -> Upper {
    let h = build.h;
    let f = turn(level(trunk.facing), trunk.twist);
    let r = cross(f, UP);
    let up = add(scale(UP, trunk.lean.cos()), scale(f, trunk.lean.sin()));
    let ahead = sub(scale(f, trunk.lean.cos()), scale(UP, trunk.lean.sin()));
    let shoulders = add(trunk.hips, scale(up, build.trunk()));
    let head = add(shoulders, scale(up, 0.14 * h));
    let face = add(scale(ahead, trunk.look.cos()), scale(up, trunk.look.sin()));
    let crown = sub(scale(up, trunk.look.cos()), scale(ahead, trunk.look.sin()));
    Upper {
        forehead: add(head, add(scale(face, 0.055 * h), scale(crown, 0.045 * h))),
        shoulders,
        sides: [-1.0, 1.0].map(|s| {
            let tip = s * trunk.tilt;
            let along = add(scale(r, trunk.tilt.cos()), scale(up, trunk.tilt.sin()));
            // A shoulder reaching up also rides up on the ribs.
            add(shoulders, add(scale(along, s * 0.11 * h), scale(up, SHRUG * h * (tip / 0.5).clamp(0.0, 1.0))))
        }),
        facing: f,
        right: r,
        up,
    }
}

/// The body in court metres, in the order the analyser keeps points.
pub fn solve(build: &Build, trunk: &Trunk, feet: [Foot; 2], hands: &dyn Fn(&Upper) -> [Hand; 2]) -> [V3; 27] {
    let h = build.h;
    let f = level(trunk.facing);
    let r = cross(f, UP);
    let mut p = [[0.0; 3]; 27];
    p[11] = add(trunk.hips, scale(r, -0.0525 * h));
    p[12] = add(trunk.hips, scale(r, 0.0525 * h));
    for (i, (s, hip, knee, ankle, toe, heel)) in [(-1.0, 11, 13, 15, 17, 19), (1.0, 12, 14, 16, 18, 20)].into_iter().enumerate() {
        let foot = feet[i];
        let pole = add(level(add(foot.way, f)), scale(r, s * 0.15));
        let (joint, end) = bend(p[hip], softly(p[hip], foot.ankle, build.thigh() + build.shin()), build.thigh(), build.shin(), pole);
        let way = level(foot.way);
        p[knee] = joint;
        p[ankle] = end;
        p[toe] = add(end, add(scale(way, 0.105 * h), [0.0, 0.0, -0.07]));
        p[heel] = add(end, add(scale(way, -0.035 * h), [0.0, 0.0, -0.06]));
    }

    let u = upper(build, trunk);
    let fs = u.facing;
    let up = u.up;
    let ahead = sub(scale(fs, trunk.lean.cos()), scale(UP, trunk.lean.sin()));
    let head = add(u.shoulders, scale(up, 0.14 * h));
    let face = add(scale(ahead, trunk.look.cos()), scale(up, trunk.look.sin()));
    let crown = sub(scale(up, trunk.look.cos()), scale(ahead, trunk.look.sin()));
    let on_head = |fwd: f64, top: f64, side: f64| {
        add(head, add(scale(face, fwd * h), add(scale(crown, top * h), scale(u.right, side * h))))
    };
    p[0] = on_head(0.06, -0.012, 0.0);
    p[1] = on_head(0.05, 0.008, -0.0175);
    p[2] = on_head(0.05, 0.008, 0.0175);
    p[3] = on_head(-0.005, 0.0, -0.0425);
    p[4] = on_head(-0.005, 0.0, 0.0425);
    p[5] = u.sides[0];
    p[6] = u.sides[1];

    let wanted = hands(&u);
    for (i, (s, shoulder, elbow, wrist, middle, index, pinky)) in
        [(-1.0, 5, 7, 9, 21, 23, 25), (1.0, 6, 8, 10, 22, 24, 26)].into_iter().enumerate()
    {
        let hand = wanted[i];
        let inward = scale(u.right, -s);
        let axis = unit(hand.axis);
        let at = sub(hand.knuckle, scale(axis, build.hand()));
        let (joint, end) = bend(p[shoulder], at, build.upper_arm(), build.forearm(), hand.elbow);
        let knuckle = add(hand.knuckle, sub(end, at));
        p[elbow] = joint;
        p[wrist] = end;
        p[middle] = knuckle;
        p[index] = add(knuckle, add(scale(inward, 0.018 * h), scale(axis, -0.005 * h)));
        p[pinky] = add(knuckle, add(scale(inward, -0.024 * h), scale(axis, -0.008 * h)));
    }
    p
}

/// Stood still: feet a little wider than the hips, one a little forward, toes
/// turned slightly out, under `place` and facing `facing`.
pub fn stance(build: &Build, place: V3, facing: V3, forward: f64, lift: f64) -> [Foot; 2] {
    let h = build.h;
    let f = level(facing);
    let r = cross(f, UP);
    let (wide, ahead) = (0.075 * h, 0.045 * h * forward);
    let out = 10f64.to_radians();
    [(-1.0, 0), (1.0, 1)].map(|(s, _)| {
        let base = add(place, add(scale(r, s * wide), scale(f, s * ahead)));
        Foot {
            ankle: [base[0], base[1], 0.09 + lift],
            way: unit(add(scale(f, out.cos()), scale(r, s * out.sin()))),
        }
    })
}

/// One foot set down: when, in milliseconds, where its ankle is, and which way
/// the toes point.
#[derive(Clone, Copy, Debug)]
pub struct Plant {
    pub t_ms: f64,
    pub at: V3,
    pub way: V3,
}

/// Where each foot is set down, in order: each foot stays where it was set till
/// it swings to the next place, arcing `arc` metres up.
#[derive(Clone, Debug, Default)]
pub struct Steps {
    pub feet: [Vec<Plant>; 2],
    pub arc: f64,
}

impl Steps {
    /// The foot `side` (0 left, 1 right) at `t_ms`; `None` before it is first set.
    pub fn at(&self, side: usize, t_ms: f64) -> Option<Foot> {
        let plants = &self.feet[side];
        let first = plants.first()?;
        let Some(i) = plants.iter().rposition(|p| p.t_ms <= t_ms) else {
            return Some(Foot { ankle: first.at, way: first.way });
        };
        let a = plants[i];
        let Some(b) = plants.get(i + 1) else {
            return Some(Foot { ankle: a.at, way: a.way });
        };
        let swing = ((b.t_ms - a.t_ms) * 0.6).clamp(1.0, 380.0);
        let off = b.t_ms - swing;
        if t_ms <= off {
            return Some(Foot { ankle: a.at, way: a.way });
        }
        let f = ((t_ms - off) / swing).clamp(0.0, 1.0);
        let mut ankle = lerp(a.at, b.at, ease(f));
        let raise = self.arc.min(0.6 * length(sub(b.at, a.at)) + 0.02);
        ankle[2] += raise * (std::f64::consts::PI * f).sin();
        Some(Foot {
            ankle,
            way: level(lerp(a.way, b.way, f)),
        })
    }
}

/// The steps under a body going along `path`, facing `facing`, between two
/// moments: one foot and then the other, each put down a little ahead, and only
/// once the body has left it behind.
pub fn follow(build: &Build, path: &dyn Fn(f64) -> V3, facing: V3, from: f64, to: f64) -> Steps {
    const EVERY_MS: f64 = 230.0;
    let at = |t: f64| stance(build, path(t), facing, 1.0, 0.0);
    let first = at(from);
    let mut out = Steps {
        feet: [0, 1].map(|i| vec![Plant { t_ms: f64::NEG_INFINITY, at: first[i].ankle, way: first[i].way }]),
        arc: 0.1,
    };
    let mut moved: Option<usize> = None;
    let mut t = from + 100.0;
    while t < to {
        let next = at(t + 100.0);
        let left = [0, 1].map(|i| length(sub(next[i].ankle, out.feet[i][out.feet[i].len() - 1].at)));
        // The one further behind, but never the same one twice running.
        let i = moved.map_or(usize::from(left[1] > left[0]), |m| 1 - m);
        if left[i] > 0.12 {
            out.feet[i].push(Plant { t_ms: t, at: next[i].ankle, way: next[i].way });
            moved = Some(i);
        } else {
            moved = None;
        }
        t += EVERY_MS;
    }
    out
}

/// One reading of a made body, as the analyser keeps them.
pub fn frame(t_ms: i64, p: &[V3; 27]) -> PoseFrame {
    let hips = lerp(p[11], p[12], 0.5);
    // Lift is how far the lowest foot is off the floor: read back, the hips
    // are put as high over it as they are here.
    let lift = FEET.iter().map(|&(i, h)| p[i][2] - h).fold(f64::INFINITY, f64::min).max(0.0);
    PoseFrame {
        t_ms,
        at: [hips[0] as f32, hips[1] as f32],
        lift: lift as f32,
        joints: p
            .iter()
            .flat_map(|q| sub(*q, hips))
            .map(|v| (v * 1000.0).round().clamp(-30000.0, 30000.0) as i16)
            .collect(),
        sure: 1.0,
        turns: None,
    }
}

/// Each joint's parent, outward from the trunk, for keeping bones their length.
const PARENTS: [(usize, usize); 20] = [
    (13, 11),
    (14, 12),
    (15, 13),
    (16, 14),
    (17, 15),
    (18, 16),
    (19, 15),
    (20, 16),
    (7, 5),
    (8, 6),
    (9, 7),
    (10, 8),
    (21, 9),
    (22, 10),
    (23, 21),
    (24, 22),
    (25, 21),
    (26, 22),
    (1, 0),
    (2, 0),
];

/// Which way a body faces along the floor, as an angle.
fn heading(p: &[V3; 27]) -> f64 {
    let way = cross(add(sub(p[5], p[6]), sub(p[11], p[12])), UP);
    way[1].atan2(way[0])
}

fn joints_of(f: &PoseFrame) -> Option<[V3; 27]> {
    (f.joints.len() >= 27 * 3).then(|| std::array::from_fn(|i| std::array::from_fn(|c| f64::from(f.joints[i * 3 + c]) / 1000.0)))
}

fn store(f: &mut PoseFrame, p: &[V3; 27]) {
    // Those were of the points as they were.
    f.turns = None;
    f.joints = p.iter().flatten().map(|v| (v * 1000.0).round().clamp(-30000.0, 30000.0) as i16).collect();
}

/// Smoothed over time, `sigma_ms` either way: the made body's turns from one
/// pose to the next rounded off, its bones kept their lengths.
pub fn smooth(body: &mut Body, sigma_ms: f64) {
    if sigma_ms <= 0.0 || body.frames.len() < 3 {
        return;
    }
    let frames = &body.frames;
    let read: Vec<Option<[V3; 27]>> = frames.iter().map(joints_of).collect();
    let reach = (3.0 * sigma_ms) as i64;
    let mut out = frames.clone();
    for (i, f) in frames.iter().enumerate() {
        let Some(own) = read[i] else { continue };
        let (mut w, mut at, mut lift) = (0.0, [0.0; 2], 0.0);
        let mut p = [[0.0; 3]; 27];
        let first = frames.partition_point(|g| g.t_ms < f.t_ms - reach);
        for (j, g) in frames.iter().enumerate().skip(first) {
            if g.t_ms > f.t_ms + reach {
                break;
            }
            let Some(q) = read[j] else { continue };
            let d = (g.t_ms - f.t_ms) as f64 / sigma_ms;
            let k = (-0.5 * d * d).exp();
            w += k;
            at[0] += k * f64::from(g.at[0]);
            at[1] += k * f64::from(g.at[1]);
            lift += k * f64::from(g.lift);
            for (a, b) in p.iter_mut().zip(q.iter()) {
                *a = add(*a, scale(*b, k));
            }
        }
        if w <= 0.0 {
            continue;
        }
        let mut p = p.map(|v| scale(v, 1.0 / w));
        for (child, parent) in PARENTS {
            let bone = length(sub(own[child], own[parent]));
            let way = sub(p[child], p[parent]);
            if length(way) > 1e-6 {
                p[child] = add(p[parent], scale(unit(way), bone));
            }
        }
        let o = &mut out[i];
        o.at = [(at[0] / w) as f32, (at[1] / w) as f32];
        o.lift = ((lift / w) as f32).max(0.0);
        store(o, &p);
    }
    body.frames = out;
}

/// The made body taking over from the real one: the same as `real` up to
/// `from_ms`, then turning into itself over `over_ms`, so a better body starts
/// from where and how the player really was.
pub fn adopt(made: &mut Body, real: &Body, from_ms: i64, over_ms: i64) {
    let near = |t: i64| -> Option<Stood> {
        let i = real.frames.partition_point(|f| f.t_ms < t);
        let at = [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter_map(|j| real.frames.get(j))
            .filter(|f| (f.t_ms - t).abs() <= 60 && f.sure > 0.0)
            .min_by_key(|f| (f.t_ms - t).abs());
        match at {
            Some(f) => Some(([f64::from(f.at[0]), f64::from(f.at[1]), f64::from(f.lift)], joints_of(f)?)),
            None => between(real, t).map(|(a, b, k)| (lerp(a.0, b.0, k), std::array::from_fn(|i| lerp(a.1[i], b.1[i], k)))),
        }
    };
    // As first seen, before they were.
    let Some(first) = real.frames.iter().find(|f| f.sure > 0.0).map(|f| f.t_ms) else { return };
    for f in made.frames.iter_mut().filter(|f| f.t_ms < from_ms + over_ms) {
        let Some((at, a)) = near(f.t_ms.max(first)) else { continue };
        let Some(b) = joints_of(f) else { continue };
        let k = ease((f.t_ms - from_ms) as f64 / over_ms.max(1) as f64);
        let mix = |x: f64, y: f32| (x + (f64::from(y) - x) * k) as f32;
        f.at = [mix(at[0], f.at[0]), mix(at[1], f.at[1])];
        f.lift = mix(at[2], f.lift);
        // Turned from the way one faces to the way the other does, the shorter
        // way round, and only then from one pose to the other.
        let (from, to) = (heading(&a), heading(&b));
        let round = (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let mut p: [V3; 27] = std::array::from_fn(|i| turn(lerp(turn(a[i], -from), turn(b[i], -to), k), from + round * k));
        // Halfway between two poses the bones keep their lengths, going from
        // the ones read to the ones made.
        for (child, parent) in PARENTS {
            let bone = length(sub(a[child], a[parent])) * (1.0 - k) + length(sub(b[child], b[parent])) * k;
            let way = sub(p[child], p[parent]);
            if length(way) > 1e-6 {
                p[child] = add(p[parent], scale(unit(way), bone));
            }
        }
        store(f, &p);
    }
}

/// A gap this long in what was read of someone is gone across from one side to
/// the other; over a longer one, they could have been anywhere.
const ACROSS_MS: i64 = 700;

/// Where someone was, on the floor, and their joints there.
type Stood = (V3, [V3; 27]);

/// What was read of someone either side of a gap at `t`, and how far across it
/// that is.
pub fn between(real: &Body, t: i64) -> Option<(Stood, Stood, f64)> {
    let i = real.frames.partition_point(|f| f.t_ms < t);
    let a = real.frames[..i].iter().rev().find(|f| f.sure > 0.0)?;
    let b = real.frames[i..].iter().find(|f| f.sure > 0.0)?;
    let stood = |f: &PoseFrame| Some(([f64::from(f.at[0]), f64::from(f.at[1]), f64::from(f.lift)], joints_of(f)?));
    (b.t_ms - a.t_ms <= ACROSS_MS).then_some(())?;
    Some((stood(a)?, stood(b)?, (t - a.t_ms) as f64 / (b.t_ms - a.t_ms).max(1) as f64))
}

/// A made body from its readings.
pub fn body(person: u16, build: &Build, frames: Vec<PoseFrame>) -> Body {
    Body {
        person,
        height: build.h as f32,
        shirt: None,
        shorts: None,
        hair: None,
        frames,
    }
}
