//! Solving the camera from points on the court and net.
//!
//! Pixel coordinates are used throughout. The camera is a pinhole with square
//! pixels, its centre in the middle of the picture, and one radial lens term.

pub mod auto;
pub mod entry;

use anyhow::{Result, bail};
use nalgebra::{DMatrix, DVector, Point3, Rotation3, Vector3};
use serde::{Deserialize, Serialize};
use vball_core::court;

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Camera {
    /// Rotation as an axis-angle vector, world to camera.
    pub rotation: [f64; 3],
    pub translation: [f64; 3],
    pub focal_px: f64,
    pub k1: f64,
    pub width: f64,
    pub height: f64,
}

impl Camera {
    fn rot(&self) -> Rotation3<f64> {
        Rotation3::new(Vector3::from(self.rotation))
    }

    /// Where a court point appears, or `None` if it is behind the camera.
    pub fn project(&self, p: [f64; 3]) -> Option<[f64; 2]> {
        let c = self.rot() * Vector3::from(p) + Vector3::from(self.translation);
        if c.z <= 0.1 {
            return None;
        }
        let (x, y) = (c.x / c.z, c.y / c.z);
        let r2 = x * x + y * y;
        // Beyond where the lens term folds back on itself the model means nothing.
        if 1.0 + 3.0 * self.k1 * r2 <= 0.0 {
            return None;
        }
        let d = 1.0 + self.k1 * r2;
        Some([
            self.focal_px * d * x + self.width / 2.0,
            self.focal_px * d * y + self.height / 2.0,
        ])
    }

    /// Where the line of sight through a picture point meets the floor, or `None`
    /// if it never does, as for points at or above the horizon.
    pub fn floor_point(&self, pixel: [f64; 2]) -> Option<[f64; 2]> {
        self.point_at_height(pixel, 0.0).map(|p| [p[0], p[1]])
    }

    /// Where the line of sight through a picture point is `z` metres up, or
    /// `None` if it never gets there going away from the camera.
    pub fn point_at_height(&self, pixel: [f64; 2], z: f64) -> Option<[f64; 3]> {
        let (eye, ray) = self.sight(pixel);
        if (z - eye[2]) * ray[2] <= 0.0 || ray[2].abs() < 1e-6 {
            return None;
        }
        let k = (z - eye[2]) / ray[2];
        Some(std::array::from_fn(|i| eye[i] + ray[i] * k))
    }

    /// The line of sight through a picture point: where the camera is, and a
    /// direction in court metres that goes one metre further into the picture
    /// (along the camera's axis) for each step.
    pub fn sight(&self, pixel: [f64; 2]) -> ([f64; 3], [f64; 3]) {
        let distorted = [
            (pixel[0] - self.width / 2.0) / self.focal_px,
            (pixel[1] - self.height / 2.0) / self.focal_px,
        ];
        let [mut x, mut y] = distorted;
        for _ in 0..12 {
            let d = 1.0 + self.k1 * (x * x + y * y);
            [x, y] = [distorted[0] / d, distorted[1] / d];
        }
        let back = self.rot().inverse();
        let eye = back * -Vector3::from(self.translation);
        let ray = back * Vector3::new(x, y, 1.0);
        ([eye.x, eye.y, eye.z], [ray.x, ray.y, ray.z])
    }

    /// The camera that would film the same court if the picture were turned by
    /// `angle` radians (clockwise on screen) about its centre.
    pub fn rolled(&self, angle: f64) -> Camera {
        let (s, c) = angle.sin_cos();
        let turn = nalgebra::Matrix3::new(c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0);
        let r = turn * *self.rot().matrix();
        let t = turn * Vector3::from(self.translation);
        let a = Rotation3::from_matrix_unchecked(r).scaled_axis();
        Camera {
            rotation: [a.x, a.y, a.z],
            translation: [t.x, t.y, t.z],
            ..*self
        }
    }

