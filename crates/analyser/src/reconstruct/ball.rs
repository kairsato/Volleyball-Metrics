//! Where the ball is, every moment of a rally. Between touches it flies as
//! fitted to what the camera saw (`flight`), from the hands that played it to
//! the next ones; before the serve the server holds it; after the last touch it
//! comes down, or off the net, and settles. With no touches at all, what the
//! camera saw is placed on the court's middle.

use anyhow::Result;
use vball_events::game::Rally;
use vball_events::touch::{Action, Touch};
use vball_geometry::Camera;
use vball_store::Library;

use super::bodies::{Bodies, PoseFrame};
use super::flight::{Contact, Flown, G, Known, NET_DEPTH, RADIUS, Sight, V3, WORST_PX};
use crate::technique::{ball as seen_ball, camera};

/// Points a second.
const RATE: i64 = 50;
fn add(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn scale(a: V3, k: f64) -> V3 {
    a.map(|v| v * k)
}
fn lerp(a: V3, b: V3, f: f64) -> V3 {
    add(a, scale(sub(b, a), f))
}
fn distance(a: V3, b: V3) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// A player's hands and wrists at one time, in court metres.
struct Hands {
    hands: [V3; 2],
    wrists: [V3; 2],
}

/// The hands of one reading.
fn hands_of(frame: &PoseFrame) -> Hands {
    let joint =
        |i: usize| -> V3 { std::array::from_fn(|c| f64::from(frame.joints[i * 3 + c]) / 1000.0) };
    // The hips' height: as far up as the lowest foot (ankles 8 cm up) reaches down.
    let lowest = [
        (15, 0.08),
        (16, 0.08),
        (17, 0.02),
        (18, 0.02),
        (19, 0.03),
        (20, 0.03),
    ]
    .iter()
    .map(|&(i, h)| joint(i)[2] - h)
    .fold(f64::INFINITY, f64::min);
    let hips = [
        f64::from(frame.at[0]),
        f64::from(frame.at[1]),
        f64::from(frame.lift) - lowest,
    ];
    let wrists = [add(hips, joint(9)), add(hips, joint(10))];
    // The knuckle of the middle finger is near the middle of the hand.
    let hands = [add(hips, joint(21)), add(hips, joint(22))];
    Hands { hands, wrists }
}

/// How far off a reading may be to say where hands meet the ball, and to hold
/// it, where a moment unread matters less than a jump.
const AT_TOUCH_MS: i64 = 200;
const HELD_MS: i64 = 2000;

/// Someone's hands at `t`, between the readings around it within `reach` ms.
fn hands(bodies: Option<&Bodies>, person: u16, t: i64, reach: i64) -> Option<Hands> {
    let frames = &bodies?.people.iter().find(|b| b.person == person)?.frames;
    let after = frames.partition_point(|f| f.t_ms <= t);
    // Where they were only predicted to be says nothing about their hands.
    let seen = |f: &&PoseFrame| f.sure > 0.0;
    let before = frames[..after]
        .iter()
        .rev()
        .take_while(|f| t - f.t_ms <= reach)
        .find(seen);
    let next = frames[after..]
        .iter()
        .take_while(|f| f.t_ms - t <= reach)
        .find(seen);
    match (before, next) {
        (Some(a), Some(b)) => {
            let f = (t - a.t_ms) as f64 / (b.t_ms - a.t_ms).max(1) as f64;
            let (a, b) = (hands_of(a), hands_of(b));
            Some(Hands {
                hands: [0, 1].map(|i| lerp(a.hands[i], b.hands[i], f)),
                wrists: [0, 1].map(|i| lerp(a.wrists[i], b.wrists[i], f)),
            })
        }
        (Some(a), None) | (None, Some(a)) => Some(hands_of(a)),
        (None, None) => None,
    }
}

/// Whoever stood by `at` at `t`, for a touch nobody is named on.
fn standing_at(bodies: Option<&Bodies>, at: [f32; 2], t: i64) -> Option<u16> {
    bodies?
        .people
        .iter()
        .filter_map(|b| {
            let f = b.frames.iter().min_by_key(|f| (f.t_ms - t).abs())?;
            let far = (f.at[0] - at[0]).hypot(f.at[1] - at[1]);
            ((f.t_ms - t).abs() <= AT_TOUCH_MS && far < 1.2).then_some((far, b.person))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, person)| person)
}

/// Where the ball meets someone's body as they play it.
fn playing_point(h: &Hands, action: Action) -> V3 {
    let higher = if h.hands[0][2] > h.hands[1][2] {
        h.hands[0]
    } else {
        h.hands[1]
    };
    let between = lerp(h.hands[0], h.hands[1], 0.5);
    match action {
        Action::Serve | Action::Attack | Action::Block => higher,
        Action::Set => add(between, [0.0, 0.0, 0.14]),
        Action::Reception | Action::Dig => {
            add(lerp(h.wrists[0], h.wrists[1], 0.5), [0.0, 0.0, 0.08])
        }
        Action::FreeBall => add(between, [0.0, 0.0, 0.1]),
    }
}

/// The height a touch is usually made at, for one whose player wasn't read.
fn usual_height(action: Action) -> f64 {
    match action {
        Action::Serve => 2.6,
        Action::Attack | Action::Block => 2.75,
        Action::Set => 2.3,
        Action::Reception | Action::FreeBall => 1.0,
        Action::Dig => 0.8,
    }
}

/// An arc under gravity from `a` to `b` taking `T` seconds, at `t` into it.
fn arc(a: V3, b: V3, total: f64, t: f64) -> V3 {
    let total = total.max(0.02);
    let v = scale(sub(b, a), 1.0 / total);
    let v = [v[0], v[1], v[2] + G * total / 2.0];
    [
        a[0] + v[0] * t,
        a[1] + v[1] * t,
        a[2] + v[2] * t - G * t * t / 2.0,
    ]
}

/// The seen ball on the upright plane through the court's middle that faces
/// the camera.
fn on_middle(camera: &Camera, x: f32, y: f32) -> Option<V3> {
    let (eye, ray) = camera.sight([f64::from(x) * camera.width, f64::from(y) * camera.height]);
    let forward = {
        let d = [4.5 - eye[0], 9.0 - eye[1]];
        let n = d[0].hypot(d[1]).max(1e-6);
        [d[0] / n, d[1] / n]
    };
    let denom = ray[0] * forward[0] + ray[1] * forward[1];
    if denom <= 1e-6 {
        return None;
    }
    let k = ((4.5 - eye[0]) * forward[0] + (9.0 - eye[1]) * forward[1]) / denom;
    let p = add(eye, scale(ray, k));
    Some([p[0], p[1], p[2].max(RADIUS)])
}

/// Where the ball comes down after the last touch: from what was seen of it, or
/// else over the net.
fn landing(
    camera: &Camera,
    seen: &[(i64, f32, f32)],
    touch: &Touch,
    from: V3,
    until: i64,
) -> (f64, V3) {
    let after: Vec<&(i64, f32, f32)> = seen
        .iter()
        .filter(|b| b.0 > touch.t_ms + 150 && b.0 <= until + 300)
        .collect();
    let spot = after
        .last()
        .and_then(|b| {
            camera
                .floor_point([
                    f64::from(b.1) * camera.width,
                    f64::from(b.2) * camera.height,
                ])
                .map(|p| (b.0, p))
        })
        .filter(|(_, p)| (-6.0..=15.0).contains(&p[0]) && (-8.0..=26.0).contains(&p[1]));
    match spot {
        Some((t, p)) => (
            ((t - touch.t_ms) as f64 / 1000.0).clamp(0.3, 2.5),
            [p[0], p[1], RADIUS],
        ),
        None => {
            // An attack or block goes over; anything else drops where it was.
            let over = matches!(touch.action, Action::Attack | Action::Block | Action::Serve);
            let y = if !over {
                from[1]
            } else if from[1] < 9.0 {
                13.0
            } else {
                5.0
            };
            let t = if over {
                0.55
            } else {
                (2.0 * from[2] / G).sqrt() + 0.1
            };
            (t, [from[0], y, RADIUS])
        }
    }
}

/// Bouncing on from a landing, losing speed.
fn settle(at: V3, speed: [f64; 2], fall: f64, t: f64) -> V3 {
    let mut up = fall * 0.6;
    let mut drift = [speed[0] * 0.6, speed[1] * 0.6];
    let mut start = at;
    let mut left = t;
    loop {
        let hop = 2.0 * up / G;
        if up < 0.4 || hop <= 0.0 {
            // Rolling to a stop.
            let k = (1.0 - (-left * 1.5).exp()) / 1.5;
            return [start[0] + drift[0] * k, start[1] + drift[1] * k, RADIUS];
        }
        if left < hop {
            return [
                start[0] + drift[0] * left,
                start[1] + drift[1] * left,
                RADIUS + up * left - G * left * left / 2.0,
            ];
        }
        left -= hop;
        start = [start[0] + drift[0] * hop, start[1] + drift[1] * hop, RADIUS];
        up *= 0.6;
        drift = [drift[0] * 0.7, drift[1] * 0.7];
    }
}

/// How long before a serve the ball is tossed up.
const TOSS_MS: i64 = 900;
/// How long at least the ball takes to reach the hands where the fit leaves it
/// short, and how fast at most, metres a second.
const MEET_S: f64 = 0.3;
const MEET_SPEED: f64 = 4.0;
/// Sightings closer together than this add little.
const SPACED_MS: i64 = 45;
/// The most moments tried as where a flight was deflected, and how far apart
/// its two halves may be there.
const SPLITS: usize = 16;
const JOINED_M: f64 = 0.8;
/// A ball seen more than this long after the last touch is somebody else's.
const AFTER_S: f64 = 4.0;
/// No ball is in the air longer than this: two touches further apart have a
/// dead ball between them.
const LONGEST_MS: i64 = 6000;
/// The farthest off the court a ball goes: the hall's walls stop it.
const WALLS: [[f64; 2]; 2] = [[-7.0, 16.0], [-7.0, 25.0]];

/// What the camera saw between two moments, in seconds from `from`, no closer
/// together than the fit needs.
fn sights(seen: &[(i64, f32, f32)], from: i64, to: i64) -> Vec<Sight> {
    let mut last = i64::MIN / 2;
    seen.iter()
        .filter(|b| b.0 >= from && b.0 <= to)
        .filter(|b| {
            let spaced = b.0 - last >= SPACED_MS;
            if spaced {
                last = b.0;
            }
            spaced
        })
        .map(|b| Sight {
            t: (b.0 - from) as f64 / 1000.0,
            x: f64::from(b.1),
            y: f64::from(b.2),
        })
        .collect()
}

/// A fitted flight whose ends are eased to where it has to start and finish:
/// the hands that played it, or the flight before or after.
struct Stretch {
    flown: Flown,
    lasts: f64,
    start: V3,
    end: V3,
}

impl Stretch {
    fn new(flown: Flown, lasts: f64) -> Self {
        Stretch {
            flown,
            lasts,
            start: [0.0; 3],
            end: [0.0; 3],
        }
    }

    fn first(&self) -> V3 {
        self.flown.at(&[0.0])[0]
    }

    fn last(&self) -> V3 {
        self.flown.at(&[self.lasts])[0]
    }

    /// Where the ball is at each of `times`, seconds into the flight.
    fn at(&self, times: &[f64]) -> Vec<V3> {
        // A longer way to go takes longer, so the ball never jerks there.
        let span = |off: V3| {
            MEET_S
                .max(distance(off, [0.0; 3]) / MEET_SPEED)
                .min(self.lasts / 2.0)
                .max(1e-3)
        };
        let (first, end) = (span(self.start), span(self.end));
        let near = |d: f64, span: f64| (1.0 - d / span).clamp(0.0, 1.0).powi(2);
        self.flown
            .at(times)
            .into_iter()
            .zip(times)
            .map(|(p, &t)| {
                let q = add(
                    p,
                    add(
                        scale(self.start, near(t, first)),
                        scale(self.end, near(self.lasts - t, end)),
                    ),
                );
                [q[0], q[1], q[2].max(RADIUS)]
            })
            .collect()
    }
}

/// A flight in one part or more: when each begins, and the path.
struct Parts {
    parts: Vec<(f64, Stretch)>,
    /// The worst part's miss of what was seen, in pixels.
    off: f64,
}

impl Parts {
    fn one(flown: Flown, lasts: f64) -> Self {
        Parts {
            off: flown.off,
            parts: vec![(0.0, Stretch::new(flown, lasts))],
        }
    }

    fn at(&self, times: &[f64]) -> Vec<V3> {
        times
            .iter()
            .map(|&t| {
                let (begins, part) = self
                    .parts
                    .iter()
                    .rev()
                    .find(|(begins, _)| *begins <= t)
                    .unwrap_or(&self.parts[0]);
                part.at(&[t - begins])[0]
            })
            .collect()
    }

    /// Where it starts and where it ends, as fitted.
    fn ends(&self) -> (V3, V3) {
        (
            self.parts[0].1.first(),
            self.parts[self.parts.len() - 1].1.last(),
        )
    }

    /// Eases it to start at `from`, and to end at `to` if that is given.
    fn meet(&mut self, from: V3, to: Option<V3>) {
        let (first, last) = self.ends();
        self.parts[0].1.start = sub(from, first);
        if let Some(to) = to {
            let n = self.parts.len() - 1;
            self.parts[n].1.end = sub(to, last);
        }
    }

    /// Eases each part to start where the one before it ends.
    fn join(&mut self) {
        for k in 1..self.parts.len() {
            let before = self.parts[k - 1].1.last();
            let part = &mut self.parts[k].1;
            part.start = sub(before, part.first());
        }
    }
}

/// Where the ball was at a touch, between the flight to it, the flight from it
/// and the hands: at the hands where the flights nearly meet them; else where
/// the flights say, as the hands are then wrong.
fn meeting(before: Option<V3>, after: V3, hands: V3) -> V3 {
    let near = |p: V3| distance(p, hands) < 1.2;
    match before {
        Some(before) if near(before) && near(after) => hands,
        Some(before) => lerp(before, after, 0.5),
        None if near(after) => hands,
        None => after,
    }
}

/// The flight from a touch. One that can't explain what was seen is two: the
/// ball was touched on the way, by a hand or the net.
fn between(known: &Known) -> Parts {
    let whole = known.fit();
    let lasts = known.lasts;
    if whole.off <= WORST_PX || known.sights.len() < 8 {
        return Parts::one(whole, lasts);
    }
    let mut best: Option<(f64, f64, Flown, Flown)> = None;
    let step = (known.sights.len() / SPLITS).max(1);
    for k in (3..known.sights.len() - 3).step_by(step) {
        let at = known.sights[k].t;
        if at < 0.12 || at > lasts - 0.12 {
            continue;
        }
        let first = Known {
            sights: &known.sights[..=k],
            lasts: at,
            to: None,
            guess: Some(whole.from(0.0)),
            ..*known
        }
        .fit();
        let turn = Contact {
            at: first.at(&[at])[0],
            across: 0.2,
            up: 0.2,
        };
        let late: Vec<Sight> = known.sights[k..]
            .iter()
            .map(|s| Sight { t: s.t - at, ..*s })
            .collect();
        let second = Known {
            sights: &late,
            lasts: lasts - at,
            from: turn,
            side: None,
            guess: Some(whole.from(at)),
            ..*known
        }
        .fit();
        // A deflection turns the ball where it is; it doesn't move it.
        if distance(second.at(&[0.0])[0], turn.at) > JOINED_M {
            continue;
        }
        let cost = first.cost + second.cost;
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, at, first, second));
        }
    }
    match best {
        Some((cost, at, first, second)) if cost < whole.cost * 0.6 => {
            let mut parts = Parts {
                off: first.off.max(second.off),
                parts: vec![
                    (0.0, Stretch::new(first, at)),
                    (at, Stretch::new(second, lasts - at)),
                ],
            };
            parts.join();
            parts
        }
        _ => Parts::one(whole, lasts),
    }
}

