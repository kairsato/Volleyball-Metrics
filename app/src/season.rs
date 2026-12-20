//! Teams and rosters, figures over a season, naming a video's players, kept
//! moments, and backing the library up.

use std::path::PathBuf;

use serde::Serialize;
use tauri::State as Shared;
use ts_rs::TS;
use vball_analyser::highlight::{self, Options};
use vball_analyser::season::{self, Named, Season, Suggestions};
use vball_analyser::stats::export_to;
use vball_core::rules::Rules;
use vball_stats::Clip;
use vball_stats::coach::{Choices, Coach};
use vball_store::{Library, Mark, MatchInfo, RosterEntry, State, Team};

use crate::people::own_library;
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
    own_library(&app)?.save_team(&team).map_err(say)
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
        .map(|e| {
            Ok(Line {
                info: library.match_info(e.video.id).map_err(say)?,
                teams: season::team_names(&library, e.video.id).map_err(say)?,
                winner: library.match_winner(e.video.id).map_err(say)?,
            })
        })
        .collect()
}

#[tauri::command(async)]
pub fn set_match_winner(app: Shared<App>, id: i64, winner: Option<u8>) -> Reply<()> {
    own_library(&app)?.set_match_winner(id, winner).map_err(say)
}

#[derive(Serialize, TS)]
pub struct MatchPreview {
    /// The result from the score, independent of any result entered by hand.
    winner: Option<u8>,
    /// Start and end in ms. Empty slots keep the original rally numbers.
    rallies: Vec<Option<(i64, i64)>>,
}

/// Only read saved matches as their previews come into view. Leave the
/// players and touches out of the response and never start analysis here.
#[tauri::command(async)]
pub fn match_preview(app: Shared<App>, id: i64) -> Reply<MatchPreview> {
    let library = own_library(&app)?;
    let game = vball_analyser::events::saved(&library, id)
        .map_err(say)?
        .unwrap_or_default();
    let scores = game
        .rallies
        .iter()
        .filter(|r| !r.void)
        .map(|r| (r.set, r.score));
    Ok(MatchPreview {
        winner: Rules::default().match_winner(scores),
        rallies: game
            .rallies
            .iter()
            .map(|r| (!r.void).then_some((r.from_ms, r.to_ms)))
            .collect(),
    })
}

#[tauri::command(async)]
pub fn save_match_info(app: Shared<App>, info: MatchInfo) -> Reply<()> {
    let library = own_library(&app)?;
    library.save_match_info(&info).map_err(say)?;
    season::learn(&library, info.video).map_err(say)
}

/// What to fill in when naming a video's players, given the teams chosen so far.
#[tauri::command(async)]
pub fn suggest(app: Shared<App>, id: i64, teams: [Option<String>; 2]) -> Reply<Suggestions> {
    season::suggest(&own_library(&app)?, id, teams).map_err(say)
}

#[tauri::command(async)]
pub fn name_players(
    app: Shared<App>,
    info: MatchInfo,
    teams: [String; 2],
    names: Vec<Named>,
) -> Reply<()> {
    let mut library = own_library(&app)?;
    season::name_players(&mut library, &info, teams, &names).map_err(say)
}

#[tauri::command(async)]
pub fn season_report(app: Shared<App>, team: i64, season: Option<String>) -> Reply<Season> {
    let library = own_library(&app)?;
    season::season(&library, team, season.as_deref(), &mut lock(&app.seasons))
        .map(|s| s.0)
        .map_err(say)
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
pub fn marks(app: Shared<App>, video: Option<i64>) -> Reply<Vec<Mark>> {
    own_library(&app)?.marks(video).map_err(say)
}

#[tauri::command(async)]
pub fn save_mark(app: Shared<App>, mark: Mark) -> Reply<i64> {
    own_library(&app)?.save_mark(&mark).map_err(say)
}

#[tauri::command(async)]
pub fn remove_mark(app: Shared<App>, id: i64) -> Reply<()> {
    own_library(&app)?.remove_mark(id).map_err(say)
}

#[tauri::command(async)]
pub fn backup(app: Shared<App>, to: PathBuf) -> Reply<PathBuf> {
    own_library(&app)?.backup(&to).map_err(say)
}

/// Puts a backup in place of the library. The library as it was is kept in a
/// folder inside it, whose path is returned.
#[tauri::command(async)]
pub fn restore(app: Shared<App>, from: PathBuf) -> Reply<PathBuf> {
    let mut library = lock(&app.library);
    let dir = library.dir().to_path_buf();
    let busy = library
        .list()
        .map_err(say)?
        .iter()
        .any(|e| matches!(e.job.state, State::Running | State::Queued));
    if busy || !lock(&app.identifying).is_empty() {
        return Err("Wait for the analysis to finish, or pause it, first".into());
    }
    // Closed while the files are moved, by standing an empty library in for it.
    let aside = std::env::temp_dir().join(format!("vball-restoring-{}", std::process::id()));
    *library = Library::open(&aside).map_err(say)?;
    let kept = vball_store::season::restore(&from, &dir).map_err(say);
    *library = Library::open(&dir).map_err(say)?;
    let _ = std::fs::remove_dir_all(aside);
    // Nothing remembered about the old library's matches holds any more.
    lock(&app.matches).clear();
    lock(&app.worked_out).clear();
    *lock(&app.seasons) = season::Cache::default();
    kept
}

/// Writes chosen moments to a video file; returns whether faces were blurred.
#[tauri::command(async)]
pub fn highlights(
    app: Shared<App>,
    clips: Vec<Clip>,
    file: PathBuf,
    vertical: bool,
    overlays: bool,
) -> Reply<bool> {
    let library = own_library(&app)?;
    let options = Options {
        vertical,
        overlays,
        blur: false,
        models: app.folders().models,
    };
    highlight::make(&library, &clips, &file, &options).map_err(say)
}
