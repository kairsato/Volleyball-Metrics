//! Knowing players again from one match to the next, by their face, and by
//! their body and clothes. Some fifty pictures of a video are read, each chosen
//! for showing the most people still short of a good view. What is kept is
//! numbers, not pictures, a file a video, by which box in the tracks each was
//! measured from: so what was measured follows a player when people are told
//! apart again.
//!
//! Only players of a team that is known, and not ignored, are measured, and
//! never the faces of a team marked under 18.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use vball_store::Library;
use vball_vision::face::{BATCH, BODY, Describer, FACE, MODELS, Picture, unit};
use vball_vision::manifest::Manifest;
use vball_vision::runtime::{Device, Runtime};

use crate::identify::summary;
use crate::season;

/// Pictures read of a match, one from each of as many equal stretches of it.
const SHOTS: usize = 56;
/// Someone with fewer views than this has more looked for when the video is
/// next read.
const FEW: usize = 8;
/// Changes when what is measured, or what of, does.
const READING: u32 = 1;
/// How sure it has to be who a box shows, of 100.
const SURE: u8 = 70;
const LINES: u32 = 1080;

/// What may be measured of someone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum May {
    Body,
    Face,
}

/// One view of someone.
#[derive(Clone, Debug, PartialEq)]
struct View {
    segment: u32,
    /// Which of the segment's boxes it is.
    row: u32,
    /// Whether a face was looked for.
    looked: bool,
    face: Option<Vec<f32>>,
    body: Vec<f32>,
}

#[derive(Default)]
struct Saved {
    stamp: String,
    /// People no good view was found of, so that they aren't looked for each time.
    unseen: BTreeSet<u16>,
    views: Vec<View>,
}

/// What comes before the numbers in a file.
#[derive(Serialize, Deserialize)]
struct Head {
    stamp: String,
    unseen: BTreeSet<u16>,
    /// Segment, row, and whether a face was looked for and was found.
    views: Vec<(u32, u32, bool, bool)>,
}

