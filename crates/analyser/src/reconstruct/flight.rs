//! One stretch of the ball's flight, fitted to what the camera saw of it and to
//! the hands that played it, under gravity, drag and spin, never through the net.
//!
//! One camera sees where the ball is across the picture but not how far off it
//! is. The fit settles that from how gravity bends the path and from where the
//! ball was touched at either end; with nothing seen at all it is the flight
//! that joins the two touches.

use vball_events::flight::path;
use vball_geometry::Camera;

pub const G: f64 = 9.81;
pub const RADIUS: f64 = 0.105;
/// Drag per metre of a volleyball at ordinary speeds, and how far it may be off.
pub(crate) const DRAG: f64 = 0.022;
const DRAG_SPREAD: f64 = 0.006;
/// How hard spin may push the ball across, along and down, metres a second
/// squared.
const SPIN_SPREAD: [f64; 3] = [1.0, 1.0, 1.8];
/// How far a sighting may be from the ball's middle, in pictures 1920 wide.
const SIGHT_PX: f64 = 6.0;
/// The highest a ball goes in a hall, and the fastest one is hit, m/s.
const HIGHEST: f64 = 15.0;
const FASTEST: f64 = 33.0;
/// Where the net is along the court, and how deep it hangs.
const NET_Y: f64 = 9.0;
pub const NET_DEPTH: f64 = 1.0;
/// The most a ball may be off what was seen, three sightings in four, for one
/// flight to be what happened.
pub const WORST_PX: f64 = 14.0;

pub type V3 = [f64; 3];

/// Where the ball was seen: seconds into the flight, and fractions of the
/// picture.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

/// Where the ball was touched, and how sure that is, across the floor and up.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub at: V3,
    pub across: f64,
    pub up: f64,
}

/// What is known about a stretch of flight.
pub struct Known<'a> {
    pub camera: &'a Camera,
    pub sights: &'a [Sight],
    /// Seconds it lasts.
    pub lasts: f64,
    pub from: Contact,
    pub to: Option<Contact>,
    /// The net's top.
    pub net: f64,
    /// Seen to have gone over the net, whatever the touches say.
    pub over: bool,
    /// The side of the net it was touched from, where that is certain: -1
    /// below `y` 9, 1 above.
    pub side: Option<f64>,
    /// Where to start looking, if roughly known.
    pub guess: Option<[f64; 10]>,
}

/// A fitted flight: where it left from, how fast, its drag and spin.
#[derive(Clone, Debug)]
pub struct Flown {
    v: [f64; 10],
    /// What the camera saw, against this: the error three sightings in four are
    /// inside of, in pixels of a picture 1920 wide.
    pub off: f64,
    pub cost: f64,
}

impl Flown {
    pub fn at(&self, times: &[f64]) -> Vec<V3> {
        fly(&self.v, times)
    }

    /// The flight as it is `t` seconds in, as a starting guess for the rest.
    pub fn from(&self, t: f64) -> [f64; 10] {
        let p = fly(&self.v, &[t, t + 0.01]);
        let mut v = self.v;
        for i in 0..3 {
            v[i] = p[0][i];
            v[3 + i] = (p[1][i] - p[0][i]) / 0.01;
        }
        v
    }

    #[cfg(test)]
    pub fn velocity(&self) -> V3 {
        [self.v[3], self.v[4], self.v[5]]
    }
}

fn fly(v: &[f64; 10], times: &[f64]) -> Vec<V3> {
    path(
        [v[0], v[1], v[2]],
        [v[3], v[4], v[5]],
        v[6].clamp(0.0, 0.08),
        [v[7], v[8], v[9]],
        times,
    )
}

/// The first time the path crosses the net's plane, where it does.
fn crossing(points: &[V3]) -> Option<V3> {
    points
        .windows(2)
        .find(|p| (p[0][1] < NET_Y) != (p[1][1] < NET_Y))
        .map(|p| {
            let s = (NET_Y - p[0][1]) / (p[1][1] - p[0][1]);
            std::array::from_fn(|i| p[0][i] + s * (p[1][i] - p[0][i]))
        })
}

