//! What Reconstruction keeps for a video: the empty hall, the bodies of each
//! rally looked at, and how the user chose its players to look. All but the last
//! are made again from the video if lost.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use crate::Library;

/// One file in a video's reconstruction folder; only plain names, so nothing
/// outside it can be read or written.
fn plain(name: &str) -> Result<&str> {
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !ok {
        bail!("not a file name: {name}");
    }
    Ok(name)
}

impl Library {
    pub(crate) fn reconstruction_dir(&self, id: i64) -> PathBuf {
        self.dir.join("reconstruction").join(id.to_string())
    }

    /// What was saved under `name`, or `None`.
    pub fn reconstruction(&self, id: i64, name: &str) -> Result<Option<Vec<u8>>> {
        read(self.reconstruction_dir(id).join(plain(name)?))
    }

    pub fn save_reconstruction(&self, id: i64, name: &str, bytes: &[u8]) -> Result<()> {
        write(self.reconstruction_dir(id).join(plain(name)?), bytes)
    }

    pub(crate) fn looks_file(&self, id: i64) -> PathBuf {
        self.dir.join("looks").join(format!("{id}.json"))
    }

    /// How the user chose this video's players to look, as saved.
    pub fn looks(&self, id: i64) -> Result<Option<Vec<u8>>> {
        read(self.looks_file(id))
    }

    pub fn save_looks(&self, id: i64, bytes: &[u8]) -> Result<()> {
        write(self.looks_file(id), bytes)
    }
}

fn read(path: PathBuf) -> Result<Option<Vec<u8>>> {
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Written beside and then moved into place, so a reader never sees half a file.
fn write(path: PathBuf, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    let mut part = path.clone().into_os_string();
    part.push(".part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, &path).with_context(|| format!("saving {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_are_taken() {
        assert!(plain("floor.png").is_ok());
        for bad in ["", "../x", "a/b", "a\\b", ".hidden", "c:x"] {
            assert!(plain(bad).is_err(), "{bad}");
        }
    }
}
