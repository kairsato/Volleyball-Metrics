//! When an attack went, for its graphs: how fast the hitter came in and how hard
//! they sped up, how high their feet were and how fast the hitting hand went,
//! moment by moment before and after the ball was hit. The same is worked out
//! of the better attack, so the two can be laid over each other.

use serde::Serialize;
use ts_rs::TS;

use super::super::bodies::Body;
use super::{HIPS, KNUCKLES, V3, body_at, length, mid, own, sub};

/// One attack through time.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Trace {
    /// Seconds from the ball being hit: when it was set, when they started in,
    /// left the floor, were at the top and landed, and when the hand was fastest.
    pub set: f32,
    pub go: f32,
    pub takeoff: f32,
    pub top: f32,
    pub landing: f32,
    pub swing: f32,
    /// Their speed as they plant for the jump, and the fastest they came in.
    pub plant_speed: f32,
    pub fastest: f32,
    pub fastest_at: f32,
    /// How far off the floor their feet got.
    pub jump: f32,
    /// Fifty a second: seconds from the hit, speed over the floor (m/s), how
    /// hard they speed up (m/s\u{b2}, less than nought slowing), feet off the floor
    /// (m), and the hitting hand's speed (m/s).
    pub points: Vec<[f32; 5]>,
}

/// The attack as it was, if it was read clearly enough, and as the better one has it.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Timing {
    pub real: Option<Trace>,
    pub better: Trace,
}

/// How long the plant lasts: from the last long step's heel to take-off.
const PLANT_MS: f64 = super::plan::PLANT_S * 1000.0;

/// A steadied value at `t` of what `of` gives nearby.
fn steady<const N: usize>(t: f64, sigma: f64, of: &dyn Fn(f64) -> Option<[f64; N]>) -> Option<[f64; N]> {
    let (mut w, mut out) = (0.0, [0.0; N]);
    for i in -9..=9 {
        let d = f64::from(i) / 3.0;
        let Some(v) = of(t + d * sigma) else { continue };
        let k = (-0.5 * d * d).exp();
        w += k;
        for (o, x) in out.iter_mut().zip(v) {
            *o += k * x;
        }
    }
    (w > 3.5).then(|| out.map(|o| o / w))
}

/// `body`'s attack, whose moments are `at`. `hand` is the hitting one, 0 the left.
pub fn trace(body: &Body, at: &own::Times, hand: usize) -> Option<Trace> {
    let place = |t: f64| -> Option<V3> { own::ground(body, t) };
    let speed = |t: f64| -> Option<f64> {
        let (a, b) = (steady(t - 20.0, 45.0, &place)?, steady(t + 20.0, 45.0, &place)?);
        Some(length(sub(b, a)) / 0.04)
    };
    let points = |t: f64| -> Option<[V3; 27]> { body_at(body, t.round() as i64) };
    let reach = |t: f64| -> Option<V3> { Some(points(t)?[KNUCKLES[hand]]) };
    let swing = |t: f64| -> Option<f64> {
        let (a, b) = (steady(t - 10.0, 18.0, &reach)?, steady(t + 10.0, 18.0, &reach)?);
        Some(length(sub(b, a)) / 0.02)
    };
    let hips = |t: f64| -> Option<[f64; 1]> { Some([mid(&points(t)?, HIPS)[2]]) };
    let lift = |t: f64| -> Option<[f64; 1]> {
        let after = body.frames.partition_point(|f| (f.t_ms as f64) < t);
        let (a, b) = (body.frames.get(after.checked_sub(1)?)?, body.frames.get(after)?);
        let k = (t - a.t_ms as f64) / (b.t_ms - a.t_ms).max(1) as f64;
        Some([f64::from(a.lift) + f64::from(b.lift - a.lift) * k])
    };
    let every = |from: f64, to: f64| (0..).map(move |i| from + f64::from(i) * 10.0).take_while(move |&t| t <= to);
    let most = |from: f64, to: f64, of: &dyn Fn(f64) -> Option<f64>| -> Option<(f64, f64)> {
        every(from, to).filter_map(|t| Some((t, of(t)?))).max_by(|a, b| a.1.total_cmp(&b.1))
    };
    let (top, _) = most(at.takeoff, at.landing, &|t| Some(steady(t, 25.0, &hips)?[0]))?;
    let (quick, _) = most(at.hit - 250.0, at.hit + 150.0, &swing)?;
    let (fastest_at, fastest) = most(at.go, at.takeoff, &speed)?;
    let from = (at.go - 300.0).max(at.hit - 2200.0);
    let out: Vec<[f32; 5]> = every(from, at.landing + 100.0)
        .step_by(2)
        .filter_map(|t| {
            let push = (speed(t + 30.0)? - speed(t - 30.0)?) / 0.06;
            Some([(t - at.hit) / 1000.0, speed(t)?, push, steady(t, 12.0, &lift)?[0].max(0.0), swing(t)?].map(|v| v as f32))
        })
        .collect();
    let s = |t: f64| ((t - at.hit) / 1000.0) as f32;
    (out.len() > 20).then_some(Trace {
        set: s(at.set),
        go: s(at.go),
        takeoff: s(at.takeoff),
        top: s(top),
        landing: s(at.landing),
        swing: s(quick),
        plant_speed: speed(at.takeoff - PLANT_MS)? as f32,
        fastest: fastest as f32,
        fastest_at: s(fastest_at),
        jump: at.jump as f32,
        points: out,
    })
}
