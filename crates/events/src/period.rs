//! What of a video is the match, and what is the warm-up, a break or the time
//! after it. The rally finder can't tell them apart: a warm-up is full of serves
//! and spikes. Four things can:
//!
//! - Two balls are in the air over this court at once. In a match that hardly
//!   ever happens; in a warm-up it happens all the time.
//! - The court isn't full. Between sets and after the match the teams leave it.
//! - A rally starts with a server behind an end line and both teams spread out.
//! - In a rally the ball is hit hard, not thrown.
//!
//! Each is held against what is usual in the same video, so that something a
//! camera never shows (a server behind the camera, the far half) isn't held
//! against the match. The whole video is then divided at the likeliest places,
//! with a price on every change, so that no one odd rally is thrown out of the
//! middle of a set.
//!
//! Losing a real rally is worse than keeping a false one, and the prices lean
//! that way. They were set on eleven recordings from five halls.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::court::{LENGTH, WIDTH};
use vball_geometry::Camera;

use crate::ball::{Followed, Point};
use crate::rally::{Body, Span};

/// What a stretch of video outside the match is.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "PeriodKind")]
pub enum Kind {
    /// Before the first rally: the warm-up, or people getting ready.
    Before,
    /// Between two rallies: between sets, or a long stop.
    Break,
    /// After the last rally.
    After,
}

/// A stretch of video that isn't part of the match.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq)]
pub struct Period {
    pub kind: Kind,
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    /// How many things in it looked like rallies and aren't counted.
    pub left_out: u32,
}

/// Shorter waits than this between rallies are part of play. The longest seen in
/// a match, with a video check in it, was 55 seconds; the shortest time-out 80.
const SHORTEST_MS: i64 = 60_000;

/// The stretches around and between the rallies that count. `left_out` are those
/// that don't.
pub fn periods(counted: &[(i64, i64)], left_out: &[Span], end_ms: i64) -> Vec<Period> {
    let edges: Vec<(Kind, i64, i64)> = match (counted.first(), counted.last()) {
        (Some(first), Some(last)) => std::iter::once((Kind::Before, 0, first.0))
            .chain(counted.windows(2).map(|p| (Kind::Break, p[0].1, p[1].0)))
            .chain(std::iter::once((Kind::After, last.1, end_ms)))
            .collect(),
        _ => vec![(Kind::Before, 0, end_ms)],
    };
    edges
        .into_iter()
        .filter_map(|(kind, from_ms, to_ms)| {
            let within = |s: &&Span| (from_ms..to_ms).contains(&((s.from_ms + s.to_ms) / 2));
            let left_out = left_out.iter().filter(within).count() as u32;
            (to_ms > from_ms && (left_out > 0 || to_ms - from_ms >= SHORTEST_MS)).then_some(Period {
                kind,
                from_ms,
                to_ms,
                left_out,
            })
        })
        .collect()
}

/// What tells the match from the rest.
pub struct Seen<'a> {
    pub end_ms: i64,
    /// Every ball that was followed, on this court or not.
    pub balls: &'a [Followed],
    /// The match ball.
    pub ball: &'a [Point],
    /// In time order.
    pub bodies: &'a [Body],
    pub camera: &'a Camera,
}

/// What each second in which the court is full and one ball is in play adds to
/// the odds, as a logarithm, that it is the match.
const CALM: f64 = 0.7;
/// Share of a minute with two balls up at which that starts to tell, and at
/// which it has told all it can, and how much that is.
const TWO: [f64; 2] = [0.05, 0.12];
const TWO_COUNTS: f64 = 4.5;
/// How full the court is, of its usual, when it counts as empty and as full.
const FULL: [f64; 2] = [0.25, 0.6];
const EMPTY_COUNTS: f64 = 2.5;
/// Seconds next to each other say much the same.
const SECOND: f64 = 0.14;
/// How often a sign of a rally is missing from what isn't one.
const MISSING: f64 = 0.6;
/// No sign is taken to be missing from fewer rallies than this.
const RARELY: f64 = 0.06;
/// Speed of the hardest hit, of what is usual, that is no hit, and a full one.
const HIT: [f64; 2] = [0.3, 0.55];
/// The same for how far apart teammates stand at the serve.
const SPREAD: [f64; 2] = [0.45, 0.7];
/// What it counts that the court was empty before, during and after.
const EMPTY_BEFORE: f64 = 1.5;
const EMPTY_DURING: f64 = 3.0;
const EMPTY_AFTER: f64 = 1.5;
/// In favour of every rally, because losing one is worse than keeping one too many.
const LEAN: f64 = 0.25;
/// The most that one rally can say.
const MOST: f64 = 5.0;
/// The price of changing between match and not, and on an empty court.
const CHANGE: f64 = 5.0;
const CHANGE_WHEN_EMPTY: f64 = 3.5;

