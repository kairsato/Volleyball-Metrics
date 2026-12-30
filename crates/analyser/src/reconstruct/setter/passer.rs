//! A better receive, as a body: in a low ready stance as the ball is struck,
//! off a quarter of a second later, shuffling or running to where the ball can
//! be met, stopped there early, knees bent and arms straight and together in
//! front; the ball met on the forearms a few centimetres above the wrists, the
//! legs already straightening through it and the platform held towards the
//! target. The angles are those measured of NCAA Division I players passing
//! (Ridgway & Hamilton), start, contact and end: knees 135, 147 and 159
//! degrees, the trunk 29, 20 and 20 forward, the upper arms 9, 51 and 86 from
//! hanging, so never past level; the ball about 7 cm up the forearm, sent about
//! 64° up. A ball that has come lower is met lower, by the legs first. See
//! DECISIONS.md, "Predictive insights".

use super::super::bodies::Body;
use super::plan::Mover;
use super::rig::{self, Build, Hand, Plant, Steps, Trunk, Upper, ease, level, stance, towards};
use super::{UP, V3, add, cross, dot, length, lerp, scale, sub, unit};

/// What a better receive is made to fit.
pub struct Plan<'a> {
    pub height: f64,
    /// Where they stood and which way they faced as the ball was struck.
    pub from: V3,
    pub from_facing: V3,
    /// How quickly they move.
    pub mover: Mover,
    pub leave_ms: i64,
    pub arrive_ms: i64,
    pub contact_ms: i64,
    /// Where the ball is met.
    pub ball: V3,
    /// Which way the body faces as it meets it.
    pub facing: V3,
    /// Where they go all through it, when it is their own way and not a run,
    /// and they meet the ball from where that has them.
    pub path: Option<&'a dyn Fn(f64) -> V3>,
    /// Where the pass goes.
    pub target: V3,
}

/// The knees' inside angle, in degrees: starting to pass, as the ball is met,
/// and at the end.
const KNEE: [f64; 3] = [135.0, 147.0, 159.0];
/// The trunk's lean forward, in radians, at the same.
const LEAN: [f64; 3] = [0.5, 0.35, 0.35];
/// How far below level the arms point as the ball is met and at the end.
const ARMS_DOWN: f64 = 0.685;
const ARMS_END: f64 = 0.075;
/// As low as a ball can be met standing: how far the knees then bend, the trunk
/// leans and the arms point down.
const LOWEST: (f64, f64, f64) = (72.0, 0.85, 1.05);
/// As high as a ball can be met on the forearms: the same, stood nearly up with
/// the arms not far off level.
const HIGHEST: (f64, f64, f64) = (160.0, 0.12, 0.1);
/// Where on the forearm the ball is met, back from the wrist.
const ON_FOREARM: f64 = 0.07;

/// The knees, the trunk's lean and the arms as the ball is met, `low` of the
/// way down from the best height to the lowest, or up to the highest when it is
/// less than nought.
fn posture(low: f64) -> (f64, f64, f64) {
    let (end, k) = if low < 0.0 { (HIGHEST, -low) } else { (LOWEST, low) };
    (KNEE[1] + (end.0 - KNEE[1]) * k, LEAN[1] + (end.1 - LEAN[1]) * k, ARMS_DOWN + (end.2 - ARMS_DOWN) * k)
}

/// The way the arms point as the ball is met.
fn arms_way(u: &Upper, low: f64) -> V3 {
    let down = posture(low).2;
    unit(sub(scale(u.facing, down.cos()), scale(UP, down.sin())))
}

/// Where the middle of the ball is as it meets the forearms.
fn meeting(build: &Build, u: &Upper, low: f64) -> V3 {
    let on = add(u.shoulders, scale(arms_way(u, low), build.upper_arm() + build.forearm() - ON_FOREARM));
    add(on, [0.0, 0.0, 0.1])
}

fn trunk_at(build: &Build, place: V3, facing: V3, knee: f64, lean: f64) -> Trunk {
    Trunk {
        hips: [place[0], place[1], build.hips_over(knee, 0.07 * build.h)],
        facing,
        lean,
        look: 0.15,
        twist: 0.0,
        tilt: 0.0,
    }
}

/// Where the ball is met from where the feet stand (see `posture`).
fn met_at(build: &Build, facing: V3, low: f64) -> V3 {
    let (knee, lean, _) = posture(low);
    let trunk = trunk_at(build, [0.0; 3], facing, knee, lean);
    meeting(build, &rig::upper(build, &trunk), low)
}