/// How the ball falls from `at`, moving `drift` across the floor, `t` seconds
/// on, bouncing once it is down.
fn fall(at: V3, drift: [f64; 2], t: f64) -> V3 {
    let down = (2.0 * (at[2] - RADIUS).max(0.0) / G).sqrt();
    if t < down {
        return [
            at[0] + drift[0] * t,
            at[1] + drift[1] * t,
            at[2] - G * t * t / 2.0,
        ];
    }
    let spot = [at[0] + drift[0] * down, at[1] + drift[1] * down, RADIUS];
    settle(spot, drift, G * down, t - down)
}

/// What ends a flight nobody plays.
enum Stop {
    /// Into the net below its tape, to drop on this side.
    Net { at: V3, drift: [f64; 2] },
    /// Down on the floor, at this speed, to bounce on.
    Floor { at: V3, drift: [f64; 2], speed: f64 },
}

/// The first moment along `path`, taken every `step` seconds, that stops it.
fn stopped(path: &[V3], step: f64, net: f64) -> Option<(f64, Stop)> {
    path.windows(2).enumerate().find_map(|(k, p)| {
        let when = (k + 1) as f64 * step;
        // The net stops the ball short of it, not a step past it.
        let short = k as f64 * step;
        let drift = [(p[1][0] - p[0][0]) / step, (p[1][1] - p[0][1]) / step];
        let crossed = (p[0][1] < 9.0) != (p[1][1] < 9.0);
        // Into the net: below its tape and above its foot.
        let low = p[1][2] < net - 0.25 && p[1][2] > net - NET_DEPTH - RADIUS;
        if crossed && low && (-0.3..=9.3).contains(&p[1][0]) {
            let side = if p[0][1] < 9.0 { -1.0 } else { 1.0 };
            let at = [p[1][0], 9.0 + side * RADIUS, p[1][2]];
            let drift = [drift[0] * 0.15, -drift[1] * 0.12];
            return Some((short, Stop::Net { at, drift }));
        }
        (p[1][2] <= RADIUS + 1e-6).then(|| {
            let speed = (p[0][2] - p[1][2]) / step;
            let at = [p[1][0], p[1][1], RADIUS];
            (when, Stop::Floor { at, drift, speed })
        })
    })
}