/// What a rally right beside the match must say for itself to belong to it, and
/// how soon the next one must follow.
const CLEARLY: f64 = 1.5;
const NEXT_MS: i64 = 40_000;

/// 0 up to `at[0]`, 1 from `at[1]`, and even between.
fn ramp(x: f64, at: [f64; 2]) -> f64 {
    ((x - at[0]) / (at[1] - at[0])).clamp(0.0, 1.0)
}

fn quantile(mut of: Vec<f64>, q: f64) -> f64 {
    if of.is_empty() {
        return 0.0;
    }
    of.sort_by(f64::total_cmp);
    let at = q * (of.len() - 1) as f64;
    let (low, part) = (at.floor() as usize, at.fract());
    of[low] + part * (of[(low + 1).min(of.len() - 1)] - of[low])
}

/// The mean over `before` seconds up to each one and `after` seconds on.
fn around(x: &[f64], before: usize, after: usize) -> Vec<f64> {
    let mut sums = vec![0.0];
    for v in x {
        sums.push(sums[sums.len() - 1] + v);
    }
    (0..x.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(before), (i + after + 1).min(x.len()));
            (sums[b] - sums[a]) / (b - a) as f64
        })
        .collect()
}

/// The mean of `x`, one value a second, from one time to another.
fn mean(x: &[f64], from: f64, to: f64) -> f64 {
    let a = (from.max(0.0) as usize).min(x.len() - 1);
    let b = (to.max(0.0).ceil() as usize).clamp(a + 1, x.len());
    x[a..b].iter().sum::<f64>() / (b - a) as f64
}

/// Metres of a line of sight that run through the air above the court, where a
/// ball in play can be.
fn above_court(camera: &Camera, x: f64, y: f64) -> f64 {
    const AIR: [[f64; 2]; 3] = [[-1.0, WIDTH + 1.0], [-2.0, LENGTH + 2.0], [0.0, 9.0]];
    let (eye, ray) = camera.sight([x * camera.width, y * camera.height]);
    let long = ray.iter().map(|r| r * r).sum::<f64>().sqrt();
    let (mut from, mut to) = (0.0f64, f64::MAX);
    for k in 0..3 {
        let [a, b] = AIR[k].map(|edge| (edge - eye[k]) * long / ray[k]);
        (from, to) = (from.max(a.min(b)), to.min(a.max(b)));
    }
    (to - from).max(0.0)
}

/// Share of each second that two balls are in the air over this court.
fn two_balls(seen: &Seen, seconds: usize) -> Vec<f64> {
    let camera = seen.camera;
    let longest = (0..49 * 28)
        .map(|i| {
            let part = |n: usize, of: f64| 0.02 + 0.96 * n as f64 / of;
            above_court(camera, part(i % 49, 48.0), part(i / 49, 27.0))
        })
        .fold(0.0, f64::max);
    let mut up = vec![0u32; seconds * 10 + 1];
    for ball in seen.balls {
        let (Some(first), Some(last)) = (ball.first(), ball.last()) else {
            continue;
        };
        let n = ball.len() as f64;
        let reach = |of: fn(&(i64, f32, f32, u8)) -> f32| {
            let of = || ball.iter().map(of);
            f64::from(of().fold(f32::MIN, f32::max) - of().fold(f32::MAX, f32::min))
        };
        // A real flight, seen by more than one model.
        if last.0 - first.0 < 400
            || ball.iter().map(|p| f64::from(p.3)).sum::<f64>() < 2.0 * n
            || reach(|p| p.1).hypot(reach(|p| p.2) * camera.height / camera.width) < 0.1
        {
            continue;
        }
        // A ball on the next court is behind this one, or beside it.
        let here = ball
            .iter()
            .filter(|p| above_court(camera, f64::from(p.1), f64::from(p.2)) >= 0.4 * longest)
            .count();
        if (here as f64) < 0.7 * n {
            continue;
        }
        let end = up.len() - 1;
        for tenth in &mut up[(first.0 / 100) as usize..=((last.0 / 100) as usize).min(end)] {
            *tenth += 1;
        }
    }
    up.chunks(10)
        .take(seconds)
        .map(|s| s.iter().filter(|&&n| n >= 2).count() as f64 / 10.0)
        .collect()
}

