//! Other versions of what is known about a video: files in the shared JSON
//! format, kept as they were given, with an index saying which is in use. They
//! live apart from the match worked out here, so that analysing again doesn't
//! lose them.

use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::Library;

impl Library {
    fn external_dir(&self, id: i64) -> PathBuf {
        self.dir.join("external").join(id.to_string())
    }

    fn write_external(&self, id: i64, name: &str, text: &str) -> Result<()> {
        let file = self.external_dir(id).join(name);
        std::fs::create_dir_all(file.parent().context("no folder")?)?;
        let part = file.with_extension("part");
        crate::write_through(&part, text.as_bytes())?;
        std::fs::rename(&part, &file).with_context(|| format!("saving {}", file.display()))
    }

    fn read_external(&self, id: i64, name: &str) -> Result<Option<String>> {
        match std::fs::read_to_string(self.external_dir(id).join(name)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_external_file(&self, id: i64, name: &str, text: &str) -> Result<()> {
        self.write_external(id, name, text)
    }

    pub fn external_file(&self, id: i64, name: &str) -> Result<Option<String>> {
        self.read_external(id, name)
    }

    pub fn drop_external_file(&self, id: i64, name: &str) -> Result<()> {
        match std::fs::remove_file(self.external_dir(id).join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    pub fn external_index(&self, id: i64) -> Result<Option<String>> {
        self.read_external(id, "index.json")
    }

    pub fn save_external_index(&self, id: i64, text: &str) -> Result<()> {
        self.write_external(id, "index.json", text)
    }

    /// Changes whenever a version is added, removed or chosen, in milliseconds.
    pub fn external_stamp(&self, id: i64) -> u64 {
        std::fs::metadata(self.external_dir(id).join("index.json"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64)
    }

    pub(crate) fn forget_external(&self, id: i64) -> Result<()> {
        match std::fs::remove_dir_all(self.external_dir(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