/// How far down they have to go to meet a ball `z` up, from 0 to 1, or up, to -1.
fn lowness(build: &Build, z: f64) -> f64 {
    let (mut a, mut b) = (-1.0, 1.0);
    if z >= met_at(build, [0.0, 1.0, 0.0], a)[2] {
        return a;
    }
    for _ in 0..30 {
        let mid = (a + b) / 2.0;
        if met_at(build, [0.0, 1.0, 0.0], mid)[2] > z { a = mid } else { b = mid }
    }
    b
}

/// Where the ball is best met from where the feet stand, for a passer of
/// `height` facing `facing`: in front, a little above the waist.
#[cfg(test)]
pub fn reach(height: f64, facing: V3) -> V3 {
    met_at(&Build { h: height.clamp(1.4, 2.2) }, level(facing), 0.0)
}

/// Where a ball `z` up is met from where the feet stand, as near that high as
/// it can be on the forearms.
pub fn reach_at(height: f64, facing: V3, z: f64) -> V3 {
    let build = Build { h: height.clamp(1.4, 2.2) };
    met_at(&build, level(facing), lowness(&build, z))
}

/// The highest a ball is played on the forearms; above it, the hands.
pub fn highest(height: f64) -> f64 {
    met_at(&Build { h: height.clamp(1.4, 2.2) }, [0.0, 1.0, 0.0], -1.0)[2]
}

/// Hands low in front, apart, ready to come together.
fn ready(build: &Build, u: &Upper) -> [Hand; 2] {
    let (f, r) = (u.facing, u.right);
    [(-1.0, 0usize), (1.0, 1usize)].map(|(s, i)| Hand {
        knuckle: add(u.sides[i], add(scale(UP, -0.5 * build.arm()), add(scale(f, 0.3), scale(r, -s * 0.04)))),
        axis: unit(add(f, scale(UP, -0.4))),
        elbow: add(scale(f, -0.5), scale(r, s)),
    })
}

/// Arms straight and together along `way`, the hands joined.
fn platform(build: &Build, u: &Upper, way: V3) -> [Hand; 2] {
    let joined = add(u.shoulders, scale(unit(way), build.arm()));
    [(-1.0, 0usize), (1.0, 1usize)].map(|(s, _)| Hand {
        knuckle: add(joined, scale(u.right, s * 0.015)),
        axis: unit(way),
        elbow: add(scale(UP, -0.6), scale(u.right, s)),
    })
}

fn mix(a: [Hand; 2], b: [Hand; 2], k: f64) -> [Hand; 2] {
    rig::mix_hands(a, b, k)
}

