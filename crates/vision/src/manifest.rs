//! The list of models: where each came from, its terms and its checksum.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    pub model: Vec<ModelSpec>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ModelSpec {
    pub name: String,
    /// How to run it, e.g. `vballnet-grid`.
    pub kind: String,
    /// `ball` or `players`.
    pub role: String,
    pub file: String,
    pub sha256: String,
    pub source: String,
    /// Present when the file can be downloaded as it is.
    #[serde(default)]
    pub url: Option<String>,
    pub licence: String,
    pub training_data: String,
    /// `research` or `open`.
    pub pack: String,
    pub threshold: f32,
    /// Input size for the letterboxed detectors.
    #[serde(default)]
    pub input: Option<[u32; 2]>,
}

impl Manifest {
    pub fn read(dir: &Path) -> Result<Manifest> {
        let path = dir.join("manifest.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn get(&self, name: &str) -> Result<&ModelSpec> {
        self.model
            .iter()
            .find(|m| m.name == name)
            .with_context(|| format!("no model called {name}"))
    }
}

pub fn sha256(path: &Path) -> Result<String> {
    let mut file =
        std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Where the app on this computer keeps its models: in its library.
pub fn models_folder() -> Option<PathBuf> {
    let app = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("org.vball.analytics");
    Some(models_of(&app.join("library")))
}

/// The models folder of a library, or the one beside it from before they moved in.
fn models_of(library: &Path) -> PathBuf {
    let inside = library.join("models");
    let beside = library.with_file_name("models");
    if !inside.is_dir() && beside.is_dir() { beside } else { inside }
}

/// Moves models kept beside the library, where they used to be, into it. Does nothing if the
/// library has models of its own.
pub fn move_models(library: &Path) -> Result<()> {
    let inside = library.join("models");
    let beside = library.with_file_name("models");
    // An empty folder is no reason to leave them behind; one with anything in it isn't removed.
    let _ = std::fs::remove_dir(&inside);
    if inside.exists() || !beside.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(library)?;
    std::fs::rename(&beside, &inside)
        .with_context(|| format!("moving {} into the library", beside.display()))
}

impl ModelSpec {
    /// The model's path, after checking that it is the file the manifest describes.
    pub fn verified_path(&self, dir: &Path) -> Result<PathBuf> {
        let path = dir.join(&self.file);
        let got = sha256(&path)?;
        if got != self.sha256 {
            bail!(
                "{}: checksum is {got}, the manifest says {}",
                path.display(),
                self.sha256
            );
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_move_into_the_library_once() {
        let app = std::env::temp_dir().join(format!("vball-models-{}", std::process::id()));
        let library = app.join("library");
        std::fs::create_dir_all(app.join("models")).unwrap();
        std::fs::write(app.join("models/rally.json"), "old").unwrap();
        assert_eq!(models_of(&library), app.join("models"));

        // An empty folder is in the way of nothing.
        std::fs::create_dir_all(library.join("models")).unwrap();
        move_models(&library).unwrap();
        assert!(!app.join("models").exists());
        assert_eq!(models_of(&library), library.join("models"));

        // Models already in the library are never replaced.
        std::fs::create_dir_all(app.join("models")).unwrap();
        std::fs::write(app.join("models/rally.json"), "another").unwrap();
        move_models(&library).unwrap();
        assert_eq!(std::fs::read_to_string(library.join("models/rally.json")).unwrap(), "old");
        assert!(app.join("models/rally.json").is_file());
        std::fs::remove_dir_all(app).unwrap();
    }
}
