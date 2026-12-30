//! How one person moves through a stretch of video: NVIDIA's GEM-X, which reads
//! the whole stretch at once and gives every joint's turn, fingers included, for
//! a body of a person's own proportions. Two models look at each picture, one
//! for where the joints are seen and one for the pose; a third puts them
//! together over time.

use std::path::Path;

use anyhow::{Context, Result, bail};
use ort::session::Session;

use crate::manifest::Manifest;
use crate::pose::{Crop, sample};
use crate::runtime::{Device, Output, Runtime, run_with};

/// The models in the manifest this takes.
pub const POINTS_MODEL: &str = "gem-x-points";
pub const LOOK_MODEL: &str = "gem-x-look";
pub const MOTION_MODEL: &str = "gem-x-motion";
pub const MODELS: [&str; 3] = [POINTS_MODEL, LOOK_MODEL, MOTION_MODEL];

/// The joints of the body the models know (NVIDIA's SOMA, without its root).
pub const JOINTS: usize = 77;
/// Which joint each hangs from; the hips from themselves.
pub const PARENTS: [usize; JOINTS] = [
    0, 0, 1, 2, 3, 4, 5, 6, 6, 6, 6, 3, 11, 12, 13, 14, 15, 16, 17, 14, 19, 20, 21, 22, 14, 24, 25,
    26, 27, 14, 29, 30, 31, 32, 14, 34, 35, 36, 37, 3, 39, 40, 41, 42, 43, 44, 45, 42, 47, 48, 49,
    50, 42, 52, 53, 54, 55, 42, 57, 58, 59, 60, 42, 62, 63, 64, 65, 0, 67, 68, 69, 70, 0, 72, 73,
    74, 75,
];
/// The parts told to be still or not, in the order `Motion::still` has them:
/// left ankle and ball of the foot, right ankle and ball, left and right wrist.
pub const STILL: [usize; 6] = [69, 70, 74, 75, 14, 42];

/// Crops looked at together. Always this many, so that a graphics driver sees
/// one shape.
pub const BATCH: usize = 32;
/// What one picture's look comes to.
const TOKEN: usize = 1024;
/// The most pictures any one is weighed against.
const WINDOW: usize = 120;

/// The square of a picture a person is looked at in: middle and size, in the
/// pixels of the camera the court was marked with.
pub type Square = [f32; 3];

/// What was seen of one person in one picture.
#[derive(Clone)]
pub struct Look {
    /// Where each joint is seen, in the same pixels, and how surely.
    pub points: [[f32; 3]; JOINTS],
    token: Vec<f32>,
}

/// One person's movement through a stretch.
pub struct Motion {
    /// Each joint's own turn from arms straight out to the sides, by rows, for
    /// every picture. The first is the whole body's, as the camera sees it.
    pub turns: Vec<[[[f32; 3]; 3]; JOINTS]>,
    /// Their joints with arms straight out: metres from the hips, y up, facing z.
    pub rest: [[f32; 3]; JOINTS],
    /// Where the hips are from the camera, in metres.
    pub place: Vec<[f32; 3]>,
    /// How surely each of `STILL` isn't moving.
    pub still: Vec<[f32; 6]>,
}

/// A camera without lens distortion: focal length and middle, in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Pinhole {
    pub focal: f32,
    pub middle: [f32; 2],
}

/// Crops waiting to be looked at.
#[derive(Default)]
pub struct Pending {
    squares: Vec<Square>,
    narrow: Vec<f32>,
    whole: Vec<f32>,
}

impl Pending {
    pub fn len(&self) -> usize {
        self.squares.len()
    }

    pub fn is_empty(&self) -> bool {
        self.squares.is_empty()
    }

    /// Cuts `square` from an RGB picture, which may be of another size than the
    /// camera's: `scale` picture pixels to each of the camera's.
    pub fn add(&mut self, rgb: &[u8], (w, h): (u32, u32), square: Square, scale: f32) {
        let size = (w as usize, h as usize);
        let [x, y, side] = square.map(|v| v * scale);
        let (left, top) = (x - side / 2.0, y - side / 2.0);
        // Each model was taught with a crop of its own: the first counts to the
        // middle of the last pixel, and leaves out an eighth on either side.
        let step = side / 255.0;
        let narrow = Crop {
            left: left + 32.0 * step,
            top,
            width: 192.0 * step,
            height: 256.0 * step,
        };
        sample(rgb, size, narrow, (192, 256), &mut self.narrow);
        let whole = Crop {
            left,
            top,
            width: side,
            height: side,
        };
        sample(rgb, size, whole, (256, 256), &mut self.whole);
        self.squares.push(square);
    }
}

pub struct MotionModel {
    points: Session,
    look: Session,
    motion: Session,
}

