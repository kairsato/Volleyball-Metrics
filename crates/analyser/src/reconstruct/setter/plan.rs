//! The better set end to end: from the pass, where the setter could have been
//! waiting for the ball, and in time; and from where the hitter was, where they
//! could attack it with room for an approach, and how high a set gives them the
//! time to get there. See DECISIONS.md, "Setter studio".

use super::aim::{Half, Target, flight};
use super::rig::level;
use super::timing::Trace;
use super::{UP, V3, add, cross, dot, length, scale, sub};

/// How a player gets from standing to standing: speeding up, at most so
/// fast, slowing down.
#[derive(Clone, Copy, Debug)]
pub struct Mover {
    pub accel: f64,
    pub decel: f64,
    pub top: f64,
}

/// A setter getting to the ball. Speeding up averages what the players of these
/// videos were measured at when they really went: 82 bursts read closely in one
/// match averaged 3.0 m/s² at the middle, 4.0 at the quicker quarter and 4.9 at
/// the quickest tenth. In match play anything over 3 to 4 counts as high. The
/// 7 taken before was a sprinter's first step held all the way.
pub const SETTER: Mover = Mover { accel: 4.5, decel: 5.5, top: 4.6 };
/// A passer getting to the ball: low, shuffling short ways, so a little slower
/// than a setter running to the net.
pub const PASSER: Mover = Mover { accel: 4.2, decel: 5.5, top: 4.0 };
/// A hitter getting off the net to start their approach, backing off.
pub const BACKING: Mover = Mover { accel: 2.6, decel: 3.5, top: 2.6 };

/// How far something has gone `t` seconds into getting up to `peak` over `over`
/// seconds: pushing off gently, hardest halfway and easing on to full speed, as
/// people do, not all at once. It averages the same as a steady push.
fn up_to(peak: f64, over: f64, t: f64) -> f64 {
    use std::f64::consts::PI;
    let t = t.clamp(0.0, over);
    0.5 * peak * (t - over / PI * (PI * t / over.max(1e-9)).sin())
}

impl Mover {
    /// Seconds to go `d` metres.
    pub fn time(&self, d: f64) -> f64 {
        let (a, b, top) = (self.accel, self.decel, self.top);
        let ramps = top * top / (2.0 * a) + top * top / (2.0 * b);
        if d >= ramps {
            top / a + top / b + (d - ramps) / top
        } else {
            let peak = (2.0 * d * a * b / (a + b)).sqrt();
            peak / a + peak / b
        }
    }

    /// How far they can get, and be stopped, in `t` seconds.
    pub fn distance(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        let (mut lo, mut hi) = (0.0, 40.0);
        for _ in 0..50 {
            let mid = (lo + hi) / 2.0;
            if self.time(mid) <= t { lo = mid } else { hi = mid }
        }
        lo
    }

    /// How far along a run of `d` metres it is after `t` seconds.
    pub fn along(&self, d: f64, t: f64) -> f64 {
        let (a, b) = (self.accel, self.decel);
        let whole = self.time(d);
        if t <= 0.0 {
            return 0.0;
        }
        if t >= whole {
            return d;
        }
        let ramps = self.top * self.top / (2.0 * a) + self.top * self.top / (2.0 * b);
        let peak = if d >= ramps { self.top } else { (2.0 * d * a * b / (a + b)).sqrt() };
        let (up, down) = (peak / a, peak / b);
        if t <= up {
            up_to(peak, up, t)
        } else if t <= whole - down {
            0.5 * peak * up + peak * (t - up)
        } else {
            d - up_to(peak, down, whole - t)
        }
    }
}

/// How long a player takes to read a ball and be moving, after it is played.
pub const REACTION_S: f64 = 0.3;
/// How long before the ball arrives a setter should be stopped and ready.
pub const SETTLED_S: f64 = 0.25;
/// With time to spare, how early a player gets there: no need to sprint, only
/// to be still and ready.
const EARLY_S: f64 = 0.45;
/// The nearest the middle of a body comes to the net.
const CLEAR_M: f64 = 0.45;

/// How the better setter meets the ball.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Under it and still, meeting it at the best height.
    Best,
    /// At the best height, but only just there: no time to be still first.
    Just,
    /// There and still, but only once it had come lower.
    Lower,
    /// Not there in time to play it overhead at all.
    Late,
    /// No time to get anywhere better than where they really played it: the
    /// better one is made there.
    Held,
}

