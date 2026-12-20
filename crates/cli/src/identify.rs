//! Who is who, from the command line, with a score against sightings named by eye.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use vball_analyser::identify::{camera, identify, sightings};
use vball_identity::score::{Truth, score};
use vball_identity::{Settings, identify as name_everyone};
use vball_store::Library;

use crate::data::{self, Courts, Root};

#[derive(Deserialize)]
struct TruthFile {
    /// Time in ms, name, and the box as fractions of the picture.
    rows: Vec<(i64, String, f32, f32, f32, f32)>,
}

pub fn run(
    root: &Root,
    video: &str,
    library: &Path,
    courts: &Path,
    truth: Option<PathBuf>,
    strictness: &[f32],
    seed: u64,
) -> Result<()> {
    let listed = root
        .videos()?
        .into_iter()
        .find(|v| v.id == video)
        .with_context(|| format!("no video called {video} in data/videos.toml"))?;
    let mut library = Library::open(library)?;
    let wanted = std::path::absolute(&listed.path)?;
    let id = library
        .list()?
        .into_iter()
        .find(|e| Path::new(&e.video.path) == wanted)
        .with_context(|| format!("{} is not in this library", wanted.display()))?
        .video
        .id;
    let courts: Courts = data::read_or_default(courts)?;
    if let Some(entry) = courts.get(video) {
        library.set_court(id, &serde_json::to_string(entry)?)?;
    }
    let Some(camera) = camera(&library, id)? else {
        bail!("the court of {video} hasn't been confirmed");
    };
    let truth: Option<Vec<Truth>> = truth
        .map(|path| -> Result<_> {
            let file: TruthFile = data::read(&path)?;
            let mut rows: Vec<Truth> = file
                .rows
                .into_iter()
                .map(|(t_ms, name, x1, y1, x2, y2)| Truth {
                    t_ms,
                    name,
                    bbox: [x1, y1, x2, y2],
                })
                .collect();
            rows.sort_by_key(|r| r.t_ms);
            Ok(rows)
        })
        .transpose()?;

    let found = sightings(&library, id)?;
    let bars = if strictness.is_empty() {
        vec![Settings::default().strictness]
    } else {
        strictness.to_vec()
    };
    for &bar in &bars {
        let settings = Settings {
            strictness: bar,
            seed,
        };
        let from = Instant::now();
        let answer = name_everyone(&found.all, &camera, settings);
        let took = from.elapsed().as_secs_f64();
        let named = answer.who.iter().filter(|w| w.person > 0).count();
        let players = answer.people.iter().filter(|p| p.player).count();
        println!(
            "bar {bar}: {} sightings, {named} given a person; {} people, {players} playing; {took:.1} s",
            found.all.len(),
            answer.people.len()
        );
        println!(
            "  faults: one person in two places in {} pictures, {} impossible jumps",
            answer.faults.doubled, answer.faults.jumps
        );
        if let Some(truth) = &truth {
            let s = score(truth, &found.all, &answer.who);
            println!(
                "  truth: {} of {} found; right {:.1}%, pure {:.1}%, unnamed {:.1}%; {} names, {} numbers",
                s.found,
                s.of,
                100.0 * s.right,
                100.0 * s.pure,
                100.0 * s.unnamed,
                s.names,
                s.numbers
            );
            let each: Vec<String> = s
                .by_name
                .iter()
                .map(|(n, v)| format!("{n} {:.0}", 100.0 * v))
                .collect();
            println!("  {}", each.join(", "));
        }
        if strictness.is_empty() {
            for p in &answer.people {
                println!(
                    "  person {:2}: {:5.0} s, {:3.0}% on court, {}, team {}",
                    p.id,
                    p.seconds,
                    100.0 * p.on_court,
                    if p.player { "playing" } else { "not playing" },
                    p.team
                );
            }
        }
    }
    if strictness.is_empty() {
        let from = Instant::now();
        identify(&mut library, id)?;
        println!(
            "saved in the library in {:.1} s",
            from.elapsed().as_secs_f64()
        );
    }
    Ok(())
}
