//! The bodies of one rally. Each player is read through it by a 3D pose model,
//! and stood on the court: under their feet, lifted when they jump, and turned
//! the way the camera saw them.

mod arms;
mod close;
pub(super) mod motion;
mod portrait;
mod read;
mod views;
pub use close::{Close, build_close, load_close};
pub use views::player_views;

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_geometry::Camera;
use vball_store::Library;
use vball_vision::manifest::Manifest;
use vball_vision::motion::MotionModel;
use vball_vision::pose3d::{Pose3d, Pose3dModel};
use vball_vision::runtime::Runtime;

use super::{POSE3D_MODEL, Progress, hidden, smooth};
use crate::interpolate::person_could;
use crate::technique::{Boxes, camera};

/// Changes when bodies are worked out differently, so they are made again.
const MADE: u32 = 11;
/// Numbers from here up are for players nobody is named on.
pub const UNNAMED: u16 = 10_000;
/// How long a track can go unseen and still be carried on.
const SAME_MS: i64 = 600;
/// Pictures read a second.
const RATE: f64 = 30.0;
/// The fewest readings that make a body of their own.
const LEAST: usize = 5;
/// Read before and after the rally, so it starts and ends in motion.
const MARGIN_MS: i64 = 600;
/// The most people read, those on screen longest first.
const PEOPLE: usize = 16;
/// Read at once by the first model. More would be no quicker.
const TOGETHER: usize = 16;

/// The model's points kept: the body (COCO's 17), big toes, heels, and for each
/// hand the knuckles of the middle, first and little fingers.
pub const KEPT: [usize; 27] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 20, 19, 22, 100, 121, 96, 117,
    108, 129,
];
const LS: usize = 5;
const RS: usize = 6;
const LH: usize = 11;
const RH: usize = 12;
const LK: usize = 13;
const RK: usize = 14;
const LA: usize = 15;
const RA: usize = 16;
/// The feet's kept points, and how high each is off the floor when standing.
const FEET: [(usize, f64); 6] = [
    (15, 0.09),
    (16, 0.09),
    (17, 0.02),
    (18, 0.02),
    (19, 0.03),
    (20, 0.03),
];

#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct PoseFrame {
    #[ts(type = "number")]
    pub t_ms: i64,
    /// Where they stood (under the hips), in court metres.
    pub at: [f32; 2],
    /// How far their feet were off the floor.
    pub lift: f32,
    /// The kept points around the middle of the hips, in millimetres: x, y, z
    /// each. See `KEPT` for which they are.
    pub joints: Vec<i16>,
    /// How sure the model was of the body, 0 to 1; nought for one predicted
    /// while they were out of sight.
    pub sure: f32,
    /// Where their movement was read as a whole: which way each bone is turned
    /// from arms straight out, y up and z ahead, as the first three numbers of
    /// a quaternion in ten-thousandths. See `motion::TURNED` for which bones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub turns: Option<Vec<i16>>,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Body {
    pub person: u16,
    pub height: f32,
    /// The colours they wore, as seen in the video.
    pub shirt: Option<[u8; 3]>,
    pub shorts: Option<[u8; 3]>,
    pub hair: Option<[u8; 3]>,
    pub frames: Vec<PoseFrame>,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Bodies {
    pub stamp: String,
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    pub people: Vec<Body>,
}

pub(crate) fn file(from_ms: i64, to_ms: i64) -> String {
    format!("rally-{from_ms}-{to_ms}.json")
}

/// How well box `b` carries on from `a`, if it could: by how much they overlap,
/// or how near their feet are, for someone quick. `aspect` is width to height.
fn follows(a: [f32; 4], b: [f32; 4], aspect: f32) -> Option<f32> {
    let area = |r: [f32; 4]| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
    let shared = area([
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]);
    let overlap = shared / (area(a) + area(b) - shared).max(1e-9);
    let apart = (((a[0] + a[2]) - (b[0] + b[2])) / 2.0 * aspect).hypot(a[3] - b[3]);
    let reach = 0.4 * (a[3] - a[1]);
    (overlap > 0.2 || apart < reach).then(|| overlap + (1.0 - apart / reach.max(1e-6)).max(0.0))
}

struct Followed {
    id: u16,
    t_ms: i64,
    bbox: [f32; 4],
}

/// Every box from `from` to `to`, those nobody is named on given to whoever
/// they carry on: a named player who was missing, or else a number from
/// `UNNAMED` up.
fn everyone(boxes: &Boxes, aspect: f32, from: i64, to: i64) -> Boxes {
    let mut tracks: Vec<Followed> = Vec::new();
    // Numbers given to players who were named later.
    let mut renamed: BTreeMap<u16, u16> = BTreeMap::new();
    let mut next = UNNAMED;
    let mut out: BTreeMap<i64, Vec<(u16, [f32; 4])>> = BTreeMap::new();
    for (t_ms, all) in boxes.frames(from, to) {
        let mut taken: BTreeSet<usize> = BTreeSet::new();
        let near = |tracks: &[Followed], taken: &BTreeSet<usize>, bbox, unnamed_only: bool| {
            tracks
                .iter()
                .enumerate()
                .filter(|(i, k)| {
                    !taken.contains(i)
                        && t_ms - k.t_ms <= SAME_MS
                        && (!unnamed_only || k.id >= UNNAMED)
                })
                .filter_map(|(i, k)| follows(k.bbox, bbox, aspect).map(|score| (score, i)))
                .max_by(|a, b| a.0.total_cmp(&b.0))
        };
        for &(id, bbox) in all.iter().filter(|b| b.0 != 0) {
            let at = tracks.iter().position(|k| k.id == id).or_else(|| {
                let (_, i) = near(&tracks, &taken, bbox, true)?;
                renamed.insert(tracks[i].id, id);
                Some(i)
            });
            match at {
                Some(i) => {
                    tracks[i] = Followed { id, t_ms, bbox };
                    taken.insert(i);
                }
                None => {
                    taken.insert(tracks.len());
                    tracks.push(Followed { id, t_ms, bbox });
                }
            }
            out.entry(t_ms).or_default().push((id, bbox));
        }
        for &(_, bbox) in all.iter().filter(|b| b.0 == 0) {
            let id = match near(&tracks, &taken, bbox, false) {
                Some((_, i)) => {
                    tracks[i].t_ms = t_ms;
                    tracks[i].bbox = bbox;
                    taken.insert(i);
                    tracks[i].id
                }
                None => {
                    taken.insert(tracks.len());
                    tracks.push(Followed {
                        id: next,
                        t_ms,
                        bbox,
                    });
                    next = next.saturating_add(1);
                    next - 1
                }
            };
            out.entry(t_ms).or_default().push((id, bbox));
        }
    }
    for list in out.values_mut() {
        for (id, _) in list {
            *id = renamed.get(id).copied().unwrap_or(*id);
        }
    }
    Boxes::new(out)
}

