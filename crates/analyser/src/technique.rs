//! Technique: what the body did around each touch. The pose of whoever played
//! the ball is read from the video, picture by picture, for a second or two
//! around it, and kept a file a touch. Where that puts them on the court is
//! worked out, and what it shows judged (`vball_stats::technique`), when it is
//! loaded, so both follow the court as now marked and judging can be improved
//! without reading the video again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_events::touch::Action;
use vball_geometry::Camera;
use vball_stats::technique::{Analysis, Frame, Motion, analyse as judge};
use vball_store::Library;
use vball_vision::manifest::Manifest;
use vball_vision::pose::{BATCH, Crop, PoseModel};
use vball_vision::runtime::{Device, Runtime};

use crate::keyframes::Keyframes;

/// The model in the manifest that reads poses.
pub const POSE_MODEL: &str = "rtmpose-l-halpe26";

/// How much is kept before and after a touch.
const BEFORE_MS: i64 = 1000;
/// A jump's run-up starts earlier.
const BEFORE_JUMP_MS: i64 = 1900;
const AFTER_MS: i64 = 800;
/// The most pictures a second that are read.
const RATE: f64 = 60.0;
/// Changes when what is saved of a touch is worked out differently.
const READING: u32 = 2;
/// A box missing for longer than this isn't filled in.
const GAP_MS: i64 = 500;

/// A touch whose technique can be looked at.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq)]
pub struct Touched {
    #[ts(type = "number")]
    pub t_ms: i64,
    pub person: u16,
    pub action: Action,
}

impl Touched {
    fn name(&self) -> String {
        format!("{}-{}", self.t_ms, self.person)
    }

    fn from_ms(&self) -> i64 {
        let jumps = matches!(self.action, Action::Attack | Action::Serve);
        self.t_ms - if jumps { BEFORE_JUMP_MS } else { BEFORE_MS }
    }

    fn to_ms(&self) -> i64 {
        self.t_ms + AFTER_MS
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// The start of the model's hash, and `READING`: another model, or another
    /// way of working out what is saved, means reading the pictures again.
    model: String,
    from_ms: i64,
    to_ms: i64,
    /// The player's box at the touch, or zeros if they had none. When the boxes
    /// change, the pictures are read again.
    bbox: [f32; 4],
    motion: Motion,
}

/// Whether the pose model is here to be run.
pub fn available(models: &Path) -> bool {
    Manifest::read(models).is_ok_and(|m| m.get(POSE_MODEL).is_ok_and(|s| models.join(&s.file).is_file()))
}

/// Every touch of the version in use that someone is known to have made.
pub fn touches(library: &Library, id: i64) -> Result<Vec<Touched>> {
    let Some(game) = crate::events::saved(library, id)? else {
        return Ok(Vec::new());
    };
    let mut out: Vec<Touched> = game
        .rallies
        .iter()
        .filter(|r| !r.void)
        .flat_map(|r| &r.touches)
        .filter(|t| t.person != 0 && t.action != Action::FreeBall)
        .map(|t| Touched {
            t_ms: t.t_ms,
            person: t.person,
            action: t.action,
        })
        .collect();
    out.sort_by_key(|t| (t.t_ms, t.person));
    out.dedup_by_key(|t| (t.t_ms, t.person));
    Ok(out)
}

/// Everyone's box, picture by picture, as the version in use has them.
#[cfg_attr(test, derive(Default))]
pub(crate) struct Boxes(BTreeMap<i64, Vec<(u16, [f32; 4])>>);

fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0)
}

fn area(a: [f32; 4]) -> f32 {
    (a[2] - a[0]).max(0.0) * (a[3] - a[1]).max(0.0)
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let both = overlap(a, b);
    let either = area(a) + area(b) - both;
    if either > 0.0 { both / either } else { 0.0 }
}

impl std::hash::Hash for Boxes {
    /// By who was where, to a five-hundredth of the picture.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for (t, all) in &self.0 {
            t.hash(state);
            for (person, b) in all {
                (person, b.map(|v| (v * 500.0).round() as i32)).hash(state);
            }
        }
    }
}

impl Boxes {
    pub(crate) fn new(at: BTreeMap<i64, Vec<(u16, [f32; 4])>>) -> Boxes {
        Boxes(at)
    }

    /// Each moment from `from` to `to`, and who was where at it.
    pub(crate) fn frames(&self, from: i64, to: i64) -> impl Iterator<Item = (i64, &[(u16, [f32; 4])])> {
        self.0.range(from..=to).map(|(&t, all)| (t, all.as_slice()))
    }

