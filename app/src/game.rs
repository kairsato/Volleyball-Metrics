//! The match screen's rallies, and the user's corrections to them.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{Manager, State as Shared};
use ts_rs::TS;
use vball_analyser::events::{hear, Material, material_as_left, put_together, rally_model_path, saved_tracked};
use vball_analyser::group;
use vball_analyser::identify::camera;
use vball_analyser::external::PlayerRow;
use vball_analyser::reconstruct::hall;
use vball_analyser::{interpolate, motion, versions};
use vball_events::game::{Edit, Game, MADE};
use vball_geometry::Camera;
use vball_geometry::entry::CourtEntry;
use vball_store::{Library, State};

use crate::people::own_library;
use crate::{App, Reply, lock, say};

/// What a match was built from, kept so that a correction takes no time. The key
/// says which version of the tracks and people it was.
pub type Cache = Mutex<HashMap<i64, ((u64, usize), Arc<Material>)>>;

#[derive(Serialize, TS)]
pub struct MatchState {
    /// Changes whenever the match does.
    #[ts(type = "number")]
    version: u64,
    /// Corrections that can be taken back.
    undoable: usize,
    /// The set and score as the video starts, which may go on from another video.
    starts: (u32, [u32; 2]),
    /// Left out if it is the version the screen already has.
    game: Option<Game>,
}

/// A video's rallies as the screen shows them: with the score counted through its
/// whole match, and the match's numbers for the teams.
fn shown(library: &Library, id: i64) -> Reply<((u32, [u32; 2]), Option<Game>)> {
    let Some(mut found) = group::one(library, id).map_err(say)? else {
        return Ok(((1, [0, 0]), None));
    };
    if let Some(game) = found.game.as_mut().filter(|_| found.part.turned) {
        group::turn(game);
    }
    Ok((found.starts, found.game))
}

fn court_confirmed(library: &Library, id: i64) -> Reply<bool> {
    Ok(library
        .court(id)
        .map_err(say)?
        .and_then(|text| serde_json::from_str::<CourtEntry>(&text).ok())
        .is_some_and(|e| e.confirmed))
}

#[tauri::command(async)]
pub fn game(handle: tauri::AppHandle, id: i64, have: u64) -> Reply<MatchState> {
    let app = handle.state::<App>();
    let library = lock(&app.library);
    let version = group::version(&library, id).map_err(say)?;
    let (starts, game) = if version == have {
        ((1, [0, 0]), None)
    } else {
        shown(&library, id)?
    };
    // Analysed by an earlier version, or before the court was marked. Tried once
    // each time the app runs, so that a failure isn't repeated for ever.
    if version == 0
        && library.get(id).map_err(say)?.job.state == State::Done
        && court_confirmed(&library, id)?
        && lock(&app.worked_out).insert(id)
    {
        drop(library);
        crate::people::work_out(handle.clone(), id);
        return Ok(MatchState {
            version,
            undoable: 0,
            starts,
            game: None,
        });
    }
    Ok(MatchState {
        version,
        undoable: versions::undoable(&library, id).map_err(say)?,
        starts,
        game,
    })
}

/// Matches put together by an older version of the app, or before their sound was
/// listened to, are put together again. The corrections stay.
pub fn catch_up(handle: &tauri::AppHandle) {
    let app = handle.state::<App>();
    let again = |library: &Library, id: i64| -> anyhow::Result<()> {
        // A video that has been moved, or can't be read, keeps what it has.
        let heard = saved_tracked(library, id)?.is_some() && hear(library, id).unwrap_or(false);
        // The app may have been closed between listening and putting together.
        let old = |library: &Library| {
            let game = saved_tracked(library, id)?;
            anyhow::Ok(game.is_some_and(|g| g.made < MADE || library.sound_is_newer(id)))
        };
        if !heard && !old(library)? {
            return Ok(());
        }
        let Some(found) = material_as_left(library, id)? else {
            return Ok(());
        };
        // The match may have been corrected, and so put together, meanwhile.
        if heard || old(library)? {
            lock(&app.matches).remove(&id);
            put_together(library, id, &found)?;
        }
        Ok(())
    };
    // Without the rally finder there would be no rallies at all.
    if !rally_model_path().exists() {
        return;
    }
    let Ok(library) = own_library(&app) else {
        return;
    };
    for entry in library.list().unwrap_or_default() {
        let id = entry.video.id;
        if entry.job.state != State::Done {
            continue;
        }
        // Lost as the computer went down: who is who is worked out again too.
        if library.lost(id).unwrap_or(false) {
            crate::people::work_out(handle.clone(), id);
        } else if let Err(e) = again(&library, id) {
            eprintln!("bringing match {id} up to date: {e:#}");
        }
    }
}

