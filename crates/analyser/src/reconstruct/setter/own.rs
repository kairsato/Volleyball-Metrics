//! A better attack made of the player's own: their run, jump and swing as they
//! were read, put right in time and place. They start when they should, speed up
//! into the jump, leave the floor behind the ball and meet it at the top, in
//! front of the hitting shoulder. Their steps stay their own: a foot on the
//! floor stays where it is put down, and the legs and hitting arm bend to suit.
//! Someone whose attack wasn't read well enough gets the made one (`hitter`).

use super::super::bodies::{Body, PoseFrame};
use super::plan::{Approach, rise};
use super::rig::{self, bend, ease};
use super::{HIPS, KNUCKLES, V3, add, body_at, dot, flat, length, lerp, mid, scale, sub, unit};

/// A foot this slow and this low is standing, in metres a second and metres.
const STOOD: (f64, f64) = (0.6, 0.2);
/// How far under the middle of the ball the knuckles are as it is hit.
const UNDER_M: f64 = 0.06;
/// How long before they start the better attack takes over from the real one,
/// at the most, and how long it takes to.
const SETTLE_MS: f64 = 400.0;
pub const TAKE_OVER_MS: f64 = 550.0;
/// How long before the hit the hand starts on its way to the ball.
const SWING_MS: f64 = 260.0;
/// Each leg: hip, knee, ankle, toes, heel.
const LEGS: [[usize; 5]; 2] = [[11, 13, 15, 17, 19], [12, 14, 16, 18, 20]];
/// Each arm: shoulder, elbow, wrist, and the hand's points.
const ARMS: [([usize; 3], [usize; 3]); 2] = [([5, 7, 9], [21, 23, 25]), ([6, 8, 10], [22, 24, 26])];

fn lerp1(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}

/// When a player's attack went: starting in, leaving the floor, hitting, and
/// landing; and how high they got.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times {
    pub set: f64,
    pub go: f64,
    pub takeoff: f64,
    pub hit: f64,
    pub landing: f64,
    pub jump: f64,
}

/// Where the middle of the body is over the floor at `t`, steadied.
pub fn ground(body: &Body, t: f64) -> Option<V3> {
    const STEADY_MS: f64 = 50.0;
    let from = body.frames.partition_point(|f| (f.t_ms as f64) < t - 3.0 * STEADY_MS);
    let (mut w, mut at) = (0.0, [0.0; 3]);
    for f in body.frames[from..].iter().take_while(|f| f.t_ms as f64 <= t + 3.0 * STEADY_MS) {
        let k = (-0.5 * ((f.t_ms as f64 - t) / STEADY_MS).powi(2)).exp();
        w += k;
        at = add(at, scale([f64::from(f.at[0]), f64::from(f.at[1]), 0.0], k));
    }
    (w > 0.3).then(|| scale(at, 1.0 / w))
}

/// Where they really went, brought to `place` by `at`, a little more all the
/// time from `since`: a better play made where they were goes on as they did.
pub fn led(body: &Body, place: V3, since: f64, at: f64) -> Option<impl Fn(f64) -> V3 + '_> {
    let seen = |f: &&PoseFrame| f.sure > 0.0;
    let first = body.frames.iter().find(seen)?.t_ms as f64;
    let last = body.frames.iter().rev().find(seen)?.t_ms as f64;
    let real = move |t: f64| {
        let t = t.clamp(first, last);
        ground(body, t).or_else(|| rig::between(body, t as i64).map(|(a, b, k)| flat(lerp(a.0, b.0, k))))
    };
    let off = flat(sub(place, real(at)?));
    Some(move |t: f64| real(t).map_or(flat(place), |p| add(p, scale(off, ease((t - since) / (at - since).max(200.0))))))
}

/// When the better attack `a` starts taking over from the real one: from when
/// they were near where it starts, so that nobody is stopped short on the run
/// there, nor sets off as early as they did only to wait. `None` when there is
/// nothing to go on from: not read yet, or first read already on the run.
pub fn takes_over(body: &Body, a: &Approach) -> Option<f64> {
    const NEAR_M: f64 = 0.25;
    let start = a.start_ms as f64;
    let first = body.frames.iter().find(|f| f.sure > 0.0)?.t_ms as f64;
    let mut since = start;
    while since > start - SETTLE_MS && ground(body, since - 20.0).is_some_and(|p| length(sub(p, flat(a.start))) <= NEAR_M) {
        since -= 20.0;
    }
    let running = velocity(body, first + 60.0).is_some_and(|v| length(v) > 0.8);
    (since >= first + if running { 200.0 } else { -100.0 }).then_some(since)
}