impl Reach {
    pub fn key(self) -> &'static str {
        match self {
            Reach::Best => "best",
            Reach::Just => "just",
            Reach::Lower => "lower",
            Reach::Late => "late",
            Reach::Held => "held",
        }
    }
}

/// Where and when the setter should meet the ball.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub leave_ms: i64,
    pub arrive_ms: i64,
    pub contact_ms: i64,
    /// Where they stand, on the floor.
    pub feet: V3,
    /// Where the ball is met.
    pub ball: V3,
    pub reach: Reach,
}

impl Spot {
    /// The same, at the pace it needs: with time to spare they jog there and
    /// are still a moment before it comes, rather than sprint and stand.
    pub fn eased(self) -> Spot {
        let run = (self.arrive_ms - self.leave_ms).max(0);
        let early = self.contact_ms - (EARLY_S * 1000.0) as i64;
        Spot { arrive_ms: early.min(self.leave_ms + run * 8 / 5).max(self.arrive_ms), ..self }
    }
}

/// The spot to meet the incoming ball from, for a setter who was at `start`
/// when it was passed at `pass_ms`. `ball(t)` is where the ball would be,
/// untouched; `offset` is where a setter's hands meet the ball from their feet,
/// along the floor; `best` the height to meet it at, `lowest` the lowest it can
/// be played overhead.
#[allow(clippy::too_many_arguments)]
pub fn spot(
    ball: &dyn Fn(i64) -> Option<V3>,
    pass_ms: i64,
    until_ms: i64,
    start: V3,
    offset: V3,
    best: f64,
    lowest: f64,
    half: Half,
    mover: &Mover,
) -> Option<Spot> {
    let at = |when: i64, b: V3| {
        let mut feet = sub([b[0], b[1], 0.0], [offset[0], offset[1], 0.0]);
        if half.off(feet) < CLEAR_M {
            let fix = half.place(half.across(feet), CLEAR_M, 0.0);
            feet = [feet[0], fix[1], 0.0];
        }
        let d = length(sub(feet, [start[0], start[1], 0.0]));
        let leave = pass_ms + (REACTION_S * 1000.0) as i64;
        let arrive = leave + (mover.time(d) * 1000.0).round() as i64;
        (feet, leave, arrive, arrive + (SETTLED_S * 1000.0) as i64 <= when, arrive <= when)
    };
    let mut was: Option<V3> = None;
    let mut crossed = false;
    // Never there in time: as near as they get, as late as it can be played.
    let mut last: Option<Spot> = None;
    let mut when = pass_ms + 250;
    while when <= until_ms {
        let Some(b) = ball(when) else {
            when += 10;
            continue;
        };
        let falling = was.is_some_and(|w| b[2] <= w[2]);
        was = Some(b);
        when += 10;
        let now = when - 10;
        if !falling || b[2] < 0.5 {
            continue;
        }
        let (feet, leave, arrive, there, just) = at(now, b);
        let made = Spot { leave_ms: leave, arrive_ms: arrive, contact_ms: now, feet, ball: b, reach: Reach::Late };
        if b[2] <= best + 0.03 && !crossed {
            crossed = true;
            if there {
                return Some(Spot { reach: Reach::Best, ..made });
            }
            if just {
                return Some(Spot { reach: Reach::Just, ..made });
            }
        }
        if crossed && just {
            let reach = if b[2] >= lowest { Reach::Lower } else { Reach::Late };
            return Some(Spot { reach, ..made });
        }
        if crossed {
            last = Some(made);
        }
    }
    last
}

