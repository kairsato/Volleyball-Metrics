//! The hall the match was played in, measured from the video itself. Pictures
//! taken across the whole video, with everyone left out, give the empty hall. A
//! model that knows floor from wall says where the floor stops, which is where
//! the walls are. What colour the floor is and which way its boards run, and
//! what colour each wall is and how high up that changes, are read off the
//! picture. The replay draws clean surfaces from these: nothing filmed is laid
//! on them, so no other sport's lines, things left about or smears come along.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_geometry::Camera;
use vball_store::Library;
use vball_vision::manifest::Manifest;
use vball_vision::runtime::Runtime;
use vball_vision::segment::{GRID, Segmenter};

use super::{Progress, SEGMENT_MODEL};
use crate::technique::{Boxes, camera};

/// Changes when the hall is made differently, so it is made again.
const MADE: u32 = 8;
const FILE: &str = "hall.json";
/// Pictures the empty hall is made from.
const SAMPLES: usize = 48;
/// The most read at once.
const READERS: usize = 12;
const STEPS: usize = SAMPLES + 5;
const WIDTH_CAP: u32 = 1920;
/// Metres between the points of a wall that are looked at.
const TEXEL: f64 = 0.05;
const WALL_HEIGHT: f64 = 9.0;
/// The least height of a wall that is its own colour.
const BAND: f64 = 0.6;
/// Colours nearer than this, by `apart`, are the same paint in another light,
/// on one wall and between two.
const SAME: f32 = 15.0;
const ALIKE: f32 = 24.0;
/// How well a wall must be seen to have its own colours.
const SURE: f32 = 0.22;

/// Changed too much between pictures to be trusted.
const GHOST: u8 = 1;
/// The net, its posts and antennas, which are built again in 3D.
const NET: u8 = 2;
/// Floor.
const GROUND: u8 = 4;
/// Something standing on the floor, or close beside it.
const THING: u8 = 8;

/// ADE20K's numbers for what can be walked on.
const GROUND_KINDS: [usize; 12] = [3, 6, 9, 11, 13, 28, 29, 46, 52, 54, 91, 94];
/// And for things that stand on it: people, furniture, rails, posts, bags.
const STANDING_KINDS: [usize; 22] = [
    12, 15, 19, 23, 30, 31, 32, 33, 38, 41, 69, 75, 93, 95, 108, 110, 111, 112, 115, 119, 127, 138,
];

/// A stretch of a wall in one colour, up to `top` from where the one below stops.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Band {
    pub top: f32,
    pub colour: [u8; 3],
}

/// A wall from `a` to `b`, which run left to right seen from inside the hall.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Wall {
    pub a: [f32; 2],
    pub b: [f32; 2],
    /// Whether the floor's edge was seen there, rather than assumed.
    pub found: bool,
    /// Its colours, from the floor up.
    #[serde(default)]
    pub bands: Vec<Band>,
}

/// Which way a wooden floor's boards run: across the court, as the net does, or
/// along it.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Boards {
    Across,
    Along,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Hall {
    pub stamp: String,
    pub walls: Vec<Wall>,
    pub height: f32,
    pub floor_colour: [u8; 3],
    /// None if the floor isn't wood.
    #[serde(default)]
    pub boards: Option<Boards>,
    pub upper_colour: [u8; 3],
}

/// Whether a hall was made by another version of this code.
pub fn from_another(hall: &Hall) -> bool {
    hall.stamp.split(' ').next() != Some(MADE.to_string().as_str())
}

/// What a hall is made from; a change means making it again.
fn stamp(library: &Library, id: i64, models: &Path, camera: &Camera) -> Result<String> {
    let manifest = Manifest::read(models)?;
    let mut parts = vec![
        MADE.to_string(),
        manifest
            .get(SEGMENT_MODEL)?
            .sha256
            .get(..12)
            .context("no checksum")?
            .to_string(),
    ];
    let net = net_height(library, id)?;
    parts.extend(
        camera
            .rotation
            .iter()
            .chain(&camera.translation)
            .chain(&[camera.focal_px, camera.k1, net])
            .map(|v| format!("{v:.4}")),
    );
    Ok(parts.join(" "))
}

pub fn net_height(library: &Library, id: i64) -> Result<f64> {
    if let Some(x) = crate::versions::active(library, id)?
        && let Some(h) = x.court.as_ref().and_then(|c| c.net_height_m)
    {
        return Ok(h);
    }
    Ok(library
        .court(id)?
        .and_then(|s| serde_json::from_str::<vball_geometry::entry::CourtEntry>(&s).ok())
        .map_or(2.43, |court| court.net_height))
}

/// The hall as last made, and whether it still matches the video.
pub fn load(library: &Library, id: i64, models: &Path) -> Result<(Option<Hall>, bool)> {
    let saved: Option<Hall> = library
        .reconstruction(id, FILE)?
        .and_then(|b| serde_json::from_slice(&b).ok());
    let Some(camera) = camera(library, id)? else {
        return Ok((None, false));
    };
    let current = match (&saved, stamp(library, id, models, &camera)) {
        (Some(h), Ok(s)) => h.stamp == s,
        _ => false,
    };
    Ok((saved, current))
}

/// The empty hall picture and what has been found in it.
struct Plate {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
    mask: Vec<u8>,
    camera: Camera,
}

impl Plate {
    /// Where a court point is in the picture, in its pixels.
    fn project(&self, p: [f64; 3]) -> Option<[f64; 2]> {
        let q = self.camera.project(p)?;
        Some([
            q[0] * self.w as f64 / self.camera.width,
            q[1] * self.h as f64 / self.camera.height,
        ])
    }

    /// The camera's pixel under a pixel of this picture.
    fn lens(&self, x: f64, y: f64) -> [f64; 2] {
        [
            x * self.camera.width / self.w as f64,
            y * self.camera.height / self.h as f64,
        ]
    }

    fn inside(&self, q: [f64; 2], margin: f64) -> bool {
        q[0] >= margin
            && q[1] >= margin
            && q[0] < self.w as f64 - 1.0 - margin
            && q[1] < self.h as f64 - 1.0 - margin
    }

    fn index(&self, q: [f64; 2]) -> usize {
        q[1].round() as usize * self.w + q[0].round() as usize
    }

