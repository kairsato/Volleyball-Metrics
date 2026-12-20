//! Making a video of chosen moments, with who is who, the ball and the score
//! drawn on, cut to 9:16 if asked, and faces blurred where a team is under 18.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use vball_core::ball::PLAYER_MODEL;
use vball_events::game::Game;
use vball_media::cut::{Part, Pictures, Writer, join};
use vball_stats::Clip;
use vball_store::Library;
use vball_vision::manifest::Manifest;
use vball_vision::players::PlayerModel;
use vball_vision::runtime::{Device, Runtime};

use crate::events;
use crate::identify::summary;
use crate::season::team_names;
use crate::versions;

#[derive(Clone, Default)]
pub struct Options {
    /// Cut to 9:16, following the ball.
    pub vertical: bool,
    /// Draw names, the ball and the score.
    pub overlays: bool,
    /// Blur faces whoever is playing.
    pub blur: bool,
    /// The folder of models, to look for faces to blur.
    pub models: PathBuf,
}

/// How sure the detector must be that something is a person before its head
/// is blurred. Far below what the analysis asks for: a face left in is worse
/// than a patch blurred for nothing.
const PERHAPS: f32 = 0.1;

/// Parts of the picture looked at enlarged as well as the whole, so that small
/// and seated people are found: left, top, width, height.
const TILES: [[f32; 4]; 7] = [
    [0.0, 0.0, 1.0, 1.0],
    [0.0, 0.0, 0.4, 0.6],
    [0.3, 0.0, 0.4, 0.6],
    [0.6, 0.0, 0.4, 0.6],
    [0.0, 0.4, 0.4, 0.6],
    [0.3, 0.4, 0.4, 0.6],
    [0.6, 0.4, 0.4, 0.6],
];

/// The person detector, turned up to miss as few as it can.
fn watcher(models: &Path) -> Result<PlayerModel> {
    let mut spec = Manifest::read(models)?.get(PLAYER_MODEL)?.clone();
    spec.threshold = PERHAPS;
    let device = if cfg!(windows) {
        Device::DirectMl
    } else {
        Device::Cpu
    };
    PlayerModel::open(&spec, models, &Runtime::new(device, Path::new(""))?)
}

/// Everyone the detector can find in one picture, as fractions of it.
fn look(model: &mut PlayerModel, picture: &[u8], width: u32, height: u32) -> Result<Vec<[f32; 4]>> {
    let mut out = Vec::new();
    let mut tile = Vec::new();
    for [left, top, across, down] in TILES {
        let (x, y) = (
            (left * width as f32) as usize,
            (top * height as f32) as usize,
        );
        let w = ((across * width as f32) as usize).min(width as usize - x);
        let h = ((down * height as f32) as usize).min(height as usize - y);
        tile.clear();
        for row in y..y + h {
            let start = (row * width as usize + x) * 3;
            tile.extend_from_slice(&picture[start..start + w * 3]);
        }
        for f in model.detect(&tile, w as u32, h as u32)? {
            out.push([
                left + f.x1 * across,
                top + f.y1 * down,
                left + f.x2 * across,
                top + f.y2 * down,
            ]);
        }
    }
    Ok(out)
}

/// The longest video this makes, so that a slip doesn't fill the disk.
const LONGEST_S: f64 = 20.0 * 60.0;

/// The people in one picture: box and person number.
type Boxes = Vec<([f32; 4], u16)>;

/// What is known about one video, for drawing on it.
struct Known {
    times: Vec<i64>,
    people: Vec<Boxes>,
    ball: Vec<(i64, f32, f32)>,
    names: HashMap<u16, (String, u8)>,
    game: Option<Game>,
    teams: [String; 2],
    blur: bool,
    /// The time of the last picture analysed.
    analysed_to: i64,
}