/// Where a receiver should meet a ball that `ball(t)` has coming at them, struck
/// at `struck_ms`: somewhere they can be, and be still, before it gets there,
/// from `start` and at their own pace, as near as may be to a good height (from
/// `good.0` to `good.1`) and to where they really played it. `feet(b, t)` is
/// where they stand to meet it at `b`. Nothing if there is no such place: then
/// they can do no better than where they were.
pub fn receive(
    ball: &dyn Fn(i64) -> Option<V3>,
    struck_ms: i64,
    until_ms: i64,
    start: V3,
    feet: &dyn Fn(V3) -> V3,
    good: (f64, f64),
    played: Option<V3>,
    mover: &Mover,
) -> Option<Spot> {
    let leave = struck_ms + (REACTION_S * 1000.0) as i64;
    let mut best: Option<(f64, Spot)> = None;
    let mut when = leave + 60;
    while when <= until_ms {
        let now = when;
        when += 10;
        let Some(b) = ball(now).filter(|b| b[2] >= 0.45) else { continue };
        let place = feet(b);
        let d = length(sub(place, [start[0], start[1], 0.0]));
        // A shift of the feet as they play it is no run.
        let arrive = leave + if d < 0.15 { 0 } else { (mover.time(d) * 1000.0).round() as i64 };
        let spare = (now - arrive) as f64 / 1000.0;
        if spare < 0.0 {
            continue;
        }
        let off = (good.0 - b[2]).max(b[2] - good.1).max(0.0);
        let middle = (b[2] - 0.5 * (good.0 + good.1)).abs();
        let cost = 3.0 * off + 0.3 * middle
            + 1.5 * (SETTLED_S - spare).max(0.0)
            + 0.25 * d
            + 0.15 * played.map_or(0.0, |p| length(sub(b, p)));
        if best.as_ref().is_none_or(|c| cost < c.0) {
            let reach = if spare >= SETTLED_S { Reach::Best } else { Reach::Just };
            best = Some((cost, Spot { leave_ms: leave, arrive_ms: arrive, contact_ms: now, feet: place, ball: b, reach }));
        }
    }
    best.map(|b| b.1)
}

/// How a hitter gets to the ball.
#[derive(Clone, Copy, Debug)]
pub struct Approach {
    /// Where they were at `start_ms`, on the floor.
    pub start: V3,
    /// Where the approach starts, where they take off and where the ball is hit.
    pub from: V3,
    pub takeoff: V3,
    pub hit: V3,
    /// Which way they approach, along the floor.
    pub way: V3,
    /// When the ball is set, and when they were at `start`: then or before.
    pub set_ms: i64,
    pub start_ms: i64,
    /// When they set off to where the approach starts, start it, leave the
    /// floor and hit the ball.
    pub move_ms: i64,
    pub approach_ms: i64,
    pub takeoff_ms: i64,
    pub hit_ms: i64,
    /// How high they jump.
    pub jump: f64,
    /// How high the set peaks, and how long it is in the air.
    pub apex: f64,
    pub flight_s: f64,
    /// The time they need from the set to the hit, and whether the set gives it.
    pub needed_s: f64,
    pub rushed: bool,
    /// Their approach is this long.
    pub run_up: f64,
    /// How fast it gets, and how hard they speed up to it.
    pub speed: f64,
    pub accel: f64,
    /// How they get back to where it starts.
    pub backing: Mover,
    /// Their launch: how fast and which way the ball leaves the setter.
    pub launch: V3,
}

/// What one hitter can do (`athlete`).
#[derive(Clone, Copy, Debug)]
pub struct Hitting {
    /// How high their palm meets a ball, stood, and how high they jump.
    pub reach: f64,
    pub jump: f64,
    /// How long an approach they take, how fast it gets and how hard they
    /// speed up.
    pub run_up: f64,
    pub speed: f64,
    pub accel: f64,
    /// How they get back off the net first.
    pub backing: Mover,
    pub right_handed: bool,
}

impl Hitting {
    /// The same player's next attack after the one that went as `was`: up to a
    /// seventh faster into it, a fifth harder up to that speed, and 12 cm higher
    /// or halfway to their best jump, but never past what they can do.
    pub fn stepped_up(self, was: &Trace) -> Hitting {
        let before = -(PLANT_S as f32) + was.takeoff;
        let push = was.points.iter().filter(|p| p[0] < before).map(|p| f64::from(p[2])).fold(0.0, f64::max);
        // Pushed off as people do, the hardest is over half as much again as
        // it averages.
        let average = push / std::f64::consts::FRAC_PI_2;
        let (fastest, jump) = (f64::from(was.fastest), f64::from(was.jump));
        Hitting {
            speed: self.speed.min((1.15 * fastest + 0.1).max(2.2)),
            accel: self.accel.min((1.2 * average).max(2.8)),
            jump: self.jump.min((jump + 0.12).max((jump + self.jump) / 2.0)),
            ..self
        }
    }
}

