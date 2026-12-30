//! Technique, from the body pose around one touch: the moments that matter,
//! what was measured at them, how that compares with how the skill is done,
//! and where the joints would be if it were done that way.
//!
//! One camera sees angles flattened. A joint that looks bent is bent, because a
//! straight one always looks straight; but a joint that looks straight may be
//! bent towards or away from the camera. So "too bent" is judged from any side,
//! and "not bent enough" only when the player is seen side on.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Action;

// Halpe26's numbering, as far as it is used here.
const NOSE: usize = 0;
const SHOULDERS: [usize; 2] = [5, 6];
const ELBOWS: [usize; 2] = [7, 8];
const WRISTS: [usize; 2] = [9, 10];
const HIPS: [usize; 2] = [11, 12];
const KNEES: [usize; 2] = [13, 14];
const ANKLES: [usize; 2] = [15, 16];
const HEAD: usize = 17;
const NECK: usize = 18;
const HIP: usize = 19;
const TOES: [usize; 2] = [20, 21];
const HEELS: [usize; 2] = [24, 25];
pub const JOINTS: usize = 26;

/// A joint the model is less sure of than this counts as not seen.
const SURE: f32 = 0.35;
/// Pictures further apart than this aren't used to steady a joint; at 25 a
/// second they are 40 ms apart.
const NEXT_MS: i64 = 45;
/// Another player's box over this much of this one's, and the joints may be theirs.
const CROWDED: f32 = 0.35;
/// Shoulders narrower than this many torsos on screen are seen from the side.
const SIDE_ON: f32 = 0.55;
/// Torsos shorter than this, in picture widths, are too small to measure.
const TOO_SMALL: f32 = 0.012;
/// How far from the recorded moment of a touch its contact is looked for.
const CONTACT_MS: i64 = 150;
/// A swinging elbow can open 50 degrees from one picture to the next at 30 a
/// second, and which picture is contact isn't always certain. This long before
/// and after it is looked through for what the arm got to.
const SWING_MS: (i64, i64) = (50, 105);
/// The ball is at the hand if its middle is this near the wrist, in torsos: a
/// hand's length and the ball's radius come to about 0.4.
const TOUCHING: f32 = 0.45;
/// Checks that mean nothing unless the moment of contact is certain.
const AT_CONTACT: [&str; 7] = ["pass_arms", "pass_lean", "set_hands", "attack_arm", "attack_height", "attack_timing", "attack_jump"];
/// An upper body further than this from upright is diving or falling, degrees.
const DIVING: f32 = 60.0;
/// A torso, neck to hips, is about this long; for distances without a court.
const TORSO_M: f32 = 0.5;

/// What was seen of the player in one picture.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Frame {
    #[ts(type = "number")]
    pub t_ms: i64,
    /// Each joint as `[x, y, score]`, `x` and `y` fractions of the picture.
    pub joints: Vec<[f32; 3]>,
    /// How much of the player's box another player's covers, 0 to 1.
    #[serde(default)]
    pub crowded: f32,
    /// Where their feet were on the court, in metres.
    #[serde(default)]
    pub floor: Option<[f32; 2]>,
}

/// What was seen of one player around one touch.
#[derive(Serialize, Deserialize, TS, Clone, Debug, Default)]
pub struct Motion {
    #[ts(type = "number")]
    pub t_ms: i64,
    pub person: u16,
    /// Picture height over width.
    pub aspect: f32,
    /// How far true upright leans from the picture's up where the player is,
    /// in radians clockwise, as the court's calibration has it; 0 if unknown.
    #[serde(default)]
    pub tilt: f32,
    pub frames: Vec<Frame>,
    /// The ball in the same pictures: time, x, y.
    #[ts(type = "[number, number, number][]")]
    pub ball: Vec<(i64, f32, f32)>,
}

#[derive(Serialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Good,
    Fix,
    /// Couldn't be told from these pictures.
    Unseen,
}

/// Where one joint would be if the thing were done as advised.
#[derive(Serialize, TS, Clone, Copy, Debug, PartialEq)]
pub struct Ghost {
    pub joint: u8,
    pub x: f32,
    pub y: f32,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Check {
    pub key: String,
    pub title: String,
    pub verdict: Verdict,
    /// What was seen, in words.
    pub found: String,
    /// What it is compared with.
    pub target: String,
    /// What to change; empty unless there is something to.
    pub advice: String,
    pub drill: String,
    /// The moment it was measured at.
    #[ts(type = "number")]
    pub at_ms: i64,
    /// How far past its limit, from 0 (on it) to 1 (as far as matters); none
    /// when there is nothing to fix or it isn't measured that finely.
    pub miss: Option<f32>,
    pub ghost: Vec<Ghost>,
}

#[derive(Serialize, TS, Clone, Debug, PartialEq)]
pub struct Moment {
    pub name: String,
    #[ts(type = "number")]
    pub t_ms: i64,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Analysis {
    #[ts(type = "number")]
    pub contact_ms: i64,
    pub moments: Vec<Moment>,
    pub checks: Vec<Check>,
    /// Why something or everything couldn't be judged; often empty.
    pub note: String,
    /// Whether the camera sees the player from the side at contact.
    pub side_on: bool,
}

type P = [f32; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
fn scale(a: P, k: f32) -> P {
    [a[0] * k, a[1] * k]
}
fn len(a: P) -> f32 {
    a[0].hypot(a[1])
}
fn dist(a: P, b: P) -> f32 {
    len(sub(a, b))
}
fn unit(a: P) -> P {
    let l = len(a);
    if l > 1e-6 { scale(a, 1.0 / l) } else { [0.0, -1.0] }
}
fn mid(a: P, b: P) -> P {
    scale(add(a, b), 0.5)
}

/// The angle at `b` between `a` and `c`, in degrees: 180 is straight.
fn angle(a: P, b: P, c: P) -> f32 {
    let (u, v) = (unit(sub(a, b)), unit(sub(c, b)));
    (u[0] * v[0] + u[1] * v[1]).clamp(-1.0, 1.0).acos().to_degrees()
}

fn to_segment(p: P, a: P, b: P) -> f32 {
    let ab = sub(b, a);
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    if l2 < 1e-9 {
        return dist(p, a);
    }
    let t = ((sub(p, a)[0] * ab[0] + sub(p, a)[1] * ab[1]) / l2).clamp(0.0, 1.0);
    dist(p, add(a, scale(ab, t)))
}

fn median(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}

/// The pose over time with distances true to the picture: x in widths, y in the
/// same, each joint steadied by the pictures either side of it.
struct Body<'a> {
    m: &'a Motion,
    j: Vec<[Option<P>; JOINTS]>,
    torso: f32,
}

/// The pictures with each joint taken as the middle of where it is in its own
/// picture and in those either side, which throws away one that jumps for a
/// single picture. What is drawn and what is judged are both these.
pub fn steadied(m: &Motion) -> Vec<Frame> {
    let seen = |i: usize, k: usize| m.frames[i].joints.get(k).copied().filter(|p| p[2] >= SURE);
    m.frames
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let near = |n: Option<usize>| n.filter(|&n| n < m.frames.len() && (m.frames[n].t_ms - f.t_ms).abs() <= NEXT_MS);
            let (before, after) = (near(i.checked_sub(1)), near(Some(i + 1)));
            let joints = f
                .joints
                .iter()
                .enumerate()
                .map(|(k, &here)| match (seen(i, k), before.and_then(|n| seen(n, k)), after.and_then(|n| seen(n, k))) {
                    (Some(_), Some(a), Some(b)) => {
                        let middle = |d: usize| {
                            let mut v = [a[d], here[d], b[d]];
                            v.sort_by(f32::total_cmp);
                            v[1]
                        };
                        [middle(0), middle(1), here[2]]
                    }
                    _ => here,
                })
                .collect();
            Frame { joints, ..f.clone() }
        })
        .collect()
}