/// One value a second for how full the court is, 1 being as in this video's rallies.
fn filled(seen: &Seen, spans: &[Span], two: &[f64]) -> Vec<f64> {
    let seconds = two.len();
    let mut pictures = vec![0.0; seconds];
    let mut ends = [vec![0.0; seconds], vec![0.0; seconds]];
    let mut last = i64::MIN;
    for b in seen.bodies {
        let s = ((b.t_ms / 1000) as usize).min(seconds - 1);
        if b.t_ms != last {
            pictures[s] += 1.0;
            last = b.t_ms;
        }
        if inside(b, 0.5) {
            ends[usize::from(f64::from(b.at[1]) >= LENGTH / 2.0)][s] += 1.0;
        }
    }
    for end in &mut ends {
        for (n, p) in end.iter_mut().zip(&pictures) {
            *n /= f64::max(*p, 1.0);
        }
    }
    let in_rally: Vec<usize> = (0..seconds)
        .filter(|&s| spans.iter().any(|r| (r.from_ms / 1000..(r.to_ms + 999) / 1000).contains(&(s as i64))))
        .collect();
    let calm: Vec<usize> = in_rally.iter().copied().filter(|&s| two[s] < 0.02).collect();
    let judged = if calm.len() >= 30 { calm } else { in_rally };
    let usual = [0, 1].map(|e| quantile(judged.iter().map(|&s| ends[e][s]).collect(), 0.5));
    // An end mostly out of sight says less when nobody is seen there.
    let share = |n: f64, usual: f64| {
        let unseen = (0.5 * (5.0 - usual)).max(0.0);
        (n + unseen) / (usual + unseen)
    };
    (0..seconds)
        .map(|s| {
            let [near, far] = [ends[0][s], ends[1][s]];
            share(near, usual[0])
                .min(share(far, usual[1]))
                .min((near + far) / (usual[0] + usual[1]).max(1.0))
                .clamp(0.0, 1.0)
        })
        .collect()
}

/// On the court, or within `margin` metres of it.
fn inside(b: &Body, margin: f64) -> bool {
    let [x, y] = b.at.map(f64::from);
    x > -margin && x < WIDTH + margin && y > -margin && y < LENGTH + margin
}

fn window<T>(items: &[T], time: impl Fn(&T) -> i64, from: i64, to: i64) -> &[T] {
    let a = items.partition_point(|i| time(i) < from);
    let b = items.partition_point(|i| time(i) < to);
    &items[a..b]
}

/// How long somebody stood just behind an end line around the start of a rally,
/// 0 to 1, whichever end it was more.
fn server(bodies: &[Body], from_ms: i64) -> f64 {
    let quarter = |t: i64| (t + 125).div_euclid(250);
    let first = ((from_ms - 3000).div_euclid(250)).max(0);
    let last = (from_ms + 2000).div_euclid(250);
    let mut stood = [Vec::new(), Vec::new()];
    for b in window(bodies, |b| b.t_ms, first * 250 - 250, last * 250 + 250) {
        let [x, y] = b.at.map(f64::from);
        let q = quarter(b.t_ms);
        if x <= -1.0 || x >= WIDTH + 1.0 || q < first || q >= last {
            continue;
        }
        if y > -5.0 && y < -0.2 {
            stood[0].push(q);
        } else if y > LENGTH + 0.2 && y < LENGTH + 5.0 {
            stood[1].push(q);
        }
    }
    let quarters = (last - first).max(1) as f64;
    stood
        .map(|mut s| {
            s.sort_unstable();
            s.dedup();
            s.len() as f64 / quarters
        })
        .into_iter()
        .fold(0.0, f64::max)
}

