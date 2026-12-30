//! Playlists: moments from any of the videos, in the order the user put them.

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Library;

const SCHEMA: &str = "
CREATE TABLE playlists(
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE playlist_items(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    from_ms INTEGER NOT NULL, to_ms INTEGER NOT NULL,
    title TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '',
    place INTEGER NOT NULL);
";

/// Before there were playlists, single moments were kept, some under the name
/// of a list. Their rows stay where they are.
const FROM_KEPT: &str = "
INSERT OR IGNORE INTO playlists(name)
    SELECT DISTINCT CASE playlist WHEN '' THEN 'Kept moments' ELSE playlist END FROM marks;
INSERT INTO playlist_items(playlist_id, video_id, from_ms, to_ms, note, place)
    SELECT p.id, m.video_id, m.from_ms, m.to_ms, m.comment, m.id FROM marks m
    JOIN playlists p ON p.name = CASE m.playlist WHEN '' THEN 'Kept moments' ELSE m.playlist END;
";

/// Adds the tables to a library made before there were playlists.
pub(crate) fn prepare(db: &Connection) -> Result<()> {
    let there = || {
        db.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'playlist_items'", [], |r| r.get::<_, i64>(0))
            .map(|n| n > 0)
    };
    if there()? {
        return Ok(());
    }
    // Another program may be opening the library too: only one of them does this.
    db.execute_batch("BEGIN IMMEDIATE")?;
    let done = (|| {
        if !there()? {
            db.execute_batch(SCHEMA)?;
            db.execute_batch(FROM_KEPT)?;
        }
        db.execute_batch("COMMIT")
    })();
    if done.is_err() {
        let _ = db.execute_batch("ROLLBACK");
    }
    Ok(done?)
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Playlist {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    /// In the order they are played.
    pub items: Vec<PlaylistItem>,
}

/// One moment of a playlist.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct PlaylistItem {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub video: i64,
    /// What the video is called.
    pub video_name: String,
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    /// What it shows, as it was called when it was added; may be empty.
    pub title: String,
    pub note: String,
}

/// A stretch of a video with what it shows, for a playlist or to export.
#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct Shot {
    #[ts(type = "number")]
    pub video: i64,
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    pub title: String,
}

fn called(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(!name.is_empty(), "a playlist needs a name");
    Ok(name)
}

