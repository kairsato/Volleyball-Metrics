//! The hall the match was played in, made from the video itself. Pictures taken
//! across the whole video, with everyone left out, give the empty hall. A model
//! that knows floor from wall says where the floor stops, which is where the
//! walls are; a depth model, scaled to the floor, finds what stands on it. The
//! picture is laid on the floor and walls, what it can't see is filled in from
//! what it can, and standing things are cut out to stand where they were.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_geometry::Camera;
use vball_store::Library;
use vball_vision::depth::DepthModel;
use vball_vision::manifest::Manifest;
use vball_vision::runtime::Runtime;
use vball_vision::segment::{GRID, Segmenter};

use super::{DEPTH_MODEL, Progress, SEGMENT_MODEL};
use crate::technique::{Boxes, camera};

/// Changes when the hall is made differently, so it is made again.
const MADE: u32 = 6;
const FILE: &str = "hall.json";
/// Pictures the empty hall is made from.
const SAMPLES: usize = 48;
const STEPS: usize = SAMPLES + 12;
const WIDTH_CAP: u32 = 1920;
/// Metres a texel on the floor and walls.
const TEXEL: f64 = 0.025;
const WALL_HEIGHT: f64 = 9.0;
/// How far up a wall things left against it may reach, in metres.
const CLUTTER: f64 = 1.0;
/// The most standing things cut out.
const CARDS: usize = 40;
/// Nothing standing closer to the court than this is kept, so that the court
/// and its surrounds hold only the players.
const CLEAR: f64 = 2.5;

/// Changed too much between pictures to be trusted.
const GHOST: u8 = 1;
/// The net, its posts and antennas, which are built again in 3D.
const NET: u8 = 2;
/// Floor.
const GROUND: u8 = 4;
/// Something standing on the floor.
const THING: u8 = 8;
/// A thing or close beside one, kept off the floor and walls.
const NEAR_THING: u8 = 16;
/// Where enough around is coloured as the court floor is.
const FLOORY: u8 = 32;
/// A thing cut off by the picture's edge, so right by the camera.
const BY_LENS: u8 = 64;

/// ADE20K's numbers for what can be walked on.
const GROUND_KINDS: [usize; 12] = [3, 6, 9, 11, 13, 28, 29, 46, 52, 54, 91, 94];
/// And for things that stand on it: people, furniture, rails, posts, bags.
const STANDING_KINDS: [usize; 22] = [
    12, 15, 19, 23, 30, 31, 32, 33, 38, 41, 69, 75, 93, 95, 108, 110, 111, 112, 115, 119, 127, 138,
];

#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Ground {
    pub file: String,
    /// The floor covered, in court metres.
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

/// A wall from `a` to `b`, which run left to right seen from inside the hall.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Wall {
    pub file: String,
    pub a: [f32; 2],
    pub b: [f32; 2],
    /// Whether the floor's edge was seen there, rather than assumed.
    pub found: bool,
}

/// Something standing on the floor, cut from the picture.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Card {
    pub file: String,
    pub at: [f32; 2],
    /// The way its picture faces, towards the camera.
    pub facing: [f32; 2],
    pub width: f32,
    pub top: f32,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Hall {
    pub stamp: String,
    pub floor: Ground,
    pub walls: Vec<Wall>,
    pub height: f32,
    pub cards: Vec<Card>,
    pub floor_colour: [u8; 3],
    pub upper_colour: [u8; 3],
}

/// Whether a hall was made by another version of this code.
pub fn from_another(hall: &Hall) -> bool {
    hall.stamp.split(' ').next() != Some(MADE.to_string().as_str())
}

