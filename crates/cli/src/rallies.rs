//! Training and scoring the rally finder on matches whose rallies were marked.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use vball_analyser::events::{rally_measures, saved};
use vball_events::rally::{Lesson, Model, STEP_MS, score, settle, train as learn};
use vball_store::Library;

use crate::data::{self, Courts, Root};
use crate::run::play_intervals;

struct Match {
    name: String,
    lesson: Lesson,
    marked: Vec<(i64, i64)>,
    end_ms: i64,
}

fn read(
    root: &Root,
    library: &Path,
    courts: Option<PathBuf>,
    names: &[String],
) -> Result<Vec<Match>> {
    let library = Library::open(library)?;
    let courts: Courts = data::read_or_default(&courts.unwrap_or_else(|| root.m0("courts.json")))?;
    let videos = root.videos()?;
    names
        .iter()
        .map(|name| {
            let listed = videos
                .iter()
                .find(|v| &v.id == name)
                .with_context(|| format!("no video called {name} in data/videos.toml"))?;
            let wanted = std::path::absolute(&listed.path)?;
            let id = library
                .list()?
                .into_iter()
                .find(|e| Path::new(&e.video.path) == wanted)
                .with_context(|| format!("{} is not in this library", wanted.display()))?
                .video
                .id;
            if let Some(entry) = courts.get(name) {
                library.set_court(id, &serde_json::to_string(entry)?)?;
            }
            let Some((measures, end_ms)) = rally_measures(&library, id)? else {
                bail!("{name} has no confirmed court, or nothing analysed");
            };
            let Some(labels) = &listed.rallies else {
                bail!("{name} has no marked rallies");
            };
            let marked: Vec<(i64, i64)> = play_intervals(labels)?
                .into_iter()
                .map(|(a, b)| ((a * 1000.0) as i64, (b * 1000.0) as i64))
                .collect();
            let play = (0..measures.len())
                .map(|k| {
                    let t = k as i64 * STEP_MS;
                    marked.iter().any(|&(a, b)| t >= a && t < b)
                })
                .collect();
            Ok(Match {
                name: name.clone(),
                lesson: Lesson { measures, play },
                marked,
                end_ms,
            })
        })
        .collect()
}

/// Every match in the library that the user has corrected, with its rallies as
/// they left them: those they took out, and those it missed and they added.
/// Rallies nobody looked at are taken as right.
fn corrected(library: &Path) -> Result<Vec<Match>> {
    let library = Library::open(library)?;
    let mut out = Vec::new();
    for entry in library.list()? {
        let id = entry.video.id;
        if library.edits(id)?.is_empty() {
            continue;
        }
        let (Some((measures, end_ms)), Some(game)) =
            (rally_measures(&library, id)?, saved(&library, id)?)
        else {
            continue;
        };
        let marked: Vec<(i64, i64)> = game
            .rallies
            .iter()
            .filter(|r| !r.void)
            .map(|r| (r.from_ms, r.to_ms))
            .collect();
        let play = (0..measures.len())
            .map(|k| {
                let t = k as i64 * STEP_MS;
                marked.iter().any(|&(a, b)| t >= a && t < b)
            })
            .collect();
        out.push(Match {
            name: entry.video.name,
            lesson: Lesson { measures, play },
            marked,
            end_ms,
        });
    }
    if out.is_empty() {
        bail!("no corrected match in this library: check some rallies in the app first");
    }
    Ok(out)
}

fn line(name: &str, model: &Model, m: &Match, switch: f32) {
    let found = settle(&model.likelihood(&m.lesson.measures), switch);
    let s = score(&found, &m.marked, m.end_ms);
    println!(
        "{name}: {} rallies marked, {} found, {} matched; F1 {:.3} (precision {:.3}, recall {:.3}); {:.1}% of moments right",
        s.marked,
        s.found,
        s.matched,
        s.f1,
        s.precision,
        s.recall,
        100.0 * s.moments
    );
}

pub fn train(
    root: &Root,
    library: &Path,
    courts: Option<PathBuf>,
    names: &[String],
    also_corrected: bool,
    out: &Path,
) -> Result<()> {
    let mut matches = read(root, library, courts, names)?;
    if also_corrected {
        matches.extend(corrected(library)?);
    }
    let names: Vec<String> = matches.iter().map(|m| m.name.clone()).collect();
    let lessons: Vec<Lesson> = matches
        .iter()
        .map(|m| Lesson {
            measures: m.lesson.measures.clone(),
            play: m.lesson.play.clone(),
        })
        .collect();
    let mut model = learn(&lessons, 1);
    // The cost of switching is chosen on the training matches, never on others.
    let total = |switch: f32| -> f32 {
        matches
            .iter()
            .map(|m| {
                let found = settle(&model.likelihood(&m.lesson.measures), switch);
                score(&found, &m.marked, m.end_ms).f1
            })
            .sum()
    };
    let best = [1.0, 2.0, 4.0, 8.0, 16.0]
        .into_iter()
        .max_by(|&a, &b| total(a).total_cmp(&total(b)))
        .context("no choices")?;
    model.switch = best;
    data::write(out, &model)?;
    println!(
        "trained on {}, switch cost {best}; on those matches:",
        names.join(", ")
    );
    for m in &matches {
        line(&m.name, &model, m, model.switch);
    }
    Ok(())
}

pub fn evaluate(
    root: &Root,
    library: &Path,
    courts: Option<PathBuf>,
    names: &[String],
    model: &Path,
) -> Result<()> {
    let model: Model = data::read(model)?;
    if !model.fits() {
        bail!("this model was trained by a different version");
    }
    for m in read(root, library, courts, names)? {
        line(&m.name, &model, &m, model.switch);
    }
    Ok(())
}
