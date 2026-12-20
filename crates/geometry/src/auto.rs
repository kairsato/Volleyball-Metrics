//! Finding the court without clicks.
//!
//! The floor of a hall is painted for several sports, and from a low camera most of
//! the volleyball lines can't be seen at all. So lines aren't matched one by one:
//! the camera itself is searched for. A camera scores well when the net it predicts
//! lies on a white tape, its court lines lie on paint, mostly of one colour, and the
//! people standing on its court come out the height of people.

use nalgebra::{Matrix3, Vector3};
use vball_core::court::{LENGTH, NET_DEPTH, WIDTH};
use vball_core::sample::Rng;

use crate::Camera;

/// An averaged picture of an empty hall, and where people were seen in the video.
pub struct Scene<'a> {
    /// Three bytes a pixel.
    pub rgb: &'a [u8],
    pub width: usize,
    pub height: usize,
    /// Boxes around people from many moments, in pixels: left, top, right, bottom.
    pub people: &'a [[f32; 4]],
    pub net_height: f64,
    /// The lens this camera is known to have, as a share of the picture's width, from
    /// courts already confirmed on footage like this. Without it a phone's wide lens
    /// is assumed.
    pub lens: Option<f64>,
}

/// How far a found court can be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sureness {
    /// Fits the picture well and the other good fits agree with it.
    Good,
    /// May be right; worth checking against the picture, and other guesses may be better.
    Unsure,
    /// Fits the picture badly: most often wrong.
    Poor,
}

/// A court scoring at least this, with the other good fits within `SURE_SPREAD` pixels
/// of it, is called good. Below `POOR_SCORE` it is called poor. Set from the
/// pictures of eight videos made worse in a dozen ways (see RESULTS.md), where
/// "good" was within 40 px 23 times in 25 and "poor" 2 times in 22.
const SURE_SCORE: f64 = 21.5;
const SURE_SPREAD: f64 = 35.0;
const POOR_SCORE: f64 = 18.5;

#[derive(Clone, Debug)]
pub struct Candidate {
    pub camera: Camera,
    pub score: f64,
    /// How much of each floor line lies on paint, 0 to 1: the lines across at 0, 6,
    /// 9, 12 and 18 m, then the two sidelines.
    pub lines: [f64; 7],
    /// The same for the top and bottom tapes of the net.
    pub net: [f64; 2],
    /// The share of everyone seen who stands on this court at a person's height.
    pub people: f64,
    /// How far, in pixels, the court moves between the cameras that scored about as
    /// well as this one: small when the picture settles the answer, large when many
    /// different courts would do.
    pub spread: f64,
}

impl Candidate {
    pub fn sureness(&self) -> Sureness {
        if self.score >= SURE_SCORE && self.spread < SURE_SPREAD {
            Sureness::Good
        } else if self.score < POOR_SCORE {
            Sureness::Poor
        } else {
            Sureness::Unsure
        }
    }
}

/// Paint colours told apart: white, black, green, blue, yellow.
const COLOURS: usize = 5;
const WHITE: usize = 0;
/// Line directions told apart: across, falling, upright, rising.
const WAYS: usize = 4;
/// Samples along each line of the court.
const ALONG: usize = 24;
/// Colour classes of the tape that marks volleyball courts.
const TAPE_GREEN: usize = 2;
const TAPE_BLUE: usize = 3;
/// A lens's usual focal length, as a share of the picture's width, and what one
/// "standard step" away from it costs in score.
const LENS_USUAL: f64 = 0.39;
const LENS_COST: f64 = 3.0;
/// How many of the people seen are used to judge a camera.
const PEOPLE_KEPT: usize = 400;
/// The answer is the middle of this many of the best cameras, those scoring within
/// a few `MIDDLE_SCALE`s of the best counting most. The picture often can't tell
/// courts a metre apart, so the middle of what fits is steadier than the single best.
const MIDDLE_OF: usize = 30;
const MIDDLE_SCALE: f64 = 1.5;
/// A camera may lean this far (radians) before it is called impossible.
const LEAN_MOST: f64 = 0.25;

/// For each colour and direction, how far each pixel of a half-size picture is
/// from paint like that, in full-size pixels.
struct Paint {
    width: usize,
    height: usize,
    far: Vec<Vec<u8>>,
}

fn hsv(p: [f32; 3]) -> (f32, f32, f32) {
    let max = p[0].max(p[1]).max(p[2]);
    let min = p[0].min(p[1]).min(p[2]);
    let span = max - min;
    let hue = if span < 1.0 {
        0.0
    } else if max == p[0] {
        60.0 * ((p[1] - p[2]) / span).rem_euclid(6.0)
    } else if max == p[1] {
        60.0 * ((p[2] - p[0]) / span + 2.0)
    } else {
        60.0 * ((p[0] - p[1]) / span + 4.0)
    };
    (hue, if max > 0.0 { span / max } else { 0.0 }, max)
}

/// How much each colour has to be multiplied by to make a picture grey on average, for
/// the halls the colours below were set on, taken as the usual.
const USUAL_TINT: [f64; 3] = [0.84, 0.99, 1.26];

/// What colour of paint a thin streak is, against the floor on both sides of it.
fn colour(on: [f32; 3], beside: [f32; 3]) -> Option<usize> {
    let (hue, sat, value) = hsv(on);
    let (_, floor_sat, floor_value) = hsv(beside);
    if value > floor_value + 14.0 && sat < floor_sat * 0.7 {
        Some(WHITE)
    } else if (65.0..180.0).contains(&hue) && sat > 0.18 {
        Some(2)
    } else if (185.0..265.0).contains(&hue) && sat > 0.1 {
        Some(3)
    } else if value < floor_value * 0.65 {
        Some(1)
    } else if (40.0..65.0).contains(&hue) && sat > 0.4 && value >= floor_value - 5.0 {
        Some(4)
    } else {
        None
    }
}

