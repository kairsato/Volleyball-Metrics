//! The hitter a better set is for, as a body: ready as the ball is set, off the
//! net if they need room, then their own approach (for a right-hander left, a
//! long right, left closing, with a step before it when there is room), arms
//! swung back on the long step and up through take-off, the hitting arm drawn
//! back high and the ball met at the top of the jump, in front of the hitting
//! shoulder; then a two-footed landing.
//!
//! What makes a spike jump high, measured: a long step into the plant (1.18 m
//! by women of 1.79 m), arms swung well back (111 degrees from hanging), a knee
//! that bends and opens far (65 degrees in women, 93 in men who jump higher),
//! and coming in fast, planting ahead of the body to turn it upward (Fuchs and
//! others 2019; Wagner and others 2009). See DECISIONS.md.

use super::super::bodies::Body;
use super::better::running;
use super::plan::{Approach, PLANT_S, rise};
use super::rig::{self, Build, Foot, Hand, Plant, Steps, Trunk, Upper, ease, level, mix_hands, stance, towards};
use super::{UP, V3, add, cross, flat, length, scale, sub, unit};

const G: f64 = 9.81;

/// What the hitter is made to fit.
pub struct Plan<'a> {
    pub height: f64,
    pub approach: &'a Approach,
    pub right_handed: bool,
    /// How high their palm meets a ball, stood, and how high they jump.
    pub reach: f64,
    pub best_jump: f64,
    /// Where the ball is set from, which they watch till they go.
    pub set_from: V3,
}

/// The long step into the plant, as a share of height.
const LONG_STEP: f64 = 0.66;
/// The long step of a hitter `height` tall on an approach of `run` metres.
pub fn long_step(height: f64, run: f64) -> f64 {
    (LONG_STEP * height).min(0.75 * run)
}

/// How far back past level behind them the arms swing.
const ARMS_BACK: f64 = 21.0;
/// How long before leaving the floor the arms start forward and up.
const SWING_UP_MS: f64 = 200.0;
/// How long the arm takes from drawn back to the ball.
const STRIKE_MS: f64 = 150.0;
/// How far under the middle of the ball the knuckles are as it is hit.
const UNDER_M: f64 = 0.06;
/// How far the line of the shoulders tips, the hitting one up, in radians.
const TIPPED: f64 = 0.5;

/// How far the knees bend for a jump `jump` high, inside angle: they open 65
/// degrees in women jumping about 0.42 m, 93 in men jumping about 0.7.
fn deepest(jump: f64) -> f64 {
    175.0 - (65.0 + 100.0 * (jump - 0.42)).clamp(55.0, 95.0)
}

/// How high the palm of this body gets with the arm up in the air, over what
/// the feet are off the floor.
fn overhead(build: &Build) -> f64 {
    let hips = build.hips_over(172.0, 0.05 * build.h);
    hips + build.trunk() + (0.11 * TIPPED.sin() + rig::SHRUG) * build.h + 0.98 * build.arm()
}

/// A hand on its way from `a` to `b` round the shoulder `about`: `turned` of
/// the way round and `out` of the way in or out, as an arm swings. Straight
/// across, it would reach full stretch short of the ball and stop there.
fn swung(about: V3, a: Hand, b: Hand, turned: f64, out: f64) -> Hand {
    let (p, q) = (sub(a.knuckle, about), sub(b.knuckle, about));
    let (from, to) = (unit(p), unit(q));
    let angle = super::dot(from, to).clamp(-1.0, 1.0).acos();
    let way = if angle < 0.05 {
        unit(add(scale(from, 1.0 - turned), scale(to, turned)))
    } else {
        unit(add(scale(from, ((1.0 - turned) * angle).sin()), scale(to, (turned * angle).sin())))
    };
    let [held, _] = mix_hands([a; 2], [b; 2], turned);
    Hand { knuckle: add(about, scale(way, length(p) + (length(q) - length(p)) * out)), ..held }
}