/// Who to read: the named people on screen longest, then unnamed ones who stayed
/// by the court a while.
fn people(boxes: &Boxes, camera: &Camera, from: i64, to: i64) -> Vec<u16> {
    // Sightings, how many of them by the court, and first and last.
    let mut seen: BTreeMap<u16, (usize, usize, i64, i64)> = BTreeMap::new();
    for (t, all) in boxes.frames(from, to) {
        for &(person, bbox) in all.iter().filter(|b| b.0 != 0) {
            let foot = [
                f64::from(bbox[0] + bbox[2]) / 2.0 * camera.width,
                f64::from(bbox[3]) * camera.height,
            ];
            let margin = if person >= UNNAMED { 1.5 } else { 4.0 };
            let by = camera.floor_point(foot).is_some_and(|p| {
                (-margin..=9.0 + margin).contains(&p[0])
                    && (-margin - 2.0..=20.0 + margin).contains(&p[1])
            });
            let entry = seen.entry(person).or_insert((0, 0, t, t));
            entry.0 += 1;
            entry.1 += usize::from(by);
            entry.3 = t;
        }
    }
    let mut out: Vec<(bool, usize, u16)> = seen
        .into_iter()
        .filter(|&(p, (n, by, first, last))| {
            if p >= UNNAMED {
                by * 2 > n && last - first >= 1000
            } else {
                by > 0
            }
        })
        .map(|(p, (n, ..))| (p >= UNNAMED, n, p))
        .collect();
    out.sort_by_key(|&(unnamed, n, p)| (unnamed, std::cmp::Reverse(n), p));
    out.into_iter().take(PEOPLE).map(|(_, _, p)| p).collect()
}

/// For each of `people`, when their box would be filled in between two
/// sightings too far apart to be one body.
fn leaps(
    boxes: &Boxes,
    people: &[u16],
    from: i64,
    to: i64,
    tall_over_wide: f32,
) -> Vec<Vec<(i64, i64)>> {
    let mut last: Vec<Option<(i64, [f32; 4])>> = vec![None; people.len()];
    let mut out = vec![Vec::new(); people.len()];
    for (t, all) in boxes.frames(from, to) {
        for (slot, &person) in people.iter().enumerate() {
            let Some(&(_, bbox)) = all.iter().find(|b| b.0 == person) else {
                continue;
            };
            if let Some((then, was)) = last[slot]
                && !person_could(was, bbox, t - then, tall_over_wide)
            {
                out[slot].push((then, t));
            }
            last[slot] = Some((t, bbox));
        }
    }
    out
}

/// Splits one number's readings into those that could each be one body, each
/// with where it was seen: a number given to two people shows as a leap.
fn apart<T>(readings: Vec<(i64, [f32; 4], T)>, tall_over_wide: f32) -> Vec<Vec<T>> {
    let mut out: Vec<Vec<T>> = Vec::new();
    // Where each was last.
    let mut last: Vec<(i64, [f32; 4])> = Vec::new();
    for (t, bbox, reading) in readings {
        let found = (0..last.len())
            .filter(|&k| person_could(last[k].1, bbox, t - last[k].0, tall_over_wide))
            .max_by_key(|&k| last[k].0);
        match found {
            Some(k) => {
                last[k] = (t, bbox);
                out[k].push(reading);
            }
            None => {
                last.push((t, bbox));
                out.push(vec![reading]);
            }
        }
    }
    out.retain(|part| part.len() >= LEAST);
    out
}

/// Puts the parts of each number back together. Where two overlap in time the
/// longer is kept, as one number can't be shown in two places.
fn rejoin(mut bodies: Vec<Body>, order: &[u16]) -> Vec<Body> {
    bodies.sort_by_key(|b| std::cmp::Reverse(b.frames.len()));
    let mut out: Vec<(Body, Vec<(i64, i64)>)> = Vec::new();
    for mut body in bodies {
        let at = out.iter().position(|o| o.0.person == body.person);
        if let Some(at) = at {
            body.frames
                .retain(|f| !out[at].1.iter().any(|s| (s.0..=s.1).contains(&f.t_ms)));
        }
        let Some((first, last)) = body.frames.first().zip(body.frames.last()) else {
            continue;
        };
        let span = (first.t_ms, last.t_ms);
        match at {
            Some(at) => {
                out[at].0.frames.append(&mut body.frames);
                out[at].1.push(span);
            }
            None => out.push((body, vec![span])),
        }
    }
    let mut out: Vec<Body> = out.into_iter().map(|o| o.0).collect();
    for body in &mut out {
        body.frames.sort_by_key(|f| f.t_ms);
    }
    out.sort_by_key(|b| order.iter().position(|&p| p == b.person));
    out
}

fn touches(library: &Library, id: i64, from: i64, to: i64) -> Result<Vec<hidden::Played>> {
    Ok(crate::events::saved(library, id)?
        .into_iter()
        .flat_map(|g| g.rallies)
        .filter(|r| !r.void)
        .flat_map(|r| r.touches)
        .filter(|t| (from - 1000..=to + 1000).contains(&t.t_ms))
        .map(|t| hidden::Played {
            t_ms: t.t_ms,
            person: t.person,
            at: t.from.map(|p| [f64::from(p[0]), f64::from(p[1])]),
            action: t.action,
        })
        .collect())
}

/// Whether bodies were made by another version of this code.
pub fn from_another(bodies: &Bodies) -> bool {
    bodies.stamp.split(' ').next() != Some(MADE.to_string().as_str())
}

