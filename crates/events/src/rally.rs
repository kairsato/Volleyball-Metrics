//! When play is happening. The ball alone can't say: it is thrown back, spiked
//! in warm-ups and played on the next court. So each moment is judged on what the
//! ball does and what the people on this court do, seconds either side, by a
//! small network trained on matches whose rallies were marked by hand.

use serde::{Deserialize, Serialize};
use vball_core::sample::Rng;

use crate::ball::Point;

/// One moment is judged every this often.
pub const STEP_MS: i64 = 250;
/// What is measured at each step.
const MEASURES: usize = 14;
/// Which steps, before and after, are looked at together.
const AROUND: [i64; 11] = [-32, -16, -8, -4, -2, 0, 2, 4, 8, 16, 32];
const INPUTS: usize = MEASURES * AROUND.len();
const HIDDEN: usize = 24;

/// Someone standing on or near the court at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub t_ms: i64,
    /// Metres across and along the court.
    pub at: [f32; 2],
}

/// What the finder looks at.
pub struct Scene<'a> {
    /// Length of the video.
    pub end_ms: i64,
    pub ball: &'a [Point],
    /// In time order.
    pub bodies: &'a [Body],
    /// Height of the top of the net in the picture, as a fraction from the top.
    pub net_y: f32,
    /// Picture height over width.
    pub aspect: f32,
}

pub type Measures = [f32; MEASURES];

fn window<T>(items: &[T], time: impl Fn(&T) -> i64, from: i64, to: i64) -> &[T] {
    let a = items.partition_point(|i| time(i) < from);
    let b = items.partition_point(|i| time(i) < to);
    &items[a..b]
}

fn measure(scene: &Scene, t: i64) -> Measures {
    let half = 500;
    let ball = window(scene.ball, |p| p.t_ms, t - half, t + half);
    // Pictures come 30 or 60 times a second; count distinct tenths of a second.
    let mut tenths: Vec<i64> = ball.iter().map(|p| p.t_ms / 100).collect();
    tenths.dedup();
    let seen = tenths.len() as f32 / 10.0;
    let mut speed = 0.0;
    let mut steps = 0;
    for pair in ball.windows(2) {
        let dt = (pair[1].t_ms - pair[0].t_ms) as f32 / 1000.0;
        if pair[0].flight == pair[1].flight && dt > 0.0 && dt < 0.2 {
            let d = (pair[1].x - pair[0].x).hypot((pair[1].y - pair[0].y) * scene.aspect);
            speed += d / dt;
            steps += 1;
        }
    }
    let speed = if steps > 0 { speed / steps as f32 } else { 0.0 };
    let above = |p: &Point| (scene.net_y - p.y) * scene.aspect;
    let height = ball.iter().map(above).sum::<f32>() / ball.len().max(1) as f32;
    let highest = ball.iter().map(above).reduce(f32::max).unwrap_or(0.0);
    let spread = |v: &mut dyn Iterator<Item = f32>| {
        let (low, high) = v.fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x), h.max(x)));
        if high >= low { high - low } else { 0.0 }
    };
    let across = spread(&mut ball.iter().map(|p| p.x));

    // People now, and how far each is from where someone was half a second ago.
    let now = window(scene.bodies, |b| b.t_ms, t - 50, t + 50);
    let now = match now.first() {
        Some(first) => {
            let at = first.t_ms;
            &now[..now.partition_point(|b| b.t_ms == at)]
        }
        None => now,
    };
    let was = window(scene.bodies, |b| b.t_ms, t - 560, t - 440);
    let mut moved: Vec<f32> = now
        .iter()
        .filter_map(|b| {
            was.iter()
                .map(|w| (w.at[0] - b.at[0]).hypot(w.at[1] - b.at[1]))
                .reduce(f32::min)
        })
        .collect();
    moved.sort_by(f32::total_cmp);
    let median = moved.get(moved.len() / 2).copied().unwrap_or(0.0);
    let inside = |b: &Body| (-0.5..=9.5).contains(&b.at[0]) && (-0.5..=18.5).contains(&b.at[1]);
    let on: Vec<&Body> = now.iter().filter(|b| inside(b)).collect();
    let near = on.iter().filter(|b| b.at[1] < 9.0).count();
    let far = on.len() - near;
    let balance = near.min(far) as f32 / near.max(far).max(1) as f32;
    let from_net = on.iter().map(|b| (b.at[1] - 9.0).abs()).sum::<f32>() / on.len().max(1) as f32;
    let at_net = on.iter().filter(|b| (b.at[1] - 9.0).abs() < 2.0).count();
    // A server stands behind an end line.
    let behind = now.iter().any(|b| {
        (-0.5..=9.5).contains(&b.at[0])
            && ((-4.0..-0.2).contains(&b.at[1]) || (18.2..22.0).contains(&b.at[1]))
    });
    [
        seen,
        speed.min(3.0),
        height,
        highest,
        across,
        f32::from(ball.is_empty()),
        on.len() as f32 / 12.0,
        median.min(3.0),
        balance,
        from_net / 9.0,
        at_net as f32 / 6.0,
        f32::from(behind),
        spread(&mut on.iter().map(|b| b.at[0])) / 9.0,
        spread(&mut on.iter().map(|b| b.at[1])) / 18.0,
    ]
}

