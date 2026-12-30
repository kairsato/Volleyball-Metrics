//! The match ball. The models see whatever looks like a ball: the one in play,
//! spare balls, balls on the next court and lamps. This picks the flight that
//! best explains one ball in play.

use std::collections::BTreeMap;

/// One model's detection, as fractions of the picture.
#[derive(Clone, Copy, Debug)]
pub struct Detection {
    pub x: f32,
    pub y: f32,
    /// Which model, so that one model counts once.
    pub model: u8,
}

/// Everything the models saw in one picture.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub t_ms: i64,
    pub seen: Vec<Detection>,
}

/// Where the match ball is at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t_ms: i64,
    pub x: f32,
    pub y: f32,
    /// Models that saw it here; 0 where it is only estimated.
    pub votes: u8,
    /// Filled in between sightings.
    pub estimated: bool,
    /// Sightings of one unbroken flight share a number.
    pub flight: u32,
}

/// What is known about the camera, to tell this court's ball from another's.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Picture height over width.
    pub aspect: f32,
    /// The court's left and right edges, as fractions of the picture's width.
    pub span: Option<[f32; 2]>,
}

/// All distances are pixels of a picture 1920 wide, so settings mean the same
/// at any resolution.
const WIDE: f32 = 1920.0;
/// Two models this close saw the same thing.
const SAME: f32 = 15.0;
/// Longest a flight may go unseen and still be followed.
const MAX_GAP_MS: i64 = 200;
/// Something that moves less than this in `STILL_MS` isn't in play.
const STILL_PX: f32 = 35.0;
const STILL_MS: i64 = 400;
/// A spot detected this often, over this long, is part of the hall.
const FIXTURE_CELL: f32 = 24.0;
const FIXTURE_SHARE: f32 = 0.02;
const FIXTURE_SPAN_MS: i64 = 60_000;
/// How far outside the court's edges the match ball is still likely.
const BESIDE: f32 = 0.06;
/// Unseen stretches inside one flight up to this long are filled in.
const FILL_MS: i64 = 200;

#[derive(Clone, Copy, Debug)]
struct Candidate {
    x: f32,
    y: f32,
    votes: u8,
    weight: f32,
}

