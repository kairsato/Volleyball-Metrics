//! Ball detectors. Each returns one optional detection for every frame given.

use anyhow::{Result, bail};
use ort::session::Session;
use vball_core::ball::Det;

use crate::image::{Filter, grey, planar, resize, warp_scale};
use crate::manifest::ModelSpec;
use crate::runtime::{Runtime, run};

pub trait BallModel: Send {
    /// `frames` are consecutive RGB pictures of `width` x `height`.
    fn detect(&mut self, frames: &[&[u8]], width: u32, height: u32) -> Result<Vec<Option<Det>>>;
}

/// Splits `n` frames into model-sized blocks. Each entry is the frame numbers to
/// feed in and how many of the trailing outputs are new. The last block reaches
/// back over earlier frames instead of inventing new ones.
pub fn blocks(n: usize, len: usize) -> Vec<(Vec<usize>, usize)> {
    let mut out = Vec::new();
    let mut done = 0;
    while done < n {
        let new = len.min(n - done);
        let end = done + new;
        let start = end.saturating_sub(len);
        let mut idx: Vec<usize> = (start..end).collect();
        while idx.len() < len {
            idx.insert(0, 0);
        }
        out.push((idx, new));
        done = end;
    }
    out
}

/// Runs a fixed-length sequence model over all frames.
fn sequence(
    n: usize,
    len: usize,
    mut block: impl FnMut(&[usize]) -> Result<Vec<Option<Det>>>,
) -> Result<Vec<Option<Det>>> {
    let mut out = Vec::with_capacity(n);
    for (idx, new) in blocks(n, len) {
        let got = block(&idx)?;
        if got.len() != len {
            bail!("model gave {} results for {len} frames", got.len());
        }
        out.extend_from_slice(&got[len - new..]);
    }
    Ok(out)
}

/// Grey, resized frames as floats, one vector a frame.
fn grey_inputs(frames: &[&[u8]], w: u32, h: u32, tw: u32, th: u32) -> Result<Vec<Vec<f32>>> {
    frames
        .iter()
        .map(|f| {
            let small = resize(&grey(f), w, h, tw, th, 1, Filter::Linear)?;
            Ok(small.into_iter().map(|v| v as f32 / 255.0).collect())
        })
        .collect()
}

fn stack(inputs: &[Vec<f32>], idx: &[usize]) -> Vec<f32> {
    idx.iter()
        .flat_map(|&i| inputs[i].iter().copied())
        .collect()
}

/// A detection at the best cell of a `[conf, x_offset, y_offset, ...]` grid.
fn best_cell(planes: &[f32], rows: usize, cols: usize, threshold: f32) -> Option<Det> {
    let cells = rows * cols;
    let (at, &conf) = planes[..cells]
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    (conf >= threshold).then(|| Det {
        x: (((at % cols) as f32 + planes[cells + at]) / cols as f32).clamp(0.0, 1.0),
        y: (((at / cols) as f32 + planes[2 * cells + at]) / rows as f32).clamp(0.0, 1.0),
        score: conf,
    })
}

/// A connected region of a heatmap above the threshold.
pub struct Blob {
    pub x: f32,
    pub y: f32,
    pub peak: f32,
    pub weight: f32,
    pub area: usize,
    pub wide: usize,
    pub tall: usize,
}

/// Regions of `map` above `threshold`, joined across all eight neighbours.
/// With `weighted`, centres are weighted by heat; otherwise by area.
pub fn blobs(
    map: &[f32],
    width: usize,
    height: usize,
    threshold: f32,
    weighted: bool,
) -> Vec<Blob> {
    let mut seen = vec![false; map.len()];
    let mut out = Vec::new();
    let mut todo = Vec::new();
    for first in 0..map.len() {
        if seen[first] || map[first] <= threshold {
            continue;
        }
        seen[first] = true;
        todo.push(first);
        let (mut sx, mut sy, mut sw, mut peak, mut area) = (0.0, 0.0, 0.0, 0.0f32, 0usize);
        let (mut x0, mut x1, mut y0, mut y1) = (width, 0, height, 0);
        while let Some(at) = todo.pop() {
            let (x, y) = (at % width, at / width);
            let w = if weighted { map[at] } else { 1.0 };
            sx += x as f32 * w;
            sy += y as f32 * w;
            sw += w;
            peak = peak.max(map[at]);
            area += 1;
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let n = ny * width + nx;
                    if !seen[n] && map[n] > threshold {
                        seen[n] = true;
                        todo.push(n);
                    }
                }
            }
        }
        out.push(Blob {
            x: sx / sw,
            y: sy / sw,
            peak,
            weight: sw,
            area,
            wide: x1 - x0 + 1,
            tall: y1 - y0 + 1,
        });
    }
    out
}

