//! The match ball, rallies and touches, worked out from saved tracks. The video
//! isn't read again, so it can be redone whenever something changes.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use vball_core::rules::Rules;
use vball_core::tracks::POOLED;
use std::path::PathBuf;
use vball_events::ball::{Detection, Picture, Point, View, balls, match_ball};
use vball_events::flight::Fitted;
use vball_events::game::{Edit, Facts, Found, Game, assemble};
use vball_events::period::{Seen, in_match};
use vball_events::rally::{Body, Measures, Model, Scene, Span, measures, settle};
use vball_events::touch::Player;
use vball_events::whistle::{self, Sound};
use vball_events::why::explain;
use vball_geometry::Camera;
use vball_store::Library;

use vball_identity::Person;

use crate::identify::{BySegment, camera, summary};

/// Every analysed picture's time and what the ball models saw in it.
pub fn pictures(library: &Library, id: i64) -> Result<Vec<Picture>> {
    let mut out = Vec::new();
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        let base = out.len();
        out.extend(tracks.times_ms.iter().map(|&t_ms| Picture {
            t_ms,
            seen: Vec::new(),
        }));
        for b in tracks.balls.iter().filter(|b| b.source != POOLED) {
            out[base + b.frame as usize].seen.push(Detection {
                x: b.x,
                y: b.y,
                model: b.source - 1,
            });
        }
    }
    Ok(out)
}

/// The court's left and right edges in the picture, from the two ends of the net
/// and the far corners. The near corners are often far outside it.
fn span(camera: &Camera) -> Option<[f32; 2]> {
    let seen: Vec<f64> = [[0.0, 9.0], [9.0, 9.0], [0.0, 18.0], [9.0, 18.0]]
        .iter()
        .filter_map(|&[x, y]| camera.project([x, y, 0.0]))
        .map(|p| p[0] / camera.width)
        .collect();
    let low = seen.iter().copied().reduce(f64::min)?;
    let high = seen.iter().copied().reduce(f64::max)?;
    Some([low as f32, high as f32])
}

pub fn view(library: &Library, id: i64) -> Result<View> {
    let video = library.get(id)?.video;
    Ok(View {
        aspect: video.height as f32 / video.width as f32,
        span: camera(library, id)?.and_then(|c| span(&c)),
    })
}

/// The ball in play, in time order.
pub fn ball(library: &Library, id: i64) -> Result<Vec<Point>> {
    Ok(match_ball(&pictures(library, id)?, view(library, id)?))
}

/// Where everyone near this court stood, picture by picture.
pub fn bodies(library: &Library, id: i64, camera: &Camera) -> Result<Vec<Body>> {
    let mut out = Vec::new();
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        for p in &tracks.people {
            let foot = [
                f64::from(p.x1 + p.x2) / 2.0 * camera.width,
                f64::from(p.y2) * camera.height,
            ];
            let Some([x, y]) = camera.floor_point(foot) else {
                continue;
            };
            if (-3.0..12.0).contains(&x) && (-6.0..24.0).contains(&y) {
                out.push(Body {
                    t_ms: tracks.times_ms[p.frame as usize],
                    at: [x as f32, y as f32],
                });
            }
        }
    }
    Ok(out)
}

/// Everything the rally finder looks at, step by step. `None` without a court.
pub fn rally_measures(library: &Library, id: i64) -> Result<Option<(Vec<Measures>, i64)>> {
    let Some(camera) = camera(library, id)? else {
        return Ok(None);
    };
    let pictures = pictures(library, id)?;
    let Some(end_ms) = pictures.last().map(|p| p.t_ms) else {
        return Ok(None);
    };
    let view = view(library, id)?;
    let ball = match_ball(&pictures, view);
    let bodies = bodies(library, id, &camera)?;
    let net = camera.project([4.5, 9.0, 2.43]);
    let scene = Scene {
        end_ms,
        ball: &ball,
        bodies: &bodies,
        net_y: net.map_or(0.45, |p| (p[1] / camera.height) as f32),
        aspect: view.aspect,
    };
    Ok(Some((measures(&scene), end_ms)))
}

/// Everyone near the court, as the version in use has them: the analysis, or a
/// file that was brought in.
pub fn players(library: &Library, id: i64, camera: &Camera) -> Result<Vec<Player>> {
    let mut found = match crate::versions::active(library, id)? {
        Some(x) => crate::versions::players_of(&x, Some(camera)),
        None => tracked_players(library, id, camera)?,
    };
    if crate::versions::interpolating(library, id, "people")? {
        crate::interpolate::players(&mut found, (camera.height / camera.width) as f32);
    }
    crate::versions::keyframes(library, id)?.over_players(&mut found, camera);
    Ok(found)
}

/// Everyone near the court, with who they were worked out to be from the tracks.
pub fn tracked_players(library: &Library, id: i64, camera: &Camera) -> Result<Vec<Player>> {
    players_named(library, id, camera, |n| library.identity_segment(id, n))
}