impl Known {
    fn read(library: &Library, id: i64) -> Result<Known> {
        let mut times = Vec::new();
        let mut people: Vec<Boxes> = Vec::new();
        for segment in library.segments(id)? {
            let tracks = library.read_segment(id, segment.n)?;
            let who = library.identity_segment(id, segment.n)?;
            let base = times.len();
            times.extend_from_slice(&tracks.times_ms);
            people.resize(times.len(), Vec::new());
            for (i, p) in tracks.people.iter().enumerate() {
                let person = who.get(i).map_or(0, |w| w.0);
                people[base + p.frame as usize].push(([p.x1, p.y1, p.x2, p.y2], person));
            }
        }
        // People are looked for in every few pictures only; keep those.
        let analysed_to = times.last().copied().unwrap_or(0);
        let pictures = times.clone();
        let (times, mut people): (Vec<i64>, Vec<Boxes>) = times
            .into_iter()
            .zip(people)
            .filter(|(_, boxes)| !boxes.is_empty())
            .unzip();
        // The user's keyframes. Where the ball was is so whatever it was read
        // from; whose box is whose only holds in the analysis's own numbering.
        let keyed = versions::keyframes(library, id)?;
        if versions::people_are_own(library, id)? {
            for (&t, boxes) in times.iter().zip(&mut people) {
                for p in &keyed.people {
                    if let Some(bbox) = keyed.box_of(p.person, t) {
                        boxes.retain(|b| b.1 != p.person);
                        boxes.push((bbox, p.person));
                    }
                }
            }
        }
        let mut ball: Vec<(i64, f32, f32)> = library
            .ball(id)?
            .unwrap_or_default()
            .into_iter()
            .map(|(t, x, y, _, _)| (i64::from(t), x, y))
            .collect();
        keyed.over_ball(&mut ball, &pictures, |b| b.0, |t, x, y| (t, x, y));
        let info = library.match_info(id)?;
        let under18 = library
            .teams()?
            .iter()
            .any(|t| t.under18 && (info.team1 == Some(t.id) || info.team2 == Some(t.id)));
        Ok(Known {
            times,
            people,
            ball,
            names: summary(library, id)?
                .map(|s| {
                    s.people
                        .into_iter()
                        .filter_map(|p| Some((p.id, (p.name?, p.team))))
                        .collect()
                })
                .unwrap_or_default(),
            // Cut from the analysis, whose people and ball it draws.
            game: events::saved_tracked(library, id)?,
            teams: team_names(library, id)?,
            blur: under18,
            analysed_to,
        })
    }

    /// The pictures analysed from `from` to `to`.
    fn between(&self, from: i64, to: i64) -> &[Boxes] {
        let a = self.times.partition_point(|&t| t < from);
        let b = self.times.partition_point(|&t| t <= to);
        &self.people[a..b]
    }

    fn nearest(&self, at: i64) -> Option<(i64, &Boxes)> {
        let i = self.times.partition_point(|&t| t < at);
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter(|&i| i < self.times.len() && (self.times[i] - at).abs() <= 200)
            .min_by_key(|&i| (self.times[i] - at).abs())
            .map(|i| (self.times[i], &self.people[i]))
    }

    fn ball_at(&self, at: i64) -> Option<(f32, f32)> {
        let i = self.ball.partition_point(|b| b.0 < at);
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter_map(|i| self.ball.get(i))
            .filter(|b| (b.0 - at).abs() <= 40)
            .min_by_key(|b| (b.0 - at).abs())
            .map(|b| (b.1, b.2))
    }

    /// The set and score on screen at `at`.
    fn score(&self, at: i64) -> Option<(u32, [u32; 2])> {
        let rallies: Vec<_> = self
            .game
            .as_ref()?
            .rallies
            .iter()
            .filter(|r| !r.void)
            .collect();
        // The last rally that has ended gives the score; a new set starts afresh.
        let over = rallies.iter().rposition(|r| r.to_ms <= at);
        let next = over.map_or(0, |i| i + 1);
        let set = rallies.get(next).or(rallies.last()).map(|r| r.set)?;
        let score = over
            .map(|i| rallies[i])
            .filter(|r| r.set == set)
            .map_or([0, 0], |r| r.score);
        Some((set, score))
    }
}

