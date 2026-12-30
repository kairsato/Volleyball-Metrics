//! The play a set was part of, for Predictive insights: the ball struck over
//! the net, received, set and attacked. Each touch is held against a better
//! one worked out from the touch before it as it really was: where the
//! receiver could best have met this serve or attack from where they stood,
//! where the setter could best have met this pass, and where the hitter could
//! best have hit this set from, with the open court past the other side's
//! players and block from there. See DECISIONS.md, "Predictive insights".

use anyhow::Result;
use serde::Serialize;
use ts_rs::TS;
use vball_events::touch::Action;
use vball_stats::technique::{Check, Verdict};
use vball_store::Library;

use super::aim::{Half, flight};
use super::cast::{self, OnCourt};
use super::court::{self, Placed, Zones};
use super::athlete::{self, Trait};
use super::plan::{self, REACTION_S, Reach, SETTLED_S};
use super::{
    Aim, Bodies, Body, HIPS, PlanStep, Study, V3, WRISTS, add, attack_after, ball_at, body_at, centimetres, check, chest,
    find_set, flat, flown, length, metres, mid, missed, outside, pass_before, scale, seconds, stood_at, struck_before, study, sub,
    to_fix, unseen,
};
use super::{own as own_way, passer, rig};
use crate::technique::Boxes;

/// A number about a touch, said in words, and how near the ideal it was.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Stat {
    pub key: String,
    pub name: String,
    pub value: String,
    pub ideal: String,
    /// From 0 to 1, how near the ideal; none when it isn't a matter of better
    /// or worse.
    pub score: Option<f32>,
}

/// The touch from the other side the play starts from.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Struck {
    #[ts(type = "number")]
    pub t_ms: i64,
    pub person: u16,
    pub action: Action,
    /// Where the ball was struck.
    pub at: [f32; 3],
}

/// The receive, and a better one.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Receive {
    pub person: u16,
    #[ts(type = "number")]
    pub t_ms: i64,
    pub action: Action,
    pub struck: Option<Struck>,
    /// Their body as read, and a better receive fitted to them; and what of
    /// theirs it is fitted to.
    pub body: Option<Body>,
    pub better: Body,
    pub fit: Vec<Trait>,
    /// Where they stood as it was struck, where the better receive stands,
    /// and where it meets the ball.
    pub start: [f32; 3],
    pub spot: [f32; 3],
    pub contact: [f32; 3],
    #[ts(type = "number")]
    pub leave_ms: i64,
    #[ts(type = "number")]
    pub arrive_ms: i64,
    #[ts(type = "number")]
    pub contact_ms: i64,
    /// "best", "just", "lower" or "late", as for the set.
    pub reach: String,
    /// How far they could get, and be stopped, in the time the ball gave them.
    pub could: f32,
    /// Where it was played, and where the pass got to: where it was set.
    pub played: Option<[f32; 3]>,
    pub went: Option<[f32; 3]>,
    /// The setter's target, and a pass to it from the better receive.
    pub target: [f32; 3],
    #[ts(type = "[number, [number, number, number]][]")]
    pub ideal: Vec<(i64, [f32; 3])>,
    /// The team as the ball was struck, and the court they covered.
    pub team: Vec<Placed>,
    pub cover: Option<Zones>,
    pub stats: Vec<Stat>,
    pub checks: Vec<Check>,
    pub steps: Vec<PlanStep>,
    pub note: String,
}

/// The attack, where it went and where it could have gone.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Attack {
    pub person: u16,
    #[ts(type = "number")]
    pub t_ms: i64,
    /// Where the ball was hit, and where the better set has it hit.
    pub hit: Option<[f32; 3]>,
    pub ideal_hit: Option<[f32; 3]>,
    /// Where it was next played or came down.
    pub landed: Option<[f32; 3]>,
    #[ts(type = "number | null")]
    pub landed_ms: Option<i64>,
    /// The other side as it was hit, and the open court past them from where
    /// it was hit and from the better spot.
    pub defenders: Vec<Placed>,
    /// A better attack from the better spot, to the open court with the most
    /// time to spare.
    #[ts(type = "[number, [number, number, number]][]")]
    pub ideal: Vec<(i64, [f32; 3])>,
    pub ideal_target: Option<[f32; 3]>,
    pub open: Option<Zones>,
    pub ideal_open: Option<Zones>,
    pub stats: Vec<Stat>,
    pub checks: Vec<Check>,
    pub note: String,
}

/// The play a set was part of, from the ball struck over the net to the attack.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Play {
    pub set: Study,
    pub set_stats: Vec<Stat>,
    pub receive: Option<Receive>,
    pub attack: Option<Attack>,
    /// Everyone on court, both teams, through the whole play.
    pub court: Vec<OnCourt>,
    /// The whole play, from and to.
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    /// How the team stood as the ball came over, in words.
    pub summary: String,
}

/// A play to look at: the set it is known by, and who received and attacked.
#[derive(Serialize, TS, Clone, Debug)]
pub struct PlayRef {
    #[ts(type = "number")]
    pub t_ms: i64,
    pub setter: u16,
    pub receiver: Option<u16>,
    pub hitter: Option<u16>,
    #[ts(type = "number | null")]
    pub receive_ms: Option<i64>,
    #[ts(type = "number | null")]
    pub attack_ms: Option<i64>,
}

/// Every play with a set in it, in the version in use.
pub fn plays(library: &Library, id: i64) -> Result<Vec<PlayRef>> {
    let mut out = Vec::new();
    let Some(game) = crate::events::saved(library, id)? else {
        return Ok(out);
    };
    for rally in game.rallies.iter().filter(|r| !r.void) {
        for (i, t) in rally.touches.iter().enumerate() {
            if t.action != Action::Set || t.person == 0 {
                continue;
            }
            let pass = pass_before(rally, i);
            let attack = attack_after(rally, i);
            out.push(PlayRef {
                t_ms: t.t_ms,
                setter: t.person,
                receiver: pass.map(|p| p.person).filter(|&p| p != 0 && p != t.person),
                hitter: attack.map(|a| a.person),
                receive_ms: pass.map(|p| p.t_ms),
                attack_ms: attack.map(|a| a.t_ms),
            });
        }
    }
    Ok(out)
}

/// The setter's target: a metre off the net, a little right of the middle,
/// between zones 2 and 3.
pub(super) const TARGET: (f64, f64) = (6.0, 1.0);
/// The ball meets a skilled passer's forearms about this far up the arm, and
/// leaves about this steep (Ridgway & Hamilton).
const PASS_ANGLE: f64 = 64.0;
/// The lowest a ball is played as a pass rather than a dig.
pub const LOWEST_PASS: f64 = 0.5;
/// With no time to go anywhere, how far a step as they play it still takes them.
pub const STEP_M: f64 = 0.35;
/// The longest a ball sent over the net is in the air.
pub(super) const MAX_OVER_MS: i64 = 2500;
/// A ball's radius: it has landed when its middle is this high.
const BALL_R: f64 = 0.105;