/// Hands low in front, ready to move.
fn ready(build: &Build, u: &Upper) -> [Hand; 2] {
    let (f, r) = (u.facing, u.right);
    [(-1.0, 0usize), (1.0, 1usize)].map(|(s, i)| Hand {
        knuckle: add(u.sides[i], add(scale(UP, -0.42 * build.arm()), add(scale(f, 0.25), scale(r, s * 0.02)))),
        axis: unit(add(f, scale(UP, -0.3))),
        elbow: add(scale(f, -0.6), scale(r, s)),
    })
}

/// Both arms reaching `along` from the shoulders, `share` of their length.
fn reaching(build: &Build, u: &Upper, along: V3, share: f64) -> [Hand; 2] {
    let r = u.right;
    [(-1.0, 0usize), (1.0, 1usize)].map(|(s, i)| Hand {
        knuckle: add(u.sides[i], scale(unit(along), share * build.arm())),
        axis: unit(along),
        elbow: add(scale(r, s), scale(UP, -0.3)),
    })
}

/// The ideal hitter at each of `times`.
pub fn hitter(plan: &Plan, times: &[i64], person: u16) -> Body {
    let a = plan.approach;
    let build = Build { h: plan.height.clamp(1.4, 2.2) };
    let way = level(a.way);
    let r = cross(way, UP);
    // The hitting side: 1 for the right hand.
    let side = if plan.right_handed { 1.0 } else { -1.0 };
    let hit_i = usize::from(plan.right_handed);
    let watch = level(sub(plan.set_from, a.start));
    let watch = if length(watch) > 1e-6 { watch } else { way };

    let approach_ms = a.approach_ms as f64;
    let takeoff = a.takeoff_ms as f64;
    let air = 2.0 * rise(a.jump) * 1000.0;
    let landing = takeoff + air;
    // The heel of the long step goes down, and the other foot closes.
    let plant_ms = takeoff - PLANT_S * 1000.0;
    let close_ms = takeoff - 150.0;
    let back = length(sub(a.from, a.start));
    let move_end = approach_ms;
    let backing_ms = move_end - a.move_ms as f64;

    // Where they stand while waiting, and their steps.
    let lands = a.ground(landing + 300.0);
    let take = [
        add(a.takeoff, add(scale(r, -0.16), scale(way, 0.12 * side))),
        add(a.takeoff, add(scale(r, 0.16), scale(way, -0.12 * side))),
    ];
    let first = stance(&build, a.start, watch, 0.3, 0.0);
    let set_off = stance(&build, a.from, way, 0.6, 0.0);
    let landed = stance(&build, lands, way, 0.3, 0.0);
    let mut steps = Steps {
        feet: [0, 1].map(|i| vec![Plant { t_ms: f64::NEG_INFINITY, at: first[i].ankle, way: first[i].way }]),
        arc: 0.14,
    };
    if back > 0.3 {
        // Back off the net in small steps, still watching the ball.
        let n = ((back / 0.6).ceil() as usize).max(1);
        for k in 0..n {
            let f = (k + 1) as f64 / n as f64;
            // Down a little ahead of the body, which comes on over it.
            let t = a.move_ms as f64 + 100.0 + (backing_ms - 100.0) * f;
            let i = k % 2;
            let s = if i == 0 { -1.0 } else { 1.0 };
            let at = add(a.ground(t + 80.0), scale(cross(watch, UP), s * 0.12));
            steps.feet[i].push(Plant { t_ms: t - 60.0, at: [at[0], at[1], 0.09], way: towards(watch, way, f) });
        }
    }
    for i in 0..2 {
        steps.feet[i].push(Plant { t_ms: move_end - 40.0 + 60.0 * i as f64, at: set_off[i].ankle, way: set_off[i].way });
    }
    let run = length(sub(a.takeoff, a.from));
    let along = |t: f64| a.ground(t);
    // The approach: lead foot, the long step, the closing step; and with room
    // for it a first short step of the other foot.
    let (lead, other) = if plan.right_handed { (0usize, 1usize) } else { (1, 0) };
    let long = long_step(build.h, run);
    let before = run - long;
    let push_ms = (plant_ms - 380.0).max(approach_ms + 0.4 * (plant_ms - approach_ms));
    if before > 1.1 {
        let at = add(a.from, add(scale(way, 0.45 * before), scale(r, 0.1 * if other == 1 { 1.0 } else { -1.0 })));
        steps.feet[other].push(Plant { t_ms: approach_ms + 0.52 * (push_ms - approach_ms), at: [at[0], at[1], 0.09], way });
    }
    let at = add(a.from, add(scale(way, before), scale(r, 0.1 * if lead == 1 { 1.0 } else { -1.0 })));
    steps.feet[lead].push(Plant { t_ms: push_ms, at: [at[0], at[1], 0.09], way });
    steps.feet[other].push(Plant { t_ms: plant_ms, at: [take[other][0], take[other][1], 0.09], way });
    steps.feet[lead].push(Plant { t_ms: close_ms, at: [take[lead][0], take[lead][1], 0.09], way });
    for i in 0..2 {
        steps.feet[i].push(Plant { t_ms: landing + 20.0 * i as f64, at: landed[i].ankle, way: landed[i].way });
    }

    let ball = a.hit;
    // What their own reach has over this body's: up on the toes, and stretched.
    let stretch = (plan.reach - UNDER_M - overhead(&build)).clamp(-0.15, 0.1);
    let low = deepest(plan.best_jump);
    // Round from the setter to the way they come in, never at once: from as they
    // move off, when they only do so to come in.
    let turn_ms = (approach_ms - 300.0).max(a.move_ms as f64);
    let frames = times
        .iter()
        .map(|&t| {
            let t = t as f64;
            let turned = towards(watch, way, ease((t - turn_ms) / 300.0));
            let mut feet = [0, 1].map(|i| steps.at(i, t).unwrap_or(first[i]));
            // Where the hips are along the floor, and how high.
            let (ground, knee, lean, facing, lift) = if t < a.move_ms as f64 {
                (a.start, 150.0, 0.12, watch, 0.0)
            } else if t < approach_ms {
                (along(t), 148.0, 0.15, turned, 0.0)
            } else if t < takeoff {
                // Down into the plant, deepest as the other foot closes, then up.
                let load = ease((t - (plant_ms - 140.0)) / (close_ms + 20.0 - (plant_ms - 140.0)));
                // Pushing harder all the way up: they leave the floor at the
                // speed they fly at, not from a stop.
                let rising = ((t - (close_ms + 20.0)) / (takeoff - close_ms - 20.0)).clamp(0.0, 1.0);
                let up = rising * rising;
                let knee = 150.0 + (low - 150.0) * load + (174.0 - low) * up;
                (along(t), knee, 0.15 + 0.1 * ease((t - approach_ms) / 200.0) + 0.3 * load - 0.45 * ease(rising), turned, 0.0)
            } else if t < landing {
                let s = (t - takeoff) / 1000.0;
                let v = (2.0 * G * a.jump).sqrt();
                let lift = (v * s - 0.5 * G * s * s).max(0.0);
                let f = (t - takeoff) / air;
                // The legs trail behind, heels up, and come under to land on.
                let bent = (std::f64::consts::PI * f.powf(0.8)).sin();
                let tuck = 0.05 * bent;
                for (i, foot) in feet.iter_mut().enumerate() {
                    let s = if i == 0 { -1.0 } else { 1.0 };
                    // One a little further back than the other, as legs are.
                    let behind = bent * if i == hit_i { 0.3 } else { 0.18 };
                    // From where they left the floor, and to where they come down.
                    let below = |t: f64| add(along(t), scale(r, s * 0.12));
                    let left = steps.at(i, takeoff).unwrap_or(first[i]).ankle;
                    let (gone, near) = (ease((t - takeoff) / 150.0), ease((t - (landing - 150.0)) / 150.0));
                    let apart = add(scale(flat(sub(left, below(takeoff))), 1.0 - gone), scale(flat(sub(landed[i].ankle, below(landing))), near));
                    let under = add(add(below(t), scale(way, -behind)), apart);
                    *foot = Foot { ankle: [under[0], under[1], 0.09 + lift + tuck * if i == hit_i { 1.6 } else { 1.0 }], way };
                }
                // Arched back on the way up, and over the ball as it is hit.
                let lean = 0.1 - 0.2 * ease((t - takeoff) / 150.0) + 0.35 * ease((t - (a.hit_ms as f64 - 80.0)) / 260.0);
                (along(t), 172.0, lean, way, lift + stretch * (std::f64::consts::PI * f).sin())
            } else {
                let f = (t - landing) / 500.0;
                let knee = if f < 0.3 { 172.0 - 52.0 * (1.0 - (1.0 - f / 0.3).powi(2)) } else { 120.0 + 35.0 * ease((f - 0.3) / 0.7) };
                (along(t), knee, 0.25 - 0.15 * ease(f), way, 0.0)
            };
            // Shoulders drawn back for the swing, then through it.
            let hit = a.hit_ms as f64;
            // How far drawn back: all of the way up there is before the strike.
            let drawing = |t: f64| ease((t - takeoff) / (hit - STRIKE_MS - takeoff).max(80.0));
            let twist = if t < takeoff {
                0.0
            } else if t < hit {
                -0.55 * side * drawing(t) + 0.75 * side * ease((t - (hit - STRIKE_MS)) / STRIKE_MS)
            } else {
                0.2 * side + 0.2 * side * ease((t - hit) / 250.0)
            };
            // The hitting shoulder rides up as the arm reaches, the other drops.
            let tilt = side * TIPPED * (ease((t - (hit - 180.0)) / 150.0) - ease((t - hit - 60.0) / 200.0));
            let trunk = Trunk {
                hips: [ground[0], ground[1], build.hips_over(knee, 0.05 * build.h) + lift],
                facing,
                lean,
                look: if t > takeoff - 300.0 && t < landing { 0.45 } else { 0.2 },
                twist,
                tilt,
            };
            let hips = trunk.hips;
            let hands = |u: &Upper| -> [Hand; 2] {
                let still = ready(&build, u);
                // Arms swinging with the steps as they come in.
                let going = ease((t - approach_ms) / 250.0) * (1.0 - ease((t - landing) / 200.0));
                let low = mix_hands(still, running(&build, u, hips, &feet), going);
                let from = push_ms + 60.0;
                if t < from {
                    return low;
                }
                // Back on the long step, forward and up through take-off.
                let behind = reaching(&build, u, add(scale(way, -ARMS_BACK.to_radians().cos()), scale(UP, -ARMS_BACK.to_radians().sin())), 0.95);
                let upward = reaching(&build, u, add(scale(way, 0.35), UP), 0.95);
                if t < takeoff - SWING_UP_MS {
                    let k = ease((t - from) / (plant_ms + 40.0 - from));
                    return mix_hands(low, behind, k);
                }
                let both = mix_hands(behind, upward, ease((t - (takeoff - SWING_UP_MS)) / (SWING_UP_MS + 80.0)));
                // The hitting arm drawn back, elbow high; the other reaching
                // for the ball; then through the ball and down.
                let shoulder = u.sides[hit_i];
                let drawn = Hand {
                    knuckle: add(shoulder, add(scale(UP, 0.22), add(scale(u.facing, -0.28), scale(u.right, 0.05 * side)))),
                    axis: unit(add(UP, scale(u.facing, -0.6))),
                    elbow: add(scale(u.right, side), scale(UP, 0.6)),
                };
                let struck = Hand {
                    knuckle: sub(ball, [0.0, 0.0, UNDER_M]),
                    axis: unit(add(UP, scale(u.facing, 0.4))),
                    elbow: add(scale(u.right, side * 0.6), scale(u.facing, -0.4)),
                };
                let through = Hand {
                    knuckle: add(u.shoulders, add(scale(UP, -0.45), add(scale(u.facing, 0.3), scale(u.right, -0.2 * side)))),
                    axis: unit(add(scale(UP, -1.0), scale(u.right, -0.4 * side))),
                    elbow: add(scale(u.right, side), scale(u.facing, 0.4)),
                };
                let pointing = Hand {
                    knuckle: add(u.sides[1 - hit_i], scale(unit(sub(ball, u.sides[1 - hit_i])), 0.95 * build.arm())),
                    axis: unit(sub(ball, u.sides[1 - hit_i])),
                    elbow: add(scale(u.right, -side), scale(UP, -0.3)),
                };
                let down = Hand {
                    knuckle: add(u.sides[1 - hit_i], add(scale(UP, -0.45 * build.arm()), scale(u.facing, 0.15))),
                    axis: unit(add(scale(UP, -1.0), u.facing)),
                    elbow: add(scale(u.right, -side), scale(u.facing, -0.5)),
                };
                let (hitting, other) = if t < hit {
                    // Each runs into the next, so the arm never stops or snaps on
                    // its way; and round, quicker all the way to the ball, as a
                    // swing goes, straightening before it gets there.
                    let (k, x) = (drawing(t), ((t - (hit - STRIKE_MS)) / STRIKE_MS).max(0.0));
                    let back = mix_hands([both[hit_i], both[1 - hit_i]], [drawn, pointing], k);
                    let [hitting, other] = back;
                    (swung(shoulder, hitting, struck, x * x, ease(x)), mix_hands([other; 2], [down; 2], ease(x))[0])
                } else if t < landing {
                    // Easing off from there: the hand is at its fastest on the ball.
                    let left = 1.0 - ((t - hit) / (landing - hit)).clamp(0.0, 1.0);
                    (swung(shoulder, struck, through, 1.0 - left.powf(2.2), 1.0 - left), down)
                } else {
                    let k = ease((t - landing) / 400.0);
                    (mix_hands([through; 2], [low[hit_i]; 2], k)[0], mix_hands([down; 2], [low[1 - hit_i]; 2], k)[0])
                };
                if plan.right_handed { [other, hitting] } else { [hitting, other] }
            };
            let p = rig::solve(&build, &trunk, feet, &hands);
            rig::frame(t as i64, &p)
        })
        .collect();
    rig::body(person, &build, frames)
}