/// How fast that goes, along the floor.
pub fn velocity(body: &Body, t: f64) -> Option<V3> {
    Some(scale(sub(ground(body, t + 25.0)?, ground(body, t - 25.0)?), 1.0 / 0.05))
}

/// The attack `body` made at `hit_ms` off a set at `set_ms`, if it was read all
/// through, on both feet and off them as a jump goes.
pub fn times(body: &Body, set_ms: i64, hit_ms: i64) -> Option<Times> {
    const OFF: f32 = 0.05;
    let frames = &body.frames;
    // From a little before the set, as they came to where they start from.
    let part = frames.iter().filter(|f| (set_ms - 200..=hit_ms + 250).contains(&f.t_ms));
    let (seen, all) = part.clone().fold((0, 0), |n, f| (n.0 + usize::from(f.sure > 0.0), n.1 + 1));
    let gap = part.clone().zip(part.clone().skip(1)).map(|(a, b)| b.t_ms - a.t_ms).max()?;
    if part.clone().next()?.t_ms > set_ms - 100 || frames.last()?.t_ms < hit_ms + 250 || gap > 100 || seen * 5 < all * 4 {
        return None;
    }
    let top = (0..frames.len()).filter(|&i| (frames[i].t_ms - hit_ms).abs() <= 250).max_by(|&a, &b| frames[a].lift.total_cmp(&frames[b].lift))?;
    let jump = f64::from(frames[top].lift);
    let off = (0..=top).rev().find(|&i| frames[i].lift <= OFF)?;
    let down = (top..frames.len()).find(|&i| frames[i].lift <= OFF)?;
    let (takeoff, landing) = (frames[off].t_ms as f64, frames[down].t_ms as f64);
    let (hit, set) = (hit_ms as f64, set_ms as f64);
    // As high as it takes to be up that long, or it wasn't a jump.
    let fell = 9.81 * ((landing - takeoff) / 1000.0).powi(2) / 8.0;
    if jump < 0.12 || !(0.4..=2.5).contains(&(fell / jump)) || hit < takeoff + 60.0 || hit > landing - 40.0 || takeoff < set + 200.0 {
        return None;
    }
    // Back from the jump to when they last weren't coming in.
    let leaves = ground(body, takeoff)?;
    let mut go = takeoff - 300.0;
    while go > set.min(hit - 2600.0).max(frames[0].t_ms as f64 + 200.0) {
        let coming = dot(velocity(body, go)?, unit(sub(leaves, ground(body, go)?)));
        if coming < 0.6 {
            break;
        }
        // Faster than anyone comes in: they weren't read right.
        if coming > 5.5 {
            return None;
        }
        go -= 20.0;
    }
    Some(Times { set, go, takeoff, hit, landing, jump: 0.5 * (jump + fell.min(1.0)) })
}

/// The real moment shown at each moment of the better attack.
struct Clock {
    from: f64,
    real: Vec<f64>,
}

const STEP_MS: f64 = 5.0;

impl Clock {
    fn at(&self, t: f64) -> f64 {
        let x = (t - self.from) / STEP_MS;
        if x <= 0.0 {
            return self.real[0] + (t - self.from);
        }
        let i = x as usize;
        match (self.real.get(i), self.real.get(i + 1)) {
            (Some(a), Some(b)) => a + (b - a) * (x - i as f64),
            _ => self.real[self.real.len() - 1] + (t - self.from) - (self.real.len() - 1) as f64 * STEP_MS,
        }
    }

    /// When the better attack shows the real moment `r`.
    fn back(&self, r: f64) -> f64 {
        let i = self.real.partition_point(|&v| v < r);
        match (i.checked_sub(1).map(|j| self.real[j]), self.real.get(i)) {
            (Some(a), Some(&b)) => self.from + (i as f64 - 1.0 + (r - a) / (b - a).max(1e-6)) * STEP_MS,
            (None, _) => self.from + r - self.real[0],
            (Some(a), None) => self.from + (self.real.len() - 1) as f64 * STEP_MS + r - a,
        }
    }