fn stat(key: &str, name: &str, value: String, ideal: String, score: Option<f64>) -> Stat {
    Stat {
        key: key.into(),
        name: name.into(),
        value,
        ideal,
        score: score.map(|s| s.clamp(0.0, 1.0) as f32),
    }
}

/// The court's zone, 1 to 6, for the team on `half`.
fn zone(half: Half, p: V3) -> u8 {
    let (x, off) = (half.across(p), half.off(p));
    let third = if x < 3.0 { 0 } else if x < 6.0 { 1 } else { 2 };
    if off <= 3.0 { [4, 3, 2][third] } else { [5, 6, 1][third] }
}

/// Where `p` is on the court, in words, for the team on `half`.
fn place_words(half: Half, p: V3) -> String {
    let (x, off) = (half.across(p), half.off(p));
    let along = if x <= 4.5 { format!("{} in from the left", metres(x)) } else { format!("{} in from the right", metres(9.0 - x)) };
    if off < 0.0 {
        format!("over the net, {along}")
    } else if off > 9.0 || !(0.0..=9.0).contains(&x) {
        let wide = if x < 0.0 { -x } else { x - 9.0 };
        let deep = if off > 9.0 { format!("{} behind the end line", metres(off - 9.0)) } else { format!("{} off the net", metres(off)) };
        if wide > 0.0 { format!("{deep}, {} outside the side line", metres(wide)) } else { format!("{deep}, {along}") }
    } else {
        format!("zone {}, {} off the net, {along}", zone(half, p), metres(off))
    }
}

/// How quick the ball was from `a` to `b`, along `path`.
fn speed(path: &[(i64, [f32; 3])], a: i64, b: i64) -> Option<f64> {
    Some(length(sub(ball_at(path, b)?, ball_at(path, a)?)) / ((b - a) as f64 / 1000.0))
}

fn percent(score: f64) -> String {
    format!("{:.0}%", score.clamp(0.0, 1.0) * 100.0)
}

/// What a ball struck over the net was.
fn action_word(a: Action) -> &'static str {
    match a {
        Action::Serve => "serve",
        Action::Attack => "attack",
        Action::Block => "block",
        Action::FreeBall | Action::Set | Action::Dig | Action::Reception => "free ball",
    }
}

/// The share of a score `missed` from the ideal, whole within `within` and
/// nothing by `none`.
fn falling(missed: f64, within: f64, none: f64) -> f64 {
    (1.0 - (missed - within) / (none - within)).clamp(0.0, 1.0)
}

