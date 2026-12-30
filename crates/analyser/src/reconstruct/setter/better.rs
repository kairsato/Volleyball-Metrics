//! A better set, as a body: how skilled setters move, built to the player's own
//! height. Off as soon as the pass is read, running to where the ball can be
//! met and stopped there early; hands up in the shape of the ball; a small dip
//! of the knees as it comes; the ball met above the forehead; legs and arms
//! straightening together through it; and the arms following it towards the
//! target. The angles are those measured of NCAA Division I setters (Ridgway &
//! Wilkerson; Ridgway, Hay & Gench, 1985): see DECISIONS.md, "Setter studio".

use super::super::bodies::Body;
use super::plan::Mover;
use super::rig::{self, Build, Foot, Hand, Plant, Steps, Trunk, Upper, ease, level, mix_hands, stance, towards};
use super::{UP, V3, add, cross, dot, length, lerp, scale, sub, unit};

/// A run to the setting spot.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    /// Where they were, and which way they faced, as the pass was played.
    pub from: V3,
    pub facing: V3,
    pub leave_ms: i64,
    pub arrive_ms: i64,
    /// How quickly they move.
    pub mover: Mover,
}

/// What a better set is made to fit.
pub struct Plan<'a> {
    pub height: f64,
    pub contact_ms: i64,
    /// Where the ball is met: at the height it should be, or lower when they
    /// could only be there once it had come down further.
    pub ball: V3,
    /// Which way the body faces, along the floor.
    pub facing: V3,
    /// Which way the ball leaves the hands.
    pub launch: V3,
    /// A back set: the ball goes behind.
    pub back: bool,
    /// A quick set: pushed from the elbows, which don't finish straight.
    pub quick: bool,
    /// How far the feet are off the floor around contact, for a jump set.
    pub lift: Vec<(i64, f64)>,
    /// How they got there, if they moved.
    pub run: Option<Run>,
    /// Where they go all through it, when it is their own way and not a run:
    /// where the ball is met, as it is.
    pub path: Option<&'a dyn Fn(f64) -> V3>,
}

/// The better set's body, where it stands and where it meets the ball.
pub struct Better {
    pub body: Body,
    pub place: V3,
    pub contact: V3,
}

/// One moment of the set: the knees' inside angle, the trunk's lean forward
/// and the face's turn up, in degrees, and where the hands are.
#[derive(Clone, Copy)]
struct Key {
    at: f64,
    knee: f64,
    lean: f64,
    look: f64,
    hands: Hands,
}

#[derive(Clone, Copy, PartialEq)]
enum Hands {
    /// Up early, the shape of the ball, in front of the forehead.
    Ready,
    /// Round the ball, above the forehead.
    Contact,
    /// Pushed on with the ball as it leaves.
    Release,
    /// Arms straight towards the target.
    Follow,
    /// Coming down again.
    Rest,
}

/// The set, seconds from contact. Knees: about 125° at their deepest before
/// contact, 140° at it, 160° as the ball leaves, nearly straight after. The
/// trunk upright at release, leaning back for a back set.
fn keys(back: bool) -> [Key; 8] {
    let arch = |front: f64, behind: f64| if back { behind } else { front };
    [
        Key { at: -0.9, knee: 155.0, lean: 6.0, look: 15.0, hands: Hands::Ready },
        Key { at: -0.55, knee: 150.0, lean: 8.0, look: 25.0, hands: Hands::Ready },
        Key { at: -0.2, knee: 126.0, lean: 10.0, look: 35.0, hands: Hands::Ready },
        Key { at: 0.0, knee: 140.0, lean: arch(5.0, 2.0), look: 40.0, hands: Hands::Contact },
        Key { at: 0.07, knee: 158.0, lean: arch(0.0, -10.0), look: 35.0, hands: Hands::Release },
        Key { at: 0.25, knee: 172.0, lean: arch(0.0, -15.0), look: 20.0, hands: Hands::Follow },
        Key { at: 0.55, knee: 168.0, lean: arch(2.0, -8.0), look: 10.0, hands: Hands::Follow },
        Key { at: 0.9, knee: 160.0, lean: 4.0, look: 5.0, hands: Hands::Rest },
    ]
}