/// What to multiply each colour by so that the picture's tint is the usual one.
fn balance(rgb: &[u8]) -> [f32; 3] {
    let mut sum = [0f64; 3];
    let mut n = 0f64;
    for p in rgb.as_chunks::<3>().0.iter().step_by(7) {
        for (total, &v) in sum.iter_mut().zip(p) {
            *total += f64::from(v);
        }
        n += 1.0;
    }
    let mean = sum.map(|s| s / n.max(1.0));
    let grey = (mean[0] + mean[1] + mean[2]) / 3.0;
    let off: [f64; 3] = std::array::from_fn(|k| (grey / mean[k].max(1.0)) / USUAL_TINT[k]);
    // Close to the usual tint the colour classes work as set, so nothing is changed.
    if off.iter().all(|o| (0.88..=1.14).contains(o)) {
        return [1.0; 3];
    }
    off.map(|o| o.clamp(0.7, 1.4) as f32)
}

/// Pixels that are thin streaks, unlike both sides of them, with their colour and
/// direction. Specks and short marks, such as floorboard ends, are dropped.
fn streaks(scene: &Scene) -> Vec<Option<(u8, u8)>> {
    let (w, h) = (scene.width as isize, scene.height as isize);
    // Cameras and lights tint a whole picture, and the tint moves every hue. A picture
    // is brought to the tint the colour classes below were set on.
    let gain = balance(scene.rgb);
    let at = |x: isize, y: isize| {
        let i = ((y * w + x) * 3) as usize;
        [0, 1, 2].map(|k| f32::from(scene.rgb[i + k]) * gain[k])
    };
    // Across each direction of line.
    const ACROSS: [(isize, isize); WAYS] = [(0, 1), (1, -1), (1, 0), (1, 1)];
    const HALF: [isize; 3] = [2, 4, 7];
    let mut strength = vec![0f32; (w * h) as usize];
    let mut found: Vec<Option<(u8, u8)>> = vec![None; (w * h) as usize];
    for y in 10..h - 10 {
        for x in 10..w - 10 {
            let on = at(x, y);
            let mut best = 0f32;
            for (way, &(dx, dy)) in ACROSS.iter().enumerate() {
                for &half in &HALF {
                    // Diagonal steps are longer, so fewer are taken.
                    let step = if dx != 0 && dy != 0 {
                        (half * 7 + 5) / 10
                    } else {
                        half
                    };
                    let a = at(x + dx * step, y + dy * step);
                    let b = at(x - dx * step, y - dy * step);
                    let one = [0, 1, 2].map(|k| on[k] - a[k]);
                    let two = [0, 1, 2].map(|k| on[k] - b[k]);
                    let size = |v: [f32; 3]| v.iter().map(|c| c * c).sum::<f32>().sqrt();
                    let (n1, n2) = (size(one), size(two));
                    let weak = n1.min(n2);
                    if weak < 22.0 || weak <= best {
                        continue;
                    }
                    let alike = one.iter().zip(two).map(|(a, b)| a * b).sum::<f32>() / (n1 * n2);
                    if alike < 0.6 {
                        continue;
                    }
                    let beside = [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0);
                    if let Some(c) = colour(on, beside) {
                        best = weak;
                        found[(y * w + x) as usize] = Some((c as u8, way as u8));
                    }
                }
            }
            strength[(y * w + x) as usize] = best;
        }
    }
    // Keep the middle of each streak.
    let thin: Vec<Option<(u8, u8)>> = (0..found.len())
        .map(|i| {
            let (_, way) = found[i]?;
            let (dx, dy) = ACROSS[usize::from(way)];
            let step = (dy * w + dx) as usize;
            (strength[i] >= strength[i - step] && strength[i] >= strength[i + step])
                .then_some(found[i]?)
        })
        .collect();
    // Keep only streaks that run on a way.
    let mut kept = vec![None; thin.len()];
    let mut seen = vec![false; thin.len()];
    for start in 0..thin.len() {
        if seen[start] || thin[start].is_none() {
            continue;
        }
        seen[start] = true;
        let mut group = vec![start];
        let mut next = 0;
        let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
        while next < group.len() {
            let i = group[next];
            next += 1;
            let (x, y) = ((i as isize) % w, (i as isize) / w);
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let j = ((y + dy) * w + x + dx) as usize;
                    if j < thin.len()
                        && !seen[j]
                        && thin[j].is_some_and(|t| Some(t.0) == thin[i].map(|t| t.0))
                    {
                        seen[j] = true;
                        group.push(j);
                    }
                }
            }
        }
        if (right - left).max(bottom - top) >= 28 {
            for i in group {
                kept[i] = thin[i];
            }
        }
    }
    kept
}

impl Paint {
    // A thin green strip mixed with a warm timber floor by downsampling often
    // looks brown. Compare its chroma to both flanks, independently of exposure.
    // Use only this extra evidence in the final fit, after the global search.
    fn add_tape(&mut self, scene: &Scene) {
        let w = scene.width;
        let rgb = scene.rgb.as_chunks::<3>().0;
        let mut tape = vec![false; self.width * self.height];
        if w < 32 || scene.height < 32 {
            return;
        }
        let colour = |i: usize| {
            let [r, g, b] = rgb[i].map(i32::from);
            (g - r, g - b, r)
        };
        for y in 12..scene.height - 12 {
            for x in 12..w - 12 {
                let i = y * w + x;
                let (gr, gb, r) = colour(i);
                if gb < 6 || gr < -30 {
                    continue;
                }
                let flank = |j| {
                    let (a, b, c) = colour(j);
                    gr - a >= 13 && c - r > 14 && gb * 3 > b && 3 * (gr - a) > c - r
                };
                if [4, 9, 4 * w, 9 * w]
                    .iter()
                    .any(|&d| flank(i - d) && flank(i + d))
                {
                    tape[y / 2 * self.width + x / 2] = true;
                }
            }
        }
        // Require a run in the direction of the projected segment. A crossing
        // or a small coloured object cannot explain a long court marking.
        for (way, step) in [1, self.width + 1, self.width, self.width - 1]
            .into_iter()
            .enumerate()
        {
            let map = &mut self.far[TAPE_GREEN * WAYS + way];
            for (i, &on) in tape.iter().enumerate() {
                if on
                    && (1..=5)
                        .filter(|d| tape[i - step * d] || tape[i + step * d])
                        .count()
                        >= 3
                {
                    map[i] = 0;
                }
            }
            spread(map, self.width, self.height);
        }
    }

