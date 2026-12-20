//! The ball's path in metres between two touches, from one camera.
//!
//! One camera can't tell a near slow ball from a far fast one by where it
//! appears. Two things can: gravity, which is known, bends the path by an amount
//! that depends on the distance; and the players who touched the ball stood
//! somewhere known. A path through the air with drag is fitted to both, and what
//! is left uncertain is reported as a range.

use std::collections::HashMap;
use std::sync::Mutex;

use nalgebra::{DMatrix, DVector, Vector3};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::sample::Rng;
use vball_geometry::Camera;

const GRAVITY: f64 = 9.81;
/// Drag per metre for a volleyball at ordinary speeds, and how far it may be off.
const DRAG: f64 = 0.022;
const DRAG_SPREAD: f64 = 0.006;
/// How hard spin may push the ball across, along and up or down, metres a
/// second squared. This is the main reason one camera can't pin down distance:
/// a ball pulled down by spin looks like one that is nearer.
const SPIN_SPREAD: [f64; 3] = [1.0, 1.0, 1.8];
/// What a solved camera may still be out by: in heights, and as a share of speed.
/// The fit can't see this, so it is added to every range.
const CAMERA_M: f64 = 0.15;
const CAMERA_SPEED: f64 = 0.05;
/// How far out the time of a touch may be, seconds.
const TIMING_S: f64 = 0.03;
/// How far a ball sighting is from the true centre, in pictures 1920 wide.
const SIGHT_PX: f64 = 4.0;
/// How far the ball at a touch is from where the toucher stands, in metres.
const ARM_M: f64 = 0.7;
/// Fits worse than this mean the stretch wasn't one free flight.
const WORST_PX: f64 = 11.0;
const DRAWS: usize = 300;

/// A sighting of the ball: seconds since the flight began, and where in the
/// picture, as fractions.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

/// What is known about one end of a flight.
#[derive(Clone, Copy, Debug, Default)]
pub struct End {
    /// Where the player who touched it stood.
    pub stood: Option<[f64; 2]>,
    /// For a serve whose server's feet weren't seen: it left from behind this
    /// end line, the near one if `true`.
    pub behind: Option<bool>,
}

/// A range that should hold the truth nine times in ten, and the middle of it.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    /// Seconds from the first touch to the next.
    pub duration_s: f32,
    /// Where it started and how fast it left, in court metres (x across, y along,
    /// z up), with the drag fitted: enough to draw the path.
    pub start: [f32; 3],
    pub velocity: [f32; 3],
    pub drag: f32,
    /// Acceleration from spin, as fitted.
    pub spin: [f32; 3],
    /// Height of the ball as it was touched.
    pub contact_m: Range,
    /// The highest it got.
    pub top_m: Range,
    /// Speed as it left, metres a second.
    pub speed_mps: Range,
    /// Height as it passed over the net, if it did.
    pub net_m: Option<Range>,
}

/// Position and velocity after `t` seconds, by midpoint steps.
pub fn path(
    start: [f64; 3],
    velocity: [f64; 3],
    drag: f64,
    spin: [f64; 3],
    times: &[f64],
) -> Vec<[f64; 3]> {
    let push = Vector3::from(spin) - Vector3::new(0.0, 0.0, GRAVITY);
    let pull = |v: Vector3<f64>| push - v * (drag * v.norm());
    let mut p = Vector3::from(start);
    let mut v = Vector3::from(velocity);
    let mut now = 0.0;
    times
        .iter()
        .map(|&t| {
            while t - now > 1e-9 {
                let dt = (t - now).min(1.0 / 60.0);
                let half = v + pull(v) * (dt / 2.0);
                p += half * dt;
                v += pull(half) * dt;
                now += dt;
            }
            p.into()
        })
        .collect()
}

struct Problem<'a> {
    camera: &'a Camera,
    sights: &'a [Sight],
    duration: f64,
    from: End,
    to: End,
    serve: bool,
    /// Sighting times with the flight's end appended.
    times: Vec<f64>,
}

