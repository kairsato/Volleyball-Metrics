//! One set looked at closely, for Predictive insights. The setter's body is read
//! at every picture from the pass to after the set, and the hitter's from the
//! set to their landing (`bodies::build_close`); the ball's flight comes from
//! the rally (`ball::track`). Both are held against a better set, end to end
//! (`plan`): the setter off as the pass is read and stopped under the ball in
//! time (`better`), the ball sent where the hitter, from where they were, can
//! attack it with room for an approach and the time to make it (`aim`,
//! `hitter`).
//!
//! What one camera shows well is judged: heights, timing, where the body and
//! ball went. Angles of the body, which one camera shows less surely, are
//! judged only by how much they change, steadied over a tenth of a second and
//! with room to spare.

mod aim;
mod athlete;
mod better;
mod cast;
mod court;
mod hitter;
mod layout;
mod own;
mod passer;
mod plan;
mod play;
mod rig;
mod timing;

use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use ts_rs::TS;
use vball_events::touch::{Action, Touch};
use vball_stats::technique::{Check, Moment, Verdict};
use vball_store::Library;

pub use aim::Aim;
pub use athlete::Trait;
pub use cast::OnCourt;
pub use court::{Placed, Zones};
pub use layout::{Habit, Layout, Layouts, Stander, Tally, layouts};
pub use timing::{Timing, Trace};
pub use play::{Attack, Play, PlayRef, Receive, Stat, Struck, play, plays};
use aim::{Came, Half, Target, classify, flight, target};

use super::bodies::{Bodies, Body, Close, PoseFrame};
use super::flight::{DRAG, G};
use super::{POSE3D_MODEL, ball, hall};
use crate::technique::{Boxes, Touched};
use plan::Reach;
use vball_geometry::Camera;

type V3 = [f64; 3];
const UP: V3 = [0.0, 0.0, 1.0];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    scale(a, 1.0 / length(a).max(1e-9))
}
fn lerp(a: V3, b: V3, f: f64) -> V3 {
    add(a, scale(sub(b, a), f))
}
fn flat(a: V3) -> V3 {
    [a[0], a[1], 0.0]
}
/// The angle between two directions along the floor, in degrees.
fn turned(a: V3, b: V3) -> f64 {
    dot(unit(flat(a)), unit(flat(b))).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The kept points, by name (see `bodies::KEPT`).
const NOSE: usize = 0;
const EYES: [usize; 2] = [1, 2];
const SHOULDERS: [usize; 2] = [5, 6];
const WRISTS: [usize; 2] = [9, 10];
const HIPS: [usize; 2] = [11, 12];
const KNUCKLES: [usize; 2] = [21, 22];
/// The feet's points, and how high each is off the floor when standing.
const FEET: [(usize, f64); 6] = [
    (15, 0.08),
    (16, 0.08),
    (17, 0.02),
    (18, 0.02),
    (19, 0.03),
    (20, 0.03),
];

/// How long after the set the next touch may come and still be the hitter's.
const NEXT_MS: i64 = 3000;
/// How long the ball takes to leave the hands, a set's contact (Ridgway & Wilkerson).
const RELEASE_MS: i64 = 70;

/// One step of the better set, end to end, in words.
#[derive(Serialize, TS, Clone, Debug)]
pub struct PlanStep {
    #[ts(type = "number")]
    pub t_ms: i64,
    pub title: String,
    pub text: String,
}

/// The better set, end to end: where the setter was as the ball was passed,
/// where they could have been waiting for it and when, and the hitter's way to
/// the ball.
#[derive(Serialize, TS, Clone, Debug)]
pub struct SetPlan {
    /// The pass, if there was one.
    #[ts(type = "number | null")]
    pub pass_ms: Option<i64>,
    /// Where the setter was as it was passed, on the floor.
    pub start: [f32; 3],
    /// When the better setter sets off, is stopped there, and meets the ball.
    #[ts(type = "number")]
    pub leave_ms: i64,
    #[ts(type = "number")]
    pub arrive_ms: i64,
    #[ts(type = "number")]
    pub contact_ms: i64,
    /// Where they stand, and where they meet the ball.
    pub spot: [f32; 3],
    pub contact: [f32; 3],
    /// "best" (still there in time), "just" (there as it comes), "lower" (there
    /// only once it has come lower) or "late": how the ball can be met.
    pub reach: String,
    /// How high the better set peaks, and how long it is in the air.
    pub apex: f32,
    pub flight_s: f32,
    pub steps: Vec<PlanStep>,
}

/// The hitter a set was for: their body as read, and as a better set has them.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Hitter {
    /// Who, or 0 when no hitter was seen and one is stood where they usually are.
    pub person: u16,
    pub body: Option<Body>,
    pub better: Body,
    /// The better one is their own attack put right, not a made one; and when
    /// each went.
    pub from_own: bool,
    pub timing: Option<Timing>,
    /// Where they were as the ball was set, where the approach starts, where
    /// they take off, and where they meet the ball.
    pub start: [f32; 3],
    pub from: [f32; 3],
    pub takeoff: [f32; 3],
    pub hit: [f32; 3],
    #[ts(type = "number")]
    pub hit_ms: i64,
    pub right_handed: bool,
    /// The time they needed from the set, and whether the better set gives it.
    pub needed_s: f32,
    pub rushed: bool,
    /// What the better attack is fitted to, of theirs.
    pub fit: Vec<Trait>,
}

/// A number worked out about the set.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Measure {
    pub key: String,
    pub name: String,
    pub value: f32,
    pub unit: String,
    /// What it is compared with, in words.
    pub ideal: String,
}

/// One set, studied.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Study {
    /// When the ball was set, and by whom.
    #[ts(type = "number")]
    pub t_ms: i64,
    pub person: u16,
    /// What there is to show, from and to.
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    /// Which half of the court the setter's team had: -1 where y < 9, else 1.
    pub side: i8,
    pub net_m: f32,
    /// The setter's body through the set, read at every picture.
    pub setter: Body,
    /// A better set, fitted to the setter, from the pass; and what of theirs
    /// it is fitted to.
    pub better: Body,
    pub fit: Vec<Trait>,
    /// The better set end to end, and its hitter.
    pub scene: SetPlan,
    pub hitter: Option<Hitter>,
    /// Where the ball was, 50 times a second.
    #[ts(type = "[number, [number, number, number]][]")]
    pub ball: Vec<(i64, [f32; 3])>,
    /// A better set's flight, 50 times a second.
    #[ts(type = "[number, [number, number, number]][]")]
    pub ideal: Vec<(i64, [f32; 3])>,
    /// The hitter the set is judged as for, and the one it went nearest.
    pub aim: Aim,
    pub auto: Aim,
    /// The better set goes behind the setter.
    pub back: bool,
    /// Where the better set meets the hitter.
    pub target: [f32; 3],
    /// Where the set got to: the hitter's touch, or where it came down to
    /// their height.
    pub arrival: Option<[f32; 3]>,
    #[ts(type = "number | null")]
    pub arrival_ms: Option<i64>,
    /// The touch before, and the one after.
    pub previous: Option<Touched>,
    pub next: Option<Touched>,
    pub measures: Vec<Measure>,
    pub checks: Vec<Check>,
    pub moments: Vec<Moment>,
    /// What couldn't be told, if anything.
    pub note: String,
}

/// Why Predictive insights can't be made for a set, if it can't.
pub fn problem(models: &Path) -> Option<String> {
    let manifest = match vball_vision::manifest::Manifest::read(models) {
        Ok(m) => m,
        Err(e) => return Some(format!("{e:#}")),
    };
    let file = manifest.get(POSE3D_MODEL).map(|m| m.file.clone());
    if file.as_ref().is_ok_and(|f| models.join(f).is_file()) {
        None
    } else {
        let file = file.unwrap_or_else(|_| POSE3D_MODEL.to_string());
        Some(format!(
            "The 3D pose model is missing: put {file} in the models folder"
        ))
    }
}

/// The kept points of one reading, in court metres.
fn points(f: &PoseFrame) -> Option<[V3; 27]> {
    if f.joints.len() < 27 * 3 {
        return None;
    }
    let joint =
        |i: usize| -> V3 { std::array::from_fn(|c| f64::from(f.joints[i * 3 + c]) / 1000.0) };
    let lowest = FEET
        .iter()
        .map(|&(i, h)| joint(i)[2] - h)
        .fold(f64::INFINITY, f64::min);
    let hips = [
        f64::from(f.at[0]),
        f64::from(f.at[1]),
        f64::from(f.lift) - lowest,
    ];
    Some(std::array::from_fn(|i| add(hips, joint(i))))
}

/// A body's points at `t`, between the readings either side.
fn body_at(body: &Body, t: i64) -> Option<[V3; 27]> {
    let frames = &body.frames;
    let after = frames.partition_point(|f| f.t_ms <= t);
    let before = after
        .checked_sub(1)
        .map(|i| &frames[i])
        .filter(|f| t - f.t_ms <= 120);
    let next = frames.get(after).filter(|f| f.t_ms - t <= 120);
    match (before, next) {
        (Some(a), Some(b)) => {
            let k = (t - a.t_ms) as f64 / (b.t_ms - a.t_ms).max(1) as f64;
            let (p, q) = (points(a)?, points(b)?);
            Some(std::array::from_fn(|i| lerp(p[i], q[i], k)))
        }
        (Some(a), None) | (None, Some(a)) => points(a),
        (None, None) => None,
    }
}