/// Everyone near the court, `who` saying who each row of a segment is.
fn players_named(
    library: &Library,
    id: i64,
    camera: &Camera,
    who: impl Fn(u32) -> Result<Vec<(u16, u8)>>,
) -> Result<Vec<Player>> {
    let mut out = Vec::new();
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        let who = who(segment.n)?;
        for (i, p) in tracks.people.iter().enumerate() {
            let foot = [
                f64::from(p.x1 + p.x2) / 2.0 * camera.width,
                f64::from(p.y2) * camera.height,
            ];
            let Some([x, y]) = camera.floor_point(foot) else {
                continue;
            };
            if (-3.0..12.0).contains(&x) && (-6.0..24.0).contains(&y) {
                out.push(Player {
                    t_ms: tracks.times_ms[p.frame as usize],
                    bbox: [p.x1, p.y1, p.x2, p.y2],
                    person: who.get(i).map_or(0, |w| w.0),
                    at: [x as f32, y as f32],
                });
            }
        }
    }
    Ok(out)
}

/// The team of everyone who is playing.
fn teams_of(people: &[Person]) -> BTreeMap<u16, u8> {
    people
        .iter()
        .filter(|p| p.player && p.team != 0)
        .map(|p| (p.id, p.team))
        .collect()
}

pub fn edits(library: &Library, id: i64) -> Result<Vec<Edit>> {
    library
        .edits(id)?
        .iter()
        .map(|text| serde_json::from_str(text).context("a saved correction is unreadable"))
        .collect()
}

/// The match in the version in use: the analysis as last worked out, or the one
/// a file that was brought in describes.
pub fn saved(library: &Library, id: i64) -> Result<Option<Game>> {
    if let Some(x) = crate::versions::active(library, id)? {
        return Ok(Some(crate::versions::game_of(&x)));
    }
    // What it was found from is only for putting it together again.
    Ok(saved_tracked(library, id)?.map(|g| Game { found: None, ..g }))
}

/// The match as last worked out from the tracks, whichever version is in use.
pub fn saved_tracked(library: &Library, id: i64) -> Result<Option<Game>> {
    let mut game: Option<Game> = library
        .game(id)?
        .map(|text| serde_json::from_str(&text))
        .transpose()?;
    // Read afresh, so that a match saved before reasons were given has them.
    if let Some(game) = &mut game {
        explain(&mut game.rallies);
    }
    Ok(game)
}

/// Listens to the video once, for the referee's whistle, and keeps what it heard.
/// Whether there is something new to go by.
pub fn hear(library: &Library, id: i64) -> Result<bool> {
    if heard(library, id)?.is_some() {
        return Ok(false);
    }
    let path = library.get(id)?.video.path;
    let path = std::path::Path::new(&path);
    // Elsewhere for now: tried again another time.
    if !path.exists() {
        return Ok(false);
    }
    let sound = whistle::listen(&vball_media::sound(path, whistle::RATE)?);
    library.save_sound(id, &sound.to_bytes())?;
    Ok(!sound.is_empty())
}

fn heard(library: &Library, id: i64) -> Result<Option<Sound>> {
    Ok(library.sound(id)?.and_then(|bytes| Sound::from_bytes(&bytes)))
}

/// Everything a match is assembled from.
pub struct Material {
    pub ball: Vec<Point>,
    pub players: Vec<Player>,
    /// Team of each person who is playing.
    pub teams: BTreeMap<u16, u8>,
    pub aspect: f32,
    /// The rallies found.
    pub spans: Vec<Span>,
    /// What looked like rallies in the warm-up, in breaks and after the match.
    pub outside: Vec<Span>,
    /// The referee's whistle was heard and used.
    pub whistle: bool,
    pub end_ms: i64,
    pub camera: Camera,
    flights: Fitted,
}

impl Material {
    pub fn facts<'a>(&'a self, spans: &'a [Span]) -> Facts<'a> {
        Facts {
            spans,
            outside: &self.outside,
            end_ms: self.end_ms,
            ball: &self.ball,
            players: &self.players,
            teams: &self.teams,
            aspect: self.aspect,
            camera: Some((&self.camera, &self.flights)),
        }
    }

    fn found(&self, library: &Library, id: i64) -> Result<Found> {
        Ok(Found {
            spans: self.spans.clone(),
            outside: self.outside.clone(),
            court: library.court(id)?.unwrap_or_default(),
        })
    }
}