pub(crate) fn built_from(app: &App, library: &Library, id: i64) -> Reply<Arc<Material>> {
    let key = (
        library.identity_version(id),
        library.segments(id).map_err(say)?.len(),
    );
    if let Some((had, found)) = lock(&app.matches).get(&id)
        && *had == key
    {
        return Ok(found.clone());
    }
    let found = material_as_left(library, id)
        .map_err(say)?
        .ok_or("Mark the court first")?;
    let found = Arc::new(found);
    lock(&app.matches).insert(id, (key, found.clone()));
    Ok(found)
}

/// The match as the screen is to show it after a change.
fn state(library: &Library, id: i64) -> Reply<MatchState> {
    let (starts, game) = shown(library, id)?;
    Ok(MatchState {
        version: group::version(library, id).map_err(say)?,
        undoable: versions::undoable(library, id).map_err(say)?,
        starts,
        game,
    })
}

/// Records one correction and puts the match together again. A correction to the
/// analysis is kept with it; one to another version is kept as an adjustment of
/// that version.
#[tauri::command(async)]
pub fn game_edit(app: Shared<App>, id: i64, change: Edit) -> Reply<MatchState> {
    let library = own_library(&app)?;
    let change = match change {
        Edit::Rally { at_ms, served, won, void, why } if group::turned(&library, id).map_err(say)? => {
            Edit::Rally { at_ms, served: served.map(group::other), won: won.map(group::other), void, why }
        }
        change => change,
    };
    // Where the players stood in the match on screen, which is what was chosen from.
    let shown = versions::active(&library, id).map_err(say)?;
    let change = match &shown {
        Some(x) => remember_where(change, |t_ms, person| {
            x.players
                .iter()
                .filter(|p| p.id == Some(u32::from(person)) && (p.t_ms - t_ms).abs() <= 250)
                .min_by_key(|p| (p.t_ms - t_ms).abs())
                .and_then(|p| p.bbox)
        }),
        None => {
            let found = built_from(&app, &library, id)?;
            remember_where(change, |t_ms, person| {
                found
                    .players
                    .iter()
                    .filter(|p| p.person == person && (p.t_ms - t_ms).abs() <= 250)
                    .min_by_key(|p| (p.t_ms - t_ms).abs())
                    .map(|p| p.bbox)
            })
        }
    };
    // What the match is put together from is got first, so that nothing is
    // saved that can't then be shown: it needs a confirmed court.
    let found = if versions::goes_to_analysis(&library, id, &change).map_err(say)? {
        Some(built_from(&app, &library, id)?)
    } else {
        None
    };
    versions::correct(&library, id, &change).map_err(say)?;
    if let Some(found) = found {
        put_together(&library, id, &found).map_err(say)?;
    }
    state(&library, id)
}

#[tauri::command(async)]
pub fn game_undo(app: Shared<App>, id: i64) -> Reply<MatchState> {
    let library = own_library(&app)?;
    let found = if versions::takes_back_from_analysis(&library, id).map_err(say)? {
        Some(built_from(&app, &library, id)?)
    } else {
        None
    };
    versions::take_back(&library, id).map_err(say)?;
    if let Some(found) = found {
        put_together(&library, id, &found).map_err(say)?;
    }
    state(&library, id)
}

/// Where one player stood at one moment, for the replay.
#[derive(Serialize, TS)]
pub struct Spot {
    #[ts(type = "number")]
    t_ms: i64,
    person: u16,
    team: u8,
    /// Metres across and along the court.
    x: f32,
    y: f32,
    /// Not seen then: where they probably were.
    predicted: bool,
}

#[derive(Serialize, TS)]
pub struct Scene {
    net_m: f64,
    /// Where the camera stands, in metres across and along the court. The map and
    /// the 3D view are drawn from there, so that they match the picture.
    camera: [f64; 2],
    spots: Vec<Spot>,
    /// Whether to draw players moving from each spot to the next.
    glide: bool,
}

/// Where the players were through part of a match, ten times a second.
#[tauri::command(async)]
pub fn scene(app: Shared<App>, id: i64, from_ms: i64, to_ms: i64) -> Reply<Scene> {
    let library = own_library(&app)?;
    let mut scene = scene_in(&app, &library, id, from_ms, to_ms)?;
    if group::turned(&library, id).map_err(say)? {
        for spot in &mut scene.spots {
            spot.team = group::other(spot.team);
        }
    }
    Ok(scene)
}