/// After the last touch: flying until the floor or the net stops it, then
/// bouncing to rest.
fn after(flight: &Parts, net: f64, times: &[f64]) -> Vec<V3> {
    let step = 0.01;
    let probe: Vec<f64> = (0..=(AFTER_S / step) as usize)
        .map(|k| k as f64 * step)
        .collect();
    let stop = stopped(&flight.at(&probe), step, net);
    times
        .iter()
        .zip(flight.at(times))
        .map(|(&t, flying)| match &stop {
            Some((when, stop)) if t >= *when => match *stop {
                Stop::Net { at, drift } => fall(at, drift, t - when),
                Stop::Floor { at, drift, speed } => settle(at, drift, speed, t - when),
            },
            _ => flying,
        })
        .collect()
}

/// The side of the net a touch was made from: -1 below `y` 9, 1 above. A block
/// reaches over, so it can be either.
fn side_of(touch: &Touch) -> Option<f64> {
    let from = touch.from.filter(|_| touch.action != Action::Block)?;
    Some(if f64::from(from[1]) < 9.0 { -1.0 } else { 1.0 })
}

/// Where a touch can have been made: on the player's own side of the net, as
/// only a block reaches over, and, hit close to the net, above it. A pose a
/// little off would otherwise send the ball through the net.
fn possible(at: V3, touch: &Touch, net: f64) -> V3 {
    let mut at = at;
    if let Some(side) = side_of(touch)
        && (at[1] - 9.0) * side < 0.15
    {
        at[1] = 9.0 + side * 0.15;
    }
    if matches!(touch.action, Action::Attack | Action::Block) && (at[1] - 9.0).abs() < 1.2 {
        at[2] = at[2].max(net + 0.15);
    }
    at
}