    /// The colour at a pixel position, between the four around it.
    fn colour(&self, q: [f64; 2]) -> [f32; 3] {
        let (x, y) = (q[0].floor().max(0.0), q[1].floor().max(0.0));
        let (fx, fy) = ((q[0] - x) as f32, (q[1] - y) as f32);
        let (x, y) = ((x as usize).min(self.w - 2), (y as usize).min(self.h - 2));
        std::array::from_fn(|c| {
            let p =
                |dx: usize, dy: usize| f32::from(self.rgb[((y + dy) * self.w + x + dx) * 3 + c]);
            let top = p(0, 0) * (1.0 - fx) + p(1, 0) * fx;
            let bottom = p(0, 1) * (1.0 - fx) + p(1, 1) * fx;
            top * (1.0 - fy) + bottom * fy
        })
    }

    /// The colour of a court point, if it is in the picture at a pixel with all
    /// of `want` and none of `reject`.
    fn see(&self, p: [f64; 3], want: u8, reject: u8) -> Option<[f32; 3]> {
        let q = self.project(p)?;
        if !self.inside(q, 1.0) {
            return None;
        }
        let mask = self.mask[self.index(q)];
        (mask & want == want && mask & reject == 0).then(|| self.colour(q))
    }

    fn crop(&self, [x0, y0, w, h]: [usize; 4]) -> Vec<u8> {
        let mut out = Vec::with_capacity(w * h * 3);
        for y in y0..y0 + h {
            out.extend_from_slice(&self.rgb[(y * self.w + x0) * 3..(y * self.w + x0 + w) * 3]);
        }
        out
    }
}

fn luminance(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn ycc(c: [f32; 3]) -> [f32; 3] {
    let y = luminance(c);
    [
        y,
        128.0 - 0.168_736 * c[0] - 0.331_264 * c[1] + 0.5 * c[2],
        128.0 + 0.5 * c[0] - 0.418_688 * c[1] - 0.081_312 * c[2],
    ]
}

/// How much a colour looks like the court floor, 0 to 1.
struct FloorColour {
    middle: [f32; 3],
    spread: [f32; 3],
}

impl FloorColour {
    fn like(&self, rgb: [f32; 3]) -> f32 {
        let c = ycc(rgb);
        let d: f32 = (0..3)
            .map(|k| ((c[k] - self.middle[k]) / self.spread[k]).powi(2))
            .sum();
        (-0.5 * d).exp()
    }

    fn rgb(&self) -> [f32; 3] {
        let [y, cb, cr] = self.middle;
        let (cb, cr) = (cb - 128.0, cr - 128.0);
        [
            y + 1.402 * cr,
            y - 0.344_136 * cb - 0.714_136 * cr,
            y + 1.772 * cb,
        ]
    }
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mid = values.len() / 2;
    *values.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// Pictures from the video, and which pixels of each aren't people.
struct Samples {
    frames: Vec<Vec<u8>>,
    clear: Vec<Vec<bool>>,
}

/// Pictures spread across the video, `w` x `h`.
fn sample(
    path: &Path,
    start_s: f64,
    duration_s: f64,
    (w, h): (u32, u32),
    boxes: &Boxes,
    progress: &mut Progress,
) -> Result<Samples> {
    let times: Vec<f64> = (0..SAMPLES)
        .map(|i| duration_s * (0.03 + 0.94 * (i as f64 + 0.5) / SAMPLES as f64))
        .collect();
    // Several at once: each seek is its own FFmpeg, and most of it is waiting.
    let readers = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .clamp(4, READERS);
    let next = AtomicUsize::new(0);
    let (send, read) = channel();
    let mut found = std::thread::scope(|scope| {
        for _ in 0..readers {
            let (send, next, times) = (send.clone(), &next, &times);
            scope.spawn(move || {
                while let Some(&t) = times.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let one = || -> Result<_> {
                        let Some(frame) = vball_media::stream(path, Some(t + start_s), w, h)?.read()?
                        else {
                            return Ok(None);
                        };
                        let clear = clear(boxes, &frame, start_s, (w, h));
                        Ok(Some((frame, clear)))
                    };
                    // Nobody is listening any more once one has failed.
                    if send.send(one()).is_err() {
                        return;
                    }
                }
            });
        }
        drop(send);
        let mut found = Vec::new();
        for (n, one) in read.into_iter().enumerate() {
            found.extend(one?);
            progress("hall", n + 1, STEPS)?;
        }
        anyhow::Ok(found)
    })?;
    found.sort_by_key(|(frame, _)| frame.t_ms);
    let (frames, seen): (Vec<_>, Vec<_>) =
        found.into_iter().map(|(frame, clear)| (frame.rgb, clear)).unzip();
    if frames.len() < 8 {
        bail!("too little of the video could be read to make the hall");
    }
    Ok(Samples {
        frames,
        clear: seen,
    })
}

/// Which pixels of a picture nobody stands in front of.
fn clear(boxes: &Boxes, frame: &vball_media::Frame, start_s: f64, (w, h): (u32, u32)) -> Vec<bool> {
    let t_ms = frame.t_ms - (start_s * 1000.0).round() as i64;
    let mut keep = vec![true; w as usize * h as usize];
    for [x1, y1, x2, y2] in boxes.near(t_ms, 150) {
        let (px, py) = ((x2 - x1) * 0.12, (y2 - y1) * 0.08);
        let cols = (((x1 - px) * w as f32).max(0.0) as usize)
            ..(((x2 + px) * w as f32).ceil().max(0.0) as usize).min(w as usize);
        let rows = (((y1 - py) * h as f32).max(0.0) as usize)
            ..(((y2 + py) * h as f32).ceil().max(0.0) as usize).min(h as usize);
        if cols.is_empty() {
            continue;
        }
        for y in rows {
            keep[y * w as usize + cols.start..y * w as usize + cols.end].fill(false);
        }
    }
    keep
}

/// Each pixel's middle value among the pictures where nobody stood, and how much
/// its brightness varies among them.
fn middle(frames: &[Vec<u8>], seen: &[Vec<bool>], w: usize, h: usize) -> (Vec<u8>, Vec<u8>) {
    let mut rgb = vec![0u8; w * h * 3];
    let mut spread = vec![0u8; w * h];
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(16);
    let rows = h.div_ceil(threads);
    std::thread::scope(|scope| {
        for (part, (out, out_spread)) in rgb
            .chunks_mut(rows * w * 3)
            .zip(spread.chunks_mut(rows * w))
            .enumerate()
        {
            scope.spawn(move || {
                let mut values = [0u8; SAMPLES];
                for (i, (pixel, vary)) in out
                    .as_chunks_mut::<3>()
                    .0
                    .iter_mut()
                    .zip(out_spread.iter_mut())
                    .enumerate()
                {
                    let at = part * rows * w + i;
                    let visible: Vec<usize> = (0..frames.len()).filter(|&f| seen[f][at]).collect();
                    let from: &[usize] = if visible.len() >= 5 { &visible } else { &[] };
                    for c in 0..3 {
                        let n = if from.is_empty() {
                            frames.len()
                        } else {
                            from.len()
                        };
                        for k in 0..n {
                            let f = if from.is_empty() { k } else { from[k] };
                            values[k] = frames[f][at * 3 + c];
                        }
                        let (_, &mut m, _) = values[..n].select_nth_unstable(n / 2);
                        // Average the cluster around the temporal median to
                        // suppress compression noise while rejecting players.
                        let centre = m;
                        let mut sum = 0u32;
                        let mut count = 0u32;
                        for &v in &values[..n] {
                            if v.abs_diff(centre) <= 9 {
                                sum += u32::from(v);
                                count += 1;
                            }
                        }
                        pixel[c] = ((sum + count / 2) / count) as u8;
                    }
                    let n = visible.len();
                    if n >= 5 {
                        let middle = f32::from(pixel[1]);
                        for (k, &f) in visible.iter().enumerate() {
                            values[k] =
                                (f32::from(frames[f][at * 3 + 1]) - middle).abs().min(255.0) as u8;
                        }
                        let (_, &mut m, _) = values[..n].select_nth_unstable(n / 2);
                        *vary = m;
                    }
                }
            });
        }
    });
    (rgb, spread)
}

/// Which pixels vary too much between pictures to be trusted. At a sharp edge,
/// a painted line say, the camera's slightest shake changes a pixel a lot, so
/// the more the picture changes around a pixel, the more it is allowed.
fn ghosts(rgb: &[u8], spread: &[u8], w: usize, h: usize) -> Vec<u8> {
    let green: Vec<f32> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| f32::from(p[1]))
        .collect();
    let least = window(&green, w, h, 2, f32::min);
    let most = window(&green, w, h, 2, f32::max);
    spread
        .iter()
        .zip(least.iter().zip(&most))
        .map(|(&s, (&lo, &hi))| {
            if f32::from(s) > (0.6 * (hi - lo)).max(16.0) {
                GHOST
            } else {
                0
            }
        })
        .collect()
}