impl<'a> Body<'a> {
    fn new(m: &'a Motion) -> Body<'a> {
        let j: Vec<[Option<P>; JOINTS]> = steadied(m)
            .iter()
            .map(|f| {
                std::array::from_fn(|k| {
                    f.joints
                        .get(k)
                        .filter(|p| p[2] >= SURE)
                        .map(|p| [p[0], p[1] * m.aspect])
                })
            })
            .collect();
        let torso = median(
            j.iter()
                .filter_map(|f| {
                    let top = f[NECK].or_else(|| Some(mid(f[SHOULDERS[0]]?, f[SHOULDERS[1]]?)))?;
                    let low = f[HIP].or_else(|| Some(mid(f[HIPS[0]]?, f[HIPS[1]]?)))?;
                    Some(dist(top, low))
                })
                .collect(),
        )
        .unwrap_or(0.0);
        Body { m, j, torso }
    }

    fn t(&self, i: usize) -> i64 {
        self.m.frames[i].t_ms
    }

    fn nearest(&self, t: i64) -> Option<usize> {
        (0..self.j.len()).min_by_key(|&i| (self.t(i) - t).abs())
    }

    fn between(&self, from: i64, to: i64) -> impl Iterator<Item = usize> + '_ {
        (0..self.j.len()).filter(move |&i| (from..=to).contains(&self.t(i)))
    }

    fn hip(&self, i: usize) -> Option<P> {
        self.j[i][HIP].or_else(|| Some(mid(self.j[i][HIPS[0]]?, self.j[i][HIPS[1]]?)))
    }

    fn neck(&self, i: usize) -> Option<P> {
        self.j[i][NECK].or_else(|| Some(mid(self.j[i][SHOULDERS[0]]?, self.j[i][SHOULDERS[1]]?)))
    }

    /// The lowest point of the feet, as it shows: larger is lower.
    fn feet(&self, i: usize) -> Option<f32> {
        ANKLES
            .iter()
            .chain(&TOES)
            .chain(&HEELS)
            .filter_map(|&k| self.j[i][k].map(|p| p[1]))
            .reduce(f32::max)
    }

    /// An elbow's angle, if the arm shows at enough of its length to mean something.
    fn elbow(&self, i: usize, side: usize) -> Option<f32> {
        let (s, e, w) = (self.j[i][SHOULDERS[side]]?, self.j[i][ELBOWS[side]]?, self.j[i][WRISTS[side]]?);
        (dist(s, e) > 0.35 * self.torso && dist(e, w) > 0.3 * self.torso).then(|| angle(s, e, w))
    }

    fn knee(&self, i: usize, side: usize) -> Option<f32> {
        let (h, k, a) = (self.j[i][HIPS[side]]?, self.j[i][KNEES[side]]?, self.j[i][ANKLES[side]]?);
        (dist(h, k) > 0.4 * self.torso && dist(k, a) > 0.4 * self.torso).then(|| angle(h, k, a))
    }

    /// An elbow's angle around picture `i`: the middle of the five.
    fn elbow_around(&self, i: usize, side: usize) -> Option<f32> {
        median((i.saturating_sub(2)..(i + 3).min(self.j.len())).filter_map(|n| self.elbow(n, side)).collect())
    }

    /// Whether a hand was up above the face: playing overhead.
    fn hand_up(&self, i: usize) -> bool {
        let face = self.j[i][NOSE].map(|p| p[1]).or_else(|| Some(self.neck(i)?[1] - 0.4 * self.torso));
        let top = WRISTS.iter().filter_map(|&w| Some(self.j[i][w]?[1])).reduce(f32::min);
        face.zip(top).is_some_and(|(face, top)| top < face)
    }

    fn hands_apart(&self, i: usize) -> bool {
        self.j[i][WRISTS[0]]
            .zip(self.j[i][WRISTS[1]])
            .is_some_and(|(a, b)| dist(a, b) > 0.9 * self.torso)
    }

    /// Arms held low and straight: a ball played on the forearms.
    fn platform(&self, i: usize) -> bool {
        !self.hand_up(i)
            && (0..2)
                .filter_map(|s| self.elbow_around(i, s))
                .reduce(f32::min)
                .is_some_and(|a| a >= 140.0)
    }

    /// The more bent of the knees.
    fn bend(&self, i: usize) -> Option<f32> {
        [self.knee(i, 0), self.knee(i, 1)].into_iter().flatten().reduce(f32::min)
    }