    /// Phase by phase: waiting, coming in, up to the ball and down again. Coming
    /// in, their steps go with how far they have come, so that they quicken
    /// as the better run does.
    fn new(body: &Body, own: &Times, a: &Approach, cut: bool) -> Option<Clock> {
        let (start, go, off, hit) = (a.start_ms as f64, a.approach_ms as f64, a.takeoff_ms as f64, a.hit_ms as f64);
        let land = off + 2000.0 * rise(a.jump);
        let from = start.min(go) - 400.0;
        // How far along their own way in they were, moment by moment.
        let (first, last) = (ground(body, own.go)?, ground(body, own.takeoff)?);
        let way = unit(sub(last, first));
        let n = ((own.takeoff - own.go) / STEP_MS).ceil().max(1.0) as usize;
        let mut far = 0.0f64;
        let gone: Vec<f64> = (0..=n)
            .map(|i| {
                let p = ground(body, own.go + (own.takeoff - own.go) * i as f64 / n as f64)?;
                far = far.max(dot(sub(p, first), way));
                Some(far)
            })
            .collect::<Option<_>>()?;
        let whole = far.max(1e-6);
        let ideal = length(sub(a.takeoff, a.from)).max(1e-6);
        let real: Vec<f64> = (0..=((land + 700.0 - from) / STEP_MS) as usize)
            .map(|i| {
                let t = from + i as f64 * STEP_MS;
                if cut && t < go {
                    own.go - (go - t)
                } else if t <= start {
                    // As they were, till then.
                    t
                } else if t < go {
                    // Waiting as they waited, for as long as the better one does.
                    start + (own.go - start) * (t - start) / (go - start)
                } else if t < off {
                    let f = (t - go) / (off - go).max(1.0);
                    let come = length(sub(a.ground(t), a.from)) / ideal * whole;
                    let j = gone.partition_point(|&g| g < come).min(n);
                    let before = gone[j.saturating_sub(1)];
                    let k = if gone[j] > before { (come - before) / (gone[j] - before) } else { 1.0 };
                    let by_way = (j.saturating_sub(1) as f64 + k.clamp(0.0, 1.0)) / n as f64;
                    own.go + (own.takeoff - own.go) * (0.5 * by_way + 0.5 * f)
                } else if t < hit {
                    own.takeoff + (own.hit - own.takeoff) * (t - off) / (hit - off).max(1.0)
                } else if t < land {
                    own.hit + (own.landing - own.hit) * (t - hit) / (land - hit).max(1.0)
                } else {
                    own.landing + t - land
                }
            })
            .collect();
        // The corners between phases rounded off, always going forward.
        let wide = 12i64;
        let mut round: Vec<f64> = (0..real.len() as i64)
            .map(|i| {
                let reach = wide.min(i).min(real.len() as i64 - 1 - i);
                let (mut w, mut v) = (0.0, 0.0);
                for j in -reach..=reach {
                    let k = (-0.5 * (j as f64 * 2.5 / wide as f64).powi(2)).exp();
                    w += k;
                    v += k * real[(i + j) as usize];
                }
                v / w
            })
            .collect();
        for i in 1..round.len() {
            round[i] = round[i].max(round[i - 1] + 0.05);
        }
        Some(Clock { from, real: round })
    }
}

/// One foot down: from when to when in the better attack, and how far from
/// where it really was.
#[derive(Clone, Copy)]
struct Down {
    from: f64,
    to: f64,
    moved: V3,
}

/// How far the foot is from where it really was at `t`: the same all the while
/// it is down, and with the body, moved by `with`, halfway through a long swing.
fn moved(downs: &[Down], t: f64, with: V3) -> V3 {
    let i = downs.partition_point(|d| d.from <= t);
    let before = i.checked_sub(1).map(|j| downs[j]);
    if let Some(d) = before.filter(|d| t <= d.to) {
        return d.moved;
    }
    let next = downs.get(i);
    let since = before.map_or(f64::INFINITY, |d| t - d.to);
    let until = next.map_or(f64::INFINITY, |d| d.from - t);
    let line = match (before, next) {
        (Some(a), Some(b)) => lerp(a.moved, b.moved, ease(since / (since + until).max(1.0))),
        (Some(a), None) => a.moved,
        (None, Some(b)) => b.moved,
        (None, None) => with,
    };
    lerp(line, with, ease(since.min(until) / 160.0))
}

