//! Making a video of chosen moments, with who is who, the ball and the score
//! drawn on if asked, cut to the shape asked for, and faces blurred where a team
//! is under 18.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::ball::PLAYER_MODEL;
use vball_events::game::Game;
use vball_media::cut::{Part, Pictures, Quality, Writer, join, write_straight};
use vball_store::{Library, Shot};
use vball_vision::manifest::Manifest;
use vball_vision::players::PlayerModel;
use vball_vision::runtime::{Device, Runtime};

use crate::group;
use crate::identify::active_summary;
use crate::season::{ignored, team_names};
use crate::versions;

#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// As it was filmed.
    #[default]
    Whole,
    /// 1:1, following the ball.
    Square,
    /// 9:16, following the ball.
    Tall,
}

/// How a video of chosen moments is made.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct ExportOptions {
    pub shape: Shape,
    /// How high the picture is, or as filmed. Never more than was filmed.
    pub height: Option<u32>,
    /// Pictures a second, or as filmed. Never more than were filmed.
    pub fps: Option<u32>,
    pub quality: Quality,
    pub sound: bool,
    pub names: bool,
    pub score: bool,
    pub ball: bool,
    /// Say what each moment is as it starts.
    pub titles: bool,
    /// Blur faces whoever is playing. A team under 18 always has them blurred.
    pub blur: bool,
    /// A file for each moment, in a folder, rather than one for all.
    pub separate: bool,
}

