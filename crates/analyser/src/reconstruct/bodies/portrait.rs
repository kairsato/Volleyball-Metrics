//! One face for the player built from footage, restored from their clearest
//! frontal views. A broadcast-distance face is 15 to 20 pixels high: bicubic
//! enlargement keeps nothing a face recogniser can match to a photo of the
//! player. GFPGAN restores each view from a learned prior of faces; one view
//! alone invents features, so the restored views are averaged and only what
//! they agree on stays. Measured against a photo of one player in 8.mp4, the
//! average scored 0.68 similarity to his photo against at most 0.30 for seven
//! teammates; bicubic enlargement ranked him fifth of eight.

use anyhow::Result;
use vball_vision::runtime::{Runtime, run};

/// The model in the manifest that this takes. Without it there is no portrait.
pub const FACE_MODEL: &str = "gfpgan-v1.4";
pub const SIZE: usize = 512;
/// FFHQ's eyes, nose tip and mouth corners at 512 pixels, as GFPGAN expects.
const FFHQ: [[f64; 2]; 5] = [
    [192.98138, 239.94708],
    [318.90277, 240.1936],
    [256.63416, 314.01935],
    [201.26117, 371.41043],
    [313.08905, 371.15118],
];
const MOST: usize = 12;
const FEWEST: usize = 3;

/// A face as the crop shows it: its pixels and COCO-WholeBody's 68 face points,
/// in the crop's own coordinates.
pub struct Seen<'a> {
    pub rgb: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub face: Vec<[f32; 3]>,
}