#[cfg(test)]
mod tests {
    use super::super::aim::{Aim, Half, target};
    use super::super::PoseFrame;
    use super::super::plan::{BACKING, Hitting, Was, approach};
    use super::*;

    fn joint(f: &PoseFrame, i: usize) -> V3 {
        let hips_z = f64::from(f.lift)
            - super::super::FEET
                .iter()
                .map(|&(i, h)| f64::from(f.joints[i * 3 + 2]) / 1000.0 - h)
                .fold(f64::INFINITY, f64::min);
        let at = [f64::from(f.at[0]), f64::from(f.at[1]), hips_z];
        add(at, std::array::from_fn(|c| f64::from(f.joints[i * 3 + c]) / 1000.0))
    }

    #[test]
    fn the_hitter_jumps_and_meets_the_ball_with_the_hitting_hand() {
        let half = Half::of(4.0);
        let own = Hitting { reach: 2.27, jump: 0.6, run_up: 3.0, speed: 3.4, accel: 4.5, backing: BACKING, right_handed: true };
        let goal = target(Aim::Outside, half, [6.0, 8.0, 2.3], 2.43, own.reach + own.jump);
        let a = approach(half, [1.0, 5.0, 0.0], &Was { at: &|_| None, since_ms: 0, went: None }, [6.0, 8.0, 2.3], 0, &goal, &own).unwrap();
        let plan = Plan { height: 1.85, approach: &a, right_handed: true, reach: own.reach, best_jump: own.jump, set_from: [6.0, 8.0, 2.3] };
        let times: Vec<i64> = (0..200).map(|i| i * 15).collect();
        let body = hitter(&plan, &times, 4);
        let at = body.frames.iter().min_by_key(|f| (f.t_ms - a.hit_ms).abs()).unwrap();
        let hand = joint(at, 22);
        // Just under the middle of it, and a frame may be 7 ms from the hit.
        assert!(length(sub(hand, a.hit)) < 0.14, "hand {hand:?} ball {:?}", a.hit);
        assert!((f64::from(at.lift) - 0.6).abs() < 0.15, "{}", at.lift);
        // The arm nearly straight at the ball.
        let bent = {
            let (s, e, w) = (joint(at, 6), joint(at, 8), joint(at, 10));
            super::super::dot(unit(sub(s, e)), unit(sub(w, e))).clamp(-1.0, 1.0).acos().to_degrees()
        };
        assert!(bent > 145.0, "{bent}");
        // The hand is at its fastest as it meets the ball, not on the way down.
        let quickest = body
            .frames
            .windows(2)
            .map(|w| ((w[0].t_ms + w[1].t_ms) / 2, length(sub(joint(&w[1], 22), joint(&w[0], 22)))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap()
            .0;
        assert!((quickest - a.hit_ms).abs() <= 35, "fastest {} ms from the hit", quickest - a.hit_ms);
        // And it goes on through the ball: no stop at it, and nothing of the body
        // jumps from one picture to the next.
        let speeds: Vec<(i64, f64)> = body.frames.windows(2).map(|w| (w[0].t_ms - a.hit_ms, length(sub(joint(&w[1], 22), joint(&w[0], 22))) / 0.015)).collect();
        let most = speeds.iter().map(|s| s.1).fold(0.0, f64::max);
        assert!((8.0..14.0).contains(&most), "{most}");
        for s in speeds.iter().filter(|s| (-60..40).contains(&s.0)) {
            assert!(s.1 > 0.6 * most, "{} m/s {} ms from the hit, of {most}", s.1, s.0);
        }
        let mut shown = body.clone();
        rig::smooth(&mut shown, 25.0);
        for w in shown.frames.windows(3) {
            for i in [0usize, 5, 6, 11, 12, 13, 14] {
                let turn = length(sub(sub(joint(&w[2], i), joint(&w[1], i)), sub(joint(&w[1], i), joint(&w[0], i))));
                assert!(turn < 0.025, "point {i} jumps {turn} at {} from the hit", w[1].t_ms - a.hit_ms);
            }
        }
        // The run never jerks: no step of the hips is quicker than the approach.
        for w in body.frames.windows(2).filter(|w| w[1].t_ms < a.hit_ms) {
            let v = f64::from((w[1].at[0] - w[0].at[0]).hypot(w[1].at[1] - w[0].at[1])) / 0.015;
            assert!(v < 1.15 * own.speed, "{v} at {}", w[1].t_ms);
        }
        // The plant: knees opening as far as a jump like this takes, the arms
        // back past level behind before it.
        let knee = |f: &PoseFrame| {
            let (h, k, x) = (joint(f, 12), joint(f, 14), joint(f, 16));
            super::super::dot(unit(sub(h, k)), unit(sub(x, k))).clamp(-1.0, 1.0).acos().to_degrees()
        };
        let plant = || body.frames.iter().filter(|f| (a.takeoff_ms - 300..=a.takeoff_ms).contains(&f.t_ms));
        let least = plant().map(knee).fold(f64::INFINITY, f64::min);
        assert!((85.0..108.0).contains(&least), "{least}");
        let back = plant().map(|f| joint(f, 6)[2] - joint(f, 10)[2]).fold(f64::INFINITY, f64::min);
        assert!(back < 0.45, "{back}");
        // Bones keep their lengths all the way through.
        let b = Build { h: 1.85 };
        for f in &body.frames {
            let d = |i: usize, j: usize| length(sub(joint(f, i), joint(f, j)));
            for (i, j, want) in [(11, 13, b.thigh()), (13, 15, b.shin()), (6, 8, b.upper_arm()), (8, 10, b.forearm())] {
                assert!((d(i, j) - want).abs() < 0.01, "{i}-{j} at {}: {}", f.t_ms, d(i, j));
            }
        }
        // Waiting where they were before the set.
        let start = &body.frames[0];
        assert!(length(sub([f64::from(start.at[0]), f64::from(start.at[1]), 0.0], a.start)) < 0.2);
    }
}