/// Whether two points are on different sides of the net.
fn across(a: V3, b: V3) -> bool {
    (a[1] - 9.0) * (b[1] - 9.0) < 0.0
}

/// Touches right at the net of a ball that came over it, or that send it over,
/// are above it.
fn above_the_net(mut contacts: Vec<Contact>, net: f64) -> Vec<Contact> {
    let low: Vec<bool> = (0..contacts.len())
        .map(|i| {
            let at = contacts[i].at;
            (at[1] - 9.0).abs() < 0.5
                && [i.checked_sub(1), Some(i + 1)]
                    .into_iter()
                    .flatten()
                    .any(|k| contacts.get(k).is_some_and(|c| across(c.at, at)))
        })
        .collect();
    for (contact, low) in contacts.iter_mut().zip(low) {
        if low {
            contact.at[2] = contact.at[2].max(net + 0.15);
        }
    }
    contacts
}

/// Lifts a ball crossing the net low, gently, so it goes over and not through:
/// one no lower than `least`, as below that it went under the net.
fn clear_the_net(path: &mut [V3], times: &[i64], net: f64, least: f64) {
    let Some((t, z)) = path.windows(2).zip(times).find_map(|(p, &t)| {
        if !across(p[0], p[1]) {
            return None;
        }
        let s = (9.0 - p[0][1]) / (p[1][1] - p[0][1]);
        let at: V3 = std::array::from_fn(|i| p[0][i] + s * (p[1][i] - p[0][i]));
        (-0.3..=9.3).contains(&at[0]).then_some((t, at[2]))
    }) else {
        return;
    };
    let need = net + RADIUS - 0.02 - z;
    if need > 0.0 && z >= least {
        for (p, &when) in path.iter_mut().zip(times) {
            let apart = (when - t) as f64 / 150.0;
            p[2] += need * (-apart * apart).exp();
        }
    }
}