/// What a rally's bodies were made from; a change means reading it again.
fn stamp(
    library: &Library,
    id: i64,
    models: &Path,
    camera: &Camera,
    boxes: &Boxes,
    from: i64,
    to: i64,
) -> Result<String> {
    let manifest = Manifest::read(models)?;
    let sha = &manifest.get(POSE3D_MODEL)?.sha256;
    let mut hash = DefaultHasher::new();
    // Read again once the models that give them movement are there.
    if vball_vision::motion::ready(&manifest, models) {
        for name in vball_vision::motion::MODELS {
            manifest.get(name)?.sha256.hash(&mut hash);
        }
    }
    for v in camera
        .rotation
        .iter()
        .chain(&camera.translation)
        .chain(&[camera.focal_px, camera.k1])
    {
        ((v * 1e4).round() as i64).hash(&mut hash);
    }
    for (person, bbox) in boxes.between(from - MARGIN_MS, to + MARGIN_MS) {
        person.hash(&mut hash);
        bbox.map(|v| (v * 500.0).round() as i32).hash(&mut hash);
    }
    for t in touches(library, id, from, to)? {
        (t.t_ms, t.person, t.action as u8).hash(&mut hash);
    }
    Ok(format!(
        "{MADE} {} {:016x}",
        sha.get(..12).context("no checksum")?,
        hash.finish()
    ))
}

/// A rally's bodies as last made, and whether they still match.
pub fn load(
    library: &Library,
    id: i64,
    models: &Path,
    from: i64,
    to: i64,
) -> Result<(Option<Bodies>, bool)> {
    let saved: Option<Bodies> = library
        .reconstruction(id, &file(from, to))?
        .and_then(|b| serde_json::from_slice(&b).ok());
    let Some(camera) = camera(library, id)? else {
        return Ok((None, false));
    };
    let boxes = Boxes::of(library, id)?;
    let current = match (
        &saved,
        stamp(library, id, models, &camera, &boxes, from, to),
    ) {
        (Some(b), Ok(s)) => b.stamp == s,
        _ => false,
    };
    Ok((saved, current))
}

/// Which pictures to read.
struct Clock {
    next_ms: f64,
    /// Pictures read a second.
    rate: f64,
}

impl Clock {
    fn new(from_ms: i64, rate: f64) -> Clock {
        Clock {
            next_ms: from_ms as f64,
            rate,
        }
    }

    fn due(&mut self, t: i64) -> bool {
        if (t as f64) < self.next_ms - 1.0 {
            return false;
        }
        let step = 1000.0 / self.rate;
        self.next_ms = if self.next_ms + step <= t as f64 {
            t as f64 + step
        } else {
            self.next_ms + step
        };
        true
    }
}

/// Kit colours seen at places on the body.
#[derive(Default)]
struct Colours {
    shirt: [Vec<u8>; 3],
    shorts: [Vec<u8>; 3],
    hair: [Vec<u8>; 3],
    /// The floor's colour, to tell it from hair seen over the top of a head.
    floor: Option<[u8; 3]>,
}

impl Colours {
    fn add(into: &mut [Vec<u8>; 3], rgb: &[u8], (w, h): (u32, u32), [x, y]: [f32; 2]) {
        let (px, py) = ((x * w as f32) as i64, (y * h as f32) as i64);
        if px < 0 || py < 0 || px >= i64::from(w) || py >= i64::from(h) {
            return;
        }
        let at = (py as usize * w as usize + px as usize) * 3;
        for (c, list) in into.iter_mut().enumerate() {
            list.push(rgb[at + c]);
        }
    }

    fn sample(&mut self, rgb: &[u8], size: (u32, u32), pose: &Pose3d) {
        let p = |j: usize| [pose[j][0], pose[j][1]];
        let sure = |list: &[usize]| list.iter().all(|&j| pose[j][3] > 0.45);
        let lerp =
            |a: [f32; 2], b: [f32; 2], f: f32| [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
        if sure(&[LS, RS, LH, RH]) {
            for u in [0.35, 0.5, 0.65] {
                for v in [0.25, 0.4, 0.55, 0.7] {
                    let top = lerp(p(LS), p(RS), u);
                    let bottom = lerp(p(LH), p(RH), u);
                    Colours::add(&mut self.shirt, rgb, size, lerp(top, bottom, v));
                }
            }
        }
        for (hip, knee) in [(LH, LK), (RH, RK)] {
            if sure(&[hip, knee]) {
                for f in [0.2, 0.3, 0.4] {
                    Colours::add(&mut self.shorts, rgb, size, lerp(p(hip), p(knee), f));
                }
            }
        }
        if sure(&[1, 2, LS, RS]) {
            let eyes = lerp(p(1), p(2), 0.5);
            let neck = lerp(p(LS), p(RS), 0.5);
            // Up the head from the eyes, away from the neck. The camera looks
            // down, so just past a head it sees floor: leave that out.
            for (side, up) in [(-0.08, 0.3), (0.0, 0.36), (0.08, 0.3), (0.0, 0.26)] {
                let d = [eyes[0] - neck[0], eyes[1] - neck[1]];
                let spot = [
                    eyes[0] + d[0] * up - d[1] * side,
                    eyes[1] + d[1] * up + d[0] * side,
                ];
                if !self.floor.is_some_and(|floor| near(rgb, size, spot, floor)) {
                    Colours::add(&mut self.hair, rgb, size, spot);
                }
            }
        }
    }

    fn middle(list: &[Vec<u8>; 3]) -> Option<[u8; 3]> {
        (list[0].len() >= 12).then(|| {
            std::array::from_fn(|c| {
                let mut v = list[c].clone();
                let mid = v.len() / 2;
                *v.select_nth_unstable(mid).1
            })
        })
    }
}

/// Whether the pixel at a spot is about `colour`.
fn near(rgb: &[u8], (w, h): (u32, u32), [x, y]: [f32; 2], colour: [u8; 3]) -> bool {
    let (px, py) = ((x * w as f32) as i64, (y * h as f32) as i64);
    if px < 0 || py < 0 || px >= i64::from(w) || py >= i64::from(h) {
        return false;
    }
    let at = (py as usize * w as usize + px as usize) * 3;
    (0..3)
        .map(|c| (i32::from(rgb[at + c]) - i32::from(colour[c])).pow(2))
        .sum::<i32>()
        < 32 * 32
}

/// One reading of one person.
struct Reading {
    t_ms: i64,
    pose: Pose3d,
}

type V3 = [f64; 3];
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V3) -> V3 {
    let n = dot(a, a).sqrt().max(1e-12);
    a.map(|v| v / n)
}
fn combine(parts: &[(f64, V3)]) -> V3 {
    std::array::from_fn(|i| parts.iter().map(|(k, v)| k * v[i]).sum())
}