/// Where tiles `side` long go along `long` pixels, each `step` on from the last,
/// the last one reaching the end.
fn spots(long: usize, side: usize, step: usize) -> Vec<usize> {
    if long <= side {
        return vec![0];
    }
    let mut out: Vec<usize> = (0..long - side).step_by(step.max(1)).collect();
    out.push(long - side);
    out
}

/// What the segmentation model's kinds are here: 0 floor, 1 standing on it, 2
/// anything else.
fn group(kind: usize) -> usize {
    if GROUND_KINDS.contains(&kind) {
        0
    } else if STANDING_KINDS.contains(&kind) {
        1
    } else {
        2
    }
}

/// Each pixel's group, from square looks across the picture blended together.
fn kinds(model: &mut Segmenter, plate: &Plate) -> Result<Vec<u8>> {
    let (w, h) = (plate.w, plate.h);
    let side = w.min(h);
    // Less weight towards a look's edges, where it sees less of what's around.
    let ramp = |i: usize| ((i.min(side - 1 - i) + 1) as f32 / (side as f32 / 4.0)).min(1.0);
    let mut chance = vec![0.0f32; 3 * w * h];
    for &y0 in &spots(h, side, side * 2 / 5) {
        for &x0 in &spots(w, side, side * 2 / 5) {
            let p = model.groups(&plate.crop([x0, y0, side, side]), side as u32, 3, group)?;
            let at_grid = |i: usize| {
                let g = ((i as f32 + 0.5) * GRID as f32 / side as f32 - 0.5)
                    .clamp(0.0, GRID as f32 - 1.0);
                (g as usize, (g as usize + 1).min(GRID - 1), g.fract())
            };
            for y in 0..side {
                let (ya, yb, fy) = at_grid(y);
                for x in 0..side {
                    let (xa, xb, fx) = at_grid(x);
                    let weight = ramp(x) * ramp(y);
                    for g in 0..3 {
                        let v = |gy: usize, gx: usize| p[(g * GRID + gy) * GRID + gx];
                        let top = v(ya, xa) * (1.0 - fx) + v(ya, xb) * fx;
                        let bottom = v(yb, xa) * (1.0 - fx) + v(yb, xb) * fx;
                        chance[g * w * h + (y0 + y) * w + x0 + x] +=
                            (top * (1.0 - fy) + bottom * fy) * weight;
                    }
                }
            }
        }
    }
    Ok((0..w * h)
        .map(|i| {
            let [floor, standing, other] = [0, 1, 2].map(|g| chance[g * w * h + i]);
            if floor >= standing && floor >= other {
                0
            } else if standing >= other {
                1
            } else {
                2
            }
        })
        .collect())
}

/// The share of marked pixels in the square `r` either side of each.
fn share(marked: &[bool], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut sum = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            sum[(y + 1) * (w + 1) + x + 1] = u32::from(marked[y * w + x])
                + sum[y * (w + 1) + x + 1]
                + sum[(y + 1) * (w + 1) + x]
                - sum[y * (w + 1) + x];
        }
    }
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, x1, y0, y1) = (
                x.saturating_sub(r),
                (x + r + 1).min(w),
                y.saturating_sub(r),
                (y + r + 1).min(h),
            );
            let at = |x: usize, y: usize| sum[y * (w + 1) + x];
            (at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0)) as f32
                / ((x1 - x0) * (y1 - y0)) as f32
        })
        .collect()
}

