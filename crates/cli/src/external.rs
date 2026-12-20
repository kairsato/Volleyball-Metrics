//! Taking a video's findings out as the shared JSON file, and bringing another
//! tool's file in and comparing it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use vball_analyser::{external, versions};

use crate::data::Root;
use crate::matches;

pub fn export(root: &Root, video: &str, library: &Path, courts: Option<PathBuf>, out: &Path) -> Result<()> {
    let (library, id) = matches::find(root, video, library, courts)?;
    let mut found = external::export(&library, id)?;
    // Keyframes belong to the version they were made on; this is the analysis.
    if versions::active(&library, id)?.is_none() {
        found = versions::with_keyframes(&library, id, found)?;
    }
    let file = std::fs::File::create(out).with_context(|| format!("creating {}", out.display()))?;
    serde_json::to_writer(std::io::BufWriter::new(file), &found)?;
    println!(
        "{} rallies, {} actions, {} ball sightings and {} people rows written to {}",
        found.rallies.len(),
        found.actions.len(),
        found.ball.len(),
        found.players.len(),
        out.display()
    );
    Ok(())
}

pub fn import(
    root: &Root,
    video: &str,
    file: &Path,
    library: &Path,
    courts: Option<PathBuf>,
    check_only: bool,
    differences: Option<PathBuf>,
) -> Result<()> {
    let (library, id) = matches::find(root, video, library, courts)?;
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let label = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let done = external::import(&library, id, &text, !check_only, &label)?;
    print!("{}", done.text);
    if let (Some(path), Some(c)) = (differences, done.comparison) {
        std::fs::write(&path, serde_json::to_string_pretty(&c.differences)?)?;
        println!("differences written to {}", path.display());
    }
    Ok(())
}

/// Lists a video's versions, or chooses or deletes one.
pub fn versions(root: &Root, video: &str, library: &Path, courts: Option<PathBuf>, change: Change) -> Result<()> {
    let (library, id) = matches::find(root, video, library, courts)?;
    match change {
        Change::List => {}
        Change::Use(version, None) => versions::activate(&library, id, &version)?,
        Change::Use(version, Some(step)) => versions::choose_step(&library, id, &step, &version)?,
        Change::Drop(version) => versions::remove(&library, id, &version)?,
    }
    for v in versions::list(&library, id)? {
        println!("{} {:<12} {:<24} {}", if v.active { "*" } else { " " }, v.id, v.label, v.summary);
    }
    for s in versions::steps(&library, id)? {
        println!("  {:<18} {}", s.name, s.choice);
    }
    Ok(())
}

pub enum Change {
    List,
    Use(String, Option<String>),
    Drop(String),
}