    /// The camera that would film the same court if the picture were enlarged by `by`
    /// about its centre, as digital zoom does: the same view, cropped.
    pub fn zoomed(&self, by: f64) -> Camera {
        Camera {
            focal_px: self.focal_px * by,
            ..*self
        }
    }

    /// The nearest camera with no lens bend, so every court line is straight. It is
    /// fitted to where this camera puts the court in and around the picture, and
    /// is this camera itself if it has no bend.
    pub fn straightened(&self) -> Camera {
        if self.k1 == 0.0 {
            return *self;
        }
        let mut seen = Vec::new();
        let (w, h) = (self.width, self.height);
        let mut at = |world: [f64; 3]| {
            if let Some(pixel) = self.project(world)
                && (-0.25 * w..=1.25 * w).contains(&pixel[0])
                && (-0.25 * h..=1.25 * h).contains(&pixel[1])
            {
                seen.push(Seen { world, pixel });
            }
        };
        for i in 0..=12 {
            for j in 0..=24 {
                at([
                    court::WIDTH * i as f64 / 12.0,
                    court::LENGTH * j as f64 / 24.0,
                    0.0,
                ]);
            }
        }
        for height in [1.0, 2.0, 2.43] {
            for x in [0.0, court::WIDTH] {
                at([x, court::LENGTH / 2.0, height]);
            }
        }
        let start = DVector::from_vec(vec![
            self.rotation[0],
            self.rotation[1],
            self.rotation[2],
            self.translation[0],
            self.translation[1],
            self.translation[2],
            self.focal_px.ln(),
            0.0,
        ]);
        match refine(start, &seen, w, h, false, 300) {
            Some((v, _)) if seen.len() >= 8 => unpack(&v, w, h, false),
            _ => Camera { k1: 0.0, ..*self },
        }
    }

    /// The camera's position on the court, in metres.
    pub fn position(&self) -> [f64; 3] {
        let p = self.rot().inverse() * -Vector3::from(self.translation);
        [p.x, p.y, p.z]
    }
}

/// A picture point paired with its known court position.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub world: [f64; 3],
    pub pixel: [f64; 2],
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Fit {
    pub camera: Camera,
    /// Root mean square distance between the clicked and projected points.
    pub rms_px: f64,
    pub position_m: [f64; 3],
}

const MIN_F: f64 = 0.25;
const MAX_F: f64 = 5.0;

fn unpack(v: &DVector<f64>, width: f64, height: f64, lens: bool) -> Camera {
    Camera {
        rotation: [v[0], v[1], v[2]],
        translation: [v[3], v[4], v[5]],
        focal_px: v[6].exp(),
        k1: if lens { v[7] } else { 0.0 },
        width,
        height,
    }
}

fn residuals(
    v: &DVector<f64>,
    seen: &[Seen],
    width: f64,
    height: f64,
    lens: bool,
) -> Option<DVector<f64>> {
    let cam = unpack(v, width, height, lens);
    let mut r = Vec::with_capacity(seen.len() * 2 + 2);
    for s in seen {
        let p = cam.project(s.world)?;
        r.push(p[0] - s.pixel[0]);
        r.push(p[1] - s.pixel[1]);
    }
    // Weak pulls towards an ordinary lens, which only matter when the points
    // can't decide between a long lens far away and a short one close up.
    r.push(2.0 * (v[6] - (0.8 * width).ln()));
    r.push(if lens { 40.0 * v[7] } else { 0.0 });
    Some(DVector::from_vec(r))
}