/// Marks what the model calls floor where enough around it is coloured as the
/// court is, which keeps out dark curtains it takes for floor, and what it says
/// stands on it. Gives back the court's colour.
fn mark_ground(plate: &mut Plate, kinds: &[u8]) -> Result<FloorColour> {
    let mut samples: [Vec<f32>; 3] = Default::default();
    for i in 0..45 {
        for j in 0..90 {
            let p = [i as f64 * 0.2 + 0.1, j as f64 * 0.2 + 0.1, 0.0];
            if (p[1] - 9.0).abs() < 0.6 {
                continue;
            }
            if let Some(q) = plate.project(p)
                && plate.inside(q, 1.0)
                && kinds[plate.index(q)] == 0
                && plate.mask[plate.index(q)] & (GHOST | NET) == 0
            {
                let c = ycc(plate.colour(q));
                for k in 0..3 {
                    samples[k].push(c[k]);
                }
            }
        }
    }
    if samples[0].len() < 100 {
        bail!("too little of the court floor is in the picture to know it by");
    }
    let middle: [f32; 3] = std::array::from_fn(|k| median(&mut samples[k]));
    let spread = std::array::from_fn(|k| {
        let mut off: Vec<f32> = samples[k].iter().map(|v| (v - middle[k]).abs()).collect();
        let least = [20.0, 6.0, 6.0][k];
        (3.0 * 1.4826 * median(&mut off)).max(least)
    });
    let colour = FloorColour { middle, spread };
    let alike: Vec<bool> = plate
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| colour.like(p.map(f32::from)) > 0.03)
        .collect();
    let around = share(&alike, plate.w, plate.h, plate.w / 256);
    for (i, m) in plate.mask.iter_mut().enumerate() {
        match kinds[i] {
            0 if around[i] > 0.35 => *m |= GROUND,
            1 => *m |= THING,
            _ => {}
        }
    }
    grow(&mut plate.mask, plate.w, plate.h, THING, THING, 4);
    Ok(colour)
}

/// Patches of touching pixels marked `bit`.
fn patches(mask: &[u8], w: usize, h: usize, bit: u8) -> Vec<Vec<usize>> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for start in 0..w * h {
        if seen[start] || mask[start] & bit == 0 {
            continue;
        }
        let mut patch = Vec::new();
        let mut queue = vec![start];
        seen[start] = true;
        while let Some(i) = queue.pop() {
            let (x, y) = (i % w, i / w);
            patch.push(i);
            for j in [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ]
            .into_iter()
            .flatten()
            {
                if !seen[j] && mask[j] & bit != 0 {
                    seen[j] = true;
                    queue.push(j);
                }
            }
        }
        out.push(patch);
    }
    out
}

/// Court points where the floor stops going away from the camera: the highest
/// pixel, every few columns, of the biggest stretch of floor.
fn floor_edge(plate: &Plate) -> Vec<[f64; 2]> {
    let (w, h) = (plate.w, plate.h);
    let biggest = patches(&plate.mask, w, h, GROUND)
        .into_iter()
        .max_by_key(Vec::len)
        .unwrap_or_default();
    let mut top = vec![h; w];
    for i in biggest {
        top[i % w] = top[i % w].min(i / w);
    }
    (2..w.saturating_sub(2))
        .step_by(4)
        .filter(|&x| top[x] > 3 && top[x] < h)
        .filter_map(|x| {
            plate
                .camera
                .floor_point(plate.lens(x as f64 + 0.5, top[x] as f64))
        })
        .collect()
}

/// A side of the hall: which way is out, where lines along it are measured
/// from, the court's edge on that side, and how far beyond it a wall may be.
#[derive(Clone, Copy)]
struct Side {
    out: [f64; 2],
    along: [f64; 2],
    origin: [f64; 2],
    reach: (f64, f64),
}

const SIDES: [Side; 4] = [
    // Below x = 0, above x = 9, below y = 0, above y = 18.
    Side {
        out: [-1.0, 0.0],
        along: [0.0, 1.0],
        origin: [0.0, 9.0],
        reach: (3.0, 40.0),
    },
    Side {
        out: [1.0, 0.0],
        along: [0.0, 1.0],
        origin: [9.0, 9.0],
        reach: (1.0, 20.0),
    },
    Side {
        out: [0.0, -1.0],
        along: [1.0, 0.0],
        origin: [4.5, 0.0],
        reach: (1.0, 20.0),
    },
    Side {
        out: [0.0, 1.0],
        along: [1.0, 0.0],
        origin: [4.5, 18.0],
        reach: (1.0, 20.0),
    },
];

#[derive(Clone, Copy, Debug)]
struct Line {
    distance: f64,
    skew: f64,
}

impl Side {
    fn point(&self, line: Line, u: f64) -> [f64; 2] {
        let d = line.distance + line.skew * u;
        std::array::from_fn(|k| self.origin[k] + self.along[k] * u + self.out[k] * d)
    }

    /// How far beyond the court edge a point lies, and how far along.
    fn measure(&self, p: [f64; 2]) -> (f64, f64) {
        let rel = [p[0] - self.origin[0], p[1] - self.origin[1]];
        (
            rel[0] * self.out[0] + rel[1] * self.out[1],
            rel[0] * self.along[0] + rel[1] * self.along[1],
        )
    }
}

/// The line along one side that the most of the floor's edge lies on. Points
/// nearer a line count for more, and far points, less sharply seen, count from
/// further off. The points the line takes are left out of later sides.
fn fit(side: Side, points: &[[f64; 2]], eye: [f64; 2], used: &mut [bool]) -> Option<Line> {
    let near: Vec<((f64, f64), f64)> = points
        .iter()
        .zip(used.iter())
        .filter(|(_, used)| !**used)
        .map(|(&p, _)| {
            let range = (p[0] - eye[0]).powi(2) + (p[1] - eye[1]).powi(2);
            (side.measure(p), (0.0009 * range).max(0.15))
        })
        .collect();
    // Fewer than this agreeing is no wall seen.
    let mut best = (20.0, None);
    let steps = ((side.reach.1 - side.reach.0) / 0.05) as usize;
    for k in -50..=50 {
        let skew = f64::from(k) * 0.006;
        for i in 0..=steps {
            let distance = side.reach.0 + i as f64 * 0.05;
            let score: f64 = near
                .iter()
                .map(|&((d, u), t)| (1.0 - ((d - distance - skew * u) / t).powi(2)).max(0.0))
                .sum();
            if score > best.0 {
                best = (score, Some(Line { distance, skew }));
            }
        }
    }
    let line = best.1?;
    for (p, used) in points.iter().zip(used.iter_mut()) {
        let (d, u) = side.measure(*p);
        let range = (p[0] - eye[0]).powi(2) + (p[1] - eye[1]).powi(2);
        *used |= (d - line.distance - line.skew * u).abs() < (0.0009 * range).max(0.15);
    }
    Some(line)
}

