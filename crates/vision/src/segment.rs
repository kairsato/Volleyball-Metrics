//! What each part of a picture is: UperNet trained on the 150 kinds of thing in
//! ADE20K, summed into the few groups a caller cares about.

use std::path::Path;

use anyhow::{Result, bail};
use fast_image_resize as fr;
use ort::session::Session;

use crate::manifest::ModelSpec;
use crate::runtime::{Runtime, run};

/// The kinds of thing the model knows, numbered as ADE20K does.
pub const CLASSES: usize = 150;
/// The square the picture is scaled to.
const SIDE: u32 = 512;
/// The cells each way of the grid the model answers on.
pub const GRID: usize = 128;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

pub struct Segmenter {
    session: Session,
}

impl Segmenter {
    pub fn open(spec: &ModelSpec, models_dir: &Path, runtime: &Runtime) -> Result<Segmenter> {
        if spec.kind != "upernet" {
            bail!(
                "don't know how to run a segmentation model of kind {}",
                spec.kind
            );
        }
        Ok(Segmenter {
            session: runtime.load(&spec.verified_path(models_dir)?)?,
        })
    }

    /// How likely each cell of a `GRID` x `GRID` grid over a square picture,
    /// `side` pixels each way, is to be in each of `groups` groups, `group`
    /// naming a kind of thing's group. Group by group, row by row.
    pub fn groups(
        &mut self,
        rgb: &[u8],
        side: u32,
        groups: usize,
        group: impl Fn(usize) -> usize,
    ) -> Result<Vec<f32>> {
        if rgb.len() != side as usize * side as usize * 3 {
            bail!(
                "a {side}x{side} picture should be {} bytes",
                side as usize * side as usize * 3
            );
        }
        let from = fr::images::ImageRef::new(side, side, rgb, fr::PixelType::U8x3)?;
        let mut to = fr::images::Image::new(SIDE, SIDE, fr::PixelType::U8x3);
        let options = fr::ResizeOptions::new()
            .resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom));
        fr::Resizer::new().resize(&from, &mut to, &options)?;
        let small = to.into_vec();
        let n = SIDE as usize * SIDE as usize;
        let mut input = vec![0.0f32; 3 * n];
        for (i, pixel) in small.as_chunks::<3>().0.iter().enumerate() {
            for c in 0..3 {
                input[c * n + i] = (f32::from(pixel[c]) / 255.0 - MEAN[c]) / STD[c];
            }
        }
        let mut out = run(
            &mut self.session,
            &[1, 3, SIDE as usize, SIDE as usize],
            &input,
            &["logits"],
        )?;
        let out = out.remove(0);
        out.expect(&[1, CLASSES, GRID, GRID])?;
        Ok(grouped(&out.data, GRID * GRID, groups, group))
    }
}

/// Turns logits, one plane a class, into the chance of each group.
fn grouped(
    logits: &[f32],
    cells: usize,
    groups: usize,
    group: impl Fn(usize) -> usize,
) -> Vec<f32> {
    let classes = logits.len() / cells;
    let of: Vec<usize> = (0..classes).map(group).collect();
    let mut out = vec![0.0f32; groups * cells];
    for cell in 0..cells {
        let at = |c: usize| logits[c * cells + cell];
        let most = (0..classes).map(at).fold(f32::NEG_INFINITY, f32::max);
        let mut sum = 0.0;
        let mut own = vec![0.0f32; groups];
        for c in 0..classes {
            let p = (at(c) - most).exp();
            sum += p;
            own[of[c]] += p;
        }
        for (g, p) in own.iter().enumerate() {
            out[g * cells + cell] = p / sum;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_add_up_into_their_groups() {
        // Two cells, three classes; classes 1 and 2 are one group.
        let logits = [2.0, 0.0, 0.0, 1.0, 0.0, 1.0];
        let p = grouped(&logits, 2, 2, |c| usize::from(c > 0));
        assert!((p[0] + p[2] - 1.0).abs() < 1e-6 && (p[1] + p[3] - 1.0).abs() < 1e-6);
        assert!(p[0] > 0.7, "{p:?}");
        assert!(p[3] > 0.8, "{p:?}");
    }
}