    fn new(scene: &Scene) -> Paint {
        let (width, height) = (scene.width / 2, scene.height / 2);
        let mut far = vec![vec![127u8; width * height]; COLOURS * WAYS];
        // The floor lies below the horizon, which is above the highest feet.
        let mut feet: Vec<f32> = scene.people.iter().map(|b| b[3]).collect();
        feet.sort_by(f32::total_cmp);
        let floor_from = feet
            .get(feet.len() / 20)
            .map_or(scene.height as f32 * 0.35, |y| y - 60.0) as usize;
        for (i, streak) in streaks(scene).into_iter().enumerate() {
            let Some((colour, way)) = streak else {
                continue;
            };
            let (x, y) = (i % scene.width, i / scene.width);
            // Above the floor only the white of the net matters.
            if y < floor_from && usize::from(colour) != WHITE {
                continue;
            }
            let at = (y / 2).min(height - 1) * width + (x / 2).min(width - 1);
            far[usize::from(colour) * WAYS + usize::from(way)][at] = 0;
        }
        for map in &mut far {
            spread(map, width, height);
        }
        Paint { width, height, far }
    }

    #[inline]
    fn away(&self, colour: usize, ways: (usize, usize), x: f64, y: f64) -> usize {
        let at = (y as usize / 2).min(self.height - 1) * self.width
            + (x as usize / 2).min(self.width - 1);
        usize::from(self.far[colour * WAYS + ways.0][at].min(self.far[colour * WAYS + ways.1][at]))
    }
}

/// Distance to the nearest marked pixel, two full-size pixels a step.
fn spread(map: &mut [u8], w: usize, h: usize) {
    let relax = |map: &mut [u8], i: usize, j: usize, by: u8| {
        let through = map[j].saturating_add(by);
        if through < map[i] {
            map[i] = through;
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                relax(map, i, i - 1, 2);
            }
            if y > 0 {
                relax(map, i, i - w, 2);
                if x > 0 {
                    relax(map, i, i - w - 1, 3);
                }
                if x + 1 < w {
                    relax(map, i, i - w + 1, 3);
                }
            }
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if x + 1 < w {
                relax(map, i, i + 1, 2);
            }
            if y + 1 < h {
                relax(map, i, i + w, 2);
                if x + 1 < w {
                    relax(map, i, i + w + 1, 3);
                }
                if x > 0 {
                    relax(map, i, i + w - 1, 3);
                }
            }
        }
    }
}

/// A camera as the search moves it: where it is, where it looks and its lens.
#[derive(Clone, Copy)]
struct Pose {
    eye: [f64; 3],
    /// Compass direction of view, then how far down, then the lean.
    yaw: f64,
    pitch: f64,
    roll: f64,
    /// Focal length as a share of the width.
    focal: f64,
    k1: f64,
}

impl Pose {
    fn rotation(&self) -> Matrix3<f64> {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        let forward = Vector3::new(cp * cy, cp * sy, -sp);
        let right = Vector3::new(sy, -cy, 0.0);
        let down = forward.cross(&right);
        let right_leant = right * cr + down * sr;
        let down_leant = down * cr - right * sr;
        Matrix3::from_rows(&[
            right_leant.transpose(),
            down_leant.transpose(),
            forward.transpose(),
        ])
    }

    fn camera(&self, width: f64, height: f64) -> Camera {
        let r = nalgebra::Rotation3::from_matrix_unchecked(self.rotation());
        let t = -(r * Vector3::from(self.eye));
        let a = r.scaled_axis();
        Camera {
            rotation: [a.x, a.y, a.z],
            translation: [t.x, t.y, t.z],
            focal_px: self.focal * width,
            k1: self.k1,
            width,
            height,
        }
    }

    /// Cameras that could have filmed a match: above the floor, not leaning much,
    /// and not low down in the middle of the court. The court is the same from
    /// both ends, so only one half is searched.
    fn possible(&self) -> bool {
        let [x, y, z] = self.eye;
        let in_court = (0.0..=WIDTH).contains(&x) && (0.0..=LENGTH).contains(&y);
        (0.8..=12.0).contains(&z)
            && y <= LENGTH / 2.0 + 1.0
            && self.roll.abs() < LEAN_MOST
            && (0.3..=1.6).contains(&self.focal)
            && self.k1.abs() < 0.12
            && (-0.3..=1.2).contains(&self.pitch)
            && !(in_court && z < 3.0)
    }

    fn any(rng: &mut Rng) -> Pose {
        let mut between = |low: f64, high: f64| low + rng.unit() * (high - low);
        let target = [between(1.0, 8.0), between(3.0, 15.0)];
        let turn = between(0.0, std::f64::consts::TAU);
        let distance = between(4.0, 24.0);
        let up = between(1.0f64.ln(), 8.0f64.ln()).exp();
        // Most cameras are level; some lean a good deal.
        let lean = if between(0.0, 1.0) < 0.7 { 0.03 } else { 0.15 };
        Pose {
            eye: [
                target[0] - distance * turn.cos(),
                target[1] - distance * turn.sin(),
                up,
            ],
            yaw: turn + between(-0.5, 0.5),
            pitch: (up - 0.8).atan2(distance) + between(-0.18, 0.18),
            roll: between(-lean, lean),
            focal: between(0.35f64.ln(), 1.3f64.ln()).exp(),
            k1: 0.0,
        }
    }

