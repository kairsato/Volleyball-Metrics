//! Arms put where the picture shows them. The movement model gives an arm's
//! turns from what the whole body seems to be doing, which leaves the elbows and
//! wrists a few centimetres off where they are plainly seen. Here both arms are
//! worked out together, through a whole stretch at once: elbows and wrists where
//! two separate readings of the picture have them, bones as long as they are,
//! hands together where they are seen together, and for how far off each joint
//! is, which one camera hardly shows, the model's own movement.

use std::collections::BTreeMap;

use nalgebra::Vector3;

use super::super::smooth::Eye;

type Vec3 = Vector3<f64>;

/// Shoulder, elbow and wrist.
pub(super) type Arm = [Vec3; 3];
/// The shoulders, elbows and wrists as first read, left and right of each, in
/// the camera's pixels, and how surely: by who and when.
pub(super) type FirstRead = BTreeMap<(u16, i64), [[f64; 3]; 6]>;

/// How far off a joint is commonly read in the picture, in metres where the
/// player is: a shoulder is under a shirt, and is a matter of opinion.
const READ: [f64; 3] = [0.03, 0.015, 0.015];
/// How far the shoulders may be from where the body has them.
const SHOULDER: f64 = 0.04;
/// How far each bone's end may be from where the movement has it: along the
/// line of sight, and across it.
const MOVED: [f64; 2] = [0.05, 0.10];
/// How quickly what is put right changes, in metres a second, and how quickly
/// that does, in metres a second squared: a swing is the movement's own.
const DRIFT: f64 = 0.5;
const JOLT: f64 = 12.0;
/// How exactly bones keep their length.
const BONE: f64 = 0.003;
/// How exactly clasped hands are together: along the line of sight, which the
/// picture doesn't show, and across it, which it does.
const TOGETHER: [f64; 2] = [0.012, 0.025];

/// One moment of both arms.
pub(super) struct Moment {
    pub t_ms: i64,
    /// As the movement has them, left and right.
    pub was: [Arm; 2],
    /// Where the joints were seen by each reading, in pixels, and how surely.
    pub seen: Vec<[[[f64; 3]; 3]; 2]>,
    /// How many metres a pixel is where they are.
    pub metres: f64,
    /// How far the hands are clasped, nought to one, and where the left wrist
    /// then is from the right.
    pub clasped: f64,
    pub apart: Vec3,
}

/// Numbers to a moment, and how far back an error reaches.
const EACH: usize = 18;
const WIDE: usize = 2 * EACH + EACH - 1;

/// Least squares over all moments, as the lower half of a banded matrix.
struct Sums {
    low: Vec<f64>,
    down: Vec<f64>,
}

impl Sums {
    fn new(n: usize) -> Sums {
        let mut low = vec![0.0; n * (WIDE + 1)];
        for row in low.chunks_exact_mut(WIDE + 1) {
            row[0] = 1e-3;
        }
        Sums {
            low,
            down: vec![0.0; n],
        }
    }

    /// An error now `e`, by how it changes with some of the numbers.
    fn add(&mut self, parts: &[(usize, f64)], e: f64) {
        for &(row, a) in parts {
            self.down[row] -= a * e;
            for &(column, b) in parts {
                if column <= row {
                    self.low[row * (WIDE + 1) + row - column] += a * b;
                }
            }
        }
    }

    /// An error in a vector that changes one for one with some points.
    fn vector(&mut self, points: &[(usize, f64)], way: Vec3, e: f64) {
        let mut parts = [(0, 0.0); 9];
        for (k, &(at, by)) in points.iter().enumerate() {
            for c in 0..3 {
                parts[k * 3 + c] = (at + c, way[c] * by);
            }
        }
        self.add(&parts[..points.len() * 3], e);
    }

    fn solve(mut self) -> Vec<f64> {
        let (n, w) = (self.down.len(), WIDE + 1);
        for i in 0..n {
            let from = i.saturating_sub(WIDE);
            for j in from..=i {
                let mut s = self.low[i * w + i - j];
                for m in from.max(j.saturating_sub(WIDE))..j {
                    s -= self.low[i * w + i - m] * self.low[j * w + j - m];
                }
                self.low[i * w + i - j] = if i == j {
                    s.max(1e-12).sqrt()
                } else {
                    s / self.low[j * w]
                };
            }
        }
        let mut b = self.down;
        for i in 0..n {
            for m in i.saturating_sub(WIDE)..i {
                b[i] -= self.low[i * w + i - m] * b[m];
            }
            b[i] /= self.low[i * w];
        }
        for i in (0..n).rev() {
            for m in i + 1..(i + w).min(n) {
                b[i] -= self.low[m * w + m - i] * b[m];
            }
            b[i] /= self.low[i * w];
        }
        b
    }
}