impl Known<'_> {
    /// Whether the two touches are on different sides of the net, so that the
    /// ball went over it.
    fn went_over(&self) -> bool {
        self.over
            || self
                .to
                .is_some_and(|to| (self.from.at[1] - NET_Y) * (to.at[1] - NET_Y) < 0.0)
    }

    /// Times at which the path is looked at: each sighting, then evenly over the
    /// flight, its ends among them.
    fn times(&self) -> (Vec<f64>, Vec<f64>) {
        let steps = ((self.lasts * 30.0).ceil() as usize).max(2);
        let even: Vec<f64> = (0..=steps)
            .map(|k| self.lasts * k as f64 / steps as f64)
            .collect();
        (self.sights.iter().map(|s| s.t.max(0.0)).collect(), even)
    }

    /// How far each thing known is from the path, in units of how far off it may
    /// be. Always the same number of them.
    fn residuals(&self, v: &[f64; 10], times: &(Vec<f64>, Vec<f64>)) -> Vec<f64> {
        let (w, h) = (self.camera.width, self.camera.height);
        let sigma = SIGHT_PX * w / 1920.0;
        let mut r = Vec::with_capacity(times.0.len() * 2 + times.1.len() + 16);
        let seen = fly(v, &times.0);
        for (s, p) in self.sights.iter().zip(&seen) {
            let q = self.camera.project(*p).unwrap_or([-9.0 * w, -9.0 * h]);
            let du = (q[0] - s.x * w) / sigma;
            let dv = (q[1] - s.y * h) / sigma;
            // A sighting far off is more likely wrong than the path.
            let far = du.hypot(dv);
            let trust = if far > 2.0 { (2.0 / far).sqrt() } else { 1.0 };
            r.push(du * trust);
            r.push(dv * trust);
        }
        let even = fly(v, &times.1);
        let (start, end) = (even[0], even[even.len() - 1]);
        // A contact far off is more likely wrong than the path, as with a
        // sighting: the wrong player named, say.
        let held = |off: f64| {
            if off.abs() > 3.0 {
                (3.0 / off.abs()).sqrt() * off
            } else {
                off
            }
        };
        r.push(held((start[0] - self.from.at[0]) / self.from.across));
        r.push(held((start[1] - self.from.at[1]) / self.from.across));
        r.push(held((start[2] - self.from.at[2]) / self.from.up));
        match self.to {
            Some(to) => {
                r.push(held((end[0] - to.at[0]) / to.across));
                r.push(held((end[1] - to.at[1]) / to.across));
                r.push(held((end[2] - to.at[2]) / to.up));
            }
            None => {
                // Somewhere on or near the court.
                r.push((end[0] - 4.5) / 8.0);
                r.push((end[1] - 9.0) / 14.0);
                r.push(0.0);
            }
        }
        r.push((v[6] - DRAG) / DRAG_SPREAD);
        for (i, spread) in SPIN_SPREAD.iter().enumerate() {
            r.push(v[7 + i] / spread);
        }
        // Over the net, not through it: a ball that went over, or one that
        // just caught the tape.
        let over = self.went_over();
        let net = crossing(&even)
            .filter(|c| (-0.3..=9.3).contains(&c[0]))
            .filter(|c| over || c[2] > self.net - 0.3)
            .map_or(0.0, |c| (self.net + RADIUS - 0.02 - c[2]).max(0.0) / 0.03);
        r.push(net);
        // Touched from the player's side of the net.
        r.push(self.side.map_or(0.0, |side| {
            (0.1 - (start[1] - NET_Y) * side).max(0.0) / 0.05
        }));
        // Never under the floor, nor higher or faster than a ball goes.
        r.extend(even.iter().map(|p| (RADIUS - p[2]).max(0.0) / 0.1));
        r.extend(even.iter().map(|p| (p[2] - HIGHEST).max(0.0) / 0.3));
        let speed = (v[3] * v[3] + v[4] * v[4] + v[5] * v[5]).sqrt();
        r.push((speed - FASTEST).max(0.0));
        r
    }

    fn refine(&self, mut v: [f64; 10], times: &(Vec<f64>, Vec<f64>)) -> ([f64; 10], f64) {
        let mut r = self.residuals(&v, times);
        let square = |r: &[f64]| r.iter().map(|a| a * a).sum::<f64>();
        let mut cost = square(&r);
        let mut damping = 1e-2;
        // Steps that barely helped, in a row: a few of them and it is done.
        let mut slow = 0;
        for _ in 0..100 {
            // Numerical derivatives, one unknown at a time.
            let columns: Vec<Vec<f64>> = (0..10)
                .map(|j| {
                    let step = if j == 6 { 1e-5 } else { 1e-6 };
                    let mut moved = v;
                    moved[j] += step;
                    let at = self.residuals(&moved, times);
                    at.iter().zip(&r).map(|(a, b)| (a - b) / step).collect()
                })
                .collect();
            let mut a = [[0.0; 10]; 10];
            let mut g = [0.0; 10];
            for i in 0..10 {
                g[i] = columns[i].iter().zip(&r).map(|(c, r)| c * r).sum();
                for j in 0..10 {
                    a[i][j] = columns[i].iter().zip(&columns[j]).map(|(x, y)| x * y).sum();
                }
            }
            let mut stepped = false;
            while damping < 1e9 {
                let mut damped = a;
                for (i, row) in damped.iter_mut().enumerate() {
                    row[i] += damping * (row[i] + 1e-6);
                }
                let tried = solve(damped, g).map(|step| std::array::from_fn(|i| v[i] - step[i]));
                if let Some(tried) = tried {
                    let rt = self.residuals(&tried, times);
                    let now = square(&rt);
                    if now < cost {
                        slow = if cost - now < 1e-4 * cost {
                            slow + 1
                        } else {
                            0
                        };
                        (v, r, cost) = (tried, rt, now);
                        damping = (damping * 0.3).max(1e-7);
                        stepped = true;
                        break;
                    }
                }
                damping *= 6.0;
            }
            if !stepped || slow >= 4 {
                break;
            }
        }
        (v, cost)
    }

    /// The flight that best explains what is known.
    pub fn fit(&self) -> Flown {
        let times = self.times();
        let t = self.lasts.max(0.1);
        let from = self.from.at;
        let toward = |to: V3| {
            let v = [
                (to[0] - from[0]) / t,
                (to[1] - from[1]) / t,
                (to[2] - from[2]) / t + 0.5 * G * t,
            ];
            [
                from[0], from[1], from[2], v[0], v[1], v[2], DRAG, 0.0, 0.0, 0.0,
            ]
        };
        // Where it went: to the next touch; else along the line of sight of the
        // last sighting at a few distances. Each both as it would fly without
        // the air in the way, and aimed again until it gets there through it.
        let ends: Vec<V3> = match self.to {
            Some(to) => vec![to.at],
            None => {
                let mut ends = vec![[from[0], if from[1] < NET_Y { 13.0 } else { 5.0 }, RADIUS]];
                ends.push([from[0], from[1], RADIUS]);
                if let Some(s) = self.sights.last() {
                    let (eye, ray) = self
                        .camera
                        .sight([s.x * self.camera.width, s.y * self.camera.height]);
                    for height in [RADIUS, 1.5] {
                        let k = (height - eye[2]) / ray[2];
                        if k > 0.0 && k < 60.0 {
                            ends.push(std::array::from_fn(|i| eye[i] + k * ray[i]));
                        }
                    }
                }
                ends
            }
        };
        let ends = if self.guess.is_some() { vec![] } else { ends };
        let guesses: Vec<[f64; 10]> = ends
            .into_iter()
            .flat_map(|to| {
                let plain = toward(to);
                let mut aimed = plain;
                for _ in 0..8 {
                    let got = fly(&aimed, &[t])[0];
                    for i in 0..3 {
                        aimed[3 + i] += (to[i] - got[i]) / t;
                    }
                }
                [plain, aimed]
            })
            .collect();
        let (v, cost) = guesses
            .into_iter()
            .chain(self.guess)
            .map(|g| self.refine(g, &times))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((toward(from), f64::INFINITY));

        let (w, h) = (self.camera.width, self.camera.height);
        let mut off: Vec<f64> = fly(&v, &times.0)
            .iter()
            .zip(self.sights)
            .map(|(p, s)| {
                let q = self.camera.project(*p).unwrap_or([-9.0 * w, -9.0 * h]);
                (q[0] - s.x * w).hypot(q[1] - s.y * h) * 1920.0 / w
            })
            .collect();
        off.sort_by(f64::total_cmp);
        Flown {
            v,
            off: off.get(off.len() * 3 / 4).copied().unwrap_or(0.0),
            cost,
        }
    }
}