/// The better receive at each of `times`.
pub fn passer(plan: &Plan, times: &[i64], person: u16) -> (Body, V3) {
    let build = Build { h: plan.height.clamp(1.4, 2.2) };
    let facing = level(plan.facing);
    let low = lowness(&build, plan.ball[2]);
    let met = met_at(&build, facing, low);
    let place = plan.path.map_or([plan.ball[0] - met[0], plan.ball[1] - met[1], 0.0], |path| path(plan.contact_ms as f64));
    let from = [plan.from[0], plan.from[1], 0.0];
    let d = length(sub(place, from));
    let (leave, arrive, contact) = (plan.leave_ms as f64, plan.arrive_ms.max(plan.leave_ms) as f64, plan.contact_ms as f64);
    let moves = plan.path.is_none() && d >= 0.25 && arrive > leave;
    let along = |t: f64| -> V3 {
        if let Some(path) = plan.path {
            return path(t);
        }
        if !moves {
            return place;
        }
        let share = ((t - leave) / (arrive - leave)).clamp(0.0, 1.0);
        lerp(from, place, plan.mover.along(d, share * plan.mover.time(d)) / d)
    };
    let way = if d > 1e-6 { level(sub(place, from)) } else { facing };
    let heading = |t: f64| -> V3 {
        let start = towards(plan.from_facing, facing, ease((t - (leave - 250.0)) / 550.0));
        if !moves || d < 2.5 {
            return start;
        }
        let into = towards(start, way, ease((t - leave) / 200.0));
        towards(into, facing, ease((t - (arrive - 400.0)) / 400.0))
    };

    // The feet: stood, then steps along the way, then set wide.
    let first = stance(&build, from, plan.from_facing, 0.5, 0.0);
    let last = stance(&build, place, facing, 1.0, 0.0);
    let mut steps = Steps {
        feet: [0, 1].map(|i| vec![Plant { t_ms: f64::NEG_INFINITY, at: first[i].ankle, way: first[i].way }]),
        arc: 0.08,
    };
    let mut side = 0usize;
    let mut planted = None;
    if moves {
        let mut t = leave + 100.0;
        while t < arrive - 180.0 {
            let ahead = heading(t);
            let r = cross(ahead, UP);
            let s = if side == 0 { -1.0 } else { 1.0 };
            let at = add(along(t + 60.0), scale(r, s * 0.16));
            steps.feet[side].push(Plant { t_ms: t, at: [at[0], at[1], 0.09], way: ahead });
            planted = Some(side);
            side = 1 - side;
            t += 250.0;
        }
    }
    let then = planted.map_or(0, |s| 1 - s);
    let close = (arrive - 120.0).max(leave + 60.0);
    steps.feet[then].push(Plant { t_ms: close, at: last[then].ankle, way: last[then].way });
    steps.feet[1 - then].push(Plant { t_ms: close + 90.0, at: last[1 - then].ankle, way: last[1 - then].way });

    if let Some(path) = plan.path {
        let (a, b) = times.first().zip(times.last()).map_or((leave, contact), |(a, b)| (*a as f64, *b as f64));
        steps = rig::follow(&build, path, facing, a, b);
    }

    let toward = level(sub(plan.target, place));
    let frames = times
        .iter()
        .map(|&ms| {
            let t = ms as f64;
            let feet = [0, 1].map(|i| steps.at(i, t).unwrap_or(first[i]));
            let ground = if t < leave && plan.path.is_none() { from } else { along(t) };
            let ahead = if t < arrive { heading(t) } else { facing };
            // Low as they go and wait; the legs start up before the ball and
            // carry on through it. Down for a low ball, and up from it.
            let down = low.max(0.0) * ease((t - (contact - 400.0)) / 300.0);
            let into = ease((t - (contact - 220.0)) / 220.0);
            let through = ease((t - contact) / 280.0);
            let rest = ease((t - (contact + 500.0)) / 400.0);
            let past = |v: [f64; 3], lowest: f64, meet: f64, end: f64| {
                let start = v[0] + (lowest - v[0]) * down;
                start + (meet - start) * into + (end - meet) * through
            };
            let (knee, lean, _) = posture(low);
            let knee = past(KNEE, LOWEST.0, knee, KNEE[2].max(knee + 6.0)) - 7.0 * rest;
            let lean = past(LEAN, LOWEST.1, lean, LEAN[2].min(lean)) - 0.1 * rest;
            let trunk = Trunk {
                hips: [ground[0], ground[1], build.hips_over(knee, 0.07 * build.h)],
                facing: ahead,
                lean,
                look: 0.15,
                twist: 0.0,
                tilt: 0.0,
            };
            let hands = |u: &Upper| -> [Hand; 2] {
                let rest = ready(&build, u);
                // Joined low, up to the ball and on just short of level, by the
                // shoulders alone and slowly: the legs do the lifting.
                let joined = platform(&build, u, unit(sub(scale(u.facing, 0.5), UP)));
                // Out to the ball where it is met.
                let to = sub(sub(plan.ball, [0.0, 0.0, 0.1]), u.shoulders);
                let straight = arms_way(u, low);
                let meet = platform(&build, u, if plan.path.is_some() && dot(unit(to), straight) > 0.5 { to } else { straight });
                let follow = platform(&build, u, add(scale(level(add(u.facing, toward)), ARMS_END.cos()), scale(UP, -ARMS_END.sin())));
                if t < contact - 260.0 {
                    mix(rest, joined, ease((t - (contact - 520.0)) / 240.0))
                } else if t < contact {
                    mix(joined, meet, ease((t - (contact - 260.0)) / 240.0))
                } else if t < contact + 450.0 {
                    mix(meet, follow, ease((t - contact) / 280.0))
                } else {
                    mix(follow, rest, ease((t - (contact + 450.0)) / 400.0))
                }
            };
            rig::frame(ms, &rig::solve(&build, &trunk, feet, &hands))
        })
        .collect();
    (rig::body(person, &build, frames), place)
}

/// Someone who hasn't been read, stood where they were in a ready stance: low
/// with the hands in front, or at the net with the hands up to block.
pub fn waiting(person: u16, height: f64, at: V3, facing: V3, blocking: bool, times: &[i64]) -> Body {
    let build = Build { h: height.clamp(1.4, 2.2) };
    let facing = level(facing);
    let trunk = if blocking { trunk_at(&build, at, facing, 155.0, 0.08) } else { trunk_at(&build, at, facing, KNEE[0], LEAN[0]) };
    let hands = |u: &Upper| -> [Hand; 2] {
        if !blocking {
            return ready(&build, u);
        }
        [(-1.0, 0usize), (1.0, 1usize)].map(|(s, i)| Hand {
            knuckle: add(u.sides[i], add(scale(UP, 0.62 * build.arm()), add(scale(u.facing, 0.22), scale(u.right, s * 0.05)))),
            axis: unit(add(UP, scale(u.facing, 0.2))),
            elbow: add(scale(UP, -0.8), scale(u.right, s * 0.6)),
        })
    };
    let pose = rig::solve(&build, &trunk, stance(&build, at, facing, 0.6, 0.0), &hands);
    rig::body(person, &build, times.iter().map(|&t| rig::frame(t, &pose)).collect())
}