/// Where a moment's point is among the numbers.
fn at(i: usize, side: usize, joint: usize) -> usize {
    i * EACH + side * 9 + joint * 3
}

/// Both arms at every moment, as the picture and the movement together have them.
pub(super) fn fitted(eye: &Eye, moments: &[Moment]) -> Vec<[Arm; 2]> {
    let n = moments.len();
    let mut x: Vec<[Arm; 2]> = moments.iter().map(|m| m.was).collect();
    let from = Vec3::from(eye.position());
    for _ in 0..15 {
        let mut sums = Sums::new(n * EACH);
        for (i, m) in moments.iter().enumerate() {
            let sight = (m.was[0][0] - from).normalize();
            let level = Vec3::new(-sight.y, sight.x, 0.0).normalize();
            let ways = [sight, level, sight.cross(&level)];
            for side in 0..2 {
                let (now, was) = (x[i][side], m.was[side]);
                for j in 0..3 {
                    let Some((px, change)) = eye.look([now[j].x, now[j].y, now[j].z]) else {
                        continue;
                    };
                    for seen in &m.seen {
                        let [u, v, sure] = seen[side][j];
                        if sure < 0.3 {
                            continue;
                        }
                        // A reading well off is likely of something else, and
                        // counts for little.
                        let k = m.metres / READ[j] * sure.min(1.0) / (m.seen.len() as f64).sqrt();
                        let off = [px[0] - u, px[1] - v];
                        let far = (off[0].hypot(off[1]) * m.metres / READ[j] / 2.5).powi(2);
                        let k = k / (1.0 + far);
                        for c in 0..2 {
                            sums.vector(
                                &[(at(i, side, j), 1.0)],
                                Vec3::from(change[c]) * k,
                                off[c] * k,
                            );
                        }
                    }
                }
                for c in 0..3 {
                    let e = (now[0] - was[0])[c] / SHOULDER;
                    sums.add(&[(at(i, side, 0) + c, 1.0 / SHOULDER)], e);
                }
                for j in 0..2 {
                    let (bone, meant) = (now[j + 1] - now[j], was[j + 1] - was[j]);
                    let ends = [(at(i, side, j), -1.0), (at(i, side, j + 1), 1.0)];
                    let long = bone.norm().max(1e-6);
                    sums.vector(&ends, bone / long / BONE, (long - meant.norm()) / BONE);
                    for (c, way) in ways.iter().enumerate() {
                        let k = 1.0 / MOVED[c.min(1)];
                        sums.vector(&ends, way * k, (bone - meant).dot(way) * k);
                    }
                }
            }
            if m.clasped > 0.0 {
                let e = x[i][0][2] - x[i][1][2] - m.apart;
                let ends = [(at(i, 0, 2), 1.0), (at(i, 1, 2), -1.0)];
                for (c, way) in ways.iter().enumerate() {
                    let k = m.clasped / TOGETHER[c.min(1)];
                    sums.vector(&ends, way * k, e.dot(way) * k);
                }
            }
        }
        let gap = |i: usize| (moments[i + 1].t_ms - moments[i].t_ms).max(1) as f64 / 1000.0;
        let put = |x: &[[Arm; 2]], i: usize, s: usize, j: usize| x[i][s][j] - moments[i].was[s][j];
        for i in 0..n.saturating_sub(1) {
            let dt = gap(i);
            for (s, j) in (0..6).map(|k| (k / 3, k % 3)) {
                // Errors a picture apart are not each a new one: shared out by time.
                let k = 1.0 / dt / DRIFT * (dt * 30.0).sqrt();
                let e = put(&x, i + 1, s, j) - put(&x, i, s, j);
                for c in 0..3 {
                    sums.add(&[(at(i, s, j) + c, -k), (at(i + 1, s, j) + c, k)], e[c] * k);
                }
                if i == 0 {
                    continue;
                }
                let before = gap(i - 1);
                let mid = (before + dt) / 2.0;
                let k = 1.0 / JOLT * (mid * 30.0).sqrt();
                let (a, b) = (k / before / mid, k / dt / mid);
                let e = e * b - (put(&x, i, s, j) - put(&x, i - 1, s, j)) * a;
                for c in 0..3 {
                    sums.add(
                        &[
                            (at(i - 1, s, j) + c, a),
                            (at(i, s, j) + c, -(a + b)),
                            (at(i + 1, s, j) + c, b),
                        ],
                        e[c],
                    );
                }
            }
        }
        let step = sums.solve();
        let mut most: f64 = 0.0;
        for (i, arms) in x.iter_mut().enumerate() {
            for (s, j) in (0..6).map(|k| (k / 3, k % 3)) {
                for c in 0..3 {
                    let d = step[at(i, s, j) + c].clamp(-0.15, 0.15);
                    arms[s][j][c] += d;
                    most = most.max(d.abs());
                }
            }
        }
        if most < 5e-4 {
            break;
        }
    }
    x
}