/// The play the set made at `t_ms` by `person` was part of, studied: the set
/// against a set for `aim`, from the bodies read closely, and everyone else's
/// from the whole rally's if they have been read.
#[allow(clippy::too_many_arguments)]
pub fn play(
    library: &Library,
    id: i64,
    t_ms: i64,
    person: u16,
    aim: Aim,
    close: &Bodies,
    hitter_close: Option<&Bodies>,
    receiver_close: Option<&Bodies>,
    whole: Option<&Bodies>,
) -> Result<Play> {
    let (rally, index) = find_set(library, id, t_ms, person)?;
    let pass = pass_before(&rally, index);
    let struck = pass.and_then(|_| struck_before(&rally, index - 1));
    let early = struck.map(|s| s.t_ms - 400).or(pass.map(|p| p.t_ms - 600));
    let set = study(library, id, t_ms, person, aim, close, hitter_close, receiver_close, whole, early)?;
    let half = Half { side: f64::from(set.side) };
    let theirs = Half { side: -half.side };
    let net = f64::from(set.net_m);
    let camera = super::super::camera(library, id)?;
    let boxes = Boxes::of(library, id)?;
    let athletes = athlete::athletes(library, id, &boxes, camera.as_ref())?;
    let path = set.ball.clone();
    let t = set.t_ms;
    // A ball sent over is in the air at most about 2.5 s (a skyball serve): a
    // longer gap means a touch on their side was missed, and the one found
    // didn't send it over.
    let struck = struck.filter(|s| pass.is_some_and(|p| p.t_ms - s.t_ms <= MAX_OVER_MS));
    let mut summary = String::new();

    // The receive.
    let receive = pass.filter(|p| p.person != 0 && p.person != person).map(|r| {
        let rt = r.t_ms;
        let who = r.person;
        let body = receiver_close.and_then(|b| b.people.iter().find(|x| x.person == who)).cloned();
        let own = athletes.of(who);
        let h = own.height;
        let pace = own.passing();
        let s0 = struck.map_or(rt - 1200, |s| s.t_ms);
        let struck_at = struck
            .and_then(|s| ball_at(&path, s.t_ms))
            .or_else(|| struck.and_then(|s| s.from.map(|f| [f64::from(f[0]), f64::from(f[1]), 2.5])))
            .unwrap_or_else(|| theirs.place(4.5, 9.5, 2.5));
        // A serve is struck from behind the end line. Read inside the court
        // (the far end's depth, filmed from an end line), it is put back just
        // behind it, where it was across.
        let served_inside = struck.is_some_and(|s| s.action == Action::Serve) && theirs.off(struck_at) < 8.5;
        let struck_at = if served_inside { theirs.place(theirs.across(struck_at), 9.5, struck_at[2].max(2.0)) } else { struck_at };
        let played = ball_at(&path, rt);
        let stood = |at: i64| {
            body.as_ref()
                .and_then(|b| body_at(b, at))
                .map(|p| flat(mid(&p, HIPS)))
                .or_else(|| camera.as_ref().and_then(|c| stood_at(&boxes, c, who, at)))
        };
        let start = stood(s0).or_else(|| stood(rt)).or(played.map(flat)).unwrap_or_else(|| half.place(4.5, 6.0, 0.0));
        let start_facing = body
            .as_ref()
            .and_then(|b| body_at(b, s0))
            .map_or_else(|| rig::level(sub(struck_at, start)), |p| chest(&p));
        // To the setter where they wait, as far as that is still a perfect pass:
        // within a metre of the usual target.
        let target = {
            let usual = half.place(TARGET.0, TARGET.1, 0.0);
            let waits = flat(set.scene.start.map(f64::from));
            let off = sub(waits, usual);
            let d = length(off);
            if half.off(waits) <= 3.0 && d <= 3.0 { add(usual, scale(off, (1.0 / d.max(1e-6)).min(1.0))) } else { usual }
        };
        // The ball as it came, and as it would have come on, untouched.
        let onward = match (ball_at(&path, rt - 120), ball_at(&path, rt - 40)) {
            (Some(a), Some(b)) => flown(rt - 40, b, add(scale(sub(b, a), 1.0 / 0.08), [0.0, 0.0, -super::G * 0.04]), 1.2),
            _ => Vec::new(),
        };
        // The track in can't be trusted if, past its top, it climbs back more
        // than 0.4 m without a touch (the far end's depth, filmed from an end
        // line): then the ball comes in on a plain arc from where it was struck
        // to where it was played, both of which were seen.
        let track: Vec<f64> = path.iter().filter(|b| b.0 >= s0 && b.0 <= rt).map(|b| f64::from(b.1[2])).collect();
        let top = track.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(i, _)| i);
        let climbs = track[top..]
            .iter()
            .scan(f64::INFINITY, |low, &z| {
                *low = low.min(z);
                Some(z - *low)
            })
            .any(|up| up > 0.4);
        let arc = match (struck, played) {
            (Some(_), Some(p)) if climbs && rt > s0 => {
                let span = (rt - s0) as f64 / 1000.0;
                // Without drag, so it passes through both points.
                let v = add(scale(sub(p, struck_at), 1.0 / span), [0.0, 0.0, 0.5 * super::G * span]);
                let at = |s: f64| add(add(struck_at, scale(v, s)), [0.0, 0.0, -0.5 * super::G * s * s]).map(|x| x as f32);
                let mut a: Vec<(i64, [f32; 3])> = (0..).map(|i| f64::from(i) * 0.02).take_while(|&s| s < span).map(|s| (s0 + (s * 1000.0).round() as i64, at(s))).collect();
                a.push((rt, at(span)));
                Some(a)
            }
            _ => None,
        };
        let incoming = |when: i64| {
            if when > rt - 40 {
                ball_at(&onward, when)
            } else if let Some(a) = &arc {
                ball_at(a, when)
            } else {
                ball_at(&path, when)
            }
        };
        let near = played.unwrap_or(start);
        let come = rig::level(sub(struck_at, near));
        let go = rig::level(sub(target, near));
        let facing = if length(add(come, go)) > 0.2 { rig::level(add(come, go)) } else { come };
        let stand = |b: V3| {
            let from = passer::reach_at(h, facing, b[2].max(LOWEST_PASS));
            [b[0] - from[0], b[1] - from[1], 0.0]
        };
        // Somewhere they could really have got to and been still, or, with no
        // time for that, where they were as they played it.
        let spot = plan::receive(&incoming, s0, rt + 600, start, &stand, (0.45 * h, 0.65 * h), played, &pace)
            .map(plan::Spot::eased)
            .unwrap_or_else(|| {
                let there = stood(rt).unwrap_or(start);
                let leave = s0 + (REACTION_S * 1000.0) as i64;
                // As much nearer the ball as a last step there is time for.
                let step = pace.distance((rt - leave) as f64 / 1000.0).min(STEP_M);
                let mut feet = stand(near);
                let off = sub(feet, there);
                if length(off) > step {
                    feet = add(there, scale(off, step / length(off)));
                }
                plan::Spot { leave_ms: leave, arrive_ms: (rt - 80).max(leave), contact_ms: rt, feet, ball: near, reach: Reach::Held }
            });
        let held = spot.reach == Reach::Held;
        // Too high for the forearms: taken with the hands.
        let highest = passer::highest(h);
        let overhead = spot.ball[2] > highest + 0.12;
        let top_height = if overhead { super::better::reach(h, facing, false)[2] } else { highest };
        let contact = [spot.ball[0], spot.ball[1], spot.ball[2].clamp(LOWEST_PASS, top_height)];

        // The better receive, from where they stood; or, made where they really
        // were, their own way there and only the last of it better.
        let (from, from_facing) = if held { (spot.feet, facing) } else { (start, start_facing) };
        let led = body.as_ref().filter(|_| held).and_then(|b| own_way::led(b, spot.feet, spot.leave_ms as f64, rt as f64));
        let way_there = led.as_ref().map(|f| f as &dyn Fn(f64) -> V3);
        let times: Vec<i64> = (0..).map(|i| s0 - 300 + i * 1000 / 60).take_while(|&x| x <= rt + 1000).collect();
        let (mut better, feet) = if overhead {
            let towards = rig::level(go);
            let made = super::better::better(
                &super::better::Plan {
                    height: h,
                    contact_ms: spot.contact_ms,
                    ball: contact,
                    facing: towards,
                    launch: add(towards, [0.0, 0.0, 2.0]),
                    back: false,
                    quick: false,
                    lift: Vec::new(),
                    path: way_there,
                    run: (length(sub(spot.feet, from)) >= 0.25).then_some(super::better::Run {
                        from,
                        facing: from_facing,
                        leave_ms: spot.leave_ms,
                        arrive_ms: spot.arrive_ms,
                        mover: pace,
                    }),
                },
                &times,
                who,
            );
            (made.body, made.place)
        } else {
            passer::passer(
                &passer::Plan {
                    height: h,
                    from,
                    from_facing,
                    mover: pace,
                    leave_ms: spot.leave_ms,
                    arrive_ms: spot.arrive_ms,
                    contact_ms: spot.contact_ms,
                    ball: contact,
                    facing,
                    path: way_there,
                    target,
                },
                &times,
                who,
            )
        };
        drop(led);
        if let Some(b) = &body {
            if held {
                let last = s0.max(rt - 500);
                rig::adopt(&mut better, b, last, (rt - 40 - last).max(200));
            } else {
                rig::adopt(&mut better, b, s0, 350);
            }
        }
        rig::smooth(&mut better, 35.0);

        // A pass from there to the target, as skilled passers send it.
        let to = [target[0], target[1], f64::from(set.scene.contact[2]).max(2.1)];
        let across = length(flat(sub(to, contact)));
        let apex = (contact[2] + across * PASS_ANGLE.to_radians().tan() / 4.0).max(to[2] + 0.6).min(7.0);
        let ideal = flight(contact, to, apex).map_or_else(Vec::new, |(v, lasts)| flown(spot.contact_ms, contact, v, lasts));

        // What it gave them, and what they could do with it.
        let took = (rt - s0) as f64 / 1000.0;
        let spare_time = (spot.contact_ms - s0) as f64 / 1000.0 - REACTION_S - SETTLED_S;
        let could = pace.distance(spare_time) + own.arm();
        let needed = length(sub(feet, start));
        let went = ball_at(&path, t);
        let flew = played.map_or(0.0, |p| length(sub(p, struck_at)));
        let team = camera.as_ref().map_or_else(Vec::new, |c| {
            let mut all = court::players(&boxes, c, s0, half, 4.0);
            if !all.iter().any(|p| p.person == who) {
                all.retain(|p| (f64::from(p.at[0]) - start[0]).hypot(f64::from(p.at[1]) - start[1]) > 0.6);
                all.push(Placed { person: who, at: [start[0] as f32, start[1] as f32], blocking: false });
            }
            all
        });
        let cover = (struck.is_some() && flew > 2.0 && took > 0.2).then(|| court::cover(half, &team, &athletes, struck_at, flew, took));

        let mut stats = Vec::new();
        let mut checks = Vec::new();
        let mut note = Vec::new();
        let what = struck.map_or("ball", |s| action_word(s.action));
        if let Some(v) = speed(&path, rt - 130, rt - 50) {
            stats.push(stat("speed", "Ball speed coming in", format!("{v:.1} m/s"), "Hard serves 18 m/s and more, floats 12-16 m/s".into(), None));
        }
        if struck.is_some() {
            stats.push(stat(
                "time",
                "Time it gave them",
                format!("{} from the {what}", seconds(took)),
                format!("{} to read it and {} to be still", seconds(REACTION_S), seconds(SETTLED_S)),
                None,
            ));
        }
        // Where it was played: in front of the middle of the body, between the
        // knees and a little over the waist, where skilled passers meet it.
        let low = 0.4 * h;
        let high = 0.65 * h;
        let at_contact = body.as_ref().and_then(|b| body_at(b, rt));
        // Where the ball and the receiver's hands were read as it was played.
        // More than a metre apart, one of them is misread (most often the
        // ball's depth, filmed from an end), and where it was played isn't
        // scored.
        let apart = played.zip(at_contact).map(|(p, q)| length(flat(sub(p, mid(&q, WRISTS)))));
        let misread = apart.filter(|&d| d > 1.0);
        let scored = |v: f64| if misread.is_some() { None } else { Some(v) };
        if let Some(p) = played {
            let height_score = if p[2] < low { falling(low - p[2], 0.0, 0.4) } else { falling(p[2] - high, 0.0, 0.4) };
            // How far to one side of the body it was met, across the line the ball came in on.
            let lateral = at_contact.map(|q| {
                let hips = flat(mid(&q, HIPS));
                let way = rig::level(sub(struck_at, flat(p)));
                let off = sub(flat(p), hips);
                length(sub(off, scale(way, super::dot(off, way))))
            });
            let side_score = lateral.map_or(1.0, |l| falling(l, 0.15, 0.75));
            let gap = length(flat(sub(p, contact)));
            let side = lateral.map_or(String::new(), |l| format!("met {} to the side of the middle of the body (best under {}) · ", metres(l), metres(0.15)));
            stats.push(stat(
                "received",
                "Received at",
                place_words(half, p),
                format!("{side}{} from where it could best be met, {}", metres(gap), place_words(half, contact)),
                scored(if held { side_score } else { height_score * side_score }),
            ));
            stats.push(stat(
                "height",
                "Height played",
                metres(p[2]),
                format!("{} to {}, between the knees and the waist", metres(low), metres(high)),
                // With no time to let it drop, its height wasn't theirs to choose.
                scored(if held { 1.0 } else { height_score }),
            ));
        }
        let pass_d = went.map(|w| length(flat(sub(w, target))));
        if let (Some(w), Some(d)) = (went, pass_d) {
            let over = half.off(w) < 0.0;
            let rating = if over { 0 } else if d <= 1.0 { 3 } else if d <= 2.5 { 2 } else { 1 };
            stats.push(stat(
                "went",
                "Pass went to",
                format!("{}, {} from the target", place_words(half, w), metres(d)),
                format!("To the setter, {}", place_words(half, target)),
                Some(if over { 0.0 } else { falling(d, 0.5, 4.5) }),
            ));
            stats.push(stat(
                "rating",
                "Pass rating",
                format!("{rating} of 3"),
                "3: every set possible · 2: some · 1: one, or a high ball".into(),
                Some(f64::from(rating) / 3.0),
            ));
        }
        if struck.is_some() { stats.push(stat(
            "could",
            "Could get to",
            format!("{} from where they stood", metres(could)),
            format!("it came down {} away", metres(needed)),
            None,
        )); }
        if let Some(c) = &cover {
            stats.push(stat(
                "cover",
                "Team's court covered",
                percent(f64::from(c.share)),
                format!("of their half reachable before the {what} came down, from where they stood"),
                Some(f64::from(c.share)),
            ));
        }
        // Where it would have come down left alone: a ball going long or wide
        // can be let go. Said only when it is out by more than the track's own
        // error could make it, half a metre past the line.
        let lands = onward.iter().find(|b| f64::from(b.1[2]) <= BALL_R).map(|b| b.1.map(f64::from));
        let out_by = lands.map(|q| (half.off(q) - 9.0).max(-half.across(q)).max(half.across(q) - 9.0)).filter(|&d| d > 0.5 && misread.is_none());
        if let (Some(q), Some(d)) = (lands, out_by) {
            stats.push(stat(
                "out",
                "Left alone",
                format!("would have landed about {} out, {}", metres(d), place_words(half, q)),
                format!("A {what} going out can be called and let go: the point is won without a touch"),
                None,
            ));
        }

        // Checks.
        let spare = (spot.contact_ms - spot.arrive_ms) as f64 / 1000.0;
        const TIME: (&str, &str) = ("in_time", "There and still in time");
        let time_target = "Stopped, low and balanced, before the ball arrives";
        let moving = body.as_ref().and_then(|b| {
            let (p, q) = (body_at(b, rt - 150)?, body_at(b, rt + 50)?);
            Some(length(flat(sub(mid(&q, HIPS), mid(&p, HIPS)))) / 0.2)
        });
        match moving {
            Some(v) => {
                let verdict = if v < 1.0 { Verdict::Good } else { Verdict::Fix };
                let found = if v < 1.0 {
                    format!("Hips moving {v:.1} m/s as they played it: there in time.")
                } else {
                    format!("Still moving {v:.1} m/s as they played it.")
                };
                let advice = match spot.reach {
                    Reach::Best => format!(
                        "From where you stood, going as you read it off the {what}, you'd have been stopped there {} before it came: read it early, move, and stop before you play it.",
                        seconds(spare.max(0.0))
                    ),
                    Reach::Just => "From where you stood this one could only just be reached: go the moment it is struck, and play it stopped if you can, on the move if you must.".into(),
                    _ => "This one gave you no time to go anywhere: stay where you are, get low and still, and let the platform do the work.".into(),
                };
                checks.push(missed(to_fix(
                    check(TIME.0, TIME.1, verdict, found, time_target, rt),
                    &advice,
                    "Move and freeze: a partner tosses or serves to either side; move, stop, show the platform still, then pass.",
                ), v - 1.0, 1.0));
            }
            None => checks.push(unseen(TIME.0, TIME.1, "The receiver wasn't seen clearly enough.", time_target, rt)),
        }
        // Hands together, judged from the wrists. How straight the elbows are
        // isn't: one camera reads it poorly, arms seen straight in the video
        // were read bent.
        const ARMS: (&str, &str) = ("platform", "Hands together");
        let arms_target = "Hands joined, forearms side by side: one flat platform for the ball to meet";
        match at_contact.filter(|q| WRISTS.iter().all(|&w| q[w][2] < mid(q, [5, 6])[2])) {
            Some(q) => {
                let apart = length(sub(q[9], q[10]));
                let verdict = if apart <= 0.2 { Verdict::Good } else { Verdict::Fix };
                let found = format!("Wrists {} apart as the ball was met.", centimetres(apart));
                checks.push(missed(to_fix(
                    check(ARMS.0, ARMS.1, verdict, found, arms_target, rt),
                    "Join the hands and lock the elbows before the ball arrives, so it meets one flat surface on the forearms, not the hands or a bent arm.",
                    "Platform holds: in a low stance, hold the platform out for a partner's toss; pass ten in a row without the arms swinging.",
                ), apart - 0.2, 0.2));
            }
            None => checks.push(unseen(ARMS.0, ARMS.1, "Played overhead, or not seen clearly.", arms_target, rt)),
        }
        const HEIGHT: (&str, &str) = ("height", "Played at a good height");
        let height_target = format!("Between the knees and the waist: {} to {}", metres(low), metres(high));
        match played {
            Some(p) => {
                let good = (low - 0.1..=high + 0.1).contains(&p[2]);
                let verdict = if good || held { Verdict::Good } else { Verdict::Fix };
                let found = if held && !good {
                    format!("Played {} up: there was no time to meet it anywhere better.", metres(p[2]))
                } else {
                    format!("Played {} up.", metres(p[2]))
                };
                let advice = if p[2] > high {
                    "Get behind it and lower: let it drop into the platform in front of you rather than reaching up for it, or take a high ball overhead."
                } else {
                    "Get there sooner and lower, so you play it in front of you at the waist, not off the floor."
                };
                checks.push(missed(to_fix(
                    check(HEIGHT.0, HEIGHT.1, verdict, found, &height_target, rt),
                    advice,
                    "Wall passing: forearm passes against a wall, each met between the knees and the waist, 30 in a row.",
                ), outside(p[2], (low - 0.1, high + 0.1)), 0.3));
            }
            None => checks.push(unseen(HEIGHT.0, HEIGHT.1, "The ball wasn't seen as it was played.", &height_target, rt)),
        }
        const TO: (&str, &str) = ("to_target", "Pass to the target");
        let to_target = "Within about 1.5 m of the setter as they wait by the net, right of the middle";
        match (went, pass_d) {
            (Some(w), Some(d)) => {
                let verdict = if d <= 1.5 && half.off(w) >= 0.0 { Verdict::Good } else { Verdict::Fix };
                let off = half.off(w) - half.off(target);
                let along = half.across(w) - half.across(target);
                let mut parts = Vec::new();
                if along.abs() >= 0.5 {
                    parts.push(format!("{} {}", metres(along.abs()), if along < 0.0 { "to the left" } else { "to the right" }));
                }
                if off.abs() >= 0.5 {
                    parts.push(format!("{} {}", metres(off.abs()), if off < 0.0 { "too tight to the net" } else { "short, off the net" }));
                }
                let found = if parts.is_empty() { format!("Got to the setter {} from the target.", metres(d)) } else { format!("Got to the setter {}.", parts.join(" and ")) };
                checks.push(missed(to_fix(
                    check(TO.0, TO.1, verdict, found, to_target, t),
                    "Angle the platform to the target before the ball arrives, and lift with the legs rather than swinging the arms: the ball goes where the platform faces.",
                    "Pass to a target: a partner stands at the target; ten passes, each caught there without them moving.",
                ), if half.off(w) < 0.0 { 3.0 } else { d - 1.5 }, 3.0));
            }
            _ => checks.push(unseen(TO.0, TO.1, "Where the pass went wasn't seen.", to_target, t)),
        }

        // In words, and step by step.
        let verdict = if held {
            "no time to get anywhere better than where they were, so the better receive is made there"
        } else if needed <= own.arm() {
            "right where the ball came: positioned well"
        } else if needed <= 0.6 * could {
            "well within reach, with time to be still"
        } else if needed <= could {
            "within reach, but only just"
        } else {
            "out of reach from where they stood"
        };
        // Without the touch that sent it over, the time it gave isn't known,
        // and nor is how far they could have got.
        summary = if struck.is_some() {
            format!(
                "The {what} took {} to come over{}. The receiver stood {} from where they could best play it; with {} to move after reading it, they could cover about {}: {verdict}.",
                seconds(took),
                cover.as_ref().map_or_else(String::new, |c| format!(", and with the team where it stood, {} of its court could be reached in time", percent(f64::from(c.share)))),
                metres(needed),
                seconds(spare_time.max(0.0)),
                metres(could),
            )
        } else {
            format!(
                "The touch that sent it over wasn't seen, so how long it gave them isn't known. The receiver stood {} from where it could best be played.",
                metres(needed)
            )
        };
        let mut steps = Vec::new();
        if let Some(s) = struck {
            steps.push(PlanStep { t_ms: s.t_ms, title: "Struck".into(), text: format!("The {what} is hit from {}.", place_words(theirs, struck_at)) });
        }
        if needed >= 0.3 && !held {
            steps.push(PlanStep {
                t_ms: spot.leave_ms,
                title: "Go".into(),
                text: format!("Go, {}: {} away.", super::direction(half, sub(feet, start)), metres(needed)),
            });
        }
        steps.push(PlanStep {
            t_ms: spot.arrive_ms.min(spot.contact_ms),
            title: "Ready".into(),
            text: if held {
                format!("No time to run: only {} from the hit. Stay there, low, hands together early.", seconds(took))
            } else if spare >= 0.2 {
                format!("Stopped and low, hands together, {} before it comes.", seconds(spare))
            } else {
                "There just as it comes: go the moment it is struck.".into()
            },
        });
        steps.push(PlanStep {
            t_ms: spot.contact_ms,
            title: "Pass".into(),
            text: if overhead {
                format!("A high ball: take it with the hands, {} up, and send it to the setter.", metres(contact[2]))
            } else {
                format!("Meet it {} up in front of you, the platform facing the setter. Lift with the legs, no swing.", metres(contact[2]))
            },
        });
        steps.sort_by_key(|s| s.t_ms);
        if let Some(d) = misread {
            note.push(format!(
                "The ball and the receiver's hands were read {} apart as it was played, so where and how high it was played aren't scored.",
                metres(d)
            ));
        }
        if served_inside {
            note.push("The serve was read inside the court, which it can't have been: it is taken as struck just behind their end line.".into());
        }
        if arc.is_some() {
            note.push("The ball's flight in was misread past its top, so it is taken as a plain arc from where it was struck to where it was played.".into());
        }
        if let Some(d) = out_by {
            note.push(format!("Left alone, this {what} looked to be going out by about {}: it could have been called and let go.", metres(d)));
        }
        if struck.is_none() {
            note.push("The ball wasn't seen coming over the net, so the time it gave isn't known.".into());
        }
        if body.is_none() {
            note.push("The receiver hasn't been read closely, so their body isn't judged.".into());
        }

        Receive {
            person: who,
            t_ms: rt,
            action: r.action,
            struck: struck.map(|s| Struck { t_ms: s.t_ms, person: s.person, action: s.action, at: struck_at.map(|v| v as f32) }),
            body,
            better,
            fit: own.traits(athlete::Role::Receiver),
            start: start.map(|v| v as f32),
            spot: feet.map(|v| v as f32),
            contact: contact.map(|v| v as f32),
            leave_ms: spot.leave_ms,
            arrive_ms: spot.arrive_ms,
            contact_ms: spot.contact_ms,
            reach: spot.reach.key().into(),
            could: could as f32,
            played: played.map(|p| p.map(|v| v as f32)),
            went: went.map(|p| p.map(|v| v as f32)),
            target: to.map(|v| v as f32),
            ideal,
            team,
            cover,
            stats,
            checks,
            steps,
            note: note.join(" "),
        }
    });

    // The set in numbers.
    let mut set_stats = Vec::new();
    let measured = |key: &str| set.measures.iter().find(|m| m.key == key).map(|m| f64::from(m.value));
    if let Some(m) = ball_at(&path, t) {
        let ideal = set.scene.contact.map(f64::from);
        let d = length(flat(sub(m, ideal)));
        set_stats.push(stat(
            "from",
            "Set from",
            format!("{}, {} up", place_words(half, m), metres(m[2])),
            format!("Best met {}, {} up: {} away", place_words(half, ideal), metres(ideal[2]), metres(d)),
            Some(falling(d, 0.3, 2.5)),
        ));
    }
    set_stats.push(stat(
        "ready",
        "Could be ready",
        match set.scene.reach.as_str() {
            "best" => format!("stopped {} before the ball", seconds((set.scene.contact_ms - set.scene.arrive_ms) as f64 / 1000.0)),
            "just" => "only just there in time".into(),
            "lower" => "there only once it had come lower".into(),
            _ => "not in time to set it overhead".into(),
        },
        "From where the setter was as it was passed, once they had read it".into(),
        None,
    ));
    if let Some(v) = measured("speed") {
        set_stats.push(stat("speed", "Set speed", format!("{v:.1} m/s"), "about 8-9 m/s for a high outside set".into(), None));
    }
    let top = path
        .iter()
        .filter(|p| p.0 > t && p.0 <= set.arrival_ms.unwrap_or(t + 2500))
        .map(|p| f64::from(p.1[2]))
        .fold(f64::NEG_INFINITY, f64::max);
    if top.is_finite() {
        let ideal = f64::from(set.scene.apex) - net;
        set_stats.push(stat(
            "apex",
            "Set height",
            format!("peaked {} above the net", metres(top - net)),
            format!("{} for this hitter", metres(ideal)),
            Some(falling((top - net - ideal).abs(), 0.3, 2.0)),
        ));
    }
    if let (Some(given), Some(need)) = (measured("tempo"), measured("needed")) {
        set_stats.push(stat(
            "tempo",
            "Time to the hitter",
            seconds(given),
            format!("they needed {}", seconds(need)),
            Some(if given + 0.15 >= need { 1.0 } else { falling(need - given, 0.15, 1.0) }),
        ));
    }
    if let Some(miss) = measured("miss") {
        set_stats.push(stat("miss", "From the target", metres(miss), "under 0.8 m".into(), Some(falling(miss, 0.3, 2.5))));
    }

    // The attack.
    let attack = attack_after(&rally, index).map(|a| {
        let at = a.t_ms;
        let hit = ball_at(&path, at);
        let ideal_hit = set.hitter.as_ref().map(|h| h.hit.map(f64::from));
        let after = rally.touches.get(index + 2).filter(|n| n.t_ms - at <= 2500 && n.t_ms > at);
        let (landed_ms, landed) = match after {
            Some(n) => (Some(n.t_ms), ball_at(&path, n.t_ms)),
            None => {
                let down = path.iter().find(|p| p.0 > at + 100 && p.0 <= at + 2500 && p.1[2] <= 0.25);
                (down.map(|p| p.0), down.map(|p| p.1.map(f64::from)))
            }
        };
        let quick = speed(&path, at + 40, at + 120);
        let defenders = camera.as_ref().map_or_else(Vec::new, |c| court::players(&boxes, c, at, theirs, 3.0));
        // How quick it was: the attack's own flight where it was seen.
        let (flew, took) = match (hit, landed, landed_ms) {
            (Some(h), Some(l), Some(lt)) if lt > at + 80 && length(sub(l, h)) > 2.0 => (length(sub(l, h)), (lt - at) as f64 / 1000.0),
            _ => (10.0, 10.0 / (0.85 * quick.unwrap_or(15.0).clamp(8.0, 35.0))),
        };
        let usable = |p: V3| half.off(p) >= -0.3 && !defenders.is_empty();
        let open = hit.filter(|&h| usable(h)).map(|h| court::open(theirs, &defenders, &athletes, h, flew, took, net));
        let ideal_open = ideal_hit.filter(|&h| usable(h)).map(|h| court::open(theirs, &defenders, &athletes, h, flew, took, net));
        // The better attack: from the better spot, as hard as this one was hit,
        // or as they hit their better ones when it was a tip or a roll.
        let own = athletes.of(a.person);
        let pace = quick.unwrap_or(0.0).clamp(own.hit, 25.0);
        let better_from = ideal_hit.filter(|&h| usable(h)).map(|h| (h, set.hitter.as_ref().map_or(at, |x| x.hit_ms)));
        let shot = better_from.and_then(|(h, _)| {
            let way = set.hitter.as_ref().map_or_else(|| sub(theirs.place(4.5, 5.0, 0.0), h), |x| sub(x.takeoff.map(f64::from), x.from.map(f64::from)));
            court::shot(theirs, &defenders, &athletes, h, way, pace, net)
        });
        let ideal = better_from.zip(shot).map_or_else(Vec::new, |((h, when), s)| flown(when, h, s.v, s.lasts));
        let mut stats = Vec::new();
        let mut checks = Vec::new();
        let mut note: Vec<String> = Vec::new();
        if let Some(h) = hit {
            let (d, ideal_words) = ideal_hit.map_or((0.0, "No better spot could be worked out".to_string()), |i| {
                let d = length(flat(sub(h, i)));
                (d, format!("Best hit from {}, {} up: {} away", place_words(half, i), metres(i[2]), metres(d)))
            });
            stats.push(stat("hit", "Hit from", format!("{}, {} up", place_words(half, h), metres(h[2])), ideal_words, ideal_hit.map(|_| falling(d, 0.3, 2.5))));
        }
        if let Some(v) = quick {
            stats.push(stat("speed", "Ball speed off the hand", format!("{v:.1} m/s"), "club attacks about 15-25 m/s".into(), None));
        }
        let landed_good = match (&open, landed) {
            (Some(z), Some(l)) => z.at(l),
            _ => None,
        };
        // Never over: it came down on this side, or was back below the tape
        // there, without having been past the net.
        let stayed = landed.zip(landed_ms).is_some_and(|(l, lt)| {
            (half.off(l) >= 0.2 || (half.off(l) >= 0.0 && l[2] < net - 0.3))
                && path.iter().filter(|p| p.0 > at && p.0 <= lt).all(|p| half.off(p.1.map(f64::from)) > -0.5)
        });
        if let Some(l) = landed {
            let words = if theirs.off(l) >= 0.0 { place_words(theirs, l) } else { format!("on this side, {}", place_words(half, l)) };
            let state = match landed_good {
                Some(g) if g > 0.0 => ", open court",
                Some(g) if g <= -1.0 => ", behind the block",
                Some(_) => ", where a defender could get to it",
                None => "",
            };
            stats.push(stat(
                "went",
                if after.is_some() { "Played next at" } else { "Came down at" },
                format!("{words}{state}"),
                "Open court: away from the defenders and past the block".into(),
                if stayed { Some(0.0) } else { landed_good.map(|g| f64::from((g + 1.0) / 2.0)) },
            ));
        }
        if let Some(z) = &open {
            stats.push(stat("open", "Open court from where it was hit", percent(f64::from(z.share)), "of their half, the defenders and block as they stood".into(), Some(f64::from(z.share))));
        }
        if let Some(z) = &ideal_open {
            stats.push(stat("ideal_open", "Open court from the better spot", percent(f64::from(z.share)), "had the set gone where it best could have".into(), Some(f64::from(z.share))));
        }
        if let Some(s) = &shot {
            stats.push(stat(
                "aim",
                "Better hit to",
                format!("{}, at {:.0} m/s", place_words(theirs, s.to), length(s.v)),
                format!("from the better spot, no harder than they hit, over the net and past the block: {} before anyone could be there", seconds(s.spare)),
                None,
            ));
        }
        if !defenders.is_empty() {
            let blockers = defenders.iter().filter(|d| d.blocking).count();
            stats.push(stat("defenders", "The other side", format!("{} on court, {} at the net", defenders.len(), blockers), String::new(), None));
        }
        let hitter_body = hitter_close.and_then(|b| b.people.iter().find(|x| x.person == a.person));
        if let Some(b) = hitter_body {
            let jump = b.frames.iter().filter(|f| (f.t_ms - at).abs() <= 300).map(|f| f64::from(f.lift)).fold(0.0, f64::max);
            stats.push(stat("jump", "Jump", centimetres(jump), "feet off the floor at the top".into(), None));
        }

        const OPEN: (&str, &str) = ("open_court", "Into open court");
        let open_target = "Where no defender gets to it first and the block doesn't cover it";
        match (&open, landed_good) {
            _ if stayed => {
                checks.push(missed(to_fix(
                    check(
                        OPEN.0,
                        OPEN.1,
                        Verdict::Fix,
                        "It never got over: it came down on your own side, off the net or the block.".to_string(),
                        open_target,
                        landed_ms.unwrap_or(at),
                    ),
                    "Get it over first: hit it higher over the tape, past the outside of the block's hands or deep over them. When the set is too tight or low to swing at, roll or tip it over.",
                    "Hit to targets: a coach calls a zone as the set goes up; hit there, line or cross, deep or short.",
                ), 1.0, 1.0));
            }
            (Some(z), Some(g)) => {
                let verdict = if g > 0.0 { Verdict::Good } else { Verdict::Fix };
                let found = if g > 0.0 {
                    format!("It went into open court: no defender could get there first ({} spare).", seconds(f64::from(g)))
                } else if g <= -1.0 {
                    "It went where the block covered.".to_string()
                } else {
                    format!("A defender could get there {} before it.", seconds(f64::from(-g)))
                };
                let advice = best_open(z, theirs, hit.unwrap_or(z.from.map(f64::from)))
                    .map_or_else(|| "Look past the block for the gaps between the defenders.".to_string(), |w| format!("From where you hit, the open court was {w}: look past the block to where nobody stands."));
                checks.push(missed(to_fix(
                    check(OPEN.0, OPEN.1, verdict, found, open_target, landed_ms.unwrap_or(at)),
                    &advice,
                    "Hit to targets: a coach calls a zone as the set goes up; hit there, line or cross, deep or short.",
                ), f64::from(-g), 0.5));
            }
            _ => checks.push(unseen(OPEN.0, OPEN.1, "Where it went, or the other side's players, weren't seen.", open_target, at)),
        }
        const SPOT: (&str, &str) = ("hit_spot", "Hit from a good spot");
        let spot_target = "Within a metre of where this set could best have been hit from";
        match (hit, ideal_hit) {
            (Some(h), Some(i)) => {
                let d = length(flat(sub(h, i)));
                let verdict = if d <= 1.0 { Verdict::Good } else { Verdict::Fix };
                checks.push(missed(to_fix(
                    check(SPOT.0, SPOT.1, verdict, format!("Hit {} from the better spot.", metres(d)), spot_target, at),
                    &format!(
                        "Start the approach so you meet the ball {} off the net: {} from where you hit it, {}.",
                        metres(half.off(i)),
                        metres(d),
                        super::direction(half, sub(flat(i), flat(h)))
                    ),
                    "Approach timing: start the approach as the set peaks and meet it in front of the hitting shoulder, five sets from each spot.",
                ), d - 1.0, 1.5));
            }
            _ => checks.push(unseen(SPOT.0, SPOT.1, "Where it was hit, or the better spot, isn't known.", spot_target, at)),
        }
        // How they came in and when they jumped, against their own attack put right.
        const RUN: (&str, &str) = ("approach", "Speeds up into the jump");
        const TOP: (&str, &str) = ("jump_timing", "Meets the ball at the top of the jump");
        let top_target = "The ball hit within 0.06 s of the top of the jump";
        let timing = set.hitter.as_ref().and_then(|h| h.timing.as_ref());
        let run_target = timing.map_or_else(
            || "Slow to fast: quickest going into the last long step".to_string(),
            |w| format!("Slow to fast: quickest going into the last long step, about {:.1} m/s", w.better.plant_speed),
        );
        match timing.and_then(|w| Some((w.real.as_ref()?, &w.better))) {
            Some((r, b)) => {
                let (plant, fastest, want) = (f64::from(r.plant_speed), f64::from(r.fastest), f64::from(b.plant_speed));
                let faded = fastest - plant;
                let short = want - plant;
                let verdict = if short <= 0.4 { Verdict::Good } else { Verdict::Fix };
                let found = if faded >= 0.4 {
                    format!("Quickest {} before the hit, at {fastest:.1} m/s, but down to {plant:.1} m/s going into the jump.", seconds(f64::from(-r.fastest_at)))
                } else {
                    format!("Going into the jump at {plant:.1} m/s, about as fast as they came in.")
                };
                let later = f64::from(b.go - r.go);
                let advice = if later >= 0.15 {
                    format!("You started in {} before the hit; about {} is enough. Wait a moment longer, then come in faster, so the speed is there for the jump.", seconds(f64::from(-r.go)), seconds(f64::from(-b.go)))
                } else if faded >= 0.4 {
                    "Keep speeding up through the last two steps: a slow first step, then quicker and longer. Slowing before the jump throws the run away.".to_string()
                } else {
                    "Come in faster: a slow first step, then quicker and longer into the last one. The speed is what lifts you.".to_string()
                };
                checks.push(missed(to_fix(
                    check(RUN.0, RUN.1, verdict, found, &run_target, at - (f64::from(-r.takeoff) * 1000.0) as i64 - 300),
                    &advice,
                    "Slow, quick-quick: walk the first step, then run the last two, ten approaches without a ball, then with a toss.",
                ), short - 0.4, 1.5));
                let late = f64::from(-r.top);
                let verdict = if late.abs() <= 0.06 { Verdict::Good } else { Verdict::Fix };
                let lost = 0.5 * 9.81 * late * late;
                let found = if late.abs() <= 0.06 {
                    format!("Hit it {} from the top of the jump.", seconds(late.abs()))
                } else {
                    format!("Hit it {} {} the top of the jump, about {} lower than they were at the top.", seconds(late.abs()), if late > 0.0 { "after" } else { "before" }, centimetres(lost))
                };
                let advice = if late > 0.0 {
                    format!("Jump about {} later: you were up early and on the way down as the ball came.", seconds(late))
                } else {
                    format!("Jump about {} sooner, or let the ball come to you: you hit it still going up.", seconds(-late))
                };
                checks.push(missed(to_fix(
                    check(TOP.0, TOP.1, verdict, found, top_target, at + (f64::from(r.top) * 1000.0) as i64),
                    &advice,
                    "Catch at the top: a coach tosses high; jump and catch it with the arm straight, at the very top, ten in a row.",
                ), late.abs() - 0.06, 0.15));
            }
            None => {
                checks.push(unseen(RUN.0, RUN.1, "Their run in wasn't read clearly enough.", &run_target, at));
                checks.push(unseen(TOP.0, TOP.1, "Their jump wasn't read clearly enough.", top_target, at));
            }
        }
        const HIGH: (&str, &str) = ("high", "Met high");
        let high_target = "The ball met at the top of their own jump, the arm straight";
        match (hit, ideal_hit) {
            (Some(h), Some(i)) => {
                let verdict = if h[2] >= i[2] - 0.25 { Verdict::Good } else { Verdict::Fix };
                checks.push(missed(to_fix(
                    check(HIGH.0, HIGH.1, verdict, format!("Met {} up; the better attack meets it {} up.", metres(h[2]), metres(i[2])), high_target, at),
                    "Time the jump so you meet the ball at the top, the hitting arm reaching straight up: a ball met low has to be hit flatter and into the block.",
                    "Toss and hit: a coach tosses high; meet it at the top of the jump, arm straight, ten in a row.",
                ), i[2] - 0.25 - h[2], 0.4));
            }
            _ => checks.push(unseen(HIGH.0, HIGH.1, "Where it was hit isn't known.", high_target, at)),
        }
        if defenders.is_empty() {
            note.push("The other side's players weren't seen as the ball was hit, so the open court isn't known.".into());
        } else if shot.is_none() && ideal_hit.is_some() {
            note.push("No attack from the better spot would have got past them all to open court, so none is shown.".into());
        }
        Attack {
            person: a.person,
            t_ms: at,
            hit: hit.map(|p| p.map(|v| v as f32)),
            ideal_hit: ideal_hit.map(|p| p.map(|v| v as f32)),
            landed: landed.map(|p| p.map(|v| v as f32)),
            landed_ms,
            defenders,
            ideal,
            ideal_target: shot.map(|s| s.to.map(|v| v as f32)),
            open,
            ideal_open,
            stats,
            checks,
            note: note.join(" "),
        }
    });

    let from_ms = receive.as_ref().and_then(|r| r.struck.as_ref()).map_or(set.from_ms, |s| s.t_ms - 300).max(set.from_ms);
    let to_ms = attack
        .as_ref()
        .and_then(|a| a.landed_ms)
        .map_or(set.to_ms, |l| (l + 600).min(set.to_ms))
        .max(set.t_ms + 600);
    if summary.is_empty() {
        summary = "The ball wasn't seen coming over the net, so how the team stood for it isn't judged.".into();
    }
    let court = {
        let (first, last) = (from_ms.min(set.from_ms), to_ms.max(set.to_ms));
        let everyone = match (whole, &camera) {
            (Some(b), _) => cast::of_rally(b),
            (None, Some(c)) => {
                let hit = attack.as_ref().map(|a| a.t_ms);
                let start = receive.as_ref().map(|r| r.struck.as_ref().map_or(r.t_ms, |s| s.t_ms));
                let moments: Vec<i64> = [hit, Some(t), receive.as_ref().map(|r| r.t_ms), start].into_iter().flatten().collect();
                let to_ball = ball_at(&path, hit.unwrap_or(t)).unwrap_or([4.5, 9.0, 0.0]);
                let mut all = cast::stand_ins(&boxes, c, &athletes, theirs, &moments, to_ball, hit, first, last);
                let ours: Vec<i64> = moments.iter().rev().copied().collect();
                all.extend(cast::stand_ins(&boxes, c, &athletes, half, &ours, [4.5, 9.0, 0.0], None, first, last));
                all
            }
            (None, None) => Vec::new(),
        };
        let close: Vec<&Body> = [Some(&set.setter), set.hitter.as_ref().and_then(|h| h.body.as_ref()), receive.as_ref().and_then(|r| r.body.as_ref())]
            .into_iter()
            .flatten()
            .collect();
        cast::with_close(everyone, &close, first, last)
    };
    Ok(Play { set, set_stats, receive, attack, court, from_ms, to_ms, summary })
}

/// The most open part of `zones`, in words, for a hitter at `hit`.
fn best_open(zones: &Zones, theirs: Half, hit: V3) -> Option<String> {
    let n = usize::from(zones.across);
    let cell = f64::from(zones.cell);
    let (i, g) = zones.good.iter().enumerate().filter(|(_, g)| **g > 0.0).max_by(|a, b| a.1.total_cmp(b.1))?;
    let p = theirs.place(((i % n) as f64 + 0.5) * cell, ((i / n) as f64 + 0.5) * cell, 0.0);
    let deep = theirs.off(p);
    let depth = if deep < 3.0 { "short" } else if deep < 6.0 { "mid-court" } else { "deep" };
    let line = (p[0] - hit[0]).abs() < 2.5;
    let way = if line { "down the line" } else { "cross-court" };
    Some(format!("{depth} {way}, about {} in front of the end line ({} spare)", metres(9.0 - deep), seconds(f64::from(*g))))
}