    pub(crate) fn of(library: &Library, id: i64) -> Result<Boxes> {
        let mut out: BTreeMap<i64, Vec<(u16, [f32; 4])>> = BTreeMap::new();
        if let Some(x) = crate::versions::active(library, id)? {
            for p in &x.players {
                if let Some(bbox) = p.bbox {
                    let person = p.id.and_then(|i| u16::try_from(i).ok()).unwrap_or(0);
                    out.entry(p.t_ms).or_default().push((person, bbox));
                }
            }
            return Ok(Boxes(out).keyed(&crate::versions::keyframes(library, id)?));
        }
        for segment in library.segments(id)? {
            let tracks = library.read_segment(id, segment.n)?;
            let who = library.identity_segment(id, segment.n)?;
            for (i, p) in tracks.people.iter().enumerate() {
                let person = who.get(i).map_or(0, |w| w.0);
                out.entry(tracks.times_ms[p.frame as usize])
                    .or_default()
                    .push((person, [p.x1, p.y1, p.x2, p.y2]));
            }
        }
        Ok(Boxes(out).keyed(&crate::versions::keyframes(library, id)?))
    }

    /// With the user's keyframes over what was found.
    fn keyed(mut self, keys: &Keyframes) -> Boxes {
        let made = keys.people.iter().flat_map(|p| p.keys.iter().map(|k| k.t_ms));
        let times: BTreeSet<i64> = self.0.keys().copied().chain(made).collect();
        for t in times {
            for p in &keys.people {
                if let Some(bbox) = keys.box_of(p.person, t) {
                    let row = self.0.entry(t).or_default();
                    row.retain(|b| b.0 != p.person);
                    row.push((p.person, bbox));
                }
            }
        }
        self
    }

    /// Every box within `ms` of `t`.
    pub(crate) fn near(&self, t: i64, ms: i64) -> impl Iterator<Item = [f32; 4]> + '_ {
        self.0.range(t - ms..=t + ms).flat_map(|(_, all)| all.iter().map(|b| b.1))
    }

    /// Every box from `from` to `to`, with whose it is.
    pub(crate) fn between(&self, from: i64, to: i64) -> impl Iterator<Item = (u16, [f32; 4])> + '_ {
        self.0.range(from..=to).flat_map(|(_, all)| all.iter().copied())
    }

    /// Where a person's box was at `t`, from the pictures either side of it.
    pub(crate) fn at(&self, person: u16, t: i64) -> Option<[f32; 4]> {
        let theirs = |(&at, all): (&i64, &Vec<(u16, [f32; 4])>)| Some((at, all.iter().find(|b| b.0 == person)?.1));
        let before = self.0.range(t - GAP_MS..=t).rev().find_map(theirs);
        let after = self.0.range(t..=t + GAP_MS).find_map(theirs);
        match (before, after) {
            (Some(a), Some(b)) if b.0 - a.0 <= GAP_MS => {
                let f = if b.0 == a.0 { 0.0 } else { (t - a.0) as f32 / (b.0 - a.0) as f32 };
                Some(std::array::from_fn(|k| a.1[k] + (b.1[k] - a.1[k]) * f))
            }
            (Some(a), _) if t - a.0 <= 100 => Some(a.1),
            (_, Some(b)) if b.0 - t <= 100 => Some(b.1),
            _ => None,
        }
    }

    /// How much of a person's box someone no further from the camera covers.
    fn covered(&self, person: u16, t: i64, mine: [f32; 4]) -> f32 {
        let Some((_, there)) = self.0.range(t - 100..=t + 100).min_by_key(|(at, _)| (**at - t).abs()) else {
            return 0.0;
        };
        let own = area(mine);
        if own <= 0.0 {
            return 0.0;
        }
        there
            .iter()
            // Nearly the same box is the same detection, not another player.
            .filter(|&&(p, b)| p != person && b[3] > mine[3] - 0.15 * (mine[3] - mine[1]) && iou(mine, b) < 0.85)
            .map(|&(_, b)| overlap(mine, b) / own)
            .fold(0.0, f32::max)
    }
}

/// The court as the version in use sees it.
pub(crate) fn camera(library: &Library, id: i64) -> Result<Option<Camera>> {
    if let Some(x) = crate::versions::active(library, id)? {
        let video = library.get(id)?.video;
        if let Some(camera) = crate::versions::camera_of(&x, video.width.into(), video.height.into()) {
            return Ok(Some(camera));
        }
    }
    crate::identify::camera(library, id)
}