/// From the heel of the last long step going down to leaving the floor.
pub const PLANT_S: f64 = 0.3;
/// How fast they still drift in as they leave the floor: most of the run is
/// turned into the jump.
const DRIFT: f64 = 1.1;
/// How far behind the ball the middle of the body is as it is hit, so that it
/// is in front of the hitting shoulder; and how far to the side.
const BEHIND_BALL_M: f64 = 0.32;
const BESIDE_BALL_M: f64 = 0.18;

/// How fast the run gets over `run` metres, and how long that takes: speeding up
/// all the way if it is short, else up to `speed` and holding it.
fn run_in(run: f64, speed: f64, accel: f64) -> (f64, f64) {
    let run = run.max(0.2);
    let ramp = speed * speed / (2.0 * accel);
    if run <= ramp {
        let peak = (2.0 * accel * run).sqrt();
        (peak, peak / accel)
    } else {
        (speed, speed / accel + (run - ramp) / speed)
    }
}

/// An approach of `run_up` metres to take-off: how far of it is run in, how fast
/// that gets and how long it takes. The rest is the plant, slowing from that to
/// the drift.
fn parts(run_up: f64, speed: f64, accel: f64) -> (f64, f64, f64) {
    let mut peak = speed;
    let mut out = (run_up, speed, 0.0);
    // How much the plant covers depends on how fast it is come into.
    for _ in 0..6 {
        let run = (run_up - 0.5 * (peak + DRIFT) * PLANT_S).max(0.2);
        let (p, t) = run_in(run, speed, accel);
        peak = p;
        out = (run, p, t);
    }
    out
}

/// The time an approach of `run_up` metres takes to take-off.
pub fn approach_time(run_up: f64, speed: f64, accel: f64) -> f64 {
    PLANT_S + parts(run_up, speed, accel).2
}

/// Seconds from take-off to the top of a jump `jump` high.
pub fn rise(jump: f64) -> f64 {
    (2.0 * jump / 9.81).sqrt()
}

impl Approach {
    /// Where the middle of their body is over the floor at `t` ms: stood, back
    /// to where the approach starts, in from there slow to fast, slowed by the
    /// plant into the jump, and drifting on in the air.
    pub fn ground(&self, t: f64) -> V3 {
        let (go, off) = (self.approach_ms as f64, self.takeoff_ms as f64);
        if t < go {
            let back = length(sub(self.from, self.start));
            if back < 0.05 {
                return self.start;
            }
            let given = ((self.approach_ms - self.move_ms) as f64 / 1000.0).max(0.05);
            let share = ((t - self.move_ms as f64) / 1000.0 / given).clamp(0.0, 1.0);
            let gone = self.backing.along(back, share * self.backing.time(back));
            return add(self.start, scale(sub(self.from, self.start), gone / back));
        }
        let line = sub(self.takeoff, self.from);
        let whole = length(line).max(1e-6);
        let (_, peak, takes) = parts(whole, self.speed, self.accel);
        let plant = off - PLANT_S * 1000.0;
        if t < plant {
            // Fitted to the time there is, which is the time it takes but for rounding.
            let s = (t - go) / (plant - go).max(1.0) * takes;
            let ramp = peak / self.accel;
            let gone = if s < ramp { up_to(peak, ramp, s) } else { 0.5 * peak * ramp + peak * (s - ramp) };
            return add(self.from, scale(line, gone / whole));
        }
        if t < off {
            let left = (off - t) / 1000.0;
            let gone = whole - DRIFT * left - up_to(peak - DRIFT, PLANT_S, left);
            return add(self.from, scale(line, gone / whole));
        }
        // Down again as far on as up, then stood.
        let air = ((t - off) / 1000.0).min(2.0 * rise(self.jump));
        let landed = ((t - off) / 1000.0 - 2.0 * rise(self.jump)).max(0.0);
        let slowing = 0.3;
        add(self.takeoff, scale(self.way, DRIFT * (air + (up_to(1.0, slowing, slowing) - up_to(1.0, slowing, (slowing - landed).max(0.0))))))
    }
}

/// Where a hitter was before their attack.
pub struct Was<'a> {
    /// Where they stood, at any moment they were seen.
    pub at: &'a dyn Fn(i64) -> Option<V3>,
    /// From when they can be on their way: once the pass is up. Hitters get off
    /// the net while the setter waits for the ball, not when it is set.
    pub since_ms: i64,
    /// Where and when they really started their approach, if that was read.
    pub went: Option<(V3, i64)>,
}