impl Problem<'_> {
    /// How far each thing known is from what the path `v` (start, velocity, drag,
    /// spin) says, in units of how far off it may be.
    fn residuals(&self, v: &DVector<f64>) -> DVector<f64> {
        let start = [v[0], v[1], v[2]];
        let velocity = [v[3], v[4], v[5]];
        let drag = v[6].clamp(0.0, 0.08);
        let path = path(start, velocity, drag, [v[7], v[8], v[9]], &self.times);
        let (w, h) = (self.camera.width, self.camera.height);
        let sigma = SIGHT_PX * w / 1920.0;
        let mut r = Vec::with_capacity(self.sights.len() * 2 + 12);
        for (s, p) in self.sights.iter().zip(&path) {
            let seen = self.camera.project(*p).unwrap_or([-9.0 * w, -9.0 * h]);
            let du = (seen[0] - s.x * w) / sigma;
            let dv = (seen[1] - s.y * h) / sigma;
            // A sighting far off is more likely wrong than the path.
            let far = du.hypot(dv);
            let trust = if far > 2.5 { (2.5 / far).sqrt() } else { 1.0 };
            r.push(du * trust);
            r.push(dv * trust);
        }
        let end = path[path.len() - 1];
        for (known, at) in [(self.from, start), (self.to, end)] {
            if let Some([x, y]) = known.stood {
                r.push((at[0] - x) / ARM_M);
                r.push((at[1] - y) / ARM_M);
            } else if let Some(near) = known.behind {
                r.push((at[0] - 4.5) / 3.0);
                r.push((at[1] - if near { -1.0 } else { 19.0 }) / 1.5);
            } else {
                // Somewhere on or near the court.
                r.push((at[0] - 4.5) / 6.0);
                r.push((at[1] - 9.0) / 11.0);
            }
        }
        // Heights at which volleyballs are played.
        let (height, spread) = if self.serve { (2.4, 0.6) } else { (1.9, 1.0) };
        r.push((start[2] - height) / spread);
        r.push((end[2] - 1.6) / 1.3);
        let lowest = path.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        r.push((0.1 - lowest).max(0.0) / 0.15);
        r.push((Vector3::from(velocity).norm() - 9.0) / 14.0);
        r.push((v[6] - DRAG) / DRAG_SPREAD);
        for (i, spread) in SPIN_SPREAD.iter().enumerate() {
            r.push(v[7 + i] / spread);
        }
        DVector::from_vec(r)
    }

    fn jacobian(&self, v: &DVector<f64>, r: &DVector<f64>) -> DMatrix<f64> {
        let mut jac = DMatrix::zeros(r.len(), v.len());
        for j in 0..v.len() {
            let step = if j == 6 { 1e-4 } else { 1e-5 };
            let mut moved = v.clone();
            moved[j] += step;
            jac.set_column(j, &((self.residuals(&moved) - r) / step));
        }
        jac
    }

    fn refine(&self, mut v: DVector<f64>) -> (DVector<f64>, f64) {
        let mut r = self.residuals(&v);
        let mut cost = r.norm_squared();
        let mut damping = 1e-2;
        for _ in 0..40 {
            let jac = self.jacobian(&v, &r);
            let mut a = jac.transpose() * &jac;
            let g = jac.transpose() * &r;
            for i in 0..v.len() {
                a[(i, i)] *= 1.0 + damping;
            }
            let Some(step) = a.lu().solve(&g) else {
                break;
            };
            let tried = &v - &step;
            let rt = self.residuals(&tried);
            let now = rt.norm_squared();
            if now < cost {
                let done = cost - now < 1e-4 * cost;
                (v, r, cost) = (tried, rt, now);
                damping *= 0.4;
                if done {
                    break;
                }
            } else {
                damping *= 5.0;
                if damping > 1e6 {
                    break;
                }
            }
        }
        (v, cost)
    }

    /// Starting guesses: from where the players stood, or along the line of sight
    /// of the first sighting at a few distances.
    fn guesses(&self) -> Vec<DVector<f64>> {
        let t = self.duration.max(0.2);
        let toward = |from: [f64; 2], to: [f64; 2]| {
            DVector::from_vec(vec![
                from[0],
                from[1],
                2.0,
                (to[0] - from[0]) / t,
                (to[1] - from[1]) / t,
                (1.6 - 2.0 + 0.5 * GRAVITY * t * t) / t,
                DRAG,
                0.0,
                0.0,
                0.0,
            ])
        };
        let court = [[4.5, 3.0], [4.5, 15.0], [4.5, -1.0], [4.5, 19.0]];
        match (self.from.stood, self.to.stood) {
            (Some(a), Some(b)) => vec![toward(a, b)],
            (Some(a), None) => court.iter().map(|&b| toward(a, b)).collect(),
            (None, Some(b)) => court.iter().map(|&a| toward(a, b)).collect(),
            (None, None) => vec![
                toward(court[0], court[1]),
                toward(court[1], court[0]),
                toward(court[2], court[1]),
                toward(court[3], court[0]),
            ],
        }
    }
}

