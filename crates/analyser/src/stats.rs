//! The statistics of analysed videos.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Result, bail};
use vball_events::game::Game;
use vball_stats::Member;
use vball_stats::Record;
use vball_stats::acts::{Seen, record};
use vball_stats::load::{Load, Stand, by_set, defence, loads};
use vball_stats::report::{Report, report};
use vball_stats::{dvw, export};
use vball_store::Library;

use crate::events::{players, saved};
use crate::group::{self, Counted, count, pair};
use crate::identify::{active_summary, camera};
use crate::season::ignored;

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
    saved(library, id)?.map(|game| of_game(library, id, &game, seen, teams)).transpose()
}

fn of_game(library: &Library, id: i64, game: &Game, seen: &[Seen], teams: [u8; 2]) -> Result<Played> {
    let mut found = record(id, game, seen, teams);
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
    Ok((found, moved))
}

/// A match with all its videos put together.
pub struct Whole {
    pub record: Record,
    pub loads: HashMap<u32, Vec<Load>>,
    /// Where everyone stood to defend.
    pub stands: Vec<Stand>,
}

/// Adds the videos of a match up as the one match they are. `seen` is who plays in
/// each, with the same key for the same player. `teams` says what the match's
/// sides 1 and 2 are to be known as. `None` until some rallies are worked out.
pub fn whole(library: &Library, videos: &[Counted], seen: &[Vec<Seen>], teams: [u8; 2]) -> Result<Option<Whole>> {
    let mut out = None::<Whole>;
    for (video, seen) in videos.iter().zip(seen) {
        let Some(game) = &video.game else { continue };
        let id = video.part.video;
        let (mut record, loads) = of_game(library, id, game, seen, pair(teams, video.part.turned))?;
        for rally in &mut record.rallies {
            rally.game = videos[0].part.video;
        }
        let stands = match camera(library, id)? {
            Some(camera) => {
                let key: HashMap<u16, &Member> = seen.iter().map(|s| (s.local, &s.member)).collect();
                defence(&record, &players(library, id, &camera)?, &key)
            }
            None => Vec::new(),
        };
        match &mut out {
            None => out = Some(Whole { record, loads, stands }),
            Some(all) => {
                all.record.append(record);
                for (key, lines) in loads {
                    all.loads.entry(key).or_default().extend(lines);
                }
                all.stands.extend(stands);
            }
        }
    }
    if let Some(all) = out.as_mut().filter(|_| videos.len() > 1) {
        // What a touch was worth is read from every rally of the match.
        all.record.value_touches();
        for lines in all.loads.values_mut() {
            *lines = by_set(std::mem::take(lines));
        }
    }
    Ok(out)
}

/// The report of the match a video shows, over all its videos. `None` until some
/// rallies are worked out. Its teams are numbered as the match's.
pub fn report_of(library: &Library, id: i64) -> Result<Option<(Record, Report)>> {
    let parts = library.parts(id)?;
    let people = group::seen(library, &parts)?;
    let Some(Whole { record: found, loads: moved, stands }) = whole(library, &count(library, &parts)?, &people, [1, 2])? else {
        return Ok(None);
    };
    let mut out = report(&found, &moved);
    out.defence = stands;
    // A side whose players aren't of interest keeps its team figures, which the
    // other's are read against, and loses everything said of its players.
    let ignored = ignored(library, parts[0].video)?;
    let wanted = |team: u8| !(1..=2).contains(&team) || !ignored[usize::from(team - 1)];
    out.players.retain(|p| wanted(p.team));
    out.defence.retain(|s| wanted(s.team));
    out.insights.retain(|i| wanted(i.team));
    for team in out.teams.iter_mut().filter(|t| !wanted(t.team)) {
        team.tips.clear();
    }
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