    /// A small change, `by` setting how small.
    fn near(&self, rng: &mut Rng, by: f64) -> Pose {
        let mut out = *self;
        let mut nudge = |size: f64| (rng.unit() + rng.unit() - 1.0) * size * by;
        // Moving and turning at once keeps the court in view, which is how the
        // parts of a camera are tangled with each other.
        let turn = nudge(0.12);
        let distance = nudge(1.2);
        let centre = [WIDTH / 2.0, LENGTH / 2.0];
        let (dx, dy) = (out.eye[0] - centre[0], out.eye[1] - centre[1]);
        let (s, c) = turn.sin_cos();
        let stretch = 1.0 + distance / dx.hypot(dy).max(1.0);
        out.eye[0] = centre[0] + (dx * c - dy * s) * stretch + nudge(0.3);
        out.eye[1] = centre[1] + (dx * s + dy * c) * stretch + nudge(0.3);
        out.eye[2] *= 1.0 + nudge(0.12);
        out.yaw += turn + nudge(0.04);
        out.pitch += nudge(0.03);
        out.roll += nudge(0.012);
        // A longer lens further off looks much the same.
        out.focal *= stretch.powf(0.7) * (1.0 + nudge(0.06));
        out.k1 += nudge(0.02);
        out
    }
}

/// The court as lines of points: seven on the floor, then the net's two tapes.
fn model(net_height: f64) -> Vec<[Vector3<f64>; ALONG]> {
    let line = |a: [f64; 3], b: [f64; 3]| {
        std::array::from_fn(|i| {
            let t = (i as f64 + 0.5) / ALONG as f64;
            Vector3::from(a) * (1.0 - t) + Vector3::from(b) * t
        })
    };
    let mut out: Vec<_> = [0.0, 6.0, 9.0, 12.0, LENGTH]
        .iter()
        .map(|&y| line([0.0, y, 0.0], [WIDTH, y, 0.0]))
        .collect();
    for x in [0.0, WIDTH] {
        out.push(line([x, 0.0, 0.0], [x, LENGTH, 0.0]));
    }
    for z in [net_height, net_height - NET_DEPTH] {
        out.push(line([0.0, LENGTH / 2.0, z], [WIDTH, LENGTH / 2.0, z]));
    }
    out
}

struct Judge<'a> {
    /// The lens to expect, as a share of the picture's width, and how sharply.
    lens: (f64, f64),
    paint: Paint,
    model: Vec<[Vector3<f64>; ALONG]>,
    people: Vec<[f32; 4]>,
    scene: &'a Scene<'a>,
}

