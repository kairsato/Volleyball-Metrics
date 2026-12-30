//! What is kept about a match: the rallies as last worked out, and every
//! correction the user has made, newest last, so that each can be taken back.

use std::path::PathBuf;

use anyhow::{Context, Result};
use rusqlite::params;

use crate::Library;

impl Library {
    fn game_file(&self, id: i64) -> PathBuf {
        self.dir.join("games").join(format!("{id}.json"))
    }

    pub fn save_game(&self, id: i64, json: &str) -> Result<()> {
        let file = self.game_file(id);
        std::fs::create_dir_all(file.parent().context("no folder")?)?;
        let part = file.with_extension("part");
        crate::write_through(&part, json.as_bytes())?;
        std::fs::rename(&part, &file).with_context(|| format!("saving {}", file.display()))
    }

    pub fn game(&self, id: i64) -> Result<Option<String>> {
        match std::fs::read_to_string(self.game_file(id)) {
            Ok(text) => Ok((!crate::blank(&text)).then_some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub(crate) fn sound_file(&self, id: i64) -> PathBuf {
        self.dir.join("sound").join(id.to_string())
    }

    /// The tones in the video's sound, which stay the same however often the
    /// video is analysed.
    pub fn save_sound(&self, id: i64, tones: &[u8]) -> Result<()> {
        let file = self.sound_file(id);
        std::fs::create_dir_all(file.parent().context("no folder")?)?;
        let part = file.with_extension("part");
        crate::write_through(&part, tones)?;
        std::fs::rename(&part, &file).with_context(|| format!("saving {}", file.display()))
    }

    pub fn sound(&self, id: i64) -> Result<Option<Vec<u8>>> {
        match std::fs::read(self.sound_file(id)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Whether the match was last put together before its sound was listened to.
    pub fn sound_is_newer(&self, id: i64) -> bool {
        let when = |file: PathBuf| std::fs::metadata(file).and_then(|m| m.modified()).ok();
        match (when(self.sound_file(id)), when(self.game_file(id))) {
            (Some(sound), Some(game)) => sound > game,
            _ => false,
        }
    }

    fn ball_file(&self, id: i64) -> PathBuf {
        self.dir.join("games").join(format!("{id}.ball"))
    }

    /// The match ball, as (time in ms, x, y, models, estimated) with `x` and `y`
    /// fractions of the picture.
    pub fn save_ball(&self, id: i64, ball: &[(u32, f32, f32, u8, bool)]) -> Result<()> {
        let mut bytes = Vec::with_capacity(ball.len() * 13);
        for &(t, x, y, votes, estimated) in ball {
            bytes.extend(t.to_le_bytes());
            bytes.extend(x.to_le_bytes());
            bytes.extend(y.to_le_bytes());
            bytes.push(votes | if estimated { 0x80 } else { 0 });
        }
        let file = self.ball_file(id);
        std::fs::create_dir_all(file.parent().context("no folder")?)?;
        let part = file.with_extension("part");
        crate::write_through(&part, &bytes)?;
        std::fs::rename(&part, &file).with_context(|| format!("saving {}", file.display()))
    }

    /// The saved match ball, or `None` if it hasn't been worked out.
    #[allow(clippy::type_complexity)]
    pub fn ball(&self, id: i64) -> Result<Option<Vec<(u32, f32, f32, u8, bool)>>> {
        let bytes = match std::fs::read(self.ball_file(id)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let word = |b: &[u8]| [b[0], b[1], b[2], b[3]];
        Ok(Some(
            bytes
                .as_chunks::<13>()
                .0
                .iter()
                .map(|r| {
                    (
                        u32::from_le_bytes(word(&r[0..4])),
                        f32::from_le_bytes(word(&r[4..8])),
                        f32::from_le_bytes(word(&r[8..12])),
                        r[12] & 0x7f,
                        r[12] & 0x80 != 0,
                    )
                })
                .collect(),
        ))
    }

    /// Changes each time the match is saved, so that a screen knows to reload.
    pub fn game_version(&self, id: i64) -> u64 {
        // Choosing another version of the match changes it too.
        self.game_saved(id).max(self.external_stamp(id) * 1000)
    }

    /// When the worked out match was last written, leaving versions out of it.
    pub fn game_saved(&self, id: i64) -> u64 {
        std::fs::metadata(self.game_file(id))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as u64 / 1000)
    }

    pub(crate) fn forget_game(&self, id: i64) -> Result<()> {
        for file in [self.game_file(id), self.ball_file(id)] {
            if let Err(e) = std::fs::remove_file(file)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(e.into());
            }
        }
        Ok(())
    }

    /// The corrections to a video, oldest first.
    pub fn edits(&self, id: i64) -> Result<Vec<String>> {
        let mut q = self
            .db
            .prepare("SELECT change FROM edits WHERE video_id = ?1 ORDER BY id")?;
        let rows = q
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn add_edit(&self, id: i64, change: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO edits(video_id, change) VALUES (?1, ?2)",
            params![id, change],
        )?;
        Ok(())
    }

    /// Takes back a correction, `newer` of them having been made after it.
    /// False if there is none.
    pub fn undo_edit(&self, id: i64, newer: usize) -> Result<bool> {
        let gone = self.db.execute(
            "DELETE FROM edits WHERE id =
             (SELECT id FROM edits WHERE video_id = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
            params![id, newer as i64],
        )?;
        Ok(gone > 0)
    }
}
