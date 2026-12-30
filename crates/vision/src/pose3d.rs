//! Body, feet and hands of a person in three dimensions: RTMW3D,
//! which names 133 points (COCO-WholeBody) and puts each at a depth relative to
//! the hips.

use std::path::Path;

use anyhow::{Context, Result, bail};
use ort::session::Session;

use crate::manifest::ModelSpec;
use crate::pose::{Crop, crop_for, sample};
use crate::runtime::{Output, Runtime, run};

pub const JOINTS: usize = 133;

/// Each joint as `[x, y, z, score]`: `x` and `y` fractions of the picture, `z`
/// metres further from the camera than the hips, as the model reads it.
pub type Pose3d = [[f32; 4]; JOINTS];

/// The model's depth bins cover this many metres either side of the hips.
const Z_RANGE: f32 = 2.174_486_9;

pub struct Pose3dModel {
    session: Session,
    outputs: [String; 3],
    cutter: Cutter,
    together: usize,
}

/// Cuts people out of pictures as the model takes them, apart from it so that
/// some can be cut out while it reads others.
#[derive(Clone, Copy)]
pub struct Cutter {
    width: u32,
    height: u32,
}

impl Cutter {
    /// The crop for a person's box `[x1, y1, x2, y2]`, given in fractions of a
    /// picture of this size.
    pub fn crop(&self, bbox: [f32; 4], size: (u32, u32)) -> Crop {
        crop_for(bbox, size, self.width as f32 / self.height as f32)
    }

    /// Cuts `crop` from an RGB picture and appends it as the model takes it.
    pub fn prepare(&self, rgb: &[u8], (w, h): (u32, u32), crop: Crop, input: &mut Vec<f32>) {
        sample(
            rgb,
            (w as usize, h as usize),
            crop,
            (self.width as usize, self.height as usize),
            input,
        );
    }
}

impl Pose3dModel {
    /// `together` is how many people will be read at once. A graphics card reads
    /// many in little more time than one.
    pub fn open(
        spec: &ModelSpec,
        models_dir: &Path,
        runtime: &Runtime,
        together: usize,
    ) -> Result<Pose3dModel> {
        if spec.kind != "rtmw3d" {
            bail!(
                "don't know how to run a 3D pose model of kind {}",
                spec.kind
            );
        }
        let [width, height] = spec.input.unwrap_or([288, 384]);
        let path = spec.verified_path(models_dir)?;
        let mut together = together.clamp(1, MOST);
        let session = if together == 1 {
            runtime.load(&path)?
        } else {
            let mut file = std::fs::read(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            if !widen(&mut file, together, width, height) {
                together = 1;
            }
            runtime.load_read(&path, &file)?
        };
        let names: Vec<String> = session
            .outputs()
            .iter()
            .map(|o| o.name().to_string())
            .collect();
        let Ok(outputs) = <[String; 3]>::try_from(names) else {
            bail!("the 3D pose model should have three outputs: across, down and depth");
        };
        Ok(Pose3dModel {
            session,
            outputs,
            cutter: Cutter { width, height },
            together,
        })
    }

    /// How many people are read at once.
    pub fn together(&self) -> usize {
        self.together
    }

    /// Cuts people out as this takes them.
    pub fn cutter(&self) -> Cutter {
        self.cutter
    }

    /// The poses in crops prepared one after another in `input`, at most
    /// `together` of them.
    pub fn estimate(
        &mut self,
        crops: &[Crop],
        input: &mut Vec<f32>,
        (w, h): (u32, u32),
    ) -> Result<Vec<Pose3d>> {
        let (width, height) = (self.cutter.width as usize, self.cutter.height as usize);
        let n = self.together;
        let one = 3 * width * height;
        if crops.len() > n || input.len() != one * crops.len() {
            bail!(
                "{} crops in {} values, and {n} of {one} are the most",
                crops.len(),
                input.len()
            );
        }
        if crops.is_empty() {
            return Ok(Vec::new());
        }
        // Always as many, as the model was opened for.
        input.resize(one * n, 0.0);
        let names: Vec<&str> = self.outputs.iter().map(String::as_str).collect();
        let out = run(&mut self.session, &[n, 3, height, width], input, &names)?;
        // Positions across and down at twice the input's resolution; depth in
        // as many bins as across.
        out[0].expect(&[n, JOINTS, width * 2])?;
        out[1].expect(&[n, JOINTS, height * 2])?;
        out[2].expect(&[n, JOINTS, width * 2])?;
        let best = |out: &Output, row: usize, bins: usize| {
            out.data[row * bins..(row + 1) * bins]
                .iter()
                .copied()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0))
        };
        let read = |(i, crop): (usize, &Crop)| {
            std::array::from_fn(|j| {
                let row = i * JOINTS + j;
                let (x, across) = best(&out[0], row, width * 2);
                let (y, down) = best(&out[1], row, height * 2);
                let (z, _) = best(&out[2], row, width * 2);
                let px = crop.left + x as f32 / 2.0 / width as f32 * crop.width;
                let py = crop.top + y as f32 / 2.0 / height as f32 * crop.height;
                // As the model was trained to be read: half the bins is level with the hips.
                let depth = (z as f32 / 2.0 / (width as f32 / 2.0) - 1.0) * Z_RANGE;
                [
                    px / w as f32,
                    py / h as f32,
                    depth,
                    across.min(down).clamp(0.0, 1.0),
                ]
            })
        };
        Ok(crops.iter().enumerate().map(read).collect())
    }
}