impl Judge<'_> {
    /// `near` is how much closeness to paint counts at each distance.
    fn judge(&self, pose: &Pose, near: &[f64; 128]) -> (f64, [f64; 7], [f64; 2], f64) {
        let r = pose.rotation();
        let t = -(r * Vector3::from(pose.eye));
        self.judge_view(&r, &t, pose.focal * self.scene.width as f64, pose.k1, near)
    }

    fn judge_view(
        &self,
        r: &Matrix3<f64>,
        t: &Vector3<f64>,
        f: f64,
        k1: f64,
        near: &[f64; 128],
    ) -> (f64, [f64; 7], [f64; 2], f64) {
        let (w, h) = (self.scene.width as f64, self.scene.height as f64);
        let eye_at = -(r.transpose() * t);
        let project = |p: Vector3<f64>| {
            let c = r * p + t;
            if c.z <= 0.3 {
                return None;
            }
            let (x, y) = (c.x / c.z, c.y / c.z);
            let r2 = x * x + y * y;
            if 1.0 + 3.0 * k1 * r2 <= 0.0 {
                return None;
            }
            let d = 1.0 + k1 * r2;
            Some([f * d * x + w / 2.0, f * d * y + h / 2.0])
        };

        let mut on = [[0f64; COLOURS]; 9];
        for (l, line) in self.model.iter().enumerate() {
            let mut points = [None; ALONG];
            for (i, p) in line.iter().enumerate() {
                points[i] = project(*p)
                    .filter(|q| (0.0..w - 1.0).contains(&q[0]) && (0.0..h - 1.0).contains(&q[1]));
            }
            let mut inside = 0;
            let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
            for i in 0..ALONG {
                let Some(q) = points[i] else { continue };
                inside += 1;
                for k in 0..2 {
                    low[k] = low[k].min(q[k]);
                    high[k] = high[k].max(q[k]);
                }
                // Which way the line runs here, from its neighbours.
                let other = if i + 1 < ALONG { points[i + 1] } else { None }.or(if i > 0 {
                    points[i - 1]
                } else {
                    None
                });
                let Some(o) = other else { continue };
                let angle = (o[1] - q[1])
                    .atan2(o[0] - q[0])
                    .rem_euclid(std::f64::consts::PI);
                // 0 across, 1 falling to the right of the picture, 2 upright, 3 rising.
                let turns = angle / std::f64::consts::FRAC_PI_4;
                let ways = (turns as usize % WAYS, (turns as usize + 1) % WAYS);
                if l < 7 {
                    for c in 0..COLOURS {
                        on[l][c] += near[self.paint.away(c, ways, q[0], q[1])];
                    }
                } else {
                    on[l][WHITE] += near[self.paint.away(WHITE, ways, q[0], q[1])];
                }
            }
            // A line that is hardly in the picture, or squeezed into a sliver of it,
            // can't count for much: everything is near paint there.
            let reach = if inside > 0 {
                (high[0] - low[0]).hypot(high[1] - low[1])
            } else {
                0.0
            };
            let weight = ((reach - 40.0) / 260.0).clamp(0.0, 1.0);
            for c in &mut on[l] {
                *c *= weight / f64::from(inside.max(10));
            }
        }
        // The volleyball lines share a colour, though not every hall keeps to it.
        // Halls tape the volleyball court in green or blue, over the permanent lines of
        // other sports (black, white, yellow). So tape counts in full, and the hall's most
        // common other colour only half: a court taped in some other colour is still found.
        let court = (0..COLOURS)
            .max_by(|&a, &b| {
                let sum = |c: usize| (0..7).map(|l| on[l][c]).sum::<f64>();
                sum(a).total_cmp(&sum(b))
            })
            .unwrap_or(0);
        let lines: [f64; 7] = std::array::from_fn(|l| {
            on[l][TAPE_GREEN]
                .max(0.8 * on[l][TAPE_BLUE])
                .max(0.5 * on[l][court])
        });
        // Lines too faint to see mustn't count against a camera.
        let mut best = lines;
        best.sort_by(|a, b| b.total_cmp(a));
        let floor: f64 = best[..5].iter().sum();
        let net = [on[7][WHITE], on[8][WHITE]];

        // People, from where their feet meet this floor and how tall that makes them.
        let back = r.transpose();
        let eye = eye_at;
        let (mut sum, mut halves) = (0.0, [0.0f64; 2]);
        for b in &self.people {
            let u = (f64::from(b[0] + b[2]) / 2.0 - w / 2.0) / f;
            let v = (f64::from(b[3]) - h / 2.0) / f;
            let ray = back * Vector3::new(u, v, 1.0);
            if ray.z >= -1e-6 {
                continue;
            }
            let foot = eye - ray * (eye.z / ray.z);
            if !(-1.0..=WIDTH + 1.0).contains(&foot.x) || !(-2.5..=LENGTH + 2.5).contains(&foot.y) {
                continue;
            }
            let base = r * Vector3::new(foot.x, foot.y, 0.0) + t;
            let up = r.column(2);
            let top = (f64::from(b[1]) - h / 2.0) / f;
            let z = (top * base.z - base.y) / (up.y - top * up.z);
            let off = (z - 1.72) / 0.32;
            let like = (-off * off).exp();
            sum += like;
            halves[usize::from(foot.y > LENGTH / 2.0)] += like;
        }
        let both = halves[0].min(halves[1]) / halves[0].max(halves[1]).max(1e-9);
        let people = sum / self.people.len().max(1) as f64 * (0.6 + 0.4 * (3.0 * both).min(1.0));

        // A camera on a tripod stands at about head height; up in the stands is rarer.
        let high = ((eye_at.z - 2.3) / 2.0).clamp(0.0, 2.0);
        let low = ((1.1 - eye_at.z) / 0.3).clamp(0.0, 2.0);
        // Phone and action cameras see wide; a long lens is rarer.
        let long = ((f / w - 0.5) / 0.15).clamp(0.0, 2.0);
        // Footage here comes from a phone's wide lens, about 0.39 of the picture's width.
        // Wrong courts tended to need a longer lens than that, so a lens far from it costs.
        let lens = ((f / w / self.lens.0).ln() / self.lens.1).powi(2) * LENS_COST;
        // Most footage is level, though a handheld camera may lean a little.
        let world_up = r.column(2);
        let lean = (world_up.x.atan2(-world_up.y).abs() / 0.12).powi(2);
        let score = 4.0 * floor + 12.0 * (net[0] + 0.6 * net[1]) + 10.0 * people
            - 2.5 * high
            - 2.5 * low
            - 3.0 * long
            - lens
            - lean;
        (score, lines, net, people)
    }
}

/// The lens to expect, as a share of the picture's width, and how sharply: the one
/// the footage is known to have, or else a phone's wide lens.
fn expected_lens(scene: &Scene) -> (f64, f64) {
    scene.lens.map_or((LENS_USUAL, 0.15), |l| (l, 0.08))
}

fn closeness(sigma: f64) -> [f64; 128] {
    std::array::from_fn(|d| (-(d as f64).powi(2) / (2.0 * sigma * sigma)).exp())
}