/// Between two keys, eased in and out.
fn between(keys: &[Key], at: f64) -> (Key, Key, f64) {
    let last = keys.len() - 1;
    if at <= keys[0].at {
        return (keys[0], keys[0], 0.0);
    }
    if at >= keys[last].at {
        return (keys[last], keys[last], 0.0);
    }
    let i = keys.iter().rposition(|k| k.at <= at).unwrap_or(0).min(last - 1);
    let (a, b) = (keys[i], keys[i + 1]);
    (a, b, ease((at - a.at) / (b.at - a.at)))
}

/// Where the ball should be met, for a body whose forehead is at `forehead`:
/// about a third of a metre from it, 55-60° above it in front, more overhead
/// for a back set.
/// `low` of the way down to the lowest, it is nearer the forehead.
fn meeting(build: &Build, upper: &Upper, back: bool, low: f64) -> V3 {
    let rise = if back { 70f64 } else { 58.0 }.to_radians();
    let out = add(scale(upper.facing, rise.cos()), scale(UP, rise.sin()));
    add(upper.forehead, scale(out, (0.183 - 0.07 * low) * build.h))
}

/// Both hands round a point: knuckles either side, wrists bent back under the
/// ball, elbows out; straightening along the arm as they reach.
fn both(build: &Build, upper: &Upper, at: V3) -> [Hand; 2] {
    let h = build.h;
    let (f, r) = (upper.facing, upper.right);
    let straight = ((length(sub(at, upper.shoulders)) / build.arm() - 0.6) / 0.35).clamp(0.0, 1.0);
    [-1.0, 1.0].map(|s| {
        let inward = scale(r, -s);
        let knuckle = add(at, scale(r, s * 0.042 * h));
        let cupped = unit(add(scale(UP, 0.85), add(scale(f, -0.3), scale(inward, 0.25))));
        let along = unit(sub(knuckle, upper.shoulders));
        Hand {
            knuckle,
            axis: unit(lerp(cupped, along, straight)),
            elbow: add(scale(r, s), add(scale(f, 0.3), scale(UP, -0.4))),
        }
    })
}

/// Arms swinging as they run: each hand forward as the other side's foot is.
pub(super) fn running(build: &Build, upper: &Upper, hips: V3, feet: &[Foot; 2]) -> [Hand; 2] {
    let (f, r) = (upper.facing, upper.right);
    [(-1.0, 0usize), (1.0, 1usize)].map(|(s, i)| {
        let other = feet[1 - i].ankle;
        let swing = (dot(sub(other, hips), f) * 0.9).clamp(-0.3, 0.3);
        let shoulder = upper.sides[i];
        let knuckle = add(shoulder, add(scale(UP, -0.5 * build.arm()), add(scale(f, 0.12 + swing), scale(r, s * 0.04))));
        Hand {
            knuckle,
            axis: unit(add(scale(UP, -0.4), f)),
            elbow: add(scale(f, -1.0), scale(r, s * 0.4)),
        }
    })
}

/// How far the knees bend to get under the lowest ball that can still be set
/// overhead.
const KNEE_LOWEST: f64 = 88.0;

/// How the ball is set: behind them or in front, quick or not, and how far
/// down to the lowest it has come, from 0 to 1.
#[derive(Clone, Copy)]
struct Way {
    back: bool,
    quick: bool,
    low: f64,
}

/// The set's pose at `at` seconds from contact, stood over `place`.
fn set_pose(build: &Build, place: V3, facing: V3, lift: f64, at: f64, how: Way, launch: V3) -> (Trunk, [Foot; 2], [Hand; 2]) {
    let keys = keys(how.back);
    let (a, b, k) = between(&keys, at);
    let mix = |x: f64, y: f64| x + (y - x) * k;
    // Down under a low ball, and up through it.
    let under = how.low * ease((at + 0.5) / 0.35) * (1.0 - ease(at / 0.3));
    let knee = mix(a.knee, b.knee);
    let knee = (knee + (KNEE_LOWEST - knee).min(0.0) * under).max(if lift > 0.08 { 168.0 } else { 0.0 });
    let feet = stance(build, place, facing, 1.0, lift);
    let apart = 0.05 * build.h;
    let trunk = Trunk {
        hips: [place[0], place[1], build.hips_over(knee, apart) + lift],
        facing,
        lean: mix(a.lean, b.lean).to_radians(),
        look: mix(a.look, b.look).to_radians(),
        twist: 0.0,
        tilt: 0.0,
    };
    let upper = rig::upper(build, &trunk);
    let target = |hands: Hands| hand_place(build, &upper, hands, how, launch);
    let hands = mix_hands(both(build, &upper, target(a.hands)), both(build, &upper, target(b.hands)), k);
    (trunk, feet, hands)
}