/// How far teammates stand from each other as a rally starts, in metres, in the
/// half where they are closer; 0 if a half has fewer than three people.
fn spread(bodies: &[Body], from_ms: i64) -> f64 {
    let bodies: Vec<&Body> = window(bodies, |b| b.t_ms, from_ms - 2000, from_ms + 1500)
        .iter()
        .filter(|b| inside(b, 0.7))
        .collect();
    let apart = |team: &[&Body]| {
        let nearest = |a: &&Body| {
            team.iter()
                .filter(|b| !std::ptr::eq(**b, *a))
                .map(|b| f64::from(a.at[0] - b.at[0]).hypot(f64::from(a.at[1] - b.at[1])))
                .fold(99.0, f64::min)
        };
        team.iter().map(nearest).sum::<f64>() / team.len() as f64
    };
    let each: Vec<f64> = bodies
        .chunk_by(|a, b| a.t_ms == b.t_ms)
        .step_by(3)
        .map(|picture| {
            let (near, far): (Vec<&Body>, Vec<&Body>) =
                picture.iter().partition(|b| f64::from(b.at[1]) < LENGTH / 2.0);
            if near.len().min(far.len()) < 3 {
                return 0.0;
            }
            apart(&near).min(apart(&far))
        })
        .collect();
    quantile(each, 0.7)
}

/// The speed of the ball's hardest hits, in picture widths a second.
fn hardest(ball: &[Point], from_ms: i64, to_ms: i64, aspect: f64) -> f64 {
    let seen: Vec<&Point> = window(ball, |p| p.t_ms, from_ms - 1000, to_ms + 1000)
        .iter()
        .filter(|p| !p.estimated && p.votes >= 2)
        .collect();
    let speeds: Vec<f64> = seen
        .iter()
        .filter_map(|a| {
            // Over a moment, so that a jump of the detector isn't a hit.
            let b = seen[seen.partition_point(|p| p.t_ms < a.t_ms + 150)..].first()?;
            let took = (b.t_ms - a.t_ms) as f64 / 1000.0;
            let far = f64::from(b.x - a.x).hypot(f64::from(b.y - a.y) * aspect);
            (took <= 0.4).then_some(far / took)
        })
        .collect();
    if speeds.len() < 4 { 0.0 } else { quantile(speeds, 0.9) }
}

/// What was seen of one rally.
struct Rally {
    server: f64,
    spread: f64,
    hit: f64,
    before: f64,
    during: f64,
    after: f64,
    /// Nothing around it says that this isn't the match.
    ordinary: bool,
}