fn range(mut values: Vec<f64>) -> Range {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize] as f32;
    Range {
        low: at(0.04),
        mid: at(0.5),
        high: at(0.96),
    }
}

/// A draw from the bell curve with spread 1.
fn normal(rng: &mut Rng) -> f64 {
    (-2.0 * rng.unit().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * rng.unit()).cos()
}

/// The path that best explains the sightings, and how badly it misses them.
/// `None` when there is too little to go on, or when what was seen isn't one
/// free flight.
fn best_path<'a>(
    camera: &'a Camera,
    sights: &'a [Sight],
    duration: f64,
    from: End,
    to: End,
    serve: bool,
) -> Option<(Problem<'a>, DVector<f64>, f64)> {
    let covered = sights.last()?.t - sights.first()?.t;
    if sights.len() < 6 || covered < 0.2 || duration < 0.25 {
        return None;
    }
    let mut times: Vec<f64> = sights.iter().map(|s| s.t).collect();
    times.push(duration.max(covered));
    let problem = Problem {
        camera,
        sights,
        duration,
        from,
        to,
        serve,
        times,
    };
    let (best, cost) = problem
        .guesses()
        .into_iter()
        .map(|g| problem.refine(g))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;

    // How far off the sightings are, typically: the middle one, so that a few
    // wrong ones don't condemn the flight.
    let (w, h) = (camera.width, camera.height);
    let seen = path(
        [best[0], best[1], best[2]],
        [best[3], best[4], best[5]],
        best[6].clamp(0.0, 0.08),
        [best[7], best[8], best[9]],
        &problem.times,
    );
    let mut off: Vec<f64> = sights
        .iter()
        .zip(&seen)
        .map(|(s, p)| {
            let q = camera.project(*p).unwrap_or([-9.0 * w, -9.0 * h]);
            (q[0] - s.x * w).hypot(q[1] - s.y * h) * 1920.0 / w
        })
        .collect();
    off.sort_by(f64::total_cmp);
    // A path that only fits with more spin than a hand can give isn't one.
    let spun = (0..3).any(|i| best[7 + i].abs() > 2.5 * SPIN_SPREAD[i]);
    (off[off.len() * 3 / 4] <= WORST_PX && !spun).then_some((problem, best, cost))
}

/// A flight seen for less than this gives no idea of depth.
const CURVES_S: f64 = 0.6;

/// How far along the court a flight started and ended, judged from the ball
/// alone: nothing about who touched it. Gravity is what gives the distance, so
/// it works for any flight long enough to curve.
pub fn ends(camera: &Camera, sights: &[Sight], duration: f64) -> Option<[f32; 2]> {
    // A short flight hardly curves, and says little about how far off it was.
    if sights.last()?.t - sights.first()?.t < CURVES_S {
        return None;
    }
    let (_, best, _) = best_path(
        camera,
        sights,
        duration,
        End::default(),
        End::default(),
        false,
    )?;
    let last = path(
        [best[0], best[1], best[2]],
        [best[3], best[4], best[5]],
        best[6].clamp(0.0, 0.08),
        [best[7], best[8], best[9]],
        &[duration],
    )
    .pop()?;
    Some([best[1] as f32, last[1] as f32])
}

