//! The statistics of analysed videos.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Result, bail};
use vball_stats::Member;
use vball_stats::Record;
use vball_stats::acts::{Seen, record};
use vball_stats::load::{Load, defence, loads};
use vball_stats::report::{Report, report};
use vball_stats::{dvw, export};
use vball_store::Library;

use crate::events::{players, saved};
use crate::identify::{active_summary, camera};

/// One video's record, and how each player moved.
pub type Played = (Record, HashMap<u32, Vec<Load>>);

/// Everyone playing in a video, under their numbers there. A season gives them
/// keys of its own.
pub fn seen(library: &Library, id: i64) -> Result<Vec<Seen>> {
    Ok(active_summary(library, id)?
        .map(|s| {
            s.people
                .iter()
                .filter(|p| p.player && p.team != 0)
                .map(|p| Seen {
                    local: p.id,
                    member: Member {
                        key: u32::from(p.id),
                        name: p.name.clone().unwrap_or_else(|| format!("#{}", p.id)),
                        team: p.team,
                    },
                })
                .collect()
        })
        .unwrap_or_default())
}

/// One video's record and how its players moved. `teams` says what its sides 1
/// and 2 are to be known as. `None` until its rallies are worked out.
pub fn of_video(
    library: &Library,
    id: i64,
    seen: &[Seen],
    teams: [u8; 2],
) -> Result<Option<Played>> {
    let Some(game) = saved(library, id)? else {
        return Ok(None);
    };
    let mut found = record(id, &game, seen, teams);
    // Practice keeps no score.
    if library.match_info(id)?.practice {
        for rally in &mut found.rallies {
            rally.won = 0;
            rally.score = [0, 0];
        }
    }
    let key: HashMap<u16, u32> = seen.iter().map(|s| (s.local, s.member.key)).collect();
    let moved = match camera(library, id)? {
        Some(camera) => loads(&found.rallies, &players(library, id, &camera)?, &key),
        None => HashMap::new(),
    };
    Ok(Some((found, moved)))
}

/// One analysed video's report. `None` until its rallies are worked out.
pub fn report_of(library: &Library, id: i64) -> Result<Option<(Record, Report)>> {
    let seen = seen(library, id)?;
    let Some((found, moved)) = of_video(library, id, &seen, [1, 2])? else {
        return Ok(None);
    };
    let mut out = report(&found, &moved);
    if let Some(camera) = camera(library, id)? {
        let key: HashMap<u16, &Member> = seen.iter().map(|s| (s.local, &s.member)).collect();
        out.defence = defence(&found, &players(library, id, &camera)?, &key);
    }
    // A side whose players aren't of interest keeps its team figures, which the
    // other's are read against, and loses everything said of its players.
    let ignored = library.match_info(id)?.ignored;
    let wanted = |team: u8| !(1..=2).contains(&team) || !ignored[usize::from(team - 1)];
    out.players.retain(|p| wanted(p.team));
    out.defence.retain(|s| wanted(s.team));
    out.insights.retain(|i| wanted(i.team));
    Ok(Some((found, out)))
}

/// Writes a record to `file`, as its extension asks: a table of touches (`csv`
/// or `parquet`) or a DataVolley file (`dvw`). `video` is the video's name and
/// `teams` what its two sides are called.
pub fn export_to(record: &Record, file: &Path, video: &str, teams: [&str; 2]) -> Result<()> {
    let kind = file.extension().and_then(|e| e.to_str()).unwrap_or("");
    let bytes = match kind.to_ascii_lowercase().as_str() {
        "csv" => export::csv(record).into_bytes(),
        "parquet" => export::parquet(record)?,
        "dvw" => dvw::write(record, teams, video).into_bytes(),
        _ => bail!("the file's name should end in .csv, .parquet or .dvw"),
    };
    std::fs::write(file, bytes)?;
    Ok(())
}