/// What each rally says for the match (above 0) or against it, as a logarithm of odds.
fn evidence(rallies: &[Rally]) -> Vec<f64> {
    let ordinary: Vec<&Rally> = rallies.iter().filter(|r| r.ordinary).collect();
    let usual = |of: fn(&Rally) -> f64| match ordinary.len() {
        0..5 => 0.0,
        _ => quantile(ordinary.iter().map(|r| of(r)).collect(), 0.5),
    };
    let (hit, spread) = (usual(|r| r.hit), usual(|r| r.spread));
    let signs: [Option<Box<dyn Fn(&Rally) -> f64>>; 3] = [
        Some(Box::new(|r| (r.server / 0.3).min(1.0))),
        (hit > 0.05).then(|| Box::new(move |r: &Rally| ramp(r.hit / hit, HIT)) as Box<dyn Fn(&Rally) -> f64>),
        (spread > 0.05).then(|| Box::new(move |r: &Rally| ramp(r.spread / spread, SPREAD)) as Box<dyn Fn(&Rally) -> f64>),
    ];
    let mut says = vec![LEAN; rallies.len()];
    for sign in signs.iter().flatten() {
        // How often this video's own rallies lack it, as if a few ordinary ones
        // had been seen already. One they often lack says nothing by its absence.
        let lacking = ordinary.iter().filter(|r| sign(r) < 0.5).count() as f64;
        let lacking = ((lacking + 0.5) / (ordinary.len() + 5) as f64).clamp(RARELY, MISSING);
        let missing = (lacking / MISSING).ln();
        let there = ((1.0 - lacking) / (1.0 - MISSING)).ln();
        for (say, r) in says.iter_mut().zip(rallies) {
            *say += missing + (there - missing) * sign(r);
        }
    }
    let emptier = |full: f64, than: f64| 1.0 - (full / than).min(1.0);
    for (say, r) in says.iter_mut().zip(rallies) {
        *say -= EMPTY_BEFORE * emptier(r.before, 0.45)
            + EMPTY_DURING * emptier(r.during, 0.5)
            + EMPTY_AFTER * emptier(r.after, 0.45);
        *say = say.clamp(-MOST, MOST);
    }
    says
}

/// Whether each of the rallies found is part of the match. `spans` must be in
/// time order.
pub fn in_match(spans: &[Span], seen: &Seen) -> Vec<bool> {
    if spans.is_empty() {
        return Vec::new();
    }
    let seconds = (seen.end_ms.max(0) / 1000) as usize + 1;
    let up = two_balls(seen, seconds);
    let two = around(&up, 30, 30);
    let full = filled(seen, spans, &two);
    let of = |t_ms: i64| (t_ms.max(0) as usize / 1000).min(seconds - 1);
    let aspect = seen.camera.height / seen.camera.width;
    let rallies: Vec<Rally> = spans
        .iter()
        .map(|s| {
            let (from, to) = (s.from_ms as f64 / 1000.0, s.to_ms as f64 / 1000.0);
            // At the very start or end of a video there is nothing to go by.
            let before = if from >= 3.0 { mean(&full, from - 20.0, from) } else { 1.0 };
            let after = if seconds as f64 - to >= 3.0 { mean(&full, to, to + 20.0) } else { 1.0 };
            let during = mean(&full, from, to);
            Rally {
                server: server(seen.bodies, s.from_ms),
                spread: spread(seen.bodies, s.from_ms),
                hit: hardest(seen.ball, s.from_ms, s.to_ms, aspect),
                before,
                during,
                after,
                ordinary: before >= 0.6 && during >= 0.6 && two[of(s.from_ms)] < 0.04,
            }
        })
        .collect();

    let mut says: Vec<f64> = two
        .iter()
        .zip(around(&full, 5, 5))
        .map(|(&two, full)| {
            SECOND * (CALM - TWO_COUNTS * ramp(two, TWO) - EMPTY_COUNTS * (1.0 - ramp(full, FULL)))
        })
        .collect();
    let mut price: Vec<f64> = around(&full, 2, 2)
        .into_iter()
        .map(|full| if full < 0.3 { CHANGE_WHEN_EMPTY } else { CHANGE })
        .collect();
    let evidence = evidence(&rallies);
    for (s, say) in spans.iter().zip(&evidence) {
        let first = of(s.from_ms);
        says[first] += say;
        // Never in the middle of a rally.
        let last = ((s.to_ms + 999) / 1000).max(0) as usize;
        for p in price.iter_mut().take(last).skip(first + 1) {
            *p = f64::INFINITY;
        }
    }
    let playing = divide(&says, &price);
    let mut counts: Vec<bool> = spans.iter().map(|s| playing[of(s.from_ms)]).collect();

    // The balls of a warm-up are still counted half a minute into the match. So
    // a rally right beside the match is judged by the side that faces it.
    let [before, after] = [around(&up, 30, 0), around(&up, 0, 30)];
    let belongs = |i: usize, two: f64, wait_ms: i64| {
        two < TWO[0] && wait_ms < NEXT_MS && evidence[i] >= CLEARLY && rallies[i].during >= FULL[1]
    };
    for i in (0..spans.len().saturating_sub(1)).rev() {
        let wait = spans[i + 1].from_ms - spans[i].to_ms;
        counts[i] |= counts[i + 1] && belongs(i, after[of(spans[i].from_ms)], wait);
    }
    for i in 1..spans.len() {
        let wait = spans[i].from_ms - spans[i - 1].to_ms;
        counts[i] |= counts[i - 1] && belongs(i, before[of(spans[i].to_ms)], wait);
    }
    counts
}