impl Default for ExportOptions {
    fn default() -> ExportOptions {
        ExportOptions {
            shape: Shape::Whole,
            height: Some(1080),
            fps: None,
            quality: Quality::Standard,
            sound: true,
            names: true,
            score: true,
            ball: true,
            titles: true,
            blur: false,
            separate: false,
        }
    }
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
const LONGEST_S: f64 = 4.0 * 3600.0;
/// The widest picture that every encoder of H.264 takes.
const WIDEST: u32 = 4096;

/// The people in one picture: box and person number.
type Boxes = Vec<([f32; 4], u16)>;

/// What is known about one video, for drawing on it: what the versions in use say,
/// as on screen.
struct Known {
    /// Everybody the analysis saw, whose faces may have to be blurred, and when.
    times: Vec<i64>,
    people: Vec<Boxes>,
    /// Who is who in the version in use, and when.
    named_at: Vec<i64>,
    named: Vec<Boxes>,
    ball: Vec<(i64, f32, f32)>,
    names: HashMap<u16, (String, u8)>,
    /// Its rallies, and the set and score as it starts, which may go on from
    /// another video. Teams are numbered as the match's are, so that they keep
    /// their places on the scoreboard from one video to the next.
    game: Option<Game>,
    starts: (u32, [u32; 2]),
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
        let pictures = times.clone();
        let analysed_to = times.last().copied().unwrap_or(0);
        // People are looked for in every few pictures only; keep those.
        let looked = |all: Vec<Boxes>| -> (Vec<i64>, Vec<Boxes>) {
            pictures.iter().copied().zip(all).filter(|(_, boxes)| !boxes.is_empty()).unzip()
        };
        // With no version in use, everything is the analysis's own.
        let version = versions::active(library, id)?;
        let theirs = |step| Ok::<_, anyhow::Error>(version.is_some() && !versions::is_own(library, id, step)?);
        let (their_ball, their_people) = (theirs("ball")?, theirs("people")?);
        let seen = match &version {
            Some(x) if their_ball || their_people => versions::seen_at(x, &pictures),
            _ => versions::Seen::default(),
        };
        let mut ball: Vec<(i64, f32, f32)> = if their_ball {
            seen.balls.iter().map(|&(i, x, y, _)| (pictures[i], x, y)).collect()
        } else {
            let chosen = library.ball(id)?.unwrap_or_default();
            chosen.into_iter().map(|(t, x, y, _, _)| (i64::from(t), x, y)).collect()
        };
        let (times, people) = looked(people);
        let (named_at, mut named) = if their_people {
            let mut all = vec![Boxes::new(); pictures.len()];
            for (i, bbox, person) in seen.boxes {
                all[i].push((bbox, person));
            }
            looked(all)
        } else {
            (times.clone(), people.clone())
        };
        // The user's keyframes go over everything.
        let keyed = versions::keyframes(library, id)?;
        for (&t, boxes) in named_at.iter().zip(&mut named) {
            for p in &keyed.people {
                if let Some(bbox) = keyed.box_of(p.person, t) {
                    boxes.retain(|b| b.1 != p.person);
                    boxes.push((bbox, p.person));
                }
            }
        }
        keyed.over_ball(&mut ball, &pictures, |b| b.0, |t, x, y| (t, x, y));
        let info = library.match_info(id)?;
        let ignored = ignored(library, id)?;
        let under18 = library
            .teams()?
            .iter()
            .any(|t| t.under18 && (info.team1 == Some(t.id) || info.team2 == Some(t.id)));
        let counted = group::one(library, id)?;
        let turned = counted.as_ref().is_some_and(|c| c.part.turned);
        let starts = counted.as_ref().map_or((1, [0, 0]), |c| c.starts);
        let mut game = counted.and_then(|c| c.game);
        if let Some(game) = game.as_mut().filter(|_| turned) {
            group::turn(game);
        }
        Ok(Known {
            times,
            people,
            named_at,
            named,
            ball,
            names: active_summary(library, id)?
                .map(|s| {
                    s.people
                        .into_iter()
                        // Nobody on a side that isn't of interest is pointed out.
                        .filter(|p| !(1..=2).contains(&p.team) || !ignored[usize::from(p.team) - 1])
                        .filter_map(|p| Some((p.id, (p.name?, if turned { group::other(p.team) } else { p.team }))))
                        .collect()
                })
                .unwrap_or_default(),
            game,
            starts,
            teams: group::pair(team_names(library, id)?, turned),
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

    /// Who is where at `at`, as far as was last seen.
    fn nearest(&self, at: i64) -> Option<&Boxes> {
        let i = self.named_at.partition_point(|&t| t < at);
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter(|&i| i < self.named_at.len() && (self.named_at[i] - at).abs() <= 200)
            .min_by_key(|&i| (self.named_at[i] - at).abs())
            .map(|i| &self.named[i])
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

    /// Whether the ball is in play at `at`, which is when it is drawn. As long
    /// as nothing is known of the match that can't be told, and it always is.
    fn in_play(&self, at: i64) -> bool {
        self.game
            .as_ref()
            .filter(|g| !g.rallies.is_empty() || g.periods.as_ref().is_some_and(|p| !p.is_empty()))
            .is_none_or(|g| g.rallies.iter().any(|r| !r.void && (r.from_ms..=r.to_ms).contains(&at)))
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
        let score = match over.map(|i| rallies[i]) {
            Some(r) if r.set == set => r.score,
            None if self.starts.0 == set => self.starts.1,
            _ => [0, 0],
        };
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

/// Where a video's picture goes in the one being made.
struct Place {
    /// Its size, and that of the video being made.
    size: (u32, u32),
    frame: (u32, u32),
}

impl Place {
    /// A picture `source` in size, filling the height of the frame if it is to be cut
    /// at the sides, and otherwise as large as fits.
    fn new(source: (u32, u32), frame: (u32, u32), cut: bool) -> Place {
        let (w, h) = (f64::from(source.0), f64::from(source.1));
        let (fw, fh) = (f64::from(frame.0), f64::from(frame.1));
        let (across, down) = (fw / w, fh / h);
        let by = if cut && w * down >= fw { down } else { across.min(down) };
        let even = |x: f64, most: f64| {
            // Off by a rounding, it is taken to fit exactly.
            if (x - most).abs() <= 2.0 { most as u32 } else { (x / 2.0).round() as u32 * 2 }
        };
        Place { size: (even(w * by, fw), even(h * by, fh)), frame }
    }

    fn cut(&self) -> bool {
        self.size.0 > self.frame.0
    }
}

/// The size of the video being made from the first of its sources.
fn frame(source: (u32, u32), options: &ExportOptions) -> (u32, u32) {
    let (w, h) = (f64::from(source.0), f64::from(source.1));
    let height = options.height.map_or(h, |most| h.min(f64::from(most).max(144.0)));
    let height = height.min(f64::from(WIDEST) * h / w);
    let width = match options.shape {
        Shape::Whole => height * w / h,
        Shape::Square => height,
        Shape::Tall => height * 9.0 / 16.0,
    };
    (width as u32 & !1, height as u32 & !1)
}

/// Captions for one moment. `lefts` is where the frame's left edge is on the
/// picture, for each picture; none if the picture is in the middle of the frame.
#[allow(clippy::too_many_arguments)]
fn captions(
    known: &Known,
    from: i64,
    length_ms: i64,
    fps: u32,
    place: &Place,
    lefts: &[u32],
    title: &str,
    options: &ExportOptions,
) -> String {
    let (w, h) = place.frame;
    // A point of the picture, given as fractions of it, in the frame.
    let beside = |all: u32, part: u32| (all as f32 - part as f32) / 2.0;
    let (left, top) = (beside(w, place.size.0), beside(h, place.size.1));
    let x_of = |x: f32, i: usize| {
        let left = lefts.get(i).or(lefts.last()).map_or(left, |&l| -(l as f32));
        x * place.size.0 as f32 + left
    };
    let y_of = |y: f32| y * place.size.1 as f32 + top;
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
    if options.titles && !title.is_empty() {
        line(0, length_ms.min(2500), "Title", &plain(title));
    }
    let mut board = String::new();
    let mut since = 0;
    let mut at = 0;
    while at < length_ms {
        let picture = (at * i64::from(fps) / 1000) as usize;
        let now = known.score(from + at).filter(|_| options.score).map_or_else(String::new, |(set, s)| {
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
        if let Some(boxes) = known.nearest(from + at).filter(|_| options.names) {
            for (b, person) in boxes {
                let Some((name, _)) = known.names.get(person) else {
                    continue;
                };
                let x = x_of((b[0] + b[2]) / 2.0, picture);
                let y = y_of(b[1]) - 4.0;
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
    while options.ball && (i as i64) * frame < length_ms {
        let t = i as i64 * 1000 / i64::from(fps);
        let r = h as f32 / 150.0;
        // No tail is left behind once the rally is over.
        let tail = if known.in_play(from + t) { 5i64 } else { 0 };
        for back in 0..tail {
            let Some((x, y)) = known.ball_at(from + t - back * 50).filter(|_| known.in_play(from + t - back * 50)) else {
                continue;
            };
            let (x, y) = (x_of(x, i), y_of(y));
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

/// A name with nothing in it that a file's can't have.
pub fn file_name(text: &str) -> String {
    let name: String = text
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        .take(80)
        .collect();
    // Windows takes no dot or space at the end.
    name.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string()
}

/// Writes the moments, in the order given, to the video file `out`, or one file
/// each into a new folder `out`. `on` is told how far it has got, from 0 to 1, and
/// says whether to carry on. Returns whether faces were blurred in any of it.
pub fn make(
    library: &Library,
    shots: &[Shot],
    out: &Path,
    options: &ExportOptions,
    models: &Path,
    on: &mut dyn FnMut(f64) -> bool,
) -> Result<bool> {
    ensure!(!shots.is_empty(), "there is nothing to put in the video");
    let total: f64 = shots.iter().map(|c| (c.to_ms - c.from_ms).max(0) as f64 / 1000.0).sum();
    ensure!(
        total <= LONGEST_S,
        "that is {:.1} hours of video; choose fewer moments, {:.0} hours at most",
        total / 3600.0,
        LONGEST_S / 3600.0
    );
    // The user's own footage is never written over.
    if let Ok(there) = out.canonicalize() {
        for e in library.list()? {
            ensure!(
                Path::new(&e.video.path).canonicalize().ok().as_ref() != Some(&there),
                "that is one of your match videos; choose another name"
            );
        }
        ensure!(!options.separate, "{} already exists", out.display());
    }
    let dir = std::env::temp_dir().join(format!(
        "vball-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis()
    ));
    std::fs::create_dir_all(&dir)?;
    let done = parts(library, shots, &dir, options, models, on).and_then(|(parts, blurred)| {
        if options.separate {
            std::fs::create_dir_all(out)?;
            let digits = parts.len().to_string().len().max(2);
            for (n, (part, shot)) in parts.iter().zip(shots).enumerate() {
                let name = file_name(&format!("{:0digits$} {}", n + 1, shot.title));
                join(&dir, std::slice::from_ref(part), &out.join(format!("{name}.mp4")))?;
            }
            return Ok(blurred);
        }
        // Under another name until it is whole, so that what was there is only
        // replaced by a video that plays.
        let part = out.with_extension("part.mp4");
        let written = join(&dir, &parts, &part).and_then(|()| {
            std::fs::rename(&part, out).with_context(|| format!("saving {}", out.display()))
        });
        if written.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        written.map(|()| blurred)
    });
    // Blurred or not, nothing is left behind.
    let _ = std::fs::remove_dir_all(&dir);
    done
}

/// One video that moments are taken from.
struct Source {
    path: PathBuf,
    /// What it is called, without its ending.
    name: String,
    known: Known,
    place: Place,
    length_ms: i64,
}

fn parts(
    library: &Library,
    shots: &[Shot],
    dir: &Path,
    options: &ExportOptions,
    models: &Path,
    on: &mut dyn FnMut(f64) -> bool,
) -> Result<(Vec<String>, bool)> {
    let nvenc = vball_media::has_nvenc();
    // One size and rate for all, taken from the first video.
    let mut whole: Option<((u32, u32), u32)> = None;
    let mut sources: HashMap<i64, Source> = HashMap::new();
    for shot in shots {
        if sources.contains_key(&shot.video) {
            continue;
        }
        let video = library.get(shot.video)?.video;
        let path = PathBuf::from(&video.path);
        ensure!(path.is_file(), "{} is no longer there", video.path);
        let info = vball_media::probe(&path)?;
        let size = (info.width, info.height);
        let (frame, _) = *whole.get_or_insert_with(|| {
            let filmed = info.fps.round() as u32;
            (frame(size, options), filmed.min(options.fps.unwrap_or(filmed)).clamp(15, 60))
        });
        let mut known = Known::read(library, shot.video)?;
        known.blur |= options.blur;
        let source = Source {
            name: Path::new(&video.name).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
            path,
            known,
            place: Place::new(size, frame, options.shape != Shape::Whole),
            length_ms: (video.duration_s * 1000.0) as i64,
        };
        sources.insert(shot.video, source);
    }
    let (frame, fps) = whole.context("there is nothing to put in the video")?;

    // Where each moment starts, and how many pictures it has.
    let mut spans = Vec::new();
    for shot in shots {
        let source = &sources[&shot.video];
        let from = shot.from_ms.max(0);
        let to = shot.to_ms.min(source.length_ms);
        ensure!(to > from, "{} has nothing at {} s", source.name, from / 1000);
        // Where nobody has been looked for, nobody can be blurred.
        ensure!(
            !source.known.blur || to <= source.known.analysed_to + 500,
            "{} isn't analysed that far yet, so faces can't be blurred",
            source.name
        );
        let seconds = (to - from).max(100) as f64 / 1000.0;
        spans.push((from, seconds, (seconds * f64::from(fps)).round() as usize));
    }
    // Looking for faces reads every picture once more.
    let passes = |shot: &Shot| if sources[&shot.video].known.blur { 2 } else { 1 };
    let total: usize = shots.iter().zip(&spans).map(|(s, span)| span.2 * passes(s)).sum();
    let mut before = 0;

    let mut names = Vec::new();
    let mut picture = Vec::new();
    let mut watch: Option<PlayerModel> = None;
    for (n, (shot, &(from, seconds, count))) in shots.iter().zip(&spans).enumerate() {
        let Source { path, name, known, place, .. } = &sources[&shot.video];
        let mut told = |done: usize| on((before + done.min(count * passes(shot))) as f64 / total.max(1) as f64);
        if !told(0) {
            bail!("stopped");
        }
        let (width, height) = place.size;
        let from_s = from as f64 / 1000.0;
        let lefts = if place.cut() {
            windows(known, from, fps, count, width, frame.0)
        } else {
            Vec::new()
        };
        let subtitle = format!("{n}.ass");
        let captioned = options.names || options.score || options.ball || options.titles;
        if captioned {
            let title = if shot.title.is_empty() { name } else { &shot.title };
            let text = captions(known, from, (seconds * 1000.0) as i64, fps, place, &lefts, title, options);
            std::fs::write(dir.join(&subtitle), text)?;
        }
        let file = format!("{n}.mp4");
        let part = Part {
            dir,
            file: &file,
            captions: captioned.then_some(subtitle.as_str()),
            width: width.min(frame.0),
            height,
            frame,
            fps,
            source: path,
            from_s,
            seconds,
            nvenc,
            sound: options.sound,
            quality: options.quality,
        };
        if !known.blur && !place.cut() {
            write_straight(&part, &mut |done| told(done as usize)).with_context(|| format!("cutting {name}"))?;
            before += count;
            names.push(file);
            continue;
        }
        // A first pass finds people to blur, about ten times a second.
        let mut seen: Vec<(i64, Vec<[f32; 4]>)> = Vec::new();
        let mut done = 0;
        if known.blur {
            if watch.is_none() {
                watch = Some(watcher(models).context(
                    "faces can't be blurred without the person model, so no video was made",
                )?);
            }
            let model = watch.as_mut().expect("just made");
            let mut read = Pictures::open(path, from_s, seconds, fps, width, height)?;
            let every = (fps / 10).max(1) as usize;
            let mut i = 0;
            while i < count && read.read(&mut picture)? {
                if i % every == 0 {
                    let at = from + i as i64 * 1000 / i64::from(fps);
                    seen.push((at, look(model, &picture, width, height)?));
                    if !told(i) {
                        bail!("stopped");
                    }
                }
                i += 1;
            }
            done = count;
        }
        let mut read = Pictures::open(path, from_s, seconds, fps, width, height)?;
        let mut write = Writer::open(&part)?;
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
                    .chain(known.nearest(at).into_iter().flatten())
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
            if place.cut() {
                let left = lefts[i] as usize * 3;
                cut.clear();
                for row in picture.chunks(width as usize * 3) {
                    cut.extend_from_slice(&row[left..left + frame.0 as usize * 3]);
                }
                write.write(&cut)?;
            } else {
                write.write(&picture)?;
            }
            i += 1;
            if i % 15 == 0 && !told(done + i) {
                bail!("stopped");
            }
        }
        ensure!(i > 0, "no pictures at {} s in {name}", from / 1000);
        write.finish().with_context(|| format!("cutting {name}"))?;
        before += count * passes(shot);
        names.push(file);
    }
    Ok((names, sources.values().any(|s| s.known.blur)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vball_events::game::Rally;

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

    #[test]
    fn pictures_are_placed_whole_or_cut_and_never_enlarged() {
        let asked = |shape, height| ExportOptions { shape, height, ..ExportOptions::default() };
        let (hd, uhd) = ((1920, 1080), (3840, 2160));
        assert_eq!(frame(uhd, &asked(Shape::Whole, None)), uhd);
        assert_eq!(frame(uhd, &asked(Shape::Whole, Some(1080))), hd);
        assert_eq!(frame(hd, &asked(Shape::Whole, Some(2160))), hd);
        assert_eq!(frame(hd, &asked(Shape::Square, Some(720))), (720, 720));
        assert_eq!(frame(hd, &asked(Shape::Tall, None)), (606, 1080));
        assert!(frame((7680, 4320), &asked(Shape::Whole, None)).0 <= WIDEST);
        // The same shape fills the frame; another is put in the middle of it.
        let size = |source, frame, cut| Place::new(source, frame, cut).size;
        assert_eq!(size((3840, 2160), hd, false), hd);
        assert_eq!(size((1440, 1080), hd, false), (1440, 1080));
        assert_eq!(size((1080, 1920), hd, false), (608, 1080));
        assert!(Place::new(hd, (606, 1080), true).cut());
        assert_eq!(size((1080, 1920), (606, 1080), true), (606, 1080));
    }

    #[test]
    fn someone_the_user_named_is_named_on_the_video() {
        use vball_core::tracks::{LOOK, PersonRow, Tracks};
        let dir = std::env::temp_dir().join(format!("vball-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut library = Library::open(&dir).unwrap();
        let video = vball_store::NewVideo { width: 1920, height: 1080, fps: 30.0, duration_s: 20.0, start_s: 0.0 };
        let id = library.add(&dir.join("match.mp4"), &video).unwrap();
        let (x1, y1, x2, y2) = (0.1, 0.2, 0.3, 0.9);
        let tracks = Tracks {
            times_ms: vec![0, 33],
            balls: Vec::new(),
            people: vec![PersonRow { frame: 0, x1, y1, x2, y2, score: 0.9, look: [0; LOOK] }],
        };
        library.save_segment(id, 0, &tracks, 5, 2.0).unwrap();
        library.save_identity(id, &[(0, vec![(3, 90)])], r#"{"people":[]}"#).unwrap();
        // Naming someone turns people to custom, which is still the analysis.
        for choice in [versions::ANALYSED, "manual:analysed"] {
            versions::choose_step(&library, id, "people", choice).unwrap();
            let known = Known::read(&library, id).unwrap();
            assert_eq!(known.nearest(0), Some(&vec![([x1, y1, x2, y2], 3)]), "{choice}");
        }
        drop(library);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_ball_is_drawn_only_during_a_rally() {
        let rally = |from_ms, to_ms, void| Rally {
            from_ms,
            to_ms,
            sure: 1.0,
            void,
            served: 1,
            won: 1,
            won_sure: 1.0,
            set: 1,
            score: [1, 0],
            rotation: [0, 0],
            server: 0,
            near_team: 0,
            near_serve: 0.5,
            checked: false,
            touches: Vec::new(),
            why: Default::default(),
            why_sure: false,
            why_said: false,
        };
        let mut known = Known {
            times: Vec::new(),
            people: Vec::new(),
            named_at: Vec::new(),
            named: Vec::new(),
            // It moves right by a thousandth of the picture each millisecond.
            ball: (0..1000).map(|i| (i * 10, i as f32 / 100.0, 0.5)).collect(),
            names: HashMap::new(),
            game: Some(Game { rallies: vec![rally(2000, 4000, false), rally(6000, 8000, true)], ..Game::default() }),
            starts: (1, [0, 0]),
            teams: ["A".into(), "B".into()],
            blur: false,
            analysed_to: 10_000,
        };
        let options = ExportOptions { names: false, score: false, titles: false, ..ExportOptions::default() };
        let place = Place::new((1920, 1080), (1920, 1080), false);
        // How many dots there are in a second: five on every other picture.
        let dots = |known: &Known, from| {
            let text = captions(known, from, 1000, 30, &place, &[], "", &options);
            text.lines().filter(|l| l.starts_with("Dialogue") && l.contains(",Ball,")).count()
        };
        assert_eq!(dots(&known, 0), 0, "before the first rally");
        assert_eq!(dots(&known, 4100), 0, "after it, with no tail left behind");
        assert_eq!(dots(&known, 6500), 0, "in one that doesn't count");
        assert_eq!(dots(&known, 2500), 16 * 5, "during one");
        // The first three pictures have 1, 2 and 3: where the ball was before is left out.
        assert_eq!(dots(&known, 2000), 1 + 2 + 3 + 13 * 5, "the tail starts with the rally");
        // Nothing is known of the match, so there is no telling.
        known.game = None;
        assert_eq!(dots(&known, 500), 16 * 5);
    }

    #[test]
    fn files_get_names_that_windows_takes() {
        assert_eq!(file_name("01 Rally 5: Hawks/Owls won. "), "01 Rally 5 Hawks Owls won");
        assert_eq!(file_name("..."), "");
    }
}