/// Where two lines along sides cross.
fn crossing((a, al): (Side, Line), (b, bl): (Side, Line)) -> Option<[f64; 2]> {
    let (p, q) = (a.point(al, 0.0), a.point(al, 1.0));
    let (r, s) = (b.point(bl, 0.0), b.point(bl, 1.0));
    let d1 = [q[0] - p[0], q[1] - p[1]];
    let d2 = [s[0] - r[0], s[1] - r[1]];
    let det = d1[0] * d2[1] - d1[1] * d2[0];
    if det.abs() < 1e-9 {
        return None;
    }
    let t = ((r[0] - p[0]) * d2[1] - (r[1] - p[1]) * d2[0]) / det;
    Some([p[0] + d1[0] * t, p[1] + d1[1] * t])
}

/// Grows the pixels holding `from` by `by` pixels each way, marking them `bit`.
fn grow(mask: &mut [u8], w: usize, h: usize, from: u8, bit: u8, by: usize) {
    let marked: Vec<bool> = mask.iter().map(|&m| m & from != 0).collect();
    let mut across = vec![false; w * h];
    for y in 0..h {
        let mut run = 0usize;
        for x in 0..w {
            run = if marked[y * w + x] {
                by + 1
            } else {
                run.saturating_sub(1)
            };
            across[y * w + x] = run > 0;
        }
        run = 0;
        for x in (0..w).rev() {
            run = if marked[y * w + x] {
                by + 1
            } else {
                run.saturating_sub(1)
            };
            across[y * w + x] |= run > 0;
        }
    }
    for x in 0..w {
        let mut run = 0usize;
        for y in 0..h {
            run = if across[y * w + x] {
                by + 1
            } else {
                run.saturating_sub(1)
            };
            if run > 0 {
                mask[y * w + x] |= bit;
            }
        }
        run = 0;
        for y in (0..h).rev() {
            run = if across[y * w + x] {
                by + 1
            } else {
                run.saturating_sub(1)
            };
            if run > 0 {
                mask[y * w + x] |= bit;
            }
        }
    }
}

/// Marks the pixels of a polygon given in picture coordinates.
fn fill(mask: &mut [u8], w: usize, h: usize, corners: &[[f64; 2]], bit: u8) {
    let top = corners
        .iter()
        .map(|c| c[1])
        .fold(f64::INFINITY, f64::min)
        .max(0.0) as usize;
    let bottom = corners
        .iter()
        .map(|c| c[1])
        .fold(0.0, f64::max)
        .min(h as f64 - 1.0) as usize;
    for y in top..=bottom.max(top).min(h - 1) {
        let yy = y as f64 + 0.5;
        let mut crossings: Vec<f64> = (0..corners.len())
            .filter_map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                ((a[1] <= yy) != (b[1] <= yy))
                    .then(|| a[0] + (yy - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            })
            .collect();
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.as_chunks::<2>().0 {
            let (from, to) = (
                pair[0].max(0.0) as usize,
                (pair[1].ceil().max(0.0) as usize).min(w),
            );
            if from < to {
                mask[y * w + from..y * w + to]
                    .iter_mut()
                    .for_each(|m| *m |= bit);
            }
        }
    }
}

/// Marks where the net, its posts and antennas are in the picture, so they aren't
/// painted onto the floor or walls; they are built again in 3D.
fn mark_net(plate: &mut Plate, net: f64) {
    let band: Vec<[f64; 3]> = vec![
        [-1.1, 9.0, net - 1.05],
        [10.1, 9.0, net - 1.05],
        [10.1, 9.0, net + 0.1],
        [-1.1, 9.0, net + 0.1],
    ];
    let corners: Option<Vec<[f64; 2]>> = band.iter().map(|&p| plate.project(p)).collect();
    if let Some(corners) = corners {
        fill(&mut plate.mask, plate.w, plate.h, &corners, NET);
    }
    // Posts and antennas as strips about their own width.
    for (x, top, radius) in [
        (-1.1, net + 0.15, 0.14),
        (10.1, net + 0.15, 0.14),
        (0.0, net + 0.85, 0.03),
        (9.0, net + 0.85, 0.03),
    ] {
        let steps = 24;
        for i in 0..steps {
            let z = [i, i + 1].map(|k| top * f64::from(k) / f64::from(steps));
            let Some(a) = plate.project([x, 9.0, z[0]]) else {
                continue;
            };
            let Some(b) = plate.project([x, 9.0, z[1]]) else {
                continue;
            };
            let Some(side) = plate.project([x, 9.0 + radius, z[0]]) else {
                continue;
            };
            let half = ((side[0] - a[0]).hypot(side[1] - a[1])).max(2.0) + 2.0;
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0].hypot(d[1]).max(1e-6);
            let n = [-d[1] / len * half, d[0] / len * half];
            let quad = [
                [a[0] + n[0], a[1] + n[1]],
                [b[0] + n[0], b[1] + n[1]],
                [b[0] - n[0], b[1] - n[1]],
                [a[0] - n[0], a[1] - n[1]],
            ];
            fill(&mut plate.mask, plate.w, plate.h, &quad, NET);
        }
    }
}