/// `body`'s attack, better: as `a` has it, at each of `times`. `hand` is the
/// hitting one, 0 the left.
pub fn better(body: &Body, own: &Times, a: &Approach, hand: usize, times: &[i64]) -> Option<Body> {
    // Going sooner than they did, their waiting is cut short, not hurried
    // through: from how they were straight into how they set off.
    let (from, sent) = (a.start_ms as f64, a.approach_ms as f64);
    let cut = own.go > from + 2.0 * (sent - from).max(0.0) + 50.0;
    let clock = Clock::new(body, own, a, cut)?;
    let at_hit = body_at(body, own.hit as i64)?;
    let (off, hit) = (a.takeoff_ms as f64, a.hit_ms as f64);
    let up = 2000.0 * rise(a.jump);
    let ball = sub(a.hit, [0.0, 0.0, UNDER_M]);

    // Behind the ball as they really were to it, as far as that is a good way.
    let held = sub(at_hit[KNUCKLES[hand]], mid(&at_hit, HIPS));
    let mut aside = flat(sub(sub(ball, a.ground(hit)), held));
    if length(aside) > 0.25 {
        aside = scale(aside, 0.25 / length(aside));
    }
    let gap = (a.approach_ms as f64, off);
    let floor = |t: f64| add(a.ground(t), scale(aside, ease((t - gap.0) / (gap.1 - gap.0).max(1.0))));
    // Where they really were till then, and on from there to the better way.
    let first = body.frames.first()?.t_ms as f64;
    let real_floor = |t: f64| ground(body, t.max(first));
    // They have settled there by the time they start, rather than set off as
    // early as they did and then stop.
    let since = takes_over(body, a);
    let floor = |t: f64| {
        let k = since.map_or(1.0, |s| ease((t - s) / TAKE_OVER_MS));
        if k >= 1.0 { floor(t) } else { real_floor(t).map_or_else(|| floor(t), |r| lerp(r, floor(t), k)) }
    };
    let pose = |t: f64| -> Option<([V3; 27], f64)> {
        // Waiting before they were read, stood as they first were.
        let r = if t < a.approach_ms as f64 { clock.at(t).max(first) } else { clock.at(t) };
        let at = |r: f64| -> Option<[V3; 27]> {
            let whole = r.floor() as i64;
            let (p, q) = (body_at(body, whole)?, body_at(body, whole + 1)?);
            Some(std::array::from_fn(|i| lerp(p[i], q[i], r - r.floor())))
        };
        let p = at(r)?;
        let k = ease((t - (sent - 250.0)) / 400.0);
        match at(t.max(first)).filter(|_| cut && k < 1.0) {
            // Each as they stand over their own feet, so nothing jumps.
            Some(was) => {
                let (a, b) = (mid(&was, HIPS), mid(&p, HIPS));
                Some((std::array::from_fn(|i| add(b, lerp(sub(was[i], a), sub(p[i], b), k))), r))
            }
            None => Some((p, r)),
        }
    };
    // How high a jump has the feet, of the way through it.
    let arc = |high: f64, f: f64| if (0.0..=1.0).contains(&f) { 4.0 * high * f * (1.0 - f) } else { 0.0 };
    let raised = |t: f64, r: f64| arc(a.jump, (t - off) / up) - arc(own.jump, (r - own.takeoff) / (own.landing - own.takeoff));

    // Each foot's time on the floor, found in what was read.
    let (r0, r1) = (clock.at(times.first().copied()? as f64), clock.at(times.last().copied()? as f64));
    let downs: [Vec<Down>; 2] = [0, 1].map(|side| {
        let ankle = LEGS[side][2];
        let mut out: Vec<Down> = Vec::new();
        let mut since: Option<f64> = None;
        let mut r = r0.max(body.frames[0].t_ms as f64);
        let end = r1.min(body.frames[body.frames.len() - 1].t_ms as f64);
        while r <= end {
            let stood = match (body_at(body, r as i64 - 20), body_at(body, r as i64 + 20)) {
                (Some(p), Some(q)) => {
                    let in_air = r > own.takeoff && r < own.landing;
                    !in_air && length(flat(sub(q[ankle], p[ankle]))) / 0.04 < STOOD.0 && p[ankle][2] < STOOD.1
                }
                _ => false,
            };
            match (stood, since) {
                (true, None) => since = Some(r),
                (false, Some(from)) => {
                    down(&mut out, body, &clock, &floor, from, r);
                    since = None;
                }
                _ => {}
            }
            r += 10.0;
        }
        if let Some(from) = since {
            down(&mut out, body, &clock, &floor, from, end);
        }
        out
    });

    // The body carried to the better place, its feet where they are put down.
    let mut made: Vec<(i64, [V3; 27], [V3; 27], [V3; 2])> = Vec::with_capacity(times.len());
    for &ms in times {
        let t = ms as f64;
        let Some((real, r)) = pose(t) else { continue };
        let hips = mid(&real, HIPS);
        let with = add(flat(sub(floor(t), hips)), [0.0, 0.0, raised(t, r)]);
        let p = real.map(|q| add(q, with));
        let feet = [0, 1].map(|side| {
            let m = moved(&downs[side], t, flat(with));
            add(real[LEGS[side][2]], [m[0], m[1], with[2]])
        });
        made.push((ms, real, p, feet));
    }
    if made.len() < 10 {
        return None;
    }
    // As much lower as it takes the legs to reach the floor, smoothly.
    let short: Vec<f64> = made
        .iter()
        .map(|(_, real, p, feet)| {
            (0..2)
                .map(|side| {
                    let [hip, knee, ankle, ..] = LEGS[side];
                    let leg = 0.995 * (length(sub(real[knee], real[hip])) + length(sub(real[ankle], real[knee])));
                    let over = length(flat(sub(feet[side], p[hip])));
                    let reach = (leg * leg - over * over).max(0.0).sqrt();
                    (p[hip][2] - feet[side][2] - reach).clamp(0.0, 0.25)
                })
                .fold(0.0, f64::max)
        })
        .collect();
    let lower = |i: usize| {
        let (from, to) = (i.saturating_sub(6), (i + 6).min(short.len() - 1));
        // The most needed near by, eased in and out, so the feet never lift.
        let most = |j: usize| short[j.saturating_sub(4)..=(j + 4).min(short.len() - 1)].iter().copied().fold(0.0, f64::max);
        let (mut w, mut v) = (0.0, 0.0);
        for j in from..=to {
            let k = (-0.5 * ((j as f64 - i as f64) / 3.0).powi(2)).exp();
            w += k;
            v += k * most(j);
        }
        v / w
    };
    // How much of the swing the hitting hand has done, up to the hit. It is
    // brought to the ball by as much, so that it stays fastest when it was.
    let swing: Vec<(f64, f64)> = {
        let hand_at = |q: &[V3; 27]| sub(q[KNUCKLES[hand]], mid(q, HIPS));
        let mut gone = 0.0;
        let mut out: Vec<(f64, f64)> = vec![(hit - SWING_MS, 0.0)];
        let mut before = pose(hit - SWING_MS).map(|(q, _)| hand_at(&q));
        let mut t = hit - SWING_MS;
        while t < hit {
            t = (t + STEP_MS).min(hit);
            let now = pose(t).map(|(q, _)| hand_at(&q));
            if let (Some(a), Some(b)) = (before, now) {
                gone += length(sub(b, a));
            }
            before = now;
            out.push((t, gone));
        }
        out.iter().map(|&(t, g)| (t, if gone > 1e-6 { g / gone } else { ease((t - hit + SWING_MS) / SWING_MS) })).collect()
    };
    let swung = |t: f64| -> f64 {
        let i = swing.partition_point(|&(at, _)| at < t);
        if i == 0 { 0.0 } else { swing.get(i).map_or(1.0, |&(at, g)| lerp1(swing[i - 1].1, g, (t - swing[i - 1].0) / (at - swing[i - 1].0).max(1e-6))) }
    };
    // How far their own swing, carried here, has the hand from the ball.
    let short_by = {
        let (real, r) = pose(hit)?;
        let with = add(flat(sub(floor(hit), mid(&real, HIPS))), [0.0, 0.0, raised(hit, r)]);
        sub(ball, add(real[KNUCKLES[hand]], with))
    };
    let frames: Vec<PoseFrame> = made
        .iter()
        .enumerate()
        .map(|(i, (ms, real, p, feet))| {
            let t = *ms as f64;
            let mut p = *p;
            let down = lower(i);
            for q in &mut p {
                q[2] -= down;
            }
            for side in 0..2 {
                let [hip, knee, ankle, toe, heel] = LEGS[side];
                let (thigh, shin) = (length(sub(real[knee], real[hip])), length(sub(real[ankle], real[knee])));
                let pole = sub(real[knee], lerp(real[hip], real[ankle], 0.5));
                let (k, end) = bend(p[hip], feet[side], thigh, shin, pole);
                let turned = sub(end, real[ankle]);
                p[knee] = k;
                p[ankle] = end;
                p[toe] = add(real[toe], turned);
                p[heel] = add(real[heel], turned);
            }
            // The hitting hand brought to the ball as it is met.
            let w = if t < hit { swung(t) } else { 1.0 - ease((t - hit) / 260.0) };
            if w > 0.0 {
                let ([shoulder, elbow, wrist], points) = ARMS[hand];
                let (upper, fore) = (length(sub(real[elbow], real[shoulder])), length(sub(real[wrist], real[elbow])));
                let to = add(p[wrist], scale(short_by, w));
                let pole = sub(real[elbow], lerp(real[shoulder], real[wrist], 0.5));
                let was = p[wrist];
                let (e, end) = bend(p[shoulder], to, upper, fore, pole);
                p[elbow] = e;
                p[wrist] = end;
                for i in points {
                    p[i] = add(p[i], sub(end, was));
                }
            }
            rig::frame(*ms, &p)
        })
        .collect();
    // Their own swing couldn't get to this ball: it isn't one to be shown by.
    let made = Body { frames, ..body.clone() };
    let met = body_at(&made, a.hit_ms)?[KNUCKLES[hand]];
    (length(sub(met, ball)) < 0.12).then_some(made)
}