/// The same with the teams numbered as the video has them.
fn scene_in(app: &App, library: &Library, id: i64, from_ms: i64, to_ms: i64) -> Reply<Scene> {
    let fill = versions::interpolating(library, id, "people").map_err(say)?;
    let moving = versions::moving(library, id).map_err(say)?;
    let keyed = versions::keyframes(library, id).map_err(say)?;
    let video = library.get(id).map_err(say)?.video;
    let aspect = video.height as f32 / video.width as f32;
    if let Some(x) = versions::active(library, id).map_err(say)? {
        let mut rows = std::borrow::Cow::Borrowed(&x.players);
        if fill {
            interpolate::player_rows(rows.to_mut(), aspect);
        }
        if !keyed.people.is_empty() {
            let camera = match versions::camera_of(&x, video.width.into(), video.height.into()) {
                Some(camera) => Some(camera),
                None => camera(library, id).map_err(say)?,
            };
            keyed.over_rows(rows.to_mut(), camera.as_ref());
        }
        let mut scene = scene_of(library, id, &x, &rows, from_ms, to_ms);
        if moving.0 || moving.1 {
            let team_of: HashMap<u32, u8> = x.people.iter().filter_map(|p| Some((p.id, p.team?))).collect();
            let near = rows.iter().filter(|p| around(p.t_ms, from_ms, to_ms));
            let seen = near.filter_map(|p| {
                let person = p.id?;
                Some((u16::try_from(person).unwrap_or(0), *team_of.get(&person)?, p.t_ms, p.at_m?))
            });
            place(&mut scene, seen, from_ms, to_ms, moving);
        }
        return Ok(scene);
    }
    let found = built_from(app, library, id)?;
    let mut players = std::borrow::Cow::Borrowed(&found.players);
    if fill {
        interpolate::players(players.to_mut(), aspect);
    }
    if !keyed.people.is_empty() {
        keyed.over_players(players.to_mut(), &found.camera);
    }
    let net_m = library
        .court(id)
        .map_err(say)?
        .and_then(|text| serde_json::from_str::<CourtEntry>(&text).ok())
        .map_or(2.43, |e| e.net_height);
    let start = players.partition_point(|p| p.t_ms < from_ms);
    let mut seen: HashMap<u16, i64> = HashMap::new();
    let spots = players[start..]
        .iter()
        .take_while(|p| p.t_ms <= to_ms)
        .filter_map(|p| {
            let team = *found.teams.get(&p.person)?;
            // One a tenth of a second each is as much as a replay shows.
            let tenth = p.t_ms / 100;
            (seen.insert(p.person, tenth) != Some(tenth)).then_some(Spot {
                t_ms: p.t_ms,
                person: p.person,
                team,
                x: p.at[0],
                y: p.at[1],
                predicted: false,
            })
        })
        .collect();
    let [x, y, _] = found.camera.position();
    let mut scene = Scene {
        net_m,
        camera: [x, y],
        spots,
        glide: false,
    };
    if moving.0 || moving.1 {
        let near = players.iter().filter(|p| around(p.t_ms, from_ms, to_ms));
        let seen = near.filter_map(|p| Some((p.person, *found.teams.get(&p.person)?, p.t_ms, p.at)));
        place(&mut scene, seen, from_ms, to_ms, moving);
    }
    Ok(scene)
}

/// Whether a sighting helps to place or guess at someone in a stretch.
fn around(t_ms: i64, from_ms: i64, to_ms: i64) -> bool {
    t_ms >= from_ms - motion::USUAL_MS - motion::AHEAD_MS && t_ms <= to_ms + motion::LINE_MS
}

/// Glides the players of a replay along their paths, and adds those who weren't
/// seen, as asked. `seen` is each sighting: person, team, time and place.
fn place(scene: &mut Scene, seen: impl Iterator<Item = (u16, u8, i64, [f32; 2])>, from_ms: i64, to_ms: i64, (smooth, predict): (bool, bool)) {
    let mut of: BTreeMap<(u16, u8), Vec<(i64, [f32; 2])>> = BTreeMap::new();
    for (person, team, t_ms, at) in seen {
        of.entry((person, team)).or_default().push((t_ms, at));
    }
    let paths: Vec<_> = of
        .into_iter()
        .map(|((person, team), rows)| {
            let path = motion::Path::new(rows);
            (person, team, if smooth { path.steadied() } else { path })
        })
        .collect();
    let placed = motion::over_court(&paths, from_ms.max(0), to_ms, predict);
    let spots = placed.into_iter().filter(|p| smooth || p.predicted).map(|p| Spot {
        t_ms: p.t_ms,
        person: p.person,
        team: p.team,
        x: p.at[0],
        y: p.at[1],
        predicted: p.predicted,
    });
    if smooth {
        scene.spots.clear();
    }
    scene.spots.extend(spots);
    scene.spots.sort_by_key(|s| (s.t_ms, s.person));
    scene.glide = smooth;
}