/// What is measured at every step through the video.
pub fn measures(scene: &Scene) -> Vec<Measures> {
    (0..=scene.end_ms / STEP_MS)
        .map(|k| measure(scene, k * STEP_MS))
        .collect()
}

/// The measures around one step, side by side.
fn inputs(all: &[Measures], k: usize, mean: &[f32], scale: &[f32], out: &mut [f32]) {
    for (n, &offset) in AROUND.iter().enumerate() {
        let j = (k as i64 + offset).clamp(0, all.len() as i64 - 1) as usize;
        for m in 0..MEASURES {
            out[n * MEASURES + m] = (all[j][m] - mean[m]) * scale[m];
        }
    }
}

/// The trained finder.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Model {
    mean: Vec<f32>,
    scale: Vec<f32>,
    /// `HIDDEN` rows of `INPUTS` weights and a bias, then the output's: once for each
    /// training run, which are asked together.
    weights: Vec<f32>,
    /// Cost of changing between play and no play when settling the answer.
    pub switch: f32,
}

const WEIGHTS: usize = HIDDEN * (INPUTS + 1) + HIDDEN + 1;

fn forward(weights: &[f32], x: &[f32], hidden: &mut [f32]) -> f32 {
    for (h, row) in hidden
        .iter_mut()
        .zip(weights.as_chunks::<{ INPUTS + 1 }>().0)
    {
        let sum: f32 = row[..INPUTS].iter().zip(x).map(|(w, x)| w * x).sum();
        *h = (sum + row[INPUTS]).max(0.0);
    }
    let out = &weights[HIDDEN * (INPUTS + 1)..];
    let sum: f32 = out[..HIDDEN]
        .iter()
        .zip(hidden.iter())
        .map(|(w, h)| w * h)
        .sum();
    sum + out[HIDDEN]
}

/// One match to learn from: its measures, and at each step whether play was on.
pub struct Lesson {
    pub measures: Vec<Measures>,
    pub play: Vec<bool>,
}

/// A draw from the bell curve with spread 1.
fn normal(rng: &mut Rng) -> f32 {
    let far = (-2.0 * rng.unit().max(1e-12).ln()).sqrt();
    (far * (std::f64::consts::TAU * rng.unit()).cos()) as f32
}

/// Runs of the training that are asked together. In a hall unlike those learned from
/// one run may see nothing where the others do.
const RUNS: u64 = 4;

pub fn train(lessons: &[Lesson]) -> Model {
    let runs: Vec<Model> = std::thread::scope(|s| {
        let running: Vec<_> = (1..=RUNS).map(|seed| s.spawn(move || train_once(lessons, seed))).collect();
        running.into_iter().map(|r| r.join().expect("training stopped")).collect()
    });
    let weights = runs.iter().flat_map(|m| m.weights.iter().copied()).collect();
    let [first, ..] = &runs[..] else { unreachable!() };
    Model { weights, ..first.clone() }
}

