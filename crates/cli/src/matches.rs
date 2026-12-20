//! A match from the command line: its rallies and score, and how the winners
//! compare with ones confirmed by hand.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use vball_analyser::events::{material, work_out};
use vball_core::rules::Rules;
use vball_events::game::{Game, assemble};
use vball_events::rally::Span;
use vball_store::Library;

use crate::data::{self, Courts, Root};

/// The earlier project's rally times.
#[derive(Deserialize)]
struct Status {
    rallies: Vec<Timed>,
}

#[derive(Deserialize)]
struct Timed {
    start_time_s: f64,
    end_time_s: f64,
}

/// And its winners, "x" or "y".
#[derive(Deserialize)]
struct Scores {
    rallies: Vec<Winner>,
}

#[derive(Deserialize)]
struct Winner {
    rally_index: usize,
    set_index: usize,
    winner: Option<String>,
}

/// Which end served a rally, noted by watching the video.
#[derive(Deserialize)]
struct Seen {
    from_ms: i64,
    to_ms: i64,
    near: bool,
}

/// A video of `data/videos.toml` in a library, with its court set if the courts
/// file has one.
pub fn find(
    root: &Root,
    video: &str,
    library: &Path,
    courts: Option<PathBuf>,
) -> Result<(Library, i64)> {
    let listed = root
        .videos()?
        .into_iter()
        .find(|v| v.id == video)
        .with_context(|| format!("no video called {video} in data/videos.toml"))?;
    let library = Library::open(library)?;
    let wanted = std::path::absolute(&listed.path)?;
    let id = library
        .list()?
        .into_iter()
        .find(|e| Path::new(&e.video.path) == wanted)
        .with_context(|| format!("{} is not in this library", wanted.display()))?
        .video
        .id;
    let courts: Courts = data::read_or_default(&courts.unwrap_or_else(|| root.m0("courts.json")))?;
    if let Some(entry) = courts.get(video) {
        library.set_court(id, &serde_json::to_string(entry)?)?;
    }
    Ok((library, id))
}

pub fn run(
    root: &Root,
    video: &str,
    library: &Path,
    courts: Option<PathBuf>,
    winners: Option<PathBuf>,
    serves: Option<PathBuf>,
) -> Result<()> {
    let (library, id) = find(root, video, library, courts)?;
    let Some(game) = work_out(&library, id)? else {
        bail!("{video} has no confirmed court, or nothing analysed");
    };
    let clock = |ms: i64| format!("{}:{:04.1}", ms / 60_000, (ms % 60_000) as f64 / 1000.0);
    println!(" rally   from      to  set  served  won  sure  score  touches");
    for (n, r) in game.rallies.iter().enumerate() {
        println!(
            "{:6} {:>6} {:>7} {:4} {:7} {:4} {:5.2} {:3}-{:<3} {:3}",
            n + 1,
            clock(r.from_ms),
            clock(r.to_ms),
            r.set,
            r.served,
            r.won,
            r.won_sure,
            r.score[0],
            r.score[1],
            r.touches.len()
        );
    }

    flights(&game);

    if let Some(file) = serves {
        let seen: std::collections::BTreeMap<String, Vec<Seen>> = data::read(&file)?;
        let seen = seen
            .get(video)
            .with_context(|| format!("{} has nothing about {video}", file.display()))?;
        score_serves(&library, id, seen)?;
    }
    let Some(folder) = winners else {
        return Ok(());
    };
    let status: Status = data::read(&folder.join("game_status.json"))?;
    let scores: Scores = data::read(&folder.join("score_result.json"))?;
    let found = material(&library, id)?.context("nothing to compare")?;
    // Judge the serve decision alone, on the rallies as marked there.
    let spans: Vec<Span> = status
        .rallies
        .iter()
        .map(|r| Span {
            from_ms: (r.start_time_s * 1000.0) as i64,
            to_ms: (r.end_time_s * 1000.0) as i64,
            sure: 1.0,
        })
        .collect();
    let judged = assemble(&found.facts(&spans), &[], &Rules::default());
    // The winner of each rally is whoever served the next, in the same set.
    let mut pairs = Vec::new();
    for two in scores.rallies.windows(2) {
        let (a, b) = (&two[0], &two[1]);
        let (Some(winner), true) = (a.winner.as_deref(), a.set_index == b.set_index) else {
            continue;
        };
        if let Some(next) = judged.rallies.get(b.rally_index) {
            pairs.push((winner == "x", next.served));
        }
    }
    let agree = |x_is: u8| {
        pairs
            .iter()
            .filter(|&&(x, served)| served == if x { x_is } else { 3 - x_is })
            .count()
    };
    let right = agree(1).max(agree(2));
    let unknown = pairs.iter().filter(|p| p.1 == 0).count();
    println!(
        "rally winners from who served next, on the {} marked rallies with a known winner: {right} of {} right ({:.0}%), {unknown} unknown",
        pairs.len(),
        pairs.len(),
        100.0 * right as f64 / pairs.len().max(1) as f64
    );
    let ours = judged.rallies.last().map_or([0, 0], |r| r.score);
    let mut theirs = [0u32; 2];
    for r in &scores.rallies {
        match r.winner.as_deref() {
            Some("x") => theirs[0] += 1,
            Some("y") => theirs[1] += 1,
            _ => {}
        }
    }
    println!(
        "score after the last rally: {}-{} here, {}-{} by the confirmed winners",
        ours[0], ours[1], theirs[0], theirs[1]
    );
    Ok(())
}

