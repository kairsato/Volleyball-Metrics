//! Cleaning up a player's movement through a rally.
//!
//! The pose model reads each picture on its own. Where it puts a point in the
//! picture is good, but how far off that point is flickers from one picture to
//! the next, and the limbs stretch with it. So each player's whole rally is
//! fitted at once: to the points in the pictures, to limbs that keep their
//! length, to motion no quicker than a body makes, to feet that stay where
//! they are planted and to jumps that rise and fall as jumps do.

use vball_geometry::Camera;
use vball_vision::pose3d::Pose3d;

/// The kept points, in the order `bodies::KEPT` puts them.
pub(super) const N: usize = 27;
const NOSE: usize = 0;
const EYES: [usize; 2] = [1, 2];
const EARS: [usize; 2] = [3, 4];
const SHOULDERS: [usize; 2] = [5, 6];
const ELBOWS: [usize; 2] = [7, 8];
const WRISTS: [usize; 2] = [9, 10];
const HIPS: [usize; 2] = [11, 12];
const KNEES: [usize; 2] = [13, 14];
const ANKLES: [usize; 2] = [15, 16];
const TOES: [usize; 2] = [17, 18];
const HEELS: [usize; 2] = [19, 20];
const MIDDLES: [usize; 2] = [21, 22];
const INDEXES: [usize; 2] = [23, 24];
const PINKIES: [usize; 2] = [25, 26];

/// Readings further apart than this are fitted on their own.
const BREAK_MS: i64 = 500;
/// Arms move fastest around a touch.
const TOUCH_MS: i64 = 200;
const GRAVITY: f64 = 9.81;
/// Heights off the floor of the ankle, heel and big toe of a foot that is down.
const ANKLE_UP: f64 = 0.09;
const HEEL_UP: f64 = 0.03;
const TOE_UP: f64 = 0.02;

type V3 = [f64; 3];

/// One reading of one player.
pub(super) struct Sample {
    pub t_ms: i64,
    /// Each kept point in the picture, in pixels, and how sure the model was.
    pub seen: [[f64; 2]; N],
    pub score: [f64; N],
    /// How much further off than the hips the model put each, in metres.
    pub depth: [f64; N],
    /// The direction in the court that the depth is measured along.
    pub along: V3,
    /// Where they stood, going by their feet.
    pub stood: [f64; 2],
    /// Which way they face on the floor, or nothing if it can't be told.
    pub face: [f64; 2],
    /// How high their feet were off the floor.
    pub lift: f64,
    /// A first guess at each point, in court metres.
    pub guess: [V3; N],
}

/// One reading of a player, cleaned up.
pub(super) struct Fitted {
    /// The middle of the hips, seen from above.
    pub at: [f64; 2],
    /// How far their feet are off the floor.
    pub lift: f64,
    /// Each kept point around the middle of the hips, in court metres.
    pub joints: [V3; N],
}

/// Points that trade places when the model takes left for right, by the part of
/// the body that trades together. These are the model's own numbers.
fn sides() -> [Vec<(usize, usize)>; 3] {
    let trunk = vec![(1, 2), (3, 4), (5, 6), (11, 12)];
    let mut arms = vec![(7, 8), (9, 10)];
    arms.extend((0..21).map(|k| (91 + k, 112 + k)));
    let legs = vec![(13, 14), (15, 16), (17, 20), (18, 21), (19, 22)];
    [trunk, arms, legs]
}

/// Puts left and right back where the model swapped them for a moment: the
/// labelling that moves each point least, readings in order. `tall` is how tall
/// the player is in the picture, `size` the picture's size, both in pixels.
pub(super) fn unswap(times: &[i64], poses: &mut [&mut Pose3d], size: [f64; 2], tall: f64) {
    let n = times.len().min(poses.len());
    for group in sides() {
        let cost = |i: usize, was: usize, is: usize| -> f64 {
            if times[i] - times[i - 1] > 200 {
                return 0.0;
            }
            let mut sum = 0.0;
            for &(a, b) in &group {
                // The hands follow their wrists; only the larger parts decide.
                if a > 22 {
                    continue;
                }
                for (j, k) in [(a, b), (b, a)] {
                    let before = poses[i - 1][if was == 0 { j } else { k }];
                    let now = poses[i][if is == 0 { j } else { k }];
                    if before[3] > 0.3 && now[3] > 0.3 {
                        let dx = f64::from(now[0] - before[0]) * size[0];
                        let dy = f64::from(now[1] - before[1]) * size[1];
                        sum += dx.hypot(dy) / tall.max(1.0);
                    }
                }
            }
            sum
        };
        // The cheapest way to each labelling of each reading, and from which.
        let mut best = [0.0, 0.05];
        let mut from: Vec<[usize; 2]> = vec![[0, 1]];
        for i in 1..n {
            let mut next = [0.0; 2];
            let mut back = [0; 2];
            for is in 0..2 {
                let via =
                    |was: usize| best[was] + cost(i, was, is) + if was == is { 0.0 } else { 0.02 };
                back[is] = usize::from(via(1) < via(0));
                // The model's own labelling is the likelier.
                next[is] = via(back[is]) + if is == 1 { 0.01 } else { 0.0 };
            }
            best = next;
            from.push(back);
        }
        let mut state = usize::from(best[1] < best[0]);
        for i in (0..n).rev() {
            if state == 1 {
                for &(a, b) in &group {
                    poses[i].swap(a, b);
                }
            }
            state = from[i][state];
        }
    }
}

/// Which way, on the floor, a player faces at one reading, going by their toes
/// and nose in the picture: longer the surer.
fn facing(camera: &Camera, pose: &Pose3d) -> [f64; 2] {
    let at = |j: usize, height: f64| {
        camera.point_at_height(
            [
                f64::from(pose[j][0]) * camera.width,
                f64::from(pose[j][1]) * camera.height,
            ],
            height,
        )
    };
    let sure = |list: &[usize]| {
        let least = list.iter().map(|&j| pose[j][3]).fold(1.0, f32::min);
        f64::from(least - 0.4).max(0.0)
    };
    let mut sum = [0.0; 2];
    let mut add = |from: Option<V3>, to: Option<V3>, weight: f64| {
        if let (Some(a), Some(b)) = (from, to) {
            let d = [b[0] - a[0], b[1] - a[1]];
            let long = d[0].hypot(d[1]);
            if long > 0.03 {
                sum[0] += d[0] / long * weight;
                sum[1] += d[1] / long * weight;
            }
        }
    };
    // Heel to big toe, both on the floor.
    for (heel, toe) in [(19, 17), (22, 20)] {
        add(at(heel, HEEL_UP), at(toe, TOE_UP), sure(&[heel, toe]));
    }
    // Ears to nose, taken at head height.
    let ears = [at(3, 1.6), at(4, 1.6)];
    let middle = match ears {
        [Some(a), Some(b)] => Some(std::array::from_fn(|c| (a[c] + b[c]) / 2.0)),
        _ => None,
    };
    add(middle, at(0, 1.6), 0.5 * sure(&[0, 3, 4]));
    sum
}