/// How far out the arms finish on a quick set, of their length: elbows still
/// about 55 degrees short of straight.
const QUICK_REACH: f64 = 0.9;

/// Where the hands go, given where the head and shoulders are just then.
fn hand_place(build: &Build, upper: &Upper, hands: Hands, how: Way, launch: V3) -> V3 {
    let h = build.h;
    let held = sub(meeting(build, upper, how.back, how.low), [0.0, 0.0, 0.14]);
    match hands {
        Hands::Ready => add(upper.forehead, add(scale(upper.facing, 0.06 * h), scale(UP, 0.07 * h))),
        Hands::Contact => held,
        Hands::Release => add(held, scale(launch, 0.22)),
        Hands::Follow => add(upper.shoulders, scale(unit(add(launch, scale(UP, 0.3))), if how.quick { QUICK_REACH } else { 0.98 } * build.arm())),
        Hands::Rest => add(upper.shoulders, add(scale(upper.facing, 0.1 * h), scale(UP, -0.12 * h))),
    }
}

fn met_at(build: &Build, facing: V3, how: Way) -> V3 {
    let (trunk, _, _) = set_pose(build, [0.0; 3], facing, 0.0, 0.0, how, UP);
    meeting(build, &rig::upper(build, &trunk), how.back, how.low)
}

/// Where the ball is best met from where the feet stand, for a setter of
/// `height` facing `facing`.
pub fn reach(height: f64, facing: V3, back: bool) -> V3 {
    met_at(&Build { h: height.clamp(1.4, 2.2) }, level(facing), Way { back, quick: false, low: 0.0 })
}

/// How much lower than that it can be set overhead, bent right down under it.
pub fn give(height: f64, back: bool) -> f64 {
    let build = Build { h: height.clamp(1.4, 2.2) };
    let at = |low: f64| met_at(&build, [0.0, 1.0, 0.0], Way { back, quick: false, low })[2];
    at(0.0) - at(1.0)
}

/// The steps of a run from `run.from` to `place`, ending stood still facing
/// `facing`. Short moves are shuffled facing the end; longer ones run.
fn steps(build: &Build, run: &Run, place: V3, facing: V3, along: &dyn Fn(f64) -> V3, heading: &dyn Fn(f64) -> V3) -> Steps {
    let first = stance(build, run.from, run.facing, 0.5, 0.0);
    let last = stance(build, place, facing, 1.0, 0.0);
    let mut out = Steps {
        feet: [0, 1].map(|i| vec![Plant { t_ms: f64::NEG_INFINITY, at: first[i].ankle, way: first[i].way }]),
        arc: 0.12,
    };
    let (leave, arrive) = (run.leave_ms as f64, run.arrive_ms as f64);
    let d = length(sub(place, run.from));
    let way = unit(sub(place, run.from));
    let right = cross(heading(leave), UP);
    let mut side = usize::from(dot(way, right) > 0.0);
    let mut t = leave + 120.0;
    let mut planted = None;
    if d >= 0.35 {
        while t < arrive - 200.0 {
            let ahead = heading(t);
            let r = cross(ahead, UP);
            let s = if side == 0 { -1.0 } else { 1.0 };
            let at = add(along(t + 60.0), scale(r, s * 0.1));
            out.feet[side].push(Plant { t_ms: t, at: [at[0], at[1], 0.09], way: ahead });
            planted = Some(side);
            side = 1 - side;
            t += 280.0;
        }
    }
    // Stood still: the foot that has waited longest goes first.
    let then = planted.map_or(0, |s| 1 - s);
    let close = (arrive - 130.0).max(t - 140.0).max(leave + 60.0);
    out.feet[then].push(Plant { t_ms: close, at: last[then].ankle, way: last[then].way });
    out.feet[1 - then].push(Plant { t_ms: close.max(arrive - 1.0) + 1.0, at: last[1 - then].ankle, way: last[1 - then].way });
    out
}