#[cfg(test)]
mod tests {
    use super::super::PoseFrame;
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
    fn the_passer_runs_to_the_ball_and_meets_it_on_the_forearms() {
        let best = reach(1.8, [0.0, 1.0, 0.0])[2];
        assert!((1.0..1.2).contains(&best), "{best}");
        // At its best height, and as it has come lower.
        for z in [best, 0.8, 0.6] {
            meets(z);
        }
        // Or higher than that, up to about the shoulders, stood up more.
        let high = highest(1.8);
        assert!((1.3..1.55).contains(&high), "{high}");
        for z in [0.8, 1.0, 1.25, high] {
            assert!((reach_at(1.8, [0.0, 1.0, 0.0], z)[2] - z).abs() < 0.01, "{z}");
        }
        // The lowest is about the knees, whatever is asked.
        assert!((0.45..0.75).contains(&reach_at(1.8, [0.0, 1.0, 0.0], 0.3)[2]));
        meets(1.3);
    }

    fn meets(z: f64) {
        let plan = Plan {
            height: 1.8,
            from: [3.0, 2.0, 0.0],
            from_facing: [0.0, 1.0, 0.0],
            mover: super::super::plan::PASSER,
            leave_ms: 250,
            arrive_ms: 900,
            contact_ms: 1200,
            ball: [4.5, 3.5, z],
            facing: [0.0, 1.0, 0.0],
            path: None,
            target: [6.0, 8.0, 0.0],
        };
        let times: Vec<i64> = (0..100).map(|i| i * 17).collect();
        let (body, place) = passer(&plan, &times, 3);
        let at = body.frames.iter().min_by_key(|f| (f.t_ms - 1200).abs()).unwrap();
        // The ball is met between the forearms, in front at about the waist.
        let forearms = scale(add(add(joint(at, 7), joint(at, 9)), add(joint(at, 8), joint(at, 10))), 0.25);
        assert!(length(sub(forearms, sub(plan.ball, [0.0, 0.0, 0.1]))) < 0.22, "{z}: {forearms:?}");
        let wrists = length(sub(joint(at, 9), joint(at, 10)));
        assert!(wrists < 0.15, "{wrists}");
        let knee = |t: i64| {
            let f = body.frames.iter().min_by_key(|f| (f.t_ms - t).abs()).unwrap();
            let (h, k, a) = (joint(f, 12), joint(f, 14), joint(f, 16));
            super::super::dot(unit(sub(h, k)), unit(sub(a, k))).clamp(-1.0, 1.0).acos().to_degrees()
        };
        // The legs open through the ball, and are lower for a lower one.
        assert!(knee(1200) > knee(1050) - 1.0 && knee(1450) > knee(1200) + 4.0, "{z}: {} {} {}", knee(1050), knee(1200), knee(1450));
        if z > 1.0 && z < 1.2 {
            assert!((knee(1200) - 147.0).abs() < 8.0, "{}", knee(1200));
        }
        // The arms never swing past level.
        let up = body.frames.iter().filter(|f| f.t_ms > 1200).map(|f| joint(f, 9)[2] - joint(f, 5)[2]).fold(f64::NEG_INFINITY, f64::max);
        assert!(up < 0.03, "{up}");
        // Stood still where it is met, from where they started.
        let first = &body.frames[0];
        assert!(length(sub([f64::from(first.at[0]), f64::from(first.at[1]), 0.0], plan.from)) < 0.15);
        assert!(length(sub([f64::from(at.at[0]), f64::from(at.at[1]), 0.0], place)) < 0.1);
        let b = Build { h: 1.8 };
        for f in &body.frames {
            let d = |i: usize, j: usize| length(sub(joint(f, i), joint(f, j)));
            for (i, j, want) in [(11, 13, b.thigh()), (13, 15, b.shin()), (5, 7, b.upper_arm())] {
                assert!((d(i, j) - want).abs() < 0.01, "{i}-{j} at {}: {}", f.t_ms, d(i, j));
            }
        }
    }
}