/// `None` until the court is confirmed and something is analysed.
pub fn material(library: &Library, id: i64) -> Result<Option<Material>> {
    let Some(camera) = camera(library, id)? else {
        return Ok(None);
    };
    let pictures = pictures(library, id)?;
    let Some(end_ms) = pictures.last().map(|p| p.t_ms) else {
        return Ok(None);
    };
    let view = view(library, id)?;
    let (ball, followed) = balls(&pictures, view);
    let bodies = bodies(library, id, &camera)?;
    let sound = heard(library, id)?;
    let (found, whistle) = rallies(&camera, &ball, &bodies, view.aspect, end_ms, sound.as_ref())?;
    let seen = Seen { end_ms, balls: &followed, ball: &ball, bodies: &bodies, camera: &camera };
    let mut counts = in_match(&found, &seen).into_iter();
    let (spans, outside) = found.into_iter().partition(|_| counts.next().unwrap_or(true));
    Ok(Some(Material {
        players: tracked_players(library, id, &camera)?,
        teams: summary(library, id)?.map(|s| teams_of(&s.people)).unwrap_or_default(),
        aspect: view.aspect,
        ball,
        spans,
        outside,
        whistle,
        end_ms,
        camera,
        flights: Fitted::default(),
    }))
}

/// The same for a match that may have been corrected: it keeps the rallies it had.
pub fn material_as_left(library: &Library, id: i64) -> Result<Option<Material>> {
    let Some(mut now) = material(library, id)? else {
        return Ok(None);
    };
    let edits = edits(library, id)?;
    if !edits.is_empty()
        && let Some(game) = saved_tracked(library, id)?
        && let Some(left) = game.as_left(&edits, &now.found(library, id)?)
    {
        (now.spans, now.outside) = (left.spans, left.outside);
    }
    Ok(Some(now))
}

/// The same with people as given in place of the saved ones.
pub(crate) fn material_named(library: &Library, id: i64, people: &[Person], who: &BySegment) -> Result<Option<Material>> {
    let Some(mut found) = material(library, id)? else {
        return Ok(None);
    };
    let by_n: BTreeMap<u32, &Vec<(u16, u8)>> = who.iter().map(|(n, rows)| (*n, rows)).collect();
    found.players = players_named(library, id, &found.camera, |n| Ok(by_n.get(&n).map(|&rows| rows.clone()).unwrap_or_default()))?;
    found.teams = teams_of(people);
    Ok(Some(found))
}

/// The match put together again from what is in memory, with the corrections as
/// they are now. Quick enough to do after every one.
pub fn put_together(library: &Library, id: i64, found: &Material) -> Result<Game> {
    let mut game = assemble(
        &found.facts(&found.spans),
        &edits(library, id)?,
        &Rules::default(),
    );
    game.found = Some(found.found(library, id)?);
    library.save_game(id, &serde_json::to_string(&game)?)?;
    game.found = None;
    Ok(game)
}

/// Finds the rallies, touches and score of a video and saves them. `None` until
/// the court is confirmed. Takes seconds: the video isn't read again.
pub fn work_out(library: &Library, id: i64) -> Result<Option<Game>> {
    let Some(found) = material_as_left(library, id)? else {
        return Ok(None);
    };
    library.save_ball(
        id,
        &found
            .ball
            .iter()
            .map(|p| (p.t_ms as u32, p.x, p.y, p.votes, p.estimated))
            .collect::<Vec<_>>(),
    )?;
    let game = put_together(library, id, &found)?;
    // Who is who has changed, and with it perhaps which team is which.
    crate::group::settle(library, id)?;
    Ok(Some(game))
}

/// Everything that looks like a rally, in the match or not, and whether the
/// referee's whistle helped to find it.
fn rallies(
    camera: &Camera,
    ball: &[Point],
    bodies: &[Body],
    aspect: f32,
    end_ms: i64,
    sound: Option<&Sound>,
) -> Result<(Vec<Span>, bool)> {
    let net = camera.project([4.5, 9.0, 2.43]);
    let scene = Scene {
        end_ms,
        ball,
        bodies,
        net_y: net.map_or(0.45, |p| (p[1] / camera.height) as f32),
        aspect,
    };
    // Without a trained finder nothing is taken for a rally; they can still be added by hand.
    let Some(model) = rally_model()? else {
        return Ok((Vec::new(), false));
    };
    let likely = model.likelihood(&measures(&scene));
    let seen = settle(&likely, model.switch);
    Ok(match sound.and_then(|s| whistle::rallies(&likely, &seen, s)) {
        Some(found) => (found, true),
        None => (whistle::without(&likely, &seen), false),
    })
}

/// Where the trained rally finder is kept. It is learned from real matches, so it
/// lives with the models and not in the repository.
pub fn rally_model_path() -> PathBuf {
    vball_vision::manifest::models_folder()
        .unwrap_or_else(|| PathBuf::from("models"))
        .join("rally.json")
}

/// The trained rally finder, or `None` if there is none yet.
fn rally_model() -> Result<Option<Model>> {
    let path = rally_model_path();
    let text = match std::fs::read(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let model: Model = serde_json::from_slice(&text)
        .with_context(|| format!("reading {}", path.display()))?;
    anyhow::ensure!(model.fits(), "{} is for another version of the rally finder", path.display());
    Ok(Some(model))
}