fn mid(p: &[V3; 27], pair: [usize; 2]) -> V3 {
    lerp(p[pair[0]], p[pair[1]], 0.5)
}

/// Which way the chest faces, along the floor.
fn chest(p: &[V3; 27]) -> V3 {
    let left = add(sub(p[5], p[6]), sub(p[11], p[12]));
    unit(flat(cross(left, UP)))
}

/// The ball's place at `t`, between its places either side.
fn ball_at(path: &[(i64, [f32; 3])], t: i64) -> Option<V3> {
    let after = path.partition_point(|b| b.0 <= t);
    let a = path.get(after.checked_sub(1)?)?;
    let at = |b: &(i64, [f32; 3])| b.1.map(f64::from);
    Some(match path.get(after) {
        Some(b) => lerp(at(a), at(b), (t - a.0) as f64 / (b.0 - a.0).max(1) as f64),
        None if t - a.0 <= 40 => at(a),
        None => return None,
    })
}

/// A flight from `from` at `v` for `lasts` seconds, 50 times a second from `t`.
fn flown(t: i64, from: V3, v: V3, lasts: f64) -> Vec<(i64, [f32; 3])> {
    let mut times: Vec<f64> = (0..).map(|i| f64::from(i) * 0.02).take_while(|&s| s < lasts).collect();
    times.push(lasts);
    vball_events::flight::path(from, v, DRAG, [0.0; 3], &times)
        .into_iter()
        .zip(&times)
        .map(|(p, s)| (t + (s * 1000.0).round() as i64, p.map(|v| v as f32)))
        .collect()
}

fn metres(v: f64) -> String {
    format!("{v:.2} m")
}

fn centimetres(v: f64) -> String {
    format!("{:.0} cm", v * 100.0)
}

fn seconds(v: f64) -> String {
    format!("{v:.2} s")
}

fn check(key: &str, title: &str, verdict: Verdict, found: String, target: &str, at_ms: i64) -> Check {
    Check {
        key: key.into(),
        title: title.into(),
        verdict,
        found,
        target: target.into(),
        advice: String::new(),
        drill: String::new(),
        at_ms,
        miss: None,
        ghost: Vec::new(),
    }
}

fn to_fix(mut c: Check, advice: &str, drill: &str) -> Check {
    if c.verdict == Verdict::Fix {
        c.advice = advice.into();
        c.drill = drill.into();
    }
    c
}

/// `c`, `past` its limit by this much, where `whole` past it is as far as
/// matters. It says which to work on first, and which only just missed.
fn missed(mut c: Check, past: f64, whole: f64) -> Check {
    if c.verdict == Verdict::Fix {
        c.miss = Some((past / whole).clamp(0.0, 1.0) as f32);
    }
    c
}

/// How far `v` is outside `range`; nothing inside it.
fn outside(v: f64, range: (f64, f64)) -> f64 {
    (range.0 - v).max(v - range.1).max(0.0)
}

fn unseen(key: &str, title: &str, why: &str, target: &str, at_ms: i64) -> Check {
    check(key, title, Verdict::Unseen, why.into(), target, at_ms)
}

/// Where a player stood at `t`, from their box: under the middle of its foot.
fn stood_at(boxes: &Boxes, camera: &Camera, person: u16, t: i64) -> Option<V3> {
    let b = boxes.at(person, t)?;
    let pixel = [f64::from(b[0] + b[2]) / 2.0 * camera.width, f64::from(b[3]) * camera.height];
    camera.floor_point(pixel).map(|p| [p[0], p[1], 0.0])
}

/// Which way `d` goes, for a player of `half` facing the net.
fn direction(half: Half, d: V3) -> String {
    let net = -d[1] * half.side;
    let left = dot(d, half.left());
    let mut parts = Vec::new();
    if net.abs() >= 0.3 {
        parts.push(if net > 0.0 { "towards the net" } else { "back off the net" });
    }
    if left.abs() >= 0.3 {
        parts.push(if left > 0.0 { "to the left" } else { "to the right" });
    }
    if parts.is_empty() {
        "about where you were".into()
    } else {
        parts.join(" and ")
    }
}

/// How far to turn, along the floor, to face `to` from `from`: degrees, to the
/// left when more than nought.
fn turn_to(from: V3, to: V3) -> f64 {
    let (a, b) = (unit(flat(from)), unit(flat(to)));
    (a[0] * b[1] - a[1] * b[0]).atan2(dot(a, b)).to_degrees()
}

/// The pass before the set, if it came soon enough to be the one set.
fn pass_before(rally: &vball_events::game::Rally, index: usize) -> Option<&Touch> {
    let t = rally.touches[index].t_ms;
    index.checked_sub(1).map(|i| &rally.touches[i]).filter(|p| t - p.t_ms <= NEXT_MS)
}

/// The hitter's touch after the set, if it is theirs.
fn attack_after(rally: &vball_events::game::Rally, index: usize) -> Option<&Touch> {
    let set = &rally.touches[index];
    rally
        .touches
        .get(index + 1)
        .filter(|n| n.t_ms - set.t_ms <= NEXT_MS && n.action == Action::Attack && n.person != 0 && n.person != set.person)
}

/// Where the setter is read from: from the pass, or a second and a half
/// before, to after the set.
fn setter_window(t: i64, pass: Option<i64>) -> (i64, i64) {
    let from = pass.map_or(t - 1500, |p| (p - 400).min(t - 1500)).max(t - 3500);
    (from, t + 1200)
}

/// Whether two touches were made on opposite sides of the net.
fn across_net(a: &Touch, b: &Touch) -> bool {
    match (a.side, b.side) {
        (Some(x), Some(y)) => x != y,
        _ => match (a.from, b.from) {
            (Some(p), Some(q)) => (p[1] < 9.0) != (q[1] < 9.0),
            _ => matches!(a.action, Action::Serve | Action::Attack),
        },
    }
}

/// How long before a receive the ball may have been struck from the other
/// side and still be the one received.
const STRUCK_MS: i64 = 4000;

/// The touch from the other side that the ball received at `index` came from.
fn struck_before(rally: &vball_events::game::Rally, index: usize) -> Option<&Touch> {
    let received = &rally.touches[index];
    index
        .checked_sub(1)
        .map(|i| &rally.touches[i])
        .filter(|s| received.t_ms - s.t_ms <= STRUCK_MS && across_net(s, received))
}

/// The players to read closely for the set made at `t_ms` by `person`, each
/// with what it is told as: the setter from the pass, the hitter from the set
/// to their landing, and the player who received the ball from as it was
/// struck from the other side.
pub fn readings(library: &Library, id: i64, t_ms: i64, person: u16) -> Result<Vec<(&'static str, Close)>> {
    let (rally, index) = find_set(library, id, t_ms, person)?;
    let touch = &rally.touches[index];
    let t = touch.t_ms;
    let pass = pass_before(&rally, index);
    let (from_ms, to_ms) = setter_window(t, pass.map(|p| p.t_ms));
    let mut out = vec![("setter", Close { t_ms, person, from_ms, to_ms })];
    if let Some(n) = attack_after(&rally, index) {
        out.push((
            "hitter",
            Close {
                t_ms: n.t_ms,
                person: n.person,
                from_ms: (t - 400).min(n.t_ms - 1800),
                to_ms: n.t_ms + 1000,
            },
        ));
    }
    if let Some(r) = pass.filter(|p| p.person != 0 && p.person != person) {
        let struck = struck_before(&rally, index - 1).map_or(r.t_ms - 1500, |s| s.t_ms);
        out.push((
            "receiver",
            Close {
                t_ms: r.t_ms,
                person: r.person,
                from_ms: (struck - 400).max(r.t_ms - 3500),
                to_ms: r.t_ms + 900,
            },
        ));
    }
    Ok(out)
}

/// From when to when the rally this set is in went, as its bodies are saved.
pub fn rally_of(library: &Library, id: i64, t_ms: i64, person: u16) -> Result<(i64, i64)> {
    let (rally, _) = find_set(library, id, t_ms, person)?;
    Ok((rally.from_ms, rally.to_ms))
}

/// The rally and the touch that is this set, and its place in the rally.
fn find_set(library: &Library, id: i64, t_ms: i64, person: u16) -> Result<(vball_events::game::Rally, usize)> {
    let rallies = crate::events::saved(library, id)?
        .into_iter()
        .flat_map(|g| g.rallies)
        .filter(|r| !r.void);
    let mut best: Option<(i64, vball_events::game::Rally, usize)> = None;
    for rally in rallies {
        for (i, t) in rally.touches.iter().enumerate() {
            let off = (t.t_ms - t_ms).abs() + if t.person == person { 0 } else { 1000 };
            if off <= 60 && best.as_ref().is_none_or(|b| off < b.0) {
                best = Some((off, rally.clone(), i));
            }
        }
    }
    best.map(|(_, r, i)| (r, i))
        .context("this set is no longer in the match: it may have been edited")
}

