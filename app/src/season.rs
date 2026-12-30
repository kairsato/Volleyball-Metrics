//! Teams and rosters, figures over a season, naming a video's players, and
//! backing the library up.

use std::path::PathBuf;

use serde::Serialize;
use tauri::State as Shared;
use ts_rs::TS;
use vball_analyser::career::{self, Career, Player, Players};
use vball_analyser::group::{self, Draft};
use vball_analyser::recognise;
use vball_analyser::season::{self, Named, Season, Suggestions};
use vball_analyser::stats::export_to;
use vball_core::rules::Standing;
use vball_stats::coach::{Choices, Coach};
use vball_store::{Library, MatchInfo, Part, RosterEntry, State, Team};

use crate::people::own_library;
use crate::technique::Reading;
use crate::{App, Reply, lock, say};

#[tauri::command(async)]
pub fn teams(app: Shared<App>) -> Reply<Vec<Team>> {
    own_library(&app)?.teams().map_err(say)
}

#[tauri::command(async)]
pub fn add_team(app: Shared<App>, name: String) -> Reply<i64> {
    own_library(&app)?.team_named(&name).map_err(say)
}

#[tauri::command(async)]
pub fn save_team(app: Shared<App>, team: Team) -> Reply<()> {
    let library = own_library(&app)?;
    library.save_team(&team).map_err(say)?;
    // Nothing measured of the faces of a team under 18 is kept.
    for video in library.list().map_err(say)? {
        recognise::tidy(&library, video.video.id).map_err(say)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn remove_team(app: Shared<App>, id: i64) -> Reply<()> {
    own_library(&app)?.remove_team(id).map_err(say)
}

#[tauri::command(async)]
pub fn roster(app: Shared<App>, team: i64) -> Reply<Vec<RosterEntry>> {
    own_library(&app)?.roster(team).map_err(say)
}

#[tauri::command(async)]
pub fn save_player(app: Shared<App>, player: RosterEntry) -> Reply<i64> {
    own_library(&app)?.save_player(&player).map_err(say)
}

/// Adds the players in a saved or pasted table; returns how many.
#[tauri::command(async)]
pub fn import_roster(app: Shared<App>, team: i64, season: String, text: String) -> Reply<u32> {
    let library = own_library(&app)?;
    let players = season::parse_roster(&text, team, &season).map_err(say)?;
    for player in &players {
        library.save_player(player).map_err(say)?;
    }
    Ok(players.len() as u32)
}

/// A roster file the user chose, as text to import.
#[tauri::command(async)]
pub fn read_table(file: PathBuf) -> Reply<String> {
    let size = std::fs::metadata(&file).map_err(say)?.len();
    if size > 1 << 20 {
        return Err("That file is too big to be a roster".into());
    }
    Ok(String::from_utf8_lossy(&std::fs::read(file).map_err(say)?).into_owned())
}

/// Deletes a player, with the names given to them and how they looked.
#[tauri::command(async)]
pub fn forget_player(app: Shared<App>, id: i64) -> Reply<()> {
    let mut library = own_library(&app)?;
    season::forget(&mut library, id).map_err(say)
}

#[derive(Serialize, TS)]
pub struct Line {
    info: MatchInfo,
    /// What the two sides are called.
    teams: [String; 2],
    /// Team 1 or 2 if a result was entered by hand.
    winner: Option<u8>,
}

/// Every video's teams and date, for arranging the library.
#[tauri::command(async)]
pub fn match_lines(app: Shared<App>) -> Reply<Vec<Line>> {
    let library = own_library(&app)?;
    library
        .list()
        .map_err(say)?
        .into_iter()
        .map(|e| line(&library, library.match_info(e.video.id).map_err(say)?))
        .collect()
}

/// A video's teams and result, numbered as those of the match it is part of.
fn line(library: &Library, mut info: MatchInfo) -> Reply<Line> {
    let turned = group::turned(library, info.video).map_err(say)?;
    let teams = season::team_names(library, info.video).map_err(say)?;
    let winner = library.match_winner(info.video).map_err(say)?;
    if turned {
        turn(&mut info);
    }
    Ok(Line {
        info,
        teams: group::pair(teams, turned),
        winner: winner.map(|w| if turned { group::other(w) } else { w }),
    })
}

/// Goes between a video's own numbers for its teams and those of its match.
fn turn(info: &mut MatchInfo) {
    std::mem::swap(&mut info.team1, &mut info.team2);
    info.ignored.reverse();
}

/// One video's teams and date. Unlike in `match_lines`, a team that isn't known
/// is ignored here without having been ticked: telling reads the video's tracks.
#[tauri::command(async)]
pub fn match_line(app: Shared<App>, id: i64) -> Reply<Line> {
    let library = own_library(&app)?;
    let mut info = library.match_info(id).map_err(say)?;
    info.ignored = season::ignored(&library, id).map_err(say)?;
    line(&library, info)
}

#[tauri::command(async)]
pub fn set_match_winner(app: Shared<App>, id: i64, winner: Option<u8>) -> Reply<()> {
    let library = own_library(&app)?;
    let turned = group::turned(&library, id).map_err(say)?;
    library.set_match_winner(id, winner.map(|w| if turned { group::other(w) } else { w })).map_err(say)
}

#[derive(Serialize, TS)]
pub struct MatchPreview {
    /// Who was ahead at the end by the score, whatever was entered by hand.
    winner: Option<u8>,
    /// Whether a few points counted wrongly would leave the same winner.
    sure: bool,
    /// Points of teams 1 and 2 in each set.
    sets: Vec<[u32; 2]>,
    /// Start and end in ms, in this video. Empty slots keep the original rally numbers.
    rallies: Vec<Option<(i64, i64)>>,
}

/// Only read saved matches as their previews come into view. Leave the
/// players and touches out of the response and never start analysis here.
#[tauri::command(async)]
pub fn match_preview(app: Shared<App>, id: i64) -> Reply<MatchPreview> {
    let library = own_library(&app)?;
    let counted = group::count(&library, &library.parts(id).map_err(say)?).map_err(say)?;
    let Standing { sets, winner, sure } = group::standing(&counted);
    let game = counted.into_iter().find(|c| c.part.video == id).and_then(|c| c.game).unwrap_or_default();
    Ok(MatchPreview {
        winner,
        sure,
        sets,
        rallies: game
            .rallies
            .iter()
            .map(|r| (!r.void).then_some((r.from_ms, r.to_ms)))
            .collect(),
    })
}

#[tauri::command(async)]
pub fn save_match_info(app: Shared<App>, mut info: MatchInfo) -> Reply<()> {
    let library = own_library(&app)?;
    if group::turned(&library, info.video).map_err(say)? {
        turn(&mut info);
    }
    library.save_match_info(&info).map_err(say)?;
    season::learn(&library, info.video).map_err(say)
}

/// When each video was filmed, as far as its file says, in ms since 1970.
#[tauri::command(async)]
pub fn filmed(app: Shared<App>, ids: Vec<i64>) -> Reply<Vec<Option<f64>>> {
    let library = own_library(&app)?;
    ids.into_iter()
        .map(|id| {
            let path = library.get(id).map_err(say)?.video.path;
            // One that has been moved, or can't be read, has nothing to say.
            Ok(vball_media::filmed(path.as_ref()).ok().flatten().map(|ms| ms as f64))
        })
        .collect()
}

/// What some videos would come to as one match, in this order. Nothing is saved.
#[tauri::command(async)]
pub fn draft_group(app: Shared<App>, parts: Vec<Part>) -> Reply<Draft> {
    group::draft(&own_library(&app)?, &parts).map_err(say)
}

/// Makes one match of some videos, in this order.
#[tauri::command(async)]
pub fn save_group(app: Shared<App>, parts: Vec<Part>) -> Reply<i64> {
    group::save(&mut own_library(&app)?, &parts).map_err(say)
}

/// Makes the videos of a group matches of their own again.
#[tauri::command(async)]
pub fn ungroup(app: Shared<App>, group: i64) -> Reply<()> {
    own_library(&app)?.ungroup(group).map_err(say)
}

/// What to fill in when naming a video's players, given the teams chosen so far.
#[tauri::command(async)]
pub fn suggest(app: Shared<App>, id: i64, teams: [Option<String>; 2]) -> Reply<Suggestions> {
    let library = own_library(&app)?;
    let turned = group::turned(&library, id).map_err(say)?;
    let mut found = season::suggest(&library, id, group::pair(teams, turned)).map_err(say)?;
    found.teams = group::pair(found.teams, turned);
    found.ignored = group::pair(found.ignored, turned);
    Ok(found)
}

/// Has the players of this match measured, and those of every match with names
/// in it, wherever that hasn't been done; guesses come from these. Says how far
/// that has got. Asked again and again while the Teams panel is open, `begin`
/// only the first time and when teams change.
#[tauri::command(async)]
pub fn look_at_players(app: Shared<App>, id: i64, begin: bool) -> Reply<Reading> {
    if begin {
        let library = own_library(&app)?;
        let models = app.folders().models;
        if recognise::available(&models) {
            // This match first, as it is the one being looked at.
            let others = library.list().map_err(say)?.into_iter().map(|v| v.video.id).filter(|&v| v != id);
            for video in std::iter::once(id).chain(others) {
                let done = library.get(video).is_ok_and(|e| e.job.state == State::Done);
                // Trouble with one match is no reason to leave out the rest.
                if done && recognise::unread(&library, video, &models).unwrap_or(false) {
                    lock(&app.players).want(video);
                }
            }
        }
    }
    Ok(lock(&app.players).progress())
}

#[tauri::command(async)]
pub fn name_players(
    app: Shared<App>,
    mut info: MatchInfo,
    teams: [String; 2],
    names: Vec<Named>,
) -> Reply<()> {
    let mut library = own_library(&app)?;
    let turned = group::turned(&library, info.video).map_err(say)?;
    if turned {
        turn(&mut info);
    }
    season::name_players(&mut library, &info, group::pair(teams, turned), &names).map_err(say)
}

#[tauri::command(async)]
pub fn season_report(app: Shared<App>, team: i64, season: Option<String>) -> Reply<Season> {
    let library = own_library(&app)?;
    season::season(&library, team, season.as_deref(), &mut lock(&app.seasons))
        .map(|s| s.0)
        .map_err(say)
}

/// Everyone on a roster, each once however many teams they are on, without
/// their figures.
#[tauri::command(async)]
pub fn people_known(app: Shared<App>) -> Reply<Vec<Player>> {
    career::people(&own_library(&app)?).map_err(say)
}

/// Every player with their figures over all their teams, or those of one team
/// with their figures for it.
#[tauri::command(async)]
pub fn players(app: Shared<App>, team: Option<i64>) -> Reply<Players> {
    career::players(&own_library(&app)?, team, &mut lock(&app.seasons)).map_err(say)
}

/// One player over all their teams, or for one of them.
#[tauri::command(async)]
pub fn career(app: Shared<App>, key: u32, team: Option<i64>) -> Reply<Option<Career>> {
    career::career(&own_library(&app)?, key, team, &mut lock(&app.seasons)).map_err(say)
}

#[tauri::command(async)]
pub fn coach(
    app: Shared<App>,
    team: i64,
    season: Option<String>,
    choices: Choices,
) -> Reply<Coach> {
    let library = own_library(&app)?;
    season::coach(&library, team, season.as_deref(), &choices, &mut lock(&app.seasons)).map_err(say)
}

#[tauri::command(async)]
pub fn export_season(
    app: Shared<App>,
    team: i64,
    season: Option<String>,
    file: PathBuf,
) -> Reply<()> {
    let library = own_library(&app)?;
    let (found, record) =
        season::season(&library, team, season.as_deref(), &mut lock(&app.seasons)).map_err(say)?;
    export_to(
        &record,
        &file,
        &found.team.name,
        [&found.team.name, "Opponents"],
    )
    .map_err(say)
}

#[tauri::command(async)]
pub fn backup(app: Shared<App>, to: PathBuf) -> Reply<PathBuf> {
    own_library(&app)?.backup(&to).map_err(say)
}

/// Puts a backup in place of the library. The library as it was is kept in a
/// folder inside it, whose path is returned.
#[tauri::command(async)]
pub fn restore(app: Shared<App>, from: PathBuf) -> Reply<PathBuf> {
    // Held throughout, and taken before the library, as a search takes them.
    let mut courts = lock(&app.courts);
    let mut library = lock(&app.library);
    let dir = library.dir().to_path_buf();
    let busy = library
        .list()
        .map_err(say)?
        .iter()
        .any(|e| matches!(e.job.state, State::Running | State::Queued));
    if busy || courts.busy() || !lock(&app.identifying).is_empty() {
        return Err("Wait for the analysis to finish, or pause it, first".into());
    }
    if app.exporter.running() {
        return Err("Wait for the export to finish, or stop it, first".into());
    }
    // These have files of the library open, which then couldn't be moved.
    lock(&app.reader).clear();
    lock(&app.players).clear();
    lock(&app.builder).clear();
    // Closed while the files are moved, by standing an empty library in for it.
    let aside = std::env::temp_dir().join(format!("vball-restoring-{}", std::process::id()));
    *library = Library::open(&aside).map_err(say)?;
    let kept = vball_store::season::restore(&from, &dir).map_err(say);
    *library = Library::open(&dir).map_err(say)?;
    let _ = std::fs::remove_dir_all(aside);
    // Nothing remembered about the old library's matches holds any more.
    lock(&app.matches).clear();
    lock(&app.worked_out).clear();
    courts.clear();
    *lock(&app.seasons) = season::Cache::default();
    kept
}