/// Fits one flight lasting `duration` seconds. `None` when there is too little to
/// go on, or when what was seen isn't one free flight.
pub fn fit(
    camera: &Camera,
    sights: &[Sight],
    duration: f64,
    from: End,
    to: End,
    serve: bool,
) -> Option<Flight> {
    let (problem, best, cost) = best_path(camera, sights, duration, from, to, serve)?;

    // What else would explain the sightings nearly as well.
    let r = problem.residuals(&best);
    let jac = problem.jacobian(&best, &r);
    let spare = (r.len() as f64 - best.len() as f64).max(1.0);
    let loose = (cost / spare).max(1.0);
    let covariance = (jac.transpose() * &jac).try_inverse()? * loose;
    let spread = ((&covariance + covariance.transpose()) * 0.5)
        .cholesky()?
        .l();

    let mut rng = Rng::new(sights.len() as u64 + 1);
    let steps: Vec<f64> = (0..=40).map(|k| duration * k as f64 / 40.0).collect();
    let (mut contact, mut top, mut speed, mut net) = (vec![], vec![], vec![], vec![]);
    for _ in 0..DRAWS {
        let z = DVector::from_iterator(best.len(), (0..best.len()).map(|_| normal(&mut rng)));
        let v = &best + &spread * z;
        let start = [v[0], v[1], v[2].max(0.1)];
        let velocity = [v[3], v[4], v[5]];
        let p = path(
            start,
            velocity,
            v[6].clamp(0.0, 0.08),
            [v[7], v[8], v[9]],
            &steps,
        );
        let (up, fast) = (
            CAMERA_M * normal(&mut rng),
            1.0 + CAMERA_SPEED * normal(&mut rng),
        );
        // The ball may have been touched a little before or after it seemed.
        let early = TIMING_S * normal(&mut rng);
        contact.push((start[2] + velocity[2] * early + up).max(0.0));
        top.push(p.iter().map(|q| q[2]).fold(0.0, f64::max) + up);
        speed.push(Vector3::from(velocity).norm() * fast);
        if let Some(pair) = p.windows(2).find(|q| (q[0][1] < 9.0) != (q[1][1] < 9.0)) {
            let s = (9.0 - pair[0][1]) / (pair[1][1] - pair[0][1]);
            net.push(pair[0][2] + s * (pair[1][2] - pair[0][2]) + up);
        }
    }
    let crossed = net.len() > DRAWS * 3 / 4;
    Some(Flight {
        duration_s: duration as f32,
        start: [best[0] as f32, best[1] as f32, best[2] as f32],
        velocity: [best[3] as f32, best[4] as f32, best[5] as f32],
        drag: best[6] as f32,
        spin: [best[7] as f32, best[8] as f32, best[9] as f32],
        contact_m: range(contact),
        top_m: range(top),
        speed_mps: range(speed),
        net_m: crossed.then(|| range(net)),
    })
}

/// Flights already fitted, by everything that went into them, so that putting a
/// match together again after a correction fits only what changed.
#[derive(Default)]
pub struct Fitted {
    flights: Mutex<HashMap<[i64; 7], Option<Flight>>>,
    ends: Mutex<HashMap<[i64; 2], Option<[f32; 2]>>>,
}

fn held<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// [`ends`], remembered.
pub fn ends_once(
    done: &Fitted,
    camera: &Camera,
    sights: &[Sight],
    duration: f64,
    start_ms: i64,
) -> Option<[f32; 2]> {
    let key = [start_ms, (duration * 1000.0).round() as i64];
    if let Some(&found) = held(&done.ends).get(&key) {
        return found;
    }
    let found = ends(camera, sights, duration);
    held(&done.ends).insert(key, found);
    found
}

