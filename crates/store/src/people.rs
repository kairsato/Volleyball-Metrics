//! What is kept about the people in a video: the court they are placed on, who
//! was worked out to be who, and what the user has said about them.

use std::path::PathBuf;

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, params};

use crate::Library;

/// Something the user said about one person, remembered by where they were seen,
/// so that it still applies after names are worked out again.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: i64,
    pub name: Option<String>,
    /// `Some(false)` marks someone who isn't playing.
    pub player: Option<bool>,
    /// The team, 1 or 2, for one the user moved.
    pub team: Option<u8>,
    /// JSON list of places the person was seen.
    pub anchors: String,
}

impl Library {
    /// The court as marked, as JSON.
    pub fn court(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT entry FROM courts WHERE video_id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_court(&self, id: i64, entry: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO courts(video_id, entry) VALUES (?1, ?2)",
            params![id, entry],
        )?;
        Ok(())
    }

    pub(crate) fn identity_dir(&self, id: i64) -> PathBuf {
        self.dir.join("identity").join(id.to_string())
    }

    /// Replaces everything worked out about who is who. `segments` holds, for
    /// each segment, a number and how sure for each of its people rows, in order.
    pub fn save_identity(
        &self,
        id: i64,
        segments: &[(u32, Vec<(u16, u8)>)],
        summary: &str,
    ) -> Result<()> {
        let dir = self.identity_dir(id);
        let part = dir.with_extension("part");
        if part.exists() {
            std::fs::remove_dir_all(&part)?;
        }
        std::fs::create_dir_all(&part)?;
        for (n, who) in segments {
            let mut bytes = Vec::with_capacity(who.len() * 3);
            for &(person, sure) in who {
                bytes.extend(person.to_le_bytes());
                bytes.push(sure);
            }
            crate::write_through(&part.join(format!("{n:05}.who")), &bytes)?;
        }
        crate::write_through(&part.join("people.json"), summary.as_bytes())?;
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::rename(&part, &dir).with_context(|| format!("saving {}", dir.display()))?;
        Ok(())
    }

    /// The summary saved with the last identities, if any.
    pub fn identity(&self, id: i64) -> Result<Option<String>> {
        let file = self.identity_dir(id).join("people.json");
        match std::fs::read_to_string(file) {
            Ok(text) => Ok((!crate::blank(&text)).then_some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Changes each time identities are saved, so that a screen knows to reload.
    pub fn identity_version(&self, id: i64) -> u64 {
        std::fs::metadata(self.identity_dir(id).join("people.json"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64)
    }

    /// The most recently confirmed court of another video of the same size, to
    /// offer as a starting point when the camera hasn't moved.
    pub fn another_court(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT c.entry FROM courts c JOIN videos v ON v.id = c.video_id
                 JOIN videos mine ON mine.id = ?1
                 WHERE c.video_id != ?1 AND v.width = mine.width AND v.height = mine.height
                   AND c.entry LIKE '%\"confirmed\":true%'
                 ORDER BY v.added_ms DESC LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Person and sureness for each people row of one segment, if worked out.
    pub fn identity_segment(&self, id: i64, n: u32) -> Result<Vec<(u16, u8)>> {
        match std::fs::read(self.identity_dir(id).join(format!("{n:05}.who"))) {
            Ok(bytes) => Ok(bytes
                .as_chunks::<3>()
                .0
                .iter()
                .map(|b| (u16::from_le_bytes([b[0], b[1]]), b[2]))
                .collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn notes(&self, id: i64) -> Result<Vec<Note>> {
        let mut q = self.db.prepare(
            "SELECT id, name, player, anchors, team FROM notes WHERE video_id = ?1 ORDER BY id",
        )?;
        let rows = q
            .query_map([id], |r| {
                Ok(Note {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    player: r.get(2)?,
                    anchors: r.get(3)?,
                    team: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Records a note, replacing the ones with the given numbers.
    pub fn save_note(
        &mut self,
        video: i64,
        replaces: &[i64],
        name: Option<&str>,
        player: Option<bool>,
        team: Option<u8>,
        anchors: &str,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        for old in replaces {
            tx.execute(
                "DELETE FROM notes WHERE id = ?1 AND video_id = ?2",
                params![old, video],
            )?;
        }
        if name.is_some() || player.is_some() || team.is_some() {
            tx.execute(
                "INSERT INTO notes(video_id, name, player, anchors, team) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![video, name, player, anchors, team],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
