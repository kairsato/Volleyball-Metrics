//! How far things are, from one picture: Depth Anything V2. It gives inverse
//! depth up to an unknown scale and shift, which whoever knows some true
//! distances in the picture can fit.

use std::path::Path;

use anyhow::{Result, bail};
use fast_image_resize as fr;
use ort::session::Session;

use crate::manifest::ModelSpec;
use crate::runtime::{Runtime, run};

/// The rows the picture is scaled to; the columns follow, in whole patches.
const ROWS: u32 = 518;
const PATCH: u32 = 14;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

pub struct DepthModel {
    session: Session,
}

/// Inverse depth on a grid over the whole picture, larger nearer.
pub struct Disparity {
    pub width: usize,
    pub height: usize,
    pub values: Vec<f32>,
}

impl DepthModel {
    pub fn open(spec: &ModelSpec, models_dir: &Path, runtime: &Runtime) -> Result<DepthModel> {
        if spec.kind != "depth-anything" {
            bail!("don't know how to run a depth model of kind {}", spec.kind);
        }
        Ok(DepthModel {
            session: runtime.load(&spec.verified_path(models_dir)?)?,
        })
    }

    pub fn estimate(&mut self, rgb: &[u8], (w, h): (u32, u32)) -> Result<Disparity> {
        if rgb.len() != w as usize * h as usize * 3 {
            bail!(
                "a {w}x{h} picture should be {} bytes",
                w as usize * h as usize * 3
            );
        }
        let width = PATCH
            * ((w as f64 * f64::from(ROWS) / f64::from(h) / f64::from(PATCH)).round() as u32)
                .max(1);
        let from = fr::images::ImageRef::new(w, h, rgb, fr::PixelType::U8x3)?;
        let mut to = fr::images::Image::new(width, ROWS, fr::PixelType::U8x3);
        let options = fr::ResizeOptions::new()
            .resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom));
        fr::Resizer::new().resize(&from, &mut to, &options)?;
        let small = to.into_vec();
        let n = width as usize * ROWS as usize;
        let mut input = vec![0.0f32; 3 * n];
        for (i, pixel) in small.as_chunks::<3>().0.iter().enumerate() {
            for c in 0..3 {
                input[c * n + i] = (f32::from(pixel[c]) / 255.0 - MEAN[c]) / STD[c];
            }
        }
        let mut out = run(
            &mut self.session,
            &[1, 3, ROWS as usize, width as usize],
            &input,
            &["predicted_depth"],
        )?;
        let out = out.remove(0);
        out.expect(&[1, ROWS as usize, width as usize])?;
        Ok(Disparity {
            width: width as usize,
            height: ROWS as usize,
            values: out.data,
        })
    }
}