/// The least or most, by `pick`, of each stretch of `r` either side along
/// `line` (van Herk's way).
fn slide(line: &[f32], r: usize, pick: fn(f32, f32) -> f32, out: &mut [f32]) {
    let n = line.len();
    let k = 2 * r + 1;
    let mut ahead = vec![0.0; n];
    let mut behind = vec![0.0; n];
    for i in 0..n {
        ahead[i] = if i % k == 0 {
            line[i]
        } else {
            pick(ahead[i - 1], line[i])
        };
    }
    for i in (0..n).rev() {
        behind[i] = if i == n - 1 || (i + 1) % k == 0 {
            line[i]
        } else {
            pick(behind[i + 1], line[i])
        };
    }
    for (i, o) in out.iter_mut().enumerate() {
        let (lo, hi) = (i.saturating_sub(r), (i + r).min(n - 1));
        *o = if lo / k == hi / k {
            line[lo..=hi].iter().copied().fold(line[lo], pick)
        } else {
            pick(behind[lo], ahead[hi])
        };
    }
}

/// The least or most, by `pick`, in the square `r` either side of each.
fn window(values: &[f32], w: usize, h: usize, r: usize, pick: fn(f32, f32) -> f32) -> Vec<f32> {
    let mut across = vec![0.0; w * h];
    for (line, out) in values.chunks(w).zip(across.chunks_mut(w)) {
        slide(line, r, pick, out);
    }
    let mut out = vec![0.0; w * h];
    let mut column = vec![0.0; h];
    let mut done = vec![0.0; h];
    for x in 0..w {
        (0..h).for_each(|y| column[y] = across[y * w + x]);
        slide(&column, r, pick, &mut done);
        (0..h).for_each(|y| out[y * w + x] = done[y]);
    }
    out
}

/// How far apart two colours are. Light falls off up a wall, so brightness
/// counts for half.
fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (ycc(a), ycc(b));
    let [y, cb, cr] = std::array::from_fn(|k| a[k] - b[k]);
    (0.25 * y * y + cb * cb + cr * cr).sqrt()
}

/// Whether a colour could be a wooden floor's: from orange to yellow.
fn wooden([r, g, b]: [f32; 3]) -> bool {
    r > g && g > b && r - b > 0.12 * r && g - b > 0.25 * (r - b)
}

/// Which way the boards run: the brightness changes from one strip to the next,
/// so more across them than along. Read where strips are plain to see, off the
/// lines, and left at the way the hall is longer if they never are.
fn boards(plate: &Plate, floor: &FloorColour, corners: &[[f64; 2]]) -> Option<Boards> {
    /// About the width of a strip.
    const STEP: f64 = 0.07;
    if !wooden(floor.rgb()) {
        return None;
    }
    let extent = |k: usize| {
        let v = corners.iter().map(|c| c[k]);
        v.clone().fold(f64::NEG_INFINITY, f64::max) - v.fold(f64::INFINITY, f64::min)
    };
    let (mut change, mut n) = ([0.0f32; 2], 0);
    for j in 0..700 {
        for i in 0..500 {
            let p = [f64::from(i) * 0.05 - 8.0, f64::from(j) * 0.05 - 8.0];
            let to = [[p[0] + STEP, p[1]], [p[0], p[1] + STEP]];
            let Some(here) = plate.project([p[0], p[1], 0.0]) else {
                continue;
            };
            let clear = to.iter().all(|t| {
                plate
                    .project([t[0], t[1], 0.0])
                    .is_some_and(|q| (q[0] - here[0]).hypot(q[1] - here[1]) >= 4.0)
            });
            if !clear {
                continue;
            }
            let see = |p: [f64; 2]| {
                plate
                    .see([p[0], p[1], 0.0], GROUND, GHOST | NET | THING)
                    .filter(|&c| floor.like(c) > 0.2)
                    .map(luminance)
            };
            if let (Some(c), Some(x), Some(y)) = (see(p), see(to[0]), see(to[1])) {
                change[0] += (x - c).abs();
                change[1] += (y - c).abs();
                n += 1;
            }
        }
    }
    let [across, along] = change;
    let longer = extent(0) > extent(1);
    let sure = n >= 300 && across.max(along) > 1.1 * across.min(along);
    Some(if if sure { across < along } else { longer } {
        Boards::Across
    } else {
        Boards::Along
    })
}

/// The commonest colour in a row, and the share of the row that is it: the wall
/// rather than its doors, windows and boards, even where they are most of it.
fn commonest(row: &[[f32; 3]]) -> ([f32; 3], f32) {
    // A sample of the row is plenty to find it by.
    let step = row.len().div_ceil(80);
    let near = |c: [f32; 3]| row.iter().filter(move |&&o| apart(c, o) < SAME * 0.6);
    let middle = row
        .iter()
        .step_by(step.max(1))
        .copied()
        .max_by_key(|&c| near(c).count())
        .unwrap_or_default();
    let close: Vec<[f32; 3]> = near(middle).copied().collect();
    (
        std::array::from_fn(|k| median(&mut close.iter().map(|c| c[k]).collect::<Vec<_>>())),
        close.len() as f32 / row.len().max(1) as f32,
    )
}

/// The colour of a wall at each height, from the floor up, where enough of it
/// was seen, and how well it was: the share seen that is plain wall.
fn rows(plate: &Plate, a: [f64; 2], b: [f64; 2]) -> (Vec<Option<[f32; 3]>>, f32) {
    let w = (((b[0] - a[0]).hypot(b[1] - a[1]) / TEXEL).ceil() as usize).max(2);
    let h = (WALL_HEIGHT / TEXEL).round() as usize;
    let mut seen = 0.0;
    let rows = (0..h)
        .map(|j| {
            let z = (j as f64 + 0.5) * TEXEL;
            let mut row = Vec::new();
            for i in 0..w {
                let s = (i as f64 + 0.5) / w as f64;
                let p = [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, z];
                if let Some(c) = plate.see(p, 0, GROUND | GHOST | NET | THING) {
                    row.push(c);
                }
            }
            (row.len() * 8 >= w).then(|| {
                let (colour, share) = commonest(&row);
                seen += share * row.len() as f32;
                colour
            })
        })
        .collect();
    (rows, seen / (w * h) as f32)
}