/// One way for a hitter to get to the ball: from where, and when.
#[derive(Clone, Copy)]
struct Go {
    start_ms: i64,
    start: V3,
    from: V3,
    takeoff: V3,
    way: V3,
    run: f64,
    /// Seconds getting to where the approach starts, and from there to the hit.
    moving: f64,
    lead: f64,
}

/// What each second of starting before the set, or of a higher set than aimed
/// for, and a whole approach given up, count for against one another.
const COSTS: (f64, f64, f64) = (1.0, 1.2, 1.5);
/// The longest before the set hitters come in for it: the earliest of those
/// measured here left a third of a second before it, most as it was set or
/// after. Going earlier than that is guessing, and counts for much more.
const AHEAD_S: f64 = 0.35;
const GUESSING: f64 = 5.0;

/// How a hitter gets to the target `goal`, set from `contact` at `contact_ms`,
/// with their own approach and jumping as high as they need. `start` is where
/// they were as it was set, `was` where they were before. They start their
/// approach from where they really did, or, if that was too near the net, up to
/// half a metre further back. Nobody is hurried past what they can do: what
/// time the set doesn't give, they find by going earlier, by a set a little
/// higher, as far as `goal` allows, or by a shorter approach, whichever changes
/// least.
#[allow(clippy::too_many_arguments)]
pub fn approach(
    half: Half,
    start: V3,
    was: &Was,
    contact: V3,
    contact_ms: i64,
    goal: &Target,
    own: &Hitting,
) -> Option<Approach> {
    let Hitting { run_up, speed, accel, right_handed, .. } = *own;
    let hit = goal.at;
    let jump = (hit[2] - own.reach).clamp(0.15, own.jump.max(0.15));
    let into_net = level(sub(half.place(4.5, 0.0, 0.0), half.place(4.5, 1.0, 0.0)));
    let floor = [hit[0], hit[1], 0.0];
    let side = if right_handed { 1.0 } else { -1.0 };
    let solve = |apex: f64| flight(contact, hit, apex);
    let aimed = solve(goal.apex);
    let longest = solve(goal.apex_range.1).or(aimed)?.1;
    let given = aimed.map_or(longest, |s| s.1);

    // One way: from where they were at `start_ms`, an approach of this share of
    // their usual one, or from where they really started it.
    let go = |start_ms: i64, share: Option<f64>, here: bool| -> (Go, f64) {
        let start = (was.at)(start_ms).filter(|_| start_ms != contact_ms).unwrap_or(start);
        let start = [start[0], start[1], 0.0];
        let own_from = was.went.filter(|_| !here).map_or(start, |w| [w.0[0], w.0[1], 0.0]);
        // In towards the hit from where they are, never along or away from the net.
        let from_start = sub(floor, own_from);
        let mut way = if length(from_start) > 1.0 { level(from_start) } else { into_net };
        if dot(way, into_net) < 0.4 {
            way = level(add(way, scale(into_net, 0.8)));
        }
        // They leave the floor behind the ball and drift into it, the ball in
        // front of the hitting shoulder.
        let takeoff = sub(floor, add(scale(way, BEHIND_BALL_M + DRIFT * rise(jump)), scale(cross(way, UP), side * BESIDE_BALL_M)));
        let behind = dot(sub(own_from, takeoff), scale(way, -1.0));
        let from = share.map_or(own_from, |k| sub(takeoff, scale(way, k * run_up)));
        let back = length(sub(from, start));
        // Nobody steps back a foot's length first: they go from where they are.
        let (from, moving) = if back > 0.3 { (from, 0.2 + own.backing.time(back)) } else { (start, 0.0) };
        let run = length(sub(takeoff, from));
        (Go { start_ms, start, from, takeoff, way, run, moving, lead: approach_time(run, speed, accel) + rise(jump) }, behind)
    };
    // They can't be waiting where they started from later than they left it.
    let latest = was.went.map_or(contact_ms, |w| w.1.min(contact_ms));
    let earliest = was.since_ms.min(latest);
    let mut best: Option<(f64, Go, f64)> = None;
    let mut start_ms = latest;
    loop {
        let (straight, behind) = go(start_ms, None, false);
        // Room enough for at least two steps: the approach starts where they
        // start it, shorter or longer.
        let mut ways: Vec<(Go, f64)> = if behind >= 0.5 * run_up {
            vec![(straight, 0.0)]
        } else {
            let most = if was.went.is_some() { (behind + 0.5).max(0.5 * run_up) } else { run_up };
            [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.35]
                .into_iter()
                .filter(|k| k * run_up <= most + 1e-6)
                .map(|k| (go(start_ms, Some(k), false).0, 1.0 - k))
                .collect()
        };
        // Or in from where they are by then, not getting back to it first.
        let (straight, behind) = go(start_ms, None, true);
        if was.went.is_some() && behind >= 0.25 * run_up {
            // Stopping first, if they were on the move, costs them.
            let on_the_move = (was.at)(start_ms - 60).zip((was.at)(start_ms + 60)).map_or(0.0, |(a, b)| length(sub(b, a)) / 0.12);
            ways.push((straight, (1.0 - behind / run_up).max(0.0) + 0.2 * on_the_move));
        }
        for (g, less) in ways {
            let from_set = g.moving + g.lead - (contact_ms - start_ms) as f64 / 1000.0;
            let lasts = from_set.max(given).min(longest.max(given));
            let short = (from_set - lasts).max(0.0);
            let off_ms = start_ms + (1000.0 * g.moving) as i64;
            let guessed = (latest.min(contact_ms - (1000.0 * AHEAD_S) as i64) - off_ms).max(0) as f64 / 1000.0;
            let cost = COSTS.0 * (latest - start_ms) as f64 / 1000.0 + GUESSING * guessed + COSTS.1 * (lasts - given) + COSTS.2 * less + 10.0 * short;
            if best.as_ref().is_none_or(|b| cost < b.0 - 1e-9) {
                best = Some((cost, g, from_set));
            }
        }
        if start_ms <= earliest {
            break;
        }
        start_ms = (start_ms - 50).max(earliest);
    }
    let (_, g, needed) = best?;
    // The set: as high as the aim wants, or higher, till it gives the time.
    let mut apex = goal.apex;
    let mut set = solve(apex);
    while set.is_some_and(|s| s.1 < needed) && apex < goal.apex_range.1 {
        apex = (apex + 0.05).min(goal.apex_range.1);
        set = solve(apex);
    }
    let (launch, flight_s) = set.or_else(|| solve(goal.apex))?;
    let rushed = flight_s + 0.05 < needed;
    let ms = |s: f64| (s * 1000.0).round() as i64;
    let hit_ms = contact_ms + ms(flight_s);
    let takeoff_ms = hit_ms - ms(rise(jump));
    let run_in = g.lead - rise(jump);
    let (move_ms, approach_ms) = {
        let approach_ms = takeoff_ms - ms(run_in);
        let move_ms = approach_ms - ms(g.moving);
        if move_ms >= g.start_ms {
            (move_ms, approach_ms)
        } else {
            // There is no more time than this: each part as much quicker.
            let k = (takeoff_ms - g.start_ms) as f64 / 1000.0 / (g.moving + run_in);
            (g.start_ms, g.start_ms + ms(k * g.moving))
        }
    };
    Some(Approach {
        start: g.start,
        from: g.from,
        takeoff: g.takeoff,
        hit,
        way: g.way,
        set_ms: contact_ms,
        start_ms: g.start_ms,
        move_ms,
        approach_ms,
        takeoff_ms,
        hit_ms,
        jump,
        apex,
        flight_s,
        needed_s: needed,
        rushed,
        run_up: g.run,
        speed,
        accel,
        backing: own.backing,
        launch,
    })
}