/// Where the 9:16 window's left edge is for each picture: it follows the ball,
/// smoothly, and stays put where there is none.
fn windows(known: &Known, from: i64, fps: u32, count: usize, width: u32, crop: u32) -> Vec<u32> {
    let room = width - crop;
    let mut centre = Vec::with_capacity(count);
    let mut last = 0.5f32;
    for i in 0..count {
        if let Some((x, _)) = known.ball_at(from + i as i64 * 1000 / i64::from(fps)) {
            last = x;
        }
        centre.push(last);
    }
    // Smoothed forwards and then backwards, so that it neither lags nor jumps.
    let ease = 1.0 - (-1.0 / (0.35 * fps as f32)).exp();
    for i in 1..count {
        centre[i] = centre[i - 1] + ease * (centre[i] - centre[i - 1]);
    }
    for i in (0..count.saturating_sub(1)).rev() {
        centre[i] = centre[i + 1] + ease * (centre[i] - centre[i + 1]);
    }
    centre
        .into_iter()
        .map(|c| (c * width as f32 - crop as f32 / 2.0).clamp(0.0, room as f32) as u32 & !1)
        .collect()
}

/// Makes a patch of an RGB picture unreadable: each block takes one colour.
fn pixelate(picture: &mut [u8], width: u32, height: u32, area: [f32; 4]) {
    let (w, h) = (width as usize, height as usize);
    let x0 = (area[0] * width as f32).max(0.0) as usize;
    let y0 = (area[1] * height as f32).max(0.0) as usize;
    let x1 = ((area[2] * width as f32).ceil().max(0.0) as usize).min(w);
    let y1 = ((area[3] * height as f32).ceil().max(0.0) as usize).min(h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    // A head ends up a few blocks across, whatever its size.
    let block = ((x1 - x0) / 3).max(8);
    for top in (y0..y1).step_by(block) {
        for left in (x0..x1).step_by(block) {
            let (bottom, right) = ((top + block).min(y1), (left + block).min(x1));
            let mut sum = [0u32; 3];
            for y in top..bottom {
                for x in left..right {
                    for (c, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(picture[(y * w + x) * 3 + c]);
                    }
                }
            }
            let n = ((bottom - top) * (right - left)) as u32;
            let mean = sum.map(|t| (t / n) as u8);
            for y in top..bottom {
                for x in left..right {
                    picture[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&mean);
                }
            }
        }
    }
}

/// The part of a person's box their head is in, with room to spare.
fn head(b: [f32; 4]) -> [f32; 4] {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    [
        b[0] - 0.1 * w,
        b[1] - 0.06 * h,
        b[2] + 0.1 * w,
        b[1] + 0.24 * h,
    ]
}

/// Joins areas that mostly cover each other, so that the same head isn't
/// pixelated many times over, each time more coarsely.
fn merged(mut areas: Vec<[f32; 4]>) -> Vec<[f32; 4]> {
    let size = |a: &[f32; 4]| (a[2] - a[0]).max(0.0) * (a[3] - a[1]).max(0.0);
    areas.sort_by(|a, b| size(b).total_cmp(&size(a)));
    let mut kept: Vec<[f32; 4]> = Vec::new();
    for a in areas {
        let inside = kept.iter_mut().find(|k| {
            let shared = [
                a[0].max(k[0]),
                a[1].max(k[1]),
                a[2].min(k[2]),
                a[3].min(k[3]),
            ];
            size(&shared) > 0.6 * size(&a)
        });
        match inside {
            // Grown to cover both, so nothing that was covered stops being.
            Some(k) => {
                *k = [
                    a[0].min(k[0]),
                    a[1].min(k[1]),
                    a[2].max(k[2]),
                    a[3].max(k[3]),
                ];
            }
            None => kept.push(a),
        }
    }
    kept
}

fn ass_time(ms: i64) -> String {
    let cs = ms.max(0) / 10;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360_000,
        cs / 6000 % 60,
        cs / 100 % 60,
        cs % 100
    )
}