/// A wall's one or two colours, by how it looks at each height, and how far
/// from them its rows are. None if too little of its height was seen.
fn bands(rows: &[Option<[f32; 3]>]) -> Option<(Vec<Band>, f32)> {
    let known: Vec<(usize, [f32; 3])> = rows
        .iter()
        .enumerate()
        .filter_map(|(j, c)| c.map(|c| (j, c)))
        .collect();
    let least = (BAND / TEXEL) as usize;
    if known.len() < 2 * least {
        return None;
    }
    let middle = |part: &[(usize, [f32; 3])]| -> [f32; 3] {
        std::array::from_fn(|k| median(&mut part.iter().map(|p| p.1[k]).collect::<Vec<_>>()))
    };
    let off = |part: &[(usize, [f32; 3])]| {
        let m = middle(part);
        part.iter().map(|p| apart(p.1, m)).sum::<f32>()
    };
    let (at, two) = (least..=known.len() - least)
        .map(|at| (at, off(&known[..at]) + off(&known[at..])))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let (low, high) = (middle(&known[..at]), middle(&known[at..]));
    let n = known.len() as f32;
    let top = WALL_HEIGHT as f32;
    Some(if apart(low, high) < SAME {
        let band = Band {
            top,
            colour: to_u8(middle(&known)),
        };
        (vec![band], off(&known) / n)
    } else {
        let joint = (known[at - 1].0 + known[at].0 + 1) as f32 / 2.0 * TEXEL as f32;
        let bands = [(joint, low), (top, high)].map(|(top, colour)| Band {
            top,
            colour: to_u8(colour),
        });
        (bands.to_vec(), two / n)
    })
}

/// Whether two walls are painted alike, whatever the height they change at.
fn alike(a: &[Band], b: &[Band]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            apart(a.colour.map(f32::from), b.colour.map(f32::from)) < ALIKE
        })
}

/// The colours of every wall. The one seen best says how high up those of all
/// painted like it change, so the hall goes round in one piece, and each colour
/// is as it is where it is seen lightest: shade, and shutters taken for wall,
/// only darken it. Those hardly seen are taken to be like it. One plainly seen
/// to be different, a curtain say, keeps its own.
fn paint(seen: &[(Vec<Option<[f32; 3]>>, f32)]) -> Vec<Vec<Band>> {
    let own: Vec<Option<(Vec<Band>, f32)>> = seen
        .iter()
        .map(|(rows, share)| {
            bands(rows).map(|(bands, off)| (bands, share * (1.0 - off / 40.0).max(0.0)))
        })
        .collect();
    let mut best = own
        .iter()
        .flatten()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or_else(
            || {
                vec![Band {
                    top: WALL_HEIGHT as f32,
                    colour: [200, 198, 190],
                }]
            },
            |b| b.0.clone(),
        );
    let same: Vec<&Vec<Band>> = own
        .iter()
        .flatten()
        .filter(|(bands, sure)| *sure > SURE && alike(bands, &best))
        .map(|(bands, _)| bands)
        .collect();
    let lightest: Vec<Option<[u8; 3]>> = (0..best.len())
        .map(|k| {
            same.iter()
                .map(|bands| bands[k].colour)
                .max_by(|a, b| luminance(a.map(f32::from)).total_cmp(&luminance(b.map(f32::from))))
        })
        .collect();
    for (band, colour) in best.iter_mut().zip(lightest) {
        band.colour = colour.unwrap_or(band.colour);
    }
    own.into_iter()
        .map(|wall| match wall {
            Some((bands, sure)) if sure > SURE && !alike(&bands, &best) => bands,
            _ => best.clone(),
        })
        .collect()
}