/// The ball through a rally as touched.
fn played(
    rally: &Rally,
    camera: &Camera,
    seen: &[(i64, f32, f32)],
    bodies: Option<&Bodies>,
    net: f64,
    times: &[i64],
) -> Vec<V3> {
    let touches: Vec<&Touch> = rally.touches.iter().collect();
    // Where each touch met the ball: the hands, or a usual height over where
    // the player stood.
    let who: Vec<u16> = touches
        .iter()
        .map(|t| match t.person {
            0 => t
                .from
                .and_then(|at| standing_at(bodies, at, t.t_ms))
                .unwrap_or(0),
            person => person,
        })
        .collect();
    let contacts: Vec<Contact> = touches
        .iter()
        .zip(&who)
        .map(|(t, &person)| {
            let hand = (person != 0)
                .then(|| hands(bodies, person, t.t_ms, AT_TOUCH_MS))
                .flatten()
                .map(|h| playing_point(&h, t.action));
            let hand = hand.map(|at| possible(at, t, net));
            match hand {
                Some(at) => Contact {
                    at,
                    across: 0.2,
                    up: 0.18,
                },
                None => {
                    let stood = t.from.map(|p| [f64::from(p[0]), f64::from(p[1])]);
                    let spot = stood
                        .or_else(|| on_middle(camera, t.x, t.y).map(|p| [p[0], p[1]]))
                        .unwrap_or([4.5, 9.0]);
                    Contact {
                        at: [spot[0], spot[1], usual_height(t.action)],
                        across: if stood.is_some() { 0.5 } else { 2.5 },
                        up: 0.4,
                    }
                }
            }
        })
        .collect();
    let contacts = above_the_net(contacts, net);

    // The next touch, where the ball stayed in play until then.
    let next_of = |i: usize| {
        touches
            .get(i + 1)
            .copied()
            .filter(|n| n.t_ms - touches[i].t_ms <= LONGEST_MS)
    };
    let flight = |i: usize, touch: &Touch| {
        let from = contacts[i];
        let Some(next) = next_of(i) else {
            let until = touches.get(i + 1).map_or(rally.to_ms, |n| n.t_ms - TOSS_MS);
            return last(camera, seen, touch, from, net, until);
        };
        let lasts = ((next.t_ms - touch.t_ms) as f64 / 1000.0).max(0.05);
        // The sightings at the touches themselves are hidden by hands.
        let seen = sights(seen, touch.t_ms + 20, next.t_ms - 20);
        between(&Known {
            camera,
            sights: &seen,
            lasts,
            from,
            to: Some(contacts[i + 1]),
            net,
            over: false,
            side: side_of(touch),
            guess: None,
        })
    };
    // Each flight is fitted on its own, so all at once.
    let mut flights: Vec<Parts> = std::thread::scope(|scope| {
        let flight = &flight;
        let running: Vec<_> = touches
            .iter()
            .enumerate()
            .map(|(i, &touch)| scope.spawn(move || flight(i, touch)))
            .collect();
        running
            .into_iter()
            .map(|r| r.join().expect("fitting a flight failed"))
            .collect()
    });
    // Where the ball was at each touch, and each flight eased to it.
    let meets: Vec<V3> = (0..touches.len())
        .map(|i| {
            let before = i
                .checked_sub(1)
                .filter(|&k| next_of(k).is_some())
                .map(|k| flights[k].ends().1);
            meeting(before, flights[i].ends().0, contacts[i].at)
        })
        .collect();
    for (i, flight) in flights.iter_mut().enumerate() {
        flight.meet(meets[i], next_of(i).map(|_| meets[i + 1]));
    }
    // Before touch `i`: held by whoever makes it, and tossed into a serve.
    let waiting = |i: usize, ms: i64| -> V3 {
        let (touch, contact) = (touches[i], meets[i]);
        let thrown = touch.t_ms - TOSS_MS;
        let holder = hands(bodies, who[i], ms.min(thrown), HELD_MS);
        let held = holder
            .map(|h| add(lerp(h.hands[0], h.hands[1], 0.5), [0.0, 0.0, 0.05]))
            .unwrap_or([contact[0], contact[1], 1.1]);
        if touch.action != Action::Serve || ms < thrown {
            held
        } else {
            arc(
                held,
                contact,
                TOSS_MS as f64 / 1000.0,
                (ms - thrown) as f64 / 1000.0,
            )
        }
    };
    let mut out: Vec<V3> = vec![meets[0]; times.len()];
    for (p, &ms) in out.iter_mut().zip(times) {
        if ms >= touches[0].t_ms {
            break;
        }
        *p = waiting(0, ms);
    }

    for (i, (touch, flight)) in touches.iter().zip(&flights).enumerate() {
        let next = touches.get(i + 1);
        let range = times.partition_point(|&ms| ms < touch.t_ms)
            ..next.map_or(times.len(), |n| times.partition_point(|&ms| ms < n.t_ms));
        if range.is_empty() {
            continue;
        }
        let into: Vec<f64> = times[range.clone()]
            .iter()
            .map(|&ms| (ms - touch.t_ms) as f64 / 1000.0)
            .collect();
        let joined = next_of(i).is_some();
        let points = if joined {
            flight.at(&into)
        } else {
            after(flight, net, &into)
        };
        for (p, q) in out[range.clone()].iter_mut().zip(points) {
            *p = q;
        }
        // Between touches on two sides it went over; after a dead ball, if the
        // net didn't stop it, it went over if it got near the top.
        let least = if joined && across(meets[i], meets[i + 1]) {
            0.0
        } else {
            net - 0.35
        };
        clear_the_net(&mut out[range.clone()], &times[range.clone()], net, least);
        // A dead ball is picked up for the next touch.
        if !joined && next.is_some() {
            for k in range {
                if times[k] >= touches[i + 1].t_ms - TOSS_MS {
                    out[k] = waiting(i + 1, times[k]);
                }
            }
        }
    }
    for p in &mut out {
        p[0] = p[0].clamp(WALLS[0][0], WALLS[0][1]);
        p[1] = p[1].clamp(WALLS[1][0], WALLS[1][1]);
    }
    out
}

