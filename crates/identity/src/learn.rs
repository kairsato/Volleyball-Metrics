//! A small layer trained on one video alone, with no names. It learns which
//! differences in appearance mean a different person in this hall today, from
//! two facts that need no labels: one unbroken piece of track is one person, and
//! two people seen at the same moment are different.

use nalgebra::DMatrix;
use vball_core::sample::Rng;
use vball_core::tracks::LOOK;

const OUT: usize = 128;
const STEPS: usize = 600;
const BATCH: usize = 64;
const NEGATIVES: usize = 6;
const TEMPERATURE: f32 = 0.1;
const RATE: f32 = 1e-3;
const DECAY: f32 = 0.05;
const DROPOUT: f64 = 0.2;

/// Raw descriptions as rows, centred on their average and of length one.
pub(crate) fn inputs(looks: &[&[u8; LOOK]], average: &[f32]) -> DMatrix<f32> {
    let mut x = DMatrix::<f32>::zeros(looks.len(), LOOK);
    for (r, look) in looks.iter().enumerate() {
        let mut row: Vec<f32> = look
            .iter()
            .zip(average)
            .map(|(&v, m)| v as f32 / 255.0 - m)
            .collect();
        normalise(&mut row);
        for (c, v) in row.into_iter().enumerate() {
            x[(r, c)] = v;
        }
    }
    x
}

/// Makes `v` of length one, returning the length it had.
pub(crate) fn normalise(v: &mut [f32]) -> f32 {
    let n = v.iter().map(|a| a * a).sum::<f32>().sqrt().max(1e-9);
    v.iter_mut().for_each(|a| *a /= n);
    n
}

/// What to learn from: for each piece that can teach something, the rows of its
/// descriptions, and the other pieces known to be other people.
pub(crate) struct Lesson {
    pub rows: Vec<usize>,
    pub others: Vec<usize>,
}

/// The trained layer: each input row times this gives its place.
pub(crate) fn train(x: &DMatrix<f32>, lessons: &[Lesson], seed: u64) -> DMatrix<f32> {
    let mut rng = Rng::new(seed);
    let scale = 1.0 / (LOOK as f32).sqrt();
    let mut w = DMatrix::from_fn(LOOK, OUT, |_, _| (rng.unit() as f32 * 2.0 - 1.0) * scale);
    let mut mean = DMatrix::<f32>::zeros(LOOK, OUT);
    let mut spread = DMatrix::<f32>::zeros(LOOK, OUT);
    let teachers: Vec<usize> = (0..lessons.len())
        .filter(|&i| lessons[i].rows.len() >= 2 && !lessons[i].others.is_empty())
        .collect();
    if teachers.len() < 3 {
        // Too little to learn from: keep the random layer, which roughly preserves likeness.
        return w;
    }
    let pick = |rng: &mut Rng, n: usize| (rng.unit() * n as f64) as usize % n;
    // Each example is an anchor, a match and some known others.
    const EACH: usize = 2 + NEGATIVES;
    let mut batch = DMatrix::<f32>::zeros(BATCH * EACH, LOOK);
    for step in 1..=STEPS {
        for b in 0..BATCH {
            let lesson = &lessons[teachers[pick(&mut rng, teachers.len())]];
            let n = lesson.rows.len();
            let first = pick(&mut rng, n);
            let second = (first + 1 + pick(&mut rng, n - 1)) % n;
            let mut chosen = vec![lesson.rows[first], lesson.rows[second]];
            for _ in 0..NEGATIVES {
                let other = &lessons[lesson.others[pick(&mut rng, lesson.others.len())]];
                chosen.push(other.rows[pick(&mut rng, other.rows.len())]);
            }
            for (k, row) in chosen.into_iter().enumerate() {
                for c in 0..LOOK {
                    let kept = rng.unit() >= DROPOUT;
                    batch[(b * EACH + k, c)] = if kept {
                        x[(row, c)] / (1.0 - DROPOUT as f32)
                    } else {
                        0.0
                    };
                }
            }
        }
        let z = &batch * &w;
        let mut e = z.clone();
        let mut lengths = vec![0.0f32; z.nrows()];
        for (r, length) in lengths.iter_mut().enumerate() {
            let mut row: Vec<f32> = z.row(r).iter().copied().collect();
            *length = normalise(&mut row);
            for (c, v) in row.into_iter().enumerate() {
                e[(r, c)] = v;
            }
        }
        // Gradient of the contrastive loss with respect to the placed points.
        let mut de: DMatrix<f32> = DMatrix::zeros(e.nrows(), OUT);
        for b in 0..BATCH {
            let a = b * EACH;
            let mut logits = [0.0f32; EACH - 1];
            for (k, l) in logits.iter_mut().enumerate() {
                *l = e.row(a).dot(&e.row(a + 1 + k)) / TEMPERATURE;
            }
            let top = logits.iter().copied().fold(f32::MIN, f32::max);
            let mut q = logits.map(|l| (l - top).exp());
            let total: f32 = q.iter().sum();
            q.iter_mut().for_each(|v| *v /= total);
            for (k, &p) in q.iter().enumerate() {
                let weight = (p - f32::from(k == 0)) / (TEMPERATURE * BATCH as f32);
                for c in 0..OUT {
                    de[(a, c)] += weight * e[(a + 1 + k, c)];
                    de[(a + 1 + k, c)] += weight * e[(a, c)];
                }
            }
        }
        // Back through the normalisation.
        for r in 0..e.nrows() {
            let along: f32 = e.row(r).dot(&de.row(r));
            for c in 0..OUT {
                de[(r, c)] = (de[(r, c)] - along * e[(r, c)]) / lengths[r];
            }
        }
        let gradient = batch.tr_mul(&de);
        // AdamW.
        let (b1, b2) = (0.9f32, 0.999f32);
        let unbias = |b: f32| 1.0 - b.powi(step as i32);
        for i in 0..w.len() {
            mean[i] = b1 * mean[i] + (1.0 - b1) * gradient[i];
            spread[i] = b2 * spread[i] + (1.0 - b2) * gradient[i] * gradient[i];
            let average: f32 = mean[i] / unbias(b1);
            let variance: f32 = spread[i] / unbias(b2);
            let move_by = average / (variance.sqrt() + 1e-8);
            w[i] -= RATE * (move_by + DECAY * w[i]);
        }
    }
    w
}

/// Places every description, as rows of length one.
pub(crate) fn place(looks: &[&[u8; LOOK]], average: &[f32], w: &DMatrix<f32>) -> Vec<Vec<f32>> {
    let mut out = Vec::with_capacity(looks.len());
    for chunk in looks.chunks(4096) {
        let z = inputs(chunk, average) * w;
        for r in 0..z.nrows() {
            let mut row: Vec<f32> = z.row(r).iter().copied().collect();
            normalise(&mut row);
            out.push(row);
        }
    }
    out
}
