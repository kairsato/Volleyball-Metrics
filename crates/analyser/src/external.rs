//! A video's findings in one plain JSON file, so that another tool's findings can
//! be brought in and ours taken out, and the two compared. `structure()` shows
//! the format.
//!
//! Times are milliseconds from the start of the video. Places in the picture
//! and boxes are fractions of its width and height, from the top left. Places on
//! the court are metres: `x` across from 0 to 9 and `y` along from 0 at the end
//! nearest the camera to 18, `z` up. Anything but the few fields a record is
//! about may be left out.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use vball_core::court;
use vball_core::rules::Rules;
use vball_events::game::{Game, assemble};
use vball_events::touch::Action;
use vball_events::why::Why;
use vball_geometry::entry::{CourtEntry, fit};
use vball_store::Library;

use crate::events::{Material, material, material_named, put_together, saved_tracked};
use crate::identify::{Summary, camera, summary, unfinished, unnamed};

pub const FORMAT: &str = "vball-external-2";
/// Files in the first version are still read; what they have extra is ignored.
const ACCEPTED: [&str; 2] = ["vball-external-1", FORMAT];

/// The joints of a pose, in order, unless a file names its own.
pub const COCO17: [&str; 17] = [
    "nose", "left_eye", "right_eye", "left_ear", "right_ear", "left_shoulder", "right_shoulder",
    "left_elbow", "right_elbow", "left_wrist", "right_wrist", "left_hip", "right_hip", "left_knee",
    "right_knee", "left_ankle", "right_ankle",
];

/// Moments closer than this are the same one.
const SAME_TOUCH_MS: i64 = 250;
/// A ball seen this close in the picture, as a fraction of its width, is the same ball.
const SAME_BALL: f32 = 0.02;
/// Pictures this close in time are the same picture.
const SAME_PICTURE_MS: i64 = 40;

/// The format, shown with the type or the choices where the data would be.
pub fn structure() -> &'static str {
    include_str!("external_structure.json")
}

fn ms<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let v = f64::deserialize(d)?;
    if !v.is_finite() {
        return Err(serde::de::Error::custom("a time is not a number"));
    }
    Ok(v.round() as i64)
}