/// Puts near and far the right way round. Seen from the side, which shoulder is
/// nearer is a guess the model often gets backwards; which way the feet and
/// face point settles it. Where the model disagrees, the trunk is set as that
/// facing has it and each pair of limb points trades depths. Returns which way
/// the player faces at each reading, or nothing where it can't be told.
pub(super) fn settle_sides(
    camera: &Camera,
    times: &[i64],
    poses: &mut [&mut Pose3d],
) -> Vec<[f64; 2]> {
    let n = times.len().min(poses.len());
    let eye = camera.position();
    let faces: Vec<[f64; 2]> = poses[..n].iter().map(|p| facing(camera, p)).collect();
    let [trunk, arms, legs] = sides();
    let mut out = vec![[0.0; 2]; n];
    for (i, pose) in poses[..n].iter_mut().enumerate() {
        let (mut f, mut many) = ([0.0, 0.0], 0.0);
        for k in (0..n).filter(|&k| (times[k] - times[i]).abs() <= 250) {
            f[0] += faces[k][0];
            f[1] += faces[k][1];
            many += 1.0;
        }
        let long = f[0].hypot(f[1]);
        if long < 0.15 * many {
            continue;
        }
        out[i] = [f[0] / long, f[1] / long];
        // Away from the camera, level, at this player.
        let Some(feet) = camera.floor_point([
            f64::from(pose[15][0] + pose[16][0]) / 2.0 * camera.width,
            f64::from(pose[15][1] + pose[16][1]) / 2.0 * camera.height,
        ]) else {
            continue;
        };
        let away = [feet[0] - eye[0], feet[1] - eye[1]];
        let far = away[0].hypot(away[1]).max(1e-6);
        // How far off their left side is, against their right: left of
        // someone facing `f` is `(-f.y, f.x)`.
        let left = (-f[1] * away[0] + f[0] * away[1]) / (long * far);
        if left.abs() < 0.35 {
            continue;
        }
        let side = left.signum() as f32;
        // Shoulders and hips are about this far apart, in metres.
        for (a, b, wide) in [(5, 6, 0.38_f32), (11, 12, 0.19)] {
            if (pose[a][2] - pose[b][2]) * side <= 0.0 {
                let middle = (pose[a][2] + pose[b][2]) / 2.0;
                let apart = wide * left as f32;
                pose[a][2] = middle + apart / 2.0;
                pose[b][2] = middle - apart / 2.0;
            }
        }
        for &(a, b) in trunk.iter().filter(|p| p.0 < 5).chain(&arms).chain(&legs) {
            if (pose[a][2] - pose[b][2]) * side < -0.04 {
                let (l, r) = (pose[a][2], pose[b][2]);
                pose[a][2] = r;
                pose[b][2] = l;
            }
        }
    }
    out
}

/// Takes the flicker out of the model's depths: each point's middle value over
/// a few readings, which keeps a real swing but not a one-off.
pub(super) fn settle_depth(times: &[i64], poses: &mut [&mut Pose3d], points: &[usize]) {
    let n = times.len().min(poses.len());
    for &j in points {
        let was: Vec<f32> = poses[..n].iter().map(|p| p[j][2]).collect();
        for (i, pose) in poses[..n].iter_mut().enumerate() {
            let mut near: Vec<f32> = (i.saturating_sub(4)..(i + 5).min(n))
                .filter(|&k| (times[k] - times[i]).abs() <= 110)
                .map(|k| was[k])
                .collect();
            let mid = near.len() / 2;
            pose[j][2] = *near.select_nth_unstable_by(mid, f32::total_cmp).1;
        }
    }
}

/// A limb or other fixed distance, as a share of standing height, and how
/// closely it is held to, in metres.
fn bones() -> Vec<(usize, usize, f64, f64)> {
    let mut out = vec![
        (SHOULDERS[0], SHOULDERS[1], 0.22, 0.02),
        (HIPS[0], HIPS[1], 0.105, 0.015),
    ];
    for s in 0..2 {
        let (o, sh, hip) = (1 - s, SHOULDERS[s], HIPS[s]);
        out.extend([
            (sh, ELBOWS[s], 0.162, 0.015),
            (ELBOWS[s], WRISTS[s], 0.15, 0.015),
            (hip, KNEES[s], 0.225, 0.015),
            (KNEES[s], ANKLES[s], 0.222, 0.015),
            (ANKLES[s], HEELS[s], 0.047, 0.01),
            (ANKLES[s], TOES[s], 0.11, 0.015),
            (HEELS[s], TOES[s], 0.14, 0.015),
            (WRISTS[s], MIDDLES[s], 0.052, 0.01),
            (WRISTS[s], INDEXES[s], 0.05, 0.01),
            (WRISTS[s], PINKIES[s], 0.046, 0.01),
            (INDEXES[s], PINKIES[s], 0.036, 0.01),
            (MIDDLES[s], INDEXES[s], 0.018, 0.008),
            (MIDDLES[s], PINKIES[s], 0.024, 0.008),
            // The trunk bends and twists a little.
            (sh, hip, 0.293, 0.04),
            (sh, HIPS[o], 0.33, 0.05),
            // The head is all of a piece, and sits above the shoulders.
            (NOSE, EARS[s], 0.075, 0.012),
            (NOSE, EYES[s], 0.028, 0.008),
            (EYES[s], EARS[s], 0.052, 0.01),
            (EARS[s], sh, 0.155, 0.04),
        ]);
    }
    out.push((EARS[0], EARS[1], 0.085, 0.01));
    out.push((EYES[0], EYES[1], 0.035, 0.008));
    out
}

/// How hard each point can change its movement, in metres a second a second,
/// and how far the model's depth for it is to be believed, in metres.
fn manners(j: usize) -> (f64, f64) {
    match j {
        _ if HIPS.contains(&j) => (7.0, 0.08),
        _ if SHOULDERS.contains(&j) => (9.0, 0.12),
        _ if KNEES.contains(&j) => (18.0, 0.16),
        _ if ANKLES.contains(&j) || HEELS.contains(&j) || TOES.contains(&j) => (25.0, 0.2),
        _ if ELBOWS.contains(&j) => (30.0, 0.18),
        _ if WRISTS.contains(&j) => (40.0, 0.2),
        _ if j >= MIDDLES[0] => (40.0, 0.3),
        _ => (10.0, 0.08),
    }
}