/// A foot down from `from` to `to`, as read: where the better attack has it, as
/// it was under the body halfway through.
fn down(out: &mut Vec<Down>, body: &Body, clock: &Clock, floor: &dyn Fn(f64) -> V3, from: f64, to: f64) {
    if to - from < 50.0 {
        return;
    }
    let half = (from + to) / 2.0;
    let Some(p) = body_at(body, half as i64) else { return };
    let moved = flat(sub(floor(clock.back(half)), mid(&p, HIPS)));
    out.push(Down { from: clock.back(from), to: clock.back(to), moved });
}

#[cfg(test)]
pub mod tests {
    use super::super::aim::{Aim, Half, target};
    use super::super::hitter;
    use super::super::plan::{BACKING, Hitting, Was, approach};
    use super::super::timing::trace;
    use super::*;

    const SET: V3 = [6.0, 8.0, 2.3];

    /// An attack by someone who comes in at `speed` and jumps `jump`, as it
    /// would be read, and the approach it was.
    pub fn attack(speed: f64, jump: f64) -> (Body, Approach) {
        let half = Half::of(4.0);
        let own = Hitting { reach: 2.27, jump, run_up: 2.8, speed, accel: 3.6, backing: BACKING, right_handed: true };
        let goal = target(Aim::Outside, half, SET, 2.24, own.reach + own.jump);
        let still = Was { at: &|_| None, since_ms: -800, went: None };
        let a = approach(half, [1.0, 5.2, 0.0], &still, SET, 0, &goal, &own).unwrap();
        let plan = hitter::Plan { height: 1.8, approach: &a, right_handed: true, reach: own.reach, best_jump: jump, set_from: SET };
        let times: Vec<i64> = (-90..180).map(|i| i * 1000 / 60).collect();
        let mut body = hitter::hitter(&plan, &times, 4);
        rig::smooth(&mut body, 25.0);
        (body, a)
    }