fn train_once(lessons: &[Lesson], seed: u64) -> Model {
    const STEPS: usize = 4000;
    const BATCH: usize = 64;
    const RATE: f32 = 2e-3;
    const DECAY: f32 = 0.05;
    const DROP: f32 = 0.4;
    // In another hall people stand and move a little differently, and there are
    // more or fewer of them. Shifting what is measured of them, the same way
    // through a whole example, stops the finder leaning on one hall's habits.
    const SHIFT: f32 = 0.7;
    const FIRST_OF_PEOPLE: usize = 6;
    let count: usize = lessons.iter().map(|l| l.measures.len()).sum();
    let mut mean = vec![0.0f32; MEASURES];
    let mut scale = vec![0.0f32; MEASURES];
    for row in lessons.iter().flat_map(|l| &l.measures) {
        for m in 0..MEASURES {
            mean[m] += row[m] / count as f32;
        }
    }
    for row in lessons.iter().flat_map(|l| &l.measures) {
        for m in 0..MEASURES {
            scale[m] += (row[m] - mean[m]).powi(2) / count as f32;
        }
    }
    for s in &mut scale {
        *s = 1.0 / s.sqrt().max(1e-3);
    }
    let every: Vec<(usize, usize)> = lessons
        .iter()
        .enumerate()
        .flat_map(|(l, lesson)| (0..lesson.measures.len()).map(move |k| (l, k)))
        .collect();
    let mut rng = Rng::new(seed);
    let mut weights: Vec<f32> = (0..WEIGHTS)
        .map(|_| (rng.unit() as f32 - 0.5) * 2.0 / (INPUTS as f32).sqrt())
        .collect();
    let (mut first, mut second) = (vec![0.0f32; WEIGHTS], vec![0.0f32; WEIGHTS]);
    let mut x = vec![0.0f32; INPUTS];
    let mut hidden = vec![0.0f32; HIDDEN];
    let top = HIDDEN * (INPUTS + 1);
    for step in 1..=STEPS {
        let mut grad = vec![0.0f32; WEIGHTS];
        for _ in 0..BATCH {
            let (l, k) = every[(rng.unit() * every.len() as f64) as usize % every.len()];
            let lesson = &lessons[l];
            inputs(&lesson.measures, k, &mean, &scale, &mut x);
            for v in &mut x {
                *v = if (rng.unit() as f32) < DROP {
                    0.0
                } else {
                    *v / (1.0 - DROP)
                };
            }
            for m in FIRST_OF_PEOPLE..MEASURES {
                let shift = SHIFT * normal(&mut rng);
                for around in x.as_chunks_mut::<MEASURES>().0 {
                    around[m] += shift;
                }
            }
            let z = forward(&weights, &x, &mut hidden);
            let off = (1.0 / (1.0 + (-z).exp()) - f32::from(lesson.play[k])) / BATCH as f32;
            for h in 0..HIDDEN {
                grad[top + h] += off * hidden[h];
                if hidden[h] > 0.0 {
                    let back = off * weights[top + h];
                    let row = h * (INPUTS + 1);
                    for (g, &v) in grad[row..row + INPUTS].iter_mut().zip(&x) {
                        *g += back * v;
                    }
                    grad[row + INPUTS] += back;
                }
            }
            grad[top + HIDDEN] += off;
        }
        let rate = RATE * (1.0 - step as f32 / (STEPS + 1) as f32);
        let (fix1, fix2) = (
            1.0 - 0.9f32.powi(step as i32),
            1.0 - 0.999f32.powi(step as i32),
        );
        for i in 0..WEIGHTS {
            first[i] = 0.9 * first[i] + 0.1 * grad[i];
            second[i] = 0.999 * second[i] + 0.001 * grad[i] * grad[i];
            let change = (first[i] / fix1) / ((second[i] / fix2).sqrt() + 1e-8);
            weights[i] -= rate * (change + DECAY * weights[i]);
        }
    }
    Model {
        mean,
        scale,
        weights,
        switch: 4.0,
    }
}

impl Model {
    /// How likely play is at each step.
    pub fn likelihood(&self, all: &[Measures]) -> Vec<f32> {
        let mut x = vec![0.0f32; INPUTS];
        let mut hidden = vec![0.0f32; HIDDEN];
        (0..all.len())
            .map(|k| {
                inputs(all, k, &self.mean, &self.scale, &mut x);
                let runs = self.weights.chunks_exact(WEIGHTS);
                let count = runs.len() as f32;
                let z = runs.map(|run| forward(run, &x, &mut hidden)).sum::<f32>() / count;
                1.0 / (1.0 + (-z).exp())
            })
            .collect()
    }

    /// Whether the saved numbers fit this version of the finder.
    pub fn fits(&self) -> bool {
        !self.weights.is_empty() && self.weights.len().is_multiple_of(WEIGHTS) && self.mean.len() == MEASURES && self.scale.len() == MEASURES
    }
}

/// One stretch of play.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from_ms: i64,
    pub to_ms: i64,
    /// Average likelihood of play through it.
    pub sure: f32,
}