/// Levenberg-Marquardt with a numerical Jacobian.
fn refine(
    start: DVector<f64>,
    seen: &[Seen],
    w: f64,
    h: f64,
    lens: bool,
    steps: usize,
) -> Option<(DVector<f64>, f64)> {
    let mut v = start;
    let mut r = residuals(&v, seen, w, h, lens)?;
    let mut cost = r.norm_squared();
    let mut damping = 1e-3;
    let n = v.len();
    for _ in 0..steps {
        let mut jac = DMatrix::zeros(r.len(), n);
        for j in 0..n {
            let step = 1e-6;
            let mut moved = v.clone();
            moved[j] += step;
            let Some(rm) = residuals(&moved, seen, w, h, lens) else {
                return Some((v, cost));
            };
            jac.set_column(j, &((rm - &r) / step));
        }
        let jt = jac.transpose();
        let (jtj, grad) = (&jt * &jac, &jt * &r);
        let mut better = false;
        while damping < 1e9 {
            let mut a = jtj.clone();
            for j in 0..n {
                a[(j, j)] += damping * jtj[(j, j)].max(1e-6);
            }
            let Some(delta) = a.cholesky().map(|c| c.solve(&grad)) else {
                damping *= 10.0;
                continue;
            };
            let next = &v - delta;
            let allowed = (MIN_F * w..=MAX_F * w).contains(&next[6].exp()) && next[7].abs() < 0.6;
            match residuals(&next, seen, w, h, lens) {
                Some(rn) if allowed && rn.norm_squared() < cost => {
                    let gain = cost - rn.norm_squared();
                    (v, r, cost) = (next, rn.clone(), rn.norm_squared());
                    damping = (damping / 3.0).max(1e-9);
                    better = gain > 1e-9;
                    break;
                }
                _ => damping *= 4.0,
            }
        }
        if !better {
            break;
        }
    }
    Some((v, cost))
}

/// A starting guess: a camera at `eye` looking at `target`.
fn looking_at(eye: Vector3<f64>, target: Vector3<f64>, focal: f64) -> DVector<f64> {
    // Camera axes: x right, y down, z forward.
    let rot = Rotation3::look_at_rh(&(target - eye), &Vector3::z());
    // `look_at_rh` points the view down -z with y up; turn it to our convention.
    let flip = Rotation3::from_axis_angle(&Vector3::x_axis(), std::f64::consts::PI);
    let rot = flip * rot;
    let t = rot.transform_point(&Point3::from(eye)).coords * -1.0;
    let a = rot.scaled_axis();
    DVector::from_vec(vec![a.x, a.y, a.z, t.x, t.y, t.z, focal.ln(), 0.0])
}

/// Finds the camera that best explains the clicked points. Needs at least four
/// on the floor, or five in all with at least three on the floor.
pub fn solve(seen: &[Seen], width: f64, height: f64) -> Result<Fit> {
    let floor = seen.iter().filter(|s| s.world[2] == 0.0).count();
    if seen.len() < 4 || floor < 3 || (floor < 4 && seen.len() < 5) {
        bail!("need four floor points, or three floor points and two others");
    }
    // Court lines are straight: no lens bend is ever fitted to clicked points.
    let lens = false;
    let centre = Vector3::new(court::WIDTH / 2.0, court::LENGTH / 2.0, 0.0);
    let mut guesses = Vec::new();
    for turn in 0..12 {
        let angle = turn as f64 * std::f64::consts::TAU / 12.0;
        for distance in [9.0, 15.0, 26.0] {
            for up in [1.2, 3.5, 8.0] {
                for focal in [0.55, 0.85, 1.5] {
                    let eye =
                        centre + Vector3::new(distance * angle.cos(), distance * angle.sin(), up);
                    guesses.push(looking_at(eye, centre, focal * width));
                }
            }
        }
    }
    // A short run from every start, then a long one from the best few.
    let mut rough: Vec<(DVector<f64>, f64)> = guesses
        .into_iter()
        .filter_map(|g| refine(g, seen, width, height, lens, 8))
        .collect();
    rough.sort_by(|a, b| a.1.total_cmp(&b.1));
    let best = rough
        .into_iter()
        .take(12)
        .filter_map(|(v, _)| refine(v, seen, width, height, lens, 100))
        .filter(|(v, _)| unpack(v, width, height, lens).position()[2] > 0.2)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((v, _)) = best else {
        bail!("no camera above the floor explains these points")
    };
    let camera = unpack(&v, width, height, lens);
    let sum: f64 = seen
        .iter()
        .map(|s| {
            let p = camera.project(s.world).unwrap_or([f64::MAX, f64::MAX]);
            (p[0] - s.pixel[0]).powi(2) + (p[1] - s.pixel[1]).powi(2)
        })
        .sum();
    Ok(Fit {
        camera,
        rms_px: (sum / seen.len() as f64).sqrt(),
        position_m: camera.position(),
    })
}