impl Saved {
    fn bytes(&self) -> Result<Vec<u8>> {
        let head = Head {
            stamp: self.stamp.clone(),
            unseen: self.unseen.clone(),
            views: self.views.iter().map(|v| (v.segment, v.row, v.looked, v.face.is_some())).collect(),
        };
        let mut out = serde_json::to_vec(&head)?;
        out.push(b'\n');
        for v in &self.views {
            for x in v.face.iter().flatten().chain(&v.body) {
                out.extend(((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
            }
        }
        Ok(out)
    }

    fn read(bytes: &[u8]) -> Option<Saved> {
        let end = bytes.iter().position(|&b| b == b'\n')?;
        let head: Head = serde_json::from_slice(&bytes[..end]).ok()?;
        let mut numbers = bytes[end + 1..].as_chunks::<2>().0.iter().map(|&b| f32::from(i16::from_le_bytes(b)) / 32767.0);
        let mut take = |n: usize| -> Option<Vec<f32>> {
            let v: Vec<f32> = numbers.by_ref().take(n).collect();
            (v.len() == n).then_some(v)
        };
        let mut views = Vec::with_capacity(head.views.len());
        for (segment, row, looked, seen) in head.views {
            let face = if seen { Some(take(FACE)?) } else { None };
            views.push(View { segment, row, looked, face, body: take(BODY)? });
        }
        Some(Saved { stamp: head.stamp, unseen: head.unseen, views })
    }
}

fn saved(library: &Library, id: i64) -> Result<Option<Saved>> {
    // One that can't be read is measured from the video again.
    Ok(library.faces(id)?.and_then(|bytes| Saved::read(&bytes)))
}

fn stamp(models: &Path) -> Result<String> {
    let manifest = Manifest::read(models)?;
    let mut out = READING.to_string();
    for name in MODELS {
        out += " ";
        out += manifest.get(name)?.sha256.get(..12).context("a model has no checksum")?;
    }
    Ok(out)
}

/// Whether the models it takes are here.
pub fn available(models: &Path) -> bool {
    Describer::available(models)
}

/// Whose measurements may be kept, and of what.
fn allowed(library: &Library, id: i64) -> Result<BTreeMap<u16, May>> {
    let Some(summary) = summary(library, id)? else {
        return Ok(BTreeMap::new());
    };
    let teams = season::known_teams(library, id)?;
    let ignored = season::ignored(library, id)?;
    let young: HashSet<i64> = library.teams()?.into_iter().filter(|t| t.under18).map(|t| t.id).collect();
    let sides = [0, 1].map(|s| {
        let team = teams[s].filter(|_| !ignored[s])?;
        Some(if young.contains(&team) { May::Body } else { May::Face })
    });
    Ok(summary
        .people
        .iter()
        .filter(|p| p.player && (1..=2).contains(&p.team))
        .filter_map(|p| Some((p.id, sides[usize::from(p.team) - 1]?)))
        .collect())
}

/// Who each view shows, as people are now told apart.
fn whose(library: &Library, id: i64, views: &[View]) -> Result<Vec<u16>> {
    let mut segments: HashMap<u32, Vec<(u16, u8)>> = HashMap::new();
    views
        .iter()
        .map(|v| {
            if !segments.contains_key(&v.segment) {
                segments.insert(v.segment, library.identity_segment(id, v.segment)?);
            }
            Ok(segments[&v.segment].get(v.row as usize).map_or(0, |w| w.0))
        })
        .collect()
}

/// Takes out what may not be kept. Returns whether there was any.
fn prune(saved: &mut Saved, whose: &[u16], may: &BTreeMap<u16, May>) -> bool {
    let mut changed = false;
    let mut whose = whose.iter();
    saved.views.retain_mut(|v| {
        let may = whose.next().and_then(|p| may.get(p));
        if may == Some(&May::Body) && v.looked {
            (v.looked, v.face) = (false, None);
            changed = true;
        }
        changed |= may.is_none();
        may.is_some()
    });
    let had = saved.unseen.len();
    saved.unseen.retain(|p| may.contains_key(p));
    changed || saved.unseen.len() != had
}

/// Deletes measurements of anyone whose may no longer be kept, as when their
/// team is ignored or marked under 18.
pub fn tidy(library: &Library, id: i64) -> Result<()> {
    if let Some(mut saved) = saved(library, id)? {
        let whose = whose(library, id, &saved.views)?;
        if prune(&mut saved, &whose, &allowed(library, id)?) {
            library.save_faces(id, &saved.bytes()?)?;
        }
    }
    Ok(())
}

/// Deletes what was measured of these people in a video.
pub(crate) fn forget(library: &Library, id: i64, people: &[u16]) -> Result<()> {
    let Some(mut saved) = saved(library, id)? else {
        // One that can't be read might still hold them.
        return library.forget_faces(id);
    };
    let whose = whose(library, id, &saved.views)?;
    let mut whose = whose.iter();
    saved.views.retain(|_| whose.next().is_some_and(|p| !people.contains(p)));
    // Not looked for again either.
    saved.unseen.extend(people);
    library.save_faces(id, &saved.bytes()?)
}

/// Those a video still has to be read for: anyone not measured as they may be.
fn missing(saved: &Saved, whose: &[u16], may: &BTreeMap<u16, May>) -> BTreeSet<u16> {
    let done: HashSet<u16> = saved
        .views
        .iter()
        .zip(whose)
        .filter(|(v, p)| v.looked || may.get(p) == Some(&May::Body))
        .map(|(_, &p)| p)
        .chain(saved.unseen.iter().copied())
        .collect();
    may.keys().copied().filter(|p| !done.contains(p)).collect()
}

/// Whether reading a video would measure someone who hasn't been.
pub fn unread(library: &Library, id: i64, models: &Path) -> Result<bool> {
    let may = allowed(library, id)?;
    if may.is_empty() {
        return Ok(false);
    }
    let stamp = stamp(models)?;
    let saved = saved(library, id)?.filter(|s| s.stamp == stamp).unwrap_or_default();
    Ok(!missing(&saved, &whose(library, id, &saved.views)?, &may).is_empty())
}

/// A clear sight of someone in the tracks.
#[derive(Clone, Copy, Debug)]
struct Sight {
    t_ms: i64,
    segment: u32,
    row: u32,
    person: u16,
    bbox: [f32; 4],
}

/// Every sight of these people that is whole and with nobody in the way.
fn sights(library: &Library, id: i64, people: &BTreeSet<u16>, shape: f32) -> Result<Vec<Sight>> {
    let mut out = Vec::new();
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        let who = library.identity_segment(id, segment.n)?;
        ensure!(who.len() == tracks.people.len(), "the saved identities don't match the tracks");
        let mut start = 0;
        for there in tracks.people.chunk_by(|a, b| a.frame == b.frame) {
            let boxes: Vec<[f32; 4]> = there.iter().map(|p| [p.x1, p.y1, p.x2, p.y2]).collect();
            for (i, b) in boxes.iter().enumerate() {
                let (person, sure) = who[start + i];
                if sure >= SURE && people.contains(&person) && clear(i, &boxes, shape) {
                    out.push(Sight {
                        t_ms: tracks.times_ms[there[i].frame as usize],
                        segment: segment.n,
                        row: (start + i) as u32,
                        person,
                        bbox: *b,
                    });
                }
            }
            start += there.len();
        }
    }
    Ok(out)
}

/// Whether box `i` is whole, standing and hardly covered. `shape` is the
/// picture's width over its height.
fn clear(i: usize, boxes: &[[f32; 4]], shape: f32) -> bool {
    let b = boxes[i];
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let tall = h / (w * shape).max(1e-6);
    let inside = b[0] > 0.005 && b[1] > 0.005 && b[2] < 0.995 && b[3] < 0.995;
    inside
        && (1.5..4.5).contains(&tall)
        && boxes.iter().enumerate().all(|(j, o)| {
            let both = (b[2].min(o[2]) - b[0].max(o[0])).max(0.0) * (b[3].min(o[3]) - b[1].max(o[1])).max(0.0);
            i == j || both < 0.12 * w * h
        })
}

/// The pictures to read: one from each stretch of the video, showing the most
/// people still short of views, and the larger the better.
fn choose(sights: &[Sight], had: &HashMap<u16, usize>) -> Vec<(i64, Vec<Sight>)> {
    let mut heights: HashMap<u16, Vec<f32>> = HashMap::new();
    for s in sights {
        heights.entry(s.person).or_default().push(s.bbox[3] - s.bbox[1]);
    }
    let usual: HashMap<u16, f32> = heights
        .into_iter()
        .map(|(p, mut h)| {
            h.sort_by(f32::total_cmp);
            (p, h[h.len() / 2].max(1e-6))
        })
        .collect();
    let mut moments: BTreeMap<i64, BTreeMap<u16, Sight>> = BTreeMap::new();
    for s in sights {
        moments.entry(s.t_ms).or_default().entry(s.person).or_insert(*s);
    }
    let (Some((&first, _)), Some((&last, _))) = (moments.first_key_value(), moments.last_key_value()) else {
        return Vec::new();
    };
    let mut had = had.clone();
    let mut out = Vec::new();
    let edge = |i: usize| first + (last + 1 - first) * i as i64 / SHOTS as i64;
    for i in 0..SHOTS {
        let worth = |there: &BTreeMap<u16, Sight>| -> f32 {
            there
                .iter()
                .map(|(p, s)| ((s.bbox[3] - s.bbox[1]) / usual[p]).min(1.5) / (1 + had.get(p).copied().unwrap_or(0)) as f32)
                .sum()
        };
        let best = moments.range(edge(i)..edge(i + 1)).max_by(|a, b| worth(a.1).total_cmp(&worth(b.1)));
        if let Some((&t, there)) = best {
            for p in there.keys() {
                *had.entry(*p).or_default() += 1;
            }
            out.push((t, there.values().copied().collect()));
        }
    }
    out
}

/// The picture shown at `t_ms`, in the video's own time.
fn picture(path: &Path, start_ms: i64, t_ms: i64, size: (u32, u32)) -> Result<Vec<u8>> {
    let at = t_ms + start_ms;
    let mut source = vball_media::stream(path, Some((at as f64 / 1000.0 - 0.02).max(0.0)), size.0, size.1)?;
    while let Some(picture) = source.read()? {
        // Times are rounded to a millisecond.
        if picture.t_ms >= at - 2 {
            return Ok(picture.rgb);
        }
    }
    bail!("there is no picture at {t_ms} ms")
}

/// Measures everyone in a video who may be and hasn't been. `go_on` is told how
/// many pictures of how many are done, and says whether to carry on. Returns how
/// many views were measured.
pub fn read(
    library: &Library,
    id: i64,
    models: &Path,
    nvidia: &Path,
    device: Device,
    go_on: &mut dyn FnMut(usize, usize) -> Result<bool>,
) -> Result<usize> {
    let may = allowed(library, id)?;
    let stamp = stamp(models)?;
    let mut saved = saved(library, id)?.filter(|s| s.stamp == stamp).unwrap_or_default();
    saved.stamp = stamp;
    let mut now = whose(library, id, &saved.views)?;
    if missing(&saved, &now, &may).is_empty() {
        return Ok(0);
    }
    // Views no face was looked for in, of someone it may be now, are made again.
    let mut whose_now = now.iter();
    saved.views.retain(|v| whose_now.next().is_some_and(|p| v.looked || may.get(p) == Some(&May::Body)));
    now = whose(library, id, &saved.views)?;
    let mut had: HashMap<u16, usize> = HashMap::new();
    for p in &now {
        *had.entry(*p).or_default() += 1;
    }
    let short: BTreeSet<u16> = may.keys().copied().filter(|p| !saved.unseen.contains(p) && had.get(p).is_none_or(|&n| n < FEW)).collect();

    let video = library.get(id)?.video;
    let path = PathBuf::from(&video.path);
    if !path.is_file() {
        bail!("the video is no longer at {}", video.path);
    }
    let there: HashSet<(u32, u32)> = saved.views.iter().map(|v| (v.segment, v.row)).collect();
    let mut found = sights(library, id, &short, video.width as f32 / video.height as f32)?;
    found.retain(|s| !there.contains(&(s.segment, s.row)));
    let shots = choose(&found, &had);

    let mut views = Vec::new();
    if !shots.is_empty() {
        let height = video.height.min(LINES);
        let size = ((video.width * height / video.height) & !1, height);
        let start_ms = (video.start_s * 1000.0).round() as i64;
        let mut model = Describer::open(models, &Runtime::new(device, nvidia)?)?;
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| -> Result<()> {
            // Finding a place in a video takes longer than measuring who is there.
            let (send, pictures) = sync_channel(2);
            for _ in 0..3 {
                let (send, next, shots, path) = (send.clone(), &next, &shots, &path);
                scope.spawn(move || {
                    while let Some((t, there)) = shots.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if send.send((there, picture(path, start_ms, *t, size))).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(send);
            let (mut done, mut trouble) = (0, None);
            for (there, picture) in pictures {
                match picture {
                    Ok(rgb) => measure(&mut model, &rgb, size, there, &may, &mut views)?,
                    // One picture that can't be read doesn't cost the rest.
                    Err(e) => trouble = Some(e),
                }
                done += 1;
                if !go_on(done, shots.len())? {
                    return Ok(());
                }
            }
            match trouble {
                Some(e) if views.is_empty() => Err(e),
                _ => Ok(()),
            }
        })?;
    }
    let measured = views.len();
    saved.views.extend(views);
    let whose = whose(library, id, &saved.views)?;
    let seen: HashSet<u16> = whose.iter().copied().collect();
    saved.unseen.extend(short.into_iter().filter(|p| !seen.contains(p)));
    // What may be kept can have changed since this began.
    prune(&mut saved, &whose, &allowed(library, id)?);
    library.save_faces(id, &saved.bytes()?)?;
    Ok(measured)
}

fn measure(
    model: &mut Describer,
    rgb: &[u8],
    (w, h): (u32, u32),
    there: &[Sight],
    may: &BTreeMap<u16, May>,
    out: &mut Vec<View>,
) -> Result<()> {
    let cuts: Vec<(&Sight, Picture)> = there
        .iter()
        .filter_map(|s| {
            let [x1, y1, x2, y2] = s.bbox;
            let (px, py) = ((x2 - x1) * 0.04, (y2 - y1) * 0.03);
            Some((s, Picture::cut(rgb, (w as usize, h as usize), [x1 - px, y1 - py, x2 + px, y2 + py])?))
        })
        .collect();
    for some in cuts.chunks(BATCH) {
        let bodies = model.bodies(&some.iter().map(|c| &c.1).collect::<Vec<_>>())?;
        for ((s, cut), body) in some.iter().zip(bodies) {
            let Some(body) = body else { continue };
            let looked = may.get(&s.person) == Some(&May::Face);
            let face = if looked { model.face(cut)? } else { None };
            out.push(View { segment: s.segment, row: s.row, looked, face, body });
        }
    }
    Ok(())
}

/// How someone looks over a whole video.
#[derive(Clone, Debug, Default)]
pub(crate) struct Looks {
    pub face: Option<Vec<f32>>,
    /// Pictures their face was seen in.
    pub faces: usize,
    pub body: Option<Vec<f32>>,
}

/// How everyone measured in a video looks, by their number there.
pub(crate) fn looks(library: &Library, id: i64) -> Result<BTreeMap<u16, Looks>> {
    let Some(saved) = saved(library, id)? else {
        return Ok(BTreeMap::new());
    };
    let whose = whose(library, id, &saved.views)?;
    Ok(averaged(&saved.views, &whose))
}

fn averaged(views: &[View], whose: &[u16]) -> BTreeMap<u16, Looks> {
    let mut by: BTreeMap<u16, Vec<&View>> = BTreeMap::new();
    for (v, &p) in views.iter().zip(whose) {
        if p != 0 {
            by.entry(p).or_default().push(v);
        }
    }
    let mean = |all: &[&Vec<f32>]| {
        let mut sum = vec![0f32; all.first()?.len()];
        for v in all {
            sum.iter_mut().zip(*v).for_each(|(s, x)| *s += x);
        }
        unit(sum)
    };
    by.into_iter()
        .map(|(p, views)| {
            let faces: Vec<&Vec<f32>> = views.iter().filter_map(|v| v.face.as_ref()).collect();
            let bodies: Vec<&Vec<f32>> = views.iter().map(|v| &v.body).collect();
            (p, Looks { face: mean(&faces), faces: faces.len(), body: mean(&bodies) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn along(n: usize, k: usize) -> Vec<f32> {
        let mut v = vec![0.0; n];
        v[k] = 1.0;
        v
    }

    fn view(row: u32, looked: bool, face: bool) -> View {
        View { segment: 2, row, looked, face: face.then(|| along(FACE, row as usize)), body: along(BODY, row as usize) }
    }

    #[test]
    fn what_is_saved_reads_back_and_a_cut_short_file_does_not() {
        let saved = Saved { stamp: "a b".into(), unseen: [4].into(), views: vec![view(0, true, true), view(1, true, false), view(2, false, false)] };
        let bytes = saved.bytes().unwrap();
        let back = Saved::read(&bytes).unwrap();
        assert_eq!((back.stamp, back.unseen, back.views), (saved.stamp, saved.unseen, saved.views));
        assert!(Saved::read(&bytes[..bytes.len() - 2]).is_none());
        assert!(Saved::read(b"").is_none());
    }

    #[test]
    fn nothing_is_kept_of_those_ignored_nor_faces_of_the_under_18() {
        let mut saved = Saved { unseen: [3, 9].into(), views: vec![view(0, true, true), view(1, true, true), view(2, true, true)], ..Saved::default() };
        let may = BTreeMap::from([(1, May::Face), (2, May::Body), (3, May::Face)]);
        assert!(prune(&mut saved, &[1, 2, 7], &may));
        assert_eq!(saved.views, vec![view(0, true, true), view(1, false, false)]);
        assert_eq!(saved.unseen, [3].into());
        assert!(!prune(&mut saved, &[1, 2], &may));
        // Of age again, the second is read again; the third was looked for.
        assert!(missing(&saved, &[1, 2], &may).is_empty());
        let of_age = BTreeMap::from([(1, May::Face), (2, May::Face), (3, May::Face), (5, May::Body)]);
        assert_eq!(missing(&saved, &[1, 2], &of_age), [2, 5].into());
    }

    #[test]
    fn pictures_go_to_whoever_is_short_of_them() {
        let at = |t_ms: i64, person: u16| Sight { t_ms, segment: 0, row: 0, person, bbox: [0.1, 0.1, 0.2, 0.5] };
        // One player is always in sight; the other only ever without them.
        let sights: Vec<Sight> = (0..200).map(|i| at(i * 100, if i % 4 == 0 { 2 } else { 1 })).collect();
        let shots = choose(&sights, &HashMap::new());
        assert_eq!(shots.len(), SHOTS);
        let of = |p: u16| shots.iter().filter(|s| s.1[0].person == p).count();
        assert!(of(1).abs_diff(of(2)) <= 16, "{} and {}", of(1), of(2));
        // Someone with plenty already gives way.
        let shots = choose(&sights, &HashMap::from([(1, 500)]));
        assert!(shots.iter().filter(|s| s.1[0].person == 2).count() > 40);
        assert!(choose(&[], &HashMap::new()).is_empty());
    }

    #[test]
    fn a_covered_cut_off_or_lying_player_is_no_good_view() {
        let shape = 16.0 / 9.0;
        let me = [0.4, 0.3, 0.46, 0.6];
        assert!(clear(0, &[me], shape));
        assert!(!clear(0, &[me, [0.42, 0.3, 0.48, 0.6]], shape));
        assert!(!clear(0, &[[0.4, 0.3, 0.6, 0.5]], shape));
        assert!(!clear(0, &[[0.0, 0.3, 0.06, 0.6]], shape));
    }
}