/// Settles the step-by-step likelihoods into stretches of play, paying `switch`
/// for every change so that it doesn't flicker.
pub fn settle(likely: &[f32], switch: f32) -> Vec<Span> {
    const SHORTEST_MS: i64 = 1500;
    if likely.is_empty() {
        return Vec::new();
    }
    let cost = |p: f32, play: bool| -(if play { p } else { 1.0 - p }).max(1e-4).ln();
    let mut best = [cost(likely[0], false), cost(likely[0], true)];
    let mut from: Vec<[usize; 2]> = Vec::with_capacity(likely.len());
    for &p in &likely[1..] {
        let mut next = [0.0f32; 2];
        let mut back = [0usize; 2];
        for state in 0..2 {
            let stay = best[state];
            let change = best[1 - state] + switch;
            back[state] = if change < stay { 1 - state } else { state };
            next[state] = stay.min(change) + cost(p, state == 1);
        }
        best = next;
        from.push(back);
    }
    let mut state = usize::from(best[1] < best[0]);
    let mut play = vec![false; likely.len()];
    for k in (0..likely.len()).rev() {
        play[k] = state == 1;
        if k > 0 {
            state = from[k - 1][state];
        }
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k < play.len() {
        if !play[k] {
            k += 1;
            continue;
        }
        let start = k;
        while k < play.len() && play[k] {
            k += 1;
        }
        let span = Span {
            from_ms: start as i64 * STEP_MS,
            to_ms: k as i64 * STEP_MS,
            sure: likely[start..k].iter().sum::<f32>() / (k - start) as f32,
        };
        if span.to_ms - span.from_ms >= SHORTEST_MS {
            out.push(span);
        }
    }
    out
}

/// How found stretches compare with marked ones.
#[derive(Clone, Copy, Debug)]
pub struct Score {
    /// Marked rallies, found rallies, and pairs that overlap at least half.
    pub marked: usize,
    pub found: usize,
    pub matched: usize,
    pub f1: f32,
    pub precision: f32,
    pub recall: f32,
    /// Share of the video judged correctly, moment by moment.
    pub moments: f32,
}

/// Rally F1 at half overlap: each marked rally can be matched once, by a found
/// one whose intersection over union with it is at least 0.5.
pub fn score(found: &[Span], marked: &[(i64, i64)], end_ms: i64) -> Score {
    let mut used = vec![false; found.len()];
    let mut matched = 0;
    for &(a, b) in marked {
        let best = found
            .iter()
            .enumerate()
            .filter(|&(i, _)| !used[i])
            .map(|(i, s)| {
                let shared = (b.min(s.to_ms) - a.max(s.from_ms)).max(0) as f32;
                let either = (b.max(s.to_ms) - a.min(s.from_ms)).max(1) as f32;
                (shared / either, i)
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((overlap, i)) = best
            && overlap >= 0.5
        {
            used[i] = true;
            matched += 1;
        }
    }
    let precision = matched as f32 / found.len().max(1) as f32;
    let recall = matched as f32 / marked.len().max(1) as f32;
    let steps = (end_ms / STEP_MS).max(1);
    let right = (0..steps)
        .filter(|k| {
            let t = k * STEP_MS;
            let is = found.iter().any(|s| t >= s.from_ms && t < s.to_ms);
            let was = marked.iter().any(|&(a, b)| t >= a && t < b);
            is == was
        })
        .count();
    Score {
        marked: marked.len(),
        found: found.len(),
        matched,
        f1: 2.0 * matched as f32 / (found.len() + marked.len()).max(1) as f32,
        precision,
        recall,
        moments: right as f32 / steps as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_that_a_moving_ball_means_play_and_finds_the_stretches() {
        let mut rng = Rng::new(5);
        let make = |rng: &mut Rng| {
            let (mut measures, mut play) = (Vec::new(), Vec::new());
            for k in 0..1200 {
                let on = (k / 60) % 2 == 1;
                let mut m = [0.0f32; MEASURES];
                for v in &mut m {
                    *v = rng.unit() as f32 * 0.3;
                }
                if on {
                    m[0] += 0.7;
                    m[1] += 0.5;
                }
                measures.push(m);
                play.push(on);
            }
            Lesson { measures, play }
        };
        let lessons = [make(&mut rng)];
        let model = train(&lessons);
        let unseen = make(&mut rng);
        let found = settle(&model.likelihood(&unseen.measures), model.switch);
        let marked: Vec<(i64, i64)> = (0..10)
            .map(|n| ((120 * n + 60) * STEP_MS, (120 * n + 120) * STEP_MS))
            .collect();
        let s = score(&found, &marked, 1200 * STEP_MS);
        assert!(s.f1 > 0.95, "{s:?}");
        // Four runs are asked together; a file with one is read as well.
        let one = train_once(&lessons, 1);
        assert!(model.fits() && one.fits() && model.weights.len() == 4 * one.weights.len());
        assert_eq!(model.weights[..WEIGHTS], one.weights);
        let cut = Model { weights: one.weights[1..].to_vec(), ..one.clone() };
        assert!(!cut.fits());
    }

    #[test]
    fn a_flicker_is_not_a_rally() {
        let mut likely = vec![0.05f32; 40];
        likely[20] = 0.99;
        assert!(settle(&likely, 4.0).is_empty());
    }

    #[test]
    fn overlap_decides_what_counts_as_found() {
        let found = [Span {
            from_ms: 0,
            to_ms: 4000,
            sure: 1.0,
        }];
        assert_eq!(score(&found, &[(1000, 5000)], 8000).matched, 1);
        assert_eq!(score(&found, &[(3000, 8000)], 8000).matched, 0);
    }
}