#[cfg(test)]
mod tests {
    use super::super::aim::{Aim, target};
    use super::*;

    #[test]
    fn a_run_speeds_up_and_stops_where_it_was_going() {
        let m = SETTER;
        for d in [0.4, 1.5, 3.0, 6.0] {
            let t = m.time(d);
            assert!((m.along(d, t) - d).abs() < 1e-9);
            assert!(m.along(d, t / 2.0) > 0.0 && m.along(d, t / 2.0) < d);
            // Never faster than the top speed.
            assert!(d / t <= m.top);
        }
        // Three metres takes about a second and a half, stopping included.
        assert!((1.3..1.7).contains(&m.time(3.0)), "{}", m.time(3.0));
    }

    #[test]
    fn nobody_speeds_up_harder_than_people_do() {
        // Every movement a better play is made of: pushing off gently, and never
        // harder than the quickest bursts seen (7.5 m/s² at their peak).
        let check = |at: &dyn Fn(f64) -> f64, to: f64, name: &str| {
            let h = 0.01;
            let n = (to / h) as i32;
            for i in 1..n {
                let t = f64::from(i) * h;
                let a = (at(t + h) - 2.0 * at(t) + at(t - h)) / (h * h);
                // The plant brakes harder than anyone speeds up.
                assert!((-13.5..7.7).contains(&a), "{name}: {a} m/s² at {t}");
            }
        };
        for m in [SETTER, PASSER, BACKING] {
            for d in [0.5, 2.0, 5.0] {
                check(&|t| m.along(d, t), m.time(d), "a run");
            }
        }
        let half = Half::of(4.0);
        let goal = target(Aim::Outside, half, [6.0, 8.0, 2.3], 2.43, 2.9);
        for start in [[1.0, 4.0, 0.0], [1.0, 5.5, 0.0], [0.8, 5.0, 0.0]] {
            let a = approach(half, start, &still(-1000), [6.0, 8.0, 2.3], 0, &goal, &OWN).unwrap();
            let begin = a.start_ms as f64;
            let from = a.ground(begin);
            check(&|t| length(sub(a.ground(begin + t * 1000.0), from)), (a.hit_ms as f64 - begin) / 1000.0 - 0.02, "an approach");
            // It is fastest going into the plant, and is where it should be.
            assert!(length(sub(a.ground(a.takeoff_ms as f64), a.takeoff)) < 1e-6);
            let speed = |t: f64| length(sub(a.ground(t + 10.0), a.ground(t - 10.0))) / 0.02;
            let plant = a.takeoff_ms as f64 - PLANT_S * 1000.0;
            assert!(speed(plant - 20.0) > 0.9 * a.speed.min(3.0), "{}", speed(plant - 20.0));
        }
    }