/// Text that can't be taken for ASS commands.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '{' | '}' | '\\' | '\r' | '\n'))
        .collect()
}

/// Captions for one moment. `lefts` is where the 9:16 window is, per picture.
#[allow(clippy::too_many_arguments)]
fn captions(
    known: &Known,
    from: i64,
    length_ms: i64,
    fps: u32,
    size: (u32, u32),
    full_width: u32,
    lefts: &[u32],
    title: &str,
) -> String {
    let (w, h) = size;
    let font = h / 36;
    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, OutlineColour, BackColour, Bold, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV\n\
         Style: Name,Arial,{font},&H00FFFFFF,&H00000000,&H80000000,1,1,2,0,2,0,0,0\n\
         Style: Board,Arial,{},&H00FFFFFF,&H00000000,&H60000000,1,3,6,0,7,16,16,16\n\
         Style: Title,Arial,{font},&H00FFFFFF,&H00000000,&H60000000,0,3,5,0,1,16,16,16\n\
         Style: Ball,Arial,{font},&H004DD8FF,&H00000000,&H00000000,0,1,1,0,7,0,0,0\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Text\n",
        font + 4
    );
    let step = 100i64;
    let mut line = |from_ms: i64, to_ms: i64, style: &str, text: &str| {
        let _ = writeln!(
            out,
            "Dialogue: 0,{},{},{style},{text}",
            ass_time(from_ms),
            ass_time(to_ms)
        );
    };
    if !title.is_empty() {
        line(0, length_ms.min(2500), "Title", &plain(title));
    }
    let x_of = |x: f32, i: usize| x * full_width as f32 - lefts.get(i).copied().unwrap_or(0) as f32;
    let mut board = String::new();
    let mut since = 0;
    let mut at = 0;
    while at < length_ms {
        let picture = (at * i64::from(fps) / 1000) as usize;
        let now = known.score(from + at).map_or_else(String::new, |(set, s)| {
            format!(
                "{} {}  -  {} {}   (set {set})",
                plain(&known.teams[0]),
                s[0],
                s[1],
                plain(&known.teams[1])
            )
        });
        if now != board {
            if !board.is_empty() {
                line(since, at, "Board", &board);
            }
            (board, since) = (now, at);
        }
        if let Some((_, boxes)) = known.nearest(from + at) {
            for (b, person) in boxes {
                let Some((name, _)) = known.names.get(person) else {
                    continue;
                };
                let x = x_of((b[0] + b[2]) / 2.0, picture);
                let y = b[1] * h as f32 - 4.0;
                if x > 0.0 && x < w as f32 {
                    let text = format!("{{\\pos({x:.0},{y:.0})}}{}", plain(name));
                    line(at, (at + step).min(length_ms), "Name", &text);
                }
            }
        }
        at += step;
    }
    if !board.is_empty() {
        line(since, length_ms, "Board", &board);
    }
    // The ball, every other picture, as a dot with a short fading tail.
    let frame = 1000 / i64::from(fps);
    let mut i = 0;
    while (i as i64) * frame < length_ms {
        let t = i as i64 * 1000 / i64::from(fps);
        let r = h as f32 / 150.0;
        for back in 0..5i64 {
            let Some((x, y)) = known.ball_at(from + t - back * 50) else {
                continue;
            };
            let (x, y) = (x_of(x, i), y * h as f32);
            let s = r * (1.0 - back as f32 * 0.16);
            let alpha = back * 45;
            let text = format!(
                "{{\\pos({x:.0},{y:.0})\\alpha&H{alpha:02X}&\\p1}}m {a:.0} 0 b {a:.0} {b:.0} {b:.0} {a:.0} 0 {a:.0} {c:.0} {a:.0} {d:.0} {b:.0} {d:.0} 0 {d:.0} {c:.0} {c:.0} {d:.0} 0 {d:.0} {b:.0} {d:.0} {a:.0} {c:.0} {a:.0} 0",
                a = s,
                b = s * 0.55,
                c = -s * 0.55,
                d = -s,
            );
            line(t, t + 2 * frame, "Ball", &text);
        }
        i += 2;
    }
    out
}