/// The most people read at once: their number is one byte in the file.
const MOST: usize = 127;

/// Makes the model in `file` take `n` people at once. It was saved to take one,
/// though nothing in it depends on that but the sizes given for what goes in and
/// comes out. Leaves the file be, and says so, unless it finds just those.
fn widen(file: &mut [u8], n: usize, width: u32, height: u32) -> bool {
    // In the file a size is a tag, its length, a tag, and the number.
    let sizes = |all: &[u32]| {
        let mut out = Vec::new();
        for &size in all {
            let mut number = Vec::new();
            let mut left = size;
            while left > 127 {
                number.push(left as u8 | 128);
                left >>= 7;
            }
            number.push(left as u8);
            out.extend([10, number.len() as u8 + 1, 8]);
            out.extend(number);
        }
        out
    };
    let joints = JOINTS as u32;
    // The weights come first and the sizes at the end, whatever is in between.
    let from = file.len().saturating_sub(4096);
    let mut at = Vec::new();
    for (shape, times) in [
        (sizes(&[1, 3, height, width]), 1),
        (sizes(&[1, joints, width * 2]), 2),
        (sizes(&[1, joints, height * 2]), 1),
    ] {
        let found: Vec<usize> = file[from..]
            .windows(shape.len())
            .enumerate()
            .filter(|(_, w)| *w == shape)
            .map(|(i, _)| from + i)
            .collect();
        if found.len() != times {
            return false;
        }
        at.extend(found);
    }
    for i in at {
        file[i + 3] = n as u8;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_for_one_is_made_to_take_more() {
        let input = [10, 2, 8, 1, 10, 2, 8, 3, 10, 3, 8, 128, 3, 10, 3, 8, 160, 2];
        let across = [10, 2, 8, 1, 10, 3, 8, 133, 1, 10, 3, 8, 192, 4];
        let down = [10, 2, 8, 1, 10, 3, 8, 133, 1, 10, 3, 8, 128, 6];
        let mut file = [&input[..], &[7; 5], &across, &[7; 3], &down, &across].concat();
        let was = file.clone();
        assert!(widen(&mut file, 16, 288, 384));
        let changed: Vec<usize> = (0..file.len()).filter(|&i| file[i] != was[i]).collect();
        assert_eq!(changed, vec![3, 26, 43, 57]);
        assert!(changed.iter().all(|&i| file[i] == 16));
        // Not the sizes expected: left be.
        let mut other = input.to_vec();
        assert!(!widen(&mut other, 16, 288, 384));
        assert_eq!(other, input);
    }
}