/// The replay of a file that was brought in: its players, where it puts them.
fn scene_of(library: &Library, id: i64, x: &versions::External, players: &[PlayerRow], from_ms: i64, to_ms: i64) -> Scene {
    let team_of: HashMap<u32, u8> = x.people.iter().filter_map(|p| Some((p.id, p.team?))).collect();
    let start = players.partition_point(|p| p.t_ms < from_ms);
    let mut seen: HashMap<u32, i64> = HashMap::new();
    let spots = players[start..]
        .iter()
        .take_while(|p| p.t_ms <= to_ms)
        .filter_map(|p| {
            let (person, at) = (p.id?, p.at_m?);
            let team = *team_of.get(&person)?;
            let tenth = p.t_ms / 100;
            (seen.insert(person, tenth) != Some(tenth)).then_some(Spot {
                t_ms: p.t_ms,
                person: u16::try_from(person).unwrap_or(0),
                team,
                x: at[0],
                y: at[1],
                predicted: false,
            })
        })
        .collect();
    let video = library.get(id).map(|e| e.video).ok();
    let camera = video
        .and_then(|v| versions::camera_of(x, f64::from(v.width), f64::from(v.height)))
        .or_else(|| camera(library, id).ok().flatten())
        .map_or([4.5, -10.0], |c| {
            let [cx, cy, _] = c.position();
            [cx, cy]
        });
    Scene {
        net_m: hall::net_height(library, id).unwrap_or(2.43),
        camera,
        spots,
        glide: false,
    }
}

/// The court as the camera sees it, to draw over the picture.
#[derive(Serialize, TS)]
pub struct CourtLines {
    /// Each line as points, in fractions of the picture.
    lines: Vec<Vec<[f32; 2]>>,
    /// Zone numbers, each with its place.
    zones: Vec<(u8, [f32; 2])>,
}

/// Each half's zones as its own team sees them, across and away from the net.
const ZONES: [(u8, f64, f64); 6] = [
    (4, 1.5, 1.5),
    (3, 4.5, 1.5),
    (2, 7.5, 1.5),
    (5, 1.5, 6.0),
    (6, 4.5, 6.0),
    (1, 7.5, 6.0),
];

/// The camera of the court in use: the confirmed one, or the one of the version
/// the court is read from, if that has one.
fn shown_camera(library: &Library, id: i64) -> Reply<Option<Camera>> {
    let own = camera(library, id).map_err(say)?;
    if versions::choices(library, id).map_err(say)?["court"] == versions::ANALYSED {
        return Ok(own);
    }
    let video = library.get(id).map_err(say)?.video;
    Ok(versions::active(library, id)
        .map_err(say)?
        .and_then(|x| versions::camera_of(&x, f64::from(video.width), f64::from(video.height)))
        .or(own))
}

/// Nothing until there is a court to draw.
#[tauri::command(async)]
pub fn court_lines(app: Shared<App>, id: i64) -> Reply<Option<CourtLines>> {
    let library = own_library(&app)?;
    let Some(camera) = shown_camera(&library, id)? else {
        return Ok(None);
    };
    let at = |x: f64, y: f64| {
        camera
            .project([x, y, 0.0])
            .map(|p| [(p[0] / camera.width) as f32, (p[1] / camera.height) as f32])
    };
    // In short pieces, so that the lens's bend shows.
    let line = |from: [f64; 2], to: [f64; 2]| {
        (0..=36)
            .filter_map(|i| {
                let t = f64::from(i) / 36.0;
                at(
                    from[0] + (to[0] - from[0]) * t,
                    from[1] + (to[1] - from[1]) * t,
                )
            })
            .collect::<Vec<_>>()
    };
    let mut lines: Vec<Vec<[f32; 2]>> = [0.0, 6.0, 9.0, 12.0, 18.0]
        .iter()
        .map(|&y| line([0.0, y], [9.0, y]))
        .collect();
    lines.extend([0.0, 9.0].iter().map(|&x| line([x, 0.0], [x, 18.0])));
    let zones = ZONES
        .iter()
        .flat_map(|&(zone, across, out)| {
            // The near half faces away from the camera and the far half towards it.
            [
                at(across, 9.0 - out).map(|p| (zone, p)),
                at(9.0 - across, 9.0 + out).map(|p| (zone, p)),
            ]
        })
        .flatten()
        .collect();
    Ok(Some(CourtLines { lines, zones }))
}

/// Notes where a chosen player stood, so that the choice survives people being
/// numbered differently later.
fn remember_where(mut change: Edit, stood: impl Fn(i64, u16) -> Option<[f32; 4]>) -> Edit {
    match &mut change {
        Edit::Touch {
            at_ms,
            person: Some(person),
            spot,
            ..
        } => *spot = stood(*at_ms, *person),
        Edit::NewTouch {
            t_ms, person, spot, ..
        } => *spot = stood(*t_ms, *person),
        _ => {}
    }
    change
}
