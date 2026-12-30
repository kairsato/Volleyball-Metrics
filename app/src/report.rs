//! The match report, and writing its touches to files.

use std::path::PathBuf;

use serde::Serialize;
use tauri::State as Shared;
use ts_rs::TS;
use vball_analyser::external;
use vball_analyser::keyframes::{Key, Keyframes};
use vball_analyser::versions::{self, StepInfo, VersionInfo};
use vball_analyser::season::{ignored, team_names};
use vball_analyser::stats::{export_to, report_of};
use vball_stats::report::Report;

use crate::people::own_library;
use crate::{App, Reply, say};

#[derive(Serialize, TS)]
pub struct ReportState {
    /// Changes when the report would.
    version: String,
    /// Left out if it is the version the screen already has, or there is
    /// nothing to report yet.
    report: Option<Report>,
    /// What teams 1 and 2 are called.
    teams: [String; 2],
}

#[tauri::command(async)]
pub fn report(app: Shared<App>, id: i64, have: String) -> Reply<ReportState> {
    let library = own_library(&app)?;
    // Of the whole match, if the video is one of several.
    let parts = library.parts(id).map_err(say)?;
    let teams = team_names(&library, parts[0].video).map_err(say)?;
    // Ignoring a team changes the report too.
    let ignored = ignored(&library, parts[0].video).map_err(say)?;
    let made: Vec<_> = parts.iter().map(|p| (p, library.game_version(p.video), library.identity_version(p.video))).collect();
    let version = format!("{made:?}-{}-{}-{ignored:?}", teams[0], teams[1]);
    let report = if version == have {
        None
    } else {
        report_of(&library, id).map_err(say)?.map(|r| r.1)
    };
    Ok(ReportState {
        version,
        report,
        teams,
    })
}

/// Writes what we found in the video (court, people, ball, rallies, actions) as
/// the shared JSON file, for another tool to read or to compare with.
#[tauri::command(async)]
pub fn export_external(app: Shared<App>, id: i64, file: PathBuf) -> Reply<()> {
    let library = own_library(&app)?;
    // The version in use, so that what is saved is what the screens show.
    let found = match versions::active(&library, id).map_err(say)? {
        Some(x) => x.without_struck_out(),
        None => external::export(&library, id).map_err(say)?,
    };
    let found = versions::with_keyframes(&library, id, found).map_err(say)?;
    let out = std::fs::File::create(&file).map_err(say)?;
    serde_json::to_writer(std::io::BufWriter::new(out), &found).map_err(say)
}

/// The shared JSON format, as the structure to follow.
#[tauri::command]
pub fn external_structure() -> &'static str {
    external::structure()
}

/// Brings another tool's file in and says what it holds and how it compares
/// with what we found. A file with a mistake in it is refused with the reason.
#[tauri::command(async)]
pub fn import_external(app: Shared<App>, id: i64, file: PathBuf) -> Reply<String> {
    let library = own_library(&app)?;
    let text = std::fs::read_to_string(&file).map_err(say)?;
    let label = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(external::import(&library, id, &text, true, &label).map_err(say)?.text)
}

/// The versions of a video: the analysis done here, and files brought in.
#[tauri::command(async)]
pub fn versions(app: Shared<App>, id: i64) -> Reply<Vec<VersionInfo>> {
    versions::list(&own_library(&app)?, id).map_err(say)
}

/// Chooses the version the match, people and statistics are read from.
#[tauri::command(async)]
pub fn select_version(app: Shared<App>, id: i64, version: String) -> Reply<()> {
    versions::activate(&own_library(&app)?, id, &version).map_err(say)
}

/// The steps of the pipeline and the version each comes from.
#[tauri::command(async)]
pub fn version_steps(app: Shared<App>, id: i64) -> Reply<Vec<StepInfo>> {
    versions::steps(&own_library(&app)?, id).map_err(say)
}

/// Chooses the version one step is read from.
#[tauri::command(async)]
pub fn choose_step(app: Shared<App>, id: i64, step: String, version: String) -> Reply<()> {
    versions::choose_step(&own_library(&app)?, id, &step, &version).map_err(say)
}

/// The keyframes in use, for the ball and for each player by number.
#[tauri::command(async)]
pub fn keyframes(app: Shared<App>, id: i64) -> Reply<Keyframes> {
    versions::keyframes(&own_library(&app)?, id).map_err(say)
}

/// Sets a keyframe: where the ball is, or with a person their box.
#[tauri::command(async)]
pub fn set_keyframe(app: Shared<App>, id: i64, person: Option<u16>, key: Key) -> Reply<()> {
    versions::set_key(&own_library(&app)?, id, person, key).map_err(say)
}

/// Removes the keyframe at a picture, or with no time all of them.
#[tauri::command(async)]
pub fn remove_keyframe(app: Shared<App>, id: i64, person: Option<u16>, t_ms: Option<i64>) -> Reply<()> {
    versions::remove_key(&own_library(&app)?, id, person, t_ms).map_err(say)
}

/// Turns filling in between sightings on or off for one step.
#[tauri::command(async)]
pub fn set_interpolation(app: Shared<App>, id: i64, step: String, on: bool) -> Reply<()> {
    versions::set_interpolation(&own_library(&app)?, id, &step, on).map_err(say)
}

/// Turns smoothing or predicting of where players are on or off.
#[tauri::command(async)]
pub fn set_moving(app: Shared<App>, id: i64, what: String, on: bool) -> Reply<()> {
    versions::set_moving(&own_library(&app)?, id, &what, on).map_err(say)
}

/// Deletes a version that was brought in.
#[tauri::command(async)]
pub fn remove_version(app: Shared<App>, id: i64, version: String) -> Reply<()> {
    versions::remove(&own_library(&app)?, id, &version).map_err(say)
}

/// Writes the match's touches to the file the user chose. Times in a match of
/// several videos are as if they were played one after another.
#[tauri::command(async)]
pub fn export_stats(app: Shared<App>, id: i64, file: PathBuf) -> Reply<()> {
    let library = own_library(&app)?;
    let (mut record, _) = report_of(&library, id)
        .map_err(say)?
        .ok_or("Nothing to export yet")?;
    let parts = library.parts(id).map_err(say)?;
    let mut names = Vec::new();
    let mut start = 0;
    for part in &parts {
        let video = library.get(part.video).map_err(say)?.video;
        for act in &mut record.acts {
            if record.rallies[act.rally as usize].video == part.video {
                act.t_ms += start;
            }
        }
        for rally in record.rallies.iter_mut().filter(|r| r.video == part.video) {
            rally.from_ms += start;
            rally.to_ms += start;
        }
        start += (video.duration_s * 1000.0).round() as i64;
        names.push(video.name);
    }
    let teams = team_names(&library, parts[0].video).map_err(say)?;
    export_to(&record, &file, &names.join(" + "), [&teams[0], &teams[1]]).map_err(say)
}