/// The ball as the version in use has it, with the user's keyframes: time, x, y.
pub(crate) fn ball(library: &Library, id: i64) -> Result<Vec<(i64, f32, f32)>> {
    let mut out: Vec<(i64, f32, f32)> = match crate::versions::active(library, id)? {
        Some(x) if !x.ball.is_empty() => x.ball.iter().map(|b| (b.t_ms, b.x, b.y)).collect(),
        _ => library
            .ball(id)?
            .unwrap_or_default()
            .into_iter()
            .map(|b| (i64::from(b.0), b.1, b.2))
            .collect(),
    };
    let keys = crate::versions::keyframes(library, id)?;
    if !keys.ball.is_empty() {
        out.sort_by_key(|b| b.0);
        keys.over_ball(&mut out, &crate::versions::picture_times(library, id)?, |b| b.0, |t, x, y| (t, x, y));
    }
    Ok(out)
}

/// Where the body is over the court: under the hips, at the height of the lower
/// foot. A step to one side moves this much less than it moves the feet.
fn floor(camera: &Camera, joints: &[[f32; 3]]) -> Option<[f32; 2]> {
    let (hips, left, right) = (joints.get(19)?, joints.get(15)?, joints.get(16)?);
    if hips[2] < 0.5 || left[2] < 0.5 || right[2] < 0.5 {
        return None;
    }
    let under = [
        f64::from(hips[0]) * camera.width,
        f64::from(left[1].max(right[1])) * camera.height,
    ];
    camera.floor_point(under).map(|[x, y]| [x as f32, y as f32])
}

/// Each place taken as the middle of the five around it, to steady it.
fn steady(frames: &mut [Frame]) {
    let raw: Vec<Option<[f32; 2]>> = frames.iter().map(|f| f.floor).collect();
    for (i, f) in frames.iter_mut().enumerate().filter(|(_, f)| f.floor.is_some()) {
        let near = &raw[i.saturating_sub(2)..(i + 3).min(raw.len())];
        f.floor = Some([0, 1].map(|axis| {
            let mut values: Vec<f32> = near.iter().flatten().map(|p| p[axis]).collect();
            values.sort_by(f32::total_cmp);
            values[values.len() / 2]
        }));
    }
}

/// How far true upright leans from the picture's up where the player stood at
/// the touch, in radians clockwise. A camera looking down and to one side shows
/// an upright body leaning.
fn tilt(camera: &Camera, motion: &Motion) -> Option<f32> {
    let [x, y] = motion
        .frames
        .iter()
        .filter(|f| f.floor.is_some())
        .min_by_key(|f| (f.t_ms - motion.t_ms).abs())?
        .floor?
        .map(f64::from);
    let low = camera.project([x, y, 0.8])?;
    let high = camera.project([x, y, 1.6])?;
    Some((high[0] - low[0]).atan2(low[1] - high[1]) as f32)
}

/// Puts the player on the court, and finds which way is up where they are.
fn place(camera: &Camera, motion: &mut Motion) {
    for f in &mut motion.frames {
        f.floor = floor(camera, &f.joints);
    }
    steady(&mut motion.frames);
    motion.tilt = tilt(camera, motion).unwrap_or(0.0);
}

fn round(v: f32) -> f32 {
    (v * 10_000.0).round() / 10_000.0
}

/// A crop waiting for the model: which touch it is for, its time and how covered
/// the player was.
type Waiting = (usize, i64, f32, Crop);

fn run_batch(
    model: &mut PoseModel,
    waiting: &mut Vec<Waiting>,
    input: &mut Vec<f32>,
    size: (u32, u32),
    frames: &mut [Vec<Frame>],
) -> Result<()> {
    let crops: Vec<Crop> = waiting.iter().map(|w| w.3).collect();
    let poses = model.estimate(&crops, input, size)?;
    for ((slot, t_ms, crowded, _), pose) in waiting.drain(..).zip(poses) {
        frames[slot].push(Frame {
            t_ms,
            floor: None,
            joints: pose.iter().map(|j| j.map(round)).collect(),
            crowded: round(crowded),
        });
    }
    Ok(())
}

fn saved(library: &Library, id: i64, name: &str) -> Result<Option<Saved>> {
    Ok(library
        .technique(id, name)?
        // A file that can't be read is read from the video again.
        .and_then(|bytes| serde_json::from_slice(&bytes).ok()))
}