    #[test]
    fn the_setter_meets_the_ball_at_its_best_height_when_they_can_get_there() {
        let half = Half::of(4.0);
        // A pass up to 4 m, drifting towards the net at 1 m/s.
        let ball = |t: i64| {
            let s = t as f64 / 1000.0;
            Some([6.0, 6.0 + 1.0 * s, 0.8 + 8.0 * s - 0.5 * 9.81 * s * s])
        };
        let near = spot(&ball, 0, 3000, [6.0, 7.0, 0.0], [0.0, 0.2, 0.0], 2.2, 1.9, half, &SETTER).unwrap();
        assert_eq!(near.reach, Reach::Best);
        assert!((near.ball[2] - 2.2).abs() < 0.1);
        assert!(near.contact_ms - near.arrive_ms >= 250);
        // From further back they are there only just in time, and from further
        // still only as it comes lower.
        let further = spot(&ball, 0, 3000, [6.0, 5.8, 0.0], [0.0, 0.2, 0.0], 2.2, 1.9, half, &SETTER).unwrap();
        assert_eq!(further.reach, Reach::Just);
        let far = spot(&ball, 0, 3000, [6.0, 5.4, 0.0], [0.0, 0.2, 0.0], 2.2, 1.6, half, &SETTER).unwrap();
        assert!(far.contact_ms > near.contact_ms);
        assert!(matches!(far.reach, Reach::Lower | Reach::Late), "{:?}", far.reach);
    }