/// Solves a 10 by 10 system by elimination with pivoting.
fn solve(mut a: [[f64; 10]; 10], mut b: [f64; 10]) -> Option<[f64; 10]> {
    for col in 0..10 {
        let pivot = (col..10).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..10 {
            let f = a[row][col] / a[col][col];
            for k in col..10 {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; 10];
    for row in (0..10).rev() {
        let rest: f64 = (row + 1..10).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - rest) / a[row][row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera off the side of the court, level with the net.
    fn side() -> Camera {
        Camera {
            rotation: [1.625933872545524, 1.549944648903618, -1.0245383936270347],
            translation: [-8.494178027448427, -2.190988840350596, 15.346367309754484],
            focal_px: 757.1260571147264,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    }

    fn seen(camera: &Camera, v: &[f64; 10], lasts: f64, every: f64) -> Vec<Sight> {
        let times: Vec<f64> = (0..)
            .map(|k| k as f64 * every)
            .take_while(|&t| t <= lasts)
            .collect();
        fly(v, &times)
            .iter()
            .zip(&times)
            .filter_map(|(p, &t)| {
                let q = camera.project(*p)?;
                (q[0] > 0.0 && q[0] < camera.width && q[1] > 0.0).then_some(Sight {
                    t,
                    x: q[0] / camera.width,
                    y: q[1] / camera.height,
                })
            })
            .collect()
    }

    #[test]
    fn a_serve_is_found_where_it_flew_though_its_ends_are_only_roughly_known() {
        let camera = side();
        let true_v = [8.5, 0.3, 2.8, -5.0, 19.5, 3.3, 0.021, -0.5, 0.0, -3.0];
        let sights = seen(&camera, &true_v, 0.8, 1.0 / 15.0);
        let at = fly(&true_v, &[0.8])[0];
        let known = Known {
            camera: &camera,
            sights: &sights,
            lasts: 0.8,
            from: Contact {
                at: [8.2, 0.6, 2.5],
                across: 0.45,
                up: 0.35,
            },
            to: Some(Contact {
                at: [at[0] - 0.4, at[1] + 0.5, at[2] + 0.3],
                across: 0.45,
                up: 0.35,
            }),
            net: 2.43,
            over: false,
            side: None,
            guess: None,
        };
        let flown = known.fit();
        for t in [0.0, 0.2, 0.4, 0.6, 0.8] {
            let (a, b) = (flown.at(&[t])[0], fly(&true_v, &[t])[0]);
            let far = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
            assert!(far < 0.45, "at {t}: {a:?} against {b:?}");
        }
        assert!(flown.off < 4.0, "{}", flown.off);
    }

    #[test]
    fn a_ball_that_went_over_is_never_drawn_through_the_net() {
        let camera = side();
        // Both touches low, a short way apart over the net, and nothing seen.
        let known = Known {
            camera: &camera,
            sights: &[],
            lasts: 0.6,
            from: Contact {
                at: [4.0, 6.0, 1.0],
                across: 0.45,
                up: 0.35,
            },
            to: Some(Contact {
                at: [4.0, 12.0, 1.0],
                across: 0.45,
                up: 0.35,
            }),
            net: 2.43,
            over: false,
            side: None,
            guess: None,
        };
        let flown = known.fit();
        let steps: Vec<f64> = (0..=60).map(|k| 0.6 * f64::from(k) / 60.0).collect();
        let c = crossing(&flown.at(&steps)).expect("it goes over");
        assert!(c[2] >= 2.43 + RADIUS - 0.06, "{c:?}");
        assert!(flown.velocity()[1] > 0.0);
    }

    #[test]
    fn a_high_ball_out_of_the_picture_keeps_its_height() {
        let camera = side();
        let true_v = [8.5, 4.2, 2.6, -1.9, 3.0, 16.0, 0.021, 0.0, 0.0, 0.0];
        // Until it is down at the height of a dig.
        let lasts = (200..)
            .map(|k| f64::from(k) / 100.0)
            .find(|&t| fly(&true_v, &[t])[0][2] < 0.9)
            .expect("it comes down");
        let sights = seen(&camera, &true_v, lasts, 1.0 / 15.0);
        assert!(sights.len() < 20, "most of it is above the picture");
        let end = fly(&true_v, &[lasts])[0];
        let known = Known {
            camera: &camera,
            sights: &sights,
            lasts,
            from: Contact {
                at: [8.3, 4.3, 2.4],
                across: 0.45,
                up: 0.5,
            },
            to: Some(Contact {
                at: [end[0] + 0.3, end[1] - 0.3, end[2]],
                across: 0.45,
                up: 0.5,
            }),
            net: 2.43,
            over: false,
            side: None,
            guess: None,
        };
        let flown = known.fit();
        let steps: Vec<f64> = (0..=200).map(|k| lasts * f64::from(k) / 200.0).collect();
        let top = |p: Vec<V3>| p.iter().map(|q| q[2]).fold(0.0, f64::max);
        let (got, true_top) = (top(flown.at(&steps)), top(fly(&true_v, &steps)));
        assert!((got - true_top).abs() < 1.0, "{got} against {true_top}");
    }
}