/// Writes the moments, in the order given, to one video file. Returns whether
/// faces were blurred in any of it.
pub fn make(library: &Library, clips: &[Clip], out: &Path, options: &Options) -> Result<bool> {
    ensure!(!clips.is_empty(), "there is nothing to put in the video");
    let total: f64 = clips
        .iter()
        .map(|c| (c.to_ms - c.from_ms).max(0) as f64 / 1000.0)
        .sum();
    ensure!(
        total <= LONGEST_S,
        "that is {:.0} minutes of video; choose fewer moments, 20 minutes at most",
        total / 60.0
    );
    let dir = std::env::temp_dir().join(format!(
        "vball-highlights-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    ));
    std::fs::create_dir_all(&dir)?;
    let done = parts(library, clips, &dir, options)
        .and_then(|(parts, blurred)| join(&dir, &parts, out).map(|()| blurred));
    // Blurred or not, nothing is left behind.
    let _ = std::fs::remove_dir_all(&dir);
    done
}

fn parts(
    library: &Library,
    clips: &[Clip],
    dir: &Path,
    options: &Options,
) -> Result<(Vec<String>, bool)> {
    let nvenc = vball_media::has_nvenc();
    let mut known: HashMap<i64, Known> = HashMap::new();
    // One size and rate for all, taken from the first video.
    let first = library.get(clips[0].video)?.video;
    let height = first.height.min(1080) & !1;
    let width = (first.width * height / first.height) & !1;
    let fps = (first.fps.round() as u32).clamp(15, 60);
    let crop = if options.vertical {
        (height * 9 / 16) & !1
    } else {
        width
    };
    let mut names = Vec::new();
    let mut picture = Vec::new();
    let mut watch: Option<PlayerModel> = None;
    for (n, clip) in clips.iter().enumerate() {
        let video = library.get(clip.video)?.video;
        let source = Path::new(&video.path);
        ensure!(source.is_file(), "{} is no longer there", video.path);
        if let std::collections::hash_map::Entry::Vacant(slot) = known.entry(clip.video) {
            let mut read = Known::read(library, clip.video)?;
            read.blur |= options.blur;
            slot.insert(read);
        }
        let known = &known[&clip.video];
        let from = clip.from_ms.max(0);
        let seconds = (clip.to_ms - from).max(100) as f64 / 1000.0;
        let count = (seconds * f64::from(fps)).round() as usize;
        // Where nobody has been looked for, nobody can be blurred.
        let whole = video.duration_s * 1000.0;
        ensure!(
            !known.blur || clip.to_ms.min(whole as i64) <= known.analysed_to + 500,
            "{} shows a team under 18 and isn't analysed that far yet, so faces can't be blurred",
            video.name
        );
        let lefts = if options.vertical {
            windows(known, from, fps, count, width, crop)
        } else {
            vec![0; count]
        };
        let subtitle = format!("{n}.ass");
        let captioned = options.overlays.then_some(subtitle.as_str());
        if captioned.is_some() {
            let title = video.name.trim_end_matches(".mp4");
            std::fs::write(
                dir.join(&subtitle),
                captions(
                    known,
                    from,
                    (seconds * 1000.0) as i64,
                    fps,
                    (crop, height),
                    width,
                    &lefts,
                    title,
                ),
            )?;
        }
        // A first pass finds people to blur, about ten times a second.
        let mut seen: Vec<(i64, Vec<[f32; 4]>)> = Vec::new();
        if known.blur {
            if watch.is_none() {
                watch = Some(watcher(&options.models).context(
                    "faces can't be blurred without the person model, so no video was made",
                )?);
            }
            let model = watch.as_mut().expect("just made");
            let mut read =
                Pictures::open(source, from as f64 / 1000.0, seconds, fps, width, height)?;
            let every = (fps / 10).max(1) as usize;
            let mut i = 0;
            while i < count && read.read(&mut picture)? {
                if i % every == 0 {
                    let at = from + i as i64 * 1000 / i64::from(fps);
                    seen.push((at, look(model, &picture, width, height)?));
                }
                i += 1;
            }
        }
        let file = format!("{n}.mp4");
        let mut read = Pictures::open(source, from as f64 / 1000.0, seconds, fps, width, height)?;
        let mut write = Writer::open(&Part {
            dir,
            file: &file,
            captions: captioned,
            width: crop,
            height,
            fps,
            source,
            from_s: from as f64 / 1000.0,
            seconds,
            nvenc,
        })?;
        let mut i = 0;
        let mut cut = Vec::new();
        while i < count && read.read(&mut picture)? {
            let at = from + i as i64 * 1000 / i64::from(fps);
            if known.blur {
                // Every head seen within a quarter second either side, so that
                // one missed in this picture is still covered.
                let analysed = known
                    .between(at - 250, at + 250)
                    .iter()
                    .flatten()
                    .map(|(b, _)| *b);
                let now = seen
                    .iter()
                    .filter(|(t, _)| (t - at).abs() <= 250)
                    .flat_map(|(_, boxes)| boxes.iter().copied());
                let heads: Vec<[f32; 4]> = analysed.chain(now).map(head).collect();
                for area in merged(heads) {
                    pixelate(&mut picture, width, height, area);
                }
            }
            if options.vertical {
                let left = lefts[i] as usize * 3;
                cut.clear();
                for row in picture.chunks(width as usize * 3) {
                    cut.extend_from_slice(&row[left..left + crop as usize * 3]);
                }
                write.write(&cut)?;
            } else {
                write.write(&picture)?;
            }
            i += 1;
        }
        ensure!(i > 0, "no pictures at {} s in {}", from / 1000, video.name);
        write
            .finish()
            .with_context(|| format!("cutting {}", video.name))?;
        names.push(file);
    }
    Ok((names, known.values().any(|k| k.blur)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_is_made_unreadable_and_the_rest_is_left() {
        let (w, h) = (64u32, 32u32);
        let mut picture: Vec<u8> = (0..w * h * 3).map(|i| (i % 251) as u8).collect();
        let before = picture.clone();
        pixelate(&mut picture, w, h, [0.25, 0.25, 0.75, 0.75]);
        // Outside is untouched; a block inside is one colour.
        assert_eq!(picture[..(8 * 64) * 3], before[..(8 * 64) * 3]);
        let at = |x: usize, y: usize| picture[(y * 64 + x) * 3..(y * 64 + x) * 3 + 3].to_vec();
        assert_eq!(at(16, 8), at(23, 15));
        assert_eq!(at(0, 8), before[(8 * 64) * 3..(8 * 64) * 3 + 3]);
        let mut got = merged(vec![
            [0.1, 0.1, 0.2, 0.2],
            [0.11, 0.1, 0.21, 0.2],
            [0.5, 0.5, 0.6, 0.6],
        ]);
        got.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(got, [[0.1, 0.1, 0.21, 0.2], [0.5, 0.5, 0.6, 0.6]]);
        assert_eq!(ass_time(3_723_450), "1:02:03.45");
        assert_eq!(plain("{\\b1}Ana\n"), "b1Ana");
    }
}