/// Whether every file this takes is in the models folder.
pub fn ready(manifest: &Manifest, models_dir: &Path) -> bool {
    MODELS.iter().all(|name| {
        manifest
            .get(name)
            .is_ok_and(|m| models_dir.join(&m.file).is_file())
    })
}

impl MotionModel {
    pub fn open(manifest: &Manifest, models_dir: &Path, runtime: &Runtime) -> Result<MotionModel> {
        // Their checksums take a while, being large, so all at once.
        let [points, look, motion] = std::thread::scope(|scope| {
            MODELS
                .map(|name| scope.spawn(move || manifest.get(name)?.verified_path(models_dir)))
                .map(|checked| checked.join().expect("checking a model failed"))
        });
        // The last is small, and quick enough without a graphics card.
        let plain = Runtime::new(Device::Cpu, Path::new(""))?;
        let (points, look) = (points?, look?);
        let sizes = [("L", BATCH)];
        std::thread::scope(|scope| {
            let points = scope.spawn(|| runtime.load_sized(&points, &sizes));
            let look = scope.spawn(|| runtime.load_sized(&look, &sizes));
            Ok(MotionModel {
                motion: plain.load(&motion?)?,
                points: points.join().expect("opening a model failed")?,
                look: look.join().expect("opening a model failed")?,
            })
        })
    }

    /// Looks at every crop waiting, at most `BATCH`, and leaves none.
    pub fn look(&mut self, pending: &mut Pending, camera: Pinhole) -> Result<Vec<Look>> {
        let n = pending.len();
        if n == 0 {
            return Ok(Vec::new());
        }
        if n > BATCH {
            bail!("{n} crops at once, and {BATCH} are the most");
        }
        pending.narrow.resize(BATCH * 3 * 256 * 192, 0.0);
        pending.whole.resize(BATCH * 3 * 256 * 256, 0.0);
        let mut squares: Vec<f32> = pending.squares.iter().flatten().copied().collect();
        for _ in n..BATCH {
            squares.extend([camera.middle[0], camera.middle[1], 200.0]);
        }
        let [cx, cy] = camera.middle;
        let lens = [camera.focal, 0.0, cx, 0.0, camera.focal, cy, 0.0, 0.0, 1.0].repeat(BATCH);
        // Side by side, so the graphics card always has the next at hand.
        let (points, look) = (&mut self.points, &mut self.look);
        let (narrow, whole) = (&pending.narrow, &pending.whole);
        let (maps, tokens) = std::thread::scope(|scope| {
            let maps = scope.spawn(|| {
                run_with(points, &[("picture", &[BATCH, 3, 256, 192], narrow)], &["maps"])
            });
            let tokens = run_with(
                look,
                &[
                    ("picture", &[BATCH, 3, 256, 256], whole),
                    ("box", &[BATCH, 3], &squares),
                    ("camera", &[BATCH, 3, 3], &lens),
                ],
                &["token"],
            );
            (maps.join().expect("looking for joints failed"), tokens)
        });
        let (maps, tokens) = (maps?, tokens?);
        maps[0].expect(&[BATCH, JOINTS, DOWN, ACROSS])?;
        tokens[0].expect(&[BATCH, TOKEN])?;
        let out = pending
            .squares
            .iter()
            .enumerate()
            .map(|(i, &square)| Look {
                points: std::array::from_fn(|j| {
                    let at = (i * JOINTS + j) * DOWN * ACROSS;
                    peak(&maps[0].data[at..at + DOWN * ACROSS], square)
                }),
                token: tokens[0].data[i * TOKEN..(i + 1) * TOKEN].to_vec(),
            })
            .collect();
        *pending = Pending::default();
        Ok(out)
    }