fn touched(t: &Touch) -> Touched {
    Touched {
        t_ms: t.t_ms,
        person: t.person,
        action: t.action,
    }
}

/// The set made at `t_ms` by `person`, studied against a set for `aim`, from
/// their body read closely, and the hitter's if they have been.
#[allow(clippy::too_many_arguments)]
pub fn study(
    library: &Library,
    id: i64,
    t_ms: i64,
    person: u16,
    aim: Aim,
    close: &Bodies,
    hitter_close: Option<&Bodies>,
    receiver_close: Option<&Bodies>,
    whole: Option<&Bodies>,
    from_ms: Option<i64>,
) -> Result<Study> {
    let (rally, index) = find_set(library, id, t_ms, person)?;
    let touch = &rally.touches[index];
    let t = touch.t_ms;
    let net = hall::net_height(library, id)?;
    let setter = close
        .people
        .iter()
        .find(|b| b.person == person)
        .or(close.people.first())
        .cloned()
        .context("the setter wasn't found in the pictures")?;
    let previous = pass_before(&rally, index);
    let next = rally
        .touches
        .get(index + 1)
        .filter(|n| n.t_ms - t <= NEXT_MS);

    // Everyone else as the rally's reconstruction has them, if it has been
    // made, so the hitter's hands place the ball where they met it.
    let mut people = vec![setter.clone()];
    for read in [hitter_close, receiver_close].into_iter().flatten() {
        for b in &read.people {
            if people.iter().all(|p| p.person != b.person) {
                people.push(b.clone());
            }
        }
    }
    if let Some(made) = whole {
        let mine: Vec<u16> = people.iter().map(|b| b.person).collect();
        people.extend(made.people.iter().filter(|b| !mine.contains(&b.person)).cloned());
    }
    let pass_ms = previous.map(|p| p.t_ms);
    let from = (setter_window(t, pass_ms).0 + 100).min(from_ms.unwrap_or(i64::MAX));
    // And on to where the attack was next played or came down.
    let after = attack_after(&rally, index).and_then(|a| rally.touches.get(index + 2).filter(|n| n.t_ms - a.t_ms <= 2500));
    let to = (t + 1500).max(next.map_or(t, |n| n.t_ms + 800)).min(t + 4000).max(after.map_or(t, |n| n.t_ms + 100));
    let everyone = Bodies {
        stamp: String::new(),
        from_ms: from,
        to_ms: to,
        people,
    };
    let path = ball::track(library, id, from, to, Some(&everyone))?;

    let at_contact = body_at(&setter, t);
    // Seen clearly enough around `when` to be judged.
    let seen_at = |when: i64| {
        setter
            .frames
            .iter()
            .filter(|f| (f.t_ms - when).abs() <= 100)
            .map(|f| f.sure)
            .fold(0.0f32, f32::max)
            >= 0.3
    };
    let stood = at_contact
        .map(|p| mid(&p, HIPS))
        .or_else(|| touch.from.map(|f| [f64::from(f[0]), f64::from(f[1]), 1.0]))
        .unwrap_or([4.5, 9.0, 1.0]);
    let half = Half::of(stood[1]);
    // Where the ball was played: in the hands, when the setter was seen
    // clearly then, as the ball's track blends the flights either side of a
    // touch and can sit a few tenths of a metre off it; played with one hand,
    // in the higher one. Else where the track has it.
    let held = at_contact.filter(|_| seen_at(t)).map(|p| {
        let (l, r) = (p[KNUCKLES[0]], p[KNUCKLES[1]]);
        let hand = if length(sub(l, r)) < 0.35 {
            lerp(l, r, 0.5)
        } else if l[2] > r[2] {
            l
        } else {
            r
        };
        add(hand, [0.0, 0.0, 0.14])
    });
    // Whether their hands were at the ball, judged in the picture: one camera
    // places the ball surely across the picture but not along its line of
    // sight, where it can be metres out. Hands well apart from the ball there,
    // and neither raised, mean the set was someone else's: from behind an end
    // line, a ball at the net shows over the heads of players nearer the camera.
    let camera = super::camera(library, id)?;
    let tracked = ball_at(&path, t);
    let at_ball = match (held, tracked, at_contact, &camera) {
        (Some(h), Some(b), Some(p), Some(c)) => {
            let seen = |q: V3| c.project(q);
            let torso = match (seen(mid(&p, SHOULDERS)), seen(mid(&p, HIPS))) {
                (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]),
                _ => 0.0,
            };
            let apart = [h, p[WRISTS[0]], p[WRISTS[1]], p[KNUCKLES[0]], p[KNUCKLES[1]]]
                .into_iter()
                .filter_map(|q| Some((seen(q)?, seen(b)?)))
                .map(|(q, b)| (q[0] - b[0]).hypot(q[1] - b[1]))
                .fold(f64::INFINITY, f64::min);
            let raised = WRISTS.iter().any(|&w| p[w][2] > mid(&p, SHOULDERS)[2]);
            torso <= 0.0 || apart <= 0.7 * torso || raised
        }
        _ => true,
    };
    let met = match (held, tracked) {
        (Some(h), _) if at_ball => h,
        (_, Some(b)) => b,
        (Some(h), None) => h,
        (None, None) => add(stood, [0.0, 0.0, 1.3]),
    };

    // The set as it flew: how fast and steep it left, how high it went, and
    // where it got to.
    let launch = match (ball_at(&path, t + 60), ball_at(&path, t + 140)) {
        (Some(a), Some(b)) => Some(add(scale(sub(b, a), 1.0 / 0.08), [0.0, 0.0, G * 0.1])),
        _ => None,
    };
    let later = |p: &&(i64, [f32; 3])| p.0 >= t && p.0 <= t + NEXT_MS;
    let over = next.is_some_and(|n| {
        ball_at(&path, n.t_ms).is_some_and(|b| half.off(b) < -0.2)
    });
    let hitter = next.filter(|n| !over && n.action == Action::Attack);
    let hitting = hitter
        .and_then(|n| ball_at(&path, n.t_ms))
        .map_or(net + 0.45, |b| b[2].clamp(net + 0.05, net + 1.3));
    let top = path
        .iter()
        .filter(later)
        .filter(|p| next.is_none_or(|n| p.0 <= n.t_ms))
        .max_by(|a, b| a.1[2].total_cmp(&b.1[2]))
        .map(|p| (p.0, p.1.map(f64::from)));
    let (arrival_ms, arrival) = match next {
        Some(n) if !over => (Some(n.t_ms), ball_at(&path, n.t_ms)),
        _ => {
            // Where it came down through the hitter's height, or crossed the net.
            let after = top.map_or(t, |p| p.0);
            let down = path.iter().filter(|p| p.0 > after && p.0 <= t + NEXT_MS).find(|p| {
                f64::from(p.1[2]) <= hitting || half.off(p.1.map(f64::from)) < 0.0
            });
            (down.map(|p| p.0), down.map(|p| p.1.map(f64::from)))
        }
    };
    // A hitter placed further off the net than any attack is made from was
    // most likely someone else, nearer the camera: where the set went, and
    // its flight, can't then be told.
    const DEEPEST: f64 = 5.5;
    let doubtful = hitter.is_some_and(|n| {
        arrival.is_some_and(|a| half.off(a) > DEEPEST)
            || n.from.is_some_and(|f| half.off([f64::from(f[0]), f64::from(f[1]), 0.0]) > DEEPEST)
    });
    let arrival = arrival.filter(|_| !doubtful);
    let tempo = arrival_ms.map(|a| (a - t) as f64 / 1000.0);
    let auto = arrival.map_or(Aim::Outside, |a| classify(half, a, tempo));
    let aim = if aim == Aim::Auto { auto } else { aim };

    // What each of them can do, and what the hitter really did: where they came
    // in from, where they left the floor and when.
    let boxes = Boxes::of(library, id)?;
    let athletes = athlete::athletes(library, id, &boxes, camera.as_ref())?;
    let own = athletes.of(person);
    let mover = hitter.filter(|_| !doubtful).map(|n| n.person).filter(|&p| p != 0 && p != person);
    let hit_body = mover.and_then(|p| hitter_close?.people.iter().find(|b| b.person == p).cloned());
    let them = athletes.of(mover.unwrap_or(0));
    let hitter_at = |at: i64| -> Option<V3> {
        let p = mover?;
        hit_body
            .as_ref()
            .and_then(|b| body_at(b, at).map(|q| flat(mid(&q, HIPS))).or_else(|| rig::between(b, at).map(|(a, b, k)| lerp(a.0, b.0, k))))
            .or_else(|| {
                // Before they were read closely, where their box had them, which
                // can be a step out: put right by as much as it was then.
                let roughly = |at: i64| camera.as_ref().and_then(|c| stood_at(&boxes, c, p, at));
                let first = hit_body.as_ref().and_then(|b| b.frames.iter().find(|f| f.sure > 0.0)).filter(|f| f.t_ms > at);
                let off = first.and_then(|f| Some(sub([f64::from(f.at[0]), f64::from(f.at[1]), 0.0], roughly(f.t_ms)?)));
                Some(add(roughly(at)?, off.unwrap_or([0.0; 3])))
            })
    };
    let attacked = hitter.map(|n| n.t_ms);
    let went = hit_body.as_ref().zip(attacked).and_then(|(b, at)| own::times(b, t, at));
    let came_from = hit_body.as_ref().zip(went).and_then(|(b, w)| own::ground(b, w.go));
    let came = match (mover, arrival, attacked) {
        (Some(p), Some(hit), Some(at)) => {
            let read = hit_body.as_ref().zip(went);
            let off = read.and_then(|(b, w)| own::ground(b, w.takeoff)).or_else(|| hitter_at(at - 350));
            came_from.or_else(|| hitter_at(t)).zip(off).map(|(from, takeoff)| Came {
                from,
                takeoff,
                hit,
                peak: top.map(|p| p.1[2]),
                usual: athletes.usual_spot(p, half.across(hit)).map(|u| u.0),
            })
        }
        _ => None,
    }
    // Judged as a set for someone else, it isn't theirs to be fitted to.
    .filter(|_| aim == auto);
    let aimed = |from: V3, high: f64| {
        let goal: Target = target(aim, half, from, net, high);
        came.as_ref().map_or(goal, |c| goal.fitted(half, c))
    };
    let goal = aimed(met, hitting);

    // A better set, end to end. The simplest and surest: facing the hitter,
    // the ball sent forwards. Set behind only to the right front from the net,
    // as is taught, by someone who did; or when there is no time to turn.
    let line = unit(flat(sub(goal.at, met)));
    let square = 60f64.to_radians().cos();
    let turn = at_contact.filter(|_| seen_at(t)).map(|p| dot(chest(&p), line));
    let backwards = turn.is_some_and(|c| c <= -square);
    let ahead = if length(flat(sub(goal.at, met))) < 0.5 { half.left() } else { line };
    let taught = backwards && aim == Aim::Opposite && half.off(met) < 2.5;
    let lift: Vec<(i64, f64)> = setter
        .frames
        .iter()
        .map(|f| (f.t_ms, f64::from(f.lift)))
        .collect();
    let jumped = lift
        .iter()
        .filter(|l| (l.0 - t).abs() <= 200)
        .any(|l| l.1 > 0.12);
    // As tall as they were read to be, for judging what was read of them; the
    // better set is fitted to all that is known of them.
    let height = f64::from(setter.height);

    // Where the setter was as the ball was passed, and the pass as it flew and
    // would have flown on, untouched.
    let pass_at = pass_ms.unwrap_or(from);
    let then = body_at(&setter, pass_at);
    let start = then
        .map(|p| flat(mid(&p, HIPS)))
        .or_else(|| camera.as_ref().and_then(|c| stood_at(&boxes, c, person, pass_at)))
        .unwrap_or(flat(stood));
    let onward = match (ball_at(&path, t - 120), ball_at(&path, t - 40)) {
        (Some(a), Some(b)) => flown(t - 40, b, add(scale(sub(b, a), 1.0 / 0.08), [0.0, 0.0, -G * 0.04]), 1.5),
        _ => Vec::new(),
    };
    let incoming = |when: i64| {
        if when <= t - 40 { ball_at(&path, when) } else { ball_at(&onward, when) }
    };
    let pace = own.setting();
    // Setting off a jump, they meet it that much higher.
    let air = if jumped { lift.iter().min_by_key(|l| (l.0 - t).abs()).map_or(0.0, |l| l.1) } else { 0.0 };
    let near = |s: &plan::Spot| (s.contact_ms - t).abs() <= 120;
    // The spot to set from, facing `facing`, and how high off the floor.
    let find = |facing: V3, back: bool| {
        let best = better::reach(own.height, facing, back);
        let lowest = best[2] - better::give(own.height, back);
        // Overhead down to as low as they can bend under it.
        let from = |air: f64| plan::spot(&incoming, pass_at, t + 900, start, best, best[2] + air, lowest + air, half, &pace);
        let (reached, air) = match previous {
            Some(_) if air > 0.0 => from(air).filter(near).map_or_else(|| (from(0.0), 0.0), |s| (Some(s), air)),
            Some(_) => (from(0.0), 0.0),
            None => (None, air),
        };
        (reached, air, best, lowest)
    };
    let behind = scale(ahead, -1.0);
    let mut back = taught;
    let mut facing = if back { behind } else { ahead };
    let mut found = find(facing, back);
    // Read, then turned round: under this there is no time to face them.
    const TURN_MS: i64 = 1000;
    if backwards && !back && t - pass_at < TURN_MS && found.0.is_some_and(|s| s.reach != Reach::Best) {
        // Over the head was the way.
        (back, facing) = (true, behind);
        found = find(facing, back);
    }
    let (reached, air, best, lowest) = found;
    let reached = reached.map(plan::Spot::eased);
    // They really played it, sooner or higher than anywhere they are worked out
    // to have got to in time: no better place, then, than where they were.
    let hopeless = |s: &plan::Spot| matches!(s.reach, Reach::Late | Reach::Lower);
    let held = reached.filter(hopeless).filter(|_| at_ball && seen_at(t)).map(|s| {
        let ball = met;
        let step = pace.distance((t - s.leave_ms) as f64 / 1000.0).min(play::STEP_M);
        let off = sub(sub(flat(ball), flat(best)), flat(stood));
        let feet = add(flat(stood), scale(off, (step / length(off).max(1e-6)).min(1.0)));
        plan::Spot { arrive_ms: (t - 80).max(s.leave_ms), contact_ms: t, feet, ball, reach: Reach::Held, ..s }
    });
    // Too low for the hands: off the forearms, as anyone would.
    let most = passer::highest(own.height);
    let forearms = held.is_some_and(|s| s.ball[2] - air < 0.5 * (most + lowest));
    // Not there, and not seen to have played it: as far as they could get.
    let reached = held.or(reached.map(|s| {
        let run = sub(s.feet, start);
        let could = pace.distance((s.contact_ms - s.leave_ms) as f64 / 1000.0);
        if s.reach == Reach::Late && length(run) > could {
            let feet = add(start, scale(run, could / length(run)));
            let ball = [feet[0] + best[0], feet[1] + best[1], s.ball[2]];
            plan::Spot { arrive_ms: s.contact_ms.max(s.leave_ms), feet, ball, ..s }
        } else {
            s
        }
    }));
    let held = held.is_some();
    if forearms && back {
        // Towards the hitter as far as there is time to turn.
        back = false;
        facing = at_contact.map_or(ahead, |p| rig::towards(chest(&p), ahead, 0.4));
    }
    let start_facing = then.map_or(facing, |p| chest(&p));
    let spot = reached.unwrap_or(plan::Spot {
        leave_ms: t - 1000,
        arrive_ms: t - 1000,
        contact_ms: t,
        feet: sub(flat(met), flat(best)),
        ball: met,
        reach: Reach::Best,
    });
    let meet_ms = spot.contact_ms;
    let contact = if forearms {
        [spot.ball[0], spot.ball[1], spot.ball[2].clamp(play::LOWEST_PASS, most)]
    } else {
        [spot.ball[0], spot.ball[1], air + if reached.is_some() { (spot.ball[2] - air).clamp(lowest, best[2]) } else { best[2] }]
    };

    // The hitter: where they were as it was set, and what they can do. With
    // none seen, one as is usual here, stood where a hitter for this set
    // usually waits.
    let usual = match aim {
        Aim::Auto | Aim::Outside => half.place(-0.3, 3.5, 0.0),
        Aim::Opposite => half.place(9.3, 3.5, 0.0),
        Aim::Middle => half.place((half.across(contact) - 1.0).clamp(1.5, 7.5), 3.0, 0.0),
        Aim::HighMiddle => half.place(4.5, 3.5, 0.0),
        Aim::Back => half.place(4.5, 7.0, 0.0),
    };
    let h0 = hitter_at(meet_ms).or_else(|| hitter_at(t)).unwrap_or(usual);
    // Met where they can meet it, at the top of a good jump of their own.
    let theirs = them.hitting(aim == Aim::Middle);
    // And a little better than they did this time, not someone else's attack:
    // as fast, as hard into it and as high as is a small step up from it.
    let hand = usize::from(them.right_handed);
    let as_was = hit_body.as_ref().zip(went).filter(|_| came.is_some()).and_then(|(b, w)| timing::trace(b, &w, hand));
    let theirs = as_was.as_ref().map_or(theirs, |w| theirs.stepped_up(w));
    let goal = aimed(contact, (theirs.reach + theirs.jump).clamp(1.9, net + 1.1));
    // From where they really came in, if they were seen to.
    let was = plan::Was {
        at: &hitter_at,
        // Off the net as soon as they have seen the pass go up.
        since_ms: pass_ms.map_or(meet_ms - 800, |p| p + (plan::REACTION_S * 1000.0) as i64).max(meet_ms - 1800),
        went: came.and(came_from).zip(went).map(|(p, w)| (p, w.go as i64)),
    };
    let approach = plan::approach(half, h0, &was, contact, meet_ms, &goal, &theirs);
    let fallback = || flight(contact, goal.at, goal.apex);
    let (launch_v, flight_s) = match &approach {
        Some(a) => (Some(a.launch), a.flight_s),
        None => fallback().map_or((None, 0.0), |(v, l)| (Some(v), l)),
    };
    let solved = launch_v.is_some();
    let ideal = launch_v.map_or_else(Vec::new, |v| flown(meet_ms, contact, v, flight_s));
    let way = launch_v.map_or_else(|| unit(add(flat(sub(goal.at, contact)), [0.0, 0.0, 2.0])), unit);
    let to = to.max(approach.as_ref().map_or(to, |a| a.hit_ms + 900)).min(t + 4500);
    let times: Vec<i64> = (0..).map(|i| from + i * 1000 / 60).take_while(|&x| x <= to).collect();
    let led = if held { own::led(&setter, spot.feet, spot.leave_ms as f64, t as f64) } else { None };
    let path_there = led.as_ref().map(|f| f as &dyn Fn(f64) -> V3);
    let made = better::better(
        &better::Plan {
            height: own.height,
            contact_ms: meet_ms,
            ball: contact,
            facing,
            launch: way,
            back,
            quick: aim == Aim::Middle,
            lift: if air > 0.0 {
                lift.iter().map(|l| (l.0 + meet_ms - t, l.1)).collect()
            } else {
                Vec::new()
            },
            path: path_there,
            run: reached.filter(|_| !held).map(|s| better::Run {
                from: start,
                facing: start_facing,
                leave_ms: s.leave_ms,
                arrive_ms: s.arrive_ms,
                mover: pace,
            }),
        },
        &times,
        person,
    );
    // The better bodies take over from the real ones, from where and how they
    // really were, and move smoothly.
    let mut made = made;
    if forearms {
        let plan = passer::Plan {
            height: own.height,
            from: spot.feet,
            from_facing: facing,
            mover: pace,
            leave_ms: spot.leave_ms,
            arrive_ms: spot.arrive_ms,
            contact_ms: meet_ms,
            ball: contact,
            facing,
            path: path_there,
            target: goal.at,
        };
        let (body, place) = passer::passer(&plan, &times, person);
        made = better::Better { body, place, contact };
    }
    drop(led);
    if held {
        // Their own way there, and only the last of it better.
        // Longer when they have further to turn.
        let round = at_contact.map_or(0.0, |p| turned(chest(&p), facing));
        let last = pass_at.max(t - 500 - (2.0 * round) as i64);
        rig::adopt(&mut made.body, &setter, last, (t - 40 - last).max(200));
    } else if let Some(p) = pass_ms {
        rig::adopt(&mut made.body, &setter, p, 350);
    }
    rig::smooth(&mut made.body, 35.0);
    let ideal_hitter = approach.as_ref().map(|a| {
        // Their own attack, put right; or a made one, if it wasn't read.
        let theirs_better = hit_body.as_ref().zip(went).filter(|_| came.is_some()).and_then(|(b, w)| own::better(b, &w, a, hand, &times));
        let from_own = theirs_better.is_some();
        let body = theirs_better.unwrap_or_else(|| {
            let mut body = hitter::hitter(
            &hitter::Plan {
                height: them.height,
                approach: a,
                right_handed: them.right_handed,
                reach: them.reach,
                best_jump: them.jump,
                set_from: contact,
            },
            &times,
            mover.unwrap_or(0),
        );
            if let Some((b, since)) = hit_body.as_ref().and_then(|b| Some((b, own::takes_over(b, a)?))) {
                rig::adopt(&mut body, b, since as i64, own::TAKE_OVER_MS as i64);
            }
            rig::smooth(&mut body, 25.0);
            body
        });
        let timing = {
            let at = own::Times {
                set: a.set_ms as f64,
                go: a.approach_ms as f64,
                takeoff: a.takeoff_ms as f64,
                hit: a.hit_ms as f64,
                landing: a.takeoff_ms as f64 + 2000.0 * plan::rise(a.jump),
                jump: a.jump,
            };
            timing::trace(&body, &at, hand).map(|better| Timing { real: as_was.clone(), better })
        };
        Hitter {
            person: mover.unwrap_or(0),
            body: hit_body.clone(),
            better: body,
            from_own,
            timing,
            start: a.start.map(|v| v as f32),
            from: a.from.map(|v| v as f32),
            takeoff: a.takeoff.map(|v| v as f32),
            hit: a.hit.map(|v| v as f32),
            hit_ms: a.hit_ms,
            right_handed: them.right_handed,
            needed_s: a.needed_s as f32,
            rushed: a.rushed,
            fit: them.traits(athlete::Role::Hitter),
        }
    });

    // What the body did.
    let mut checks = Vec::new();
    let mut measures = Vec::new();
    let mut moments = Vec::new();
    let measure = |key: &str, name: &str, value: f64, unit: &str, ideal: &str| Measure {
        key: key.into(),
        name: name.into(),
        value: value as f32,
        unit: unit.into(),
        ideal: ideal.into(),
    };
    let seen = at_contact.is_some() && seen_at(t) && at_ball;
    // The better set in numbers, for advice about this set and no other.
    let stood_floor = flat(stood);
    let gap = length(sub(spot.feet, stood_floor));
    let towards_spot = direction(half, sub(spot.feet, stood_floor));
    let spare = (spot.contact_ms - spot.arrive_ms) as f64 / 1000.0;
    let run_d = length(sub(spot.feet, start));
    let run_s = (spot.arrive_ms - spot.leave_ms) as f64 / 1000.0;
    let sooner = (t - spot.contact_ms) as f64 / 1000.0;
    let reachable = reached.is_some_and(|s| s.reach != Reach::Late && !held);
    let series: Vec<(i64, [V3; 27])> = setter
        .frames
        .iter()
        .filter(|f| (t - 1500..=t + 900).contains(&f.t_ms) && f.sure > 0.0)
        .filter_map(|f| Some((f.t_ms, points(f)?)))
        .collect();
    let within = |a: i64, b: i64| series.iter().filter(move |s| s.0 >= t + a && s.0 <= t + b);
    let mut note = Vec::new();
    if !at_ball {
        note.push("This player's hands weren't at the ball as it was played: the set may have been someone else's, so their body isn't judged.");
    } else if !seen {
        note.push("The setter was hard to see as they played the ball, so their body isn't judged.");
    }

    // Hands up early.
    const HANDS: (&str, &str) = ("hands_early", "Hands up early");
    let hands_target = "Hands up in the shape of the ball, above the forehead, 0.2 s or more before the ball arrives";
    if seen && forearms {
        checks.push(unseen(HANDS.0, HANDS.1, "Set off the forearms: the ball was too low for the hands.", hands_target, t));
    } else if seen {
        let up = |p: &[V3; 27]| WRISTS.iter().all(|&w| p[w][2] >= p[NOSE][2] - 0.05);
        let mut since = None;
        for (when, p) in within(-1500, 0).collect::<Vec<_>>().into_iter().rev() {
            if !up(p) {
                break;
            }
            since = Some(*when);
        }
        let lead = since.map(|s| (t - s) as f64 / 1000.0);
        let verdict = if lead.is_some_and(|l| l >= 0.2) { Verdict::Good } else { Verdict::Fix };
        let found = match lead {
            Some(l) if l >= 1.4 => "Hands were up the whole time before the set.".to_string(),
            Some(l) if l >= 0.2 => format!("Hands were up {} before contact.", seconds(l)),
            Some(l) => format!("Hands came up only {} before contact.", seconds(l)),
            None => "Hands weren't above the face as the ball was met.".to_string(),
        };
        if let Some(s) = since {
            moments.push(Moment { name: "Hands up".into(), t_ms: s });
        }
        measures.push(measure("hands_early", "Hands up before contact", lead.unwrap_or(0.0), "s", "0.2 s or more"));
        checks.push(missed(to_fix(
            check(HANDS.0, HANDS.1, verdict, found, hands_target, since.unwrap_or(t)),
            &format!(
                "{}Get the hands up as you stop, shaped to the ball, and wait for it there: late hands mean a rushed, less accurate set.",
                if reachable && spare >= 0.2 {
                    format!("From where you were at the pass, you could have been stopped under this ball {} before it came. ", seconds(spare))
                } else {
                    String::new()
                }
            ),
            "Partner tosses: hands up and held in the ball's shape above the forehead before the toss peaks, then set to a target.",
        ), 0.2 - lead.unwrap_or(0.0), 0.2));
    } else {
        checks.push(unseen(HANDS.0, HANDS.1, "Couldn't be seen.", hands_target, t));
    }

    // Met above the forehead.
    const SPOT: (&str, &str) = ("above_forehead", "Ball met above the forehead");
    let spot_target = "Ball met about a third of a metre from the forehead, above and a little in front of it";
    if let (true, Some(p)) = (seen, at_contact) {
        let eyes = mid(&p, EYES);
        let forehead = add(eyes, [0.0, 0.0, 0.045 * height]);
        let above = met[2] - forehead[2];
        let ahead = dot(flat(sub(met, forehead)), chest(&p));
        // Played on the forearms: both wrists well below the shoulders. Hands
        // still coming up to a ball at the chin are a late hand set, not this.
        let shoulders = mid(&p, SHOULDERS)[2];
        let low = WRISTS.iter().all(|&w| p[w][2] < shoulders - 0.12);
        let stretched = above > 0.42;
        // Off the forearms is right for a ball too low for the hands.
        let bumped = low && forearms;
        let verdict = if bumped || (0.12..=0.42).contains(&above) && !low { Verdict::Good } else { Verdict::Fix };
        let found = if bumped {
            "Set off the forearms, the right choice for a ball this low.".to_string()
        } else if low {
            "Played below the shoulders: a forearm (bump) set.".to_string()
        } else if stretched {
            format!("Met {} above the forehead, at full stretch.", centimetres(above))
        } else if above >= 0.0 {
            format!("Met {} above the forehead, {} in front of it.", centimetres(above), centimetres(ahead.max(0.0)))
        } else {
            format!("Met {} below the forehead.", centimetres(-above))
        };
        measures.push(measure("above_forehead", "Ball above the forehead at contact", above, "m", "about 0.27 m"));
        let advice = if low {
            "When the pass lets you, get under it and set with the hands: a hand set is far more accurate than a bump set."
        } else if stretched {
            "Let the ball come down to you: met with the arms already straight, there's nothing left to push it with, so the arms flick it. Meet it just above the forehead, elbows bent, and push through."
        } else {
            "Get under the ball sooner so it comes down onto the hands above the forehead, not in front of the face. Look at it through the window of the hands."
        };
        let advice = if reachable && gap >= 0.3 && !low {
            format!(
                "Be under it sooner: as it came down through {} it was {} {} of where you played it{}. {advice}",
                metres(best[2]),
                metres(gap),
                towards_spot,
                if sooner >= 0.05 { format!(", {} earlier", seconds(sooner)) } else { String::new() }
            )
        } else {
            advice.to_string()
        };
        checks.push(missed(to_fix(
            check(SPOT.0, SPOT.1, verdict, found, spot_target, t),
            &advice,
            "Wall sets: a metre from a wall, set 30 in a row, each one met above the forehead and seen through the hands.",
        ), if low { 1.0 } else { outside(above, (0.12, 0.42)) }, 0.15));
    } else {
        checks.push(unseen(SPOT.0, SPOT.1, "Couldn't be seen.", spot_target, t));
    }

    // Legs drive through the set: knees bent a little as the ball comes, then
    // straightening through it with the arms. Read from the knees, as the
    // hips' height moves with the feet too, rising onto the toes or stepping.
    const LEGS: (&str, &str) = ("legs", "Legs drive through the set");
    let legs_target = "Knees bent as the ball comes (skilled setters about 115-125°), then straightening 15° or more through the set";
    let bent = |p: &[V3; 27]| {
        let knee = |hip: usize, knee: usize, ankle: usize| {
            dot(unit(sub(p[hip], p[knee])), unit(sub(p[ankle], p[knee])))
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees()
        };
        (knee(11, 13, 15) + knee(12, 14, 16)) / 2.0
    };
    // The knees' angle `off` from contact, steadied over a tenth of a second.
    let knees = |off: i64| {
        let near: Vec<f64> = within(off - 50, off + 50).map(|s| bent(&s.1)).collect();
        (!near.is_empty()).then(|| near.iter().sum::<f64>() / near.len() as f64)
    };
    let deepest = (-250..=0)
        .step_by(17)
        .filter_map(|off| Some((off, knees(off)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if seen && jumped {
        let high = lift
            .iter()
            .filter(|l| (l.0 - t).abs() <= 200)
            .map(|l| l.1)
            .fold(0.0, f64::max);
        checks.push(check(
            LEGS.0,
            LEGS.1,
            Verdict::Good,
            format!("A jump set: feet {} off the floor at contact.", centimetres(high)),
            legs_target,
            t,
        ));
    } else if let (true, Some((low_at, low)), Some(after)) = (seen, deepest, knees(120)) {
        let rise = after - low;
        moments.push(Moment { name: "Lowest".into(), t_ms: t + low_at });
        measures.push(measure("knees", "Knees straighten through the set", rise, "°", "15° or more"));
        let verdict = if rise >= 15.0 { Verdict::Good } else { Verdict::Fix };
        let straight = low > 150.0;
        let found = if rise >= 15.0 {
            format!("Knees straightened from {low:.0}° to {after:.0}° through the set.")
        } else if straight {
            format!("Legs nearly straight throughout, knees {low:.0}° at their most bent: the set came from the arms.")
        } else {
            format!("Knees stayed bent, {low:.0}° to {after:.0}°: the legs didn't push through the set.")
        };
        let advice = if straight {
            format!(
                "Bend the knees to about 125° as the ball comes, from {low:.0}°, and straighten them past 160° as you meet it, so legs and arms push together. Arms alone tire and make long sets short."
            )
        } else {
            format!(
                "Get under the ball early, so you set from a balanced, slightly bent stance (about 125°, not {low:.0}°) and straighten past 160° as you push. From a deep crouch or a lunge the legs can't help the set."
            )
        };
        checks.push(missed(to_fix(
            check(LEGS.0, LEGS.1, verdict, found, legs_target, t + low_at),
            &advice,
            "Sit-and-set: from a shallow squat, set to a target 4 m away, driving up with the legs so they finish straight as the arms do.",
        ), 15.0 - rise, 15.0));
    } else {
        checks.push(unseen(LEGS.0, LEGS.1, "Couldn't be seen.", legs_target, t));
    }

    // Arms extend towards the target: how far the hands carry on along the
    // set at most, in the follow-through, before they come down again.
    const PUSH: (&str, &str) = ("push", "Arms extend towards the target");
    let push_target = "Hands carry on 0.15 m or more along the set after contact, arms finishing straight";
    let way = launch.map_or(UP, unit);
    let finish = at_contact.and_then(|p| {
        let from = mid(&p, KNUCKLES);
        within(50, 300)
            .map(|(when, q)| (*when, dot(sub(mid(q, KNUCKLES), from), way), q))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    });
    if let (true, Some((when, along, q))) = (seen, finish) {
        let reach = WRISTS
            .iter()
            .zip(SHOULDERS)
            .map(|(&w, s)| length(sub(q[w], q[s])) / (0.312 * height))
            .fold(0.0, f64::max);
        let verdict = if along >= 0.15 || (reach >= 0.92 && along >= 0.05) { Verdict::Good } else { Verdict::Fix };
        moments.push(Moment { name: "Finish".into(), t_ms: when });
        measures.push(measure("push", "Hands carry on with the ball", along, "m", "0.15 m or more"));
        let found = if along < 0.05 && reach >= 0.92 {
            format!("Hands hardly carried on with the ball, {}: the arms were already straight at contact.", centimetres(along.max(0.0)))
        } else {
            format!("Hands carried on {} along the set, furthest {} after contact.", centimetres(along.max(0.0)), seconds((when - t) as f64 / 1000.0))
        };
        checks.push(missed(to_fix(
            check(PUSH.0, PUSH.1, verdict, found, push_target, when),
            &format!(
                "Your hands carried on {} with the ball. Push through it and keep going, another {} or so, finishing with the arms straight towards {}.",
                centimetres(along.max(0.0)),
                centimetres((0.25 - along).max(0.1)),
                aim.name()
            ),
            "Antenna to antenna: set the length of the net and hold the finish, arms straight towards the target, for a second each time.",
        ), 0.15 - along, 0.15));
    } else {
        checks.push(unseen(PUSH.0, PUSH.1, "Couldn't be seen.", push_target, t));
    }

    // Stopped and balanced when the ball arrives.
    const STILL: (&str, &str) = ("still", "Stopped before the ball arrives");
    let still_target = "Feet set and hips still as the ball is played, there early rather than on the run";
    let speed = |a: i64, b: i64| {
        let (p, q) = (body_at(&setter, a)?, body_at(&setter, b)?);
        Some(length(flat(sub(mid(&q, HIPS), mid(&p, HIPS)))) / ((b - a) as f64 / 1000.0))
    };
    if let (true, Some(moving)) = (seen, speed(t - 150, t + 150)) {
        // When they last moved fast before contact.
        let mut there = None;
        let mut when = t - 150;
        while when >= t - 1500 {
            match speed(when - 100, when + 100) {
                Some(v) if v > 1.5 => break,
                Some(_) => there = Some(when),
                None => break,
            }
            when -= 33;
        }
        let early = there.map(|s| (t - s) as f64 / 1000.0);
        let verdict = if moving < 1.0 || held { Verdict::Good } else { Verdict::Fix };
        let found = match early {
            _ if moving >= 1.0 && held => format!("Hips still moving {moving:.1} m/s as the ball was played: this pass gave no time to stop."),
            Some(e) if moving < 1.0 => format!("Hips moving {moving:.1} m/s at contact; stopped {} before it.", seconds(e)),
            _ => format!("Hips still moving {moving:.1} m/s as the ball was played."),
        };
        measures.push(measure("moving", "Hip speed at contact", moving, "m/s", "under 1 m/s"));
        if let Some(e) = early {
            let could = if pass_ms.is_some() && reachable { seconds(spare.max(0.0)) } else { "early, not on the run".into() };
            measures.push(measure("stopped", "Stopped before the ball", if moving < 1.0 { e } else { 0.0 }, "s", &could));
        }
        // When they set off after the pass.
        let off = pass_ms.and_then(|p| {
            (p..t).step_by(33).find(|&w| speed(w - 100, w + 100).is_some_and(|v| v > 0.8))
        });
        if let (Some(o), Some(p)) = (off, pass_ms) {
            measures.push(measure("reacted", "Set off after the pass", (o - p) as f64 / 1000.0, "s", "about 0.3 s"));
        }
        let plan_words = match (reached, pass_ms) {
            (Some(f), Some(_)) if run_d >= 0.4 => format!(
                "When the pass was played you were {} from where you could meet it, {}. Going as soon as you read it, about {} at your pace, you'd be stopped there {} before the ball{}. ",
                metres(run_d),
                direction(half, sub(f.feet, start)),
                seconds(run_s),
                seconds(spare.max(0.0)),
                match (off, pass_ms) {
                    (Some(o), Some(p)) => format!(": you set off after {}", seconds((o - p) as f64 / 1000.0)),
                    _ => String::new(),
                }
            ),
            (Some(_), Some(_)) => format!("The pass came to you: you could have been still there {} before the ball. ", seconds(spare.max(0.0))),
            _ => String::new(),
        };
        checks.push(missed(to_fix(
            check(STILL.0, STILL.1, verdict, found, still_target, t),
            &format!("{plan_words}Get to the spot early and stop, right foot a little forward, so the set comes from a still, balanced body rather than on the run."),
            "Run and stop: start at right back; on a toss, run to the setting spot, stop square and balanced before the ball arrives, then set.",
        ), moving - 1.0, 1.0));
    } else {
        checks.push(unseen(STILL.0, STILL.1, "Couldn't be seen.", still_target, t));
    }

    // Square to the target: facing it, or with the back to it.
    const SQUARE: (&str, &str) = ("square", "Square to the target");
    let square_target = "Shoulders and hips square to where the set is going: facing it for a front set, back to it for a back set";
    if let (true, Some(p)) = (seen, at_contact) {
        let facing_it = turned(chest(&p), line);
        let off = facing_it.min(180.0 - facing_it);
        // Set over the head when there was time to turn and face the hitter.
        let turnable = facing_it > 90.0 && !back && reachable;
        let verdict = if off <= 40.0 && !turnable { Verdict::Good } else { Verdict::Fix };
        let found = if turnable {
            format!("Set backwards, over the head, with {} to turn round and face the hitter.", seconds((t - pass_ms.unwrap_or(t - 1000)) as f64 / 1000.0))
        } else if off > 40.0 {
            format!("Shoulders were turned {off:.0}° from the line of the set: set sideways.")
        } else if facing_it <= 90.0 {
            format!("Facing the target, within {off:.0}°.")
        } else {
            format!("Back to the target, within {off:.0}°.")
        };
        measures.push(measure("square", "Turned from the line of the set", off, "°", "40° or less"));
        let front = facing_it <= 90.0 || turnable;
        let wanted = if front { line } else { scale(line, -1.0) };
        let by = turn_to(chest(&p), wanted);
        checks.push(missed(to_fix(
            check(SQUARE.0, SQUARE.1, verdict, found, square_target, t),
            &if turnable {
                format!(
                    "Set it forwards. Get round behind the ball, so that it is between you and the hitter, and turn about {:.0}° to your {} to face them as you stop. You see them come in, and a front set goes straighter.",
                    by.abs(),
                    if by > 0.0 { "left" } else { "right" }
                )
            } else {
                format!(
                    "Turn about {:.0}° to your {} before the ball arrives, so you {} the target, and push along that line. A set pushed out to the side drifts.",
                    by.abs(),
                    if by > 0.0 { "left" } else { "right" },
                    if front { "face" } else { "have your back to" }
                )
            },
            "Footwork to target: from right back, move to the setting spot and finish facing the left antenna, hips and shoulders square, then set front or back on a call.",
        ), if turnable { 30.0f64.max(off - 40.0) } else { off - 40.0 }, 50.0));
    } else {
        checks.push(unseen(SQUARE.0, SQUARE.1, "Couldn't be seen.", square_target, t));
    }

    // Where the ball went.
    if let Some(p) = top {
        moments.push(Moment { name: "Peak".into(), t_ms: p.0 });
    }
    moments.push(Moment { name: "Contact".into(), t_ms: t });
    moments.push(Moment { name: "Release".into(), t_ms: t + RELEASE_MS });
    if let Some(a) = arrival_ms {
        let name = if hitter.is_some() { "Hitter" } else { "Arrives" };
        moments.push(Moment { name: name.into(), t_ms: a });
    }
    moments.sort_by_key(|m| m.t_ms);
    if let Some(v) = launch {
        let speed = length(v);
        let rise = v[2].atan2(length(flat(v))).to_degrees();
        measures.push(measure("speed", "Speed leaving the hands", speed, "m/s", "about 8-9 m/s for a high outside set"));
        measures.push(measure("angle", "Angle leaving the hands", rise, "°", "about 60° for a front set"));
    }
    if let Some(s) = tempo {
        measures.push(measure("tempo", "Time to the hitter", s, "s", "quick under 0.6 s, high over 1.1 s"));
    }

    const HEIGHT: (&str, &str) = ("height", "Height of the set");
    let apex = approach.as_ref().map_or(goal.apex, |a| a.apex);
    let hitter_words = if mover.is_some() { "the hitter" } else { "a hitter waiting where they usually do" };
    let for_hitter = approach.as_ref().map(|a| {
        format!(
            "From where {hitter_words} was as you set, they needed about {} to get to the ball with a full approach at their own speed: a set peaking {} above the net gives them that{}. ",
            seconds(a.needed_s),
            metres(a.apex - net),
            if a.rushed { ", as near as this aim allows" } else { "" }
        )
    });
    let height_target = format!(
        "For {}: peaking {} above the net ({} to {})",
        aim.name(),
        metres(apex - net),
        metres(goal.apex_range.0 - net),
        metres(goal.apex_range.1 - net)
    );
    match top {
        Some((when, p)) if !path.is_empty() && !doubtful => {
            let peak = p[2];
            measures.push(measure("peak", "Peak above the net", peak - net, "m", &metres(apex - net)));
            let verdict = if (goal.apex_range.0..=goal.apex_range.1).contains(&peak) { Verdict::Good } else { Verdict::Fix };
            let quick = aim == Aim::Middle;
            let (advice, drill) = if quick && peak < goal.apex_range.0 {
                (
                    "A little higher: a quick set should come up above the hitter's reach, not into the top of the net.",
                    "Quick sets to a partner standing on a box at the net, the ball peaking just above their raised hand.",
                )
            } else if quick {
                (
                    "Lower and faster: a quick set peaks just above where the hitter meets it, so it beats the block.",
                    "Quick sets to a partner standing on a box at the net, the ball peaking just above their raised hand.",
                )
            } else if peak < goal.apex_range.0 {
                (
                    "Higher: a set that peaks well above the antenna gives the hitter time to approach and a ball coming down nearly straight.",
                    "Set to the antenna: high outside sets peaking 1-2 m above the antenna's top, ten in a row.",
                )
            } else {
                (
                    "Lower: a set this high comes down fast and late, and is hard to time.",
                    "Set to a partner standing on a box at the target, the ball peaking just above the antenna.",
                )
            };
            checks.push(missed(to_fix(
                check(
                    HEIGHT.0,
                    HEIGHT.1,
                    verdict,
                    format!("Peaked {} above the net, {} up.", metres(peak - net), metres(peak)),
                    &height_target,
                    when,
                ),
                &format!("{}{advice}", for_hitter.clone().unwrap_or_default()),
                drill,
            ), outside(peak, goal.apex_range), 1.0));
        }
        _ => checks.push(unseen(HEIGHT.0, HEIGHT.1, "The ball's flight wasn't seen.", &height_target, t)),
    }

    // Time for the hitter: what the set gave them against what they needed,
    // from where they were, for a full approach.
    const TIME: (&str, &str) = ("hitter_time", "Time for the hitter");
    let time_target = "Enough time in the air for the hitter, from where they are, to make a full approach";
    match (&approach, tempo, mover) {
        (Some(a), Some(given), Some(_)) if !doubtful => {
            let verdict = if given + 0.15 >= a.needed_s { Verdict::Good } else { Verdict::Fix };
            measures.push(measure("needed", "Time the hitter needed", a.needed_s, "s", &format!("the set gave {}", seconds(given))));
            let found = format!(
                "The set reached the hitter {} after you played it; from where they were, they needed about {}.",
                seconds(given),
                seconds(a.needed_s)
            );
            let advice = if aim == Aim::Middle {
                "Set the quick only when the middle is already in their approach; else give them a higher ball.".to_string()
            } else {
                format!(
                    "Give them time: a set peaking about {} above the net lets them get back off the net and come in with a full approach, rather than jumping from a standstill.",
                    metres(a.apex - net)
                )
            };
            checks.push(missed(to_fix(
                check(TIME.0, TIME.1, verdict, found, time_target, arrival_ms.unwrap_or(t)),
                &advice,
                "Hitters start at the net and back off as the pass is played; set only once they are ready to come in, high enough for them to arrive with the ball.",
            ), a.needed_s - 0.15 - given, 0.5));
        }
        _ => checks.push(unseen(TIME.0, TIME.1, "The hitter wasn't seen as the ball was set.", time_target, t)),
    }

    const OFF: (&str, &str) = ("off_net", "Distance off the net");
    const ALONG: (&str, &str) = ("along_net", "Place along the net");
    let off_target = format!(
        "{} to {} off the net, {} best",
        metres(goal.off_range.0),
        metres(goal.off_range.1),
        metres(half.off(goal.at))
    );
    let along_target = match aim {
        Aim::Auto | Aim::Outside => "Slightly inside the left antenna, up to about 1.5 m".to_string(),
        Aim::Opposite => "Slightly inside the right antenna, up to about 1.5 m".to_string(),
        Aim::Middle => "Just in front of the setter, towards the left front".to_string(),
        Aim::HighMiddle => "Around the middle of the net".to_string(),
        Aim::Back => "In the middle third of the court".to_string(),
    };
    match arrival {
        Some(a) => {
            let off = half.off(a);
            let across = half.across(a);
            measures.push(measure("off", "Off the net at the hitter", off, "m", &metres(half.off(goal.at))));
            let verdict = if (goal.off_range.0..=goal.off_range.1).contains(&off) { Verdict::Good } else { Verdict::Fix };
            let aim_for = approach.as_ref().map_or_else(String::new, |a| {
                format!(
                    "Aim for {} off the net, {} in from the {} sideline, where {hitter_words} could come in on their approach. ",
                    metres(half.off(a.hit)),
                    metres(half.across(a.hit).min(9.0 - half.across(a.hit))),
                    if half.across(a.hit) <= 4.5 { "left" } else { "right" }
                )
            });
            let (found, advice) = if off < 0.0 {
                (
                    "It went over the net.".to_string(),
                    "Keep it on your side: face the target, and push the ball up more than out.",
                )
            } else if off < goal.off_range.0 {
                (
                    format!("Got to the hitter {} off the net: too tight.", metres(off)),
                    "Off the net a little: a tight set leaves the hitter nothing to swing at and invites the block.",
                )
            } else {
                (
                    format!("Got to the hitter {} off the net.", metres(off)),
                    "Closer to the net: a set far off it leaves the hitter hitting from deep, with a poor angle down.",
                )
            };
            checks.push(missed(to_fix(
                check(OFF.0, OFF.1, verdict, found, &off_target, arrival_ms.unwrap_or(t)),
                &format!("{aim_for}{advice}"),
                "Set to a hoop held a metre off the net at the antenna, by a partner on a box.",
            ), if off < 0.0 { 1.0 } else { outside(off, goal.off_range) }, 1.0));

            let (inside, range, which) = match aim {
                Aim::Auto | Aim::Outside => (across, goal.across_range, "left"),
                Aim::Opposite => (9.0 - across, (9.0 - goal.across_range.1, 9.0 - goal.across_range.0), "right"),
                _ => (across, goal.across_range, ""),
            };
            let verdict = if (range.0..=range.1).contains(&inside) { Verdict::Good } else { Verdict::Fix };
            let found = if which.is_empty() {
                format!("Arrived {} across from the left sideline.", metres(across))
            } else if inside < 0.0 {
                format!("Arrived {} outside the {which} antenna.", metres(-inside))
            } else {
                format!("Arrived {} inside the {which} sideline.", metres(inside))
            };
            let advice = if which.is_empty() {
                "Square to the target and send it in front of the hitter's approach."
            } else if inside < range.0 {
                "Keep it inside the antenna: aim a little inside it so the hitter has the whole court."
            } else {
                "Further out towards the antenna: a set pinched in towards the middle meets the middle blocker too."
            };
            checks.push(missed(to_fix(
                check(ALONG.0, ALONG.1, verdict, found, &along_target, arrival_ms.unwrap_or(t)),
                &format!("{aim_for}{advice}"),
                "Pin sets: from the setting spot, ten sets landing on a towel just inside the antenna.",
            ), outside(inside, range), 1.0));

            let miss = length(flat(sub(a, goal.at)));
            measures.push(measure("miss", "From the target", miss, "m", "under 0.8 m"));
        }
        None => {
            for (key, title, aim_at) in [
                (OFF.0, OFF.1, off_target.clone()),
                (ALONG.0, ALONG.1, along_target.clone()),
            ] {
                checks.push(unseen(key, title, "Where the set went wasn't seen.", &aim_at, t));
            }
        }
    }
    if path.is_empty() {
        note.push("The ball wasn't seen around this set.");
    }
    if over {
        note.push("The set went over the net.");
    }
    if doubtful {
        note.push("The hitter's touch was placed far from the net, likely given to a player nearer the camera, so where the set went and how high isn't judged.");
    }
    if !solved {
        note.push("No flight to the target could be worked out from here.");
    }
    if reached.is_some_and(|f| f.reach == Reach::Late) {
        note.push("From where the setter was, this pass couldn't be reached in time to set it overhead: the better set shows the nearest they could get.");
    }
    if forearms {
        note.push("There was no time to get anywhere better, and the ball was too low for the hands: the better set is made off the forearms, from where the setter was.");
    } else if held {
        note.push("There was no time to get anywhere better than where the setter was: the better set is made from there.");
    }
    if previous.is_none() {
        note.push("No pass was seen before this set, so the better set doesn't run to it.");
    }

    let mut steps = Vec::new();
    let mut step = |t_ms: i64, title: &str, text: String| steps.push(PlanStep { t_ms, title: title.into(), text });
    if let (Some(p), Some(f)) = (pass_ms, reached) {
        step(p, "Pass", format!("The ball is passed. You are {} from where {}.", metres(run_d), if held { "you played it" } else { "it can best be met" }));
        if run_d >= 0.4 && !held {
            step(
                f.leave_ms,
                "Go",
                format!("Go, {}: {} there.", direction(half, sub(f.feet, start)), seconds(run_s)),
            );
        }
        let ready = if held {
            "No time to get further: play it from where you are, balanced, and turn to the hitter as far as you can.".to_string()
        } else if spare >= 0.2 {
            format!("Stopped, {}, hands up, {} before it comes.", if back { "your back to the hitter" } else { "facing the hitter" }, seconds(spare))
        } else if spare >= 0.0 {
            "There just as it comes: from where you were, this one could only be met on the move, so go the moment it is passed.".to_string()
        } else {
            "Still short of it as it comes down: this pass couldn't be reached in time to set overhead.".to_string()
        };
        step(f.arrive_ms.min(meet_ms), "Ready", ready);
    }
    step(
        meet_ms,
        "Set",
        format!(
            "{} {}, {}, peaking {} above the net.",
            if forearms { "Arms straight and together, meet it in front of the waist and lift with the legs:" } else { "Meet it above the forehead and set it" },
            if back { "behind you" } else { "forwards" },
            if came.is_some() { "to come down in front of the hitter".to_string() } else { format!("to {}", aim.name()) },
            metres(apex - net)
        ),
    );
    if let Some(a) = &approach {
        if length(sub(a.from, a.start)) > 0.3 {
            step(a.move_ms, "Hitter off", format!("The hitter gets off the net: {} back to start their approach.", metres(length(sub(a.from, a.start)))));
        }
        step(a.approach_ms, "Approach", format!(
                "Come in, slow to fast: fastest, about {:.1} m/s, going into a long last step of about {}, both arms back.",
                a.speed,
                metres(hitter::long_step(them.height, a.run_up))
            ));
        step(
            a.hit_ms,
            "Hit",
            format!(
                "Meet it at the top of the jump, in front of the hitting shoulder: {} up, {} off the net.",
                metres(a.hit[2]),
                metres(half.off(a.hit))
            ),
        );
    }
    steps.sort_by_key(|s| s.t_ms);
    if let Some(p) = pass_ms {
        moments.push(Moment { name: "Pass".into(), t_ms: p });
        moments.sort_by_key(|m| m.t_ms);
    }

    Ok(Study {
        t_ms: t,
        person,
        from_ms: from,
        to_ms: to,
        side: if half.side < 0.0 { -1 } else { 1 },
        net_m: net as f32,
        setter,
        better: made.body,
        fit: own.traits(athlete::Role::Setter),
        scene: SetPlan {
            pass_ms,
            start: start.map(|v| v as f32),
            leave_ms: spot.leave_ms,
            arrive_ms: spot.arrive_ms,
            contact_ms: meet_ms,
            spot: made.place.map(|v| v as f32),
            contact: made.contact.map(|v| v as f32),
            reach: spot.reach.key().into(),
            apex: apex as f32,
            flight_s: flight_s as f32,
            steps,
        },
        hitter: ideal_hitter,
        ball: path,
        ideal,
        aim,
        auto,
        back,
        target: goal.at.map(|v| v as f32),
        arrival: arrival.map(|a| a.map(|v| v as f32)),
        arrival_ms,
        previous: previous.map(touched),
        next: next.map(touched),
        measures,
        checks,
        moments,
        note: note.join(" "),
    })
}
