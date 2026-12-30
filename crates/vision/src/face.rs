//! Knowing a person again: a description of their body and clothes, and one of
//! their face where it can be seen. Each is a list of numbers of length one;
//! the nearer two point the same way, the more alike the people are.

use std::path::Path;

use anyhow::{Result, bail};
use ort::session::Session;

use crate::image::{Filter, planar, resize};
use crate::manifest::Manifest;
use crate::runtime::{Runtime, run};

/// The models in the manifest this takes: one finds a face, one describes it,
/// one describes the whole person.
pub const FIND_MODEL: &str = "yunet-2023mar";
pub const FACE_MODEL: &str = "sface-2021dec";
pub const BODY_MODEL: &str = "osnet-ain-x1.0";
pub const MODELS: [&str; 3] = [FIND_MODEL, FACE_MODEL, BODY_MODEL];

pub const FACE: usize = 128;
pub const BODY: usize = 512;
/// People described at once. Always this many, so that a graphics driver sees
/// one shape; each is seen as they are and mirrored.
pub const BATCH: usize = 8;

const SQUARE: usize = 640;
/// A face less certain than this is often the back of a head or a shoulder.
const SURE: f32 = 0.75;
/// The share of a person's box, from the top, their face is looked for in.
const HEAD: f32 = 0.35;
/// Faces in a hall are 15 to 20 pixels high, fewer than the finder was taught on.
const ENLARGE: f32 = 3.0;
const ALIGNED: usize = 112;
/// Where the eyes, nose tip and mouth corners go in the picture that is described.
const POINTS: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// Part of a picture, RGB.
#[derive(Clone)]
pub struct Picture {
    pub rgb: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Picture {
    /// The part of an RGB picture inside `[x1, y1, x2, y2]`, given as fractions.
    pub fn cut(rgb: &[u8], (w, h): (usize, usize), [x1, y1, x2, y2]: [f32; 4]) -> Option<Picture> {
        let at = |v: f32, size: usize| (v.clamp(0.0, 1.0) * size as f32) as usize;
        let (left, right, top, bottom) = (at(x1, w), at(x2, w), at(y1, h), at(y2, h));
        if right < left + 8 || bottom < top + 16 {
            return None;
        }
        let mut out = Vec::with_capacity((right - left) * (bottom - top) * 3);
        for y in top..bottom {
            out.extend_from_slice(&rgb[(y * w + left) * 3..(y * w + right) * 3]);
        }
        Some(Picture { rgb: out, width: right - left, height: bottom - top })
    }
}

/// Makes a list of numbers of length one, or says it can't be.
pub fn unit(mut v: Vec<f32>) -> Option<Vec<f32>> {
    let length = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !length.is_finite() || length < 1e-6 {
        return None;
    }
    v.iter_mut().for_each(|x| *x /= length);
    Some(v)
}

/// How alike two descriptions are, up to 1.
pub fn alike(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Reads between pixels as OpenCV's bicubic resampling does.
fn cubic(t: f32) -> [f32; 4] {
    const A: f32 = -0.75;
    let near = |x: f32| ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0;
    let far = |x: f32| ((A * x - 5.0 * A) * x + 8.0 * A) * x - 4.0 * A;
    [far(1.0 + t), near(t), near(1.0 - t), far(2.0 - t)]
}

fn enlarge(from: &Picture, by: f32) -> Picture {
    let size = |n: usize| ((n as f32 * by).round() as usize).max(1);
    let (width, height) = (size(from.width), size(from.height));
    let axis = |n: usize, old: usize| -> Vec<([usize; 4], [f32; 4])> {
        (0..n)
            .map(|i| {
                let p = (i as f32 + 0.5) * old as f32 / n as f32 - 0.5;
                let low = p.floor();
                let at = |k: i64| (low as i64 + k).clamp(0, old as i64 - 1) as usize;
                ([at(-1), at(0), at(1), at(2)], cubic(p - low))
            })
            .collect()
    };
    let (columns, rows) = (axis(width, from.width), axis(height, from.height));
    // Along each row first, then down.
    let mut wide = vec![0f32; width * from.height * 3];
    for y in 0..from.height {
        for (x, (at, weight)) in columns.iter().enumerate() {
            for c in 0..3 {
                wide[(y * width + x) * 3 + c] =
                    (0..4).map(|k| weight[k] * f32::from(from.rgb[(y * from.width + at[k]) * 3 + c])).sum();
            }
        }
    }
    let mut rgb = vec![0u8; width * height * 3];
    for (y, (at, weight)) in rows.iter().enumerate() {
        for x in 0..width * 3 {
            let v: f32 = (0..4).map(|k| weight[k] * wide[at[k] * width * 3 + x]).sum();
            rgb[y * width * 3 + x] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    Picture { rgb, width, height }
}

/// The turn, size and shift `[a, b, c, d]` taking `from` closest to `to`:
/// x' = a x - b y + c, y' = b x + a y + d.
fn similarity(from: &[[f32; 2]; 5], to: &[[f32; 2]; 5]) -> Option<[f32; 4]> {
    let mean = |p: &[[f32; 2]; 5]| [0, 1].map(|k| p.iter().map(|q| q[k]).sum::<f32>() / 5.0);
    let (mf, mt) = (mean(from), mean(to));
    let (mut size, mut a, mut b) = (0.0, 0.0, 0.0);
    for (f, t) in from.iter().zip(to) {
        let (x, y, u, v) = (f[0] - mf[0], f[1] - mf[1], t[0] - mt[0], t[1] - mt[1]);
        size += x * x + y * y;
        a += x * u + y * v;
        b += x * v - y * u;
    }
    if size < 1e-3 {
        return None;
    }
    let (a, b) = (a / size, b / size);
    (a * a + b * b > 1e-6).then(|| [a, b, mt[0] - a * mf[0] + b * mf[1], mt[1] - b * mf[0] - a * mf[1]])
}

/// The face laid out as the describer expects it, planar, 0 to 255.
fn aligned(from: &Picture, points: &[[f32; 2]; 5]) -> Option<Vec<f32>> {
    let [a, b, c, d] = similarity(points, &POINTS)?;
    let s = a * a + b * b;
    let pixel = |x: i64, y: i64, k: usize| {
        if x < 0 || y < 0 || x >= from.width as i64 || y >= from.height as i64 {
            0.0
        } else {
            f32::from(from.rgb[(y as usize * from.width + x as usize) * 3 + k])
        }
    };
    let mut out = vec![0f32; 3 * ALIGNED * ALIGNED];
    for v in 0..ALIGNED {
        for u in 0..ALIGNED {
            let (p, q) = (u as f32 - c, v as f32 - d);
            let (x, y) = ((a * p + b * q) / s, (a * q - b * p) / s);
            let (x0, y0) = (x.floor(), y.floor());
            let (fx, fy) = (x - x0, y - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            for k in 0..3 {
                let top = pixel(x0, y0, k) * (1.0 - fx) + pixel(x0 + 1, y0, k) * fx;
                let bottom = pixel(x0, y0 + 1, k) * (1.0 - fx) + pixel(x0 + 1, y0 + 1, k) * fx;
                out[(k * ALIGNED + v) * ALIGNED + u] = (top * (1.0 - fy) + bottom * fy).round();
            }
        }
    }
    Some(out)
}

/// The surest face in what the finder returned, for one stride: its certainty
/// and five points, in the pixels of what it was given.
fn best(stride: usize, cls: &[f32], obj: &[f32], kps: &[f32]) -> Option<(f32, [[f32; 2]; 5])> {
    let across = SQUARE / stride;
    let (i, sure) = cls
        .iter()
        .zip(obj)
        .map(|(c, o)| (c.clamp(0.0, 1.0) * o.clamp(0.0, 1.0)).sqrt())
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let (column, row) = ((i % across) as f32, (i / across) as f32);
    let at = kps.get(i * 10..i * 10 + 10)?;
    let points = std::array::from_fn(|n| [(at[2 * n] + column) * stride as f32, (at[2 * n + 1] + row) * stride as f32]);
    Some((sure, points))
}

/// Finds and describes faces, and describes whole people.
pub struct Describer {
    find: Session,
    face: Session,
    body: Session,
}

impl Describer {
    /// Whether every model it takes is here.
    pub fn available(models: &Path) -> bool {
        Manifest::read(models).is_ok_and(|m| MODELS.iter().all(|n| m.get(n).is_ok_and(|s| models.join(&s.file).is_file())))
    }

    pub fn open(models: &Path, runtime: &Runtime) -> Result<Describer> {
        let manifest = Manifest::read(models)?;
        let load = |name: &str| runtime.load(&manifest.get(name)?.verified_path(models)?);
        Ok(Describer { find: load(FIND_MODEL)?, face: load(FACE_MODEL)?, body: load(BODY_MODEL)? })
    }

    /// The face of the person a picture shows, if it can be made out.
    pub fn face(&mut self, person: &Picture) -> Result<Option<Vec<f32>>> {
        let rows = ((person.height as f32 * HEAD) as usize).max(1);
        let head = Picture { rgb: person.rgb[..rows * person.width * 3].to_vec(), width: person.width, height: rows };
        let by = ENLARGE.min(SQUARE as f32 / head.width.max(head.height) as f32);
        let head = enlarge(&head, by);
        let (width, height) = (head.width.min(SQUARE), head.height.min(SQUARE));
        // The finder takes blue first, and black where there is no picture.
        let mut input = vec![0f32; 3 * SQUARE * SQUARE];
        for y in 0..height {
            for x in 0..width {
                for c in 0..3 {
                    input[((2 - c) * SQUARE + y) * SQUARE + x] = f32::from(head.rgb[(y * head.width + x) * 3 + c]);
                }
            }
        }
        let names = ["cls_8", "obj_8", "kps_8", "cls_16", "obj_16", "kps_16", "cls_32", "obj_32", "kps_32"];
        let out = run(&mut self.find, &[1, 3, SQUARE, SQUARE], &input, &names)?;
        let found = [8, 16, 32]
            .into_iter()
            .zip(out.chunks(3))
            .filter_map(|(stride, o)| best(stride, &o[0].data, &o[1].data, &o[2].data))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, points)) = found.filter(|f| f.0 > SURE) else {
            return Ok(None);
        };
        let Some(face) = aligned(&head, &points) else {
            return Ok(None);
        };
        let out = run(&mut self.face, &[1, 3, ALIGNED, ALIGNED], &face, &["fc1"])?.remove(0);
        out.expect(&[1, FACE])?;
        Ok(unit(out.data))
    }

    /// The bodies and clothes of up to `BATCH` people, in order.
    pub fn bodies(&mut self, people: &[&Picture]) -> Result<Vec<Option<Vec<f32>>>> {
        if people.len() > BATCH {
            bail!("{} people don't fit in one batch", people.len());
        }
        let (w, h) = (128usize, 256usize);
        let one = 3 * w * h;
        let mut input = Vec::with_capacity(2 * BATCH * one);
        for p in people {
            let filter = if p.height > h { Filter::Area } else { Filter::Linear };
            let small = resize(&p.rgb, p.width as u32, p.height as u32, w as u32, h as u32, 3, filter)?;
            planar(&small, MEAN, STD, &mut input);
            let from = input.len() - one;
            for row in 0..3 * h {
                for x in (0..w).rev() {
                    input.push(input[from + row * w + x]);
                }
            }
        }
        input.resize(2 * BATCH * one, 0.0);
        let out = run(&mut self.body, &[2 * BATCH, 3, h, w], &input, &["body"])?.remove(0);
        out.expect(&[2 * BATCH, BODY])?;
        let pairs = out.data.chunks(2 * BODY).take(people.len());
        Ok(pairs.map(|two| unit(two[..BODY].iter().zip(&two[BODY..]).map(|(a, b)| a + b).collect())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_is_turned_and_sized_to_where_the_points_go() {
        // The same points, doubled, turned a quarter and moved.
        let from = POINTS.map(|[x, y]| [-2.0 * y + 300.0, 2.0 * x + 7.0]);
        let [a, b, c, d] = similarity(&from, &POINTS).unwrap();
        for (f, t) in from.iter().zip(&POINTS) {
            assert!((a * f[0] - b * f[1] + c - t[0]).abs() < 1e-2);
            assert!((b * f[0] + a * f[1] + d - t[1]).abs() < 1e-2);
        }
        assert!(similarity(&[[1.0, 1.0]; 5], &POINTS).is_none());
    }

    #[test]
    fn a_picture_that_is_plain_stays_plain_when_enlarged() {
        let p = Picture { rgb: [10, 20, 30].repeat(12), width: 4, height: 3 };
        let big = enlarge(&p, 3.0);
        assert_eq!((big.width, big.height), (12, 9));
        assert!(big.rgb.as_chunks::<3>().0.iter().all(|p| *p == [10, 20, 30]));
    }

    #[test]
    fn the_surest_face_is_read_at_its_place() {
        let across = SQUARE / 32;
        let n = across * across;
        let (mut cls, obj, mut kps) = (vec![0.1; n], vec![1.0; n], vec![0.0; n * 10]);
        let i = 2 * across + 3;
        cls[i] = 0.81;
        kps[i * 10] = 0.5;
        let (sure, points) = best(32, &cls, &obj, &kps).unwrap();
        assert!((sure - 0.9).abs() < 1e-6);
        assert_eq!(points[0], [3.5 * 32.0, 64.0]);
    }

    #[test]
    fn a_cut_stays_inside_the_picture_and_isnt_tiny() {
        let rgb = vec![0u8; 100 * 50 * 3];
        let p = Picture::cut(&rgb, (100, 50), [0.5, -0.1, 1.2, 1.1]).unwrap();
        assert_eq!((p.width, p.height), (50, 50));
        assert!(Picture::cut(&rgb, (100, 50), [0.5, 0.5, 0.52, 0.9]).is_none());
    }
}