fn linear(v: f64) -> f64 {
    let v = v / 255.;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn encode(v: f64) -> f64 {
    let v = v.clamp(0., 1.);
    255. * if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
}

/// Eye centres, nose tip and mouth corners, and how clearly the face looks
/// at the camera; None if it doesn't.
fn frontal(face: &[[f32; 3]]) -> Option<([[f64; 2]; 5], f64)> {
    if face.len() != 68 {
        return None;
    }
    let sure = [30, 36, 39, 42, 45, 48, 54].iter().map(|&i| face[i][2]).fold(1f32, f32::min);
    let at = |i: usize| [f64::from(face[i][0]), f64::from(face[i][1])];
    let mean = |r: std::ops::Range<usize>| {
        let n = r.len() as f64;
        r.fold([0., 0.], |s, i| [s[0] + at(i)[0] / n, s[1] + at(i)[1] / n])
    };
    let (left, right) = (mean(36..42), mean(42..48));
    let span = (right[0] - left[0]).hypot(right[1] - left[1]);
    if sure < 0.6 || span < 4. || right[0] - left[0] < 0.75 * span {
        return None;
    }
    let across = [(right[0] - left[0]) / span, (right[1] - left[1]) / span];
    let mid = [(left[0] + right[0]) / 2., (left[1] + right[1]) / 2.];
    let off = |p: [f64; 2]| ((p[0] - mid[0]) * across[0] + (p[1] - mid[1]) * across[1]).abs() / span;
    let jaw = [(at(0)[0] + at(16)[0]) / 2., (at(0)[1] + at(16)[1]) / 2.];
    let turn = off(at(30)) + off(jaw);
    if turn > 0.45 {
        return None;
    }
    Some(([left, right, at(30), at(48), at(54)], span * span * f64::from(sure) / (1. + 2. * turn)))
}

/// The similarity (scale, rotation, shift) taking `from` closest to `to`:
/// x' = a x - b y + c, y' = b x + a y + d.
fn similarity(from: &[[f64; 2]; 5], to: &[[f64; 2]; 5]) -> [f64; 4] {
    let n = from.len() as f64;
    let mean = |p: &[[f64; 2]; 5]| p.iter().fold([0., 0.], |s, q| [s[0] + q[0] / n, s[1] + q[1] / n]);
    let (mf, mt) = (mean(from), mean(to));
    let (mut sxx, mut a, mut b) = (0., 0., 0.);
    for (f, t) in from.iter().zip(to) {
        let (x, y) = (f[0] - mf[0], f[1] - mf[1]);
        let (u, v) = (t[0] - mt[0], t[1] - mt[1]);
        sxx += x * x + y * y;
        a += x * u + y * v;
        b += x * v - y * u;
    }
    let (a, b) = (a / sxx, b / sxx);
    [a, b, mt[0] - a * mf[0] + b * mf[1], mt[1] - b * mf[0] - a * mf[1]]
}

/// Catmull-Rom weights, as OpenCV's bicubic resampling uses.
fn cubic(t: f64) -> [f64; 4] {
    const A: f64 = -0.75;
    let w = |x: f64| {
        let x = x.abs();
        if x <= 1. {
            ((A + 2.) * x - (A + 3.)) * x * x + 1.
        } else if x < 2. {
            ((A * x - 5. * A) * x + 8. * A) * x - 4. * A
        } else {
            0.
        }
    };
    [w(1. + t), w(t), w(1. - t), w(2. - t)]
}

/// The face resampled onto FFHQ's layout with the hall's colour taken out,
/// as GFPGAN's planar input in [0, 1].
fn aligned(seen: &Seen, points: &[[f64; 2]; 5], gain: [f64; 3], into: &mut Vec<f32>) {
    let [a, b, c, d] = similarity(points, &FFHQ);
    // Inverse of the similarity: from the 512 square back into the crop.
    let s = a * a + b * b;
    let (ia, ib) = (a / s, -b / s);
    let plane = SIZE * SIZE;
    let start = into.len();
    into.resize(start + 3 * plane, 0.);
    let pixel = |x: i64, y: i64, k: usize| {
        let x = x.clamp(0, seen.width as i64 - 1) as usize;
        let y = y.clamp(0, seen.height as i64 - 1) as usize;
        f64::from(seen.rgb[3 * (y * seen.width + x) + k])
    };
    for v in 0..SIZE {
        for u in 0..SIZE {
            let (p, q) = (u as f64 - c, v as f64 - d);
            let (x, y) = (ia * p - ib * q, ib * p + ia * q);
            let (x0, y0) = (x.floor(), y.floor());
            let (wx, wy) = (cubic(x - x0), cubic(y - y0));
            for k in 0..3 {
                let mut sum = 0.;
                for (j, wy) in wy.iter().enumerate() {
                    for (i, wx) in wx.iter().enumerate() {
                        sum += wx * wy * pixel(x0 as i64 + i as i64 - 1, y0 as i64 + j as i64 - 1, k);
                    }
                }
                let value = encode(linear(sum.clamp(0., 255.)) * gain[k]).round() / 255.;
                into[start + k * plane + v * SIZE + u] = value as f32;
            }
        }
    }
}

/// Restores the clearest frontal views and averages them: a 512x512 RGB face
/// aligned to FFHQ, in the camera's colours again. `white` is the colour a
/// white shirt takes on in the hall (see hallLight in the interface): the
/// model was trained on faces in neutral light. None with too few views.
pub fn restore(views: &[Seen], white: Option<[u8; 3]>, runtime: &Runtime, model: &std::path::Path) -> Result<Option<Vec<u8>>> {
    let mut ranked: Vec<_> = views
        .iter()
        .filter_map(|s| frontal(&s.face).map(|(p, q)| (s, p, q)))
        .collect();
    if ranked.len() < FEWEST {
        return Ok(None);
    }
    ranked.sort_by(|a, b| b.2.total_cmp(&a.2));
    ranked.truncate(MOST);
    let target = linear(235.);
    let gain = white.map_or([1.; 3], |w| w.map(|v| target / linear(f64::from(v).max(8.))));
    let mut session = runtime.load(model)?;
    let mut sum = vec![0f64; 3 * SIZE * SIZE];
    let mut input = Vec::with_capacity(3 * SIZE * SIZE);
    for (seen, points, _) in &ranked {
        input.clear();
        aligned(seen, points, gain, &mut input);
        let out = run(&mut session, &[1, 3, SIZE, SIZE], &input, &["restored"])?.remove(0);
        out.expect(&[1, 3, SIZE, SIZE])?;
        for (s, v) in sum.iter_mut().zip(&out.data) {
            *s += (f64::from(*v) * 255.).round();
        }
    }
    let n = ranked.len() as f64;
    let plane = SIZE * SIZE;
    let mut rgb = vec![0u8; 3 * plane];
    for i in 0..plane {
        for k in 0..3 {
            let mean = sum[k * plane + i] / n;
            rgb[3 * i + k] = encode(linear(mean) / gain[k]).round() as u8;
        }
    }
    Ok(Some(rgb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similarity_recovers_a_known_transform() {
        let from = [[10., 20.], [30., 20.], [20., 30.], [12., 40.], [28., 40.]];
        let (a, b, c, d) = (2.0 * 0.3f64.cos(), 2.0 * 0.3f64.sin(), 5., -7.);
        let to = from.map(|[x, y]| [a * x - b * y + c, b * x + a * y + d]);
        let got = similarity(&from, &to);
        for (g, w) in got.iter().zip([a, b, c, d]) {
            assert!((g - w).abs() < 1e-9, "{got:?}");
        }
    }

    #[test]
    fn a_turned_face_is_not_frontal() {
        // Eyes level, nose well off to one side.
        let mut face = vec![[0f32, 0., 0.9]; 68];
        for i in 36..42 {
            face[i] = [100., 100., 0.9];
        }
        for i in 42..48 {
            face[i] = [110., 100., 0.9];
        }
        face[30] = [105., 106., 0.9];
        face[0] = [92., 102., 0.9];
        face[16] = [118., 102., 0.9];
        assert!(frontal(&face).is_some());
        face[30] = [110., 106., 0.9];
        assert!(frontal(&face).is_none());
    }
}
