//! Training and scoring the rally finder on matches whose rallies were marked.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use vball_analyser::events::{hear, material, rally_measures, saved};
use vball_events::rally::{Lesson, Model, STEP_MS, score, settle, train as learn};
use vball_events::whistle::without;
use vball_store::Library;

use crate::data::{self, Courts, Root};
use crate::periods::Noted;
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
    if names.is_empty() {
        return Ok(Vec::new());
    }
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

/// Every match in the library whose rallies are known well: marked by hand in
/// `truth`, corrected in the app, or found with the help of the referee's whistle.
/// The picture learns from the whistle this way, for matches that have none.
fn known(library: &Path, truth: &Path) -> Result<Vec<Match>> {
    // How much of the time before the first rally and after the last is learned from.
    const AROUND_MS: i64 = 20_000;
    let library = Library::open(library)?;
    let noted: Vec<Noted> = data::read(truth)?;
    let mut out = Vec::new();
    for entry in library.list()? {
        let (id, path) = (entry.video.id, entry.video.path.replace('\\', "/"));
        hear(&library, id)?;
        let Some((measures, _)) = rally_measures(&library, id)? else {
            continue;
        };
        let by_hand = noted.iter().find(|n| path.ends_with(&n.video) && !n.rallies.is_empty());
        let corrected = if library.edits(id)?.is_empty() { None } else { saved(&library, id)? };
        let (how, marked): (_, Vec<(i64, i64)>) = match (by_hand, corrected) {
            (Some(n), _) => (
                "by hand",
                n.rallies.iter().map(|r| ((r[0] * 1000.0) as i64, (r[1] * 1000.0) as i64)).collect(),
            ),
            (None, Some(game)) => (
                "as corrected",
                game.rallies.iter().filter(|r| !r.void).map(|r| (r.from_ms, r.to_ms)).collect(),
            ),
            (None, None) => match material(&library, id)? {
                Some(found) if found.whistle => ("by whistle", found.spans.iter().map(|s| (s.from_ms, s.to_ms)).collect()),
                _ => continue,
            },
        };
        let (Some(first), Some(last)) = (marked.first(), marked.last()) else {
            continue;
        };
        let step = |t: i64| ((t / STEP_MS).max(0) as usize).min(measures.len());
        let (a, z) = (step(first.0 - AROUND_MS), step(last.1 + AROUND_MS));
        let from = a as i64 * STEP_MS;
        let marked: Vec<(i64, i64)> = marked.iter().map(|r| (r.0 - from, r.1 - from)).collect();
        let play = (0..z - a)
            .map(|k| marked.iter().any(|r| (r.0..r.1).contains(&(k as i64 * STEP_MS))))
            .collect();
        out.push(Match {
            name: format!("{} ({how})", entry.video.name),
            lesson: Lesson { measures: measures[a..z].to_vec(), play },
            marked,
            end_ms: (z - a) as i64 * STEP_MS,
        });
    }
    Ok(out)
}

/// The rallies the app would find if it heard no whistle.
fn found(model: &Model, m: &Match, switch: f32) -> Vec<vball_events::rally::Span> {
    let likely = model.likelihood(&m.lesson.measures);
    without(&likely, &settle(&likely, switch))
}

fn line(name: &str, model: &Model, m: &Match, switch: f32) {
    let found = found(model, m, switch);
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
    truth: Option<PathBuf>,
    out: &Path,
) -> Result<()> {
    let mut matches = read(root, library, courts, names)?;
    if also_corrected {
        matches.extend(corrected(library)?);
    }
    if let Some(truth) = truth {
        matches.extend(known(library, &truth)?);
    }
    let names: Vec<String> = matches.iter().map(|m| m.name.clone()).collect();
    let lessons: Vec<Lesson> = matches
        .iter()
        .map(|m| Lesson {
            measures: m.lesson.measures.clone(),
            play: m.lesson.play.clone(),
        })
        .collect();
    let mut model = learn(&lessons);
    // The cost of switching is chosen on the training matches, never on others.
    let total = |switch: f32| -> f32 {
        matches
            .iter()
            .map(|m| {
                let found = found(&model, m, switch);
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