/// How far the net points land from where a camera fitted to the floor alone
/// puts them. A large value means the floor fit is wrong, however tidy it looks.
pub fn net_check_px(seen: &[Seen], width: f64, height: f64) -> Option<f64> {
    let (floor, net): (Vec<Seen>, Vec<Seen>) = seen.iter().partition(|s| s.world[2] == 0.0);
    if net.is_empty() || floor.len() < 4 {
        return None;
    }
    let fit = solve(&floor, width, height).ok()?;
    let errors: Vec<f64> = net
        .iter()
        .filter_map(|s| {
            let p = fit.camera.project(s.world)?;
            Some((p[0] - s.pixel[0]).hypot(p[1] - s.pixel[1]))
        })
        .collect();
    (!errors.is_empty()).then(|| errors.iter().sum::<f64>() / errors.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vball_core::court::{NET_HEIGHT_MEN, landmark};
    use vball_core::sample::Rng;

    fn camera(eye: [f64; 3], focal: f64, k1: f64) -> Camera {
        let v = looking_at(Vector3::from(eye), Vector3::new(4.5, 9.0, 0.5), focal);
        let mut c = unpack(&v, 1920.0, 1080.0, false);
        c.k1 = k1;
        c
    }

    #[test]
    fn a_turned_or_zoomed_picture_has_the_matching_camera() {
        let c = camera([5.0, -4.0, 1.7], 750.0, 0.03);
        let p = [2.0, 3.0, 0.0];
        let q = c.project(p).unwrap();
        let (mx, my) = (q[0] - 960.0, q[1] - 540.0);
        let a: f64 = 0.07;
        let turned = c.rolled(a).project(p).unwrap();
        let want = [960.0 + mx * a.cos() - my * a.sin(), 540.0 + mx * a.sin() + my * a.cos()];
        assert!((turned[0] - want[0]).hypot(turned[1] - want[1]) < 1e-6, "{turned:?} {want:?}");
        let big = c.zoomed(1.5).project(p).unwrap();
        // Zoom scales the lens-bent position about the centre, so compare with that.
        assert!((big[0] - (960.0 + mx * 1.5)).hypot(big[1] - (540.0 + my * 1.5)) < 1e-6);
    }

    fn view(c: &Camera, ids: &[&str], noise: f64, seed: u64) -> Vec<Seen> {
        let mut rng = Rng::new(seed);
        ids.iter()
            .map(|id| {
                let world = landmark(id).unwrap().position(NET_HEIGHT_MEN);
                let p = c.project(world).unwrap();
                let jitter = |r: &mut Rng| (r.unit() - 0.5) * 2.0 * noise;
                Seen {
                    world,
                    pixel: [p[0] + jitter(&mut rng), p[1] + jitter(&mut rng)],
                }
            })
            .collect()
    }

    const ALL: &[&str] = &[
        "near_left",
        "near_right",
        "near3_left",
        "near3_right",
        "mid_left",
        "mid_right",
        "far3_left",
        "far3_right",
        "far_left",
        "far_right",
        "net_left",
        "net_right",
    ];

    fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
    }

    #[test]
    fn a_camera_looks_at_its_target() {
        let c = camera([4.5, -6.0, 5.0], 1500.0, 0.0);
        let p = c.project([4.5, 9.0, 0.5]).unwrap();
        assert!((p[0] - 960.0).abs() < 1e-6 && (p[1] - 540.0).abs() < 1e-6);
        assert!(distance(c.position(), [4.5, -6.0, 5.0]) < 1e-9);
        // Right of the court is right of the picture, and higher is higher.
        assert!(c.project([9.0, 9.0, 0.5]).unwrap()[0] > 960.0);
        assert!(c.project([4.5, 9.0, 3.0]).unwrap()[1] < 540.0);
    }

    #[test]
    fn recovers_an_end_line_camera() {
        let truth = camera([3.0, -7.0, 4.5], 1400.0, 0.0);
        let fit = solve(&view(&truth, ALL, 1.5, 1), 1920.0, 1080.0).unwrap();
        assert!(fit.rms_px < 2.0, "rms {}", fit.rms_px);
        assert_eq!(fit.camera.k1, 0.0);
        assert!(
            distance(fit.position_m, truth.position()) < 0.3,
            "{:?}",
            fit.position_m
        );
        assert!((fit.camera.focal_px / 1400.0 - 1.0).abs() < 0.04);
    }

    #[test]
    fn a_bent_lens_is_straightened_to_stay_close() {
        let bent = camera([3.0, -7.0, 4.5], 1400.0, -0.05);
        let flat = bent.straightened();
        assert_eq!(flat.k1, 0.0);
        let off = ALL
            .iter()
            .map(|id| {
                let w = landmark(id).unwrap().position(NET_HEIGHT_MEN);
                let (a, b) = (bent.project(w).unwrap(), flat.project(w).unwrap());
                (a[0] - b[0]).hypot(a[1] - b[1])
            })
            .fold(0.0, f64::max);
        assert!(off < 25.0, "worst point moved {off} px");
    }

    #[test]
    fn recovers_a_side_camera() {
        let truth = camera([-8.0, 9.5, 3.5], 1300.0, 0.0);
        let fit = solve(&view(&truth, ALL, 1.5, 2), 1920.0, 1080.0).unwrap();
        assert!(
            distance(fit.position_m, truth.position()) < 0.4,
            "{:?}",
            fit.position_m
        );
    }

    #[test]
    fn works_from_half_a_court() {
        let truth = camera([4.5, -5.0, 3.0], 1500.0, 0.0);
        let ids = [
            "mid_left",
            "mid_right",
            "far_left",
            "far_right",
            "net_left",
            "net_right",
        ];
        let fit = solve(&view(&truth, &ids, 1.0, 3), 1920.0, 1080.0).unwrap();
        assert!(
            distance(fit.position_m, truth.position()) < 0.8,
            "{:?}",
            fit.position_m
        );
    }

    #[test]
    fn net_check_catches_a_net_in_the_wrong_place() {
        let truth = camera([4.5, -7.0, 4.0], 1400.0, 0.0);
        let mut seen = view(&truth, ALL, 0.5, 4);
        assert!(net_check_px(&seen, 1920.0, 1080.0).unwrap() < 8.0);
        for s in seen.iter_mut().filter(|s| s.world[2] > 0.0) {
            s.pixel[1] += 80.0;
        }
        assert!(net_check_px(&seen, 1920.0, 1080.0).unwrap() > 60.0);
    }

    #[test]
    fn a_floor_point_is_found_again() {
        let c = camera([3.0, -7.0, 4.5], 1400.0, -0.08);
        for at in [[0.0, 0.0], [9.0, 18.0], [4.5, 9.0], [2.0, 14.0]] {
            let pixel = c.project([at[0], at[1], 0.0]).unwrap();
            let back = c.floor_point(pixel).unwrap();
            assert!(
                (back[0] - at[0]).hypot(back[1] - at[1]) < 0.01,
                "{at:?} {back:?}"
            );
        }
        assert_eq!(c.floor_point([960.0, -2000.0]), None);
    }

    #[test]
    fn too_few_points_is_an_error() {
        let truth = camera([4.5, -7.0, 4.0], 1400.0, 0.0);
        assert!(solve(&view(&truth, &ALL[..3], 0.0, 5), 1920.0, 1080.0).is_err());
    }
}
