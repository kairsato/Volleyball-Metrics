//! The files the tool reads and writes. Everything under `data/` stays on this machine.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use vball_core::ball::{Det, Truth};
use vball_media::Span;
use vball_vision::players::Found;

pub struct Root(PathBuf);

impl Root {
    pub fn new(path: PathBuf) -> Root {
        Root(path)
    }

    pub fn join(&self, path: impl AsRef<Path>) -> PathBuf {
        self.0.join(path)
    }

    /// The app's model folder if there is one, otherwise the repository's.
    pub fn models(&self) -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("org.vball.analytics").join("models"))
            .filter(|d| d.join("manifest.toml").is_file())
            .unwrap_or_else(|| self.join("models"))
    }

    pub fn m0(&self, name: &str) -> PathBuf {
        self.join("data/m0").join(name)
    }

    pub fn videos(&self) -> Result<Vec<Video>> {
        #[derive(Deserialize)]
        struct File {
            video: Vec<Video>,
        }
        let path = self.join("data/videos.toml");
        let text = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "reading {} (copy videos.example.toml and edit it)",
                path.display()
            )
        })?;
        Ok(toml::from_str::<File>(&text)?.video)
    }

    pub fn clips(&self) -> Result<Vec<Clip>> {
        read(&self.m0("clips.json")).context("no clips chosen yet: run `vball sample`")
    }
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// The file's contents, or an empty value if it doesn't exist. A damaged file is
/// an error, so that it is never silently overwritten.
pub fn read_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if path.exists() {
        read(path)
    } else {
        Ok(T::default())
    }
}

/// Writes beside the file and renames over it, so a crash leaves the old copy.
pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(value)?)?;
    std::fs::rename(&tmp, path).with_context(|| format!("saving {}", path.display()))
}

#[derive(Deserialize, Clone, Debug)]
pub struct Video {
    pub id: String,
    pub path: PathBuf,
    pub hall: String,
    pub view: String,
    /// JSON listing when play happens.
    #[serde(default)]
    pub rallies: Option<PathBuf>,
    /// Runs to take for labelling.
    #[serde(default)]
    pub runs: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Clip {
    pub id: String,
    pub video: String,
    pub path: PathBuf,
    pub hall: String,
    pub view: String,
    pub start_s: f64,
    pub frames: u32,
    /// Every how many frames one is labelled.
    pub label_every: u32,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

impl Clip {
    pub fn span(&self) -> Span {
        Span {
            start_s: self.start_s,
            count: self.frames,
            width: self.width,
            height: self.height,
        }
    }

    pub fn labelled_frames(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.frames).step_by(self.label_every.max(1) as usize)
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct Predictions {
    pub ball: BTreeMap<String, BallRun>,
    pub players: BTreeMap<String, PlayerRun>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct BallRun {
    pub device: String,
    /// Model time for each frame, including its pre- and post-processing.
    pub ms_per_frame: f64,
    pub clips: BTreeMap<String, Vec<Option<Det>>>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct PlayerRun {
    pub device: String,
    pub ms_per_frame: f64,
    /// Clip, then frame number within it.
    pub clips: BTreeMap<String, BTreeMap<u32, Vec<Found>>>,
}

/// Clip, then frame number within it.
pub type Labels = BTreeMap<String, BTreeMap<u32, Truth>>;

pub use vball_geometry::entry::CourtEntry;

pub type Courts = BTreeMap<String, CourtEntry>;