/// The better set at each of `times`.
pub fn better(plan: &Plan, times: &[i64], person: u16) -> Better {
    let build = Build { h: plan.height.clamp(1.4, 2.2) };
    let launch = unit(plan.launch);
    let facing = level(plan.facing);
    let how = {
        let at = |low: f64| met_at(&build, facing, Way { back: plan.back, quick: plan.quick, low });
        // As far down as it takes to be under the ball.
        let (mut a, mut b) = (0.0, 1.0);
        if plan.ball[2] >= at(0.0)[2] - 0.005 || !plan.lift.is_empty() {
            b = 0.0;
        } else {
            for _ in 0..30 {
                let mid = (a + b) / 2.0;
                if at(mid)[2] > plan.ball[2] { a = mid } else { b = mid }
            }
        }
        Way { back: plan.back, quick: plan.quick, low: b }
    };
    let lift = |t: i64| -> f64 {
        let i = plan.lift.partition_point(|l| l.0 <= t);
        match (i.checked_sub(1).map(|j| plan.lift[j]), plan.lift.get(i)) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (t - a.0) as f64 / (b.0 - a.0).max(1) as f64,
            (Some(a), None) | (None, Some(&a)) => a.1,
            _ => 0.0,
        }
    };

    // Stood so that the ball is met where it is to be, across the floor.
    let met = met_at(&build, facing, how);
    let place = [plan.ball[0] - met[0], plan.ball[1] - met[1], 0.0];
    let contact = add(place, [met[0], met[1], met[2] + lift(plan.contact_ms)]);

    // The run there.
    let run = plan.run.filter(|r| r.arrive_ms > r.leave_ms);
    let d = run.map_or(0.0, |r| length(sub(place, [r.from[0], r.from[1], 0.0])));
    let along = |t: f64| -> V3 {
        let Some(r) = run else { return place };
        // The run, fitted to the time it is given.
        let share = (t - r.leave_ms as f64) / (r.arrive_ms - r.leave_ms) as f64;
        let s = r.mover.along(d, share * r.mover.time(d));
        lerp([r.from[0], r.from[1], 0.0], place, if d > 1e-6 { s / d } else { 1.0 })
    };
    let heading = |t: f64| -> V3 {
        let Some(r) = run else { return facing };
        let (leave, arrive) = (r.leave_ms as f64, r.arrive_ms as f64);
        let start = towards(r.facing, facing, ease((t - leave) / 300.0));
        if d < 2.0 {
            return start;
        }
        let way = level(sub(place, r.from));
        let into = towards(r.facing, way, ease((t - leave) / 200.0));
        let out = ease((t - (arrive - 400.0)) / 400.0);
        towards(into, facing, out)
    };
    let feet = run.map(|r| steps(&build, &r, place, facing, &along, &heading));
    let span = times.first().zip(times.last()).map_or((0.0, 0.0), |(a, b)| (*a as f64, *b as f64));
    let led = plan.path.map(|path| (path, rig::follow(&build, path, facing, span.0, span.1)));

    let frames = times
        .iter()
        .map(|&t| {
            let at = (t - plan.contact_ms) as f64 / 1000.0;
            let up = lift(t);
            if let Some((path, steps)) = &led {
                let tf = t as f64;
                let (trunk, stood, hands) = set_pose(&build, path(tf), facing, up, at, how, launch);
                let now = [0, 1].map(|i| {
                    let mut foot = steps.at(i, tf).unwrap_or(stood[i]);
                    foot.ankle[2] += up;
                    foot
                });
                return rig::frame(t, &rig::solve(&build, &trunk, now, &|_: &Upper| hands));
            }
            let (trunk, mut stood, hands) = set_pose(&build, place, facing, up, at, how, launch);
            let p = match (run, &feet) {
                (Some(r), Some(steps)) if t < r.arrive_ms => {
                    let tf = t as f64;
                    let now = [0, 1].map(|i| steps.at(i, tf).unwrap_or(stood[i]));
                    let moving = tf >= r.leave_ms as f64;
                    let ground = if moving { along(tf) } else { [r.from[0], r.from[1], 0.0] };
                    let ahead = if moving { heading(tf) } else { level(r.facing) };
                    let speed = (length(sub(along(tf + 50.0), along(tf - 50.0))) / 0.1).min(5.0);
                    let bob = 0.02 * (std::f64::consts::PI * (tf - r.leave_ms as f64) / 280.0).sin().abs();
                    let run_trunk = Trunk {
                        hips: [ground[0], ground[1], build.hips_over(150.0 - 4.0 * speed, 0.05 * build.h) - bob],
                        facing: ahead,
                        lean: (0.06 + 0.05 * speed).min(0.3),
                        look: 0.25,
                        twist: 0.0,
                        tilt: 0.0,
                    };
                    // The last quarter of a second: settling into the set.
                    let k = ease((tf - (r.arrive_ms as f64 - 250.0)) / 250.0);
                    let blended = Trunk {
                        hips: lerp(run_trunk.hips, trunk.hips, k),
                        facing: towards(run_trunk.facing, trunk.facing, k),
                        lean: run_trunk.lean + (trunk.lean - run_trunk.lean) * k,
                        look: run_trunk.look + (trunk.look - run_trunk.look) * k,
                        twist: 0.0,
                        tilt: 0.0,
                    };
                    stood = now;
                    let hips = blended.hips;
                    rig::solve(&build, &blended, stood, &|u: &Upper| {
                        let swinging = running(&build, u, hips, &now);
                        if moving {
                            mix_hands(swinging, hands, k)
                        } else {
                            let rest = both(&build, u, hand_place(&build, u, Hands::Rest, how, launch));
                            mix_hands(rest, hands, k)
                        }
                    })
                }
                _ => rig::solve(&build, &trunk, stood, &|_: &Upper| hands),
            };
            rig::frame(t, &p)
        })
        .collect();
    Better {
        body: rig::body(person, &build, frames),
        place,
        contact,
    }
}