    /// A hitter stood where they are till the set, who may go from `since_ms`.
    fn still(since_ms: i64) -> Was<'static> {
        Was { at: &|_| None, since_ms, went: None }
    }

    #[test]
    fn a_hitter_with_no_time_goes_earlier_and_is_never_hurried() {
        let half = Half::of(4.0);
        let contact = [6.0, 8.0, 2.3];
        // A low, fast set to someone stood at the net, who saw the pass two
        // seconds and a half before.
        let goal = Target { apex: 3.0, apex_range: (2.9, 3.3), ..target(Aim::Outside, half, contact, 2.43, 2.9) };
        for start in [[0.8, 8.3, 0.0], [1.0, 7.0, 0.0], [1.0, 4.5, 0.0]] {
            let a = approach(half, start, &still(-2500), contact, 0, &goal, &OWN).unwrap();
            assert!(!a.rushed && a.start_ms >= -2500, "{a:?}");
            let speed = |t: i64| length(sub(a.ground(t as f64 + 10.0), a.ground(t as f64 - 10.0))) / 0.02;
            let fastest = (a.start_ms..a.hit_ms).step_by(10).map(speed).fold(0.0, f64::max);
            assert!(fastest < 1.05 * OWN.speed, "{fastest}");
            for t in (a.start_ms..a.takeoff_ms - 320).step_by(10) {
                let push = (speed(t + 20) - speed(t - 20)) / 0.04;
                assert!(push < 7.7, "{push} at {t} from {start:?}");
            }
        }
    }

    const OWN: Hitting = Hitting { reach: 2.35, jump: 0.7, run_up: 3.0, speed: 3.6, accel: 4.5, backing: BACKING, right_handed: true };

    #[test]
    fn a_receiver_is_only_sent_where_they_can_get_to() {
        let stand = |b: V3| [b[0], b[1] + 0.6, 0.0];
        // A float serve: a second and a quarter in the air, down past the waist
        // a metre and a half from them. There, and still.
        let serve = |t: i64| {
            let s = t as f64 / 1000.0;
            Some([4.0, 0.0 + 11.0 * s, 2.4 + 5.0 * s - 0.5 * 9.81 * s * s])
        };
        let go = |start: V3| receive(&serve, 0, 1500, start, &stand, (0.75, 1.15), None, &PASSER);
        let made = go([4.5, 14.2, 0.0]).unwrap();
        assert!(made.reach == Reach::Best && (0.7..1.2).contains(&made.ball[2]), "{made:?}");
        assert!(made.contact_ms - made.arrive_ms >= 250);
        for start in [[5.0, 14.0, 0.0], [2.5, 13.0, 0.0], [4.0, 15.0, 0.0]] {
            let Some(s) = go(start) else { continue };
            // Never further than they could go in the time.
            let d = length(sub(s.feet, start));
            assert!(d < 0.15 || PASSER.time(d) <= (s.contact_ms - 300) as f64 / 1000.0 + 0.01, "{d} {s:?}");
        }
        // Tipped over fast from close by, 0.6 s away and chest high as it passes:
        // nowhere better can be reached, so none is offered.
        let tip = |t: i64| {
            let s = t as f64 / 1000.0;
            Some([0.7 + 6.3 * s, 6.8 + 12.0 * s, 2.5 + 1.0 * s - 0.5 * 9.81 * s * s])
        };
        assert!(receive(&tip, 0, 900, [4.7, 14.5, 0.0], &stand, (0.75, 1.15), Some([4.5, 14.2, 1.4]), &PASSER)
            .is_none_or(|s| length(sub(s.feet, [4.7, 14.5, 0.0])) < 0.4));
    }

    #[test]
    fn a_slower_hitter_gets_more_time() {
        let half = Half::of(4.0);
        let goal = target(Aim::Outside, half, [6.0, 8.0, 2.3], 2.43, 2.7);
        let made = |own: Hitting| approach(half, [1.0, 5.0, 0.0], &still(0), [6.0, 8.0, 2.3], 0, &goal, &own).unwrap();
        let (quick, slow) = (made(OWN), made(Hitting { speed: 2.3, ..OWN }));
        assert!(slow.needed_s > quick.needed_s + 0.2);
        assert!(slow.apex > quick.apex, "{} {}", slow.apex, quick.apex);
        assert!((1.0..1.6).contains(&approach_time(3.0, 3.6, 4.5)), "{}", approach_time(3.0, 3.6, 4.5));
    }

    #[test]
    fn a_hitter_at_the_net_backs_off_and_gets_a_higher_set() {
        let half = Half::of(4.0);
        let goal = target(Aim::Outside, half, [6.0, 8.0, 2.3], 2.43, 2.9);
        let contact = [6.0, 8.0, 2.3];
        let deep = approach(half, [1.0, 4.5, 0.0], &still(0), contact, 0, &goal, &OWN).unwrap();
        let tight = approach(half, [0.8, 8.3, 0.0], &still(0), contact, 0, &goal, &OWN).unwrap();
        assert!(tight.needed_s > deep.needed_s);
        assert!(tight.apex >= deep.apex);
        // The approach is in towards the net, and they meet the ball after the set.
        assert!(half.off(deep.from) > half.off(deep.takeoff));
        assert!(deep.hit_ms > deep.takeoff_ms && deep.takeoff_ms > deep.approach_ms);
    }
}