/// How often the serving end is right, on the rallies as marked by hand.
fn score_serves(library: &Library, id: i64, seen: &[Seen]) -> Result<()> {
    let found = material(library, id)?.context("nothing to compare")?;
    let spans: Vec<Span> = seen
        .iter()
        .map(|s| Span {
            from_ms: s.from_ms,
            to_ms: s.to_ms,
            sure: 1.0,
        })
        .collect();
    let judged = assemble(&found.facts(&spans), &[], &Rules::default());
    let (mut alone, mut settled) = (0, 0);
    let mut wrong = Vec::new();
    for (n, (rally, truth)) in judged.rallies.iter().zip(seen).enumerate() {
        alone += usize::from((rally.near_serve >= 0.5) == truth.near);
        let near = rally.served != 0 && rally.near_team != 0 && rally.served == rally.near_team;
        if near == truth.near {
            settled += 1;
        } else {
            wrong.push(format!("{}({:.2})", n + 1, rally.near_serve));
        }
    }
    let share = |n: usize| 100.0 * n as f64 / seen.len().max(1) as f64;
    println!(
        "serving end on {} rallies marked by hand: {alone} right from each rally alone ({:.0}%), {settled} once the match is put together ({:.0}%)",
        seen.len(),
        share(alone),
        share(settled)
    );
    println!("wrong: {}", wrong.join(" "));
    // What a review would be asked about, and whether the mistakes are in it.
    for limit in [0.75, 0.85, 0.95] {
        let (mut asked, mut caught, mut missed) = (0, 0, 0);
        for (rally, truth) in judged.rallies.iter().zip(seen) {
            let doubtful = rally.near_serve.max(1.0 - rally.near_serve) < limit;
            let wrong = (rally.near_serve >= 0.5) != truth.near;
            asked += usize::from(doubtful);
            caught += usize::from(doubtful && wrong);
            missed += usize::from(!doubtful && wrong);
        }
        println!(
            "asking below {limit}: {asked} serves to check, holding {caught} mistakes and missing {missed}"
        );
    }
    Ok(())
}

/// How many touches got a flight, and what typical ones look like.
fn flights(game: &Game) {
    let touches: Vec<_> = game.rallies.iter().flat_map(|r| &r.touches).collect();
    let fitted: Vec<_> = touches.iter().filter_map(|t| t.flight).collect();
    let middle = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    println!(
        "flights fitted for {} of {} touches; typical height range {:.2} m wide, speed range {:.1} m/s",
        fitted.len(),
        touches.len(),
        middle(fitted.iter().map(|f| f.top_m.high - f.top_m.low).collect()),
        middle(
            fitted
                .iter()
                .map(|f| f.speed_mps.high - f.speed_mps.low)
                .collect()
        ),
    );
    let serves: Vec<_> = game
        .rallies
        .iter()
        .filter_map(|r| r.touches.first()?.flight)
        .collect();
    println!(
        "{} serves measured: middle speed {:.1} m/s, height at contact {:.2} m, over the net at {:.2} m",
        serves.len(),
        middle(serves.iter().map(|f| f.speed_mps.mid).collect()),
        middle(serves.iter().map(|f| f.contact_m.mid).collect()),
        middle(
            serves
                .iter()
                .filter_map(|f| f.net_m.map(|n| n.mid))
                .collect()
        ),
    );
}
