//! `vball technique`: read the pose around each touch and say what it shows.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use vball_analyser::technique::{extract, report};
use vball_stats::technique::Verdict;
use vball_store::Library;
use vball_vision::runtime::Device;

/// A video by its number in the library, or by part of its file name.
pub fn find(library: &Library, video: &str) -> Result<i64> {
    if let Ok(id) = video.parse() {
        return Ok(library.get(id)?.video.id);
    }
    Ok(library
        .list()?
        .into_iter()
        .find(|e| e.video.path.ends_with(video))
        .with_context(|| format!("no video ending {video} in this library"))?
        .video
        .id)
}

pub fn run(
    video: &str,
    library: &Path,
    models: &Path,
    device: Device,
    nvidia: PathBuf,
    details: bool,
    out: Option<PathBuf>,
) -> Result<()> {
    let library = Library::open(library)?;
    let id = find(&library, video)?;
    let started = Instant::now();
    let read = extract(&library, id, models, &nvidia, device, &mut |done, total| {
        eprint!("\r{done} of {total} touches read");
        Ok(true)
    })?;
    eprintln!("\nread {read} touches in {:.1} s", started.elapsed().as_secs_f64());

    let found = report(&library, id)?;
    if let Some(out) = out {
        let all: Vec<_> = found
            .iter()
            .map(|(t, a)| serde_json::json!({ "touch": t, "analysis": a }))
            .collect();
        std::fs::write(&out, serde_json::to_vec(&all)?)?;
    }
    let mut totals: BTreeMap<(String, String), [u32; 3]> = BTreeMap::new();
    for (touch, analysis) in found {
        let at = format!("{}:{:04.1}", touch.t_ms / 60_000, (touch.t_ms % 60_000) as f64 / 1000.0);
        let Some(a) = analysis else {
            println!("{at:>8}  p{:<3} {:?}: not read", touch.person, touch.action);
            continue;
        };
        let verdicts: Vec<String> = a
            .checks
            .iter()
            .map(|c| format!("{} {:?}", c.key, c.verdict))
            .collect();
        println!(
            "{at:>8}  p{:<3} {:?}{}  {} {}",
            touch.person,
            touch.action,
            if a.side_on { " (side on)" } else { "" },
            verdicts.join(", "),
            a.note
        );
        for c in &a.checks {
            let slot = match c.verdict {
                Verdict::Good => 0,
                Verdict::Fix => 1,
                Verdict::Unseen => 2,
            };
            totals.entry((format!("{:?}", touch.action), c.key.clone())).or_default()[slot] += 1;
            if details {
                println!("{:14}{}: {}", "", c.title, c.found);
            }
        }
    }
    println!("\n{:<28} good  fix  unseen", "check");
    for ((action, key), [good, fix, unseen]) in totals {
        println!("{:<28} {good:4} {fix:4} {unseen:7}", format!("{action} {key}"));
    }
    Ok(())
}