fn to_u8(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// Makes the hall of one video and saves it in the library.
pub fn build(
    library: &Library,
    id: i64,
    models: &Path,
    runtime: &Runtime,
    progress: &mut Progress,
) -> Result<Hall> {
    let video = library.get(id)?.video;
    let proxy = library.proxy_path(id);
    let path = Path::new(&video.path);
    let path = if path.is_file() {
        path
    } else {
        proxy.as_path()
    };
    if !path.is_file() {
        bail!("the video is no longer at {}", video.path);
    }
    let camera = camera(library, id)?.context("mark the court first")?;
    let stamp = stamp(library, id, models, &camera)?;
    let net = net_height(library, id)?;
    let manifest = Manifest::read(models)?;
    let width = video.width.min(WIDTH_CAP) & !1;
    let height =
        ((u64::from(video.height) * u64::from(width) / u64::from(video.width.max(1))) as u32) & !1;
    let boxes = Boxes::of(library, id)?;
    let samples = sample(
        path,
        video.start_s,
        video.duration_s,
        (width, height),
        &boxes,
        progress,
    )?;
    let (w, h) = (width as usize, height as usize);
    let (rgb, spread) = middle(&samples.frames, &samples.clear, w, h);
    drop(samples);
    let mask = ghosts(&rgb, &spread, w, h);
    let mut plate = Plate {
        w,
        h,
        rgb,
        mask,
        camera,
    };
    grow(&mut plate.mask, w, h, GHOST, GHOST, 4);
    mark_net(&mut plate, net);
    progress("hall", SAMPLES + 1, STEPS)?;

    let mut segmenter = Segmenter::open(manifest.get(SEGMENT_MODEL)?, models, runtime)?;
    let kinds = kinds(&mut segmenter, &plate)?;
    drop(segmenter);
    let floor = mark_ground(&mut plate, &kinds)?;
    progress("hall", SAMPLES + 3, STEPS)?;

    // The walls, then the corners where they meet.
    let eye = plate.camera.position();
    let edge = floor_edge(&plate);
    let mut used = vec![false; edge.len()];
    let mut found = [None; 4];
    for i in [0, 2, 3, 1] {
        found[i] = fit(SIDES[i], &edge, [eye[0], eye[1]], &mut used);
    }
    let lines: Vec<(Side, Line)> = SIDES
        .iter()
        .zip(&found)
        .map(|(&side, line)| {
            let line = line.unwrap_or_else(|| {
                // Past the camera if it is on that side.
                let (beyond, _) = side.measure([eye[0], eye[1]]);
                Line {
                    distance: (beyond + 2.5).max(7.0),
                    skew: 0.0,
                }
            });
            (side, line)
        })
        .collect();
    // Far x, low y, near x, high y: once round the hall.
    let order = [0, 2, 1, 3];
    let corners: Vec<[f64; 2]> = (0..4)
        .map(|i| {
            let (a, b) = (lines[order[i]], lines[order[(i + 3) % 4]]);
            crossing(a, b).context("the hall's walls don't meet")
        })
        .collect::<Result<_>>()?;
    progress("hall", SAMPLES + 4, STEPS)?;

    // Walls run left to right seen from inside: corner i to corner i + 1 the way
    // round, turned if that order runs the wrong way.
    let turn = {
        let [a, b, c] = [corners[0], corners[1], corners[2]];
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let ends: Vec<([f64; 2], [f64; 2], bool)> = (0..4)
        .map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            let seen = found[order[i]].is_some();
            if turn > 0.0 {
                (b, a, seen)
            } else {
                (a, b, seen)
            }
        })
        .collect();
    let seen: Vec<_> = ends.iter().map(|&(a, b, _)| rows(&plate, a, b)).collect();
    let painted = paint(&seen);
    // The roof is hardly ever in sight, so it goes by the walls' upper part.
    let upper = painted
        .iter()
        .filter_map(|bands| bands.last())
        .map(|band| band.colour)
        .max_by_key(|c| c.iter().map(|&v| u32::from(v)).sum::<u32>())
        .context("no walls")?;
    let walls = ends
        .iter()
        .zip(painted)
        .map(|(&(a, b, found), bands)| Wall {
            a: a.map(|v| v as f32),
            b: b.map(|v| v as f32),
            found,
            bands,
        })
        .collect();
    let hall = Hall {
        stamp,
        walls,
        height: WALL_HEIGHT as f32,
        floor_colour: to_u8(floor.rgb()),
        boards: boards(&plate, &floor, &corners),
        upper_colour: upper,
    };
    library.save_reconstruction(id, FILE, &serde_json::to_vec(&hall)?)?;
    progress("hall", STEPS, STEPS)?;
    Ok(hall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_is_found_among_stray_points() {
        // The far wall at x = -12 - 0.05 (y - 9), and junk on the floor.
        let mut points: Vec<[f64; 2]> = (0..60)
            .map(|i| {
                let y = -2.0 + f64::from(i) * 0.4;
                [-12.0 - 0.05 * (y - 9.0) + f64::from(i % 3) * 0.05 - 0.05, y]
            })
            .collect();
        points.extend((0..25).map(|i| [-3.0 - f64::from(i % 7), f64::from(i) * 0.7]));
        let mut used = vec![false; points.len()];
        let line = fit(SIDES[0], &points, [15.0, 9.0], &mut used).unwrap();
        assert!(
            (line.distance - 12.0).abs() < 0.15 && (line.skew - 0.05).abs() < 0.015,
            "{line:?}"
        );
        assert!(used.iter().filter(|&&u| u).count() >= 60);
    }

    #[test]
    fn a_wall_has_the_colours_it_changes_between_and_a_door_leaves_no_mark() {
        let (brown, white) = ([150.0, 110.0, 60.0], [170.0, 175.0, 160.0]);
        let mut rows: Vec<Option<[f32; 3]>> = (0..180)
            .map(|j| Some(if j < 70 { brown } else { white }))
            .collect();
        rows[..10].fill(None);
        // The light on the upper part falls off, and a rail runs along it.
        for (j, row) in rows.iter_mut().enumerate().skip(70) {
            *row = row.map(|c| c.map(|v| v + (j as f32 - 125.0) * 0.2));
        }
        rows[120] = Some([20.0; 3]);
        let (found, _) = bands(&rows).unwrap();
        assert_eq!(found.len(), 2, "{found:?}");
        assert!((found[0].top - 3.5).abs() < 0.06, "{found:?}");
        assert_eq!(found[0].colour, [150, 110, 60]);

        let plain = vec![Some(white); 180];
        assert_eq!(bands(&plain).unwrap().0.len(), 1);
        assert!(bands(&[None; 180]).is_none());
    }

    #[test]
    fn windows_do_not_colour_a_wall() {
        let (brown, black, frame) = ([150.0, 110.0, 60.0], [20.0; 3], [210.0; 3]);
        let mut row = vec![brown; 40];
        row.extend(vec![black; 35]);
        row.extend(vec![frame; 25]);
        assert_eq!(commonest(&row), (brown, 0.4));
    }

    #[test]
    fn walls_painted_alike_match_and_a_curtain_stays() {
        let wall = |joint: usize, low: [f32; 3], high: [f32; 3]| -> Vec<Option<[f32; 3]>> {
            (0..180)
                .map(|j| Some(if j < joint { low } else { high }))
                .collect()
        };
        let (brown, white) = ([150.0, 110.0, 60.0], [170.0, 175.0, 160.0]);
        let walls = paint(&[
            (wall(70, brown, white), 0.9),
            (wall(80, brown.map(|v| v - 12.0), white.map(|v| v + 6.0)), 0.6),
            (wall(40, [25.0, 35.0, 70.0], [80.0, 105.0, 150.0]), 0.8),
            (vec![None; 180], 0.0),
        ]);
        assert_eq!(walls[1], walls[0]);
        assert_eq!(walls[0][0].colour, [150, 110, 60]);
        assert_eq!(walls[0][1].colour, [176, 181, 166]);
        assert!((walls[1][0].top - 3.5).abs() < 0.06);
        assert_eq!(walls[3], walls[0]);
        assert_eq!(walls[2][0].colour, [25, 35, 70]);
    }

    #[test]
    fn wood_is_told_from_a_painted_floor() {
        assert!(wooden([180.0, 151.0, 97.0]) && wooden([165.0, 144.0, 121.0]));
        assert!(!wooden([60.0, 110.0, 160.0]) && !wooden([80.0, 150.0, 90.0]));
        assert!(!wooden([190.0, 60.0, 50.0]) && !wooden([150.0, 150.0, 148.0]));
    }

    #[test]
    fn growing_marks_the_pixels_around() {
        let mut mask = vec![0u8; 25];
        mask[12] = NET;
        grow(&mut mask, 5, 5, NET, THING, 1);
        assert_eq!(mask.iter().filter(|&&m| m & THING != 0).count(), 9);
        assert_eq!(mask.iter().filter(|&&m| m & NET != 0).count(), 1);
    }
}