/// Whether the ball was seen carrying on along the court past `when`, rather
/// than coming back off what it met at `at`.
fn went_on(camera: &Camera, sights: &[Sight], when: f64, at: V3) -> bool {
    let (near, far) = (
        camera.project([at[0], at[1] - 0.5, at[2]]),
        camera.project([at[0], at[1] + 0.5, at[2]]),
    );
    let (Some(near), Some(far)) = (near, far) else {
        return false;
    };
    // Across the picture, the way the court runs there.
    let along = [
        (far[0] - near[0]) / camera.width,
        (far[1] - near[1]) / camera.height,
    ];
    let moved = |a: &Sight, b: &Sight| (b.x - a.x) * along[0] + (b.y - a.y) * along[1];
    let before: Vec<&Sight> = sights.iter().filter(|s| s.t <= when).collect();
    let after: Vec<&Sight> = sights.iter().filter(|s| s.t > when + 0.1).collect();
    let (Some(&a), Some(&b)) = (
        before.iter().rev().find(|s| s.t < when - 0.1),
        before.last(),
    ) else {
        return false;
    };
    match after.last() {
        Some(&end) if after.len() >= 3 => moved(a, b) * moved(b, end) > 0.0,
        _ => false,
    }
}

/// The flight after the last touch: fitted to what was seen of it, as far as it
/// can be, or else to where it should have come down.
fn last(
    camera: &Camera,
    seen: &[(i64, f32, f32)],
    touch: &Touch,
    from: Contact,
    net: f64,
    until: i64,
) -> Parts {
    let mut after = sights(seen, touch.t_ms + 20, (until + 300).min(touch.t_ms + 4000));
    while after.len() >= 3 {
        let lasts = after[after.len() - 1].t.max(0.2);
        let known = Known {
            camera,
            sights: &after,
            lasts,
            from,
            to: None,
            net,
            over: false,
            side: side_of(touch),
            guess: None,
        };
        let mut flight = between(&known);
        // Into the net by the fit, yet seen going on past it: it went over,
        // perhaps off the tape.
        let through = |flight: &Parts| {
            // When, and where the path crosses the net's plane below its tape.
            let steps: Vec<f64> = (0..=200).map(|k| lasts * f64::from(k) / 200.0).collect();
            flight.at(&steps).windows(2).enumerate().find_map(|(k, p)| {
                let low = p[1][2] < net - 0.1 && p[1][2] > net - NET_DEPTH - RADIUS;
                ((p[0][1] < 9.0) != (p[1][1] < 9.0) && low).then_some((steps[k + 1], p[1]))
            })
        };
        if let Some((when, at)) = through(&flight)
            && went_on(camera, &after, when, at)
        {
            let over = between(&Known {
                over: true,
                ..known
            });
            if through(&over).is_none() && over.off <= WORST_PX.max(flight.off * 1.5) {
                flight = over;
            }
        }
        if flight.off <= WORST_PX || after.len() <= 5 {
            return flight;
        }
        // It hit something the fit can't follow: keep what came before.
        after.truncate(after.len() - (after.len() / 5).max(1));
    }
    let (lasts, spot) = landing(camera, seen, touch, from.at, until);
    let to = Contact {
        at: spot,
        across: 1.5,
        up: 0.1,
    };
    let flown = Known {
        camera,
        sights: &[],
        lasts,
        from,
        to: Some(to),
        net,
        over: false,
        side: side_of(touch),
        guess: None,
    }
    .fit();
    Parts::one(flown, lasts)
}