    /// The picture with the most bent knee in a stretch of time.
    fn deepest(&self, from: i64, to: i64) -> Option<(usize, f32)> {
        self.between(from, to)
            .filter_map(|i| Some((i, self.bend(i)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Whether the legs showed with little in front of them.
    fn legs_clear(&self, i: usize) -> bool {
        self.m.frames[i].crowded < 0.2 && ANKLES.iter().all(|&k| self.j[i][k].is_some())
    }

    fn feet_seen(&self, from: i64, to: i64) -> bool {
        let mut pictures = self.between(from, to).peekable();
        pictures.peek().is_some() && pictures.all(|i| self.legs_clear(i))
    }

    /// +1 if the toes point right in the picture, -1 if left, `None` if the
    /// feet don't say clearly.
    fn facing(&self, i: usize) -> Option<f32> {
        let way: f32 = (0..2)
            .filter_map(|s| Some(self.j[i][TOES[s]]?[0] - self.j[i][HEELS[s]]?[0]))
            .sum();
        (way.abs() > 0.15 * self.torso).then_some(way.signum())
    }

    /// How far the upper body is turned clockwise from true upright, degrees.
    fn lean(&self, i: usize) -> Option<f32> {
        let v = sub(self.neck(i)?, self.hip(i)?);
        let turned = v[0].atan2(-v[1]) - self.m.tilt;
        Some(turned.to_degrees())
    }

    /// Whether both hands were up and together: a ball played with the two of
    /// them overhead, as a set is.
    fn two_hands_up(&self, i: usize) -> bool {
        let (Some(a), Some(b)) = (self.j[i][WRISTS[0]], self.j[i][WRISTS[1]]) else {
            return false;
        };
        let Some(neck) = self.neck(i) else {
            return false;
        };
        a[1] < neck[1] && b[1] < neck[1] && dist(a, b) < 0.8 * self.torso
    }

    /// How wide the shoulders show against the torso, around `t`.
    fn shoulders(&self, t: i64) -> Option<f32> {
        median(
            self.between(t - CONTACT_MS, t + CONTACT_MS)
                .filter_map(|i| Some(dist(self.j[i][SHOULDERS[0]]?, self.j[i][SHOULDERS[1]]?) / self.torso))
                .collect(),
        )
    }

    fn ball(&self, t: i64) -> Option<P> {
        self.m
            .ball
            .iter()
            .filter(|b| (b.0 - t).abs() <= 40)
            .min_by_key(|b| (b.0 - t).abs())
            .map(|b| [b.1, b.2 * self.m.aspect])
    }

    /// The picture where the ball was at the part that plays it, near the
    /// moment the ball's path gave, and `true`; or that moment and `false` if the
    /// ball wasn't seen there.
    fn contact(&self, action: Action) -> Option<(usize, bool)> {
        let forearms = matches!(action, Action::Reception | Action::Dig);
        // As far off in time as this counts like this much further from the ball.
        let late = 0.3 * self.torso / CONTACT_MS as f32;
        self.between(self.m.t_ms - CONTACT_MS, self.m.t_ms + CONTACT_MS)
            .filter_map(|i| {
                let ball = self.ball(self.t(i))?;
                let near = (0..2)
                    .filter_map(|s| {
                        let w = self.j[i][WRISTS[s]]?;
                        Some(match self.j[i][ELBOWS[s]] {
                            Some(e) if forearms => to_segment(ball, e, w),
                            _ => dist(ball, w),
                        })
                    })
                    .reduce(f32::min)?;
                Some((i, near, near + (self.t(i) - self.m.t_ms).abs() as f32 * late))
            })
            .filter(|&(_, near, _)| near < 0.9 * self.torso)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, ..)| (i, true))
            .or_else(|| Some((self.nearest(self.m.t_ms)?, false)))
    }

    fn ghost(&self, joint: usize, p: P) -> Ghost {
        Ghost {
            joint: joint as u8,
            x: p[0],
            y: p[1] / self.m.aspect,
        }
    }

    /// The forearm carried on in line with the upper arm.
    fn straight_arm(&self, i: usize, side: usize) -> Vec<Ghost> {
        let (Some(s), Some(e), Some(w)) = (self.j[i][SHOULDERS[side]], self.j[i][ELBOWS[side]], self.j[i][WRISTS[side]]) else {
            return Vec::new();
        };
        let to = add(e, scale(unit(sub(e, s)), dist(e, w)));
        vec![self.ghost(ELBOWS[side], e), self.ghost(SHOULDERS[side], s), self.ghost(WRISTS[side], to)]
    }

    /// The whole body lowered until the knees are bent to `degrees`, feet where
    /// they are.
    fn lower(&self, i: usize, degrees: f32) -> Vec<Ghost> {
        let mut out = Vec::new();
        let mut drop = Vec::new();
        for side in 0..2 {
            let (Some(h), Some(k), Some(a)) = (self.j[i][HIPS[side]], self.j[i][KNEES[side]], self.j[i][ANKLES[side]]) else {
                continue;
            };
            let (shin, thigh) = (dist(a, k), dist(k, h));
            let reach = (shin * shin + thigh * thigh - 2.0 * shin * thigh * degrees.to_radians().cos()).max(0.0).sqrt();
            if reach >= dist(a, h) {
                out.extend([self.ghost(HIPS[side], h), self.ghost(KNEES[side], k), self.ghost(ANKLES[side], a)]);
                continue;
            }
            let up = unit(sub(h, a));
            let hip = add(a, scale(up, reach));
            // The knee where both bones reach, on the side the player faces.
            let along = (shin * shin - thigh * thigh + reach * reach) / (2.0 * reach.max(1e-6));
            let out_by = (shin * shin - along * along).max(0.0).sqrt();
            let base = add(a, scale(up, along));
            let across = [-up[1], up[0]];
            let one = add(base, scale(across, out_by));
            let other = add(base, scale(across, -out_by));
            // The side the knee already bends to, or else the side they face.
            let now = up[0] * sub(k, a)[1] - up[1] * sub(k, a)[0];
            let keep = if now.abs() > 0.1 * shin {
                now > 0.0
            } else {
                (one[0] - other[0]) * self.facing(i).unwrap_or(1.0) >= 0.0
            };
            let knee = if keep { one } else { other };
            drop.push(sub(hip, h));
            out.extend([self.ghost(HIPS[side], hip), self.ghost(KNEES[side], knee), self.ghost(ANKLES[side], a)]);
        }
        let Some(moved) = drop.iter().copied().reduce(add).map(|d| scale(d, 1.0 / drop.len() as f32)) else {
            return Vec::new();
        };
        for joint in [NOSE, HEAD, NECK, HIP].into_iter().chain(SHOULDERS).chain(ELBOWS).chain(WRISTS) {
            if let Some(p) = self.j[i][joint] {
                out.push(self.ghost(joint, add(p, moved)));
            }
        }
        out
    }

    /// The upper body tipped to `degrees` forward of upright.
    fn tip(&self, i: usize, degrees: f32) -> Vec<Ghost> {
        let (Some(hip), Some(neck)) = (self.hip(i), self.neck(i)) else {
            return Vec::new();
        };
        let Some(facing) = self.facing(i) else {
            return Vec::new();
        };
        let v = sub(neck, hip);
        let turn = facing * degrees.to_radians() + self.m.tilt - v[0].atan2(-v[1]);
        let (sin, cos) = turn.sin_cos();
        let mut out = vec![self.ghost(HIP, hip)];
        for joint in [NOSE, HEAD, NECK].into_iter().chain(SHOULDERS).chain(ELBOWS).chain(WRISTS) {
            if let Some(p) = self.j[i][joint] {
                let d = sub(p, hip);
                out.push(self.ghost(joint, add(hip, [cos * d[0] - sin * d[1], sin * d[0] + cos * d[1]])));
            }
        }
        out
    }

    /// An arm raised along `way` from the shoulder, at its own length.
    fn raise(&self, i: usize, side: usize, way: P) -> Vec<Ghost> {
        let Some(s) = self.j[i][SHOULDERS[side]] else {
            return Vec::new();
        };
        // The longest the arm shows anywhere, so that a foreshortened one isn't drawn short.
        let longest = |a: usize, b: usize| {
            (0..self.j.len())
                .filter_map(|n| Some(dist(self.j[n][a]?, self.j[n][b]?)))
                .fold(0.0f32, f32::max)
                .min(0.8 * self.torso)
        };
        let way = unit(way);
        let elbow = add(s, scale(way, longest(SHOULDERS[side], ELBOWS[side])));
        let wrist = add(elbow, scale(way, longest(ELBOWS[side], WRISTS[side])));
        vec![self.ghost(SHOULDERS[side], s), self.ghost(ELBOWS[side], elbow), self.ghost(WRISTS[side], wrist)]
    }

    /// Both hands brought up to just above the forehead.
    fn hands_up(&self, i: usize) -> Vec<Ghost> {
        let Some(face) = self.j[i][NOSE] else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for side in 0..2 {
            let Some(s) = self.j[i][SHOULDERS[side]] else { continue };
            let hand = [face[0] + self.facing(i).unwrap_or(0.0) * 0.12 * self.torso, face[1] - 0.4 * self.torso];
            // Elbows out and below, between shoulder and hand.
            let elbow = add(mid(s, hand), [if side == 0 { 0.2 } else { -0.2 } * self.torso, 0.15 * self.torso]);
            out.extend([self.ghost(SHOULDERS[side], s), self.ghost(ELBOWS[side], elbow), self.ghost(WRISTS[side], hand)]);
        }
        out
    }
}

struct Finding {
    key: &'static str,
    title: &'static str,
    target: &'static str,
    drill: &'static str,
    at_ms: i64,
}

impl Finding {
    fn made(self, verdict: Verdict, found: String, advice: &str, ghost: Vec<Ghost>) -> Check {
        Check {
            key: self.key.into(),
            title: self.title.into(),
            verdict,
            found,
            target: self.target.into(),
            advice: advice.into(),
            drill: self.drill.into(),
            at_ms: self.at_ms,
            miss: None,
            ghost,
        }
    }
    fn good(self, found: String) -> Check {
        self.made(Verdict::Good, found, "", Vec::new())
    }
    fn fix(self, found: String, advice: &str, ghost: Vec<Ghost>) -> Check {
        self.made(Verdict::Fix, found, advice, ghost)
    }
    fn unseen(self, why: &str) -> Check {
        self.made(Verdict::Unseen, why.into(), "", Vec::new())
    }
}

const FROM_THE_FRONT: &str = "Facing towards or away from the camera, so the bend can't be seen";
const NOT_SEEN: &str = "Those joints aren't clear enough in these pictures";
const LEGS_HIDDEN: &str = "The legs are hidden here";

/// An angle to add to a finding; only seen from the side is it worth a number.
fn degrees(side_on: bool, a: f32) -> String {
    if side_on { format!(" ({a:.0}°)") } else { String::new() }
}

/// Checks of a ball played on the forearms. Receiving a serve asks more: still
/// arms and still feet.
fn pass(b: &Body, c: usize, side_on: bool, receiving: bool, out: &mut Vec<Check>) {
    let at = b.t(c);
    let arms = Finding {
        key: "pass_arms",
        title: "Arms straight at contact",
        target: "Elbows about 170°; skilled passers average 172°, beginners 161°",
        drill: "Pass against a wall from two metres, holding the finished platform for a second each time.",
        at_ms: at,
    };
    // Both arms make the platform, so the more bent one counts.
    let elbows: Vec<(usize, f32)> = (0..2).filter_map(|s| Some((s, b.elbow_around(c, s)?))).collect();
    out.push(match elbows.iter().map(|e| e.1).reduce(f32::min) {
        None => arms.unseen(NOT_SEEN),
        Some(worst) if worst < 150.0 => {
            let ghost = elbows.iter().filter(|e| e.1 < 165.0).flat_map(|e| b.straight_arm(c, e.0)).collect();
            arms.fix(
                format!("An elbow was bent{}", degrees(side_on, worst)),
                "Lock your elbows before the ball arrives: thumbs together and pointing down, so the forearms make one flat platform.",
                ghost,
            )
        }
        Some(worst) => arms.good(format!("Arms straight{}", degrees(side_on, worst))),
    });

    let knees = Finding {
        key: "pass_knees",
        title: "Knees bent before the ball",
        target: "Knees about 135° or lower going into the pass",
        drill: "Shuffle, stop low, then pass: three sets of ten balls tossed by a partner.",
        at_ms: at,
    };
    out.push(match b.deepest(at - 500, at) {
        None => knees.unseen(NOT_SEEN),
        Some((i, _)) if !b.legs_clear(i) => knees.unseen(LEGS_HIDDEN),
        Some((i, a)) if a <= 150.0 => {
            let knees = Finding { at_ms: b.t(i), ..knees };
            knees.good(format!("Knees bent{}", degrees(side_on, a)))
        }
        Some((i, a)) if side_on => {
            let knees = Finding { at_ms: b.t(i), ..knees };
            knees.fix(
                format!("Knees barely bent: close to standing{}", degrees(side_on, a)),
                "Get low before the ball arrives: bend your knees and keep your weight on the balls of your feet.",
                b.lower(i, 130.0),
            )
        }
        Some(_) => knees.unseen(FROM_THE_FRONT),
    });

    if !receiving {
        return;
    }
    let lean = Finding {
        key: "pass_lean",
        title: "Upper body tipped forward",
        target: "About 20° forward; beginners average 9°",
        drill: "Pass from a ready stance with your chin over your toes.",
        at_ms: at,
    };
    out.push(match (b.lean(c), b.facing(c)) {
        (Some(turned), Some(facing)) if side_on => {
            let forward = turned * facing;
            // The further the picture leans from true upright here, the less
            // exactly the calibration says where upright is.
            let unsure = 0.2 * b.m.tilt.abs().to_degrees();
            if forward < 5.0 && forward >= 5.0 - unsure {
                lean.unseen("Too close to call from this camera angle")
            } else if forward >= 5.0 {
                lean.good(format!("Tipped {forward:.0}° forward"))
            } else {
                let found = if forward < -5.0 {
                    format!("Leaning back {:.0}°", -forward)
                } else {
                    format!("Upright: {:.0}° forward", forward.max(0.0))
                };
                lean.fix(
                    found,
                    "Tip your chest forward over your knees, so the ball stays in front of you and goes forward, not back.",
                    b.tip(c, 22.0),
                )
            }
        }
        (Some(_), _) if !side_on => lean.unseen("Leaning forward only shows from the side"),
        _ => lean.unseen(NOT_SEEN),
    });

    let swing = Finding {
        key: "pass_swing",
        title: "Arms kept quiet",
        target: "Hands stay below shoulder height after contact",
        drill: "A partner tosses softly; pass using your legs, with your arms held still.",
        at_ms: at,
    };
    let rise = b
        .between(at, at + 300)
        .filter_map(|i| {
            let high = (0..2)
                .filter_map(|s| Some(b.j[i][SHOULDERS[s]]?[1] - b.j[i][WRISTS[s]]?[1]))
                .reduce(f32::max)?;
            Some((i, high / b.torso))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    out.push(match rise {
        None => swing.unseen(NOT_SEEN),
        Some((i, high)) if high > 0.3 => {
            let swing = Finding { at_ms: b.t(i), ..swing };
            swing.fix(
                "Hands swung up above the shoulders after contact".into(),
                "Don't swing at the ball. Send it with your legs and a still platform, finishing with your hands below your shoulders.",
                Vec::new(),
            )
        }
        Some(_) => swing.good("Hands stayed below the shoulders".into()),
    });

    let feet = Finding {
        key: "pass_feet",
        title: "Stopped before passing",
        target: "Feet and body still through the last quarter second",
        drill: "A partner tosses short or wide: shuffle, stop, then pass.",
        at_ms: at,
    };
    let from = b.nearest(at - 250).filter(|&i| at - b.t(i) >= 150);
    // Across the picture only: towards or away from the camera is too coarse to
    // measure over a quarter second, and up and down is crouching. Moving means
    // the hips and a foot both travelling: sinking back shifts only the hips,
    // and a reaching step only a foot.
    let speed = from.and_then(|i| {
        let secs = (at - b.t(i)) as f32 / 1000.0;
        let hips = (b.hip(i)?[0] - b.hip(c)?[0]).abs();
        let foot = ANKLES
            .iter()
            .filter_map(|&k| Some((b.j[i][k]?[0] - b.j[c][k]?[0]).abs()))
            .reduce(f32::max)?;
        Some(hips.min(foot) / b.torso * TORSO_M / secs)
    });
    let covered = from.is_some_and(|i| !b.legs_clear(i) || !b.legs_clear(c));
    out.push(match speed {
        _ if covered => feet.unseen(LEGS_HIDDEN),
        None => feet.unseen(NOT_SEEN),
        Some(v) if v > 1.3 => feet.fix(
            format!("Still moving at about {v:.1} m/s at contact"),
            "Read the serve early, get there, and stop before you pass.",
            Vec::new(),
        ),
        Some(_) => feet.good("Nearly still at contact".into()),
    });
}

/// Checks of an overhead set.
fn set(b: &Body, c: usize, side_on: bool, out: &mut Vec<Check>) {
    let at = b.t(c);
    let hands = Finding {
        key: "set_hands",
        title: "Ball taken above your forehead",
        target: "Hands up at your forehead or above at contact",
        drill: "Set to yourself against a wall, catching each ball just above your forehead.",
        at_ms: at,
    };
    // The highest the hands were against the face, in the pictures round contact.
    let highest = b
        .between(at - SWING_MS.0, at + SWING_MS.0)
        .filter_map(|i| {
            let face = b.j[i][NOSE]?;
            let wrists: Vec<P> = WRISTS.iter().filter_map(|&w| b.j[i][w]).collect();
            let mean = wrists.iter().map(|w| w[1]).sum::<f32>() / wrists.len() as f32;
            (!wrists.is_empty()).then(|| (i, (face[1] - mean) / b.torso))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    out.push(match highest {
        Some((_, high)) if high > -0.1 => hands.good("Hands up at your face or above".into()),
        Some((i, _)) => Finding { at_ms: b.t(i), ..hands }.fix(
            "Hands below your face".into(),
            "Get your feet under the ball and take it just above your forehead, elbows out.",
            b.hands_up(i),
        ),
        None => hands.unseen(NOT_SEEN),
    });

    let extend = Finding {
        key: "set_extend",
        title: "Arms push through",
        target: "Elbows reach about 160° as the ball leaves; about 140° at contact",
        drill: "Set to a target and hold the finish with your arms stretched towards it.",
        at_ms: at,
    };
    // The straightest each arm got in the moments after contact.
    let reach: Vec<(usize, usize, f32)> = (0..2)
        .filter_map(|s| {
            b.between(at, at + 350)
                .filter_map(|i| Some((s, i, b.elbow(i, s)?)))
                .max_by(|a, b| a.2.total_cmp(&b.2))
        })
        .collect();
    out.push(match reach.iter().copied().min_by(|a, b| a.2.total_cmp(&b.2)) {
        None => extend.unseen(NOT_SEEN),
        Some((_, i, a)) if a < 135.0 => {
            let extend = Finding { at_ms: b.t(i), ..extend };
            extend.fix(
                format!("Arms didn't straighten through{}", degrees(side_on, a)),
                "Finish every set by stretching your arms up and towards the target.",
                reach.iter().flat_map(|r| b.straight_arm(r.1, r.0)).collect(),
            )
        }
        Some((_, _, a)) => extend.good(format!("Arms stretched through the ball{}", degrees(side_on, a))),
    });

    let legs = Finding {
        key: "set_legs",
        title: "Legs in the set",
        target: "Knees bent going in (about 115°), straightening through the ball",
        drill: "Toss, bend and set to a partner six metres away, pushing from the legs.",
        at_ms: at,
    };
    out.push(match b.deepest(at - 600, at) {
        None => legs.unseen(NOT_SEEN),
        Some((i, _)) if !b.legs_clear(i) => legs.unseen(LEGS_HIDDEN),
        Some((i, a)) if a <= 152.0 => {
            let legs = Finding { at_ms: b.t(i), ..legs };
            legs.good(format!("Knees bent going in{}", degrees(side_on, a)))
        }
        Some((i, a)) if side_on => {
            let legs = Finding { at_ms: b.t(i), ..legs };
            legs.fix(
                format!("Legs stayed nearly straight{}", degrees(side_on, a)),
                "Bend your knees as you get under the ball and push up through them: more height without more arm.",
                b.lower(i, 120.0),
            )
        }
        Some(_) => legs.unseen(FROM_THE_FRONT),
    });
}

/// The moments of a jump around an attack: how low the hips went, when the
/// feet left the floor, the top, and the landing.
struct Jump {
    plant: usize,
    takeoff: usize,
    peak: usize,
    landing: Option<usize>,
}

fn jump(b: &Body, c: usize) -> Option<Jump> {
    let at = b.t(c);
    // Where the feet were on the floor before the jump and after it. Seen from
    // above, moving towards or away from the camera shifts the floor on screen,
    // so it is taken to move evenly from the one to the other.
    let standing = |from: i64, to: i64| {
        b.between(from, to)
            .filter_map(|i| Some((b.t(i), b.feet(i)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    };
    let (before, after) = match (standing(at - 700, at - 300), standing(at + 300, at + 800)) {
        (Some(a), Some(z)) => (a, z),
        (Some(a), None) => (a, a),
        (None, Some(z)) => (z, z),
        (None, None) => return None,
    };
    let floor = |i: usize| {
        if after.0 == before.0 {
            return before.1;
        }
        let f = ((b.t(i) - before.0) as f32 / (after.0 - before.0) as f32).clamp(0.0, 1.0);
        before.1 + (after.1 - before.1) * f
    };
    // How far off the floor the feet and the hips are, in torsos.
    let feet = |i: usize| b.feet(i).map(|y| (floor(i) - y) / b.torso);
    let hips = |i: usize| b.hip(i).map(|p| (floor(i) - p[1]) / b.torso);
    let highest = b
        .between(at - 300, at + 300)
        .filter_map(|i| Some((i, feet(i)?)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    if highest.1 < 0.35 {
        return None;
    }
    // Running towards or away from the camera can leave the floor line off by a
    // little, so leaving it is judged against how high the feet went.
    let off = (0.5 * highest.1).max(0.15);
    let takeoff = (0..highest.0).rev().find(|&i| feet(i).is_some_and(|l| l <= off))? + 1;
    let landing = (highest.0..b.j.len()).find(|&i| feet(i).is_some_and(|l| l <= (0.3 * highest.1).max(0.15)));
    let peak = (takeoff..landing.unwrap_or(b.j.len()))
        .filter_map(|i| Some((i, hips(i)?)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let plant = b
        .between(b.t(takeoff) - 500, b.t(takeoff))
        .filter_map(|i| Some((i, hips(i)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    // The body must have gone up, not only the feet been tucked.
    (peak.1 - plant.1 > 0.25).then_some(Jump {
        plant: plant.0,
        takeoff,
        peak: peak.0,
        landing,
    })
}

/// Checks of an attack.
fn attack(b: &Body, c: usize, side_on: bool, jumped: Option<&Jump>, out: &mut Vec<Check>) {
    let at = b.t(c);
    // The hand that hit is the one nearest the ball, or else the higher one.
    let hand = {
        let ball = b.ball(at);
        (0..2)
            .filter_map(|s| {
                let w = b.j[c][WRISTS[s]]?;
                Some((s, ball.map_or(w[1], |ball| dist(ball, w))))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|h| h.0)
    };

    let approach = Finding {
        key: "attack_approach",
        title: "Run-up",
        target: "Three or four steps, about 1.5 m or more",
        drill: "Approach footwork without a ball, the last two steps quick: left, right-left.",
        at_ms: at,
    };
    let plant = Finding {
        key: "attack_load",
        title: "Loading the jump",
        target: "Knees about 100° at the last step",
        drill: "Slow approach jumps, sinking into the last two steps before taking off.",
        at_ms: at,
    };
    let free = Finding {
        key: "attack_free_arm",
        title: "Both arms up",
        target: "The free arm raised to the ball as you jump",
        drill: "Arm swings without a ball: both arms back, then both up; then with the approach.",
        at_ms: at,
    };
    let timing = Finding {
        key: "attack_timing",
        title: "Hitting at the top",
        target: "Contact within about a tenth of a second of the top of your jump",
        drill: "A partner tosses; catch the ball at the very top of your jump.",
        at_ms: at,
    };
    match jumped {
        Some(j) => {
            let off = b.t(j.takeoff);
            // How far the feet travelled over the floor in the last second or so.
            let start = b.nearest(off - 1200).filter(|&i| off - b.t(i) >= 700);
            let last = j.takeoff.saturating_sub(1);
            let ran = start.and_then(|i| match (b.m.frames[i].floor, b.m.frames[last].floor) {
                (Some(a), Some(z)) => Some((a[0] - z[0]).hypot(a[1] - z[1])),
                _ => Some(dist(b.hip(i)?, b.hip(last)?) / b.torso * TORSO_M),
            });
            let approach = Finding { at_ms: b.t(j.plant), ..approach };
            let clear = start.is_some_and(|i| [i, j.plant, last].iter().all(|&i| b.legs_clear(i)));
            out.push(match ran {
                None => approach.unseen("The run-up is mostly out of these pictures"),
                Some(_) if !clear => approach.unseen("The legs are hidden for part of the run-up"),
                Some(m) if m < 0.9 => approach.fix(
                    format!("Jumped almost from standing: about {m:.1} m of run-up"),
                    "Wait further back, then take three or four steps, speeding up into the jump.",
                    Vec::new(),
                ),
                Some(m) => approach.good(format!("About {m:.1} m of run-up")),
            });

            let low = b.deepest(b.t(j.plant) - 150, off);
            out.push(match low {
                None => plant.unseen(NOT_SEEN),
                Some((i, _)) if !b.legs_clear(i) => plant.unseen("The legs are hidden as they load the jump"),
                Some((i, a)) if a <= 135.0 => {
                    let plant = Finding { at_ms: b.t(i), ..plant };
                    plant.good(format!("Knees bent before the jump{}", degrees(side_on, a)))
                }
                Some((i, a)) if side_on => {
                    let plant = Finding { at_ms: b.t(i), ..plant };
                    plant.fix(
                        format!("Knees barely bent before the jump{}", degrees(side_on, a)),
                        "Sink into your last step: bend your knees more, then drive up.",
                        b.lower(i, 105.0),
                    )
                }
                Some(_) => plant.unseen(FROM_THE_FRONT),
            });

            if let Some(hand) = hand {
                let other = 1 - hand;
                let high = b
                    .between(off - 150, at)
                    .filter_map(|i| Some((i, (b.j[i][SHOULDERS[other]]?[1] - b.j[i][WRISTS[other]]?[1]) / b.torso)))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                out.push(match high {
                    None => free.unseen(NOT_SEEN),
                    Some((i, h)) if h < 0.2 => {
                        let free = Finding { at_ms: b.t(i), ..free };
                        let way = [b.facing(i).unwrap_or(0.0) * 0.4, -1.0];
                        free.fix(
                            "The free arm stayed low".into(),
                            "Swing both arms up. Point the free arm at the ball: it lifts you and lines up your shoulders.",
                            b.raise(i, other, way),
                        )
                    }
                    Some(_) => free.good("Free arm raised".into()),
                });
            }

            let late = at - b.t(j.peak);
            out.push(if late > 120 {
                timing.fix(
                    format!("Hit {:.2} s after the top, on the way down", late as f32 / 1000.0),
                    "Start your jump a little later, or get under the set sooner, so you meet the ball at the top.",
                    Vec::new(),
                )
            } else if late < -200 {
                timing.fix(
                    format!("Hit {:.2} s before the top, on the way up", -late as f32 / 1000.0),
                    "Wait a moment longer before you swing. (A quick set is meant to be hit like this.)",
                    Vec::new(),
                )
            } else {
                timing.good("Hit near the top of the jump".into())
            });
        }
        None => {
            let jumping = Finding {
                key: "attack_jump",
                title: "Jumping to hit",
                target: "Off the floor",
                drill: "Set yourself up behind the ball, then approach and jump.",
                at_ms: at,
            };
            out.push(if b.feet_seen(at - 300, at + 300) {
                jumping.fix(
                    "Hit from the floor".into(),
                    "Get behind and under the set early enough to take off and hit it high.",
                    Vec::new(),
                )
            } else {
                jumping.unseen("The feet are hidden, so whether they jumped can't be told")
            });
        }
    }

    let arm = Finding {
        key: "attack_arm",
        title: "Arm long at contact",
        target: "Elbow about 145° or straighter (college hitters average about 34° short of straight)",
        drill: "Wall spikes: reach high and snap the ball down into the floor.",
        at_ms: at,
    };
    let height = Finding {
        key: "attack_height",
        title: "Contact above your head",
        target: "Hitting hand above the top of your head",
        drill: "Jump and touch a ball held at your highest reach, with a straight arm.",
        at_ms: at,
    };
    let Some(hand) = hand else {
        out.push(arm.unseen(NOT_SEEN));
        out.push(height.unseen(NOT_SEEN));
        return;
    };
    let up = [b.facing(c).unwrap_or(0.0) * 0.25, -1.0];
    // A fault at the moment of contact is named if the ball is right at the hand
    // there, so the moment is sure, or if it holds all round that moment.
    let sure = b.ball(at).zip(b.j[c][WRISTS[hand]]).is_some_and(|(ball, w)| dist(ball, w) < TOUCHING * b.torso);
    let swing = || b.between(at - SWING_MS.0, at + SWING_MS.1);
    const UNSURE: &str = "The arm was moving too fast, and the ball not near enough to the hand, to say how it was at contact";

    let now = b.elbow(c, hand);
    let longest = swing().filter_map(|i| b.elbow(i, hand)).max_by(f32::total_cmp);
    out.push(match (now, longest) {
        (_, None) => arm.unseen(NOT_SEEN),
        (Some(a), _) if a >= 125.0 => arm.good(format!("Arm long{}", degrees(side_on, a))),
        (now, Some(most)) if most < 125.0 || (sure && now.is_some()) => arm.fix(
            format!("Elbow bent at contact{}", degrees(side_on, now.unwrap_or(most))),
            "Reach up and meet the ball with a long arm, a little in front of your hitting shoulder.",
            b.raise(c, hand, up),
        ),
        _ => arm.unseen(UNSURE),
    });
    let over = |i: usize| Some((b.j[i][HEAD]?[1] - b.j[i][WRISTS[hand]]?[1]) / b.torso);
    let now = over(c);
    let highest = swing().filter_map(over).max_by(f32::total_cmp);
    out.push(match (now, highest) {
        (_, None) => height.unseen(NOT_SEEN),
        (Some(h), _) if h >= -0.1 => height.good("Hand above your head".into()),
        (now, Some(most)) if most < -0.1 || (sure && now.is_some()) => height.fix(
            "Contact below the top of your head".into(),
            "Contact the ball at full reach, not beside your head.",
            b.raise(c, hand, up),
        ),
        _ => height.unseen(UNSURE),
    });
}

/// The moments and checks for one touch. Serves and blocks are shown frame by
/// frame but not judged.
pub fn analyse(action: Action, motion: &Motion) -> Analysis {
    let b = Body::new(motion);
    let nothing = |note: &str| Analysis {
        contact_ms: motion.t_ms,
        moments: Vec::new(),
        checks: Vec::new(),
        note: note.into(),
        side_on: false,
    };
    let Some((c, ball_seen)) = b.contact(action) else {
        return nothing("No pose was found around this touch.");
    };
    if b.torso < TOO_SMALL {
        return nothing("The player is too small or hidden to measure.");
    }
    let at = b.t(c);
    if (at - motion.t_ms).abs() > 2 * CONTACT_MS {
        return nothing("The player wasn't followed at the moment of this touch.");
    }
    let side_on = b.shoulders(at).is_some_and(|w| w < SIDE_ON);
    let mut moments = vec![Moment { name: "Contact".into(), t_ms: at }];
    let mut checks = Vec::new();
    let mut note = String::new();
    let jumped = (action == Action::Attack).then(|| jump(&b, c)).flatten();
    let judged = matches!(action, Action::Reception | Action::Dig | Action::Set | Action::Attack);
    match action {
        _ if judged && b.lean(c).is_some_and(|a| a.abs() > DIVING) => {
            note = "Played while diving or falling, so technique isn't judged.".into();
        }
        Action::Reception | Action::Dig => {
            if b.hand_up(c) {
                note = "Taken with a hand up, overhead or one-armed, so the forearm-pass checks don't apply.".into();
            } else if b.hands_apart(c) {
                note = "The hands weren't together, so the forearm-pass checks don't apply.".into();
            } else {
                pass(&b, c, side_on, action == Action::Reception, &mut checks);
            }
        }
        Action::Set => {
            if b.hands_apart(c) {
                note = "Played with one hand, so the setting checks don't apply.".into();
            } else if b.platform(c) {
                note = "Set with the forearms, so it is checked as a pass.".into();
                pass(&b, c, side_on, false, &mut checks);
            } else {
                set(&b, c, side_on, &mut checks);
            }
        }
        Action::Attack => {
            // A ball met below the neck wasn't spiked: it was held, or sent over.
            let low = ball_seen && b.ball(at).zip(b.neck(c)).is_some_and(|(ball, neck)| ball[1] > neck[1]);
            if b.two_hands_up(c) {
                note = "Sent over with both hands, so the spike checks don't apply.".into();
            } else if jumped.is_none() && b.platform(c) {
                note = "Sent over with the forearms, so the spike checks don't apply.".into();
            } else if low {
                note = "The ball was met below the shoulders, so the spike checks don't apply.".into();
            } else if jumped.is_none() && !b.hand_up(c) {
                note = "No arm was raised to hit, so the spike checks don't apply.".into();
            } else {
                attack(&b, c, side_on, jumped.as_ref(), &mut checks);
            }
        }
        _ => note = "Serves and blocks are shown frame by frame but not judged yet.".into(),
    }
    if let Some(j) = &jumped {
        for (name, i) in [("Plant", Some(j.plant)), ("Take-off", Some(j.takeoff)), ("Top of jump", Some(j.peak)), ("Landing", j.landing)] {
            if let Some(i) = i {
                moments.push(Moment { name: name.into(), t_ms: b.t(i) });
            }
        }
    } else if matches!(action, Action::Reception | Action::Dig | Action::Set) {
        if let Some((i, _)) = b.deepest(at - 600, at) {
            moments.push(Moment { name: "Lowest".into(), t_ms: b.t(i) });
        }
    }
    moments.sort_by_key(|m| m.t_ms);

    // What depends on the body's shape at contact needs the contact to be certain.
    if !ball_seen {
        for check in &mut checks {
            if AT_CONTACT.contains(&check.key.as_str()) {
                check.verdict = Verdict::Unseen;
                check.found = "The ball wasn't seen at the hands, so the moment of contact isn't certain".into();
                check.advice.clear();
                check.ghost.clear();
            }
        }
    }

    let crowded = b
        .between(at - 100, at + 100)
        .map(|i| motion.frames[i].crowded)
        .fold(0.0f32, f32::max);
    if crowded > CROWDED {
        for check in &mut checks {
            check.verdict = Verdict::Unseen;
            check.found = "Another player covers this one here".into();
            check.advice.clear();
            check.ghost.clear();
        }
        note = "Another player is in front of or behind this one, so the joints may be theirs.".into();
    }
    Analysis {
        contact_ms: at,
        moments,
        checks,
        note,
        side_on,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player seen side on, facing right, standing with straight arms held
    /// forward; a torso is 0.1 of the picture's width.
    fn standing() -> Vec<[f32; 3]> {
        let mut j = vec![[0.0, 0.0, 0.0]; JOINTS];
        let mut put = |k: usize, x: f32, y: f32| j[k] = [x, y, 0.9];
        put(NOSE, 0.52, 0.37);
        put(HEAD, 0.5, 0.35);
        put(NECK, 0.5, 0.4);
        put(HIP, 0.5, 0.5);
        for s in 0..2 {
            let dx = if s == 0 { 0.005 } else { -0.005 };
            put(SHOULDERS[s], 0.5 + dx, 0.405);
            put(ELBOWS[s], 0.545 + dx, 0.45);
            put(WRISTS[s], 0.59 + dx, 0.495);
            put(HIPS[s], 0.5 + dx, 0.5);
            put(KNEES[s], 0.5 + dx, 0.575);
            put(ANKLES[s], 0.5 + dx, 0.65);
            put(TOES[s], 0.53 + dx, 0.66);
            put(HEELS[s], 0.49 + dx, 0.66);
        }
        j
    }

    /// The same player in a low stance, leaning forward.
    fn ready() -> Vec<[f32; 3]> {
        let mut j = standing();
        for k in [NOSE, HEAD, NECK, HIP, 5, 6, 7, 8, 9, 10, 11, 12] {
            j[k][1] += 0.025;
        }
        for k in [NOSE, HEAD, NECK, 5, 6, 7, 8, 9, 10] {
            j[k][0] += 0.035;
        }
        for s in 0..2 {
            let dx = if s == 0 { 0.005 } else { -0.005 };
            j[KNEES[s]] = [0.545 + dx, 0.575, 0.9];
        }
        j
    }

    /// A second of `pose`, the ball on the forearms halfway through.
    fn still(pose: Vec<[f32; 3]>) -> Motion {
        let frames = (0..60)
            .map(|i| Frame { t_ms: i * 1000 / 60, joints: pose.clone(), crowded: 0.0, floor: None })
            .collect();
        let (w, e) = (pose[WRISTS[0]], pose[ELBOWS[0]]);
        Motion {
            t_ms: 500,
            person: 1,
            aspect: 1.0,
            tilt: 0.0,
            frames,
            ball: vec![(500, (w[0] + e[0]) / 2.0, (w[1] + e[1]) / 2.0)],
        }
    }

    fn verdict(a: &Analysis, key: &str) -> Verdict {
        a.checks.iter().find(|c| c.key == key).unwrap_or_else(|| panic!("no {key}")).verdict
    }

    #[test]
    fn a_low_straight_armed_pass_is_good() {
        let a = analyse(Action::Reception, &still(ready()));
        assert!(a.side_on);
        assert!(a.checks.iter().all(|c| c.verdict == Verdict::Good), "{:#?}", a.checks);
        assert_eq!(a.contact_ms, 500);
    }

    #[test]
    fn standing_tall_with_a_bent_arm_is_to_be_fixed() {
        let mut pose = standing();
        // Both forearms folded up, hands together.
        pose[WRISTS[0]] = [0.565, 0.41, 0.9];
        pose[WRISTS[1]] = [0.555, 0.41, 0.9];
        let a = analyse(Action::Reception, &still(pose));
        assert_eq!(verdict(&a, "pass_arms"), Verdict::Fix);
        assert_eq!(verdict(&a, "pass_knees"), Verdict::Fix);
        assert_eq!(verdict(&a, "pass_lean"), Verdict::Fix);
        // The ghost arm runs straight on from the elbow.
        let arms = a.checks.iter().find(|c| c.key == "pass_arms").unwrap();
        let at = |k: usize| arms.ghost.iter().find(|g| usize::from(g.joint) == k).map(|g| [g.x, g.y]).unwrap();
        let straight = angle(at(SHOULDERS[1]), at(ELBOWS[1]), at(WRISTS[1]));
        assert!(straight > 179.0, "{straight}");
        // The ghost stance has its knees bent and its feet where they were.
        let knees = a.checks.iter().find(|c| c.key == "pass_knees").unwrap();
        let at = |k: usize| knees.ghost.iter().find(|g| usize::from(g.joint) == k).map(|g| [g.x, g.y]).unwrap();
        let bent = angle(at(HIPS[0]), at(KNEES[0]), at(ANKLES[0]));
        assert!((bent - 130.0).abs() < 1.0, "{bent}");
        assert!(at(KNEES[0])[0] > 0.5, "knees go forward");
        assert!((at(ANKLES[0])[1] - 0.65).abs() < 1e-4);
    }

    #[test]
    fn straight_legs_seen_from_the_front_are_not_judged() {
        let mut pose = standing();
        pose[SHOULDERS[0]][0] = 0.54;
        pose[SHOULDERS[1]][0] = 0.46;
        let a = analyse(Action::Reception, &still(pose));
        assert!(!a.side_on);
        assert_eq!(verdict(&a, "pass_knees"), Verdict::Unseen);
        assert_eq!(verdict(&a, "pass_lean"), Verdict::Unseen);
    }

    #[test]
    fn nothing_is_judged_while_another_player_is_in_the_way() {
        let mut m = still(standing());
        for f in &mut m.frames {
            f.crowded = 0.6;
        }
        let a = analyse(Action::Reception, &m);
        assert!(a.checks.iter().all(|c| c.verdict == Verdict::Unseen && c.ghost.is_empty()));
        assert!(!a.note.is_empty());
    }

    /// A run-up of two metres, a dip, then a jump whose top is at `peak_ms`,
    /// the ball met at `hit_ms` above the head.
    fn spike(peak_ms: i64, hit_ms: i64) -> Motion {
        let frames = (0..150)
            .map(|i| {
                let t = i * 1000 / 60;
                let mut j = standing();
                // Height above standing: a dip before the jump, then a parabola.
                let off = peak_ms - 300;
                let up = if t < off - 200 {
                    0.0
                } else if t < off {
                    let p = (t - (off - 200)) as f32 / 200.0;
                    -0.05 * (p * std::f32::consts::PI).sin()
                } else {
                    let p = (t - peak_ms) as f32 / 300.0;
                    (0.12 * (1.0 - p * p)).max(0.0)
                };
                for k in 0..JOINTS {
                    j[k][1] -= up;
                }
                if up < 0.0 {
                    // Only the body dips; the feet stay down.
                    for k in ANKLES.iter().chain(&TOES).chain(&HEELS) {
                        j[*k][1] += up;
                    }
                    for k in KNEES {
                        j[k][0] += -up;
                    }
                }
                // Both arms up from take-off, the free one pulled down to hit.
                if t >= off {
                    for s in 0..2 {
                        let dx = if s == 0 { 0.005 } else { -0.005 };
                        j[ELBOWS[s]] = [0.52 + dx, 0.34 - up, 0.9];
                        j[WRISTS[s]] = [0.535 + dx, 0.27 - up, 0.9];
                    }
                }
                if t >= hit_ms - 100 {
                    j[ELBOWS[1]] = [0.52, 0.45 - up, 0.9];
                    j[WRISTS[1]] = [0.55, 0.47 - up, 0.9];
                }
                let run = ((t - (off - 1400)) as f32 / 1200.0).clamp(0.0, 1.0);
                Frame { t_ms: t, joints: j, crowded: 0.0, floor: Some([4.0, 2.0 + 2.0 * run]) }
            })
            .collect::<Vec<Frame>>();
        let w = frames.iter().find(|f| f.t_ms >= hit_ms).unwrap().joints[WRISTS[0]];
        Motion {
            t_ms: hit_ms,
            person: 1,
            aspect: 1.0,
            tilt: 0.0,
            frames,
            ball: vec![(hit_ms, w[0], w[1] - 0.01)],
        }
    }

    #[test]
    fn a_spike_at_the_top_of_a_run_up_is_good() {
        let a = analyse(Action::Attack, &spike(1800, 1860));
        for key in ["attack_approach", "attack_timing", "attack_arm", "attack_height", "attack_free_arm"] {
            assert_eq!(verdict(&a, key), Verdict::Good, "{key}: {:#?}", a.checks);
        }
        let names: Vec<&str> = a.moments.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Plant", "Take-off", "Top of jump", "Contact", "Landing"]);
    }

    #[test]
    fn a_bent_arm_is_named_only_when_contact_is_sure_or_it_stayed_bent() {
        let mut m = spike(1800, 1860);
        let folded = |f: &mut Frame| {
            let shoulder = f.joints[SHOULDERS[0]][1];
            f.joints[WRISTS[0]] = [0.53, shoulder - 0.01, 0.9];
        };
        // Folded wherever contact could be taken to be, long just after.
        m.frames.iter_mut().filter(|f| (1800..=1910).contains(&f.t_ms)).for_each(folded);
        let w = m.frames.iter().find(|f| f.t_ms >= 1860).unwrap().joints[WRISTS[0]];
        m.ball = vec![(1860, w[0], w[1] - 0.01)];
        assert_eq!(verdict(&analyse(Action::Attack, &m), "attack_arm"), Verdict::Fix);
        // The ball not yet at the hand: the arm may have opened in time.
        m.ball[0].2 = w[1] - 0.08;
        assert_eq!(verdict(&analyse(Action::Attack, &m), "attack_arm"), Verdict::Unseen);
        // Folded right through the hit.
        m.frames.iter_mut().filter(|f| (1800..=2100).contains(&f.t_ms)).for_each(folded);
        assert_eq!(verdict(&analyse(Action::Attack, &m), "attack_arm"), Verdict::Fix);
    }

    #[test]
    fn a_late_spike_is_seen_to_be_on_the_way_down() {
        let a = analyse(Action::Attack, &spike(1700, 1920));
        assert_eq!(verdict(&a, "attack_timing"), Verdict::Fix);
    }

    #[test]
    fn a_jump_towards_the_camera_is_still_a_jump() {
        let mut m = spike(1800, 1860);
        // The floor slides down the picture as they come closer, as much in the
        // time of the jump as the jump lifts them.
        for f in &mut m.frames {
            let near = ((f.t_ms - 1200) as f32 / 1200.0).clamp(0.0, 1.0) * 0.12;
            f.joints.iter_mut().for_each(|j| j[1] += near);
        }
        let near = (1860 - 1200) as f32 / 1200.0 * 0.12;
        m.ball[0].2 += near;
        let a = analyse(Action::Attack, &m);
        assert_eq!(verdict(&a, "attack_height"), Verdict::Good);
        assert!(a.moments.iter().any(|x| x.name == "Top of jump"), "{:#?}", a);
    }

    #[test]
    fn a_bump_set_is_checked_as_a_pass_and_an_overhead_take_is_not() {
        let a = analyse(Action::Set, &still(ready()));
        assert!(a.checks.iter().any(|c| c.key == "pass_arms") && !a.note.is_empty());
        let mut up = ready();
        for s in 0..2 {
            up[WRISTS[s]] = [0.56, 0.33, 0.9];
        }
        let a = analyse(Action::Reception, &still(up));
        assert!(a.checks.is_empty() && !a.note.is_empty());
    }

    #[test]
    fn a_ball_sent_over_with_both_hands_is_not_judged_as_a_spike() {
        let mut pose = standing();
        for s in 0..2 {
            let dx = if s == 0 { 0.005 } else { -0.005 };
            pose[ELBOWS[s]] = [0.53 + dx, 0.36, 0.9];
            pose[WRISTS[s]] = [0.54 + dx, 0.31, 0.9];
        }
        let a = analyse(Action::Attack, &still(pose));
        assert!(a.checks.is_empty() && a.note.contains("both hands"), "{a:#?}");
    }

    #[test]
    fn a_ball_held_low_is_not_judged_as_a_spike() {
        // Holding it at the waist, elbows bent.
        let mut pose = standing();
        pose[WRISTS[0]] = [0.55, 0.45, 0.9];
        pose[WRISTS[1]] = [0.54, 0.45, 0.9];
        let mut m = still(pose);
        m.ball = vec![(500, 0.56, 0.45)];
        let a = analyse(Action::Attack, &m);
        assert!(a.checks.is_empty() && a.note.contains("shoulders"), "{a:#?}");
        // And unseen, with no arm up and no jump.
        m.ball.clear();
        let a = analyse(Action::Attack, &m);
        assert!(a.checks.is_empty() && !a.note.is_empty(), "{a:#?}");
    }

    #[test]
    fn a_dive_is_not_judged() {
        let mut pose = ready();
        // The upper body laid out ahead of the hips.
        pose[NECK] = [0.6, 0.51, 0.9];
        let a = analyse(Action::Dig, &still(pose));
        assert!(a.checks.is_empty() && a.note.contains("diving"), "{a:#?}");
    }

    #[test]
    fn posture_is_measured_from_true_upright() {
        // Upright in the picture, but the camera shows true upright leaning back.
        let mut m = still(standing());
        m.tilt = -0.3;
        assert_eq!(verdict(&analyse(Action::Reception, &m), "pass_lean"), Verdict::Good);
        m.tilt = 0.3;
        assert_eq!(verdict(&analyse(Action::Reception, &m), "pass_lean"), Verdict::Fix);
    }

    #[test]
    fn a_joint_that_jumps_for_one_picture_is_thrown_away_at_30_pictures_a_second() {
        let mut m = still(ready());
        for (i, f) in m.frames.iter_mut().enumerate() {
            f.t_ms = i as i64 * 33;
        }
        m.frames[15].joints[ELBOWS[0]] = [0.9, 0.1, 0.9];
        assert_eq!(steadied(&m)[15].joints[ELBOWS[0]], ready()[ELBOWS[0]]);
        // Pictures far apart say nothing about each other.
        for (i, f) in m.frames.iter_mut().enumerate() {
            f.t_ms = i as i64 * 200;
        }
        assert_eq!(steadied(&m)[15].joints[ELBOWS[0]], [0.9, 0.1, 0.9]);
    }

    #[test]
    fn contact_stays_at_the_moment_of_the_touch_when_the_ball_is_elsewhere() {
        let mut m = still(ready());
        // Seen only well after, far from the arms.
        m.ball = vec![(640, 0.9, 0.1)];
        let a = analyse(Action::Reception, &m);
        assert_eq!(a.contact_ms, 500);
        assert_eq!(verdict(&a, "pass_arms"), Verdict::Unseen);
        assert_eq!(verdict(&a, "pass_knees"), Verdict::Good);
    }
}
