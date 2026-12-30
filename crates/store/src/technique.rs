//! The poses read around each touch, a file a touch. They are worked out from
//! the video, so losing them costs only the time to read it again.

use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::Library;

impl Library {
    pub(crate) fn technique_dir(&self, id: i64) -> PathBuf {
        self.dir.join("technique").join(id.to_string())
    }

    /// What was saved under `name`, or `None`.
    pub fn technique(&self, id: i64, name: &str) -> Result<Option<Vec<u8>>> {
        match std::fs::read(self.technique_dir(id).join(format!("{name}.json"))) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_technique(&self, id: i64, name: &str, bytes: &[u8]) -> Result<()> {
        let file = self.technique_dir(id).join(format!("{name}.json"));
        std::fs::create_dir_all(file.parent().context("no folder")?)?;
        let part = file.with_extension("part");
        crate::write_through(&part, bytes)?;
        std::fs::rename(&part, &file).with_context(|| format!("saving {}", file.display()))
    }
}
