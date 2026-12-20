//! Body, feet and hands in three dimensions, one person at a time: RTMW3D,
//! which names 133 points (COCO-WholeBody) and puts each at a depth relative to
//! the hips.

use std::path::Path;

use anyhow::{Result, bail};
use ort::session::Session;

use crate::manifest::ModelSpec;
use crate::pose::{Crop, crop_for, sample};
use crate::runtime::{Runtime, run};

pub const JOINTS: usize = 133;

/// Each joint as `[x, y, z, score]`: `x` and `y` fractions of the picture, `z`
/// metres further from the camera than the hips, as the model reads it.
pub type Pose3d = [[f32; 4]; JOINTS];

/// The model's depth bins cover this many metres either side of the hips.
const Z_RANGE: f32 = 2.174_486_9;

pub struct Pose3dModel {
    session: Session,
    outputs: [String; 3],
    width: u32,
    height: u32,
}

impl Pose3dModel {
    pub fn open(spec: &ModelSpec, models_dir: &Path, runtime: &Runtime) -> Result<Pose3dModel> {
        if spec.kind != "rtmw3d" {
            bail!(
                "don't know how to run a 3D pose model of kind {}",
                spec.kind
            );
        }
        let session = runtime.load(&spec.verified_path(models_dir)?)?;
        let names: Vec<String> = session
            .outputs()
            .iter()
            .map(|o| o.name().to_string())
            .collect();
        let Ok(outputs) = <[String; 3]>::try_from(names) else {
            bail!("the 3D pose model should have three outputs: across, down and depth");
        };
        let [width, height] = spec.input.unwrap_or([288, 384]);
        Ok(Pose3dModel {
            session,
            outputs,
            width,
            height,
        })
    }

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

    /// The pose in one prepared crop. The file takes one person at a time.
    pub fn estimate(&mut self, crop: Crop, input: &[f32], (w, h): (u32, u32)) -> Result<Pose3d> {
        let (width, height) = (self.width as usize, self.height as usize);
        if input.len() != 3 * width * height {
            bail!(
                "one crop is {} values, not {}",
                3 * width * height,
                input.len()
            );
        }
        let names: Vec<&str> = self.outputs.iter().map(String::as_str).collect();
        let out = run(&mut self.session, &[1, 3, height, width], input, &names)?;
        // Positions across and down at twice the input's resolution; depth in
        // as many bins as across.
        out[0].expect(&[1, JOINTS, width * 2])?;
        out[1].expect(&[1, JOINTS, height * 2])?;
        out[2].expect(&[1, JOINTS, width * 2])?;
        let best = |row: &[f32]| {
            row.iter()
                .copied()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0))
        };
        let mut pose = [[0.0; 4]; JOINTS];
        for (j, joint) in pose.iter_mut().enumerate() {
            let (x, across) = best(&out[0].data[j * width * 2..(j + 1) * width * 2]);
            let (y, down) = best(&out[1].data[j * height * 2..(j + 1) * height * 2]);
            let (z, _) = best(&out[2].data[j * width * 2..(j + 1) * width * 2]);
            let px = crop.left + x as f32 / 2.0 / width as f32 * crop.width;
            let py = crop.top + y as f32 / 2.0 / height as f32 * crop.height;
            // As the model was trained to be read: half the bins is level with the hips.
            let depth = (z as f32 / 2.0 / (width as f32 / 2.0) - 1.0) * Z_RANGE;
            *joint = [
                px / w as f32,
                py / h as f32,
                depth,
                across.min(down).clamp(0.0, 1.0),
            ];
        }
        Ok(pose)
    }
}