/// What the camera saw, placed on the court's middle plane; still before the
/// first sighting and after the last.
fn sighted(
    camera: &Camera,
    seen: &[(i64, f32, f32)],
    known: &[(i64, [f32; 3])],
    times: &[i64],
) -> Vec<V3> {
    let points: Vec<(i64, V3)> = if known.len() >= 2 {
        known.iter().map(|&(t, p)| (t, p.map(f64::from))).collect()
    } else {
        seen.iter()
            .filter(|b| (times[0] - 500..=times[times.len() - 1] + 500).contains(&b.0))
            .filter_map(|b| Some((b.0, on_middle(camera, b.1, b.2)?)))
            .collect()
    };
    times
        .iter()
        .map(|&t| {
            let i = points.partition_point(|p| p.0 <= t);
            match (i.checked_sub(1).map(|j| points[j]), points.get(i)) {
                (Some(a), Some(&b)) => lerp(a.1, b.1, (t - a.0) as f64 / (b.0 - a.0).max(1) as f64),
                (Some(a), None) => a.1,
                (None, Some(b)) => b.1,
                (None, None) => [4.5, 9.0, RADIUS],
            }
        })
        .collect()
}

/// The ball from `from` to `to`, as `(t_ms, [x, y, z])` in court metres.
pub fn track(
    library: &Library,
    id: i64,
    from: i64,
    to: i64,
    bodies: Option<&Bodies>,
) -> Result<Vec<(i64, [f32; 3])>> {
    let Some(camera) = camera(library, id)? else {
        return Ok(Vec::new());
    };
    let seen = seen_ball(library, id)?;
    let times: Vec<i64> = (0..)
        .map(|i| from + i * 1000 / RATE)
        .take_while(|&t| t <= to)
        .collect();
    if times.is_empty() {
        return Ok(Vec::new());
    }
    let rally = crate::events::saved(library, id)?
        .into_iter()
        .flat_map(|g| g.rallies)
        .filter(|r| !r.void)
        .max_by_key(|r| r.to_ms.min(to) - r.from_ms.max(from));
    let net = super::hall::net_height(library, id)?;
    let known: Vec<(i64, [f32; 3])> =
        crate::versions::active(library, id)?.map_or_else(Vec::new, |x| {
            x.ball
                .iter()
                .filter(|b| (from..=to).contains(&b.t_ms))
                .filter_map(|b| Some((b.t_ms, b.pos_m?)))
                .collect()
        });
    let points = match rally.filter(|r| r.from_ms < to && r.to_ms > from && !r.touches.is_empty()) {
        Some(rally) => played(&rally, &camera, &seen, bodies, net, &times),
        None => sighted(&camera, &seen, &known, &times),
    };
    Ok(times
        .into_iter()
        .zip(points)
        .map(|(t, p)| (t, p.map(|v| v as f32)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_meets_both_ends_and_rises_between() {
        let (a, b) = ([0.0, 0.0, 2.0], [4.0, 0.0, 2.0]);
        assert_eq!(arc(a, b, 1.0, 0.0), a);
        let end = arc(a, b, 1.0, 1.0);
        assert!(distance(end, b) < 1e-9);
        assert!((arc(a, b, 1.0, 0.5)[2] - (2.0 + G / 8.0)).abs() < 1e-9);
    }

    #[test]
    fn a_landed_ball_never_goes_under_the_floor() {
        for i in 0..400 {
            let p = settle([0.0, 0.0, RADIUS], [3.0, 0.0], 8.0, f64::from(i) * 0.01);
            assert!(p[2] >= RADIUS - 1e-9, "{p:?}");
        }
    }
}