struct VballHeatmap {
    session: Session,
    width: u32,
    height: u32,
    len: usize,
    planes: usize,
    threshold: f32,
}

impl BallModel for VballHeatmap {
    fn detect(&mut self, frames: &[&[u8]], w: u32, h: u32) -> Result<Vec<Option<Det>>> {
        let (tw, th) = (self.width as usize, self.height as usize);
        let inputs = grey_inputs(frames, w, h, self.width, self.height)?;
        sequence(frames.len(), self.len, |idx| {
            let shape = [1, self.len, th, tw];
            let out = run(
                &mut self.session,
                &shape,
                &stack(&inputs, idx),
                &["heatmaps"],
            )?;
            out[0].expect(&[1, self.len * self.planes, th, tw])?;
            Ok(out[0].data[..self.len * tw * th]
                .chunks_exact(tw * th)
                .map(|map| {
                    // The reference takes the largest outline; a one-pixel-thin
                    // region has no area there and is ignored.
                    blobs(map, tw, th, self.threshold, false)
                        .into_iter()
                        .max_by_key(|b| b.area)
                        .filter(|b| b.wide >= 2 && b.tall >= 2)
                        .map(|b| Det {
                            x: b.x / tw as f32,
                            y: b.y / th as f32,
                            score: b.peak,
                        })
                })
                .collect())
        })
    }
}

struct VballGrid {
    session: Session,
    width: u32,
    height: u32,
    len: usize,
    planes: usize,
    rows: usize,
    cols: usize,
    threshold: f32,
}

impl BallModel for VballGrid {
    fn detect(&mut self, frames: &[&[u8]], w: u32, h: u32) -> Result<Vec<Option<Det>>> {
        let inputs = grey_inputs(frames, w, h, self.width, self.height)?;
        sequence(frames.len(), self.len, |idx| {
            let shape = [1, self.len, self.height as usize, self.width as usize];
            let out = run(&mut self.session, &shape, &stack(&inputs, idx), &["grid"])?;
            out[0].expect(&[1, self.len * self.planes, self.rows, self.cols])?;
            Ok(out[0]
                .data
                .chunks_exact(self.planes * self.rows * self.cols)
                .map(|p| best_cell(p, self.rows, self.cols, self.threshold))
                .collect())
        })
    }
}

struct Ravel {
    session: Session,
    threshold: f32,
}

impl BallModel for Ravel {
    fn detect(&mut self, frames: &[&[u8]], w: u32, h: u32) -> Result<Vec<Option<Det>>> {
        const LEN: usize = 9;
        const W: u32 = 640;
        const H: u32 = 360;
        let inputs = frames
            .iter()
            .map(|f| {
                let small = resize(f, w, h, W, H, 3, Filter::Area)?;
                let mut v = Vec::with_capacity(small.len());
                planar(&small, [0.0; 3], [1.0; 3], &mut v);
                Ok(v)
            })
            .collect::<Result<Vec<_>>>()?;
        sequence(frames.len(), LEN, |idx| {
            let shape = [1, LEN, 3, H as usize, W as usize];
            let out = run(
                &mut self.session,
                &shape,
                &stack(&inputs, idx),
                &["ball_grid"],
            )?;
            let s = &out[0].shape;
            if s.len() != 5 || s[..3] != [1, LEN, 3] {
                bail!("unexpected ball grid shape {s:?}");
            }
            let (rows, cols) = (s[3], s[4]);
            Ok(out[0]
                .data
                .chunks_exact(3 * rows * cols)
                .map(|p| best_cell(p, rows, cols, self.threshold))
                .collect())
        })
    }
}

struct Wasb {
    session: Session,
    threshold: f32,
}