/// What a saved clip is stamped with: another model, or another way of working
/// out what is saved, means reading the pictures again.
fn stamp(manifest: &Manifest) -> Result<String> {
    let spec = manifest.get(POSE_MODEL)?;
    Ok(format!("{} {READING}", spec.sha256.get(..12).context("the pose model has no checksum")?))
}

/// Those of `touches` whose pose hasn't been read, or whose boxes have changed
/// since, with each one's box at the touch.
fn wanted(library: &Library, id: i64, stamp: &str, boxes: &Boxes, touches: &[Touched]) -> Result<Vec<(Touched, [f32; 4])>> {
    let mut out = Vec::new();
    for &touch in touches {
        let bbox = boxes.at(touch.person, touch.t_ms).unwrap_or_default();
        let current = saved(library, id, &touch.name())?.is_some_and(|s| {
            s.model == stamp
                && s.from_ms <= touch.from_ms()
                && s.to_ms >= touch.to_ms()
                && (s.bbox == bbox || iou(s.bbox, bbox) > 0.5)
        });
        if !current {
            out.push((touch, bbox));
        }
    }
    Ok(out)
}

/// How many of `touches` still need their pose read.
pub fn unread(library: &Library, id: i64, models: &Path, touches: &[Touched]) -> Result<usize> {
    if touches.is_empty() {
        return Ok(0);
    }
    let stamp = stamp(&Manifest::read(models)?)?;
    Ok(wanted(library, id, &stamp, &Boxes::of(library, id)?, touches)?.len())
}

/// Reads from the video the pose around every touch that hasn't got one yet, or
/// whose boxes have changed since it was read. `go_on` is told how many of how
/// many are done, and says whether to carry on. Returns how many were read.
pub fn extract(
    library: &Library,
    id: i64,
    models: &Path,
    nvidia: &Path,
    device: Device,
    go_on: &mut dyn FnMut(usize, usize) -> Result<bool>,
) -> Result<usize> {
    let manifest = Manifest::read(models)?;
    let spec = manifest.get(POSE_MODEL)?;
    let stamp = stamp(&manifest)?;
    let boxes = Boxes::of(library, id)?;
    let wanted = wanted(library, id, &stamp, &boxes, &touches(library, id)?)?;
    let total = wanted.len();
    if total == 0 {
        return Ok(0);
    }

    let video = library.get(id)?.video;
    let path = PathBuf::from(&video.path);
    if !path.is_file() {
        bail!("the video is no longer at {}", video.path);
    }
    let size = (video.width, video.height);
    let start_ms = (video.start_s * 1000.0).round() as i64;
    let every = (video.fps / RATE).round().max(1.0) as usize;
    let ball = ball(library, id)?;
    let mut model = PoseModel::open(spec, models, &Runtime::new(device, nvidia)?)?;

    // Touches whose stretches of video run into one another are read in one go.
    let mut stretches: Vec<(i64, i64, Vec<usize>)> = Vec::new();
    for (i, (touch, _)) in wanted.iter().enumerate() {
        match stretches.last_mut() {
            Some(s) if touch.from_ms() <= s.1 + 1000 => {
                s.0 = s.0.min(touch.from_ms());
                s.1 = s.1.max(touch.to_ms());
                s.2.push(i);
            }
            _ => stretches.push((touch.from_ms(), touch.to_ms(), vec![i])),
        }
    }

    let mut done = 0;
    for (from, to, members) in stretches {
        let mut frames: Vec<Vec<Frame>> = members.iter().map(|_| Vec::new()).collect();
        let seek = (from as f64 / 1000.0 - 0.1).max(0.0);
        let mut source = vball_media::stream(&path, Some(seek), size.0, size.1)?;
        let mut input = Vec::new();
        let mut waiting: Vec<Waiting> = Vec::new();
        let mut seen = 0usize;
        while let Some(picture) = source.read()? {
            let t = picture.t_ms - start_ms;
            if t > to {
                break;
            }
            if t < from {
                continue;
            }
            seen += 1;
            if !(seen - 1).is_multiple_of(every) {
                continue;
            }
            for (slot, &i) in members.iter().enumerate() {
                let touch = wanted[i].0;
                if t < touch.from_ms() || t > touch.to_ms() {
                    continue;
                }
                let Some(bbox) = boxes.at(touch.person, t) else {
                    continue;
                };
                let crop = model.crop(bbox, size);
                model.prepare(&picture.rgb, size, crop, &mut input);
                waiting.push((slot, t, boxes.covered(touch.person, t, bbox), crop));
                if waiting.len() == BATCH {
                    run_batch(&mut model, &mut waiting, &mut input, size, &mut frames)?;
                }
            }
        }
        run_batch(&mut model, &mut waiting, &mut input, size, &mut frames)?;

        for (slot, &i) in members.iter().enumerate() {
            let (touch, bbox) = wanted[i];
            let mine = std::mem::take(&mut frames[slot]);
            let (from_ms, to_ms) = (touch.from_ms(), touch.to_ms());
            let file = Saved {
                model: stamp.clone(),
                from_ms,
                to_ms,
                bbox,
                motion: Motion {
                    t_ms: touch.t_ms,
                    person: touch.person,
                    aspect: size.1 as f32 / size.0 as f32,
                    tilt: 0.0,
                    frames: mine,
                    ball: ball.iter().copied().filter(|b| (from_ms..=to_ms).contains(&b.0)).collect(),
                },
            };
            library.save_technique(id, &touch.name(), &serde_json::to_vec(&file)?)?;
            done += 1;
        }
        if !go_on(done, total)? {
            break;
        }
    }
    Ok(done)
}