#[cfg(test)]
mod tests {
    use super::super::PoseFrame;
    use super::*;

    fn joint(f: &PoseFrame, i: usize) -> V3 {
        std::array::from_fn(|c| f64::from(f.joints[i * 3 + c]) / 1000.0)
    }

    fn angle(a: V3, b: V3, c: V3) -> f64 {
        let (u, v) = (unit(sub(a, b)), unit(sub(c, b)));
        dot(u, v).clamp(-1.0, 1.0).acos().to_degrees()
    }

    fn plan(run: Option<Run>) -> Plan<'static> {
        Plan {
            height: 1.8,
            contact_ms: 10_000,
            ball: [6.0, 8.3, 2.4],
            facing: [-1.0, 0.0, 0.0],
            launch: unit([-0.5, 0.0, 0.85]),
            back: false,
            quick: false,
            lift: Vec::new(),
            run,
            path: None,
        }
    }

    #[test]
    fn the_better_set_keeps_its_bones_and_meets_the_ball() {
        let run = Run { from: [7.5, 5.5, 0.0], facing: [0.0, 1.0, 0.0], leave_ms: 8_600, arrive_ms: 9_500, mover: super::super::plan::SETTER };
        for run in [None, Some(run)] {
            let times: Vec<i64> = (0..=160).map(|i| 8_200 + i * 18).collect();
            let made = better(&plan(run), &times, 7);
            let b = Build { h: 1.8 };
            for f in &made.body.frames {
                let d = |i: usize, j: usize| length(sub(joint(f, i), joint(f, j)));
                for (i, j, want) in [
                    (11, 13, b.thigh()),
                    (13, 15, b.shin()),
                    (5, 7, b.upper_arm()),
                    (7, 9, b.forearm()),
                    (6, 8, b.upper_arm()),
                    (8, 10, b.forearm()),
                ] {
                    assert!((d(i, j) - want).abs() < 0.01, "{i}-{j} at {}: {}", f.t_ms, d(i, j));
                }
            }
            // The ball is met where it was across the floor, above the head.
            assert!((made.contact[0] - 6.0).abs() < 1e-6 && (made.contact[1] - 8.3).abs() < 1e-6);
            let at = made.body.frames.iter().min_by_key(|f| (f.t_ms - 10_000).abs()).unwrap();
            let nose = joint(at, 0)[2];
            let hands = (joint(at, 21)[2] + joint(at, 22)[2]) / 2.0;
            assert!(hands > nose + 0.1, "hands {hands} nose {nose}");
        }
    }

    #[test]
    fn the_runner_starts_where_they_were_and_stops_at_the_spot() {
        let run = Run { from: [7.5, 5.5, 0.0], facing: [0.0, 1.0, 0.0], leave_ms: 8_600, arrive_ms: 9_500, mover: super::super::plan::SETTER };
        let made = better(&plan(Some(run)), &[8_400, 9_050, 9_600], 7);
        let at = |f: &PoseFrame| [f64::from(f.at[0]), f64::from(f.at[1]), 0.0];
        assert!(length(sub(at(&made.body.frames[0]), run.from)) < 0.15);
        let middle = at(&made.body.frames[1]);
        assert!(length(sub(middle, run.from)) > 0.5 && length(sub(middle, made.place)) > 0.3);
        assert!(length(sub(at(&made.body.frames[2]), made.place)) < 0.1);
    }

    #[test]
    fn the_knees_dip_before_contact_and_straighten_after() {
        let times = [9_800, 10_000, 10_250];
        let made = better(&plan(None), &times, 7);
        let knee = |f: &PoseFrame| angle(joint(f, 11), joint(f, 13), joint(f, 15));
        let [dip, contact, after] = [0, 1, 2].map(|i| knee(&made.body.frames[i]));
        assert!(dip < contact && contact < after, "{dip} {contact} {after}");
        assert!((115.0..135.0).contains(&dip), "{dip}");
        assert!(after > 165.0, "{after}");
        // Arms straight along the set by the follow-through.
        let f = &made.body.frames[2];
        let elbow = angle(joint(f, 5), joint(f, 7), joint(f, 9));
        assert!(elbow > 165.0, "{elbow}");
    }

    /// The angle at the shoulder between the trunk, down to the hips, and the
    /// upper arm.
    fn shoulder(f: &PoseFrame) -> f64 {
        angle(joint(f, 12), joint(f, 6), joint(f, 8))
    }

    #[test]
    fn the_ball_is_met_as_skilled_setters_meet_it() {
        // A little over their own height up; the arms further back for a back set.
        let up = reach(1.8, [0.0, 1.0, 0.0], false)[2] / 1.8;
        assert!((1.06..1.2).contains(&up), "{up}");
        let front = shoulder(&better(&plan(None), &[10_000], 7).body.frames[0]);
        let behind = shoulder(&better(&Plan { back: true, ..plan(None) }, &[10_000], 7).body.frames[0]);
        assert!((105.0..150.0).contains(&front) && behind > front, "{front} {behind}");
    }

    #[test]
    fn a_quick_set_is_pushed_from_the_elbows_and_doesnt_finish_straight() {
        let made = better(&Plan { quick: true, ..plan(None) }, &[10_250], 7);
        let f = &made.body.frames[0];
        let elbow = angle(joint(f, 5), joint(f, 7), joint(f, 9));
        assert!((105.0..150.0).contains(&elbow), "{elbow}");
    }

    #[test]
    fn a_ball_that_has_come_lower_is_met_lower_from_bent_knees() {
        let best = reach(1.8, [0.0, 1.0, 0.0], false)[2];
        let give = give(1.8, false);
        assert!((0.2..0.5).contains(&give), "{give}");
        for down in [0.0, 0.15, give] {
            let made = better(&Plan { ball: [6.0, 8.3, best - down], ..plan(None) }, &[10_000, 10_300], 7);
            assert!((made.contact[2] - (best - down)).abs() < 0.01, "{down}: {}", made.contact[2]);
            let knee = |i: usize| angle(joint(&made.body.frames[i], 11), joint(&made.body.frames[i], 13), joint(&made.body.frames[i], 15));
            assert!(knee(0) > 80.0 && knee(1) > 160.0, "{down}: {} {}", knee(0), knee(1));
            assert!(down < 0.1 || knee(0) < 125.0, "{down}: {}", knee(0));
        }
    }
}