impl BallModel for Wasb {
    fn detect(&mut self, frames: &[&[u8]], w: u32, h: u32) -> Result<Vec<Option<Det>>> {
        const LEN: usize = 3;
        const W: usize = 512;
        const H: usize = 288;
        if (w as f32 / h as f32 - 16.0 / 9.0).abs() > 0.02 {
            bail!("WASB is only set up here for 16:9 video, not {w}x{h}");
        }
        let inputs = frames
            .iter()
            .map(|f| {
                let small = warp_scale(f, w, h, W as u32, H as u32);
                let mut v = Vec::with_capacity(small.len());
                planar(&small, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225], &mut v);
                Ok(v)
            })
            .collect::<Result<Vec<_>>>()?;
        sequence(frames.len(), LEN, |idx| {
            let out = run(
                &mut self.session,
                &[1, 3 * LEN, H, W],
                &stack(&inputs, idx),
                &["heatmaps"],
            )?;
            out[0].expect(&[1, LEN, H, W])?;
            Ok(out[0]
                .data
                .as_chunks::<{ W * H }>()
                .0
                .iter()
                .map(|logits| {
                    let map: Vec<f32> = logits.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect();
                    blobs(&map, W, H, self.threshold, true)
                        .into_iter()
                        .max_by(|a, b| a.weight.total_cmp(&b.weight))
                        .map(|b| Det {
                            x: b.x / W as f32,
                            y: b.y / H as f32,
                            score: b.peak,
                        })
                })
                .collect())
        })
    }
}

/// A single-frame Ultralytics detector with a ball class.
struct Yolo {
    session: Session,
    width: u32,
    height: u32,
    threshold: f32,
}

impl BallModel for Yolo {
    fn detect(&mut self, frames: &[&[u8]], w: u32, h: u32) -> Result<Vec<Option<Det>>> {
        frames
            .iter()
            .map(|f| {
                let found = crate::players::yolo(
                    &mut self.session,
                    f,
                    w,
                    h,
                    self.width,
                    self.height,
                    self.threshold,
                )?;
                Ok(found
                    .into_iter()
                    .filter(|b| b.class == 0)
                    .max_by(|a, b| a.score.total_cmp(&b.score))
                    .map(|b| Det {
                        x: (b.x1 + b.x2) / 2.0,
                        y: (b.y1 + b.y2) / 2.0,
                        score: b.score,
                    }))
            })
            .collect()
    }
}

/// Opens the ball model a manifest entry describes.
pub fn open(
    spec: &ModelSpec,
    models_dir: &std::path::Path,
    runtime: &Runtime,
) -> Result<Box<dyn BallModel>> {
    let session = runtime.load(&spec.verified_path(models_dir)?)?;
    let threshold = spec.threshold;
    Ok(match spec.kind.as_str() {
        "vballnet-heatmap" => Box::new(VballHeatmap {
            session,
            width: 512,
            height: 288,
            len: 9,
            planes: 2,
            threshold,
        }),
        "vballnet-grid" => Box::new(VballGrid {
            session,
            width: 1024,
            height: 576,
            len: 9,
            planes: 4,
            rows: 36,
            cols: 64,
            threshold,
        }),
        "ravel" => Box::new(Ravel { session, threshold }),
        "wasb" => Box::new(Wasb { session, threshold }),
        "yolo-ball" => {
            let [width, height] = spec.input.unwrap_or([960, 544]);
            Box::new(Yolo {
                session,
                width,
                height,
                threshold,
            })
        }
        other => bail!("don't know how to run a ball model of kind {other}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_cover_every_frame_once() {
        let b = blocks(20, 9);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0], ((0..9).collect(), 9));
        assert_eq!(b[2], ((11..20).collect(), 2));
        assert_eq!(b.iter().map(|x| x.1).sum::<usize>(), 20);
        assert_eq!(blocks(2, 3), vec![(vec![0, 0, 1], 2)]);
    }

    #[test]
    fn blob_centre_and_size() {
        let mut map = vec![0.0; 100];
        for (x, y) in [(2, 3), (3, 3), (2, 4), (3, 4), (8, 8)] {
            map[y * 10 + x] = 0.9;
        }
        let mut found = blobs(&map, 10, 10, 0.5, true);
        found.sort_by_key(|b| b.area);
        assert_eq!(found.len(), 2);
        assert_eq!((found[1].x, found[1].y, found[1].area), (2.5, 3.5, 4));
    }

    #[test]
    fn grid_decode_reads_offsets() {
        // 2x3 grid; the best cell is row 1, column 2.
        let mut p = vec![0.0; 18];
        p[5] = 0.8;
        p[6 + 5] = 0.5;
        p[12 + 5] = 0.25;
        let d = best_cell(&p, 2, 3, 0.5).unwrap();
        assert!((d.x - 2.5 / 3.0).abs() < 1e-6 && (d.y - 1.25 / 2.0).abs() < 1e-6);
        assert!(best_cell(&p, 2, 3, 0.9).is_none());
    }
}
