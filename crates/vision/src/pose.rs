//! The pose of one person at a time: RTMPose, which names 26 points on the body
//! (Halpe26: the 17 of COCO, then head, neck, hips and three points a foot).

use std::path::Path;

use anyhow::{Result, bail};
use ort::session::Session;

use crate::manifest::ModelSpec;
use crate::runtime::{Runtime, run};

pub const JOINTS: usize = 26;

/// Each joint as `[x, y, score]`, with `x` and `y` fractions of the picture.
pub type Pose = [[f32; 3]; JOINTS];

/// Crops handed to the model at once. Always this many, so that a graphics
/// driver sees one shape.
pub const BATCH: usize = 16;

const MEAN: [f32; 3] = [123.675, 116.28, 103.53];
const STD: [f32; 3] = [58.395, 57.12, 57.375];
/// How much wider and taller than the person's box the crop is.
const PADDING: f32 = 1.25;

/// The part of a picture one crop shows, in pixels. It may reach past the edges.
#[derive(Clone, Copy, Debug)]
pub struct Crop {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

pub struct PoseModel {
    session: Session,
    width: u32,
    height: u32,
}

impl PoseModel {
    pub fn open(spec: &ModelSpec, models_dir: &Path, runtime: &Runtime) -> Result<PoseModel> {
        if spec.kind != "rtmpose" {
            bail!("don't know how to run a pose model of kind {}", spec.kind);
        }
        let session = runtime.load(&spec.verified_path(models_dir)?)?;
        let [width, height] = spec.input.unwrap_or([288, 384]);
        Ok(PoseModel {
            session,
            width,
            height,
        })
    }

    /// The crop for a person's box `[x1, y1, x2, y2]`, given in fractions of a
    /// picture of this size: the box grown to the model's shape and padded.
    pub fn crop(&self, bbox: [f32; 4], (w, h): (u32, u32)) -> Crop {
        crop_for(bbox, (w, h), self.width as f32 / self.height as f32)
    }

    /// Cuts `crop` from an RGB picture and appends it as the model takes it.
    pub fn prepare(&self, rgb: &[u8], (w, h): (u32, u32), crop: Crop, input: &mut Vec<f32>) {
        sample(rgb, (w as usize, h as usize), crop, (self.width as usize, self.height as usize), input);
    }

    /// Floats one prepared crop takes.
    pub fn crop_len(&self) -> usize {
        3 * self.width as usize * self.height as usize
    }

    /// The poses in up to `BATCH` prepared crops, in order.
    pub fn estimate(&mut self, crops: &[Crop], input: &mut Vec<f32>, (w, h): (u32, u32)) -> Result<Vec<Pose>> {
        let n = crops.len();
        if n == 0 {
            return Ok(Vec::new());
        }
        if n > BATCH || input.len() != n * self.crop_len() {
            bail!("{n} crops and {} values don't match", input.len());
        }
        input.resize(BATCH * self.crop_len(), 0.0);
        let (width, height) = (self.width as usize, self.height as usize);
        let out = run(
            &mut self.session,
            &[BATCH, 3, height, width],
            input,
            &["simcc_x", "simcc_y"],
        )?;
        input.clear();
        // Positions are read along each axis at twice the input's resolution.
        out[0].expect(&[BATCH, JOINTS, width * 2])?;
        out[1].expect(&[BATCH, JOINTS, height * 2])?;
        let best = |row: &[f32]| {
            row.iter()
                .copied()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0))
        };
        Ok(crops
            .iter()
            .enumerate()
            .map(|(i, crop)| {
                let mut pose = [[0.0; 3]; JOINTS];
                for (j, joint) in pose.iter_mut().enumerate() {
                    let at = (i * JOINTS + j) * width * 2;
                    let (x, across) = best(&out[0].data[at..at + width * 2]);
                    let at = (i * JOINTS + j) * height * 2;
                    let (y, down) = best(&out[1].data[at..at + height * 2]);
                    let px = crop.left + x as f32 / 2.0 / width as f32 * crop.width;
                    let py = crop.top + y as f32 / 2.0 / height as f32 * crop.height;
                    *joint = [px / w as f32, py / h as f32, across.min(down).clamp(0.0, 1.0)];
                }
                pose
            })
            .collect())
    }
}

