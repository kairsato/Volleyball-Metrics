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
