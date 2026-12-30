//! The library on disk: videos, jobs and progress in SQLite, and one Arrow file
//! of tracks for each segment of video. Everything stays in one folder.

mod arrow;
mod external;
mod game;
mod group;
mod people;
mod playlist;
pub mod season;
mod technique;
mod reconstruction;

pub use group::{InGroup, Part};
pub use people::Note;
pub use playlist::{Playlist, PlaylistItem, Shot};
pub use season::{MatchInfo, RosterEntry, Team};

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use ts_rs::TS;
use vball_core::tracks::Tracks;

/// Where an analysis job stands.
#[derive(Serialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl State {
    fn as_str(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Running => "running",
            State::Paused => "paused",
            State::Done => "done",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        }
    }

    fn parse(s: &str) -> State {
        match s {
            "running" => State::Running,
            "paused" => State::Paused,
            "done" => State::Done,
            "failed" => State::Failed,
            "cancelled" => State::Cancelled,
            _ => State::Queued,
        }
    }
}

/// What the user asked a running job to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Pause,
    Cancel,
}

/// What is known about a video when it is added.
#[derive(Clone, Debug)]
pub struct NewVideo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
    /// The file's own timestamp of its first picture.
    pub start_s: f64,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Video {
    #[ts(type = "number")]
    pub id: i64,
    pub path: String,
    pub name: String,
    #[ts(type = "number")]
    pub added_ms: i64,
    /// Size pictures are analysed at.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
    pub start_s: f64,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Job {
    pub state: State,
    /// Why it failed, or what it is doing.
    pub message: Option<String>,
    /// How much of the video is analysed.
    #[ts(type = "number")]
    pub done_ms: i64,
    /// Time spent analysing, over every session.
    #[ts(type = "number")]
    pub busy_ms: i64,
    /// Seconds of video analysed for each second of work, this session.
    pub rate: Option<f64>,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Entry {
    pub video: Video,
    pub job: Job,
    /// The match it is part of, with other videos.
    pub group: Option<InGroup>,
}

#[derive(Serialize, TS, Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub n: u32,
    #[ts(type = "number")]
    pub first_ms: i64,
    #[ts(type = "number")]
    pub last_ms: i64,
    pub frames: u32,
}

/// One connection to a library folder. Each thread and process opens its own.
pub struct Library {
    dir: PathBuf,
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS videos(
    id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
    added_ms INTEGER NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL,
    fps REAL NOT NULL, duration_s REAL NOT NULL, start_s REAL NOT NULL);
CREATE TABLE IF NOT EXISTS jobs(
    video_id INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
    state TEXT NOT NULL, wanted TEXT, message TEXT, pipeline TEXT NOT NULL DEFAULT '',
    done_ms INTEGER NOT NULL DEFAULT 0, busy_ms INTEGER NOT NULL DEFAULT 0, rate REAL);
CREATE TABLE IF NOT EXISTS segments(
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    n INTEGER NOT NULL, first_ms INTEGER NOT NULL, last_ms INTEGER NOT NULL,
    frames INTEGER NOT NULL, PRIMARY KEY(video_id, n));
CREATE TABLE IF NOT EXISTS courts(
    video_id INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE, entry TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS notes(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    name TEXT, player INTEGER, anchors TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS edits(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    change TEXT NOT NULL);
";

const ENTRY: &str = "SELECT v.id, v.path, v.name, v.added_ms, v.width, v.height, v.fps,
    v.duration_s, v.start_s, j.state, j.message, j.done_ms, j.busy_ms, j.rate,
    p.group_id, p.place, p.carries_on, p.turned, p.said
    FROM videos v JOIN jobs j ON j.video_id = v.id LEFT JOIN group_parts p ON p.video_id = v.id";

fn entry(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        video: Video {
            id: r.get(0)?,
            path: r.get(1)?,
            name: r.get(2)?,
            added_ms: r.get(3)?,
            width: r.get(4)?,
            height: r.get(5)?,
            fps: r.get(6)?,
            duration_s: r.get(7)?,
            start_s: r.get(8)?,
        },
        job: Job {
            state: State::parse(&r.get::<_, String>(9)?),
            message: r.get(10)?,
            done_ms: r.get(11)?,
            busy_ms: r.get(12)?,
            rate: r.get(13)?,
        },
        group: match r.get(14)? {
            Some(id) => Some(InGroup { id, place: r.get(15)?, carries_on: r.get(16)?, turned: r.get(17)?, said: r.get(18)? }),
            None => None,
        },
    })
}

impl Library {
    pub fn open(dir: &Path) -> Result<Library> {
        for sub in ["tracks", "proxies", "identity"] {
            std::fs::create_dir_all(dir.join(sub))
                .with_context(|| format!("creating the library in {}", dir.display()))?;
        }
        let db = Connection::open(dir.join("library.db"))?;
        db.busy_timeout(Duration::from_secs(10))?;
        // The app reads while the analyser writes.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.execute_batch(SCHEMA)?;
        db.execute_batch(season::SCHEMA)?;
        db.execute_batch(group::SCHEMA)?;
        playlist::prepare(&db)?;
        // Libraries made before people could be moved between teams.
        let moved: i64 = db.query_row("SELECT COUNT(*) FROM pragma_table_info('notes') WHERE name = 'team'", [], |r| r.get(0))?;
        if moved == 0
            && let Err(e) = db.execute("ALTER TABLE notes ADD COLUMN team INTEGER", [])
            // Another program opening the library may have just done it.
            && !e.to_string().contains("duplicate column")
        {
            return Err(e.into());
        }
        Ok(Library {
            dir: dir.to_path_buf(),
            db,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Adds a video and queues it. Adding the same file again returns the first entry.
    pub fn add(&mut self, path: &Path, v: &NewVideo) -> Result<i64> {
        let text = path.to_str().context("the path is not valid text")?;
        let name = path
            .file_name()
            .map_or_else(|| text.to_string(), |n| n.to_string_lossy().into_owned());
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
        let tx = self.db.transaction()?;
        let known: Option<i64> = tx
            .query_row("SELECT id FROM videos WHERE path = ?1", [text], |r| {
                r.get(0)
            })
            .optional()?;
        let id = match known {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO videos(path, name, added_ms, width, height, fps, duration_s, start_s)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![text, name, now, v.width, v.height, v.fps, v.duration_s, v.start_s],
                )?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO jobs(video_id, state) VALUES (?1, 'queued')",
                    [id],
                )?;
                id
            }
        };
        tx.commit()?;
        Ok(id)
    }

    /// Every video, newest first.
    pub fn list(&self) -> Result<Vec<Entry>> {
        let mut q = self
            .db
            .prepare(&format!("{ENTRY} ORDER BY v.added_ms DESC, v.id DESC"))?;
        let rows = q.query_map([], entry)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn get(&self, id: i64) -> Result<Entry> {
        self.db
            .query_row(&format!("{ENTRY} WHERE v.id = ?1"), [id], entry)
            .with_context(|| format!("no video {id} in the library"))
    }

    /// The playback copy, whether or not it has been made yet.
    pub fn proxy_path(&self, id: i64) -> PathBuf {
        self.dir.join("proxies").join(format!("{id}.mp4"))
    }

    pub fn set_state(&self, id: i64, state: State, message: Option<&str>) -> Result<()> {
        self.db.execute(
            "UPDATE jobs SET state = ?2, message = ?3 WHERE video_id = ?1",
            params![id, state.as_str(), message],
        )?;
        Ok(())
    }

    pub fn request(&self, id: i64, request: Option<Request>) -> Result<()> {
        let word = request.map(|r| match r {
            Request::Pause => "pause",
            Request::Cancel => "cancel",
        });
        self.db.execute(
            "UPDATE jobs SET wanted = ?2 WHERE video_id = ?1",
            params![id, word],
        )?;
        Ok(())
    }

    pub fn requested(&self, id: i64) -> Result<Option<Request>> {
        let word: Option<String> =
            self.db
                .query_row("SELECT wanted FROM jobs WHERE video_id = ?1", [id], |r| {
                    r.get(0)
                })?;
        Ok(match word.as_deref() {
            Some("pause") => Some(Request::Pause),
            Some("cancel") => Some(Request::Cancel),
            _ => None,
        })
    }

    /// Records which models and settings made the stored tracks. If they differ
    /// from last time, the old tracks are removed so that the two never mix.
    pub fn use_pipeline(&mut self, id: i64, pipeline: &str) -> Result<()> {
        let old: String =
            self.db
                .query_row("SELECT pipeline FROM jobs WHERE video_id = ?1", [id], |r| {
                    r.get(0)
                })?;
        if old != pipeline {
            let tx = self.db.transaction()?;
            tx.execute("DELETE FROM segments WHERE video_id = ?1", [id])?;
            tx.execute(
                "UPDATE jobs SET pipeline = ?2, done_ms = 0, busy_ms = 0, rate = NULL
                 WHERE video_id = ?1",
                params![id, pipeline],
            )?;
            tx.commit()?;
            // Who is who was worked out from the old tracks.
            let identity = self.identity_dir(id);
            if identity.exists() {
                std::fs::remove_dir_all(identity)?;
            }
            // These are kept by where each box is in the tracks.
            self.forget_faces(id)?;
            self.forget_game(id)?;
        }
        Ok(())
    }

    /// Queues a video to be analysed again from its start. What was found before
    /// stays until the analyser is ready to replace it (`use_pipeline`), so
    /// nothing is lost if the analyser can't run.
    pub fn start_over(&self, id: i64) -> Result<()> {
        self.db.execute(
            "UPDATE jobs SET state = 'queued', wanted = NULL, message = NULL, pipeline = '',
             done_ms = 0, busy_ms = 0, rate = NULL WHERE video_id = ?1",
            [id],
        )?;
        Ok(())
    }

    fn track_file(&self, id: i64, n: u32) -> PathBuf {
        self.dir
            .join("tracks")
            .join(id.to_string())
            .join(format!("{n:05}.arrow"))
    }

    /// Saves one finished segment. The file is complete on disk before the
    /// database mentions it, so stopping at any moment leaves only whole segments.
    pub fn save_segment(
        &mut self,
        id: i64,
        n: u32,
        tracks: &Tracks,
        busy_ms: i64,
        rate: f64,
    ) -> Result<()> {
        let (Some(&first), Some(&last)) = (tracks.times_ms.first(), tracks.times_ms.last()) else {
            return Ok(());
        };
        let file = self.track_file(id, n);
        std::fs::create_dir_all(file.parent().context("no folder")?)?;
        let part = file.with_extension("part");
        arrow::write(&part, tracks)?;
        std::fs::rename(&part, &file).with_context(|| format!("saving {}", file.display()))?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO segments(video_id, n, first_ms, last_ms, frames)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, n, first, last, tracks.times_ms.len() as u32],
        )?;
        tx.execute(
            "UPDATE jobs SET done_ms = ?2, busy_ms = busy_ms + ?3, rate = ?4 WHERE video_id = ?1",
            params![id, last, busy_ms, rate],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn segments(&self, id: i64) -> Result<Vec<Segment>> {
        let mut q = self.db.prepare(
            "SELECT n, first_ms, last_ms, frames FROM segments WHERE video_id = ?1 ORDER BY n",
        )?;
        let rows = q
            .query_map([id], |r| {
                Ok(Segment {
                    n: r.get(0)?,
                    first_ms: r.get(1)?,
                    last_ms: r.get(2)?,
                    frames: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn read_segment(&self, id: i64, n: u32) -> Result<Tracks> {
        arrow::read(&self.track_file(id, n))
    }

    /// Forgets a video and deletes what was made from it. The video itself stays.
    pub fn remove(&mut self, id: i64) -> Result<()> {
        self.drop_video(id)?;
        let tracks = self.dir.join("tracks").join(id.to_string());
        for folder in [tracks, self.identity_dir(id), self.technique_dir(id), self.reconstruction_dir(id)] {
            if folder.exists() {
                std::fs::remove_dir_all(folder)?;
            }
        }
        let sound = self.sound_file(id);
        if sound.exists() {
            std::fs::remove_file(sound)?;
        }
        let looks = self.looks_file(id);
        if looks.exists() {
            std::fs::remove_file(looks)?;
        }
        self.forget_faces(id)?;
        self.forget_game(id)?;
        self.forget_external(id)?;
        let proxy = self.proxy_path(id);
        if proxy.exists() {
            std::fs::remove_file(proxy)?;
        }
        Ok(())
    }
}

/// Writes a file and waits until it is on the disk. Moved into place without
/// that, a file is left the right length and all zeros if the computer goes down
/// in the next half minute.
pub(crate) fn write_through(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    Ok(file.sync_all()?)
}

/// Whether a saved text is one of those: nothing but zeros.
pub(crate) fn blank(text: &str) -> bool {
    text.starts_with('\0')
}

impl Library {
    /// Whether what was worked out from the tracks was lost as the computer went
    /// down. It can be worked out again.
    pub fn lost(&self, id: i64) -> Result<bool> {
        let gone = |file: PathBuf| match std::fs::read(file) {
            Ok(bytes) => Ok(bytes.first() == Some(&0)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(anyhow::Error::from(e)),
        };
        Ok(gone(self.dir.join("games").join(format!("{id}.json")))?
            || gone(self.dir.join("identity").join(id.to_string()).join("people.json"))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vball_core::tracks::{BallRow, POOLED, PersonRow};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vball-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn video() -> NewVideo {
        NewVideo {
            width: 1920,
            height: 1080,
            fps: 60.0,
            duration_s: 10.0,
            start_s: 0.0,
        }
    }

    fn tracks() -> Tracks {
        Tracks {
            times_ms: vec![0, 17, 33],
            balls: vec![BallRow {
                frame: 1,
                source: POOLED,
                x: 0.25,
                y: 0.5,
                score: 0.75,
                votes: 3,
            }],
            people: vec![PersonRow {
                frame: 0,
                x1: 0.1,
                y1: 0.2,
                x2: 0.3,
                y2: 0.9,
                score: 0.5,
                look: [7; vball_core::tracks::LOOK],
            }],
        }
    }

    #[test]
    fn a_match_lost_in_a_crash_counts_as_not_worked_out() {
        let dir = std::env::temp_dir().join(format!("vball-store-lost-{}", std::process::id()));
        let lib = Library::open(&dir).unwrap();
        lib.save_game(7, "{}").unwrap();
        lib.save_identity(7, &[], "{}").unwrap();
        assert!(!lib.lost(7).unwrap() && !lib.lost(8).unwrap());
        std::fs::write(dir.join("games").join("7.json"), [0u8; 90]).unwrap();
        assert!(lib.lost(7).unwrap() && lib.game(7).unwrap().is_none());
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_sound_is_kept_until_the_video_goes() {
        let dir = scratch("sound");
        let mut lib = Library::open(&dir).unwrap();
        let id = lib.add(Path::new("a.mp4"), &video()).unwrap();
        assert!(lib.sound(id).unwrap().is_none() && !lib.sound_is_newer(id));
        let at = |file: PathBuf, seconds: u64| {
            let when = std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
            std::fs::File::options().write(true).open(file).unwrap().set_modified(when).unwrap();
        };
        lib.save_game(id, "{}").unwrap();
        lib.save_sound(id, b"tones").unwrap();
        at(dir.join("games").join(format!("{id}.json")), 60);
        assert_eq!(lib.sound(id).unwrap().as_deref(), Some(&b"tones"[..]));
        assert!(lib.sound_is_newer(id));
        at(lib.sound_file(id), 120);
        assert!(!lib.sound_is_newer(id));
        lib.remove(id).unwrap();
        assert!(lib.sound(id).unwrap().is_none());
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_library_keeps_what_was_saved() {
        let dir = scratch("keeps");
        let mut lib = Library::open(&dir).unwrap();
        let id = lib.add(Path::new("a.mp4"), &video()).unwrap();
        assert_eq!(lib.add(Path::new("a.mp4"), &video()).unwrap(), id);
        lib.save_segment(id, 0, &tracks(), 5, 2.0).unwrap();
        // A half-written file left by a crash is not a segment.
        std::fs::write(lib.track_file(id, 1).with_extension("part"), b"half").unwrap();
        drop(lib);
        let lib = Library::open(&dir).unwrap();
        assert_eq!(lib.list().unwrap().len(), 1);
        let s = lib.segments(id).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].first_ms, s[0].last_ms, s[0].frames), (0, 33, 3));
        assert_eq!(lib.read_segment(id, 0).unwrap(), tracks());
        assert_eq!(lib.get(id).unwrap().job.done_ms, 33);
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn starting_over_replaces_what_was_found_and_keeps_what_the_user_said() {
        let dir = scratch("over");
        let mut lib = Library::open(&dir).unwrap();
        let id = lib.add(Path::new("c.mp4"), &video()).unwrap();
        lib.use_pipeline(id, "one").unwrap();
        lib.save_segment(id, 0, &tracks(), 5, 2.0).unwrap();
        lib.save_identity(id, &[(0, vec![(3, 50)])], "[]").unwrap();
        lib.save_game(id, "{}").unwrap();
        lib.save_faces(id, b"numbers").unwrap();
        lib.set_court(id, "{}").unwrap();
        lib.save_note(id, &[], Some("Sam"), None, None, "[]").unwrap();
        lib.add_edit(id, "{}").unwrap();
        lib.save_external_file(id, "import-1.json", "{}").unwrap();
        lib.set_state(id, State::Done, None).unwrap();
        lib.request(id, Some(Request::Cancel)).unwrap();

        lib.start_over(id).unwrap();
        let job = lib.get(id).unwrap().job;
        assert_eq!((job.state, job.done_ms, job.busy_ms), (State::Queued, 0, 0));
        assert_eq!(lib.requested(id).unwrap(), None);
        // Still there until the analyser has loaded the same models as before.
        assert_eq!(lib.segments(id).unwrap().len(), 1);
        assert!(lib.game(id).unwrap().is_some());
        lib.use_pipeline(id, "one").unwrap();
        assert!(lib.segments(id).unwrap().is_empty());
        assert!(lib.identity(id).unwrap().is_none());
        assert!(lib.game(id).unwrap().is_none());
        assert!(lib.faces(id).unwrap().is_none());

        assert!(lib.court(id).unwrap().is_some());
        assert_eq!(lib.notes(id).unwrap().len(), 1);
        assert_eq!(lib.edits(id).unwrap().len(), 1);
        assert!(lib.external_file(id, "import-1.json").unwrap().is_some());
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_models_discard_old_tracks_and_removal_leaves_nothing() {
        let dir = scratch("pipeline");
        let mut lib = Library::open(&dir).unwrap();
        let id = lib.add(Path::new("b.mp4"), &video()).unwrap();
        lib.use_pipeline(id, "one").unwrap();
        lib.save_segment(id, 0, &tracks(), 5, 2.0).unwrap();
        lib.use_pipeline(id, "one").unwrap();
        assert_eq!(lib.segments(id).unwrap().len(), 1);
        lib.use_pipeline(id, "two").unwrap();
        assert!(lib.segments(id).unwrap().is_empty());
        // Courts, identities and notes go with the video.
        lib.set_court(id, "{}").unwrap();
        lib.save_identity(id, &[(0, vec![(3, 50), (0, 0)])], "[]")
            .unwrap();
        assert_eq!(lib.identity_segment(id, 0).unwrap(), vec![(3, 50), (0, 0)]);
        assert_eq!(lib.identity_segment(id, 1).unwrap(), vec![]);
        lib.save_note(id, &[], Some("Sam"), None, None, "[]").unwrap();
        let first = lib.notes(id).unwrap()[0].id;
        lib.save_note(id, &[first], Some("Alex"), Some(false), Some(2), "[]")
            .unwrap();
        assert_eq!(lib.notes(id).unwrap().len(), 1);
        assert_eq!(lib.notes(id).unwrap()[0].team, Some(2));
        // A library from before teams could be changed gains the column.
        lib.db.execute("ALTER TABLE notes DROP COLUMN team", []).unwrap();
        drop(lib);
        let mut lib = Library::open(&dir).unwrap();
        assert_eq!(lib.notes(id).unwrap()[0].team, None);
        lib.request(id, Some(Request::Pause)).unwrap();
        assert_eq!(lib.requested(id).unwrap(), Some(Request::Pause));
        lib.remove(id).unwrap();
        assert!(lib.list().unwrap().is_empty());
        assert!(!dir.join("tracks").join(id.to_string()).exists());
        assert!(!dir.join("identity").join(id.to_string()).exists());
        assert_eq!(lib.court(id).unwrap(), None);
        assert!(lib.notes(id).unwrap().is_empty());
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
