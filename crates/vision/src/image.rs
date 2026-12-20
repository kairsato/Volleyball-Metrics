//! Turning pictures into model inputs.

use anyhow::Result;
use fast_image_resize as fr;

#[derive(Clone, Copy)]
pub enum Filter {
    /// Matches OpenCV `INTER_LINEAR`, which does not anti-alias.
    Linear,
    /// Matches OpenCV `INTER_AREA` when shrinking.
    Area,
}

pub fn resize(
    src: &[u8],
    sw: u32,
    sh: u32,
    dw: u32,
    dh: u32,
    channels: u8,
    filter: Filter,
) -> Result<Vec<u8>> {
    if (sw, sh) == (dw, dh) {
        return Ok(src.to_vec());
    }
    let kind = if channels == 1 {
        fr::PixelType::U8
    } else {
        fr::PixelType::U8x3
    };
    let from = fr::images::ImageRef::new(sw, sh, src, kind)?;
    let mut to = fr::images::Image::new(dw, dh, kind);
    let alg = match filter {
        Filter::Linear => fr::ResizeAlg::Interpolation(fr::FilterType::Bilinear),
        Filter::Area => fr::ResizeAlg::Convolution(fr::FilterType::Box),
    };
    fr::Resizer::new().resize(&from, &mut to, &fr::ResizeOptions::new().resize_alg(alg))?;
    Ok(to.into_vec())
}

/// Shrinks as OpenCV's `warpAffine` does with a plain scale: output pixel `x`
/// samples the source at exactly `x * sw / dw`, without the half-pixel offset a
/// resize applies. Models trained on warped pictures notice the difference.
pub fn warp_scale(rgb: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    let at = |i: usize, src: usize, dst: usize| {
        let p = i as f32 * src as f32 / dst as f32;
        let lo = (p as usize).min(src - 1);
        (lo, (lo + 1).min(src - 1), p - lo as f32)
    };
    let columns: Vec<_> = (0..dw).map(|x| at(x, sw, dw)).collect();
    let mut out = Vec::with_capacity(dw * dh * 3);
    for y in 0..dh {
        let (y0, y1, fy) = at(y, sh, dh);
        for &(x0, x1, fx) in &columns {
            for c in 0..3 {
                let p = |x: usize, y: usize| rgb[(y * sw + x) * 3 + c] as f32;
                let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * fx;
                let bottom = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * fx;
                out.push((top + (bottom - top) * fy).round() as u8);
            }
        }
    }
    out
}

/// OpenCV's RGB to grey weights.
pub fn grey(rgb: &[u8]) -> Vec<u8> {
    rgb.as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            ((p[0] as u32 * 4899 + p[1] as u32 * 9617 + p[2] as u32 * 1868 + 8192) >> 14) as u8
        })
        .collect()
}

/// Interleaved RGB bytes to planar floats, with `value = (byte / 255 - mean) / std`.
pub fn planar(rgb: &[u8], mean: [f32; 3], std: [f32; 3], out: &mut Vec<f32>) {
    for c in 0..3 {
        out.extend(
            rgb.as_chunks::<3>()
                .0
                .iter()
                .map(|p| (p[c] as f32 / 255.0 - mean[c]) / std[c]),
        );
    }
}

/// How a picture was fitted into a model's input while keeping its shape.
#[derive(Clone, Copy, Debug)]
pub struct Letterbox {
    scale: f32,
    pad_x: f32,
    pad_y: f32,
    sw: f32,
    sh: f32,
}

impl Letterbox {
    /// Converts a point in model-input pixels to fractions of the source frame.
    pub fn to_source(&self, x: f32, y: f32) -> (f32, f32) {
        (
            (x - self.pad_x) / self.scale / self.sw,
            (y - self.pad_y) / self.scale / self.sh,
        )
    }
}

/// Fits RGB `src` inside `dw` x `dh` with grey (114) borders, as Ultralytics does.
pub fn letterbox(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Result<(Vec<u8>, Letterbox)> {
    let scale = (dw as f32 / sw as f32).min(dh as f32 / sh as f32);
    let (nw, nh) = (
        (sw as f32 * scale).round() as u32,
        (sh as f32 * scale).round() as u32,
    );
    let small = resize(src, sw, sh, nw, nh, 3, Filter::Linear)?;
    let (px, py) = ((dw - nw) / 2, (dh - nh) / 2);
    let mut out = vec![114u8; (dw * dh * 3) as usize];
    for row in 0..nh {
        let from = (row * nw * 3) as usize;
        let to = (((row + py) * dw + px) * 3) as usize;
        out[to..to + (nw * 3) as usize].copy_from_slice(&small[from..from + (nw * 3) as usize]);
    }
    Ok((
        out,
        Letterbox {
            scale,
            pad_x: px as f32,
            pad_y: py as f32,
            sw: sw as f32,
            sh: sh as f32,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_matches_opencv_weights() {
        assert_eq!(
            grey(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]),
            vec![76, 150, 29, 255]
        );
    }

    #[test]
    fn warp_samples_from_the_corner() {
        // Four pixels to two: a warp takes pixels 0 and 2, a resize would blend.
        let src: Vec<u8> = [0u8, 40, 80, 120].iter().flat_map(|&v| [v, v, v]).collect();
        assert_eq!(warp_scale(&src, 4, 1, 2, 1), vec![0, 0, 0, 80, 80, 80]);
    }

    #[test]
    fn letterbox_maps_back_to_the_source() {
        let src = vec![0u8; 192 * 108 * 3];
        let (out, lb) = letterbox(&src, 192, 108, 96, 64).unwrap();
        assert_eq!(out.len(), 96 * 64 * 3);
        assert_eq!(out[0], 114);
        let (x, y) = lb.to_source(48.0, 32.0);
        assert!((x - 0.5).abs() < 0.01 && (y - 0.5).abs() < 0.01);
    }
}
