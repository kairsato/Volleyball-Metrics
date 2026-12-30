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

    /// The names of what is saved, each with when it was, in order of name.
    pub fn reconstructions(&self, id: i64) -> Result<Vec<(String, std::time::SystemTime)>> {
        let folder = match std::fs::read_dir(self.reconstruction_dir(id)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).context("reading the reconstruction folder"),
        };
        let mut out = Vec::new();
        for entry in folder {
            let entry = entry?;
            if let Ok(name) = entry.file_name().into_string() {
                out.push((name, entry.metadata()?.modified()?));
            }
        }
        out.sort();
        Ok(out)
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

    pub(crate) fn faces_file(&self, id: i64) -> PathBuf {
        self.dir.join("faces").join(format!("{id}.bin"))
    }

    /// What was measured of the faces and bodies in a video, to know its
    /// players again. It is read from the video again if it is lost.
    pub fn faces(&self, id: i64) -> Result<Option<Vec<u8>>> {
        read(self.faces_file(id))
    }

    pub fn save_faces(&self, id: i64, bytes: &[u8]) -> Result<()> {
        write(self.faces_file(id), bytes)
    }

    pub fn forget_faces(&self, id: i64) -> Result<()> {
        match std::fs::remove_file(self.faces_file(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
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
    crate::write_through(part.as_ref(), bytes)?;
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