fn middle_of(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mid = values.len() / 2;
    *values.select_nth_unstable_by(mid, f64::total_cmp).1
}

/// Where a reading puts the feet on the floor, seen from above.
struct Stance {
    at: [f64; 2],
    /// Each foot's distance from the camera along the floor, where it was seen.
    feet: [Option<f64>; 2],
}

fn stance(camera: &Camera, pose: &Pose3d, bbox: Option<[f32; 4]>) -> Option<Stance> {
    let eye = camera.position();
    let px = |j: usize| {
        [
            f64::from(pose[j][0]) * camera.width,
            f64::from(pose[j][1]) * camera.height,
        ]
    };
    // Ankle, heel and big toe at about their heights when standing.
    let sides: [Option<[f64; 2]>; 2] = [
        [(LA, 0.09), (19, 0.03), (17, 0.02)],
        [(RA, 0.09), (22, 0.03), (20, 0.02)],
    ]
    .map(|joints| {
        let found: Vec<V3> = joints
            .iter()
            .filter(|&&(j, _)| pose[j][3] > 0.35)
            .filter_map(|&(j, h)| camera.point_at_height(px(j), h))
            .collect();
        if found.is_empty() {
            return None;
        }
        Some(std::array::from_fn(|k| {
            middle_of(&mut found.iter().map(|p| p[k]).collect::<Vec<_>>())
        }))
    });
    let far = |p: [f64; 2]| (p[0] - eye[0]).hypot(p[1] - eye[1]);
    let feet = sides.map(|s| s.map(far));
    let at = match sides {
        [Some(a), Some(b)] => {
            // The nearer foot is the more likely to be on the floor.
            let near = far(a).min(far(b));
            let weight = |p: [f64; 2]| (-(far(p) - near) / 0.25).exp();
            let (wa, wb) = (weight(a), weight(b));
            std::array::from_fn(|k| (a[k] * wa + b[k] * wb) / (wa + wb))
        }
        [Some(a), None] | [None, Some(a)] => a,
        _ => {
            let [x1, _, x2, y2] = bbox?;
            camera.floor_point([
                f64::from(x1 + x2) / 2.0 * camera.width,
                f64::from(y2) * camera.height,
            ])?
        }
    };
    Some(Stance { at, feet })
}

/// The readings within `ms` of the `i`th.
fn around(times: &[i64], i: usize, ms: i64) -> impl Iterator<Item = usize> + '_ {
    (0..times.len()).filter(move |&j| (times[j] - times[i]).abs() <= ms)
}

/// Takes jumps out of the floor positions: a body off the floor looks further
/// from the camera. Returns the floor position and lift of each time.
fn land(eye: V3, times: &[i64], stances: &[Stance]) -> Vec<([f64; 2], f64)> {
    let n = times.len();
    let ground = [eye[0], eye[1]];
    let far: Vec<f64> = stances
        .iter()
        .map(|s| (s.at[0] - ground[0]).hypot(s.at[1] - ground[1]))
        .collect();
    let smooth: Vec<f64> = (0..n)
        .map(|i| middle_of(&mut around(times, i, 100).map(|j| far[j]).collect::<Vec<_>>()))
        .collect();
    let mut air = vec![false; n];
    let mut base = smooth.clone();
    for _ in 0..3 {
        base = (0..n)
            .map(|i| {
                let mut near: Vec<f64> = around(times, i, 1100)
                    .filter(|&j| !air[j])
                    .map(|j| smooth[j])
                    .collect();
                if near.is_empty() {
                    smooth[i]
                } else {
                    middle_of(&mut near)
                }
            })
            .collect();
        air = (0..n)
            .map(|i| {
                let up = smooth[i] - base[i] > 0.3;
                up && stances[i]
                    .feet
                    .iter()
                    .flatten()
                    .all(|&f| f - base[i] > 0.15)
            })
            .collect();
    }
    let mut out: Vec<([f64; 2], f64)> = stances.iter().map(|s| (s.at, 0.0)).collect();
    let mut i = 0;
    while i < n {
        if !air[i] {
            i += 1;
            continue;
        }
        let mut end = i;
        while end + 1 < n && air[end + 1] && times[end + 1] - times[end] <= 250 {
            end += 1;
        }
        // Out to take-off and landing.
        let mut a = i;
        while a > 0 && smooth[a - 1] - base[a - 1] > 0.1 && times[a] - times[a - 1] <= 250 {
            a -= 1;
        }
        let mut b = end;
        while b + 1 < n && smooth[b + 1] - base[b + 1] > 0.1 && times[b + 1] - times[b] <= 250 {
            b += 1;
        }
        let length = times[b] - times[a];
        if (60..=1300).contains(&length) {
            let before = if a > 0 { smooth[a - 1] } else { base[a] };
            let after = if b + 1 < n { smooth[b + 1] } else { base[b] };
            for k in a..=b {
                let f = if times[b] == times[a] {
                    0.5
                } else {
                    (times[k] - times[a]) as f64 / (times[b] - times[a]) as f64
                };
                let r = before + (after - before) * f;
                let lift = (eye[2] * (1.0 - r / smooth[k].max(1e-3))).clamp(0.0, 1.2);
                let d = [stances[k].at[0] - ground[0], stances[k].at[1] - ground[1]];
                let len = d[0].hypot(d[1]).max(1e-6);
                out[k] = (
                    [ground[0] + d[0] / len * r, ground[1] + d[1] / len * r],
                    lift,
                );
            }
        }
        i = end.max(b) + 1;
    }
    out
}

/// Where the camera sits relative to one person: the directions its picture's
/// right and down take at them, and into the picture.
struct View {
    right: V3,
    down: V3,
    ahead: V3,
    flat: V3,
}

/// The kept points of one reading around the middle of the hips, in court
/// metres, taking the model's depth as `alpha` of the way from level to along
/// the line of sight.
struct Lifted {
    view: View,
    /// Each point as metres across and down the picture, and the model's depth.
    seen: [[f64; 3]; 27],
}