    /// The movement through pictures at `times`, in ms, seen in `squares`.
    pub fn follow(
        &mut self,
        times: &[i64],
        squares: &[Square],
        looks: &[&Look],
        camera: Pinhole,
    ) -> Result<Motion> {
        let n = times.len();
        if n < 2 || squares.len() != n || looks.len() != n {
            bail!("a movement takes two pictures or more, each with its square and look");
        }
        let points: Vec<f32> = looks
            .iter()
            .flat_map(|l| l.points.iter().flatten().copied())
            .collect();
        let tokens: Vec<f32> = looks.iter().flat_map(|l| l.token.iter().copied()).collect();
        let squares: Vec<f32> = squares.iter().flatten().copied().collect();
        // It counts time in thirtieths of a second.
        let clock: Vec<f32> = times.iter().map(|t| (t - times[0]) as f32 * 0.03).collect();
        let lens = [camera.focal, camera.middle[0], camera.middle[1]];
        let out = run_with(
            &mut self.motion,
            &[
                ("points", &[n, JOINTS, 3], &points),
                ("token", &[n, TOKEN], &tokens),
                ("box", &[n, 3], &squares),
                ("camera", &[3], &lens),
                ("time", &[n], &clock),
                ("near", &[n, n], &near(n)),
            ],
            &["turns", "rest", "place", "still"],
        )?;
        let [turns, rest, place, still]: [Output; 4] = out
            .try_into()
            .ok()
            .context("the motion model should have four outputs")?;
        turns.expect(&[n, JOINTS, 3, 3])?;
        rest.expect(&[JOINTS, 3])?;
        place.expect(&[n, 3])?;
        still.expect(&[n, 6])?;
        if turns.data.iter().chain(&place.data).any(|v| !v.is_finite()) {
            bail!("the motion model gave no usable movement");
        }
        Ok(Motion {
            turns: turns
                .data
                .chunks_exact(JOINTS * 9)
                .map(|all| {
                    std::array::from_fn(|j| {
                        std::array::from_fn(|r| std::array::from_fn(|c| all[j * 9 + r * 3 + c]))
                    })
                })
                .collect(),
            rest: std::array::from_fn(|j| std::array::from_fn(|c| rest.data[j * 3 + c])),
            place: rows(&place.data),
            still: rows(&still.data),
        })
    }
}

/// The size of the maps joints are found on.
const DOWN: usize = 64;
const ACROSS: usize = 48;

fn rows<const N: usize>(data: &[f32]) -> Vec<[f32; N]> {
    data.chunks_exact(N)
        .map(|r| std::array::from_fn(|i| r[i]))
        .collect()
}

/// Where on a joint's map it is likeliest, leaning a quarter towards the
/// likelier neighbour, as a place in the picture and how likely.
fn peak(map: &[f32], [cx, cy, side]: Square) -> [f32; 3] {
    let (at, sure) = map
        .iter()
        .copied()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0));
    let (x, y) = (at % ACROSS, at / ACROSS);
    let lean = |i: usize, most: usize, step: usize| {
        if i > 1 && i < most - 1 {
            let d = map[at + step] - map[at - step];
            if d > 0.0 {
                0.25
            } else if d < 0.0 {
                -0.25
            } else {
                0.0
            }
        } else {
            0.0
        }
    };
    let u = (x as f32 + lean(x, ACROSS, 1)) / (ACROSS - 1) as f32 - 0.5;
    let v = (y as f32 + lean(y, DOWN, ACROSS)) / (DOWN - 1) as f32 - 0.5;
    [cx + u * side * 0.75, cy + v * side, sure]
}

/// Which pictures each is weighed against: the `WINDOW` around it.
fn near(n: usize) -> Vec<f32> {
    let mut out = vec![0.0; n * n];
    for i in 0..n {
        let start = i.saturating_sub(WINDOW / 2).min(n.saturating_sub(WINDOW));
        let stop = (i + WINDOW / 2).min(n).max(WINDOW.min(n));
        out[i * n + start..i * n + stop].fill(1.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_joint_hangs_from_an_earlier_one() {
        for (j, &p) in PARENTS.iter().enumerate().skip(1) {
            assert!(p < j, "joint {j} hangs from {p}");
        }
    }

    #[test]
    fn a_peak_is_put_back_in_the_picture() {
        let mut map = vec![0.0; DOWN * ACROSS];
        map[0] = 0.9;
        // The top left of the map is the top left of the narrow crop.
        let [x, y, sure] = peak(&map, [100.0, 200.0, 80.0]);
        assert!(
            (x - 70.0).abs() < 1e-4 && (y - 160.0).abs() < 1e-4,
            "{x} {y}"
        );
        assert_eq!(sure, 0.9);
        let mut map = vec![0.0; DOWN * ACROSS];
        map[10 * ACROSS + 20] = 0.9;
        map[10 * ACROSS + 21] = 0.5;
        let [x, ..] = peak(&map, [0.0, 0.0, 1.0]);
        assert!((x - (20.25 / 47.0 - 0.5) * 0.75).abs() < 1e-6);
    }

    #[test]
    fn a_long_stretch_is_weighed_in_windows() {
        let n = 300;
        let seen = near(n);
        let row = |i: usize| {
            let r = &seen[i * n..(i + 1) * n];
            let first = r.iter().position(|&v| v > 0.5).unwrap();
            (first, r.iter().filter(|&&v| v > 0.5).count())
        };
        assert_eq!(row(0), (0, 120));
        assert_eq!(row(150), (90, 120));
        assert_eq!(row(299), (180, 120));
        assert!(near(50).iter().all(|&v| v == 1.0));
    }
}