/// What a hall is made from; a change means making it again.
fn stamp(library: &Library, id: i64, models: &Path, camera: &Camera) -> Result<String> {
    let manifest = Manifest::read(models)?;
    let mut parts = vec![MADE.to_string()];
    for name in [DEPTH_MODEL, SEGMENT_MODEL] {
        parts.push(
            manifest
                .get(name)?
                .sha256
                .get(..12)
                .context("no checksum")?
                .to_string(),
        );
    }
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

    /// Where the line of sight through a pixel meets the floor.
    fn floor_under(&self, at: usize) -> Option<[f64; 2]> {
        let (x, y) = ((at % self.w) as f64 + 0.5, (at / self.w) as f64 + 0.5);
        self.camera.floor_point(self.lens(x, y))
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
    let mut frames = Vec::new();
    let mut seen = Vec::new();
    for (n, group) in times.chunks(4).enumerate() {
        // A few at once: each seek is its own FFmpeg.
        let read: Vec<Result<Option<vball_media::Frame>>> = std::thread::scope(|scope| {
            let handles: Vec<_> = group
                .iter()
                .map(|&t| {
                    scope.spawn(move || vball_media::stream(path, Some(t + start_s), w, h)?.read())
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("a reader panicked"))
                .collect()
        });
        for frame in read {
            let Some(frame) = frame? else { continue };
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
            frames.push(frame.rgb);
            seen.push(keep);
        }
        progress("hall", (n + 1) * 4, STEPS)?;
    }
    if frames.len() < 8 {
        bail!("too little of the video could be read to make the hall");
    }
    Ok(Samples {
        frames,
        clear: seen,
    })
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
                        pixel[c] = m;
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

/// Marks the floor: what the model calls floor, where enough around it is
/// coloured as the court is, which keeps out dark curtains it takes for floor.
/// Where the colour is right is marked too. Gives back the court's colour.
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
        if around[i] > 0.35 {
            *m |= if kinds[i] == 0 {
                FLOORY | GROUND
            } else {
                FLOORY
            };
        }
    }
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

fn within(polygon: &[[f64; 2]], p: [f64; 2], margin: f64) -> bool {
    // The hall is convex: inside means on the inner side of every wall.
    let n = polygon.len();
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    (0..n).all(|i| {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let cross = e[0] * (p[1] - a[1]) - e[1] * (p[0] - a[0]);
        cross * area.signum() >= margin * e[0].hypot(e[1])
    })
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

/// `values` with every bump narrower than `r` either side cut off: the least
/// around each, then the most around that.
fn opening(values: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    window(&window(values, w, h, r, f32::min), w, h, r, f32::max)
}

/// Inverse distance against the model's value, fitted so that what stands on
/// the floor, and lines, count for little.
fn fit_inverse(known: &[(f64, f64)]) -> Result<(f64, f64)> {
    let mut weights = vec![1.0; known.len()];
    let (mut a, mut b) = (0.0, 0.0);
    for _ in 0..20 {
        let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (&(d, inverse), &w) in known.iter().zip(&weights) {
            sw += w;
            sx += w * d;
            sy += w * inverse;
            sxx += w * d * d;
            sxy += w * d * inverse;
        }
        let det = sw * sxx - sx * sx;
        if det.abs() < 1e-12 {
            bail!("the depth model saw no depth in the floor");
        }
        a = (sw * sxy - sx * sy) / det;
        b = (sy - a * sx) / sw;
        let mut off: Vec<f32> = known
            .iter()
            .map(|&(d, v)| (a * d + b - v).abs() as f32)
            .collect();
        let scale = 1.4826 * f64::from(median(&mut off)) + 1e-9;
        for (w, &(d, v)) in weights.iter_mut().zip(known) {
            *w = 1.0 / (1.0 + ((a * d + b - v) / (2.0 * scale)).powi(2));
        }
    }
    Ok((a, b))
}

/// How far each cell of a look at part of the picture stands above the floor
/// around it.
struct Rise {
    width: usize,
    height: usize,
    over: Vec<f32>,
    /// Where on the floor plan each cell's point is.
    place: Vec<[f32; 2]>,
}

/// The depth model's depth for a crop, scaled so the floor in it comes out flat,
/// less the lower envelope of its surroundings. `None` if too little floor is
/// in the crop to scale by.
fn rise(model: &mut DepthModel, plate: &Plate, crop: [usize; 4]) -> Result<Option<Rise>> {
    let [x0, y0, cw, ch] = crop;
    let d = model.estimate(&plate.crop(crop), (cw as u32, ch as u32))?;
    let cells: Vec<(usize, [f64; 3], [f64; 3])> = (0..d.width * d.height)
        .map(|i| {
            let x = x0 as f64 + ((i % d.width) as f64 + 0.5) * cw as f64 / d.width as f64;
            let y = y0 as f64 + ((i / d.width) as f64 + 0.5) * ch as f64 / d.height as f64;
            let at = (y as usize).min(plate.h - 1) * plate.w + (x as usize).min(plate.w - 1);
            let (eye, ray) = plate.camera.sight(plate.lens(x, y));
            (at, eye, ray)
        })
        .collect();
    let known: Vec<(f64, f64)> = cells
        .iter()
        .zip(&d.values)
        .filter(|&(&(at, _, ray), _)| {
            plate.mask[at] & (GROUND | GHOST | NET) == GROUND && ray[2] < -1e-6
        })
        .map(|(&(_, eye, ray), &v)| (f64::from(v), ray[2] / -eye[2]))
        .collect();
    if known.len() < 500 {
        return Ok(None);
    }
    let (a, b) = fit_inverse(&known)?;
    let (z, place): (Vec<f32>, Vec<[f32; 2]>) = cells
        .iter()
        .zip(&d.values)
        .map(|(&(_, eye, ray), &v)| {
            let inverse = (a * f64::from(v) + b).max(1.0 / 90.0);
            let p: [f64; 3] = std::array::from_fn(|k| eye[k] + ray[k] / inverse);
            ((p[2] as f32).clamp(-2.0, 8.0), [p[0] as f32, p[1] as f32])
        })
        .unzip();
    let base = opening(&z, d.width, d.height, d.width / 22);
    Ok(Some(Rise {
        width: d.width,
        height: d.height,
        over: z.iter().zip(base).map(|(z, b)| z - b).collect(),
        place,
    }))
}

/// Marks what stands on the floor inside the walls: what stands out from it by
/// depth, in the whole picture or in closer looks that see far things larger,
/// and what the segmentation model calls a standing thing and depth agrees rises
/// at all. A line it calls a fence lies flat, and counts as floor. Gives back
/// where on the floor plan each pixel's point was found, closer looks first.
fn mark_things(
    plate: &mut Plate,
    model: &mut DepthModel,
    kinds: &[u8],
    floor: &FloorColour,
    hall: &[[f64; 2]],
) -> Result<Vec<[f32; 2]>> {
    let (w, h) = (plate.w, plate.h);
    let mut standing = vec![false; w * h];
    // Whether any look saw it rise at all.
    let mut raised = vec![false; w * h];
    let mut place = vec![[f32::NAN; 2]; w * h];
    if let Some(r) = rise(model, plate, [0, 0, w, h])? {
        for i in 0..w * h {
            let cell = (i / w) * r.height / h * r.width + (i % w) * r.width / w;
            standing[i] = r.over[cell] > 0.15;
            raised[i] = r.over[cell] > 0.05;
            place[i] = r.place[cell];
        }
    }
    let mut votes = vec![0u8; w * h];
    let mut looks = vec![0u8; w * h];
    let (tw, th) = (w / 3, h / 3);
    for &y0 in &spots(h, th, th / 2) {
        for &x0 in &spots(w, tw, tw / 2) {
            let Some(r) = rise(model, plate, [x0, y0, tw, th])? else {
                continue;
            };
            // Only the middle of each look, but right up to the picture's edges.
            let inner = |at: usize, side: usize, long: usize| {
                let margin = side / 8;
                (if at == 0 { 0 } else { at + margin })..(if at + side >= long {
                    long
                } else {
                    at + side - margin
                })
            };
            for y in inner(y0, th, h) {
                for x in inner(x0, tw, w) {
                    let cell = (y - y0) * r.height / th * r.width + (x - x0) * r.width / tw;
                    looks[y * w + x] += 1;
                    votes[y * w + x] += u8::from(r.over[cell] > 0.12);
                    raised[y * w + x] |= r.over[cell] > 0.05;
                    place[y * w + x] = r.place[cell];
                }
            }
        }
    }
    for i in 0..w * h {
        let closer = votes[i] > 0 && votes[i] * 2 >= looks[i];
        // Things against a wall are left to be painted on it.
        if (standing[i] || closer || (kinds[i] == 1 && raised[i]))
            && plate.mask[i] & NET == 0
            && plate.floor_under(i).is_some_and(|p| within(hall, p, 1.2))
        {
            plate.mask[i] |= THING;
        }
        if kinds[i] == 1 && !raised[i] && plate.mask[i] & FLOORY != 0 {
            plate.mask[i] |= GROUND;
        }
    }
    grow(&mut plate.mask, w, h, THING, NEAR_THING, 4);
    // Something right by the camera, a head say, has a blurred rim far wider
    // than that: clear well round it.
    for patch in by_lens(kinds, w, h) {
        patch.iter().for_each(|&i| plate.mask[i] |= BY_LENS);
    }
    grow(&mut plate.mask, w, h, BY_LENS, NEAR_THING, w / 48);
    // A thing's foot, where its rise is too slight to see, smears onto the
    // floor: clear a little below each thing, and further down what isn't floor
    // coloured, down to where it stands.
    let below = h / 80;
    for i in (0..w * h).rev() {
        if plate.mask[i] & THING != 0 {
            (1..=below)
                .map(|k| i + k * w)
                .take_while(|&j| j < w * h)
                .for_each(|j| plate.mask[j] |= NEAR_THING);
        }
    }
    for i in 0..w * h {
        if plate.mask[i] & THING == 0 || place[i][0].is_nan() {
            continue;
        }
        for at in foot(plate, i, place[i]) {
            if plate.mask[at] & THING == 0 && unlike_floor(plate, floor, at) {
                plate.mask[at] |= NEAR_THING;
            }
        }
    }
    Ok(place)
}

/// The shapes the model calls standing things that the picture's sides or bottom
/// cut off, so likely right by the camera. Thin ones are lines it mistook.
fn by_lens(kinds: &[u8], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut out = patches(kinds, w, h, 1);
    out.retain(|patch| {
        let (xs, ys): (Vec<usize>, Vec<usize>) = patch.iter().map(|&i| (i % w, i / w)).unzip();
        let ends = |v: &[usize]| {
            (
                v.iter().min().copied().unwrap_or(0),
                v.iter().max().copied().unwrap_or(0),
            )
        };
        let ((x0, x1), (y0, y1)) = (ends(&xs), ends(&ys));
        let edge = x0 == 0 || x1 + 1 == w || y1 + 1 == h;
        edge && patch.len() >= (w / 48).pow(2) && patch.len() * 3 >= (x1 - x0 + 1) * (y1 - y0 + 1)
    });
    out
}

/// The pixels from `i` down to where the point of the floor plan under it would
/// be, and a little past it, as that point is only as good as the depth.
fn foot(plate: &Plate, i: usize, place: [f32; 2]) -> Vec<usize> {
    let Some(q) = plate.project([f64::from(place[0]), f64::from(place[1]), 0.0]) else {
        return Vec::new();
    };
    let (x, y) = ((i % plate.w) as f64, (i / plate.w) as f64);
    let down = (q[1] - y).clamp(1.0, 80.0);
    let lean = (q[0] - x) / down;
    (1..=down as usize + 16)
        .filter_map(|k| {
            let p = [x + lean * (k as f64).min(down), y + k as f64];
            plate.inside(p, 0.0).then(|| plate.index(p))
        })
        .collect()
}

/// Whether a pixel is plainly neither floor nor a white line on it.
fn unlike_floor(plate: &Plate, floor: &FloorColour, at: usize) -> bool {
    let c: [f32; 3] = std::array::from_fn(|k| f32::from(plate.rgb[at * 3 + k]));
    floor.like(c) < 0.25 && luminance(c) < 180.0
}

fn png(w: usize, h: usize, alpha: bool, data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(if alpha {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(data)?;
    writer.finish()?;
    Ok(out)
}

fn to_u8(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// How many texels each is from an unseen one, up to `most`.
fn from_unseen(texels: &[Option<[f32; 3]>], w: usize, most: usize) -> Vec<usize> {
    let n = texels.len();
    let mut far: Vec<usize> = texels
        .iter()
        .map(|t| if t.is_some() { most } else { 0 })
        .collect();
    for k in 0..n {
        if k % w > 0 {
            far[k] = far[k].min(far[k - 1] + 1);
        }
        if k >= w {
            far[k] = far[k].min(far[k - w] + 1);
        }
    }
    for k in (0..n).rev() {
        if k % w + 1 < w {
            far[k] = far[k].min(far[k + 1] + 1);
        }
        if k + w < n {
            far[k] = far[k].min(far[k + w] + 1);
        }
    }
    far
}

/// Lays the fill where nothing was seen, blending into what was over a few texels.
fn blend(texels: &[Option<[f32; 3]>], w: usize, fill: impl Fn(usize) -> [f32; 3]) -> Vec<u8> {
    const OVER: usize = 6;
    let far = from_unseen(texels, w, OVER);
    let mut out = vec![0u8; texels.len() * 3];
    for (k, texel) in texels.iter().enumerate() {
        let under = fill(k);
        let colour = match texel {
            Some(seen) => {
                let f = far[k] as f32 / OVER as f32;
                std::array::from_fn(|c| under[c] + (seen[c] - under[c]) * f)
            }
            None => under,
        };
        out[k * 3..][..3].copy_from_slice(&to_u8(colour));
    }
    out
}

/// A colour for every texel: the seen ones, and where none were, the colours
/// around, smoothed over ever larger stretches.
fn smooth(texels: &[Option<[f32; 3]>], w: usize, h: usize, fallback: [f32; 3]) -> Vec<[f32; 3]> {
    let (colour, weight): (Vec<[f32; 3]>, Vec<f32>) = texels
        .iter()
        .map(|t| t.map_or(([0.0; 3], 0.0), |c| (c, 1.0)))
        .unzip();
    pull(&colour, &weight, w, h, fallback)
}

/// Push and pull: average down to half size, fill that, and take from it what
/// is missing at this size.
fn pull(
    colour: &[[f32; 3]],
    weight: &[f32],
    w: usize,
    h: usize,
    fallback: [f32; 3],
) -> Vec<[f32; 3]> {
    if weight.iter().all(|&v| v >= 1.0) {
        return colour.to_vec();
    }
    if w == 1 && h == 1 {
        return vec![if weight[0] > 0.0 { colour[0] } else { fallback }];
    }
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let mut half = vec![[0.0f32; 3]; hw * hh];
    let mut held = vec![0.0f32; hw * hh];
    for y in 0..h {
        for x in 0..w {
            let (at, to) = (y * w + x, (y / 2) * hw + x / 2);
            held[to] += weight[at];
            for c in 0..3 {
                half[to][c] += colour[at][c] * weight[at];
            }
        }
    }
    for (colour, held) in half.iter_mut().zip(held.iter_mut()) {
        if *held > 0.0 {
            colour.iter_mut().for_each(|v| *v /= *held);
        }
        *held = held.min(1.0);
    }
    let coarse = pull(&half, &held, hw, hh, fallback);
    (0..w * h)
        .map(|at| {
            let (x, y) = (at % w, at / w);
            let k = weight[at].min(1.0);
            if k >= 1.0 {
                return colour[at];
            }
            // Between the four coarse texels around.
            let (u, v) = ((x as f32 - 0.5) / 2.0, (y as f32 - 0.5) / 2.0);
            let (u, v) = (u.clamp(0.0, hw as f32 - 1.0), v.clamp(0.0, hh as f32 - 1.0));
            let (x0, y0) = (u as usize, v as usize);
            let (x1, y1) = ((x0 + 1).min(hw - 1), (y0 + 1).min(hh - 1));
            let (fx, fy) = (u.fract(), v.fract());
            std::array::from_fn(|c| {
                let top = coarse[y0 * hw + x0][c] * (1.0 - fx) + coarse[y0 * hw + x1][c] * fx;
                let bottom = coarse[y1 * hw + x0][c] * (1.0 - fx) + coarse[y1 * hw + x1][c] * fx;
                colour[at][c] * k + (top * (1.0 - fy) + bottom * fy) * (1.0 - k)
            })
        })
        .collect()
}

/// Where a tile `side` long, laid back and forth, is at `i`.
fn folded(i: isize, side: usize) -> usize {
    let t = i.rem_euclid(2 * side as isize) as usize;
    if t < side { t } else { 2 * side - 1 - t }
}

/// The side of the patch of boards laid over unseen floor, in texels.
const GRAIN: usize = 48;

/// The boards of a stretch of plain floor, as each texel's difference from its
/// surroundings, preferring one near the camera, where they are sharpest.
fn grain(
    texels: &[Option<[f32; 3]>],
    w: usize,
    h: usize,
    floor: &FloorColour,
) -> Option<Vec<[f32; 3]>> {
    if w < GRAIN || h < GRAIN {
        return None;
    }
    let plain: Vec<bool> = texels
        .iter()
        .map(|t| t.is_some_and(|c| floor.like(c) > 0.3))
        .collect();
    let mut best: Option<(f32, usize, usize)> = None;
    for y in (0..=h - GRAIN).step_by(16) {
        for x in (0..=w - GRAIN).step_by(16) {
            let cells =
                || (0..GRAIN).flat_map(move |j| (0..GRAIN).map(move |i| (y + j) * w + x + i));
            if !cells().all(|k| texels[k].is_some()) {
                continue;
            }
            let share = cells().filter(|&k| plain[k]).count() as f32 / (GRAIN * GRAIN) as f32;
            let score = share + 0.05 * x as f32 / w as f32;
            if share > 0.85 && best.is_none_or(|b| score > b.0) {
                best = Some((score, x, y));
            }
        }
    }
    let (_, x, y) = best?;
    let patch: Vec<[f32; 3]> = (0..GRAIN * GRAIN)
        .map(|k| texels[(y + k / GRAIN) * w + x + k % GRAIN].unwrap_or_default())
        .collect();
    let around: [Vec<f32>; 3] = std::array::from_fn(|c| {
        (0..GRAIN * GRAIN)
            .map(|k| {
                let (i, j) = (k % GRAIN, k / GRAIN);
                let (mut sum, mut n) = (0.0, 0.0);
                for jj in j.saturating_sub(6)..(j + 7).min(GRAIN) {
                    for ii in i.saturating_sub(6)..(i + 7).min(GRAIN) {
                        sum += patch[jj * GRAIN + ii][c];
                        n += 1.0;
                    }
                }
                sum / n
            })
            .collect()
    });
    Some(
        (0..GRAIN * GRAIN)
            .map(|k| std::array::from_fn(|c| patch[k][c] - around[c][k]))
            .collect(),
    )
}

/// How much lighter or darker what was seen is than what would fill it in (the
/// floor's mirror image, say), over stretches of 80 cm, going by where there
/// are both.
fn shifts(
    seen: &[Option<[f32; 3]>],
    mirror: &[Option<[f32; 3]>],
    w: usize,
    h: usize,
) -> Vec<[f32; 3]> {
    const BLOCK: usize = 32;
    let (bw, bh) = (w.div_ceil(BLOCK), h.div_ceil(BLOCK));
    let mut sum = vec![[0.0f32; 3]; bw * bh];
    let mut count = vec![0usize; bw * bh];
    for (k, (s, m)) in seen.iter().zip(mirror).enumerate() {
        if let (Some(s), Some(m)) = (s, m) {
            let block = k / w / BLOCK * bw + k % w / BLOCK;
            (0..3).for_each(|c| sum[block][c] += s[c] - m[c]);
            count[block] += 1;
        }
    }
    let blocks: Vec<Option<[f32; 3]>> = sum
        .iter()
        .zip(&count)
        .map(|(s, &n)| {
            (n >= BLOCK * BLOCK / 8).then(|| s.map(|v| (v / n as f32).clamp(-40.0, 40.0)))
        })
        .collect();
    let filled = smooth(&blocks, bw, bh, [0.0; 3]);
    (0..w * h)
        .map(|k| {
            let x = ((k % w) as f32 / BLOCK as f32 - 0.5).clamp(0.0, (bw - 1) as f32);
            let y = ((k / w) as f32 / BLOCK as f32 - 0.5).clamp(0.0, (bh - 1) as f32);
            let (x0, y0) = (x as usize, y as usize);
            let (x1, y1) = ((x0 + 1).min(bw - 1), (y0 + 1).min(bh - 1));
            let (fx, fy) = (x - x0 as f32, y - y0 as f32);
            std::array::from_fn(|c| {
                let top = filled[y0 * bw + x0][c] * (1.0 - fx) + filled[y0 * bw + x1][c] * fx;
                let bottom = filled[y1 * bw + x0][c] * (1.0 - fx) + filled[y1 * bw + x1][c] * fx;
                top * (1.0 - fy) + bottom * fy
            })
        })
        .collect()
}

/// The floor seen from above: the picture where the floor is seen; where it
/// isn't, its mirror image across the net or the middle of the court, as courts
/// tend to be; and elsewhere the colour around with the grain of the boards.
fn floor_texture(plate: &Plate, ground: &Ground, floor: &FloorColour) -> (usize, usize, Vec<u8>) {
    let w = ((f64::from(ground.x1 - ground.x0) / TEXEL).ceil() as usize).clamp(2, 2400);
    let h = ((f64::from(ground.y1 - ground.y0) / TEXEL).ceil() as usize).clamp(2, 2400);
    let reject = GHOST | NET | NEAR_THING;
    let spot = |k: usize| {
        let x = f64::from(ground.x0)
            + ((k % w) as f64 + 0.5) / w as f64 * f64::from(ground.x1 - ground.x0);
        let y = f64::from(ground.y0)
            + ((k / w) as f64 + 0.5) / h as f64 * f64::from(ground.y1 - ground.y0);
        [x, y]
    };
    let direct: Vec<Option<[f32; 3]>> = (0..w * h)
        .map(|k| {
            let [x, y] = spot(k);
            plate.see([x, y, 0.0], GROUND, reject)
        })
        .collect();
    let mirrored: Vec<Option<[f32; 3]>> = (0..w * h)
        .map(|k| {
            let [x, y] = spot(k);
            // Courts mirror; the hall beyond them may not.
            if !(-2.0..=11.0).contains(&x) || !(-2.0..=20.0).contains(&y) {
                return None;
            }
            [[x, 18.0 - y], [9.0 - x, y], [9.0 - x, 18.0 - y]]
                .iter()
                .filter_map(|&[a, b]| plate.see([a, b, 0.0], GROUND, reject))
                .find(|&c| floor.like(c) > 0.05 || luminance(c) > 170.0)
        })
        .collect();
    let shift = shifts(&direct, &mirrored, w, h);
    let texels: Vec<Option<[f32; 3]>> = (0..w * h)
        .map(|k| {
            direct[k].or_else(|| mirrored[k].map(|m| std::array::from_fn(|c| m[c] + shift[k][c])))
        })
        .collect();
    let under = smooth(&texels, w, h, floor.rgb());
    let boards = grain(&texels, w, h, floor);
    let out = blend(&texels, w, |k| {
        let Some(boards) = &boards else {
            return under[k];
        };
        let at = folded((k / w) as isize, GRAIN) * GRAIN + folded((k % w) as isize, GRAIN);
        std::array::from_fn(|c| under[k][c] + boards[at][c])
    });
    (w, h, out)
}

/// A wall's seen texels: width, height, and the colour where it was seen.
struct Texels {
    w: usize,
    h: usize,
    texels: Vec<Option<[f32; 3]>>,
}

/// A wall seen from inside, top row first, where the picture shows it.
fn wall_texture(plate: &Plate, a: [f64; 2], b: [f64; 2]) -> Texels {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let w = ((length / TEXEL).ceil() as usize).clamp(2, 2400);
    let h = (WALL_HEIGHT / TEXEL).ceil() as usize;
    let texels = (0..w * h)
        .map(|k| {
            let s = ((k % w) as f64 + 0.5) / w as f64;
            let z = WALL_HEIGHT * (1.0 - ((k / w) as f64 + 0.5) / h as f64);
            plate.see(
                [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, z],
                0,
                GROUND | GHOST | NET | NEAR_THING,
            )
        })
        .collect();
    Texels { w, h, texels }
}

/// The middle colour of each row that has enough seen.
fn rows_of(wall: &Texels) -> Vec<Option<[f32; 3]>> {
    wall.texels
        .chunks(wall.w)
        .map(|row| {
            let seen: Vec<[f32; 3]> = row.iter().flatten().copied().collect();
            (seen.len() * 12 >= wall.w).then(|| {
                std::array::from_fn(|c| median(&mut seen.iter().map(|p| p[c]).collect::<Vec<_>>()))
            })
        })
        .collect()
}

/// Fills rows without a colour from the nearest row below or above with one.
fn spread_rows(rows: &mut [Option<[f32; 3]>], fallback: [f32; 3]) {
    let known: Vec<(usize, [f32; 3])> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.map(|c| (i, c)))
        .collect();
    for (i, row) in rows.iter_mut().enumerate() {
        if row.is_none() {
            *row = Some(
                known
                    .iter()
                    .min_by_key(|k| k.0.abs_diff(i))
                    .map_or(fallback, |k| k.1),
            );
        }
    }
}

/// The columns of a wall that make the best sample of it to repeat where it
/// wasn't seen: the most seen, and the plainest, up to 4.5 m. With how good
/// they are, 1 being all seen and featureless.
fn sample_columns(wall: &Texels, width: usize) -> Option<(usize, f32)> {
    if wall.w < width {
        return None;
    }
    let low = wall.h / 2..wall.h;
    let columns: Vec<(f32, Option<f32>)> = (0..wall.w)
        .map(|i| {
            let seen: Vec<f32> = low
                .clone()
                .filter_map(|j| wall.texels[j * wall.w + i].map(luminance))
                .collect();
            let share = seen.len() as f32 / low.len() as f32;
            let mean = (!seen.is_empty()).then(|| seen.iter().sum::<f32>() / seen.len() as f32);
            (share, mean)
        })
        .collect();
    (0..=wall.w - width)
        .step_by(8)
        .map(|start| {
            let window = &columns[start..start + width];
            let share = window.iter().map(|c| c.0).sum::<f32>() / width as f32;
            let steps: Vec<f32> = window
                .windows(2)
                .filter_map(|p| Some((p[1].1? - p[0].1?).abs()))
                .collect();
            let busy = steps.iter().sum::<f32>() / steps.len().max(1) as f32;
            (start, share - busy / 40.0)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// A wall's texels without what is left against its foot, bags say, to fill
/// unseen parts from: each column there is the wall above it, shaded as its row
/// mostly is. So joints and doors run down to the floor, and skirting stays.
fn without_clutter(wall: &Texels) -> Texels {
    let reach = (CLUTTER / TEXEL) as usize;
    let foot = wall.h.saturating_sub(reach);
    let middle_of = |seen: &[[f32; 3]]| -> [f32; 3] {
        std::array::from_fn(|c| median(&mut seen.iter().map(|p| p[c]).collect::<Vec<_>>()))
    };
    let above: Vec<Option<[f32; 3]>> = (0..wall.w)
        .map(|x| {
            let seen: Vec<[f32; 3]> = (foot.saturating_sub(reach)..foot)
                .filter_map(|y| wall.texels[y * wall.w + x])
                .collect();
            (!seen.is_empty()).then(|| middle_of(&seen))
        })
        .collect();
    let mut texels = wall.texels.clone();
    // A row mostly unseen may show little but bags, so keeps the shade above.
    let mut shade = [0.0; 3];
    for y in foot..wall.h {
        let off: Vec<[f32; 3]> = (0..wall.w)
            .filter_map(|x| wall.texels[y * wall.w + x].zip(above[x]))
            .map(|(t, above)| std::array::from_fn(|c| t[c] - above[c]))
            .collect();
        if off.len() * 4 >= wall.w {
            shade = middle_of(&off);
        }
        for (x, above) in above.iter().enumerate() {
            if let Some(above) = above {
                texels[y * wall.w + x] = Some(std::array::from_fn(|c| above[c] + shade[c]));
            }
        }
    }
    Texels {
        w: wall.w,
        h: wall.h,
        texels,
    }
}

/// Finishes the walls, which go once round the hall: unseen parts repeat a plain
/// sample of the same wall, else of the wall facing it, else of the best-seen
/// one, and failing that take the colour seen at that height.
fn finish_walls(walls: &[Texels]) -> (Vec<Vec<u8>>, [f32; 3]) {
    const SAMPLE: usize = 100;
    // What stands against a wall stays where it was seen and nowhere else.
    let plain: Vec<Texels> = walls.iter().map(without_clutter).collect();
    let rows: Vec<Vec<Option<[f32; 3]>>> = plain.iter().map(rows_of).collect();
    // What the best-seen wall shows at each height stands in for the unseen.
    let height = walls.first().map_or(0, |w| w.h);
    let mut shared: Vec<Option<[f32; 3]>> = (0..height)
        .map(|j| {
            let best = (0..walls.len())
                .filter(|&i| rows[i][j].is_some())
                .max_by_key(|&i| {
                    walls[i].texels[j * walls[i].w..(j + 1) * walls[i].w]
                        .iter()
                        .flatten()
                        .count()
                })?;
            rows[best][j]
        })
        .collect();
    spread_rows(&mut shared, [150.0, 130.0, 100.0]);
    // Chosen by what was really seen, filled from the cleared copy.
    let samples: Vec<Option<(usize, f32)>> =
        walls.iter().map(|w| sample_columns(w, SAMPLE)).collect();
    let best = (0..walls.len())
        .filter_map(|i| samples[i].map(|(start, score)| (i, start, score)))
        .filter(|&(_, _, score)| score > 0.3)
        .max_by(|a, b| a.2.total_cmp(&b.2));
    let out = walls
        .iter()
        .enumerate()
        .map(|(i, wall)| {
            let good = |j: usize| {
                samples[j]
                    .filter(|&(_, score)| score > 0.3)
                    .map(|(start, _)| (j, start))
            };
            let from = good(i)
                .or_else(|| good((i + 2) % walls.len()))
                .or(best.map(|(j, start, _)| (j, start)));
            let under: Vec<Option<[f32; 3]>> = (0..wall.w * wall.h)
                .map(|k| {
                    let (x, y) = (k % wall.w, k / wall.w);
                    from.and_then(|(j, start)| {
                        let at = start + folded(x as isize - start as isize, SAMPLE);
                        plain[j].texels[y * plain[j].w + at]
                    })
                    .or(rows[i][y])
                    .or(shared[y])
                })
                .collect();
            // Shaded as what was seen round about is.
            let shift = shifts(&wall.texels, &under, wall.w, wall.h);
            blend(&wall.texels, wall.w, |k| {
                let c = under[k].unwrap_or([200.0; 3]);
                std::array::from_fn(|n| c[n] + shift[k][n])
            })
        })
        .collect();
    (out, shared.first().copied().flatten().unwrap_or([200.0; 3]))
}

/// A card with its picture, `width` x `height` RGBA.
struct Cut {
    card: Card,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// How far a court point is from the court.
fn from_court(p: [f64; 2]) -> f64 {
    let dx = (-p[0]).max(p[0] - 9.0).max(0.0);
    let dy = (-p[1]).max(p[1] - 18.0).max(0.0);
    dx.hypot(dy)
}

/// The hall's wall direction nearest `along`, if it is within `most` radians.
fn wall_way(hall: &[[f64; 2]], along: [f64; 2], most: f64) -> Option<[f64; 2]> {
    (0..hall.len())
        .filter_map(|i| {
            let (a, b) = (hall[i], hall[(i + 1) % hall.len()]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
            let way = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let off = (way[0] * along[0] + way[1] * along[1])
                .abs()
                .min(1.0)
                .acos();
            (off <= most).then_some((off, way))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, way)| way)
}

/// Stands each thing up as a flat cut-out, textured so that from the camera it
/// looks just as filmed. A wide thing, a row of barriers say, runs across the
/// view, so it stands along the wall direction nearest that, and floor showing
/// through it is left clear; others face the camera.
fn cards(plate: &Plate, place: &[[f32; 2]], floor: &FloorColour, hall: &[[f64; 2]]) -> Vec<Cut> {
    let (w, h) = (plate.w, plate.h);
    let eye = plate.camera.position();
    let mut found = patches(&plate.mask, w, h, THING);
    found.retain(|p| p.len() >= 150);
    found.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut out: Vec<Cut> = Vec::new();
    for patch in found {
        if out.len() == CARDS {
            break;
        }
        let mut lowest = std::collections::BTreeMap::new();
        for &i in &patch {
            let row = lowest.entry(i % w).or_insert(0);
            *row = (*row).max(i / w);
        }
        let left = lowest.keys().next().copied().unwrap_or(0);
        let right = lowest.keys().next_back().copied().unwrap_or(0);
        let top_row = patch.iter().map(|i| i / w).min().unwrap_or(0);
        let bottom_row = patch.iter().map(|i| i / w).max().unwrap_or(0);
        if bottom_row - top_row < 10 {
            continue;
        }
        let wide = right - left > 2 * (bottom_row - top_row);
        // Where the depth model puts its points; its lowest pixels often
        // aren't where it stands, the foot being too slight to see.
        let places: Vec<[f64; 2]> = patch
            .iter()
            .step_by(3)
            .filter(|&&i| !place[i][0].is_nan())
            .map(|&i| place[i].map(f64::from))
            .collect();
        if places.is_empty() {
            continue;
        }
        let middle_of = [0, 1].map(|k| {
            f64::from(median(
                &mut places.iter().map(|p| p[k] as f32).collect::<Vec<_>>(),
            ))
        });
        let to_eye = [eye[0] - middle_of[0], eye[1] - middle_of[1]];
        let len = to_eye[0].hypot(to_eye[1]).max(1e-6);
        let facing_eye = [-to_eye[1] / len, to_eye[0] / len];
        let at = middle_of;
        let along = if wide {
            wall_way(hall, facing_eye, 0.8).unwrap_or(facing_eye)
        } else {
            facing_eye
        };
        let mut facing = [along[1], -along[0]];
        if facing[0] * (eye[0] - at[0]) + facing[1] * (eye[1] - at[1]) < 0.0 {
            facing = [-facing[0], -facing[1]];
        }
        // Columns run left to right as seen from in front.
        let across = [-facing[1], facing[0]];
        let on_plane = |i: usize| {
            let (from, ray) = plate
                .camera
                .sight(plate.lens((i % w) as f64 + 0.5, (i / w) as f64 + 0.5));
            let denom = ray[0] * facing[0] + ray[1] * facing[1];
            (denom.abs() > 1e-6).then(|| {
                let k = ((at[0] - from[0]) * facing[0] + (at[1] - from[1]) * facing[1]) / denom;
                let p: [f64; 3] = std::array::from_fn(|c| from[c] + ray[c] * k);
                (
                    ((p[0] - at[0]) * across[0] + (p[1] - at[1]) * across[1]) as f32,
                    p[2] as f32,
                )
            })
        };
        let spots: Vec<(f32, f32)> = patch
            .iter()
            .step_by(3)
            .filter_map(|&i| on_plane(i))
            .collect();
        if spots.len() < 4 {
            continue;
        }
        let mut s: Vec<f32> = spots.iter().map(|p| p.0).collect();
        let mut z: Vec<f32> = spots.iter().map(|p| p.1).collect();
        s.sort_by(f32::total_cmp);
        z.sort_by(f32::total_cmp);
        let pick = |v: &[f32], q: f32| f64::from(v[((v.len() - 1) as f32 * q) as usize]);
        let (low, high) = (pick(&s, 0.005), pick(&s, 0.995));
        let (width, top) = (high - low, pick(&z, 0.99).min(3.5));
        if !(0.1..=30.0).contains(&width) || !(0.15..=3.5).contains(&top) {
            continue;
        }
        let middle = (low + high) / 2.0;
        let at = [at[0] + across[0] * middle, at[1] + across[1] * middle];
        if !within(hall, at, 0.2) || from_court(at) < CLEAR {
            continue;
        }
        let cw = ((width / 0.015) as usize).clamp(8, 2048);
        let ch = ((top / 0.015) as usize).clamp(8, 256);
        let mut inside: HashSet<usize> = patch.iter().copied().collect();
        // Its legs and foot, down to the floor.
        for &i in &patch {
            if !place[i][0].is_nan() {
                inside.extend(
                    foot(plate, i, at.map(|v| v as f32))
                        .into_iter()
                        .filter(|&j| unlike_floor(plate, floor, j)),
                );
            }
        }
        if wide {
            // What shows floor, or a line painted on it, is seen through.
            inside.retain(|&i| {
                let c: [f32; 3] = std::array::from_fn(|k| f32::from(plate.rgb[i * 3 + k]));
                floor.like(c) < 0.1 && luminance(c) < 160.0
            });
        }
        // Mostly floor and lines is something flat taken for standing.
        if inside
            .iter()
            .filter(|&&i| unlike_floor(plate, floor, i))
            .count()
            * 10
            < inside.len() * 3
        {
            continue;
        }
        // A sliver beside the net is an edge of its posts or antennas, which
        // are built in 3D.
        let by_net = |i: usize| {
            let (x, row) = (i % w, i - i % w);
            (x.saturating_sub(8)..(x + 9).min(w)).any(|x| plate.mask[row + x] & NET != 0)
        };
        if width < 0.5 && patch.iter().any(|&i| by_net(i)) {
            continue;
        }
        let mut rgba = vec![0u8; cw * ch * 4];
        let mut any = 0;
        for j in 0..ch {
            let z = top * (1.0 - (j as f64 + 0.5) / ch as f64);
            for i in 0..cw {
                let s = ((i as f64 + 0.5) / cw as f64 - 0.5) * width;
                let p = [at[0] + across[0] * s, at[1] + across[1] * s, z];
                let Some(q) = plate.project(p) else { continue };
                if !plate.inside(q, 1.0) || !inside.contains(&plate.index(q)) {
                    continue;
                }
                let c = to_u8(plate.colour(q));
                rgba[(j * cw + i) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                any += 1;
            }
        }
        if any * 20 < cw * ch {
            continue;
        }
        let card = Card {
            file: format!("card-{}.png", out.len()),
            at: at.map(|v| v as f32),
            facing: facing.map(|v| v as f32),
            width: width as f32,
            top: top as f32,
        };
        out.push(Cut {
            card,
            width: cw,
            height: ch,
            rgba,
        });
    }
    out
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

    let mut depth = DepthModel::open(manifest.get(DEPTH_MODEL)?, models, runtime)?;
    let place = mark_things(&mut plate, &mut depth, &kinds, &floor, &corners)?;
    drop(depth);
    progress("hall", SAMPLES + 8, STEPS)?;
    let ground = Ground {
        file: "floor.png".into(),
        x0: corners.iter().map(|c| c[0]).fold(f64::INFINITY, f64::min) as f32,
        y0: corners.iter().map(|c| c[1]).fold(f64::INFINITY, f64::min) as f32,
        x1: corners
            .iter()
            .map(|c| c[0])
            .fold(f64::NEG_INFINITY, f64::max) as f32,
        y1: corners
            .iter()
            .map(|c| c[1])
            .fold(f64::NEG_INFINITY, f64::max) as f32,
    };
    let (fw, fh, floor_pixels) = floor_texture(&plate, &ground, &floor);
    library.save_reconstruction(id, &ground.file, &png(fw, fh, false, &floor_pixels)?)?;
    progress("hall", SAMPLES + 9, STEPS)?;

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
    let textures: Vec<Texels> = ends
        .iter()
        .map(|&(a, b, _)| wall_texture(&plate, a, b))
        .collect();
    let (finished, upper) = finish_walls(&textures);
    let mut walls = Vec::new();
    for (i, ((texture, pixels), &(a, b, seen))) in
        textures.iter().zip(&finished).zip(&ends).enumerate()
    {
        let file = format!("wall-{i}.png");
        library.save_reconstruction(id, &file, &png(texture.w, texture.h, false, pixels)?)?;
        walls.push(Wall {
            file,
            a: a.map(|v| v as f32),
            b: b.map(|v| v as f32),
            found: seen,
        });
    }
    progress("hall", SAMPLES + 10, STEPS)?;

    let mut stood = Vec::new();
    for cut in cards(&plate, &place, &floor, &corners) {
        library.save_reconstruction(
            id,
            &cut.card.file,
            &png(cut.width, cut.height, true, &cut.rgba)?,
        )?;
        stood.push(cut.card);
    }
    let hall = Hall {
        stamp,
        floor: ground,
        walls,
        height: WALL_HEIGHT as f32,
        cards: stood,
        floor_colour: to_u8(floor.rgb()),
        upper_colour: to_u8(upper),
    };
    library.save_reconstruction(id, FILE, &serde_json::to_vec(&hall)?)?;
    progress("hall", STEPS, STEPS)?;
    Ok(hall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_cross_and_the_hall_holds_its_middle() {
        let lines: Vec<(Side, Line)> = SIDES
            .iter()
            .map(|&s| {
                (
                    s,
                    Line {
                        distance: 5.0,
                        skew: 0.0,
                    },
                )
            })
            .collect();
        let order = [0, 2, 1, 3];
        let corners: Vec<[f64; 2]> = (0..4)
            .map(|i| crossing(lines[order[i]], lines[order[(i + 3) % 4]]).unwrap())
            .collect();
        assert!(within(&corners, [4.5, 9.0], 1.0), "{corners:?}");
        assert!(!within(&corners, [-5.5, 9.0], 0.0), "{corners:?}");
        assert!(!within(&corners, [-4.5, 9.0], 1.0), "{corners:?}");
    }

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
    fn a_blob_cut_off_by_the_edge_is_by_the_lens_and_a_line_is_not() {
        let (w, h) = (480, 240);
        let mut kinds = vec![0u8; w * h];
        // A round thing on the right edge, a line running down to the left one.
        for y in 0..h {
            for x in 0..w {
                if (x as f32 - 479.0).hypot(y as f32 - 100.0) < 30.0
                    || (x < 200 && y.abs_diff(150 + x / 4) <= 1)
                {
                    kinds[y * w + x] = 1;
                }
            }
        }
        let found = by_lens(&kinds, w, h);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains(&(100 * w + 479)));
    }

    #[test]
    fn a_bag_against_a_wall_is_left_out_and_joints_and_skirting_stay() {
        let (w, h) = (40, 360);
        let (brown, black, dark) = ([150.0, 110.0, 60.0], [20.0, 20.0, 20.0], [90.0, 60.0, 30.0]);
        let mut texels = vec![Some(brown); w * h];
        for y in 0..h {
            texels[y * w + 20] = Some(dark);
        }
        texels[(h - 5) * w..].fill(Some(dark));
        for y in h - 30..h - 12 {
            texels[y * w + 5..y * w + 10].fill(Some(black));
        }
        let plain = without_clutter(&Texels { w, h, texels }).texels;
        assert_eq!(plain[(h - 20) * w + 7], Some(brown));
        assert_eq!(plain[(h - 20) * w + 11], Some(brown));
        assert_eq!(plain[(h - 20) * w + 20], Some(dark));
        assert_eq!(plain[(h - 2) * w + 3], Some(dark));
    }

    #[test]
    fn growing_marks_the_pixels_around() {
        let mut mask = vec![0u8; 25];
        mask[12] = THING;
        grow(&mut mask, 5, 5, THING, NEAR_THING, 1);
        assert_eq!(mask.iter().filter(|&&m| m & NEAR_THING != 0).count(), 9);
        assert_eq!(mask.iter().filter(|&&m| m & THING != 0).count(), 1);
    }

    #[test]
    fn opening_keeps_a_slope_and_cuts_off_a_bump() {
        let (w, h) = (60, 40);
        let mut values: Vec<f32> = (0..w * h)
            .map(|i| (i % w) as f32 * 0.01 + (i / w) as f32 * 0.02)
            .collect();
        values[20 * w + 30] += 1.0;
        values[20 * w + 31] += 1.0;
        let base = opening(&values, w, h, 3);
        assert!(values[20 * w + 30] - base[20 * w + 30] > 0.9);
        assert!((values[10 * w + 10] - base[10 * w + 10]).abs() < 0.1);
    }

    #[test]
    fn unseen_texels_take_the_colour_around() {
        let (w, h) = (16, 16);
        let texels: Vec<Option<[f32; 3]>> = (0..w * h)
            .map(|k| {
                let (x, y) = (k % w, k / w);
                (!(5..11).contains(&x) || !(5..11).contains(&y)).then_some([80.0, 90.0, 100.0])
            })
            .collect();
        for c in smooth(&texels, w, h, [0.0; 3]) {
            assert!(
                (c[0] - 80.0).abs() < 1.0 && (c[2] - 100.0).abs() < 1.0,
                "{c:?}"
            );
        }
    }

    #[test]
    fn a_tile_folds_back_and_forth() {
        let folds: Vec<usize> = (-3..8).map(|i| folded(i, 3)).collect();
        assert_eq!(folds, [2, 1, 0, 0, 1, 2, 2, 1, 0, 0, 1]);
    }
}