impl Library {
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let mut lists: Vec<Playlist> = self
            .db
            .prepare("SELECT id, name FROM playlists ORDER BY name")?
            .query_map([], |r| Ok(Playlist { id: r.get(0)?, name: r.get(1)?, items: Vec::new() }))?
            .collect::<rusqlite::Result<_>>()?;
        let mut q = self.db.prepare(
            "SELECT i.playlist_id, i.id, i.video_id, v.name, i.from_ms, i.to_ms, i.title, i.note
             FROM playlist_items i JOIN videos v ON v.id = i.video_id ORDER BY i.place, i.id",
        )?;
        let rows = q.query_map([], |r| {
            let item = PlaylistItem {
                id: r.get(1)?,
                video: r.get(2)?,
                video_name: r.get(3)?,
                from_ms: r.get(4)?,
                to_ms: r.get(5)?,
                title: r.get(6)?,
                note: r.get(7)?,
            };
            Ok((r.get::<_, i64>(0)?, item))
        })?;
        for row in rows {
            let (list, item) = row?;
            if let Some(l) = lists.iter_mut().find(|l| l.id == list) {
                l.items.push(item);
            }
        }
        Ok(lists)
    }

    pub fn add_playlist(&self, name: &str) -> Result<i64> {
        self.db
            .execute("INSERT INTO playlists(name) VALUES (?1)", [called(name)?])
            .context("there is already a playlist of that name")?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.db
            .execute("UPDATE playlists SET name = ?2 WHERE id = ?1", params![id, called(name)?])
            .context("there is already a playlist of that name")?;
        Ok(())
    }

    pub fn remove_playlist(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Puts moments at the end of a playlist, leaving out those already in it.
    /// Returns how many were new.
    pub fn add_to_playlist(&mut self, id: i64, shots: &[Shot]) -> Result<u32> {
        ensure!(shots.iter().all(|s| s.to_ms > s.from_ms), "a moment has to end after it starts");
        let tx = self.db.transaction()?;
        let mut place: i64 = tx.query_row(
            "SELECT COALESCE(MAX(place), 0) FROM playlist_items WHERE playlist_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let mut added = 0;
        for s in shots {
            let had = tx
                .query_row(
                    "SELECT 1 FROM playlist_items
                     WHERE playlist_id = ?1 AND video_id = ?2 AND from_ms = ?3 AND to_ms = ?4",
                    params![id, s.video, s.from_ms, s.to_ms],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if had {
                continue;
            }
            place += 1;
            tx.execute(
                "INSERT INTO playlist_items(playlist_id, video_id, from_ms, to_ms, title, place)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, s.video, s.from_ms, s.to_ms, s.title.trim(), place],
            )
            .context("that playlist or video is no longer there")?;
            added += 1;
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn remove_playlist_item(&self, item: i64) -> Result<()> {
        self.db.execute("DELETE FROM playlist_items WHERE id = ?1", [item])?;
        Ok(())
    }

    /// Puts a playlist's moments in the order given.
    pub fn order_playlist(&mut self, id: i64, items: &[i64]) -> Result<()> {
        let tx = self.db.transaction()?;
        for (place, item) in items.iter().enumerate() {
            tx.execute(
                "UPDATE playlist_items SET place = ?3 WHERE id = ?1 AND playlist_id = ?2",
                params![item, id, place as i64 + 1],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::NewVideo;

    #[test]
    fn playlists_hold_moments_of_any_video_in_order_and_take_in_what_was_kept() {
        let root = std::env::temp_dir().join(format!("vball-playlists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut lib = Library::open(&root).unwrap();
        let info = NewVideo { width: 1920, height: 1080, fps: 60.0, duration_s: 10.0, start_s: 0.0 };
        let [a, b] = ["a.mp4", "b.mp4"].map(|f| lib.add(Path::new(f), &info).unwrap());
        let shot = |video, from_ms| Shot { video, from_ms, to_ms: from_ms + 500, title: "Attack".into() };

        let id = lib.add_playlist(" Blocking ").unwrap();
        assert!(lib.add_playlist("blocking").is_err() && lib.add_playlist(" ").is_err());
        assert_eq!(lib.add_to_playlist(id, &[shot(b, 100), shot(a, 0)]).unwrap(), 2);
        // What is already there isn't added twice.
        assert_eq!(lib.add_to_playlist(id, &[shot(a, 0), shot(a, 900)]).unwrap(), 1);
        assert!(lib.add_to_playlist(id, &[Shot { to_ms: 100, ..shot(a, 100) }]).is_err());
        assert!(lib.add_to_playlist(id + 9, &[shot(a, 0)]).is_err());
        let seen = |lib: &Library| -> Vec<(i64, i64)> {
            lib.playlists().unwrap()[0].items.iter().map(|i| (i.video, i.from_ms)).collect()
        };
        assert_eq!(seen(&lib), [(b, 100), (a, 0), (a, 900)]);
        let items: Vec<i64> = lib.playlists().unwrap()[0].items.iter().map(|i| i.id).collect();
        lib.order_playlist(id, &[items[2], items[0], items[1]]).unwrap();
        lib.remove_playlist_item(items[0]).unwrap();
        assert_eq!(seen(&lib), [(a, 900), (a, 0)]);
        lib.rename_playlist(id, "Blocks").unwrap();
        // A video that goes takes its moments with it.
        lib.remove(a).unwrap();
        let left = lib.playlists().unwrap();
        assert!(left[0].name == "Blocks" && left[0].items.is_empty());
        lib.remove_playlist(id).unwrap();
        assert!(lib.playlists().unwrap().is_empty());

        // A library from before playlists, with moments that were kept.
        lib.db
            .execute_batch(&format!(
                "DROP TABLE playlist_items; DROP TABLE playlists;
                 INSERT INTO marks(video_id, from_ms, to_ms, playlist, comment) VALUES
                 ({b}, 0, 4000, 'Serves', 'good'), ({b}, 5000, 6000, '', ''), ({b}, 7000, 8000, 'serves', '');"
            ))
            .unwrap();
        drop(lib);
        for _ in 0..2 {
            let lists = Library::open(&root).unwrap().playlists().unwrap();
            let names: Vec<(&str, usize)> = lists.iter().map(|l| (l.name.as_str(), l.items.len())).collect();
            assert_eq!(names, [("Kept moments", 1), ("Serves", 2)]);
            assert_eq!((lists[1].items[0].note.as_str(), lists[1].items[0].to_ms), ("good", 4000));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