/// The likeliest division into match (true) and not, given what each second says
/// for the match and the price of changing at it.
fn divide(says: &[f64], price: &[f64]) -> Vec<bool> {
    let mut best = [0.0f64; 2];
    let mut came = Vec::with_capacity(says.len());
    for (&say, &price) in says.iter().zip(price) {
        let from = [0, 1].map(|now| if best[now] >= best[1 - now] - price { now } else { 1 - now });
        best = [0, 1].map(|now| best[now].max(best[1 - now] - price) + if now == 1 { say / 2.0 } else { -say / 2.0 });
        came.push(from);
    }
    let mut now = usize::from(best[1] >= best[0]);
    let mut playing = vec![false; says.len()];
    for (is, from) in playing.iter_mut().zip(&came).rev() {
        *is = now == 1;
        now = from[now];
    }
    playing
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at the side of the court.
    fn camera() -> Camera {
        Camera {
            rotation: [1.6276, 1.5519, -1.0381],
            translation: [-8.3943, -2.137, 14.9307],
            focal_px: 703.95,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    }

    /// A made-up video, second by second: what people and balls do in it.
    struct Video {
        spans: Vec<Span>,
        balls: Vec<Followed>,
        ball: Vec<Point>,
        bodies: Vec<Body>,
        end_ms: i64,
    }

    impl Video {
        fn new() -> Video {
            Video { spans: Vec::new(), balls: Vec::new(), ball: Vec::new(), bodies: Vec::new(), end_ms: 0 }
        }

        fn people(&mut self, seconds: i64, at: &[[f32; 2]]) {
            for t in (self.end_ms..self.end_ms + seconds * 1000).step_by(100) {
                self.bodies.extend(at.iter().map(|&at| Body { t_ms: t, at }));
            }
        }

        /// A ball across the net, `took` seconds long. The match ball if `played`.
        fn fly(&mut self, from_ms: i64, took: f64, along: [f64; 2], played: bool) {
            let steps = (took * 30.0) as i64;
            let path: Followed = (0..=steps)
                .map(|i| {
                    let part = i as f64 / steps as f64;
                    let y = along[0] + (along[1] - along[0]) * part;
                    let p = camera().project([4.5, y, 2.0 + 6.0 * part * (1.0 - part)]).unwrap();
                    (from_ms + i * 1000 / 30, (p[0] / 1920.0) as f32, (p[1] / 1080.0) as f32, 3)
                })
                .collect();
            if played {
                let flight = self.balls.len() as u32;
                self.ball.extend(path.iter().map(|&(t_ms, x, y, votes)| Point { t_ms, x, y, votes, estimated: false, flight }));
            }
            self.balls.push(path);
        }

        /// Rallies as they are in a match: both teams spread out, someone serving.
        fn match_play(&mut self, rallies: usize, server_seen: bool) {
            for _ in 0..rallies {
                let from = self.end_ms + 8000;
                let mut at = teams();
                if server_seen {
                    at[0] = [4.5, -1.0];
                }
                self.people(20, &at);
                for hit in 0..5 {
                    let along = if hit % 2 == 0 { [1.0, 17.0] } else { [17.0, 1.0] };
                    self.fly(from + 1000 * hit, 0.9, along, true);
                }
                self.spans.push(Span { from_ms: from, to_ms: from + 6000, sure: 0.9 });
                self.end_ms += 20_000;
            }
        }

        /// Everyone hitting at once, some of it taken for rallies.
        fn warm_up(&mut self, times: usize) {
            for _ in 0..times {
                let from = self.end_ms + 5000;
                self.people(15, &[[4.0, 6.0], [4.5, 6.5], [5.0, 6.0], [4.0, 12.0], [4.5, 12.5], [5.0, 12.0], [4.0, -1.0]]);
                for s in 0..15 {
                    self.fly(self.end_ms + 1000 * s, 0.9, [1.0, 17.0], s % 5 == 0);
                    self.fly(self.end_ms + 1000 * s + 100, 0.8, [17.0, 1.0], false);
                }
                self.spans.push(Span { from_ms: from, to_ms: from + 4000, sure: 0.8 });
                self.end_ms += 15_000;
            }
            self.ball.sort_by_key(|p| p.t_ms);
        }

        fn counted(&self) -> Vec<bool> {
            let camera = camera();
            in_match(&self.spans, &Seen { end_ms: self.end_ms, balls: &self.balls, ball: &self.ball, bodies: &self.bodies, camera: &camera })
        }
    }

    fn teams() -> Vec<[f32; 2]> {
        let half = [[1.5, 3.0], [4.5, 2.0], [7.5, 3.0], [1.5, 7.0], [4.5, 7.5], [7.5, 7.0]];
        half.iter().copied().chain(half.iter().map(|p| [p[0], 18.0 - p[1]])).collect()
    }

    #[test]
    fn a_warm_up_isnt_counted_and_the_match_is() {
        let mut v = Video::new();
        v.warm_up(12);
        v.match_play(12, true);
        let counted = v.counted();
        assert!(counted[..12].iter().all(|c| !c), "{counted:?}");
        assert!(counted[12..].iter().all(|&c| c), "{counted:?}");
    }

    #[test]
    fn a_warm_up_right_after_the_match_takes_no_rally_with_it() {
        let mut v = Video::new();
        v.match_play(12, true);
        v.warm_up(12);
        let counted = v.counted();
        assert!(counted[..12].iter().all(|&c| c), "{counted:?}");
        assert!(counted[12..].iter().all(|c| !c), "{counted:?}");
    }

    #[test]
    fn throws_on_an_empty_court_between_sets_arent_counted() {
        let mut v = Video::new();
        v.match_play(10, true);
        let at = v.end_ms + 40_000;
        v.people(80, &[[4.5, 8.0]]);
        v.spans.push(Span { from_ms: at, to_ms: at + 3000, sure: 0.7 });
        v.end_ms += 80_000;
        v.match_play(10, true);
        let counted = v.counted();
        let expected: Vec<bool> = (0..21).map(|i| i != 10).collect();
        assert_eq!(counted, expected);
    }

    #[test]
    fn a_match_is_kept_whole_when_the_camera_never_shows_a_server_or_the_ball() {
        let mut v = Video::new();
        v.match_play(15, false);
        assert!(v.counted().iter().all(|&c| c));
        (v.ball, v.balls) = (Vec::new(), Vec::new());
        assert!(v.counted().iter().all(|&c| c));
        v.bodies.retain(|b| b.at[1] < 9.0);
        assert!(v.counted().iter().all(|&c| c));
    }

    #[test]
    fn nothing_found_is_nothing_counted() {
        assert!(Video::new().counted().is_empty());
    }

    #[test]
    fn stretches_lie_around_and_between_the_rallies_that_count() {
        let found = |from_ms: i64| Span { from_ms, to_ms: from_ms + 2000, sure: 0.8 };
        let live = [(100_000, 110_000), (130_000, 140_000), (150_000, 160_000), (250_000, 260_000)];
        // One false rally in a short wait, and none in a long one.
        let all = periods(&live, &[found(20_000), found(30_000), found(143_000)], 270_000);
        let told: Vec<_> = all.iter().map(|p| (p.kind, p.from_ms, p.to_ms, p.left_out)).collect();
        assert_eq!(
            told,
            [(Kind::Before, 0, 100_000, 2), (Kind::Break, 140_000, 150_000, 1), (Kind::Break, 160_000, 250_000, 0)]
        );
        // Nothing but a warm-up.
        assert_eq!(periods(&[], &[found(5000)], 30_000).len(), 1);
    }
}