/// [`fit`], remembered.
pub fn fit_once(
    done: &Fitted,
    camera: &Camera,
    sights: &[Sight],
    duration: f64,
    [from, to]: [End; 2],
    serve: bool,
    start_ms: i64,
) -> Option<Flight> {
    // Centimetres, which is finer than any floor position is known.
    let place = |e: End| match (e.stood, e.behind) {
        (Some(p), _) => p.map(|v| (v * 100.0).round() as i64),
        (None, Some(near)) => [i64::MIN, i64::from(near)],
        (None, None) => [i64::MIN, i64::MIN],
    };
    let ([a, b], [c, d]) = (place(from), place(to));
    let key = [
        start_ms,
        (duration * 1000.0).round() as i64,
        a,
        b,
        c,
        d,
        i64::from(serve),
    ];
    if let Some(&found) = held(&done.flights).get(&key) {
        return found;
    }
    let found = fit(camera, sights, duration, from, to, serve);
    held(&done.flights).insert(key, found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::{Matrix3, Rotation3};

    /// A camera at `eye` looking at `at`.
    fn camera(eye: [f64; 3], at: [f64; 3]) -> Camera {
        let eye = Vector3::from(eye);
        let forward = (Vector3::from(at) - eye).normalize();
        let right = forward.cross(&Vector3::z()).normalize();
        let down = forward.cross(&right);
        let rows = Matrix3::from_rows(&[right.transpose(), down.transpose(), forward.transpose()]);
        let rotation = Rotation3::from_matrix_unchecked(rows);
        Camera {
            rotation: rotation.scaled_axis().into(),
            translation: (-(rotation * eye)).into(),
            focal_px: 1300.0,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    }

    struct Truth {
        contact: f64,
        top: f64,
        speed: f64,
    }

    /// A flight as volleyball makes them, seen with the errors real sightings
    /// have: scatter, missed pictures, the odd wrong one, and players who didn't
    /// stand quite under the ball.
    fn made_up(rng: &mut Rng, camera: &Camera) -> Option<(Vec<Sight>, f64, End, End, bool, Truth)> {
        let between = |rng: &mut Rng, a: f64, b: f64| a + (b - a) * rng.unit();
        let serve = rng.unit() < 0.25;
        let near = rng.unit() < 0.5;
        let side = |rng: &mut Rng, near: bool, deep: (f64, f64)| {
            let d = between(rng, deep.0, deep.1);
            [between(rng, 0.5, 8.5), if near { 9.0 - d } else { 9.0 + d }]
        };
        let from = side(rng, near, if serve { (9.3, 11.0) } else { (0.5, 8.0) });
        let over = serve || rng.unit() < 0.4;
        let to = side(rng, if over { !near } else { near }, (0.5, 8.0));
        let z0 = if serve {
            between(rng, 2.0, 3.1)
        } else {
            between(rng, 0.5, 3.1)
        };
        let t = between(rng, 0.5, 1.8);
        let z1 = between(rng, 0.5, 2.8);
        // Aim without drag, then fly with it: the end lands a little short.
        let v = [
            (to[0] - from[0]) / t,
            (to[1] - from[1]) / t,
            (z1 - z0 + 0.5 * GRAVITY * t * t) / t,
        ];
        let drag = DRAG + DRAG_SPREAD * normal(rng);
        let start = [from[0], from[1], z0];
        let times: Vec<f64> = (0..=(t * 60.0) as usize).map(|k| k as f64 / 60.0).collect();
        // Spin pushes the ball down or holds it up, and to one side.
        let spin = [normal(rng) * 0.8, normal(rng) * 0.8, normal(rng) * 1.5];
        let flown = path(start, v, drag, spin, &times);
        if flown.iter().any(|p| p[2] < 0.1) {
            return None;
        }
        // The camera is not quite where it was solved to be.
        let mut real = *camera;
        for a in &mut real.rotation {
            *a += 0.004 * normal(rng);
        }
        for a in &mut real.translation {
            *a += 0.12 * normal(rng);
        }
        real.focal_px *= 1.0 + 0.015 * normal(rng);
        // The touch is timed a picture or two out.
        let late = 0.025 * normal(rng);
        let mut sights = Vec::new();
        for (&time, p) in times.iter().zip(&flown) {
            let q = real.project(*p)?;
            let time = time + late;
            if time < 0.0 {
                continue;
            }
            let inside = (0.0..1920.0).contains(&q[0]) && (0.0..1080.0).contains(&q[1]);
            if !inside || rng.unit() < 0.25 {
                continue;
            }
            let wild = if rng.unit() < 0.02 { 25.0 } else { 3.5 };
            sights.push(Sight {
                t: time,
                x: (q[0] + wild * normal(rng)) / 1920.0,
                y: (q[1] + wild * normal(rng)) / 1080.0,
            });
        }
        let stood = |rng: &mut Rng, at: [f64; 3]| End {
            stood: (rng.unit() < 0.85)
                .then(|| [at[0] + 0.55 * normal(rng), at[1] + 0.55 * normal(rng)]),
            behind: None,
        };
        let end = *flown.last()?;
        let truth = Truth {
            contact: z0,
            top: flown.iter().map(|p| p[2]).fold(0.0, f64::max),
            speed: Vector3::from(v).norm(),
        };
        let (mut a, b) = (stood(rng, start), stood(rng, end));
        if serve {
            a.behind = Some(near);
        }
        Some((sights, *times.last()?, a, b, serve, truth))
    }

    /// Share of made-up flights whose truth falls inside the stated range, for
    /// contact height, top height and speed; how many were fitted; and the
    /// typical width of the top height's range.
    fn coverage(camera: &Camera, seed: u64, wanted: usize) -> ([f64; 3], f64, f32) {
        let mut rng = Rng::new(seed);
        let (mut inside, mut fitted, mut tried) = ([0usize; 3], 0usize, 0usize);
        let mut widths = Vec::new();
        while tried < wanted {
            let Some((sights, t, from, to, serve, truth)) = made_up(&mut rng, camera) else {
                continue;
            };
            if sights.len() < 10 {
                continue;
            }
            tried += 1;
            let Some(found) = fit(camera, &sights, t, from, to, serve) else {
                continue;
            };
            fitted += 1;
            let holds = |r: Range, v: f64| f64::from(r.low) <= v && v <= f64::from(r.high);
            inside[0] += usize::from(holds(found.contact_m, truth.contact));
            inside[1] += usize::from(holds(found.top_m, truth.top));
            inside[2] += usize::from(holds(found.speed_mps, truth.speed));
            widths.push(found.top_m.high - found.top_m.low);
        }
        widths.sort_by(f32::total_cmp);
        (
            inside.map(|n| n as f64 / fitted.max(1) as f64),
            fitted as f64 / tried as f64,
            widths.get(widths.len() / 2).copied().unwrap_or(0.0),
        )
    }

    fn end_line() -> Camera {
        camera([4.5, -6.0, 3.0], [4.5, 9.0, 1.5])
    }

    #[test]
    fn nine_in_ten_true_heights_fall_inside_the_range() {
        for (name, cam, seed) in [
            ("behind the end line", end_line(), 11),
            (
                "from the side",
                camera([18.0, 6.0, 4.0], [4.5, 9.0, 1.5]),
                12,
            ),
        ] {
            let (inside, fitted, width) = coverage(&cam, seed, 400);
            println!(
                "{name}: contact {:.3}, top {:.3}, speed {:.3} inside their ranges; {:.3} fitted; top range {width:.2} m wide",
                inside[0], inside[1], inside[2], fitted
            );
            assert!(inside[0] >= 0.9, "contact {inside:?} {name}");
            assert!(inside[1] >= 0.9, "top {inside:?} {name}");
            assert!(fitted > 0.9, "{fitted} {name}");
        }
    }

    #[test]
    fn a_path_that_bounces_is_not_one_flight() {
        let cam = end_line();
        let sights: Vec<Sight> = (0..40)
            .map(|k| {
                let t = k as f64 / 60.0;
                // Zigzag across the picture.
                let x = if (k / 10) % 2 == 0 { 0.3 } else { 0.6 };
                Sight { t, x, y: 0.4 }
            })
            .collect();
        assert!(fit(&cam, &sights, 0.65, End::default(), End::default(), false).is_none());
    }
}