/// How a record was made.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Manual,
    Model,
    Estimated,
    Imported,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct External {
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub court: Option<Court>,
    /// The names of the joints in `keypoints` and `keypoints_m`, in order.
    /// Left out, they are the 17 of `COCO17`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skeleton: Vec<String>,
    /// Who is who.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<PersonRow>,
    #[serde(default)]
    pub players: Vec<PlayerRow>,
    #[serde(default)]
    pub ball: Vec<BallSeen>,
    #[serde(default)]
    pub rallies: Vec<RallyRow>,
    #[serde(default)]
    pub actions: Vec<ActionRow>,
    /// The `from_ms` of rallies the user has struck out by hand. Only held while
    /// in memory: a file leaves them out.
    #[serde(skip)]
    pub voided: Vec<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PersonRow {
    pub id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// 1 or 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<u8>,
    /// 0 to 1. Left out when it isn't known, never 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Court {
    /// Landmark name to place in the picture.
    #[serde(default)]
    pub points: BTreeMap<String, [f64; 2]>,
    /// The height of the net, in metres: it isn't the same for every match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net_height_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraRow>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CameraRow {
    /// Axis-angle, world to camera.
    pub rotation: [f64; 3],
    pub translation: [f64; 3],
    pub focal_px: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlayerRow {
    #[serde(deserialize_with = "ms")]
    pub t_ms: i64,
    /// A person's id, as in `people`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    #[serde(rename = "box", default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<[f32; 4]>,
    /// Where their feet are on the court, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_m: Option<[f32; 2]>,
    /// Pose in the picture: for each joint `[x, y, confidence]`, with `x` and
    /// `y` fractions of the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keypoints: Option<Vec<[f32; 3]>>,
    /// Pose on the court: for each joint `[x, y, z]` in metres, with a
    /// confidence after them if there is one, or `null` for a joint that
    /// wasn't placed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keypoints_m: Option<Vec<Option<Vec<f32>>>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BallSeen {
    #[serde(deserialize_with = "ms")]
    pub t_ms: i64,
    pub x: f32,
    pub y: f32,
    /// Where the ball was on the court, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_m: Option<[f32; 3]>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RallyRow {
    #[serde(deserialize_with = "ms")]
    pub from_ms: i64,
    #[serde(deserialize_with = "ms")]
    pub to_ms: i64,
    /// The team that served and the team that won, 1 or 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub served: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub won: Option<u8>,
    /// 0 to 1: how sure the result is: that it was a rally, and who won it. Under 0.8 counts as worth checking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// Why the point was won, only if someone has said. Left out, it is read
    /// from the actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// How sure it is that this was a rally at all, where that is known apart from
    /// `confidence`. Only held while in memory: a file leaves it out.
    #[serde(skip)]
    pub sure: Option<f32>,
}

/// What was done to the ball. `reception` and `pass` are read as a receive, and
/// `spike` and `free_ball` as an attack.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Move {
    Serve,
    #[serde(alias = "reception", alias = "pass")]
    Receive,
    Set,
    #[serde(alias = "spike", alias = "free_ball")]
    Attack,
    Block,
    Dig,
}

impl From<Action> for Move {
    fn from(a: Action) -> Move {
        match a {
            Action::Serve => Move::Serve,
            Action::Reception => Move::Receive,
            Action::Set => Move::Set,
            // A free ball is sent over, so it is shared as an attack.
            Action::Attack | Action::FreeBall => Move::Attack,
            Action::Block => Move::Block,
            Action::Dig => Move::Dig,
        }
    }
}

impl From<Move> for Action {
    fn from(m: Move) -> Action {
        match m {
            Move::Serve => Action::Serve,
            Move::Receive => Action::Reception,
            Move::Set => Action::Set,
            Move::Attack => Action::Attack,
            Move::Block => Action::Block,
            Move::Dig => Action::Dig,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ActionRow {
    #[serde(deserialize_with = "ms")]
    pub t_ms: i64,
    pub action: Move,
    /// A person's id, as in `people`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// That this attack was a free ball, which the format has no word for. Only
    /// held while in memory: a file leaves it out.
    #[serde(skip)]
    pub free: bool,
}

impl ActionRow {
    pub fn set(&mut self, action: Action) {
        self.action = action.into();
        self.free = action == Action::FreeBall;
    }

    /// What was done, as the rest of the app has it.
    pub fn done(&self) -> Action {
        if self.free { Action::FreeBall } else { self.action.into() }
    }
}

pub(crate) fn mirrored(id: &str) -> String {
    if let Some(a) = id.strip_suffix("_left") {
        format!("{a}_right")
    } else if let Some(a) = id.strip_suffix("_right") {
        format!("{a}_left")
    } else {
        id.to_string()
    }
}

impl External {
    /// The match as a file is to hold it: what the user has struck out is left out.
    pub fn without_struck_out(&self) -> External {
        let mut x = self.clone();
        let gone: Vec<(i64, i64)> = x.rallies.iter().filter(|r| x.voided.contains(&r.from_ms)).map(|r| (r.from_ms, r.to_ms)).collect();
        x.rallies.retain(|r| !x.voided.contains(&r.from_ms));
        x.actions.retain(|a| !gone.iter().any(|&(from, to)| (from..to).contains(&a.t_ms)));
        x
    }
}

/// What we found in a video, in the shared format. Needs a confirmed court and
/// an analysed video.
pub fn export(library: &Library, id: i64) -> Result<External> {
    let found = material(library, id)?
        .context("Nothing to export yet: the video needs a confirmed court and an analysis")?;
    // Always the analysis, whichever version is in use.
    let game = match saved_tracked(library, id)? {
        Some(game) => game,
        None => put_together(library, id, &found)?,
    };
    written(library, id, &found, &game, summary(library, id)?)
}

/// The analysis as it is without anything the user has said: nobody named, and
/// no rally or touch corrected. `None` if it can't be worked out again.
pub(crate) fn untouched(library: &Library, id: i64) -> Result<Option<External>> {
    let Some((people, who)) = unnamed(library, id)? else {
        return Ok(None);
    };
    let Some(found) = material_named(library, id, &people.people, &who)? else {
        return Ok(None);
    };
    let game = assemble(&found.facts(&found.spans), &[], &Rules::default());
    written(library, id, &found, &game, Some(people)).map(Some)
}

/// A match and who is in it, in the shared format.
fn written(library: &Library, id: i64, found: &Material, game: &Game, who: Option<Summary>) -> Result<External> {
    let video = library.get(id)?.video;
    let entry: CourtEntry =
        serde_json::from_str(&library.court(id)?.context("this video has no court")?)
            .context("the saved court is unreadable")?;
    let (_, swapped) = fit(&entry, f64::from(video.width), f64::from(video.height))?;
    // The points are named for the camera's world, so a court solved with left
    // and right swapped is written the way the camera sees it.
    let points = entry
        .points
        .iter()
        .map(|(name, at)| (if swapped { mirrored(name) } else { name.clone() }, *at))
        .collect();
    let camera = found.camera;

    // Only people identified as playing, on a team, are kept: not referees, the
    // bench, passers-by, or someone who couldn't be told from the background.
    let players = found
        .players
        .iter()
        .filter(|p| found.teams.contains_key(&p.person))
        .map(|p| PlayerRow {
            t_ms: p.t_ms,
            id: Some(u32::from(p.person)),
            bbox: Some(p.bbox),
            at_m: Some(p.at),
            // No pose is worked out yet.
            keypoints: None,
            keypoints_m: None,
        })
        .collect();
    let ball = found
        .ball
        .iter()
        .filter(|p| !p.estimated)
        .map(|p| BallSeen {
            t_ms: p.t_ms,
            x: p.x,
            y: p.y,
            pos_m: None,
        })
        .collect();

    let (rallies, actions) = told(game);
    let people = people_rows(who, &actions);
    Ok(External {
        format: FORMAT.into(),
        video: Some(video.name),
        tool: Some(format!("vball {}", env!("CARGO_PKG_VERSION"))),
        picture: Some(Picture {
            width: video.width,
            height: video.height,
            fps: Some(video.fps),
        }),
        court: Some(Court {
            points,
            net_height_m: Some(entry.net_height),
            camera: Some(CameraRow {
                rotation: camera.rotation,
                translation: camera.translation,
                focal_px: camera.focal_px,
            }),
        }),
        skeleton: Vec::new(),
        people,
        players,
        ball,
        rallies,
        actions,
        voided: Vec::new(),
    })
}

/// A match's rallies and actions as the format has them.
fn told(game: &Game) -> (Vec<RallyRow>, Vec<ActionRow>) {
    let mut rallies = Vec::new();
    let mut actions = Vec::new();
    for r in game.rallies.iter().filter(|r| !r.void) {
        rallies.push(RallyRow {
            from_ms: r.from_ms,
            to_ms: r.to_ms,
            served: Some(r.served),
            won: Some(r.won),
            confidence: Some(r.won_sure),
            source: Some(if r.checked { Source::Manual } else { Source::Model }),
            why: r.why_said.then_some(r.why),
            sure: Some(r.sure),
        });
        for t in &r.touches {
            actions.push(ActionRow {
                t_ms: t.t_ms,
                action: t.action.into(),
                player: (t.person != 0).then_some(u32::from(t.person)),
                confidence: Some(t.sure),
                // A touch the user corrected is certain; one that was found is not.
                source: Some(if t.sure >= 1.0 { Source::Manual } else { Source::Model }),
                free: t.action == Action::FreeBall,
            });
        }
    }
    (rallies, actions)
}

fn people_rows(who: Option<Summary>, actions: &[ActionRow]) -> Vec<PersonRow> {
    // Whoever is credited with a touch is listed, playing or not, so that
    // nothing in the file points at someone who isn't in it.
    who
        .map(|s| {
            s.people
                .into_iter()
                .filter(|p| {
                    (p.player && p.team != 0)
                        || actions.iter().any(|a: &ActionRow| a.player == Some(u32::from(p.id)))
                })
                .map(|p| PersonRow {
                    id: u32::from(p.id),
                    name: p.name,
                    team: (p.team != 0).then_some(p.team),
                    confidence: None,
                    source: None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What we have on a video, to put together with other versions. With no
/// confirmed court there is still the match as last worked out, with the user's
/// corrections in it, and who was where in the picture; only nothing can be
/// placed on the court. `None` if there is neither.
pub fn ours(library: &Library, id: i64) -> Result<Option<External>> {
    if camera(library, id)?.is_some() && !library.segments(id)?.is_empty() && !unfinished(library, id)? {
        return export(library, id).map(Some);
    }
    let Some(game) = saved_tracked(library, id)? else {
        return Ok(None);
    };
    let (rallies, actions) = told(&game);
    let people = people_rows(summary(library, id)?, &actions);
    let playing: BTreeSet<u32> = summary(library, id)?
        .map(|s| s.people.iter().filter(|p| p.player && p.team != 0).map(|p| u32::from(p.id)).collect())
        .unwrap_or_default();
    let mut players = Vec::new();
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        let who = library.identity_segment(id, segment.n)?;
        for (i, p) in tracks.people.iter().enumerate() {
            let person = u32::from(who.get(i).map_or(0, |w| w.0));
            if playing.contains(&person) {
                players.push(PlayerRow {
                    t_ms: tracks.times_ms[p.frame as usize],
                    id: Some(person),
                    bbox: Some([p.x1, p.y1, p.x2, p.y2]),
                    at_m: None,
                    keypoints: None,
                    keypoints_m: None,
                });
            }
        }
    }
    let ball = library
        .ball(id)?
        .unwrap_or_default()
        .into_iter()
        .filter(|&(.., estimated)| !estimated)
        .map(|(t, x, y, ..)| BallSeen { t_ms: i64::from(t), x, y, pos_m: None })
        .collect();
    Ok(Some(External { format: FORMAT.into(), people, players, ball, rallies, actions, ..Default::default() }))
}

/// Reads a file in the shared format, and says what is wrong with it if
/// anything is. Records come back in time order. The warnings are things that
/// are probably mistakes but could be meant.
pub fn parse(text: &str) -> Result<(External, Vec<String>)> {
    let mut x: External = serde_json::from_str(text).context("this isn't a file in the shared format")?;
    if !ACCEPTED.contains(&x.format.as_str()) {
        bail!("the file's \"format\" is {:?}; it should be {FORMAT:?}", x.format);
    }
    let mut errors: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // Fractions far outside the picture are pixels given by mistake; a little
    // outside is a ball or person partly out of the picture.
    let mut outside: BTreeMap<&str, usize> = BTreeMap::new();
    let mut frac = |what: &'static str, i: usize, name: &str, v: f64, errors: &mut Vec<String>| {
        if !v.is_finite() || !(-1.0..=2.0).contains(&v) {
            errors.push(format!(
                "{what}[{i}].{name} is {v}: places should be fractions of the picture from 0 to 1, not pixels"
            ));
        } else if !(-0.05..=1.05).contains(&v) {
            *outside.entry(what).or_default() += 1;
        }
    };

    if let Some(p) = &x.picture
        && (p.width == 0 || p.height == 0)
    {
        errors.push("picture: width and height must be more than 0".into());
    }
    if let Some(c) = &x.court {
        for (name, at) in &c.points {
            if court::landmark(name).is_none() {
                errors.push(format!("court.points: {name:?} is not a court landmark"));
            }
            frac("court.points", 0, name, at[0], &mut errors);
            frac("court.points", 0, name, at[1], &mut errors);
        }
        if let Some(h) = c.net_height_m
            && !(1.5..=3.0).contains(&h)
        {
            errors.push(format!("court.net_height_m is {h}: it should be in metres"));
        }
    }
    let bad = |c: Option<f32>| c.is_some_and(|c| !(0.0..=1.0).contains(&c));
    for (i, p) in x.people.iter().enumerate() {
        if p.team.is_some_and(|t| !(1..=2).contains(&t)) {
            errors.push(format!("people[{i}].team must be 1 or 2"));
        }
        if bad(p.confidence) {
            errors.push(format!("people[{i}].confidence must be from 0 to 1, or left out"));
        }
    }
    let joints = if x.skeleton.is_empty() { COCO17.len() } else { x.skeleton.len() };
    for (i, p) in x.players.iter().enumerate() {
        if p.t_ms < 0 {
            errors.push(format!("players[{i}].t_ms is below 0"));
        }
        if let Some(b) = p.bbox {
            for v in b {
                frac("players", i, "box", f64::from(v), &mut errors);
            }
            if b[0] >= b[2] || b[1] >= b[3] {
                warnings.push(format!("players[{i}].box should be [x1, y1, x2, y2] with x1 < x2 and y1 < y2"));
            }
        }
        if let Some(k) = &p.keypoints {
            if k.len() != joints {
                errors.push(format!(
                    "players[{i}].keypoints has {} joints but the skeleton has {joints}",
                    k.len()
                ));
            }
            for j in k {
                frac("players", i, "keypoints", f64::from(j[0]), &mut errors);
                frac("players", i, "keypoints", f64::from(j[1]), &mut errors);
            }
            if k.iter().any(|j| !(0.0..=1.0).contains(&j[2])) {
                warnings.push(format!("players[{i}].keypoints: confidence should be from 0 to 1"));
            }
        }
        if let Some(k) = &p.keypoints_m {
            if k.len() != joints {
                errors.push(format!(
                    "players[{i}].keypoints_m has {} joints but the skeleton has {joints}",
                    k.len()
                ));
            }
            if k.iter().flatten().any(|j| !(3..=4).contains(&j.len()) || j.iter().any(|v| !v.is_finite())) {
                errors.push(format!("players[{i}].keypoints_m: each joint is [x, y, z] or [x, y, z, confidence], or null"));
            }
        }
    }
    for (i, b) in x.ball.iter().enumerate() {
        if b.t_ms < 0 {
            errors.push(format!("ball[{i}].t_ms is below 0"));
        }
        if let Some(m) = b.pos_m
            && (m.iter().any(|v| !v.is_finite()) || !(-1.0..=20.0).contains(&m[2]))
        {
            errors.push(format!("ball[{i}].pos_m should be [x, y, z] in metres with z up from the floor"));
        }
        frac("ball", i, "x", f64::from(b.x), &mut errors);
        frac("ball", i, "y", f64::from(b.y), &mut errors);
    }
    for (i, r) in x.rallies.iter().enumerate() {
        if r.from_ms < 0 || r.to_ms < r.from_ms {
            errors.push(format!("rallies[{i}]: from_ms and to_ms must be in order and not below 0"));
        }
        if r.served.is_some_and(|t| t > 2) || r.won.is_some_and(|t| t > 2) {
            errors.push(format!("rallies[{i}]: served and won must be 1 or 2, or left out"));
        }
        if bad(r.confidence) {
            errors.push(format!("rallies[{i}].confidence must be from 0 to 1, or left out"));
        }
    }
    for (i, a) in x.actions.iter().enumerate() {
        if a.t_ms < 0 {
            errors.push(format!("actions[{i}].t_ms is below 0"));
        }
        if bad(a.confidence) {
            errors.push(format!("actions[{i}].confidence must be from 0 to 1, or left out"));
        }
    }
    for (what, n) in outside {
        warnings.push(format!("{n} places in {what} are outside the picture"));
    }
    if !errors.is_empty() {
        let more = errors.len().saturating_sub(8);
        errors.truncate(8);
        let tail = if more > 0 { format!("\n(and {more} more)") } else { String::new() };
        bail!("the file has {} problem(s):\n{}{tail}", errors.len() + more, errors.join("\n"));
    }
    x.players.sort_by_key(|p| p.t_ms);
    x.ball.sort_by_key(|b| b.t_ms);
    x.rallies.sort_by_key(|r| r.from_ms);
    x.actions.sort_by_key(|a| a.t_ms);
    Ok((x, warnings))
}

/// What a file brought in, and how it compares with what we found.
pub struct Imported {
    pub text: String,
    pub comparison: Option<Comparison>,
}

fn counts(x: &External) -> String {
    let posed = x.players.iter().filter(|p| p.keypoints.is_some()).count();
    let posed_3d = x.players.iter().filter(|p| p.keypoints_m.is_some()).count();
    format!(
        "{} players rows ({posed} with a pose in the picture, {posed_3d} with a 3D pose), {} ball sightings ({} in 3D), {} rallies, {} actions, {} people, {} court points",
        x.players.len(),
        x.ball.len(),
        x.ball.iter().filter(|b| b.pos_m.is_some()).count(),
        x.rallies.len(),
        x.actions.len(),
        x.people.len(),
        x.court.as_ref().map_or(0, |c| c.points.len())
    )
}

/// Checks a file and, if `keep`, keeps it as a new version of the video, named
/// `label`. It isn't chosen: that is a separate step. Either way says how it
/// compares with the analysis.
pub fn import(library: &Library, id: i64, text: &str, keep: bool, label: &str) -> Result<Imported> {
    let (x, warnings) = parse(text)?;
    let mut out = format!(
        "{}: {}\n",
        if keep { "Kept as a new version" } else { "Checked" },
        counts(&x)
    );
    if keep {
        let label = if label.trim().is_empty() { x.tool.as_deref().unwrap_or("Imported file") } else { label };
        crate::versions::add(library, id, label, &serde_json::to_string(&x)?, &counts(&x))?;
        out.push_str("Choose it under Versions to read the match, people and statistics from it.\n");
    }
    for w in &warnings {
        out.push_str(&format!("warning: {w}\n"));
    }
    let video = library.get(id)?.video;
    if let Some(p) = &x.picture
        && (f64::from(p.width) / f64::from(p.height) - f64::from(video.width) / f64::from(video.height)).abs() > 0.02
    {
        out.push_str(&format!(
            "warning: the file's picture is {}x{} but this video is analysed at {}x{}\n",
            p.width, p.height, video.width, video.height
        ));
    }
    if let Some(ours) = crate::versions::baseline(library, id)? {
        let aligned = crate::combine::align(&ours, &x);
        let names: Vec<&str> = aligned
            .people
            .iter()
            .filter(|p| ours.people.iter().any(|o| o.id == p.id && o.name.is_some()))
            .filter_map(|p| p.name.as_deref())
            .collect();
        if ours.people.iter().any(|p| p.name.is_some()) {
            out.push_str(&match names.len() {
                0 => "None of the names given here could be matched to anyone in the file.\n".to_string(),
                _ => format!("Names carried over from this app: {}\n", names.join(", ")),
            });
        }
    }
    // With no confirmed court there is still who was where, and the match.
    let comparison = match ours(library, id).and_then(|o| o.context("this video hasn't been analysed")) {
        Ok(ours) => {
            let c = compare(&ours, &x);
            out.push('\n');
            out.push_str(&c.text());
            Some(c)
        }
        Err(e) => {
            out.push_str(&format!("\nNot compared with our findings: {e}\n"));
            None
        }
    };
    Ok(Imported {
        text: out,
        comparison,
    })
}

/// How two sets of findings agree. `pipeline` is ours, `external` the other tool's.
#[derive(Serialize, Debug)]
pub struct Comparison {
    pub rallies: Value,
    pub actions: Value,
    pub ball: Value,
    pub players: Value,
    pub court: Value,
    /// Who is who: whether each person kept one id, and teams and ids that can't be right.
    pub identity: Value,
    /// Every place the two differ, for looking at one by one.
    pub differences: Vec<Value>,
}

fn pct(n: usize, of: usize) -> String {
    if of == 0 { "-".into() } else { format!("{:.0}%", 100.0 * n as f64 / of as f64) }
}

/// Greedy matching of two time-sorted lists, closest pairs first. Returns for
/// each of `a` the index in `b` it was paired with.
fn pair_by_time(a: &[i64], b: &[i64], within: i64) -> Vec<Option<usize>> {
    let mut candidates: Vec<(i64, usize, usize)> = Vec::new();
    for (i, &t) in a.iter().enumerate() {
        let from = b.partition_point(|&u| u < t - within);
        for (j, &u) in b.iter().enumerate().skip(from) {
            if u > t + within {
                break;
            }
            candidates.push(((t - u).abs(), i, j));
        }
    }
    candidates.sort();
    let mut taken_b = vec![false; b.len()];
    let mut out = vec![None; a.len()];
    for (_, i, j) in candidates {
        if out[i].is_none() && !taken_b[j] {
            out[i] = Some(j);
            taken_b[j] = true;
        }
    }
    out
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let both = w * h;
    both / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - both).max(1e-9)
}

fn name(a: Move) -> String {
    serde_json::to_value(a).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

pub fn compare(pipeline: &External, external: &External) -> Comparison {
    let mut differences = Vec::new();

    // Rallies, paired by how much of their time they share.
    let (pr, er) = (&pipeline.rallies, &external.rallies);
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, a) in pr.iter().enumerate() {
        for (j, b) in er.iter().enumerate() {
            let shared = (a.to_ms.min(b.to_ms) - a.from_ms.max(b.from_ms)).max(0) as f64;
            let all = (a.to_ms.max(b.to_ms) - a.from_ms.min(b.from_ms)).max(1) as f64;
            if shared / all > 0.3 {
                pairs.push((shared / all, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (mut taken_p, mut taken_e) = (vec![None; pr.len()], vec![false; er.len()]);
    for &(_, i, j) in &pairs {
        if taken_p[i].is_none() && !taken_e[j] {
            taken_p[i] = Some(j);
            taken_e[j] = true;
        }
    }
    let matched: Vec<(usize, usize)> = taken_p.iter().enumerate().filter_map(|(i, j)| j.map(|j| (i, j))).collect();
    let mean = |f: &dyn Fn(&RallyRow, &RallyRow) -> f64| {
        if matched.is_empty() { None } else { Some(matched.iter().map(|&(i, j)| f(&pr[i], &er[j])).sum::<f64>() / matched.len() as f64) }
    };
    let (mut served_both, mut served_same, mut won_both, mut won_same) = (0, 0, 0, 0);
    for &(i, j) in &matched {
        let (a, b) = (&pr[i], &er[j]);
        if let (Some(x @ 1..=2), Some(y @ 1..=2)) = (a.served, b.served) {
            served_both += 1;
            if x == y {
                served_same += 1;
            } else {
                differences.push(json!({"kind": "served", "t_ms": a.from_ms, "pipeline": x, "external": y}));
            }
        }
        if let (Some(x @ 1..=2), Some(y @ 1..=2)) = (a.won, b.won) {
            won_both += 1;
            if x == y {
                won_same += 1;
            } else {
                differences.push(json!({"kind": "won", "t_ms": a.from_ms, "pipeline": x, "external": y}));
            }
        }
    }
    for (i, a) in pr.iter().enumerate() {
        if taken_p[i].is_none() {
            differences.push(json!({"kind": "rally_missing_from_external", "t_ms": a.from_ms, "to_ms": a.to_ms}));
        }
    }
    for (j, b) in er.iter().enumerate() {
        if !taken_e[j] {
            differences.push(json!({"kind": "rally_only_in_external", "t_ms": b.from_ms, "to_ms": b.to_ms}));
        }
    }
    let rallies = json!({
        "pipeline": pr.len(), "external": er.len(), "matched": matched.len(),
        "mean_start_error_s": mean(&|a, b| (a.from_ms - b.from_ms).abs() as f64 / 1000.0),
        "mean_end_error_s": mean(&|a, b| (a.to_ms - b.to_ms).abs() as f64 / 1000.0),
        "served_same": [served_same, served_both],
        "won_same": [won_same, won_both],
    });

    // Actions, paired by time.
    let (pa, ea) = (&pipeline.actions, &external.actions);
    let paired = pair_by_time(
        &pa.iter().map(|a| a.t_ms).collect::<Vec<_>>(),
        &ea.iter().map(|a| a.t_ms).collect::<Vec<_>>(),
        SAME_TOUCH_MS,
    );
    let mut used = vec![false; ea.len()];
    let mut label_same = 0;
    let mut per: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    for (i, a) in pa.iter().enumerate() {
        let row = per.entry(name(a.action)).or_default();
        row[0] += 1;
        let Some(j) = paired[i] else {
            differences.push(json!({"kind": "action_missing_from_external", "t_ms": a.t_ms, "pipeline": name(a.action)}));
            continue;
        };
        used[j] = true;
        let b = &ea[j];
        row[1] += 1;
        if a.action == b.action {
            label_same += 1;
            row[2] += 1;
        } else {
            differences.push(json!({"kind": "action_label", "t_ms": a.t_ms, "pipeline": name(a.action), "external": name(b.action)}));
        }
    }
    for (j, b) in ea.iter().enumerate() {
        if !used[j] {
            differences.push(json!({"kind": "action_only_in_external", "t_ms": b.t_ms, "external": name(b.action)}));
        }
    }
    let matched_actions = paired.iter().flatten().count();
    let by_action: BTreeMap<String, Value> = per
        .into_iter()
        .map(|(k, [n, m, s])| (k, json!({"pipeline": n, "matched": m, "same_label": s})))
        .collect();
    let actions = json!({
        "pipeline": pa.len(), "external": ea.len(), "matched": matched_actions,
        "same_label": [label_same, matched_actions],
        "by_action": by_action,
    });

    // The ball, picture by picture.
    let et: Vec<i64> = external.ball.iter().map(|b| b.t_ms).collect();
    let (mut both, mut near, mut dists) = (0usize, 0usize, Vec::new());
    for p in &pipeline.ball {
        let k = et.partition_point(|&t| t < p.t_ms - SAME_PICTURE_MS);
        let best = external.ball[k..]
            .iter()
            .take_while(|b| b.t_ms <= p.t_ms + SAME_PICTURE_MS)
            .min_by_key(|b| (b.t_ms - p.t_ms).abs());
        if let Some(b) = best {
            both += 1;
            let d = (b.x - p.x).hypot(b.y - p.y);
            dists.push(d);
            near += usize::from(d <= SAME_BALL);
        }
    }
    dists.sort_by(f32::total_cmp);
    let ball = json!({
        "pipeline": pipeline.ball.len(), "external": external.ball.len(),
        "seen_by_both": both, "agree_within_2_percent": [near, both],
        "median_distance": dists.get(dists.len() / 2),
    });

    // People, by how well their boxes overlap in the same picture.
    let et: Vec<i64> = external.players.iter().map(|p| p.t_ms).collect();
    let (mut ours, mut found) = (0usize, 0usize);
    for p in pipeline.players.iter().filter(|p| p.bbox.is_some()) {
        ours += 1;
        let k = et.partition_point(|&t| t < p.t_ms - SAME_PICTURE_MS);
        let hit = external.players[k..]
            .iter()
            .take_while(|q| q.t_ms <= p.t_ms + SAME_PICTURE_MS)
            .filter_map(|q| Some(iou(p.bbox?, q.bbox?)))
            .any(|v| v >= 0.5);
        found += usize::from(hit);
    }
    let players = json!({
        "pipeline": pipeline.players.len(), "external": external.players.len(),
        "pipeline_boxes_also_found": [found, ours],
    });

    // The court, point by point, in pixels of the picture we analysed.
    let (width, aspect) = pipeline
        .picture
        .as_ref()
        .map_or((1920.0, 9.0 / 16.0), |p| (f64::from(p.width), f64::from(p.height) / f64::from(p.width)));
    let mut shared = BTreeMap::new();
    if let (Some(a), Some(b)) = (&pipeline.court, &external.court) {
        for (k, p) in &a.points {
            if let Some(q) = b.points.get(k) {
                shared.insert(k.clone(), (p[0] - q[0]).hypot((p[1] - q[1]) * aspect) * width);
            }
        }
    }
    let court = json!({
        "points_in_both": shared.len(),
        "mean_distance_px": (!shared.is_empty()).then(|| shared.values().sum::<f64>() / shared.len() as f64),
        "distance_px": shared,
    });
    let identity = identities(pipeline, external, &mut differences);
    differences.sort_by_key(|d| d["t_ms"].as_i64().unwrap_or(0));
    Comparison { rallies, actions, ball, players, court, identity, differences }
}

/// A person has this many boxes under an id before it counts as theirs, so that
/// a box or two matched to a neighbour isn't taken for a mistake.
const ENOUGH_ROWS: usize = 5;

/// How many people a file has on teams, and the moments it breaks what one
/// person or one team can do.
fn impossible(x: &External) -> (usize, usize, usize) {
    let team: BTreeMap<u32, u8> = x.people.iter().filter_map(|p| Some((p.id, p.team?))).collect();
    let (mut twice, mut crowded) = (0, 0);
    // `players` is in time order.
    for moment in x.players.chunk_by(|a, b| a.t_ms == b.t_ms) {
        let mut ids = BTreeSet::new();
        let repeated = moment.iter().filter_map(|p| p.id).filter(|&i| !ids.insert(i)).count();
        twice += usize::from(repeated > 0);
        let of = |n: u8| ids.iter().filter(|i| team.get(i) == Some(&n)).count();
        crowded += usize::from(of(1) > 6 || of(2) > 6);
    }
    (team.len(), twice, crowded)
}

/// Matches the two sets of boxes to see whose id is whose. Ours is not the
/// truth, but one of theirs covering two of ours, or one of ours covered by many
/// of theirs, is a place to look.
fn identities(pipeline: &External, external: &External, differences: &mut Vec<Value>) -> Value {
    let team = |x: &External| -> BTreeMap<u32, u8> { x.people.iter().filter_map(|p| Some((p.id, p.team?))).collect() };
    let (our_team, their_team) = (team(pipeline), team(external));
    // (theirs, ours) to the boxes they share and when they first did.
    let mut shared: BTreeMap<(u32, u32), (usize, i64)> = BTreeMap::new();
    for p in &pipeline.players {
        let (Some(ours), Some(bbox)) = (p.id, p.bbox) else { continue };
        let from = external.players.partition_point(|q| q.t_ms < p.t_ms - SAME_PICTURE_MS);
        let best = external.players[from..]
            .iter()
            .take_while(|q| q.t_ms <= p.t_ms + SAME_PICTURE_MS)
            .filter_map(|q| Some((iou(bbox, q.bbox?), q.id?)))
            .filter(|&(v, _)| v >= 0.5)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, theirs)) = best {
            shared.entry((theirs, ours)).or_insert((0, p.t_ms)).0 += 1;
        }
    }

    // Which of their team numbers is our team 1: whichever agrees more.
    let (mut same, mut other) = (0, 0);
    for (&(theirs, ours), &(n, _)) in &shared {
        if let (Some(a), Some(b)) = (our_team.get(&ours), their_team.get(&theirs)) {
            if a == b { same += n } else { other += n }
        }
    }

    let mut under_theirs: BTreeMap<u32, Vec<(u32, usize, i64)>> = BTreeMap::new();
    let mut under_ours: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&(theirs, ours), &(n, first)) in &shared {
        under_theirs.entry(theirs).or_default().push((ours, n, first));
        if n >= ENOUGH_ROWS {
            under_ours.entry(ours).or_default().push(theirs);
        }
    }
    let mut two_people = 0;
    for (theirs, held) in &under_theirs {
        let all: usize = held.iter().map(|h| h.1).sum();
        let mut real: Vec<_> = held.iter().filter(|h| h.1 >= ENOUGH_ROWS && h.1 * 10 >= all).collect();
        if real.len() >= 2 {
            two_people += 1;
            real.sort_by_key(|h| h.2);
            differences.push(json!({
                "kind": "one_id_on_two_people", "t_ms": real[1].2, "external_id": theirs,
                "pipeline_ids": real.iter().map(|h| h.0).collect::<Vec<_>>(),
            }));
        }
    }
    let mut ids_each: Vec<usize> = under_ours.values().map(Vec::len).collect();
    ids_each.sort_unstable();
    for (ours, theirs) in &under_ours {
        if theirs.len() > 1 {
            differences.push(json!({"kind": "one_person_under_many_ids", "pipeline_id": ours, "external_ids": theirs}));
        }
    }

    let (ours_people, ours_twice, ours_crowded) = impossible(pipeline);
    let (their_people, their_twice, their_crowded) = impossible(external);
    json!({
        "people_on_teams": [ours_people, their_people],
        "their_ids_for_one_of_ours": {
            "median": ids_each.get(ids_each.len() / 2),
            "most": ids_each.last(),
        },
        "their_ids_on_two_or_more_people": two_people,
        "boxes_with_the_other_team": [same.min(other), same + other],
        "moments_with_an_id_twice": [ours_twice, their_twice],
        "moments_with_over_six_in_a_team": [ours_crowded, their_crowded],
    })
}

impl Comparison {
    pub fn text(&self) -> String {
        let n = |v: &Value| v.as_u64().unwrap_or(0) as usize;
        let of = |v: &Value| (n(&v[0]), n(&v[1]));
        let share = |v: &Value| {
            let (a, b) = of(v);
            format!("{a} of {b} ({})", pct(a, b))
        };
        let (r, a, b, p, c) = (&self.rallies, &self.actions, &self.ball, &self.players, &self.court);
        let mut out = String::from("Compared with our findings (ours first, theirs second)\n");
        out.push_str(&format!(
            "  rallies  {} and {}; {} lined up. Start off by {} s, end off by {} s on average.\n",
            r["pipeline"], r["external"], r["matched"],
            r["mean_start_error_s"].as_f64().map_or("-".into(), |v| format!("{v:.2}")),
            r["mean_end_error_s"].as_f64().map_or("-".into(), |v| format!("{v:.2}")),
        ));
        out.push_str(&format!(
            "           who served agrees on {}; who won {}\n",
            share(&r["served_same"]), share(&r["won_same"])
        ));
        out.push_str(&format!(
            "  actions  {} and {}; {} lined up within {SAME_TOUCH_MS} ms. Same action {}\n",
            a["pipeline"], a["external"], a["matched"], share(&a["same_label"])
        ));
        if let Some(rows) = a["by_action"].as_object() {
            for (k, v) in rows {
                out.push_str(&format!(
                    "             {k:<8} ours {:>4}, lined up {:>4}, same action {:>4}\n",
                    v["pipeline"], v["matched"], v["same_label"]
                ));
            }
        }
        out.push_str(&format!(
            "  ball     {} and {} sightings; both saw it in {}, and agreed within 2% of the picture on {}\n",
            b["pipeline"], b["external"], b["seen_by_both"], share(&b["agree_within_2_percent"])
        ));
        out.push_str(&format!(
            "  people   {} and {} rows; our boxes the other found too (overlap 0.5 or more): {}\n",
            p["pipeline"], p["external"], share(&p["pipeline_boxes_also_found"])
        ));
        out.push_str(&format!(
            "  court    {} points in both; {} px apart on average\n",
            c["points_in_both"],
            c["mean_distance_px"].as_f64().map_or("-".into(), |v| format!("{v:.1}"))
        ));
        let w = &self.identity;
        out.push_str(&format!(
            "  who      {} and {} people on teams; one of ours goes by {} of their ids (most {}); {} of their ids are on two or more people\n",
            w["people_on_teams"][0], w["people_on_teams"][1],
            w["their_ids_for_one_of_ours"]["median"], w["their_ids_for_one_of_ours"]["most"],
            w["their_ids_on_two_or_more_people"],
        ));
        out.push_str(&format!(
            "           on the other team from ours: {} boxes\n",
            share(&w["boxes_with_the_other_team"])
        ));
        out.push_str(&format!(
            "  wrong    moments with one id twice: ours {}, theirs {}; with over 6 in a team: ours {}, theirs {}\n",
            w["moments_with_an_id_twice"][0], w["moments_with_an_id_twice"][1],
            w["moments_with_over_six_in_a_team"][0], w["moments_with_over_six_in_a_team"][1],
        ));
        out.push_str(&format!("  {} differences in all\n", self.differences.len()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(body: &str) -> String {
        format!(r#"{{"format":"{FORMAT}",{body}}}"#)
    }

    #[test]
    fn only_a_time_is_needed_for_most_records() {
        let (x, warnings) = parse(&file(
            r#""players":[{"t_ms":10}],"ball":[{"t_ms":10.4,"x":0.5,"y":0.5}],"actions":[{"t_ms":3,"action":"serve"}]"#,
        ))
        .unwrap();
        assert!(warnings.is_empty());
        assert_eq!((x.players.len(), x.ball[0].t_ms, x.actions.len()), (1, 10, 1));
    }

    #[test]
    fn pixels_and_unknown_names_are_refused_with_the_reason() {
        let e = parse(&file(r#""ball":[{"t_ms":0,"x":983,"y":0.5}]"#)).unwrap_err().to_string();
        assert!(e.contains("ball[0].x") && e.contains("pixels"), "{e}");
        let e = parse(&file(r#""court":{"points":{"corner":[0.1,0.1]}}"#)).unwrap_err().to_string();
        assert!(e.contains("corner"), "{e}");
        let e = parse(r#"{"format":"other"}"#).unwrap_err().to_string();
        assert!(e.contains(FORMAT), "{e}");
        // The detail is in the cause, which the app and the command line both show.
        let e = format!("{:#}", parse(&file(r#""actions":[{"t_ms":0,"action":"smash"}]"#)).unwrap_err());
        assert!(e.contains("serve") && e.contains("dig"), "{e}");
        let e = parse(&file(r#""rallies":[{"from_ms":0,"to_ms":1,"confidence":7}]"#)).unwrap_err().to_string();
        assert!(e.contains("confidence"), "{e}");
    }

    #[test]
    fn six_actions_and_the_other_names_for_some_of_them() {
        let (x, _) = parse(&file(
            r#""actions":[
                {"t_ms":1,"action":"serve"},{"t_ms":2,"action":"receive"},{"t_ms":3,"action":"set"},
                {"t_ms":4,"action":"attack"},{"t_ms":5,"action":"block"},{"t_ms":6,"action":"dig"},
                {"t_ms":7,"action":"free_ball"},{"t_ms":8,"action":"reception"},{"t_ms":9,"action":"spike"}]"#,
        ))
        .unwrap();
        let got: Vec<Move> = x.actions.iter().map(|a| a.action).collect();
        use Move::*;
        assert_eq!(got, [Serve, Receive, Set, Attack, Block, Dig, Attack, Receive, Attack]);
        // Every action we make has a name in the file and comes back as itself.
        for a in [Action::Serve, Action::Reception, Action::Set, Action::Attack, Action::Block, Action::Dig] {
            assert_eq!(Action::from(Move::from(a)), a);
        }
    }

    #[test]
    fn records_come_back_in_time_order() {
        let (x, _) = parse(&file(
            r#""rallies":[{"from_ms":5000,"to_ms":6000},{"from_ms":1000,"to_ms":2000}],
               "actions":[{"t_ms":5100,"action":"serve"},{"t_ms":1100,"action":"serve"}]"#,
        ))
        .unwrap();
        assert_eq!(x.rallies[0].from_ms, 1000);
        assert_eq!(x.actions[0].t_ms, 1100);
    }

    #[test]
    fn a_file_with_fields_from_the_longer_format_is_still_read() {
        let (x, _) = parse(&file(
            r#""actions":[{"t_ms":1,"action":"attack","side":"near","team":1,"ball":[0.5,0.5],"sure":0.9,"flight":{"x":1}}],
               "rallies":[{"from_ms":0,"to_ms":9,"serving_end":"near","score":[1,0]}]"#,
        ))
        .unwrap();
        assert_eq!((x.actions[0].action, x.rallies.len()), (Move::Attack, 1));
    }

    #[test]
    fn a_file_agrees_with_itself_and_differences_are_found() {
        let (x, _) = parse(&file(
            r#""rallies":[{"from_ms":0,"to_ms":9000,"served":1,"won":1}],
               "actions":[{"t_ms":100,"action":"serve"},{"t_ms":2000,"action":"set"}]"#,
        ))
        .unwrap();
        let same = compare(&x, &x);
        assert!(same.differences.is_empty());
        assert_eq!(same.actions["matched"], 2);

        let mut other = x.clone();
        other.actions[1].action = Move::Attack;
        other.actions[0].t_ms += 400; // too far apart to be the same touch
        other.rallies[0].won = Some(2);
        let c = compare(&x, &other);
        let kinds: Vec<_> = c.differences.iter().map(|d| d["kind"].as_str().unwrap()).collect();
        assert!(kinds.contains(&"action_label") && kinds.contains(&"won"), "{kinds:?}");
        assert!(kinds.contains(&"action_missing_from_external") && kinds.contains(&"action_only_in_external"), "{kinds:?}");
    }

    /// Every field a record can carry is named in the structure that is shown to
    /// the user, so a field added to the format can't be forgotten there.
    #[test]
    fn the_structure_names_every_field() {
        let full = External {
            voided: Vec::new(),
            format: FORMAT.into(),
            video: Some("v".into()),
            tool: Some("t".into()),
            picture: Some(Picture { width: 1, height: 1, fps: Some(1.0) }),
            court: Some(Court {
                points: [("near_left".to_string(), [0.0, 0.0])].into(),
                net_height_m: Some(2.43),
                camera: Some(CameraRow { rotation: [0.0; 3], translation: [0.0; 3], focal_px: 1.0 }),
            }),
            skeleton: vec!["nose".into()],
            people: vec![PersonRow {
                id: 1,
                name: Some("n".into()),
                team: Some(1),
                confidence: Some(1.0),
                source: Some(Source::Manual),
            }],
            players: vec![PlayerRow {
                t_ms: 0,
                id: Some(1),
                bbox: Some([0.0; 4]),
                at_m: Some([0.0; 2]),
                keypoints: Some(vec![[0.0; 3]]),
                keypoints_m: Some(vec![Some(vec![0.0; 4])]),
            }],
            ball: vec![BallSeen { t_ms: 0, x: 0.0, y: 0.0, pos_m: Some([0.0; 3]) }],
            rallies: vec![RallyRow {
                from_ms: 0,
                to_ms: 1,
                served: Some(1),
                won: Some(1),
                confidence: Some(1.0),
                source: Some(Source::Model),
                why: Some(Why::Ace),
                sure: None,
            }],
            actions: vec![ActionRow {
                t_ms: 0,
                action: Move::Serve,
                player: Some(1),
                confidence: Some(1.0),
                source: Some(Source::Model),
                free: false,
            }],
        };
        fn keys(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::Object(m) => {
                    for (k, v) in m {
                        out.push(k.clone());
                        keys(v, out);
                    }
                }
                Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
                _ => {}
            }
        }
        let mut names = Vec::new();
        keys(&serde_json::to_value(&full).unwrap(), &mut names);
        let shown: Value = serde_json::from_str(structure()).expect("the structure is JSON");
        let mut shown_names = Vec::new();
        keys(&shown, &mut shown_names);
        let missing: Vec<_> = names.iter().filter(|k| !shown_names.contains(k)).collect();
        assert!(missing.is_empty(), "not in the structure: {missing:?}");
        // And what is shown is a field that exists. Court points are named by landmark.
        let extra: Vec<_> = shown_names
            .iter()
            .filter(|k| !k.starts_with('_') && !names.contains(k) && court::landmark(k).is_none())
            .collect();
        assert!(extra.is_empty(), "in the structure but not a field: {extra:?}");
        // Every action and source it offers is one the format reads.
        let offered = shown["actions"][0]["action"].as_str().unwrap();
        for word in offered.split(" | ") {
            let parsed: Result<Move, _> = serde_json::from_value(Value::String(word.into()));
            assert!(parsed.is_ok(), "{word} is offered but not read");
        }
        assert_eq!(offered.split(" | ").count(), 6);
        for word in shown["rallies"][0]["source"].as_str().unwrap().split(" | ") {
            let parsed: Result<Source, _> = serde_json::from_value(Value::String(word.into()));
            assert!(parsed.is_ok(), "{word} is offered but not read");
        }
    }

    #[test]
    fn a_split_person_and_a_shared_id_are_reported() {
        let rows = |ids: &dyn Fn(i64, u32) -> u32| -> String {
            let mut out = Vec::new();
            for t in 0..40 {
                for who in 1..=2u32 {
                    let x = f64::from(who) * 0.2;
                    out.push(format!(r#"{{"t_ms":{},"id":{},"box":[{x},0.2,{},0.6]}}"#, t * 100, ids(t, who), x + 0.1));
                }
            }
            format!(r#""people":[{{"id":1,"team":1}},{{"id":2,"team":2}},{{"id":3,"team":1}}],"players":[{}]"#, out.join(","))
        };
        let (ours, _) = parse(&file(&rows(&|_, who| who))).unwrap();
        // Half way through, person 1 is given a new id and person 2 is given person 1's.
        let (theirs, _) = parse(&file(&rows(&|t, who| match (t < 20, who) {
            (true, w) => w,
            (false, 1) => 3,
            (false, _) => 1,
        })))
        .unwrap();
        let c = compare(&ours, &theirs);
        assert_eq!(c.identity["their_ids_on_two_or_more_people"], 1);
        assert_eq!(c.identity["their_ids_for_one_of_ours"]["most"], 2);
        assert_eq!(compare(&ours, &ours).identity["their_ids_on_two_or_more_people"], 0);
    }

    #[test]
    fn pose_and_3d_are_read_and_checked() {
        let (x, _) = parse(&file(
            r#""skeleton":["nose","neck"],
               "players":[{"t_ms":1,"keypoints":[[0.1,0.2,0.9],[0.1,0.3,0.8]],"keypoints_m":[[1,2,1.7,0.9],null]}],
               "ball":[{"t_ms":1,"x":0.5,"y":0.5,"pos_m":[4.5,9,3.0]}]"#,
        ))
        .unwrap();
        assert_eq!(x.players[0].keypoints.as_ref().unwrap().len(), 2);
        assert_eq!(x.players[0].keypoints_m.as_ref().unwrap()[1], None);
        let e = parse(&file(r#""players":[{"t_ms":1,"keypoints":[[0.1,0.2,0.9]]}]"#)).unwrap_err().to_string();
        assert!(e.contains("17"), "{e}");
        let e = parse(&file(r#""ball":[{"t_ms":1,"x":0.5,"y":0.5,"pos_m":[1,2,99]}]"#)).unwrap_err().to_string();
        assert!(e.contains("pos_m"), "{e}");
        // A file from the first version is still read.
        assert!(parse(r#"{"format":"vball-external-1"}"#).is_ok());
    }
}
