//! Statistics from the command line, from an analysed video or a DataVolley file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use vball_analyser::events::work_out;
use vball_analyser::season::{Cache, season as count};
use vball_analyser::stats::{export_to, of_video, seen};
use vball_stats::report::{Figure, Report, report};
use vball_stats::coach::Choices;
use vball_stats::{Record, dvw};

use crate::data::Root;

pub fn video(
    root: &Root,
    video: &str,
    library: &Path,
    courts: Option<PathBuf>,
    out: Option<PathBuf>,
) -> Result<()> {
    let (library, id) = crate::matches::find(root, video, library, courts)?;
    work_out(&library, id)?.context("no confirmed court, or nothing analysed")?;
    let (record, loads) = of_video(&library, id, &seen(&library, id)?, [1, 2])?
        .context("nothing has been worked out")?;
    print(&report(&record, &loads));
    if let Some(folder) = out {
        write(&record, &folder, &library.get(id)?.video.name)?;
    }
    Ok(())
}

pub fn season(library: &Path, team: &str) -> Result<()> {
    let library = vball_store::Library::open(library)?;
    let id = library
        .teams()?
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case(team))
        .with_context(|| format!("no team called {team}"))?
        .id;
    let mut cache = Cache::default();
    for pass in ["first", "again"] {
        let began = std::time::Instant::now();
        let (found, _) = count(&library, id, None, &mut cache)?;
        let sent = serde_json::to_vec(&found)?.len();
        println!("{pass}: {} KB to the screen", sent / 1024);
        println!(
            "{pass}: {} matches, {} rallies, {} players in {} ms",
            found.matches.len(),
            found.report.rallies,
            found.report.players.len(),
            began.elapsed().as_millis()
        );
    }
    Ok(())
}

/// What the app would say to a team, as text, with how long it took.
pub fn coach(library: &Path, team: &str) -> Result<()> {
    let library = vball_store::Library::open(library)?;
    let id = library
        .teams()?
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case(team))
        .with_context(|| format!("no team called {team}"))?
        .id;
    let began = std::time::Instant::now();
    let out = vball_analyser::season::coach(&library, id, None, &Choices::default(), &mut Cache::default())?;
    println!(
        "{} matches, {} rallies, worked out in {} ms",
        out.matches,
        out.rallies,
        began.elapsed().as_millis()
    );
    let name = |key: &u32| {
        out.players
            .iter()
            .find(|p| p.key == *key)
            .map_or("?", |p| p.name.as_str())
    };
    let names = |keys: &[u32]| keys.iter().map(name).collect::<Vec<_>>().join(", ");
    println!("\nWork on:");
    for a in &out.advice {
        println!("  [{:?}] {} | {} ({} clips)", a.strength, a.title, a.why, a.clips.len());
    }
    println!("\nPoints lost (yours, theirs):");
    for e in &out.endings {
        println!("  {:34} {:3} {:3}", e.how, e.ours.len(), e.theirs);
    }
    println!("\nPlayers (serve pass set attack block dig, as value/touches):");
    for p in out.players.iter() {
        let all = [p.serve, p.receive, p.set, p.attack, p.block, p.dig]
            .map(|s| format!("{:+.2}/{:<2}", s.value, s.n))
            .join(" ");
        println!("  {:10} {} {all}  {}", p.name, if p.playing { " " } else { "x" }, p.best_at);
    }
    if let Some(w) = &out.watched {
        println!("\nOrder watched ({} of {}): {}", w.fits, w.of, names(&w.order));
    }
    for s in &out.by_server {
        println!(
            "  {:10} at back right: side-out {}/{}, break {}/{}",
            name(&s.key),
            s.side_out.count,
            s.side_out.of,
            s.break_point.count,
            s.break_point.of
        );
    }
    for (label, l) in [("Suggested", &out.suggested), ("As played", &out.played)] {
        if let Some(l) = l {
            println!(
                "{label}: {} (win {:.1}%; receiving first, {} at back right)",
                names(&l.order),
                l.win * 100.0,
                name(&l.order[l.receiving as usize])
            );
        }
    }
    println!("holds: {:?} {}", out.holds, out.note);
    Ok(())
}

pub fn file(path: &Path) -> Result<()> {
    let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let (record, teams) = dvw::read(&text)?;
    println!("Team 1: {}, team 2: {}", teams[0], teams[1]);
    print(&report(&record, &HashMap::new()));
    Ok(())
}

fn write(record: &Record, folder: &Path, video: &str) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    for name in ["touches.csv", "touches.parquet", "match.dvw"] {
        export_to(record, &folder.join(name), video, ["Team 1", "Team 2"])?;
    }
    println!("written to {}", folder.display());
    Ok(())
}

fn print(r: &Report) {
    let show = |f: &Figure| match f.value {
        Some(v) if f.of > 0 => format!("{:3.0}% ({}/{})", v * 100.0, f.count, f.of),
        _ => "   -".to_string(),
    };
    println!(
        "{} rallies ({} worth checking), {} touches ({} with nobody's name)",
        r.rallies, r.doubtful, r.touches, r.unattributed
    );
    for t in &r.teams {
        println!("\nTeam {}", t.team);
        println!("  points won      {}", show(&t.points));
        println!("  side-out        {}", show(&t.side_out));
        println!("  first ball      {}", show(&t.first_ball));
        println!("  break point     {}", show(&t.break_point));
        println!(
            "  serves          {}, aces {}, errors {}",
            t.serving.total, t.serving.aces.count, t.serving.errors.count
        );
        println!(
            "  pass rating     {} from {}",
            number(t.pass.value),
            t.pass.of
        );
        println!(
            "  attacks         {}, kills {}, errors {}, blocked {}, efficiency {}",
            t.attacking.attempts,
            t.attacking.kills.count,
            t.attacking.errors.count,
            t.attacking.blocked.count,
            number(t.attacking.efficiency.value)
        );
        println!("  digs kept       {}", show(&t.digs));
    }
    println!("\nPlayers");
    for p in &r.players {
        let jumps: u32 = p.load.iter().map(|l| l.jumps).sum();
        // Nothing is known of how a player moved when the touches came from a file.
        let moved = if p.load.is_empty() {
            "-".into()
        } else {
            format!("{:.0} m", p.load.iter().map(|l| l.distance_m).sum::<f32>())
        };
        println!(
            "  {:10} team {}  touches {:3}  attacks {:3}  added {:5.2}  jumps {:3}  moved {:>7}",
            p.name,
            p.team,
            p.touches,
            p.attacking.attempts,
            p.points_added.value.unwrap_or(0.0),
            jumps,
            moved
        );
    }
    println!("\nFindings");
    if r.insights.is_empty() {
        println!("  none that the numbers are enough for");
    }
    for i in &r.insights {
        println!("  team {}: {}", i.team, i.text);
    }
}

/// A figure to two places, or a dash when nothing went into it.
fn number(value: Option<f32>) -> String {
    value.map_or("-".into(), |v| format!("{v:.2}"))
}