/// Runs `work` on each part of `0..count` on its own thread.
fn spread_out<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let work = &work;
    let mut out: Vec<(usize, T)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                scope.spawn(move || {
                    (t..count)
                        .step_by(threads)
                        .map(|i| (i, work(i)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    out.sort_by_key(|o| o.0);
    out.into_iter().map(|o| o.1).collect()
}

type Stages<'a> = &'a [(f64, f64, usize)];

/// Walks uphill from `from`, in stages of `(how sharp, how far, tries)`.
fn climb(judge: &Judge, from: Pose, seed: u64, stages: Stages) -> (f64, Pose) {
    let mut rng = Rng::new(seed);
    let mut at = from;
    let mut score = 0.0;
    for &(sigma, by, tries) in stages {
        let near = closeness(sigma);
        score = judge.judge(&at, &near).0;
        for _ in 0..tries {
            let next = at.near(&mut rng, by);
            if !next.possible() {
                continue;
            }
            let s = judge.judge(&next, &near).0;
            if s > score {
                (at, score) = (next, s);
            }
        }
    }
    (score, at)
}

impl Pose {
    fn of(camera: &Camera) -> Pose {
        let r = nalgebra::Rotation3::new(Vector3::from(camera.rotation));
        let m = r.matrix();
        let forward = m.row(2).transpose();
        let right = m.row(0).transpose();
        let yaw = forward.y.atan2(forward.x);
        let flat = Vector3::new(yaw.sin(), -yaw.cos(), 0.0);
        let down = forward.cross(&flat);
        Pose {
            eye: camera.position(),
            yaw,
            pitch: (-forward.z).asin(),
            roll: right.dot(&down).asin(),
            focal: camera.focal_px / camera.width,
            k1: camera.k1,
        }
    }
}

/// How far apart two cameras draw the court, in pixels: the middle of the distances
/// between the same court points.
fn apart(a: &Camera, b: &Camera) -> f64 {
    let corners = [
        [0.0, 0.0, 0.0],
        [WIDTH, 0.0, 0.0],
        [0.0, LENGTH, 0.0],
        [WIDTH, LENGTH, 0.0],
        [0.0, 9.0, 2.43],
        [WIDTH, 9.0, 2.43],
    ];
    let mut off: Vec<f64> = corners
        .iter()
        .filter_map(|&p| {
            let (p, q) = (a.project(p)?, b.project(p)?);
            Some((p[0] - q[0]).hypot(p[1] - q[1]))
        })
        .collect();
    off.sort_by(f64::total_cmp);
    // The near corners are often far outside the picture, so the middle one counts.
    off.get(off.len() / 2).copied().unwrap_or(1e4)
}

/// Whether two cameras draw much the same court.
fn alike(a: &Camera, b: &Camera) -> bool {
    apart(a, b) < 45.0
}

/// Searches for the camera. The best few that differ from each other come first;
/// how far the first is ahead of the second says how sure the answer is.
pub fn find(scene: &Scene) -> Vec<Candidate> {
    let mut people: Vec<[f32; 4]> = scene
        .people
        .iter()
        // Feet cut off by the bottom of the picture say nothing about the floor.
        .filter(|b| b[3] < scene.height as f32 - 4.0)
        .copied()
        .collect();
    if people.len() > PEOPLE_KEPT {
        let every = people.len() as f64 / PEOPLE_KEPT as f64;
        people = (0..PEOPLE_KEPT)
            .map(|i| people[(i as f64 * every) as usize])
            .collect();
    }
    let mut judge = Judge {
        lens: expected_lens(scene),
        paint: Paint::new(scene),
        model: model(scene.net_height),
        people,
        scene,
    };

    // A great many cameras looked at roughly.
    const BATCH: usize = 10_000;
    const BATCHES: usize = 300;
    let wide = closeness(18.0);
    let mut rough: Vec<(f64, Pose)> = spread_out(BATCHES, |batch| {
        let mut rng = Rng::new(1 + batch as u64);
        let mut best: Vec<(f64, Pose)> = Vec::new();
        for _ in 0..BATCH {
            let pose = Pose::any(&mut rng);
            if !pose.possible() {
                continue;
            }
            best.push((judge.judge(&pose, &wide).0, pose));
            if best.len() >= 200 {
                best.sort_by(|a, b| b.0.total_cmp(&a.0));
                best.truncate(30);
            }
        }
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        best.truncate(30);
        best
    })
    .into_iter()
    .flatten()
    .collect();
    rough.sort_by(|a, b| b.0.total_cmp(&a.0));
    rough.truncate(3000);

    // Each of the best walks uphill, looking more and more closely.
    let climb =
        |from: Pose, seed: u64, stages: &[(f64, f64, usize)]| climb(&judge, from, seed, stages);
    let mut walked = spread_out(rough.len(), |i| {
        climb(
            rough[i].1,
            1000 + i as u64,
            &[(14.0, 0.8, 60), (9.0, 0.5, 60), (6.0, 0.3, 60)],
        )
    });
    walked.sort_by(|a, b| b.0.total_cmp(&a.0));
    walked.truncate(300);
    let finish = [
        (5.0, 0.35, 250),
        (3.5, 0.2, 300),
        (2.5, 0.1, 300),
        (2.0, 0.04, 300),
    ];
    let mut done = spread_out(walked.len(), |i| {
        climb(walked[i].1, 9000 + i as u64, &finish)
    });
    done.sort_by(|a, b| b.0.total_cmp(&a.0));

    // Fit the geometry we actually deliver. Bending the image can help find
    // a basin, but ranking a bent court and then straightening it loses lines.
    judge.paint.add_tape(scene);
    let final_fit = |mut pose: Pose, i: usize| {
        pose.k1 = 0.0;
        let mut rng = Rng::new(41000 + i as u64);
        let mut score = 0.0;
        for (sigma, by, tries) in [
            (12., 0.6, 240),
            (7., 0.28, 300),
            (4., 0.12, 300),
            (2.5, 0.045, 320),
            (2., 0.013, 200),
        ] {
            let near = closeness(sigma);
            let eval = |p: &Pose| {
                let (s, l, n, _) = judge.judge(p, &near);
                let side = (p.eye[1] - 9.).abs() < 3. && p.eye[2] > 2.5;
                let cross = l[0] + l[1] + l[3] + l[4];
                let lengthwise = l[5] + l[6];
                // An edge-on net projects to a single strip. The orthogonal
                // floor lines are essential for resolving its scale and depth.
                s + 3. * cross + 7. * lengthwise + 5. * cross.min(lengthwise)
                    - if side { 8. * (n[0] + 0.6 * n[1]) } else { 0. }
            };
            score = eval(&pose);
            for _ in 0..tries {
                let mut next = pose.near(&mut rng, by);
                next.k1 = 0.;
                if !next.possible() {
                    continue;
                }
                let alt = eval(&next);
                if alt > score {
                    score = alt;
                    pose = next;
                }
            }
        }
        (score, pose)
    };
    // Repeated court markings can mimic a full court rotated through 90°.
    // Keep the viewing direction supported by the original net and people.
    // Opposite ends are equivalent, so compare axes modulo half a turn.
    let votes = done
        .iter()
        .take(MIDDLE_OF)
        .fold([0., 0.], |[x, y], (_, p)| {
            [x + (2. * p.yaw).cos(), y + (2. * p.yaw).sin()]
        });
    let direction = votes[1].atan2(votes[0]) * 0.5;
    let agreement = votes[0].hypot(votes[1]) / MIDDLE_OF as f64;
    let rank = |(score, p): (f64, Pose)| {
        let people = judge.judge(&p, &closeness(3.)).3;
        let empty = if judge.people.len() >= 30 {
            (0.15 - people).max(0.) * 80. + (0.32 - people).max(0.) * 20.
        } else {
            0.
        };
        (
            score - 18. * agreement * (p.yaw - direction).sin().powi(2) - empty,
            p,
        )
    };
    done = spread_out(done.len(), |i| rank(final_fit(done[i].1, i)));
    done.sort_by(|a, b| b.0.total_cmp(&a.0));

    let near = closeness(3.0);
    // With a blurred, edge-on net, all global finalists can be from the
    // wrong orientation. Re-seed the straight fit from the two standard
    // camera positions at different heights, setbacks and zooms. Keep only
    // physically supported alternatives, never replace a well-supported fit.
    let (score, _, net, people) = judge.judge(&done[0].1, &near);
    if !judge.people.is_empty() && (people < 0.2 || score < SURE_SCORE || net[0] < 0.4) {
        let extra = spread_out(384, |i| {
            let side = i % 2 == 0;
            let distance = [2., 3.5, 5., 7.][i / 2 % 4];
            let z = [1.5, 2.5, 4., 5.5][i / 8 % 4];
            let focal = judge.lens.0 * [1., 1.25, 1.55][i / 32 % 3];
            let tilt = [0., 0.06, -0.06, 0.12][i / 96];
            let start = Pose {
                eye: if side {
                    [-distance, 9., z]
                } else {
                    [4.5, -distance, z]
                },
                yaw: if side {
                    0.
                } else {
                    std::f64::consts::FRAC_PI_2
                },
                pitch: (z - 0.7).atan2(distance + if side { 4.5 } else { 9. }) + tilt,
                roll: 0.,
                focal,
                k1: 0.,
            };
            rank(final_fit(start, 1000 + i))
        });
        done.extend(extra.into_iter().filter(|(_, p)| {
            let (_, l, _, seen) = judge.judge(p, &near);
            seen > 0.2 && l[5] + l[6] > 0.2 && l[..5].iter().any(|s| *s > 0.4)
        }));
        done.sort_by(|a, b| b.0.total_cmp(&a.0));
    }
    let (w, h) = (scene.width as f64, scene.height as f64);

    // The middle of the best: the camera whose court is nearest, on the whole, to the
    // courts of the others, those scoring best counting most.
    let top: Vec<(f64, Camera)> = done
        .iter()
        .take(MIDDLE_OF)
        .map(|(s, p)| (*s, p.camera(w, h)))
        .collect();
    let weight: Vec<f64> = top
        .iter()
        .map(|t| ((t.0 - top[0].0) / MIDDLE_SCALE).exp())
        .collect();
    let cost: Vec<f64> = (0..top.len())
        .map(|i| {
            (0..top.len())
                .map(|j| weight[j] * apart(&top[i].1, &top[j].1).min(500.0))
                .sum::<f64>()
        })
        .collect();
    let middle = (0..top.len())
        .min_by(|&a, &b| cost[a].total_cmp(&cost[b]))
        .unwrap_or(0);
    // How far the best cameras sit from a court: the weighted middle of their distances.
    let spread_of = |camera: &Camera| {
        let mut off: Vec<(f64, f64)> = (0..top.len())
            .map(|j| (apart(camera, &top[j].1).min(500.0), weight[j]))
            .collect();
        off.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = off.iter().map(|o| o.1).sum::<f64>() / 2.0;
        let mut seen = 0.0;
        off.iter()
            .find(|o| {
                seen += o.1;
                seen >= half
            })
            .map_or(500.0, |o| o.0)
    };

    let mut out: Vec<Candidate> = Vec::new();
    let add = |pose: &Pose, out: &mut Vec<Candidate>| {
        let camera = pose.camera(w, h);
        if out.iter().any(|c| alike(&c.camera, &camera)) {
            return;
        }
        // The search may use a lens bend to find the court; the court it offers has
        // none, so its lines are straight, and it is scored as offered.
        let flat = camera.straightened();
        let r = nalgebra::Rotation3::new(Vector3::from(flat.rotation));
        let t = Vector3::from(flat.translation);
        let (score, lines, net, people) =
            judge.judge_view(r.matrix(), &t, flat.focal_px, 0.0, &near);
        out.push(Candidate {
            score,
            lines,
            net,
            people,
            spread: spread_of(&camera),
            camera: flat,
        });
    };
    // Prefer the consensus unless it is visibly weaker than the best fit.
    let chosen = if done[0].0 - done[middle].0 > 1.5 {
        0
    } else {
        middle
    };
    if let Some(first) = done.get(chosen) {
        add(&first.1, &mut out);
    }
    for (_, pose) in &done {
        if out.len() == 5 {
            break;
        }
        add(pose, &mut out);
    }
    out
}

/// A known camera, moved to the best nearby by the search's own measure.
pub fn polish(scene: &Scene, camera: &Camera) -> Candidate {
    let judge = Judge {
        lens: expected_lens(scene),
        paint: Paint::new(scene),
        model: model(scene.net_height),
        people: scene.people.to_vec(),
        scene,
    };
    let finish = [
        (9.0, 0.5, 150),
        (6.0, 0.3, 150),
        (5.0, 0.35, 250),
        (3.5, 0.2, 300),
        (2.5, 0.1, 300),
        (2.0, 0.04, 300),
    ];
    let (_, pose) = climb(&judge, Pose::of(camera), 5, &finish);
    let flat = pose
        .camera(scene.width as f64, scene.height as f64)
        .straightened();
    let r = nalgebra::Rotation3::new(Vector3::from(flat.rotation));
    let t = Vector3::from(flat.translation);
    let (score, lines, net, people) =
        judge.judge_view(r.matrix(), &t, flat.focal_px, 0.0, &closeness(3.0));
    Candidate {
        camera: flat,
        score,
        lines,
        net,
        people,
        spread: 0.0,
    }
}

/// How a known camera scores, to see what the search should be finding.
pub fn rate(scene: &Scene, camera: &Camera) -> Candidate {
    let judge = Judge {
        lens: expected_lens(scene),
        paint: Paint::new(scene),
        model: model(scene.net_height),
        people: scene.people.to_vec(),
        scene,
    };
    let r = nalgebra::Rotation3::new(Vector3::from(camera.rotation));
    let t = Vector3::from(camera.translation);
    let (score, lines, net, people) =
        judge.judge_view(r.matrix(), &t, camera.focal_px, camera.k1, &closeness(3.0));
    Candidate {
        camera: *camera,
        score,
        lines,
        net,
        people,
        spread: 0.0,
    }
}

/// Where the court's points fall in the picture through `camera`, as fractions of
/// it: the floor marks, then the net's top and bottom at each sideline. Points a
/// little outside the picture are kept, as the court screen can show them.
pub fn points(camera: &Camera, net_height: f64) -> std::collections::BTreeMap<String, [f64; 2]> {
    vball_core::court::LANDMARKS
        .iter()
        .filter(|l| !l.id.starts_with("ant"))
        .filter_map(|l| {
            let q = camera.project(l.position(net_height))?;
            let at = [q[0] / camera.width, q[1] / camera.height];
            at.iter()
                .all(|v| (-2.0..=3.0).contains(v))
                .then(|| (l.id.to_string(), at))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faint_tape_needs_contrast_on_both_sides_and_a_continuous_run() {
        let mut rgb = [187, 154, 107].repeat(80 * 80);
        for x in 16..64 {
            let i = (40 * 80 + x) * 3;
            rgb[i..i + 3].copy_from_slice(&[147, 136, 99]);
        }
        rgb[4860..4863].copy_from_slice(&[147, 136, 99]);
        let scene = Scene {
            rgb: &rgb,
            width: 80,
            height: 80,
            people: &[],
            net_height: 2.43,
            lens: None,
        };
        let mut paint = Paint::new(&scene);
        paint.add_tape(&scene);
        assert_eq!(paint.away(TAPE_GREEN, (0, 1), 42., 40.), 0);
        assert!(paint.away(TAPE_GREEN, (0, 1), 20., 20.) > 10);
    }

    #[test]
    fn either_half_and_a_net_top_predict_the_whole_court() {
        let camera = Pose {
            eye: [4.9, -3.4, 1.7],
            yaw: std::f64::consts::FRAC_PI_2,
            pitch: 0.05,
            roll: 0.0,
            focal: 0.4,
            k1: 0.0,
        }
        .camera(1920., 1080.);
        let all = points(&camera, 2.43);
        for half in ["near_", "far_"] {
            let mut five = all.clone();
            five.retain(|id, _| id.starts_with(half) || id.starts_with("mid_") || id == "net_left");
            assert_eq!(five.len(), 5);
            let (court, shown) = crate::entry::mark(five, 2.43, true, 1920., 1080.).unwrap();
            assert!(court.confirmed, "{half}: {:?}", shown["rejected"]);
            for (id, p) in &all {
                for k in 0..2 {
                    assert!((shown["predicted"][id][k].as_f64().unwrap() - p[k]).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn a_found_camera_gives_points_that_solve_back_to_it() {
        let camera = Pose {
            eye: [4.9, -3.4, 1.7],
            yaw: std::f64::consts::FRAC_PI_2,
            pitch: 0.05,
            roll: 0.0,
            focal: 0.4,
            k1: 0.0,
        }
        .camera(1920.0, 1080.0);
        let points = points(&camera, 2.43);
        assert!(points.contains_key("net_left") && points.contains_key("far_left"));
        let entry = crate::entry::CourtEntry {
            points,
            net_height: 2.43,
            placed_by: "automatic search".into(),
            confirmed: false,
            fit: None,
        };
        let (fit, _) = crate::entry::fit(&entry, 1920.0, 1080.0).unwrap();
        assert!(fit.rms_px < 1.0, "{}", fit.rms_px);
        let drawn = fit.camera.project([4.5, 6.0, 0.0]).unwrap();
        let real = camera.project([4.5, 6.0, 0.0]).unwrap();
        assert!((drawn[0] - real[0]).hypot(drawn[1] - real[1]) < 2.0);
    }

    #[test]
    fn a_court_is_trusted_only_if_it_fits_and_the_others_agree() {
        let camera = Pose {
            eye: [4.9, -3.4, 1.7],
            yaw: std::f64::consts::FRAC_PI_2,
            pitch: 0.05,
            roll: 0.0,
            focal: 0.4,
            k1: 0.0,
        }
        .camera(1920.0, 1080.0);
        let with = |score, spread| Candidate {
            camera,
            score,
            lines: [0.0; 7],
            net: [0.0; 2],
            people: 0.0,
            spread,
        };
        assert_eq!(with(24.0, 10.0).sureness(), Sureness::Good);
        // A good fit that many other courts fit as well is not settled.
        assert_eq!(with(24.0, 90.0).sureness(), Sureness::Unsure);
        assert_eq!(with(20.5, 10.0).sureness(), Sureness::Unsure);
        assert_eq!(with(15.0, 10.0).sureness(), Sureness::Poor);
    }

    #[test]
    fn a_pose_and_its_camera_agree() {
        let pose = Pose {
            eye: [3.0, -6.0, 4.0],
            yaw: 1.4,
            pitch: 0.3,
            roll: 0.02,
            focal: 0.7,
            k1: 0.0,
        };
        let camera = pose.camera(1920.0, 1080.0);
        let eye = camera.position();
        for k in 0..3 {
            assert!((eye[k] - pose.eye[k]).abs() < 1e-9, "{eye:?}");
        }
        // Looking down the court, right is right and up is up.
        let ahead = camera.project([4.5, 9.0, 0.0]).unwrap();
        assert!(camera.project([8.0, 9.0, 0.0]).unwrap()[0] > ahead[0]);
        assert!(camera.project([4.5, 9.0, 2.0]).unwrap()[1] < ahead[1]);
    }
}