fn load(library: &Library, id: i64, t_ms: i64, person: u16, camera: Option<&Camera>, keys: &Keyframes) -> Result<Option<Motion>> {
    Ok(saved(library, id, &format!("{t_ms}-{person}"))?.map(|s| {
        let mut motion = s.motion;
        // The ball as keyframed since the pose was read.
        let pictures: Vec<i64> = motion.frames.iter().map(|f| f.t_ms).collect();
        keys.over_ball(&mut motion.ball, &pictures, |b| b.0, |t, x, y| (t, x, y));
        if let Some(camera) = camera {
            place(camera, &mut motion);
        }
        motion
    }))
}

/// The pose around one touch, if it has been read.
pub fn motion(library: &Library, id: i64, t_ms: i64, person: u16) -> Result<Option<Motion>> {
    load(library, id, t_ms, person, camera(library, id)?.as_ref(), &crate::versions::keyframes(library, id)?)
}

/// Read cached joints without running inference or resolving the active version again.
/// A different version may use the same number for somebody in another box.
pub fn cached_pose(library: &Library, id: i64, t_ms: i64, person: u16, bbox: [f32; 4]) -> Result<Option<Motion>> {
    Ok(saved(library, id, &format!("{t_ms}-{person}"))?
        .filter(|s| s.motion.person == person && iou(s.bbox, bbox) > 0.5)
        .map(|s| s.motion))
}

/// Each of `touches`, with what its pose shows if it has been read.
pub fn judged(library: &Library, id: i64, touches: &[Touched]) -> Result<Vec<(Touched, Option<Analysis>)>> {
    let camera = camera(library, id)?;
    let keys = crate::versions::keyframes(library, id)?;
    touches
        .iter()
        .map(|&t| {
            let found = load(library, id, t.t_ms, t.person, camera.as_ref(), &keys)?;
            Ok((t, found.map(|m| judge(t.action, &m))))
        })
        .collect()
}

/// Every touch of the version in use, with what its pose shows if it has been
/// read.
pub fn report(library: &Library, id: i64) -> Result<Vec<(Touched, Option<Analysis>)>> {
    judged(library, id, &touches(library, id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_is_filled_in_between_pictures_but_not_across_a_long_gap() {
        let boxes = Boxes(BTreeMap::from([
            (0, vec![(1, [0.0, 0.0, 0.2, 0.2])]),
            (100, vec![(1, [0.1, 0.0, 0.3, 0.2])]),
            (2000, vec![(1, [0.5, 0.0, 0.7, 0.2])]),
        ]));
        let half = boxes.at(1, 50).unwrap();
        assert!((half[0] - 0.05).abs() < 1e-6, "{half:?}");
        assert_eq!(boxes.at(1, 180), Some([0.1, 0.0, 0.3, 0.2]));
        assert_eq!(boxes.at(1, 1000), None);
        assert_eq!(boxes.at(2, 50), None);
    }

    #[test]
    fn only_players_as_near_the_camera_cover_one() {
        let mine = [0.4, 0.4, 0.5, 0.8];
        // Half over mine, standing level; and one far behind, over all of it.
        let boxes = Boxes(BTreeMap::from([(
            0,
            vec![(1, mine), (2, [0.45, 0.4, 0.55, 0.8]), (3, [0.3, 0.3, 0.6, 0.6])],
        )]));
        assert!((boxes.covered(1, 0, mine) - 0.5).abs() < 1e-5);
    }
}