fn arm(j: usize) -> bool {
    ELBOWS.contains(&j) || WRISTS.contains(&j) || j >= MIDDLES[0]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn scaled(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn middle(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mid = values.len() / 2;
    *values.select_nth_unstable_by(mid, f64::total_cmp).1
}

/// The camera, ready to say where a point appears and how that changes with it.
pub(super) struct Eye {
    pub(super) rows: [V3; 3],
    pub(super) shift: V3,
    focal: f64,
    k1: f64,
    centre: [f64; 2],
}

impl Eye {
    pub(super) fn new(camera: &Camera) -> Eye {
        // The turn's columns are where it takes the court's axes.
        let turned = |v: V3| {
            let r = camera.rotation;
            let angle = dot(r, r).sqrt();
            if angle < 1e-12 {
                return v;
            }
            let axis = scaled(r, 1.0 / angle);
            let across = [
                axis[1] * v[2] - axis[2] * v[1],
                axis[2] * v[0] - axis[0] * v[2],
                axis[0] * v[1] - axis[1] * v[0],
            ];
            let (s, c) = angle.sin_cos();
            let k = dot(axis, v) * (1.0 - c);
            std::array::from_fn(|i| v[i] * c + across[i] * s + axis[i] * k)
        };
        let columns = [
            turned([1.0, 0.0, 0.0]),
            turned([0.0, 1.0, 0.0]),
            turned([0.0, 0.0, 1.0]),
        ];
        Eye {
            rows: std::array::from_fn(|i| std::array::from_fn(|j| columns[j][i])),
            shift: camera.translation,
            focal: camera.focal_px,
            k1: camera.k1,
            centre: [camera.width / 2.0, camera.height / 2.0],
        }
    }

    /// Where the camera is.
    pub(super) fn position(&self) -> V3 {
        std::array::from_fn(|c| -(0..3).map(|r| self.rows[r][c] * self.shift[r]).sum::<f64>())
    }

    /// Where `p` appears, and how the two pixel numbers change with it.
    pub(super) fn look(&self, p: V3) -> Option<([f64; 2], [V3; 2])> {
        let c: V3 = std::array::from_fn(|i| dot(self.rows[i], p) + self.shift[i]);
        if c[2] <= 0.1 {
            return None;
        }
        let (x, y) = (c[0] / c[2], c[1] / c[2]);
        let d = 1.0 + self.k1 * (x * x + y * y);
        let pixel = [
            self.focal * d * x + self.centre[0],
            self.focal * d * y + self.centre[1],
        ];
        let dx: V3 = std::array::from_fn(|i| (self.rows[0][i] - x * self.rows[2][i]) / c[2]);
        let dy: V3 = std::array::from_fn(|i| (self.rows[1][i] - y * self.rows[2][i]) / c[2]);
        let (uu, uv, vv) = (
            self.focal * (d + 2.0 * self.k1 * x * x),
            self.focal * 2.0 * self.k1 * x * y,
            self.focal * (d + 2.0 * self.k1 * y * y),
        );
        let change = [
            std::array::from_fn(|i| uu * dx[i] + uv * dy[i]),
            std::array::from_fn(|i| uv * dx[i] + vv * dy[i]),
        ];
        Some((pixel, change))
    }
}

/// Lifts shaped as jumps are: up from take-off and down to landing under
/// gravity. Small hops the camera can't tell from noise are left on the floor.
fn arcs(times: &[i64], lift: &[f64]) -> Vec<f64> {
    let n = times.len();
    let mut out = vec![0.0; n];
    let mut i = 0;
    while i < n {
        if lift[i] <= 0.04 {
            i += 1;
            continue;
        }
        let mut end = i;
        while end + 1 < n && lift[end + 1] > 0.04 && times[end + 1] - times[end] <= 100 {
            end += 1;
        }
        let peak = lift[i..=end].iter().copied().fold(0.0, f64::max);
        // Take-off and landing: the readings either side, on the floor.
        let from = times[i.saturating_sub(1)].max(times[i] - 60);
        let to = times[(end + 1).min(n - 1)].min(times[end] + 60);
        let span = (to - from) as f64 / 1000.0;
        if peak >= 0.12 && (0.15..=1.2).contains(&span) {
            // How high gravity allows a jump that long to go.
            let fall = GRAVITY * span * span / 8.0;
            let high = peak.clamp(0.5 * fall, 1.5 * fall).min(1.2);
            for k in i..=end {
                let f = ((times[k] - from) as f64 / 1000.0 / span).clamp(0.0, 1.0);
                out[k] = 4.0 * high * f * (1.0 - f);
            }
        }
        i = end + 1;
    }
    out
}

/// Whether each foot is down at each reading: it hardly moves in the picture.
/// `metres` is how many metres a pixel is where they are.
fn planted(samples: &[Sample], lift: &[f64], side: usize, metres: f64) -> Vec<bool> {
    let n = samples.len();
    let parts = [ANKLES[side], HEELS[side], TOES[side]];
    let foot: Vec<[f64; 2]> = samples
        .iter()
        .map(|s| {
            let weight: f64 = parts.iter().map(|&j| s.score[j].max(0.01)).sum();
            std::array::from_fn(|c| {
                parts
                    .iter()
                    .map(|&j| s.seen[j][c] * s.score[j].max(0.01))
                    .sum::<f64>()
                    / weight
            })
        })
        .collect();
    // Where the foot was at any time, between readings.
    let at = |t: i64| -> [f64; 2] {
        let after = samples.partition_point(|s| s.t_ms <= t);
        let (a, b) = (after.saturating_sub(1), after.min(n - 1));
        let span = (samples[b].t_ms - samples[a].t_ms).max(1) as f64;
        let f = ((t - samples[a].t_ms) as f64 / span).clamp(0.0, 1.0);
        std::array::from_fn(|c| foot[a][c] + (foot[b][c] - foot[a][c]) * f)
    };
    let mut down: Vec<bool> = (0..n)
        .map(|i| {
            let s = &samples[i];
            let from = (s.t_ms - 100).max(samples[0].t_ms);
            let to = (s.t_ms + 100).min(samples[n - 1].t_ms);
            if to - from < 100 || lift[i] > 0.02 {
                return false;
            }
            let (a, b) = (at(from), at(to));
            let speed = (b[0] - a[0]).hypot(b[1] - a[1]) * metres / ((to - from) as f64 / 1000.0);
            let raised = s.guess[ANKLES[side]][2] - s.guess[ANKLES[1 - side]][2] > 0.25;
            speed < 0.35 && !raised && s.score[ANKLES[side]] > 0.35
        })
        .collect();
    // A moment isn't a footfall.
    let mut i = 0;
    while i < n {
        if !down[i] {
            i += 1;
            continue;
        }
        let mut end = i;
        while end + 1 < n && down[end + 1] && samples[end + 1].t_ms - samples[end].t_ms <= 100 {
            end += 1;
        }
        if samples[end].t_ms - samples[i].t_ms < 130 {
            down[i..=end].fill(false);
        }
        i = end + 1;
    }
    down
}

/// One point's own errors through time, as a banded matrix: what it takes to
/// solve for that point alone, which is nearly the whole problem.
pub(super) struct Band {
    /// The lower half of the matrix: `low[i][k]` is the element (i, i - k).
    pub(super) low: Vec<[f64; WIDE + 1]>,
}

/// A movement's errors reach two readings back, three numbers each.
const WIDE: usize = 8;

impl Band {
    pub(super) fn new(rows: usize) -> Band {
        Band {
            low: vec![[0.0; WIDE + 1]; rows],
        }
    }

    pub(super) fn factor(&mut self) {
        for i in 0..self.low.len() {
            for j in i.saturating_sub(WIDE)..=i {
                let mut s = self.low[i][i - j];
                for m in i.saturating_sub(WIDE)..j {
                    s -= self.low[i][i - m] * self.low[j][j - m];
                }
                self.low[i][i - j] = if i == j {
                    s.max(1e-12).sqrt()
                } else {
                    s / self.low[j][0]
                };
            }
        }
    }

    pub(super) fn solve(&self, b: &mut [f64]) {
        let n = b.len();
        for i in 0..n {
            let mut s = b[i];
            for m in i.saturating_sub(WIDE)..i {
                s -= self.low[i][i - m] * b[m];
            }
            b[i] = s / self.low[i][0];
        }
        for i in (0..n).rev() {
            let mut s = b[i];
            for m in i + 1..(i + WIDE + 1).min(n) {
                s -= self.low[m][m - i] * b[m];
            }
            b[i] = s / self.low[i][0];
        }
    }
}

/// The normal equations of the errors, damped by `damp`.
struct Normal<'a> {
    terms: &'a [Term],
    damping: Vec<V3>,
    bands: Vec<Band>,
}

impl<'a> Normal<'a> {
    fn new(terms: &'a [Term], points: usize, damp: f64) -> Normal<'a> {
        let frames = points / N;
        let mut bands: Vec<Band> = (0..N)
            .map(|_| Band {
                low: vec![[0.0; WIDE + 1]; frames * 3],
            })
            .collect();
        for t in terms {
            for a in 0..t.n {
                for b in 0..t.n {
                    let (j, k) = (t.at[a] % N, t.at[b] % N);
                    if j != k {
                        continue;
                    }
                    let (row, column) = (t.at[a] / N * 3, t.at[b] / N * 3);
                    for c in 0..3 {
                        for d in 0..3 {
                            if let Some(off) = (row + c).checked_sub(column + d)
                                && off <= WIDE
                            {
                                bands[j].low[row + c][off] += t.change[a][c] * t.change[b][d];
                            }
                        }
                    }
                }
            }
        }
        let damping: Vec<V3> = (0..points)
            .map(|p| {
                let band = &bands[p % N];
                std::array::from_fn(|c| damp * band.low[p / N * 3 + c][0] + 1e-6)
            })
            .collect();
        for (p, extra) in damping.iter().enumerate() {
            for (c, extra) in extra.iter().enumerate() {
                bands[p % N].low[p / N * 3 + c][0] += extra;
            }
        }
        for band in &mut bands {
            band.factor();
        }
        Normal {
            terms,
            damping,
            bands,
        }
    }

    /// The equations' matrix times `v`.
    fn times(&self, v: &[V3]) -> Vec<V3> {
        let mut out: Vec<V3> = v
            .iter()
            .zip(&self.damping)
            .map(|(v, d)| std::array::from_fn(|c| v[c] * d[c]))
            .collect();
        for t in self.terms {
            let along: f64 = (0..t.n).map(|k| dot(t.change[k], v[t.at[k]])).sum();
            for k in 0..t.n {
                for c in 0..3 {
                    out[t.at[k]][c] += t.change[k][c] * along;
                }
            }
        }
        out
    }

    /// `v` solved against each point's own part of the matrix.
    fn roughly(&self, v: &[V3]) -> Vec<V3> {
        let mut out = v.to_vec();
        let mut track = vec![0.0; v.len() / N * 3];
        for (j, band) in self.bands.iter().enumerate() {
            for (i, value) in track.iter_mut().enumerate() {
                *value = v[i / 3 * N + j][i % 3];
            }
            band.solve(&mut track);
            for (i, value) in track.iter().enumerate() {
                out[i / 3 * N + j][i % 3] = *value;
            }
        }
        out
    }

    /// Solves the equations for `b` by conjugate gradients.
    fn solve(&self, b: &[V3]) -> Vec<V3> {
        let inner = |a: &[V3], b: &[V3]| a.iter().zip(b).map(|(a, b)| dot(*a, *b)).sum::<f64>();
        let mut x = vec![[0.0; 3]; b.len()];
        let mut left = b.to_vec();
        let mut z = self.roughly(&left);
        let mut way = z.clone();
        let mut rz = inner(&left, &z);
        let first = rz;
        for _ in 0..30 {
            if rz <= first * 1e-4 {
                break;
            }
            let through = self.times(&way);
            let step = rz / inner(&way, &through).max(1e-30);
            for i in 0..x.len() {
                for c in 0..3 {
                    x[i][c] += step * way[i][c];
                    left[i][c] -= step * through[i][c];
                }
            }
            z = self.roughly(&left);
            let next = inner(&left, &z);
            let keep = next / rz;
            rz = next;
            for i in 0..way.len() {
                for c in 0..3 {
                    way[i][c] = z[i][c] + keep * way[i][c];
                }
            }
        }
        x
    }
}

/// Moves the points to where their errors are least, by Levenberg-Marquardt.
fn settle(player: &Player, x: &mut Vec<V3>) {
    let mut damp = 1e-3;
    let mut now = player.terms(x);
    for _ in 0..25 {
        let mut downhill = vec![[0.0; 3]; x.len()];
        for t in &now.list {
            for k in 0..t.n {
                for c in 0..3 {
                    downhill[t.at[k]][c] -= t.change[k][c] * t.r;
                }
            }
        }
        let step = Normal::new(&now.list, x.len(), damp).solve(&downhill);
        let tried: Vec<V3> = x
            .iter()
            .zip(&step)
            .map(|(x, s)| std::array::from_fn(|c| x[c] + s[c]))
            .collect();
        let then = player.terms(&tried);
        if then.cost < now.cost {
            let gained = (now.cost - then.cost) / now.cost.max(1e-12);
            *x = tried;
            now = then;
            damp = (damp * 0.3).max(1e-6);
            if gained < 1e-3 {
                break;
            }
        } else {
            damp *= 10.0;
            if damp > 1e4 {
                break;
            }
        }
    }
}

/// Steadies how each hand is turned on its wrist. A hand is a few pixels
/// across in the picture, so which way it points wobbles far more than the
/// wrist does, and nothing quick is lost by holding it steadier.
fn steady_hands(samples: &[Sample], x: &mut [V3]) {
    for side in 0..2 {
        for part in [MIDDLES, INDEXES, PINKIES] {
            let (j, wrist) = (part[side], WRISTS[side]);
            let off: Vec<V3> = x
                .as_chunks::<N>()
                .0
                .iter()
                .map(|p| sub(p[j], p[wrist]))
                .collect();
            for (i, s) in samples.iter().enumerate() {
                let (mut sum, mut all) = ([0.0; 3], 0.0);
                for k in i.saturating_sub(6)..(i + 7).min(off.len()) {
                    let apart = (samples[k].t_ms - s.t_ms) as f64 / 80.0;
                    let weight = (-0.5 * apart * apart).exp();
                    sum = std::array::from_fn(|c| sum[c] + weight * off[k][c]);
                    all += weight;
                }
                x[i * N + j] = std::array::from_fn(|c| x[i * N + wrist][c] + sum[c] / all);
            }
        }
    }
}

/// Cleans up one player's readings. `height` is how tall they stand in metres
/// and `tall` in the picture in pixels; `touches` is when the ball was struck.
pub(super) fn fit(
    camera: &Camera,
    height: f64,
    tall: f64,
    samples: &[Sample],
    touches: &[i64],
) -> Vec<Fitted> {
    let mut out = Vec::with_capacity(samples.len());
    let mut from = 0;
    while from < samples.len() {
        let mut to = from + 1;
        while to < samples.len() && samples[to].t_ms - samples[to - 1].t_ms <= BREAK_MS {
            to += 1;
        }
        let player = Player::new(camera, height, tall, &samples[from..to], touches);
        let mut x: Vec<V3> = samples[from..to].iter().flat_map(|s| s.guess).collect();
        settle(&player, &mut x);
        steady_hands(&samples[from..to], &mut x);
        let times: Vec<i64> = samples[from..to].iter().map(|s| s.t_ms).collect();
        let faces: Vec<[f64; 2]> = samples[from..to].iter().map(|s| s.face).collect();
        super::limits::enforce(&times, &faces, &mut x);
        for (i, p) in x.as_chunks::<N>().0.iter().enumerate() {
            let hips: V3 = std::array::from_fn(|c| (p[HIPS[0]][c] + p[HIPS[1]][c]) / 2.0);
            let feet = [(ANKLES, ANKLE_UP), (HEELS, HEEL_UP), (TOES, TOE_UP)]
                .iter()
                .flat_map(|(pair, up)| pair.map(|j| p[j][2] - up))
                .fold(f64::INFINITY, f64::min);
            // Feet leave the floor in a jump, or with the body flat in a dive.
            let spine: V3 =
                std::array::from_fn(|c| (p[SHOULDERS[0]][c] + p[SHOULDERS[1]][c]) / 2.0 - hips[c]);
            let flat = spine[2] < 0.5 * dot(spine, spine).sqrt();
            let lift = if player.lift[i] > 0.0 {
                player.lift[i]
            } else if flat {
                feet.clamp(0.0, 1.0)
            } else {
                0.0
            };
            out.push(Fitted {
                at: [hips[0], hips[1]],
                lift,
                joints: std::array::from_fn(|j| sub(p[j], hips)),
            });
        }
        from = to;
    }
    out
}

/// Everything known about one stretch of one player's rally.
struct Player<'a> {
    eye: Eye,
    height: f64,
    /// How closely a picture point is held to, in pixels.
    sharp: f64,
    samples: &'a [Sample],
    touches: &'a [i64],
    lift: Vec<f64>,
    down: [Vec<bool>; 2],
    /// Where each planted toe is, on the floor, over its stretch.
    anchor: [Vec<Option<[f64; 2]>>; 2],
    bones: Vec<(usize, usize, f64, f64)>,
}

/// The most points one error hangs on.
const ON: usize = 4;

/// One squared error and the points it hangs on.
#[derive(Clone, Copy)]
struct Term {
    r: f64,
    n: usize,
    at: [usize; ON],
    change: [V3; ON],
}

#[derive(Clone, Copy)]
enum Loss {
    Square,
    /// Square near nothing, growing straight beyond this many.
    Huber(f64),
    /// Levels off beyond about this many, so a wild reading is ignored.
    Cauchy(f64),
}

impl Loss {
    /// The cost of an error of this size, and the weight to give it now.
    fn of(self, size: f64) -> (f64, f64) {
        match self {
            Loss::Square => (size * size, 1.0),
            Loss::Huber(d) if size <= d => (size * size, 1.0),
            Loss::Huber(d) => (2.0 * d * size - d * d, d / size),
            Loss::Cauchy(c) => {
                let k = 1.0 + (size / c).powi(2);
                (c * c * k.ln(), 1.0 / k)
            }
        }
    }
}

#[derive(Default)]
struct Terms {
    list: Vec<Term>,
    cost: f64,
}

impl Terms {
    /// Adds the errors of one thing, which its loss weighs together.
    fn add<const K: usize>(&mut self, loss: Loss, errors: [(f64, &[(usize, V3)]); K]) {
        let size = errors.iter().map(|e| e.0 * e.0).sum::<f64>().sqrt();
        let (cost, weight) = loss.of(size);
        self.cost += cost;
        let root = weight.sqrt();
        for (r, on) in errors {
            let mut term = Term {
                r: r * root,
                n: on.len(),
                at: [0; ON],
                change: [[0.0; 3]; ON],
            };
            for (k, &(at, change)) in on.iter().enumerate() {
                term.at[k] = at;
                term.change[k] = scaled(change, root);
            }
            self.list.push(term);
        }
    }
}

impl Player<'_> {
    fn new<'a>(
        camera: &Camera,
        height: f64,
        tall: f64,
        samples: &'a [Sample],
        touches: &'a [i64],
    ) -> Player<'a> {
        let times: Vec<i64> = samples.iter().map(|s| s.t_ms).collect();
        let lift = arcs(&times, &samples.iter().map(|s| s.lift).collect::<Vec<_>>());
        let metres = height / tall.max(1.0);
        let down: [Vec<bool>; 2] =
            std::array::from_fn(|side| planted(samples, &lift, side, metres));
        let anchor = std::array::from_fn(|side| {
            let mut out = vec![None; samples.len()];
            let mut i = 0;
            while i < samples.len() {
                if !down[side][i] {
                    i += 1;
                    continue;
                }
                let mut end = i;
                while end + 1 < samples.len() && down[side][end + 1] {
                    end += 1;
                }
                // The toe's place where it is clear, else the whole foot's.
                let clear: Vec<[f64; 2]> = samples[i..=end]
                    .iter()
                    .filter(|s| s.score[TOES[side]] > 0.45)
                    .filter_map(|s| camera.point_at_height(s.seen[TOES[side]], TOE_UP))
                    .map(|p| [p[0], p[1]])
                    .collect();
                if !clear.is_empty() {
                    let spot =
                        std::array::from_fn(|c| middle(clear.iter().map(|p| p[c]).collect()));
                    out[i..=end].fill(Some(spot));
                }
                i = end + 1;
            }
            out
        });
        Player {
            eye: Eye::new(camera),
            height,
            sharp: (0.012 * tall).max(1.5),
            samples,
            touches,
            lift,
            down,
            anchor,
            bones: bones(),
        }
    }

    /// Every error of the points as they are in `x`.
    fn terms(&self, x: &[V3]) -> Terms {
        let mut out = Terms::default();
        out.list.reserve(x.len() * 8);
        let frames = self.samples.len();
        for (i, s) in self.samples.iter().enumerate() {
            let v = |j: usize| i * N + j;
            let p = &x[i * N..(i + 1) * N];
            let [l, r] = HIPS;
            let hips: V3 = std::array::from_fn(|c| (p[l][c] + p[r][c]) / 2.0);
            for j in 0..N {
                let sure = if s.score[j] > 0.3 {
                    s.score[j].min(1.0)
                } else {
                    0.04
                };
                // Where it appears.
                if let Some((pixel, change)) = self.eye.look(p[j]) {
                    let k = sure.sqrt() / self.sharp;
                    out.add(
                        Loss::Huber(1.5),
                        [
                            (
                                (pixel[0] - s.seen[j][0]) * k,
                                &[(v(j), scaled(change[0], k))],
                            ),
                            (
                                (pixel[1] - s.seen[j][1]) * k,
                                &[(v(j), scaled(change[1], k))],
                            ),
                        ],
                    );
                }
                // How much further off than the hips it is.
                let k = sure.sqrt() / manners(j).1;
                let along = scaled(s.along, k);
                let error = (dot(sub(p[j], hips), s.along) - s.depth[j]) * k;
                if HIPS.contains(&j) {
                    let o = if j == l { r } else { l };
                    let on = [(v(j), scaled(along, 0.5)), (v(o), scaled(along, -0.5))];
                    out.add(Loss::Cauchy(1.5), [(error, &on)]);
                } else {
                    let on = [
                        (v(j), along),
                        (v(l), scaled(along, -0.5)),
                        (v(r), scaled(along, -0.5)),
                    ];
                    out.add(Loss::Cauchy(1.5), [(error, &on)]);
                }
            }
            for &(a, b, share, firm) in &self.bones {
                let way = sub(p[a], p[b]);
                let long = dot(way, way).sqrt().max(1e-6);
                let k = 1.0 / firm;
                let unit = scaled(way, k / long);
                out.add(
                    Loss::Square,
                    [(
                        (long - share * self.height) * k,
                        &[(v(a), unit), (v(b), scaled(unit, -1.0))],
                    )],
                );
            }
            // Nothing goes through the floor.
            for (j, at) in p.iter().enumerate() {
                let least = match j {
                    _ if ANKLES.contains(&j) => 0.07,
                    _ if HEELS.contains(&j) => 0.02,
                    _ if TOES.contains(&j) => 0.01,
                    _ if KNEES.contains(&j) => 0.05,
                    _ => 0.02,
                };
                if at[2] < least {
                    let k = 1.0 / 0.01;
                    out.add(
                        Loss::Square,
                        [((at[2] - least) * k, &[(v(j), [0.0, 0.0, k])])],
                    );
                }
            }
            // A body stands upright, leaning a little the way it faces. The
            // camera looks down, so it hardly shows a lean towards or away
            // from it, and the model's guess at one would otherwise rule.
            let away = [s.along[0], s.along[1]];
            let long = away[0].hypot(away[1]).max(1e-6);
            let away = [away[0] / long, away[1] / long];
            let lean = 0.06 * self.height * (s.face[0] * away[0] + s.face[1] * away[1]);
            let shoulders: V3 =
                std::array::from_fn(|c| (p[SHOULDERS[0]][c] + p[SHOULDERS[1]][c]) / 2.0);
            let k = 1.0 / 0.07;
            let part = [away[0] * 0.5 * k, away[1] * 0.5 * k, 0.0];
            let tipped = (shoulders[0] - p[l][0] / 2.0 - p[r][0] / 2.0) * away[0]
                + (shoulders[1] - p[l][1] / 2.0 - p[r][1] / 2.0) * away[1];
            out.add(
                Loss::Cauchy(2.0),
                [(
                    (tipped - lean) * k,
                    &[
                        (v(SHOULDERS[0]), part),
                        (v(SHOULDERS[1]), part),
                        (v(l), scaled(part, -1.0)),
                        (v(r), scaled(part, -1.0)),
                    ][..],
                )],
            );
            // Where their feet put them.
            let air = self.lift[i] > 0.0;
            let k = 1.0 / if air { 0.4 } else { 0.25 };
            let changes: [[(usize, V3); 2]; 2] = std::array::from_fn(|c| {
                let mut change = [0.0; 3];
                change[c] = 0.5 * k;
                [(v(l), change), (v(r), change)]
            });
            out.add(
                Loss::Cauchy(2.0),
                std::array::from_fn::<_, 2, _>(|c| ((hips[c] - s.stood[c]) * k, &changes[c][..])),
            );
            // In the air the lower foot is as high as the jump.
            if air {
                let low = if s.guess[ANKLES[0]][2] <= s.guess[ANKLES[1]][2] {
                    ANKLES[0]
                } else {
                    ANKLES[1]
                };
                let k = 1.0 / 0.05;
                out.add(
                    Loss::Square,
                    [(
                        (p[low][2] - ANKLE_UP - self.lift[i]) * k,
                        &[(v(low), [0.0, 0.0, k])],
                    )],
                );
            }
            // A planted toe stays on its spot.
            for side in 0..2 {
                if let Some(spot) = self.anchor[side][i] {
                    let j = TOES[side];
                    let aims = [(spot[0], 0.04), (spot[1], 0.04), (TOE_UP, 0.02)];
                    for (c, (aim, give)) in aims.into_iter().enumerate() {
                        let mut change = [0.0; 3];
                        change[c] = 1.0 / give;
                        out.add(
                            Loss::Huber(3.0),
                            [((p[j][c] - aim) / give, &[(v(j), change)])],
                        );
                    }
                }
            }
            if i + 1 == frames {
                continue;
            }
            let next = &self.samples[i + 1];
            let dt = (next.t_ms - s.t_ms).max(1) as f64 / 1000.0;
            // A planted foot doesn't move.
            for side in 0..2 {
                if self.down[side][i] && self.down[side][i + 1] {
                    for j in [ANKLES[side], HEELS[side], TOES[side]] {
                        let k = (dt / 0.033).sqrt() / (0.06 * dt);
                        for c in 0..3 {
                            let mut change = [0.0; 3];
                            change[c] = k;
                            out.add(
                                Loss::Huber(3.0),
                                [(
                                    (x[v(j) + N][c] - x[v(j)][c]) * k,
                                    &[(v(j) + N, change), (v(j), scaled(change, -1.0))],
                                )],
                            );
                        }
                    }
                }
            }
            // No movement changes faster than a body's can.
            if i == 0 {
                continue;
            }
            let dt0 = (s.t_ms - self.samples[i - 1].t_ms).max(1) as f64 / 1000.0;
            let mean = (dt0 + dt) / 2.0;
            let struck = self.touches.iter().any(|&t| (t - s.t_ms).abs() <= TOUCH_MS);
            for j in 0..N {
                let quick = if struck && arm(j) { 3.0 } else { 1.0 };
                let k = (mean / 0.033).sqrt() / (manners(j).0 * quick);
                let weights = [
                    k / (dt0 * mean),
                    -k * (1.0 / dt0 + 1.0 / dt) / mean,
                    k / (dt * mean),
                ];
                let at = [v(j) - N, v(j), v(j) + N];
                let errors: [f64; 3] =
                    std::array::from_fn(|c| (0..3).map(|n| weights[n] * x[at[n]][c]).sum());
                let changes: [[(usize, V3); 3]; 3] = std::array::from_fn(|c| {
                    std::array::from_fn(|n| {
                        let mut change = [0.0; 3];
                        change[c] = weights[n];
                        (at[n], change)
                    })
                });
                out.add(
                    Loss::Huber(2.5),
                    std::array::from_fn::<_, 3, _>(|c| (errors[c], &changes[c][..])),
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at the side of the court, level with the net.
    fn side_on() -> Camera {
        Camera {
            rotation: [1.625_933_872, 1.549_944_649, -1.024_538_394],
            translation: [-8.494_178_027, -2.190_988_841, 15.346_367_310],
            focal_px: 757.126,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    }

    /// Someone 1.85 m tall standing square, facing the far end line, with the
    /// middle of their feet at `at`. Points in `KEPT` order.
    fn standing(at: [f64; 2]) -> [V3; N] {
        // Each pair: how far out to the side, how far ahead, and how high.
        let pairs = [
            (EYES, 0.0325, 0.08, 1.73),
            (EARS, 0.0785, 0.0, 1.70),
            (SHOULDERS, 0.2035, 0.02, 1.448),
            (ELBOWS, 0.23, 0.02, 1.15),
            (WRISTS, 0.235, 0.05, 0.874),
            (HIPS, 0.097, 0.0, 0.916),
            (KNEES, 0.097, 0.0, 0.50),
            (ANKLES, 0.097, 0.0, 0.09),
            (TOES, 0.097, 0.19, 0.02),
            (HEELS, 0.097, -0.062, 0.03),
            (MIDDLES, 0.235, 0.05, 0.778),
            (INDEXES, 0.235, 0.08, 0.787),
            (PINKIES, 0.235, 0.015, 0.795),
        ];
        let mut out = [[0.0; 3]; N];
        out[NOSE] = [at[0], at[1] + 0.11, 1.70];
        for (pair, side, ahead, up) in pairs {
            // Facing +y, their left is towards -x.
            out[pair[0]] = [at[0] - side, at[1] + ahead, up];
            out[pair[1]] = [at[0] + side, at[1] + ahead, up];
        }
        out
    }

    fn between(a: V3, b: V3) -> V3 {
        std::array::from_fn(|c| (a[c] + b[c]) / 2.0)
    }

    fn long(a: V3) -> f64 {
        dot(a, a).sqrt()
    }

    /// Repeatable noise between -1 and 1.
    struct Noise(u64);

    impl Noise {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % 2001) as f64 / 1000.0 - 1.0
        }
    }

    /// A picture reading of the points, as the model numbers them.
    fn pose_of(camera: &Camera, points: &[V3; N], along: V3) -> Pose3d {
        let model = [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 20, 19, 22, 100, 121, 96,
            117, 108, 129,
        ];
        let hips = between(points[HIPS[0]], points[HIPS[1]]);
        let mut pose: Pose3d = [[0.0; 4]; 133];
        for (&j, &p) in model.iter().zip(points) {
            let at = camera.project(p).expect("in front of the camera");
            pose[j] = [
                (at[0] / camera.width) as f32,
                (at[1] / camera.height) as f32,
                dot(sub(p, hips), along) as f32,
                0.9,
            ];
        }
        pose
    }

    #[test]
    fn a_flickering_reading_of_someone_standing_is_held_still() {
        let camera = side_on();
        let truth = standing([4.5, 5.0]);
        let hips = between(truth[HIPS[0]], truth[HIPS[1]]);
        let from_eye = sub(hips, camera.position());
        let along = scaled(from_eye, 1.0 / long(from_eye));
        let pictured = truth.map(|p| camera.project(p).unwrap());
        let tall = pictured.iter().map(|p| p[1]).fold(f64::MIN, f64::max)
            - pictured.iter().map(|p| p[1]).fold(f64::MAX, f64::min);

        // Good in the picture, but far off in depth, and now and then a knee or
        // a wrist thrown half a metre back.
        let mut noise = Noise(0x2545_f491_4f6c_dd1d);
        let mut wrong = 0.0;
        let samples: Vec<Sample> = (0..60)
            .map(|i| {
                let off: [f64; N] = std::array::from_fn(|j| {
                    let thrown = i % 7 == 3 && (j == WRISTS[0] || j == KNEES[1]);
                    0.12 * noise.next() + if thrown { 0.5 } else { 0.0 }
                });
                wrong += off.iter().map(|o| o.abs()).sum::<f64>() / (60 * N) as f64;
                Sample {
                    t_ms: i * 33,
                    seen: std::array::from_fn(|j| {
                        [pictured[j][0] + noise.next(), pictured[j][1] + noise.next()]
                    }),
                    score: [0.9; N],
                    depth: std::array::from_fn(|j| dot(sub(truth[j], hips), along) + off[j]),
                    along,
                    stood: [4.5 + 0.05 * noise.next(), 5.0 + 0.05 * noise.next()],
                    face: [0.0, 1.0],
                    lift: 0.0,
                    guess: std::array::from_fn(|j| {
                        std::array::from_fn(|c| truth[j][c] + off[j] * along[c])
                    }),
                }
            })
            .collect();

        let fitted = fit(&camera, 1.85, tall, &samples, &[]);
        assert_eq!(fitted.len(), samples.len());

        let right = |j: usize| sub(truth[j], hips);
        let error: f64 = fitted
            .iter()
            .flat_map(|f| (0..N).map(move |j| long(sub(f.joints[j], right(j)))))
            .sum::<f64>()
            / (fitted.len() * N) as f64;
        assert!(error < 0.05 && error < 0.6 * wrong, "{error} from {wrong}");

        for f in &fitted {
            assert!((f.at[0] - 4.5).hypot(f.at[1] - 5.0) < 0.1);
            assert_eq!(f.lift, 0.0);
            // Limbs keep their length.
            for (a, b, _, _) in bones() {
                let is = long(sub(f.joints[a], f.joints[b]));
                let was = long(sub(truth[a], truth[b]));
                assert!((is - was).abs() < 0.03, "{a}-{b}: {is} for {was}");
            }
        }
        // Nothing flickers, and the feet stay where they are.
        for (a, b) in fitted.iter().zip(&fitted[1..]) {
            for j in 0..N {
                let moved = long(sub(b.joints[j], a.joints[j]));
                assert!(moved < 0.03, "point {j} jumped {moved}");
            }
            for j in TOES {
                let spot = |f: &Fitted| [f.at[0] + f.joints[j][0], f.at[1] + f.joints[j][1]];
                let (a, b) = (spot(a), spot(b));
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.015);
            }
        }
    }

    #[test]
    fn legs_taken_for_each_other_for_a_moment_are_put_back() {
        let camera = side_on();
        let along = [-1.0, 0.0, 0.0];
        let pose = pose_of(&camera, &standing([4.5, 5.0]), along);
        let mut swapped = pose;
        for (a, b) in [(13, 14), (15, 16), (17, 20), (19, 22)] {
            swapped.swap(a, b);
        }
        let mut poses: Vec<Pose3d> = (0..10)
            .map(|i| if i == 4 || i == 5 { swapped } else { pose })
            .collect();
        let times: Vec<i64> = (0..10).map(|i| i * 33).collect();
        let mut each: Vec<&mut Pose3d> = poses.iter_mut().collect();
        unswap(&times, &mut each, [1920.0, 1080.0], 300.0);
        assert!(poses.iter().all(|p| *p == pose));
    }

    #[test]
    fn near_and_far_sides_go_by_the_way_the_feet_point() {
        let camera = side_on();
        let truth = standing([4.5, 5.0]);
        let hips = between(truth[HIPS[0]], truth[HIPS[1]]);
        let from_eye = sub(hips, camera.position());
        let along = scaled(from_eye, 1.0 / long(from_eye));
        let right = pose_of(&camera, &truth, along);
        // The model has the chest turned the other way.
        let mut pose = right;
        for (a, b) in [(5, 6), (11, 12), (13, 14), (15, 16)] {
            let (l, r) = (pose[a][2], pose[b][2]);
            pose[a][2] = r;
            pose[b][2] = l;
        }
        let mut poses = vec![pose; 8];
        let times: Vec<i64> = (0..8).map(|i| i * 33).collect();
        let mut each: Vec<&mut Pose3d> = poses.iter_mut().collect();
        let faces = settle_sides(&camera, &times, &mut each);
        for (pose, face) in poses.iter().zip(faces) {
            assert!(face[1] > 0.95, "{face:?}");
            for (a, b) in [(5, 6), (11, 12), (13, 14), (15, 16)] {
                // Their left is the far side from here.
                assert!(pose[a][2] > pose[b][2], "{a}-{b}");
            }
        }
    }

    #[test]
    fn a_depth_that_flickers_once_is_dropped() {
        let mut poses: Vec<Pose3d> = vec![[[0.0; 4]; 133]; 9];
        poses[4][9][2] = 0.5;
        let times: Vec<i64> = (0..9).map(|i| i * 33).collect();
        let mut each: Vec<&mut Pose3d> = poses.iter_mut().collect();
        settle_depth(&times, &mut each, &[9]);
        assert!(poses.iter().all(|p| p[9][2] == 0.0));
    }

    #[test]
    fn a_jump_rises_and_falls_and_a_bob_stays_down() {
        let times: Vec<i64> = (0..40).map(|i| i * 33).collect();
        // Up from the ninth reading for eighteen, read unevenly.
        let lift: Vec<f64> = (0..40)
            .map(|i| {
                let f = (i as f64 - 8.0) / 19.0;
                let shaky = if i % 2 == 0 { 0.06 } else { -0.06 };
                match i {
                    9..=26 => (4.0 * 0.45 * f * (1.0 - f) + shaky).max(0.05),
                    32..=36 => 0.08,
                    _ => 0.0,
                }
            })
            .collect();
        let arc = arcs(&times, &lift);
        let top = arc.iter().copied().fold(0.0, f64::max);
        assert!((0.3..0.7).contains(&top), "{top}");
        let peak = arc.iter().position(|&h| h == top).unwrap();
        assert!(arc[9..=peak].windows(2).all(|w| w[0] <= w[1]));
        assert!(arc[peak..27].windows(2).all(|w| w[0] >= w[1]));
        assert!(arc[..9].iter().chain(&arc[27..]).all(|&h| h == 0.0));
    }
}