fn apart(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Detections of one thing by several models become one candidate.
fn candidates(picture: &Picture, view: View) -> Vec<Candidate> {
    let mut groups: Vec<(f32, f32, u32, u32)> = Vec::new(); // sum x, sum y, count, models
    for d in &picture.seen {
        let p = (d.x * WIDE, d.y * WIDE * view.aspect);
        let near = groups.iter_mut().find(|g| {
            g.3 & (1 << d.model) == 0 && apart((g.0 / g.2 as f32, g.1 / g.2 as f32), p) <= SAME
        });
        match near {
            Some(g) => {
                g.0 += p.0;
                g.1 += p.1;
                g.2 += 1;
                g.3 |= 1 << d.model;
            }
            None => groups.push((p.0, p.1, 1, 1 << d.model)),
        }
    }
    groups
        .into_iter()
        .map(|(sx, sy, count, _)| {
            let (x, y) = (sx / count as f32, sy / count as f32);
            // One model alone is often wrong; two agreeing rarely are.
            let mut weight = [0.0, 0.35, 1.0, 1.6, 2.2][count.min(4) as usize];
            if let Some([left, right]) = view.span
                && !(left - BESIDE..=right + BESIDE).contains(&(x / WIDE))
            {
                weight *= 0.3;
            }
            Candidate {
                x,
                y,
                votes: count as u8,
                weight,
            }
        })
        .collect()
}

/// Drops candidates at spots that are detected for much of the video: lamps,
/// scoreboard lights and balls left lying.
fn without_fixtures(times: &[i64], seen: &mut [Vec<Candidate>]) {
    let cell = |c: &Candidate| ((c.x / FIXTURE_CELL) as i32, (c.y / FIXTURE_CELL) as i32);
    let mut spots: BTreeMap<(i32, i32), (u32, i64, i64)> = BTreeMap::new();
    for (&t, here) in times.iter().zip(seen.iter()) {
        for c in here {
            let spot = spots.entry(cell(c)).or_insert((0, t, t));
            spot.0 += 1;
            spot.2 = t;
        }
    }
    let many = (times.len() as f32 * FIXTURE_SHARE).max(90.0);
    for here in seen.iter_mut() {
        here.retain(|c| {
            let (count, first, last) = spots[&cell(c)];
            (count as f32) < many || last - first < FIXTURE_SPAN_MS
        });
    }
}

#[derive(Clone, Debug)]
struct Flight {
    /// Picture number and what was seen there.
    at: Vec<(usize, Candidate)>,
    /// Pixels a second.
    speed: (f32, f32),
}

impl Flight {
    fn last(&self) -> (usize, Candidate) {
        self.at[self.at.len() - 1]
    }

    /// How far a candidate is from where this flight should be by now, if close
    /// enough to be it.
    fn miss(&self, times: &[i64], now: i64, c: &Candidate) -> Option<f32> {
        let (i, last) = self.last();
        let dt = (now - times[i]) as f32 / 1000.0;
        let predicted = (last.x + self.speed.0 * dt, last.y + self.speed.1 * dt);
        let (off, allowed) = if self.at.len() > 1 {
            let speed = self.speed.0.hypot(self.speed.1);
            // A touch can turn it sharply, so fast flights get more room.
            (
                apart(predicted, (c.x, c.y)),
                30.0 + (0.8 * speed).max(1500.0) * dt,
            )
        } else {
            (apart((last.x, last.y), (c.x, c.y)), 15.0 + 3500.0 * dt)
        };
        (off <= allowed).then_some(off)
    }

    fn add(&mut self, times: &[i64], i: usize, c: Candidate) {
        let (before, last) = self.last();
        let dt = (times[i] - times[before]).max(1) as f32 / 1000.0;
        let new = ((c.x - last.x) / dt, (c.y - last.y) / dt);
        self.speed = if self.at.len() > 1 {
            (
                0.6 * new.0 + 0.4 * self.speed.0,
                0.6 * new.1 + 0.4 * self.speed.1,
            )
        } else {
            new
        };
        self.at.push((i, c));
    }

    /// How much this looks like the ball in play: more models, for longer.
    fn worth(&self, times: &[i64]) -> f32 {
        let (first, last) = (times[self.at[0].0], times[self.last().0]);
        let mut low = (f32::MAX, f32::MAX);
        let mut high = (f32::MIN, f32::MIN);
        for (_, c) in &self.at {
            low = (low.0.min(c.x), low.1.min(c.y));
            high = (high.0.max(c.x), high.1.max(c.y));
        }
        if last - first >= STILL_MS && apart(low, high) < STILL_PX {
            return 0.0;
        }
        let lone = self.at.iter().all(|(_, c)| c.votes < 2);
        if lone && self.at.len() < 4 {
            return 0.0;
        }
        let mut before = first - 33;
        self.at
            .iter()
            .map(|&(i, c)| {
                let step = (times[i] - before).clamp(1, 100) as f32 / 33.3;
                before = times[i];
                c.weight * step
            })
            .sum()
    }
}

/// Joins candidates from one picture to the next.
fn follow(times: &[i64], seen: &[Vec<Candidate>]) -> Vec<Flight> {
    let mut done = Vec::new();
    let mut live: Vec<Flight> = Vec::new();
    for (i, (&now, here)) in times.iter().zip(seen).enumerate() {
        let mut still = Vec::with_capacity(live.len());
        for flight in live.drain(..) {
            if now - times[flight.last().0] > MAX_GAP_MS {
                done.push(flight);
            } else {
                still.push(flight);
            }
        }
        live = still;
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for (f, flight) in live.iter().enumerate() {
            for (k, c) in here.iter().enumerate() {
                if let Some(off) = flight.miss(times, now, c) {
                    // Between two as close, the one more models saw.
                    pairs.push((off - 8.0 * f32::from(c.votes), f, k));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut taken_flight = vec![false; live.len()];
        let mut taken = vec![false; here.len()];
        for (_, f, k) in pairs {
            if !taken_flight[f] && !taken[k] {
                taken_flight[f] = true;
                taken[k] = true;
                live[f].add(times, i, here[k]);
            }
        }
        for (k, &c) in here.iter().enumerate() {
            if !taken[k] {
                live.push(Flight {
                    at: vec![(i, c)],
                    speed: (0.0, 0.0),
                });
            }
        }
    }
    done.append(&mut live);
    done
}

/// The set of flights, none at the same time as another, that is worth most. A
/// jump no ball could make between two flights counts against them.
fn best(times: &[i64], flights: &[Flight]) -> Vec<usize> {
    const OVERLAP_MS: i64 = 40;
    const NEAR_MS: i64 = 1000;
    let worth: Vec<f32> = flights.iter().map(|f| f.worth(times)).collect();
    let start = |f: usize| times[flights[f].at[0].0];
    let end = |f: usize| times[flights[f].last().0];
    let mut order: Vec<usize> = (0..flights.len()).filter(|&f| worth[f] > 0.0).collect();
    order.sort_by_key(|&f| (end(f), start(f)));
    let ends: Vec<i64> = order.iter().map(|&f| end(f)).collect();
    // For the first n in order: the best total, and which flight finishes it.
    let mut total = vec![0.0f32; order.len()];
    let mut before: Vec<Option<usize>> = vec![None; order.len()];
    let mut leading: Vec<(f32, Option<usize>)> = Vec::with_capacity(order.len());
    for (n, &f) in order.iter().enumerate() {
        let from = start(f);
        let far = ends.partition_point(|&e| e < from - NEAR_MS).min(n);
        let mut pick = (0.0f32, None);
        if far > 0 {
            let (value, who) = leading[far - 1];
            if value > pick.0 {
                pick = (value, who);
            }
        }
        for m in far..n {
            let g = order[m];
            if end(g) > from + OVERLAP_MS {
                continue;
            }
            let (_, a) = flights[g].last();
            let (_, b) = flights[f].at[0];
            let gap = (from - end(g)).max(0) as f32 / 1000.0;
            let excess = (apart((a.x, a.y), (b.x, b.y)) - 200.0 - 3000.0 * gap).max(0.0);
            let value = total[m] - excess / 100.0;
            if value > pick.0 {
                pick = (value, Some(m));
            }
        }
        total[n] = pick.0 + worth[f];
        before[n] = pick.1;
        let so_far = leading.last().copied().unwrap_or((0.0, None));
        leading.push(if total[n] > so_far.0 {
            (total[n], Some(n))
        } else {
            so_far
        });
    }
    let mut chosen = Vec::new();
    let mut at = leading.last().and_then(|l| l.1);
    while let Some(n) = at {
        chosen.push(order[n]);
        at = before[n];
    }
    chosen.reverse();
    chosen
}

/// One ball followed through the air, whichever ball it is: its sightings, as time
/// in ms, place in the picture and how many models saw it.
pub type Followed = Vec<(i64, f32, f32, u8)>;

/// The match ball, in time order. `pictures` must be in time order.
pub fn match_ball(pictures: &[Picture], view: View) -> Vec<Point> {
    balls(pictures, view).0
}

/// The match ball, and every ball that was followed, the match ball among them.
pub fn balls(pictures: &[Picture], view: View) -> (Vec<Point>, Vec<Followed>) {
    let times: Vec<i64> = pictures.iter().map(|p| p.t_ms).collect();
    let mut seen: Vec<Vec<Candidate>> = pictures.iter().map(|p| candidates(p, view)).collect();
    without_fixtures(&times, &mut seen);
    let flights = follow(&times, &seen);
    let mut out: Vec<Point> = Vec::new();
    for (number, f) in best(&times, &flights).into_iter().enumerate() {
        let flight = number as u32 + 1;
        let point = |i: usize, x: f32, y: f32, votes: u8, estimated: bool| Point {
            t_ms: times[i],
            x: x / WIDE,
            y: y / (WIDE * view.aspect),
            votes,
            estimated,
            flight,
        };
        let mut before: Option<(usize, Candidate)> = None;
        for &(i, c) in &flights[f].at {
            if let Some((j, last)) = before
                && times[i] - times[j] <= FILL_MS
            {
                for k in j + 1..i {
                    let share = (times[k] - times[j]) as f32 / (times[i] - times[j]) as f32;
                    let x = last.x + share * (c.x - last.x);
                    let y = last.y + share * (c.y - last.y);
                    out.push(point(k, x, y, 0, true));
                }
            }
            out.push(point(i, c.x, c.y, c.votes, false));
            before = Some((i, c));
        }
    }
    // Flights may overlap by a picture; keep the first of any repeated time.
    out.sort_by_key(|p| (p.t_ms, p.flight));
    out.dedup_by_key(|p| p.t_ms);
    let followed = flights
        .iter()
        .filter(|f| f.worth(&times) > 0.0)
        .map(|f| {
            f.at.iter()
                .map(|&(i, c)| (times[i], c.x / WIDE, c.y / (WIDE * view.aspect), c.votes))
                .collect()
        })
        .collect();
    (out, followed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: View = View {
        aspect: 0.5625,
        span: None,
    };

    fn at(x: f32, y: f32, models: u8) -> impl Iterator<Item = Detection> {
        (0..models).map(move |model| Detection { x, y, model })
    }

    /// Where the ball in play is at picture `i`: two arcs across the court.
    fn ball(i: usize) -> (f32, f32) {
        let s = (i % 60) as f32 / 60.0;
        let x = if (i / 60).is_multiple_of(2) {
            0.2 + 0.6 * s
        } else {
            0.8 - 0.6 * s
        };
        (x, 0.6 - 1.6 * s * (1.0 - s))
    }

    #[test]
    fn follows_the_ball_in_play_past_a_lamp_and_a_second_ball() {
        let pictures: Vec<Picture> = (0..600)
            .map(|i| {
                let (x, y) = ball(i);
                let mut seen: Vec<Detection> = at(x, y, 3).collect();
                // A lamp every model is sure of.
                seen.extend(at(0.05, 0.05, 4));
                // Another ball, bouncing lower and seen by fewer.
                let bounce = (i % 20) as f32 / 20.0;
                seen.extend(at(0.9, 0.7 - 0.1 * bounce, 2));
                Picture {
                    t_ms: i as i64 * 33,
                    seen,
                }
            })
            .collect();
        let found = match_ball(&pictures, VIEW);
        let near = found
            .iter()
            .filter(|p| {
                let (x, y) = ball((p.t_ms / 33) as usize);
                (p.x - x).hypot(p.y - y) < 0.01
            })
            .count();
        assert!(found.len() > 570, "{} points", found.len());
        assert!(near * 100 >= found.len() * 98, "{near} of {}", found.len());
    }

    #[test]
    fn a_short_gap_is_filled_and_marked_estimated() {
        let pictures: Vec<Picture> = (0..30)
            .map(|i| Picture {
                t_ms: i * 33,
                seen: if (10..13).contains(&i) {
                    Vec::new()
                } else {
                    at(0.2 + 0.01 * i as f32, 0.5, 2).collect()
                },
            })
            .collect();
        let found = match_ball(&pictures, VIEW);
        assert_eq!(found.len(), 30);
        assert_eq!(found.iter().filter(|p| p.estimated).count(), 3);
        assert!((found[11].x - 0.31).abs() < 0.003);
    }

    #[test]
    fn nothing_seen_gives_no_ball() {
        assert!(match_ball(&[], VIEW).is_empty());
        assert!(match_ball(&[Picture::default()], VIEW).is_empty());
    }
}