impl Lifted {
    fn new(camera: &Camera, pose: &Pose3d, at: [f64; 2], lift: f64, height: f64) -> Lifted {
        let eye = camera.position();
        let pelvis = [at[0], at[1], 0.52 * height + lift];
        let ahead = unit(sub(pelvis, eye));
        let right = unit(cross(ahead, [0.0, 0.0, 1.0]));
        let down = cross(ahead, right);
        let flat = unit([ahead[0], ahead[1], 0.0]);
        let distance = dot(sub(pelvis, eye), sub(pelvis, eye)).sqrt();
        // Each point's ray, as positions on a plane one metre out, facing it.
        let flatten = |j: usize| {
            let (_, ray) = camera.sight([
                f64::from(pose[j][0]) * camera.width,
                f64::from(pose[j][1]) * camera.height,
            ]);
            let k = dot(ray, ahead).max(1e-6);
            [dot(ray, right) / k, dot(ray, down) / k]
        };
        let (l, r) = (flatten(LH), flatten(RH));
        let hips = [(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0];
        let hip_depth = f64::from(pose[LH][2] + pose[RH][2]) / 2.0;
        let seen = std::array::from_fn(|i| {
            let j = KEPT[i];
            let p = flatten(j);
            let dz = f64::from(pose[j][2]) - hip_depth;
            let d = distance + dz;
            [
                p[0] * d - hips[0] * distance,
                p[1] * d - hips[1] * distance,
                dz,
            ]
        });
        Lifted {
            view: View {
                right,
                down,
                ahead,
                flat,
            },
            seen,
        }
    }

    /// The direction the model's depth is measured along: between level and the
    /// sight.
    fn along(&self, alpha: f64) -> V3 {
        combine(&[(1.0 - alpha, self.view.flat), (alpha, self.view.ahead)])
    }

    fn solve(&self, i: usize, alpha: f64) -> V3 {
        let v = &self.view;
        let [x, y, dz] = self.seen[i];
        let m = self.along(alpha);
        let along = (dz - y * dot(m, v.down)) / dot(m, v.ahead).max(0.3);
        combine(&[(x, v.right), (y, v.down), (along, v.ahead)])
    }

    /// How far a standing body leans away from the camera, in radians.
    fn lean(&self, alpha: f64) -> f64 {
        // Positions in `KEPT` order are COCO order up to the ankles.
        let mid = |a: usize, b: usize| {
            combine(&[(0.5, self.solve(a, alpha)), (0.5, self.solve(b, alpha))])
        };
        let up = sub(mid(LS, RS), mid(LA, RA));
        dot(up, self.view.flat).atan2(up[2])
    }
}

/// Whether someone stands straight enough to judge the camera's lean by.
fn upright(pose: &Pose3d, aspect: f64) -> bool {
    let sure = [LS, RS, LH, RH, LK, RK, LA, RA]
        .iter()
        .all(|&j| pose[j][3] > 0.5);
    if !sure {
        return false;
    }
    let p = |j: usize| [f64::from(pose[j][0]), f64::from(pose[j][1]) * aspect, 0.0];
    [(LH, LK, LA), (RH, RK, RA)].iter().all(|&(h, k, a)| {
        let thigh = unit(sub(p(k), p(h)));
        let shin = unit(sub(p(a), p(k)));
        dot(thigh, shin) > 0.94
    })
}

/// The share of the model's depth along the line of sight that stands upright
/// people up, fitted over the whole rally.
fn fit_alpha(standing: &[Lifted]) -> f64 {
    if standing.len() < 30 {
        return 0.8;
    }
    let lean =
        |alpha: f64| middle_of(&mut standing.iter().map(|l| l.lean(alpha)).collect::<Vec<_>>());
    let (mut low, mut high) = (-0.2, 1.4);
    let (a, b) = (lean(low), lean(high));
    if a.signum() == b.signum() {
        return if a.abs() < b.abs() { low } else { high };
    }
    for _ in 0..30 {
        let mid = (low + high) / 2.0;
        if lean(mid).signum() == a.signum() {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low + high) / 2.0
}

/// Standing height from where the eyes are seen above the feet.
fn height_of(camera: &Camera, readings: &[Reading], places: &[([f64; 2], f64)]) -> f64 {
    let eye = camera.position();
    let mut found: Vec<f64> = readings
        .iter()
        .zip(places)
        .filter(|(r, p)| {
            p.1 == 0.0
                && upright(&r.pose, camera.height / camera.width)
                && r.pose[1][3] > 0.5
                && r.pose[2][3] > 0.5
        })
        .filter_map(|(r, p)| {
            let px = [
                f64::from(r.pose[1][0] + r.pose[2][0]) / 2.0 * camera.width,
                f64::from(r.pose[1][1] + r.pose[2][1]) / 2.0 * camera.height,
            ];
            let (_, ray) = camera.sight(px);
            let flat = ray[0] * ray[0] + ray[1] * ray[1];
            (flat > 1e-9).then(|| {
                let k = ((p.0[0] - eye[0]) * ray[0] + (p.0[1] - eye[1]) * ray[1]) / flat;
                (eye[2] + ray[2] * k) / 0.93
            })
        })
        .filter(|h| (1.3..=2.3).contains(h))
        .collect();
    if found.len() < 5 {
        return 1.75;
    }
    middle_of(&mut found).clamp(1.55, 2.02)
}

/// Gentle smoothing over time that keeps quick swings: a median of three, then a
/// narrow Gaussian.
fn steady(times: &[i64], values: &mut [f64], sigma_ms: f64) {
    let n = values.len();
    let raw = values.to_vec();
    let median3: Vec<f64> = (0..n)
        .map(|i| {
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(n - 1);
            if i > 0 && i + 1 < n && times[hi] - times[lo] <= 200 {
                middle_of(&mut [raw[lo], raw[i], raw[hi]])
            } else {
                raw[i]
            }
        })
        .collect();
    for i in 0..n {
        let (mut sum, mut weight) = (0.0, 0.0);
        for j in i.saturating_sub(4)..(i + 5).min(n) {
            let dt = (times[j] - times[i]) as f64;
            if dt.abs() <= 2.5 * sigma_ms {
                let w = (-0.5 * (dt / sigma_ms).powi(2)).exp();
                sum += w * median3[j];
                weight += w;
            }
        }
        values[i] = sum / weight;
    }
}

/// Readings made into bodies: each person stood on the court, lifted where
/// they jumped, and fitted to the pictures and to how bodies move. `order` says
/// whose each list of readings is, `colours` what they wore, and `touched` when
/// the ball was played.
fn shape(
    camera: &Camera,
    boxes: &Boxes,
    order: &[u16],
    readings: Vec<Vec<Reading>>,
    colours: &[Colours],
    touched: &[i64],
) -> Vec<Body> {
    let tall_over_wide = (camera.height / camera.width) as f32;
    // One number given to two people: each is followed on its own from here,
    // and they are put together again at the end.
    let (mut people, mut parts, mut worn) = (Vec::new(), Vec::new(), Vec::new());
    for ((&person, list), colour) in order.iter().zip(readings).zip(colours) {
        let seen = list
            .into_iter()
            .filter_map(|r| Some((r.t_ms, boxes.at(person, r.t_ms)?, r)))
            .collect();
        for part in apart(seen, tall_over_wide) {
            people.push(person);
            parts.push(part);
            worn.push(colour);
        }
    }
    let (mut readings, colours) = (parts, worn);

    // How tall each looks, and their readings cleared of left and right swapped
    // for a moment and of depths that flicker.
    let talls: Vec<f64> = people
        .iter()
        .zip(&readings)
        .map(|(&person, list)| {
            middle_of(
                &mut list
                    .iter()
                    .filter_map(|r| boxes.at(person, r.t_ms))
                    .map(|b| f64::from(b[3] - b[1]) * camera.height)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut faces = Vec::new();
    for (list, &tall) in readings.iter_mut().zip(&talls) {
        let times: Vec<i64> = list.iter().map(|r| r.t_ms).collect();
        let mut poses: Vec<&mut Pose3d> = list.iter_mut().map(|r| &mut r.pose).collect();
        smooth::unswap(&times, &mut poses, [camera.width, camera.height], tall);
        let face = smooth::settle_sides(&camera, &times, &mut poses);
        smooth::settle_depth(&times, &mut poses, &KEPT);
        // By time, as some readings are dropped below.
        faces.push(
            times
                .into_iter()
                .zip(face)
                .collect::<BTreeMap<i64, [f64; 2]>>(),
        );
    }

    // Stand each person on the court, then judge the camera's lean from everyone
    // who stood straight, then lift every reading with it.
    let eye = camera.position();
    let mut placed = Vec::new();
    for (slot, list) in readings.iter_mut().enumerate() {
        let person = people[slot];
        let mut stances = Vec::new();
        list.retain(
            |r| match stance(&camera, &r.pose, boxes.at(person, r.t_ms)) {
                Some(s) => {
                    stances.push(s);
                    true
                }
                None => false,
            },
        );
        let times: Vec<i64> = list.iter().map(|r| r.t_ms).collect();
        let places = land(eye, &times, &stances);
        let height = height_of(&camera, list, &places);
        placed.push((times, places, height));
    }
    let standing: Vec<Lifted> = readings
        .iter()
        .zip(&placed)
        .flat_map(|(list, (_, places, height))| {
            list.iter()
                .zip(places)
                .filter(|(r, p)| p.1 == 0.0 && upright(&r.pose, camera.height / camera.width))
                .map(|(r, p)| Lifted::new(&camera, &r.pose, p.0, p.1, *height))
                .collect::<Vec<_>>()
        })
        .collect();
    let alpha = fit_alpha(&standing);

    // A first guess at everyone, to be fitted.
    let mut guessed = Vec::new();
    for ((((&person, list), (times, places, height)), (&tall, colour)), faces) in people
        .iter()
        .zip(&readings)
        .zip(placed)
        .zip(talls.iter().zip(&colours))
        .zip(&faces)
    {
        if list.is_empty() {
            continue;
        }
        // Each coordinate through time, then smoothed.
        let lifted: Vec<([V3; 27], V3)> = list
            .iter()
            .zip(&places)
            .map(|(r, p)| {
                let l = Lifted::new(&camera, &r.pose, p.0, p.1, height);
                (std::array::from_fn(|i| l.solve(i, alpha)), l.along(alpha))
            })
            .collect();
        let mut tracks: Vec<Vec<f64>> = (0..27 * 3)
            .map(|k| lifted.iter().map(|f| f.0[k / 3][k % 3]).collect())
            .collect();
        for (k, track) in tracks.iter_mut().enumerate() {
            // Joints the model couldn't see are taken from the sightings around.
            let joint = KEPT[k / 3];
            let good: Vec<usize> = (0..list.len())
                .filter(|&i| list[i].pose[joint][3] > 0.3)
                .collect();
            if !good.is_empty() {
                for i in 0..list.len() {
                    if list[i].pose[joint][3] > 0.3 {
                        continue;
                    }
                    let after = good.partition_point(|&g| g < i);
                    let a = after
                        .checked_sub(1)
                        .map(|j| good[j])
                        .filter(|&g| times[i] - times[g] <= 400);
                    let b = good
                        .get(after)
                        .copied()
                        .filter(|&g| times[g] - times[i] <= 400);
                    match (a, b) {
                        (Some(a), Some(b)) => {
                            let f =
                                (times[i] - times[a]) as f64 / (times[b] - times[a]).max(1) as f64;
                            track[i] = track[a] + (track[b] - track[a]) * f;
                        }
                        (Some(g), None) | (None, Some(g)) => track[i] = track[g],
                        _ => {}
                    }
                }
            }
            steady(&times, track, 35.0);
        }
        let mut xs: Vec<f64> = places.iter().map(|p| p.0[0]).collect();
        let mut ys: Vec<f64> = places.iter().map(|p| p.0[1]).collect();
        let mut zs: Vec<f64> = places.iter().map(|p| p.1).collect();
        steady(&times, &mut xs, 90.0);
        steady(&times, &mut ys, 90.0);
        steady(&times, &mut zs, 40.0);
        let samples: Vec<smooth::Sample> = list
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let around: [V3; 27] = std::array::from_fn(|j| {
                    [tracks[j * 3][i], tracks[j * 3 + 1][i], tracks[j * 3 + 2][i]]
                });
                // Hips high enough for the lowest foot to be where it was.
                let hips = zs[i]
                    - FEET
                        .iter()
                        .map(|&(j, up)| around[j][2] - up)
                        .fold(f64::INFINITY, f64::min);
                let level = f64::from(r.pose[LH][2] + r.pose[RH][2]) / 2.0;
                smooth::Sample {
                    t_ms: r.t_ms,
                    seen: KEPT.map(|j| {
                        [
                            f64::from(r.pose[j][0]) * camera.width,
                            f64::from(r.pose[j][1]) * camera.height,
                        ]
                    }),
                    score: KEPT.map(|j| {
                        // What is out of the picture the model can only guess.
                        let [x, y, _, sure] = r.pose[j];
                        let inside = |v: f32| (0.008..=0.992).contains(&v);
                        f64::from(if inside(x) && inside(y) {
                            sure
                        } else {
                            sure.min(0.1)
                        })
                    }),
                    depth: KEPT.map(|j| f64::from(r.pose[j][2]) - level),
                    along: lifted[i].1,
                    stood: [xs[i], ys[i]],
                    face: faces.get(&r.t_ms).copied().unwrap_or([0.0; 2]),
                    lift: zs[i],
                    guess: around.map(|p| [xs[i] + p[0], ys[i] + p[1], hips + p[2]]),
                }
            })
            .collect();
        guessed.push((person, list, samples, height, tall, colour));
    }

    // Fit each to the pictures and to how bodies move, all at once.
    let fitted: Vec<Vec<smooth::Fitted>> = std::thread::scope(|scope| {
        let running: Vec<_> = guessed
            .iter()
            .map(|(_, _, samples, height, tall, _)| {
                scope.spawn(move || smooth::fit(camera, *height, *tall, samples, touched))
            })
            .collect();
        running
            .into_iter()
            .map(|r| r.join().expect("fitting a player failed"))
            .collect()
    });

    let bodies = guessed
        .iter()
        .zip(fitted)
        .map(|((person, list, _, height, _, colour), fitted)| Body {
            person: *person,
            height: *height as f32,
            shirt: Colours::middle(&colour.shirt),
            shorts: Colours::middle(&colour.shorts),
            hair: Colours::middle(&colour.hair),
            frames: list
                .iter()
                .zip(fitted)
                .map(|(r, f)| PoseFrame {
                    t_ms: r.t_ms,
                    at: [f.at[0] as f32, f.at[1] as f32],
                    lift: f.lift as f32,
                    joints: f
                        .joints
                        .iter()
                        .flatten()
                        .map(|v| (v * 1000.0).round().clamp(-30000.0, 30000.0) as i16)
                        .collect(),
                    sure: (5..17).map(|j| r.pose[j][3]).sum::<f32>() / 12.0,
                    turns: None,
                })
                .collect(),
        })
        .collect();
    rejoin(bodies, order)
}

/// Where everyone's shoulders, elbows and wrists were first read in the picture.
fn arms_read(camera: &Camera, people: &[u16], readings: &[Vec<Reading>]) -> arms::FirstRead {
    let size = [camera.width, camera.height, 1.0];
    let arms = |pose: &Pose3d| {
        std::array::from_fn(|k| {
            let [x, y, _, sure] = pose[LS + k];
            std::array::from_fn(|c| f64::from([x, y, sure][c]) * size[c])
        })
    };
    let each = people.iter().zip(readings);
    each.flat_map(|(&who, list)| list.iter().map(move |r| ((who, r.t_ms), arms(&r.pose)))).collect()
}

/// Gives bodies the movement of the whole of each stretch they were seen for,
/// where that can be done here. If its models won't run, as on a card with too
/// little memory, the bodies are left as they were first read.
#[allow(clippy::too_many_arguments)]
fn moved(
    bodies: &mut [Body],
    camera: &Camera,
    film: &motion::Film,
    model: Option<Result<MotionModel>>,
    played: &[hidden::Played],
    first: &arms::FirstRead,
    progress: &mut dyn FnMut(usize) -> Result<()>,
) -> Result<()> {
    let Some(model) = model else {
        return Ok(());
    };
    let mut stopped = None;
    let done = motion::act(bodies, camera, film, model, played, first, &mut |done| {
        progress(done).map_err(|e| {
            stopped = Some(e);
            anyhow::anyhow!("stopped")
        })
    });
    match (stopped, done) {
        (Some(e), _) => Err(e),
        (None, Err(e)) => {
            eprintln!("bodies keep their first reading: {e:#}");
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Makes one rally's bodies and saves them in the library.
#[allow(clippy::too_many_arguments)]
pub fn build(
    library: &Library,
    id: i64,
    models: &Path,
    runtime: &Runtime,
    from: i64,
    to: i64,
    progress: &mut Progress,
) -> Result<Bodies> {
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
    let boxes = Boxes::of(library, id)?;
    let stamp = stamp(library, id, models, &camera, &boxes, from, to)?;
    let aspect = (camera.width / camera.height) as f32;
    let boxes = everyone(&boxes, aspect, from - MARGIN_MS, to + MARGIN_MS);
    let people = people(&boxes, &camera, from - MARGIN_MS, to + MARGIN_MS);
    let mut readings: Vec<Vec<Reading>> = people.iter().map(|_| Vec::new()).collect();
    let floor = super::hall::load(library, id, models)?
        .0
        .map(|h| h.floor_colour);
    let mut colours: Vec<Colours> = people
        .iter()
        .map(|_| Colours {
            floor,
            ..Colours::default()
        })
        .collect();

    let manifest = Manifest::read(models)?;
    // The video's own size, so the small far players keep their detail.
    let film = motion::Film {
        path,
        size: (video.width, video.height),
        start_ms: (video.start_s * 1000.0).round() as i64,
    };
    let first = from - MARGIN_MS;
    let last = to + MARGIN_MS;
    let span = (last - first).max(1);
    // How much of the work the first reading is.
    let able = motion::able(&manifest, models, runtime.device);
    let share = if able { 25 } else { 100 };
    let tall_over_wide = (camera.height / camera.width) as f32;
    let leaps = leaps(&boxes, &people, first, last, tall_over_wide);
    let open = || MotionModel::open(&manifest, models, runtime);
    let movement = std::thread::scope(|scope| {
        // Being large, these are opened during the first reading.
        let movement = able.then(|| scope.spawn(&open));
        let spec = manifest.get(POSE3D_MODEL)?;
        let mut model = Pose3dModel::open(spec, models, runtime, TOGETHER)?;
        let stretch = read::Stretch {
            film: &film,
            first,
            last,
            rate: RATE,
            boxes: &boxes,
            people: &people,
            leaps: &leaps,
        };
        read::poses(&mut model, &stretch, &mut |seen| {
            if seen.nth.is_multiple_of(4) {
                colours[seen.slot].sample(seen.picture, film.size, &seen.pose);
            }
            readings[seen.slot].push(Reading { t_ms: seen.t_ms, pose: seen.pose });
            progress("bodies", ((seen.t_ms - first) * share / span) as usize, 100)
        })?;
        anyhow::Ok(movement.map(|m| m.join().expect("opening the models failed")))
    })?;
    // A small card may only have room for them once the first model is gone.
    let movement = movement.map(|m| m.or_else(|_| open()));

    let played = touches(library, id, from, to)?;
    let times: Vec<i64> = played.iter().map(|t| t.t_ms).collect();
    let first = arms_read(&camera, &people, &readings);
    let mut bodies = shape(&camera, &boxes, &people, readings, &colours, &times);
    moved(&mut bodies, &camera, &film, movement, &played, &first, &mut |done| {
        progress("bodies", share as usize + done * (100 - share as usize) / 100, 100)
    })?;
    hidden::keep(&mut bodies, &camera, &played);
    let out = Bodies {
        stamp,
        from_ms: from,
        to_ms: to,
        people: bodies,
    };
    library.save_reconstruction(id, &file(from, to), &serde_json::to_vec(&out)?)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_is_lifted_and_stood_back() {
        // A camera 5 m up; someone 10 m away jumps 0.5 m for half a second.
        let eye = [0.0, 0.0, 5.0];
        let times: Vec<i64> = (0..60).map(|i| i * 33).collect();
        let stances: Vec<Stance> = times
            .iter()
            .map(|&t| {
                let z: f64 = if (660..=1160).contains(&t) { 0.5 } else { 0.0 };
                // Seen further off, as a point above the floor projects.
                let r = 10.0 * 5.0 / (5.0 - z);
                Stance {
                    at: [r, 0.0],
                    feet: [Some(r), Some(r)],
                }
            })
            .collect();
        let out = land(eye, &times, &stances);
        let middle = out[27];
        assert!((middle.0[0] - 10.0).abs() < 0.1, "{middle:?}");
        assert!((middle.1 - 0.5).abs() < 0.08, "{middle:?}");
        assert_eq!(out[5].1, 0.0);
        assert!((out[5].0[0] - 10.0).abs() < 1e-9);
    }

    #[test]
    fn unnamed_boxes_fill_gaps_and_get_numbers_of_their_own() {
        let near = |x: f32| [x, 0.4, x + 0.05, 0.6];
        let boxes = Boxes::new(BTreeMap::from([
            (0, vec![(3, near(0.2)), (0, near(0.7))]),
            (100, vec![(0, near(0.21)), (0, near(0.71))]),
            (200, vec![(3, near(0.22)), (5, near(0.72))]),
        ]));
        let found = everyone(&boxes, 16.0 / 9.0, 0, 200);
        let at = |t: i64| {
            found
                .frames(t, t)
                .flat_map(|(_, all)| all.iter().map(|b| b.0))
                .collect::<BTreeSet<u16>>()
        };
        assert_eq!(at(100), BTreeSet::from([3, 5]));
        assert_eq!(at(0), BTreeSet::from([3, 5]));
    }

    #[test]
    fn the_clock_reads_thirty_a_second() {
        let mut clock = Clock::new(0, RATE);
        let read = (0..360)
            .map(|i| i * 1000 / 60)
            .filter(|&t| clock.due(t))
            .count();
        assert!((179..=181).contains(&read), "{read}");
    }

    /// A box 0.3 high with its feet at (`x`, `y`).
    fn standing(x: f32, y: f32) -> [f32; 4] {
        [x - 0.03, y - 0.3, x + 0.03, y]
    }

    #[test]
    fn a_number_on_two_people_is_followed_as_two() {
        // Readings 33 ms apart, mostly of one person on the left, sometimes of
        // another across the picture, and once a box that is neither.
        let seen: Vec<(i64, [f32; 4], usize)> = (0..30)
            .map(|i| {
                let x = match i {
                    12..=19 => 0.9,
                    25 => 0.5,
                    _ => 0.1 + 0.001 * i as f32,
                };
                (i as i64 * 33, standing(x, 0.7), i)
            })
            .collect();
        let parts = apart(seen, 9.0 / 16.0);
        let first: Vec<usize> = (0..30)
            .filter(|i| !(12..=19).contains(i) && *i != 25)
            .collect();
        assert_eq!(parts, vec![first, (12..=19).collect::<Vec<_>>()]);
    }

    #[test]
    fn parts_of_one_number_are_joined_where_they_dont_overlap() {
        let body = |person: u16, at: f32, times: &[i64]| Body {
            person,
            height: 1.8,
            shirt: None,
            shorts: None,
            hair: None,
            frames: times
                .iter()
                .map(|&t_ms| PoseFrame {
                    t_ms,
                    at: [at, 0.0],
                    lift: 0.0,
                    joints: Vec::new(),
                    sure: 1.0,
                    turns: None,
                })
                .collect(),
        };
        let joined = rejoin(
            vec![
                body(4, 2.0, &[0, 33, 66]),
                body(9, 5.0, &[0, 33]),
                // Where number 4 was at the same times as above, and later on.
                body(4, 8.0, &[33, 300]),
            ],
            &[9, 4],
        );
        let seen: Vec<(u16, Vec<(i64, f32)>)> = joined
            .iter()
            .map(|b| {
                (
                    b.person,
                    b.frames.iter().map(|f| (f.t_ms, f.at[0])).collect(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                (9, vec![(0, 5.0), (33, 5.0)]),
                (4, vec![(0, 2.0), (33, 2.0), (66, 2.0), (300, 8.0)]),
            ]
        );
    }

    #[test]
    fn a_box_is_not_filled_in_across_a_leap() {
        let boxes = Boxes::new(BTreeMap::from([
            (0, vec![(3, standing(0.1, 0.7))]),
            (300, vec![(3, standing(0.9, 0.7))]),
            (400, vec![(3, standing(0.91, 0.7))]),
        ]));
        assert_eq!(
            leaps(&boxes, &[3], 0, 1000, 9.0 / 16.0),
            vec![vec![(0, 300)]]
        );
    }
}