pub(crate) fn crop_for([x1, y1, x2, y2]: [f32; 4], (w, h): (u32, u32), shape: f32) -> Crop {
    let (w, h) = (w as f32, h as f32);
    let (cx, cy) = ((x1 + x2) / 2.0 * w, (y1 + y2) / 2.0 * h);
    let (mut bw, mut bh) = (((x2 - x1) * w).max(1.0), ((y2 - y1) * h).max(1.0));
    if bw > shape * bh {
        bh = bw / shape;
    } else {
        bw = bh * shape;
    }
    let (bw, bh) = (bw * PADDING, bh * PADDING);
    Crop {
        left: cx - bw / 2.0,
        top: cy - bh / 2.0,
        width: bw,
        height: bh,
    }
}

/// Resamples the crop to `tw` x `th` as OpenCV's `warpAffine` would, black
/// outside the picture, and appends it planar and normalised.
pub(crate) fn sample(rgb: &[u8], (w, h): (usize, usize), crop: Crop, (tw, th): (usize, usize), out: &mut Vec<f32>) {
    // Where each column and row samples the source, and how far between pixels.
    let axis = |n: usize, start: f32, span: f32, size: usize| -> Vec<(isize, f32)> {
        (0..n)
            .map(|i| {
                let p = start + i as f32 * span / n as f32;
                let low = p.floor();
                (low as isize, p - low)
            })
            .map(|(low, f)| (low.clamp(-2, size as isize + 1), f))
            .collect()
    };
    let columns = axis(tw, crop.left, crop.width, w);
    let rows = axis(th, crop.top, crop.height, h);
    let at = out.len();
    out.resize(at + 3 * tw * th, 0.0);
    let pixel = |x: isize, y: isize, c: usize| -> f32 {
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            0.0
        } else {
            f32::from(rgb[(y as usize * w + x as usize) * 3 + c])
        }
    };
    for c in 0..3 {
        let plane = &mut out[at + c * tw * th..at + (c + 1) * tw * th];
        for (v, &(y, fy)) in rows.iter().enumerate() {
            for (u, &(x, fx)) in columns.iter().enumerate() {
                let top = pixel(x, y, c) * (1.0 - fx) + pixel(x + 1, y, c) * fx;
                let bottom = pixel(x, y + 1, c) * (1.0 - fx) + pixel(x + 1, y + 1, c) * fx;
                let value = top * (1.0 - fy) + bottom * fy;
                plane[v * tw + u] = (value - MEAN[c]) / STD[c];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_takes_the_model_shape_around_the_box() {
        // A wide box in a 1000 x 500 picture, for a model 3 wide to 4 high.
        let c = crop_for([0.4, 0.4, 0.6, 0.6], (1000, 500), 0.75);
        assert!((c.width - 250.0).abs() < 0.01, "{c:?}");
        assert!((c.height - 250.0 / 0.75).abs() < 0.01);
        assert!((c.left + c.width / 2.0 - 500.0).abs() < 0.01);
        assert!((c.top + c.height / 2.0 - 250.0).abs() < 0.01);
    }

    #[test]
    fn sampling_reads_the_picture_and_is_black_outside_it() {
        // One white pixel row of two, sampled from half a pixel to the left of it.
        let rgb = [255u8; 6];
        let mut out = Vec::new();
        sample(&rgb, (2, 1), Crop { left: -2.0, top: 0.0, width: 4.0, height: 1.0 }, (4, 1), &mut out);
        let value = |v: u8, c: usize| (f32::from(v) - MEAN[c]) / STD[c];
        assert_eq!(out[0], value(0, 0));
        assert_eq!(out[2], value(255, 0));
        assert_eq!(out.len(), 3 * 4);
    }
}