    #[test]
    fn an_attack_is_found_in_what_was_read_and_not_across_a_gap() {
        let (mut body, a) = attack(2.6, 0.4);
        let t = times(&body, 0, a.hit_ms).unwrap();
        assert!((t.takeoff - a.takeoff_ms as f64).abs() < 60.0, "{t:?} {a:?}");
        assert!((t.go - a.approach_ms as f64).abs() < 400.0, "{t:?} {a:?}");
        assert!((t.jump - 0.4).abs() < 0.08, "{t:?}");
        // Lost for a quarter of a second as it was set: not known well enough.
        body.frames.retain(|f| !(-100..150).contains(&f.t_ms));
        assert!(times(&body, 0, a.hit_ms).is_none());
    }

    #[test]
    fn their_own_attack_put_right_is_still_a_person() {
        let (body, was) = attack(2.4, 0.4);
        let t = times(&body, 0, was.hit_ms).unwrap();
        let real = trace(&body, &t, 1).unwrap();
        // The next one after it: a little faster and higher.
        let best = Hitting { reach: 2.27, jump: 0.6, run_up: 2.8, speed: 3.9, accel: 5.5, backing: BACKING, right_handed: true };
        let next = best.stepped_up(&real);
        assert!(next.speed > 2.4 && next.speed < 3.1, "{next:?}");
        assert!(next.accel < 5.0 && next.jump < 0.55, "{next:?}");
        let half = Half::of(4.0);
        let goal = target(Aim::Outside, half, SET, 2.24, next.reach + next.jump);
        let at = |ms: i64| ground(&body, ms as f64);
        let seen = Was { at: &at, since_ms: -500, went: ground(&body, t.go).map(|p| (p, t.go as i64)) };
        let a = approach(half, at(0).unwrap(), &seen, SET, 0, &goal, &next).unwrap();
        let ms: Vec<i64> = (-20..170).map(|i| i * 1000 / 60).collect();
        let made = better(&body, &t, &a, 1, &ms).unwrap();
        let p = |i: i64| body_at(&made, i).unwrap();
        // The hand is at the ball as it is hit, just under the middle of it.
        assert!(length(sub(p(a.hit_ms)[KNUCKLES[1]], a.hit)) < 0.14, "{:?} {:?}", p(a.hit_ms)[KNUCKLES[1]], a.hit);
        // Legs and arms stay as long as they are.
        for f in &made.frames {
            let q = p(f.t_ms);
            for (i, j, want) in [(11, 13, 0.225), (13, 15, 0.222), (12, 14, 0.225), (14, 16, 0.222), (6, 8, 0.162), (8, 10, 0.15)] {
                let d = length(sub(q[i], q[j]));
                assert!((d - want * 1.8).abs() < 0.03, "{i}-{j} {d} at {}", f.t_ms);
            }
        }
        // Nobody runs or pushes off harder than people do, and it is a little
        // better than it was, not someone else's.
        let as_better = Times {
            set: 0.0,
            go: a.approach_ms as f64,
            takeoff: a.takeoff_ms as f64,
            hit: a.hit_ms as f64,
            landing: a.takeoff_ms as f64 + 2000.0 * rise(a.jump),
            jump: a.jump,
        };
        let then = trace(&made, &as_better, 1).unwrap();
        assert!(then.points.iter().all(|q| q[2] < 7.6), "{:?}", then.points.iter().map(|q| q[2]).fold(0.0, f32::max));
        assert!(then.fastest > real.fastest && then.fastest < 1.3 * real.fastest, "{} {}", then.fastest, real.fastest);
        // It meets the ball at the top, the hand fastest as it does.
        assert!(then.top.abs() < 0.06, "{}", then.top);
        assert!((then.swing - real.swing).abs() < 0.08, "{} {}", then.swing, real.swing);
        // A foot put down stays put: while it is low and the body goes on over
        // it, it hardly slides.
        for ankle in [15usize, 16] {
            let mut slid = 0.0;
            for t in (a.approach_ms..a.takeoff_ms - 60).step_by(20) {
                let (q, r) = (p(t), p(t + 20));
                if q[ankle][2] < 0.1 && r[ankle][2] < 0.1 {
                    slid += length(flat(sub(r[ankle], q[ankle])));
                }
            }
            assert!(slid < 0.35, "{slid}");
        }
    }

    #[test]
    fn made_where_they_were_goes_on_as_they_did() {
        let (body, _) = attack(2.6, 0.4);
        let place = add(ground(&body, 1000.0).unwrap(), [0.2, 0.1, 0.0]);
        let path = led(&body, place, 500.0, 1000.0).unwrap();
        assert!(length(sub(path(1000.0), place)) < 1e-6);
        assert!(length(sub(path(300.0), ground(&body, 300.0).unwrap())) < 1e-6);
        // Before and after what was read, where it began and ended.
        assert!(length(sub(path(-9000.0), path(-1000.0))) < 0.01);
    }
}
