//! Teams, their rosters and which teams played in each video. Also backing up
//! and restoring the whole library.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Library;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS teams(
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    under18 INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS roster(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    team_id INTEGER NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
    season TEXT NOT NULL DEFAULT '', name TEXT NOT NULL COLLATE NOCASE,
    number TEXT NOT NULL DEFAULT '', position TEXT NOT NULL DEFAULT '',
    height_cm INTEGER, reach_cm INTEGER,
    libero INTEGER NOT NULL DEFAULT 0, captain INTEGER NOT NULL DEFAULT 0,
    UNIQUE(team_id, season, name));
CREATE TABLE IF NOT EXISTS matches(
    video_id INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
    date TEXT NOT NULL DEFAULT '', season TEXT NOT NULL DEFAULT '',
    team1 INTEGER REFERENCES teams(id) ON DELETE SET NULL,
    team2 INTEGER REFERENCES teams(id) ON DELETE SET NULL,
    practice INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS match_results(
    video_id INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
    winner INTEGER NOT NULL CHECK(winner IN (1, 2)));
CREATE TABLE IF NOT EXISTS kits(
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    team_id INTEGER NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
    look BLOB NOT NULL, PRIMARY KEY(video_id, team_id));
-- Moments kept before there were playlists, which took them in: see `playlist`.
CREATE TABLE IF NOT EXISTS marks(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    from_ms INTEGER NOT NULL, to_ms INTEGER NOT NULL,
    playlist TEXT NOT NULL DEFAULT '', comment TEXT NOT NULL DEFAULT '',
    star INTEGER NOT NULL DEFAULT 0, drawing TEXT NOT NULL DEFAULT '');
-- Heights and habits kept by earlier versions to guess names by. Nothing adds to them;
-- they go with their player.
CREATE TABLE IF NOT EXISTS profiles(
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    player_id INTEGER NOT NULL REFERENCES roster(id) ON DELETE CASCADE,
    profile TEXT NOT NULL, PRIMARY KEY(video_id, player_id));
CREATE TABLE IF NOT EXISTS ignored_sides(
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    side INTEGER NOT NULL, PRIMARY KEY(video_id, side));
-- Sides the user said are of interest, which would otherwise be ignored.
CREATE TABLE IF NOT EXISTS kept_sides(
    video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    side INTEGER NOT NULL, PRIMARY KEY(video_id, side));
CREATE TABLE IF NOT EXISTS ignored_teams(
    team_id INTEGER PRIMARY KEY REFERENCES teams(id) ON DELETE CASCADE);
";

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct Team {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    /// Faces are blurred in anything exported that shows this team.
    pub under18: bool,
}

/// One player on a team's roster for a season.
#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct RosterEntry {
    /// 0 for one not yet saved.
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub team: i64,
    pub season: String,
    pub name: String,
    pub number: String,
    pub position: String,
    pub height_cm: Option<u32>,
    pub reach_cm: Option<u32>,
    pub libero: bool,
    pub captain: bool,
}

/// Which teams a video shows, and when it was.
#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct MatchInfo {
    #[ts(type = "number")]
    pub video: i64,
    /// As the user wrote it; `YYYY-MM-DD` sorts properly.
    pub date: String,
    pub season: String,
    /// The library teams that are teams 1 and 2 of this video.
    #[ts(type = "number | null")]
    pub team1: Option<i64>,
    #[ts(type = "number | null")]
    pub team2: Option<i64>,
    /// Practice: no score is kept.
    pub practice: bool,
    /// Sides whose players aren't of interest: ticked for this video, or for the
    /// team in every video. Read here; changed only with `save_ignored`. As the
    /// library has it this is only what was ticked; the analyser's `ignored` adds
    /// a side whose team it doesn't know.
    #[serde(default)]
    pub ignored: [bool; 2],
}

fn team(r: &Row) -> rusqlite::Result<Team> {
    Ok(Team {
        id: r.get(0)?,
        name: r.get(1)?,
        under18: r.get(2)?,
    })
}

fn player(r: &Row) -> rusqlite::Result<RosterEntry> {
    Ok(RosterEntry {
        id: r.get(0)?,
        team: r.get(1)?,
        season: r.get(2)?,
        name: r.get(3)?,
        number: r.get(4)?,
        position: r.get(5)?,
        height_cm: r.get(6)?,
        reach_cm: r.get(7)?,
        libero: r.get(8)?,
        captain: r.get(9)?,
    })
}

const PLAYER: &str = "SELECT id, team_id, season, name, number, position, height_cm, reach_cm,
    libero, captain FROM roster";

impl Library {
    pub fn teams(&self) -> Result<Vec<Team>> {
        let mut q = self
            .db
            .prepare("SELECT id, name, under18 FROM teams ORDER BY name")?;
        let rows = q.query_map([], team)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// The team of this name, made if there is none.
    pub fn team_named(&self, name: &str) -> Result<i64> {
        let name = name.trim();
        ensure!(!name.is_empty(), "a team needs a name");
        self.db.execute(
            "INSERT OR IGNORE INTO teams(name) VALUES (?1)",
            params![name],
        )?;
        Ok(self
            .db
            .query_row("SELECT id FROM teams WHERE name = ?1", [name], |r| r.get(0))?)
    }

    pub fn save_team(&self, team: &Team) -> Result<()> {
        ensure!(!team.name.trim().is_empty(), "a team needs a name");
        self.db
            .execute(
                "UPDATE teams SET name = ?2, under18 = ?3 WHERE id = ?1",
                params![team.id, team.name.trim(), team.under18],
            )
            .context("there is already a team of that name")?;
        Ok(())
    }

    /// Forgets a team and its roster. Its videos stay.
    pub fn remove_team(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM teams WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn roster(&self, team: i64) -> Result<Vec<RosterEntry>> {
        let mut q = self.db.prepare(&format!(
            "{PLAYER} WHERE team_id = ?1 ORDER BY season DESC, name"
        ))?;
        let rows = q
            .query_map([team], player)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn roster_entry(&self, id: i64) -> Result<Option<RosterEntry>> {
        Ok(self
            .db
            .query_row(&format!("{PLAYER} WHERE id = ?1"), [id], player)
            .optional()?)
    }

    /// Adds a player, or changes one. A new player with the name of one already
    /// on the season's roster changes that one.
    pub fn save_player(&self, p: &RosterEntry) -> Result<i64> {
        let name = p.name.trim();
        ensure!(!name.is_empty(), "a player needs a name");
        let id = if p.id > 0 {
            Some(p.id)
        } else {
            self.db
                .query_row(
                    "SELECT id FROM roster WHERE team_id = ?1 AND season = ?2 AND name = ?3",
                    params![p.team, p.season, name],
                    |r| r.get(0),
                )
                .optional()?
        };
        match id {
            Some(id) => {
                self.db
                    .execute(
                        "UPDATE roster SET name = ?2, number = ?3, position = ?4, height_cm = ?5,
                     reach_cm = ?6, libero = ?7, captain = ?8 WHERE id = ?1",
                        params![
                            id,
                            name,
                            p.number.trim(),
                            p.position.trim(),
                            p.height_cm,
                            p.reach_cm,
                            p.libero,
                            p.captain
                        ],
                    )
                    .context("there is already a player of that name")?;
                Ok(id)
            }
            None => {
                self.db.execute(
                    "INSERT INTO roster(team_id, season, name, number, position, height_cm,
                     reach_cm, libero, captain) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        p.team,
                        p.season,
                        name,
                        p.number.trim(),
                        p.position.trim(),
                        p.height_cm,
                        p.reach_cm,
                        p.libero,
                        p.captain
                    ],
                )?;
                Ok(self.db.last_insert_rowid())
            }
        }
    }

    pub fn remove_player(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM roster WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Whether the teams of a video, or of others of its match, have been settled,
    /// even as none.
    pub fn match_saved(&self, video: i64) -> Result<bool> {
        for part in self.parts(video)? {
            if self.own_info(part.video)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a team is one whose players aren't of interest, in any video.
    pub fn team_ignored(&self, team: i64) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT 1 FROM ignored_teams WHERE team_id = ?1", [team], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Whether one side of a video, whoever it is, was said to be ignored or not.
    /// `None` if nothing was said, here or in others of its match.
    pub fn side_choice(&self, video: i64, side: usize) -> Result<Option<bool>> {
        let mut said = self.own_choice(video, side)?;
        for (other, turned) in self.others(video)? {
            if said.is_none() {
                said = self.own_choice(other, if turned { 1 - side } else { side })?;
            }
        }
        Ok(said)
    }

    fn own_choice(&self, video: i64, side: usize) -> Result<Option<bool>> {
        Ok(self
            .db
            .query_row(
                "SELECT 1 FROM ignored_sides WHERE video_id = ?1 AND side = ?2
                 UNION ALL SELECT 0 FROM kept_sides WHERE video_id = ?1 AND side = ?2",
                params![video, side as i64 + 1],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Says which sides of a video aren't of interest. A side with a named team
    /// is remembered by the team, so that it holds in every video; one without
    /// is remembered for this match only, and with `None` nothing is said of it.
    pub fn save_ignored(&self, video: i64, teams: [Option<i64>; 2], ignored: [Option<bool>; 2]) -> Result<()> {
        self.save_own_ignored(video, teams, ignored)?;
        for (other, turned) in self.others(video)? {
            let [a, b] = ignored;
            let [c, d] = teams;
            if turned {
                self.save_own_ignored(other, [d, c], [b, a])?;
            } else {
                self.save_own_ignored(other, teams, ignored)?;
            }
        }
        Ok(())
    }

    fn save_own_ignored(&self, video: i64, teams: [Option<i64>; 2], ignored: [Option<bool>; 2]) -> Result<()> {
        for (side, (team, said)) in teams.into_iter().zip(ignored).enumerate() {
            let here = params![video, side as i64 + 1];
            self.db.execute("DELETE FROM ignored_sides WHERE video_id = ?1 AND side = ?2", here)?;
            self.db.execute("DELETE FROM kept_sides WHERE video_id = ?1 AND side = ?2", here)?;
            match (team, said) {
                (Some(team), Some(true)) => self.db.execute("INSERT OR IGNORE INTO ignored_teams(team_id) VALUES (?1)", [team])?,
                (Some(team), Some(false)) => self.db.execute("DELETE FROM ignored_teams WHERE team_id = ?1", [team])?,
                (None, Some(true)) => self.db.execute("INSERT INTO ignored_sides(video_id, side) VALUES (?1, ?2)", here)?,
                (None, Some(false)) => self.db.execute("INSERT INTO kept_sides(video_id, side) VALUES (?1, ?2)", here)?,
                (_, None) => 0,
            };
        }
        Ok(())
    }

    /// What is known of the match a video shows. The videos of a group are one
    /// match, so what was said of one counts for any that say nothing.
    pub fn match_info(&self, video: i64) -> Result<MatchInfo> {
        let own = self.own_info(video)?;
        let mut practice = own.as_ref().map(|i| i.practice);
        let mut info = own.unwrap_or(MatchInfo { video, ..MatchInfo::default() });
        for (other, turned) in self.others(video)? {
            let Some(said) = self.own_info(other)? else { continue };
            let [one, two] = if turned { [said.team2, said.team1] } else { [said.team1, said.team2] };
            if info.team1.is_none() && one != info.team2 {
                info.team1 = one;
            }
            if info.team2.is_none() && two != info.team1 {
                info.team2 = two;
            }
            if info.date.is_empty() {
                info.date = said.date;
            }
            if info.season.is_empty() {
                info.season = said.season;
            }
            practice = practice.or(Some(said.practice));
        }
        info.practice = practice.unwrap_or(false);
        for (side, team) in [info.team1, info.team2].into_iter().enumerate() {
            info.ignored[side] = self.side_choice(video, side)? == Some(true)
                || match team {
                    Some(team) => self.team_ignored(team)?,
                    None => false,
                };
        }
        Ok(info)
    }

    /// What was said of one video, whatever match it is part of.
    fn own_info(&self, video: i64) -> Result<Option<MatchInfo>> {
        Ok(self
            .db
            .query_row(
                "SELECT date, season, team1, team2, practice FROM matches WHERE video_id = ?1",
                [video],
                |r| {
                    Ok(MatchInfo {
                        video,
                        date: r.get(0)?,
                        season: r.get(1)?,
                        team1: r.get(2)?,
                        team2: r.get(3)?,
                        practice: r.get(4)?,
                        ignored: [false; 2],
                    })
                },
            )
            .optional()?)
    }

    /// Records what is known of the match a video shows. Others of its videos that
    /// say something else are put right. A team they don't name isn't written there:
    /// which videos name it is what tells the sides of each apart.
    pub fn save_match_info(&self, m: &MatchInfo) -> Result<()> {
        ensure!(
            m.team1.is_none() || m.team1 != m.team2,
            "the two sides can't be the same team"
        );
        self.save_own_info(m.video, [m.team1, m.team2], m)?;
        for (other, turned) in self.others(m.video)? {
            if let Some(had) = self.own_info(other)? {
                let [one, two] = if turned { [m.team2, m.team1] } else { [m.team1, m.team2] };
                self.save_own_info(other, [had.team1.and(one), had.team2.and(two)], m)?;
            }
        }
        Ok(())
    }

    /// The teams a video names itself, whatever match it is part of.
    pub fn own_teams(&self, video: i64) -> Result<[Option<i64>; 2]> {
        Ok(self.own_info(video)?.map_or([None, None], |i| [i.team1, i.team2]))
    }

    /// Changes over which side of a video is which of its own teams.
    pub fn swap_own_teams(&self, video: i64) -> Result<()> {
        self.db.execute("UPDATE matches SET team1 = team2, team2 = team1 WHERE video_id = ?1", [video])?;
        Ok(())
    }

    fn save_own_info(&self, video: i64, teams: [Option<i64>; 2], m: &MatchInfo) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO matches(video_id, date, season, team1, team2, practice)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![video, m.date.trim(), m.season.trim(), teams[0], teams[1], m.practice],
        )?;
        Ok(())
    }

    /// The user can supply a result even when the recording ends early.
    /// Store the side, so renaming either team keeps the same result. The videos
    /// of a group have one result between them.
    pub fn match_winner(&self, video: i64) -> Result<Option<u8>> {
        if let Some(of_group) = self.group_winner(video)? {
            return Ok(of_group);
        }
        Ok(self
            .db
            .query_row(
                "SELECT winner FROM match_results WHERE video_id = ?1",
                [video],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_match_winner(&self, video: i64, winner: Option<u8>) -> Result<()> {
        if self.set_group_winner(video, winner)? {
            return Ok(());
        }
        if let Some(side) = winner {
            self.db.execute(
                "INSERT OR REPLACE INTO match_results(video_id, winner) VALUES (?1, ?2)",
                params![video, side],
            )?;
        } else {
            self.db
                .execute("DELETE FROM match_results WHERE video_id = ?1", [video])?;
        }
        Ok(())
    }

    /// The colours a team wore in a video.
    pub fn save_kit(&self, video: i64, team: i64, look: &[u8]) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO kits(video_id, team_id, look) VALUES (?1, ?2, ?3)",
            params![video, team, look],
        )?;
        Ok(())
    }

    /// (video, team, colours) for every team seen in any video.
    pub fn kits(&self) -> Result<Vec<(i64, i64, Vec<u8>)>> {
        let mut q = self
            .db
            .prepare("SELECT video_id, team_id, look FROM kits")?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Rewrites the database so that deleted rows don't linger in its file.
    pub fn compact(&self) -> Result<()> {
        self.db
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    /// Wipes what some people in a segment looked like.
    pub fn blank_looks(&self, id: i64, n: u32, rows: &[usize]) -> Result<()> {
        let file = self.track_file(id, n);
        let mut tracks = crate::arrow::read(&file)?;
        for &row in rows {
            if let Some(p) = tracks.people.get_mut(row) {
                p.look.fill(0);
            }
        }
        let part = file.with_extension("part");
        crate::arrow::write(&part, &tracks)?;
        std::fs::rename(&part, &file).with_context(|| format!("saving {}", file.display()))
    }

    /// Copies everything but the videos and their playback copies into a new
    /// folder inside `to`, and returns it.
    pub fn backup(&self, to: &Path) -> Result<PathBuf> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let into = to.join(format!("vball-backup-{now}"));
        ensure!(!into.exists(), "{} already exists", into.display());
        std::fs::create_dir_all(&into)?;
        let db = into.join("library.db");
        let db = db.to_str().context("the folder's name is not valid text")?;
        self.db.execute("VACUUM INTO ?1", [db])?;
        for part in PARTS {
            copy_folder(&self.dir.join(part), &into.join(part))?;
        }
        Ok(into)
    }
}

/// The folders of a library that a backup holds besides the database.
const PARTS: [&str; 7] = ["tracks", "identity", "games", "external", "technique", "looks", "sound"];

/// Puts a backup in place of the library in `into`, which nothing may have
/// open. What was there is kept in a folder beside it, returned.
pub fn restore(from: &Path, into: &Path) -> Result<PathBuf> {
    ensure!(
        from.join("library.db").is_file(),
        "{} is not a backup of a library: it has no library.db",
        from.display()
    );
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let kept = into.join(format!("before-restore-{now}"));
    std::fs::create_dir_all(&kept)?;
    let same: HashSet<Listed> = listed(&into.join("library.db"))?
        .intersection(&listed(&from.join("library.db"))?)
        .cloned()
        .collect();
    let mut moved = Vec::new();
    if let Err(e) = swap(from, into, &kept, &same, &mut moved) {
        // Put back as it was: half of one library and half of another is neither.
        for (was, aside) in moved.iter().rev() {
            if was.is_dir() {
                std::fs::remove_dir_all(was)?;
            } else if was.exists() {
                std::fs::remove_file(was)?;
            }
            std::fs::rename(aside, was).with_context(|| format!("putting {} back", was.display()))?;
        }
        let _ = std::fs::remove_dir_all(&kept);
        return Err(e.context("the backup wasn't restored, and the library is as it was"));
    }
    // Measurements of faces are in no backup, and these are of other videos.
    // They are read from the videos again.
    let faces = into.join("faces");
    if faces.exists() {
        std::fs::remove_dir_all(faces)?;
    }
    Ok(kept)
}

/// Moves the library out of the way and the backup into its place, noting what
/// was moved from where to where. `same` are the videos in both.
fn swap(from: &Path, into: &Path, kept: &Path, same: &HashSet<Listed>, moved: &mut Vec<(PathBuf, PathBuf)>) -> Result<()> {
    let mut aside = |old: PathBuf, new: PathBuf| -> Result<()> {
        std::fs::rename(&old, &new).with_context(|| format!("moving {} out of the way", old.display()))?;
        moved.push((old, new));
        Ok(())
    };
    for part in PARTS
        .iter()
        .chain(&["library.db", "library.db-wal", "library.db-shm"])
    {
        let old = into.join(part);
        if old.exists() {
            aside(old, kept.join(part))?;
        }
    }
    // These are in no backup. One made of a video the backup doesn't have would
    // be shown for the next video added, which is given that one's number.
    for part in ["proxies", "reconstruction", "court-pictures"] {
        let Ok(files) = std::fs::read_dir(into.join(part)) else { continue };
        for file in files {
            let file = file?;
            let name = file.file_name();
            let number: String = name.to_string_lossy().chars().take_while(char::is_ascii_digit).collect();
            if !same.iter().any(|(id, ..)| id.to_string() == number) {
                std::fs::create_dir_all(kept.join(part))?;
                aside(file.path(), kept.join(part).join(name))?;
            }
        }
    }
    std::fs::copy(from.join("library.db"), into.join("library.db"))?;
    for part in PARTS {
        copy_folder(&from.join(part), &into.join(part))?;
    }
    Ok(())
}

/// A video's number, where it is, and when it was added.
type Listed = (i64, String, i64);

fn listed(db: &Path) -> Result<HashSet<Listed>> {
    if !db.is_file() {
        return Ok(HashSet::new());
    }
    let db = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut q = db.prepare("SELECT id, path, added_ms FROM videos")?;
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    for item in std::fs::read_dir(from)? {
        let item = item?;
        let target = to.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy_folder(&item.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(item.path(), &target)
                .with_context(|| format!("copying {}", item.path().display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewVideo;

    #[test]
    fn teams_and_rosters_are_kept_and_restored() {
        let root = std::env::temp_dir().join(format!("vball-season-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (dir, out) = (root.join("library"), root.join("backups"));
        let mut lib = Library::open(&dir).unwrap();
        let video = lib
            .add(
                Path::new("a.mp4"),
                &NewVideo {
                    width: 1920,
                    height: 1080,
                    fps: 60.0,
                    duration_s: 10.0,
                    start_s: 0.0,
                },
            )
            .unwrap();
        let team = lib.team_named("Hawks").unwrap();
        assert_eq!(lib.team_named(" hawks ").unwrap(), team);
        let mut p = RosterEntry {
            team,
            name: "Ana".into(),
            ..RosterEntry::default()
        };
        let ana = lib.save_player(&p).unwrap();
        p.height_cm = Some(180);
        assert_eq!(lib.save_player(&p).unwrap(), ana);
        assert_eq!(lib.roster(team).unwrap()[0].height_cm, Some(180));
        let info = MatchInfo {
            video,
            team1: Some(team),
            date: "2026-01-31".into(),
            ..MatchInfo::default()
        };
        assert!(!lib.match_saved(video).unwrap());
        lib.save_match_info(&info).unwrap();
        assert!(lib.match_saved(video).unwrap());
        assert_eq!(lib.match_info(video).unwrap(), info);
        assert_eq!(lib.match_winner(video).unwrap(), None);
        assert!(lib.set_match_winner(video, Some(3)).is_err());
        lib.set_match_winner(video, Some(2)).unwrap();
        // A named side is ignored by its team; an unnamed one in this video only.
        assert_eq!(lib.side_choice(video, 1).unwrap(), None);
        lib.save_ignored(video, [Some(team), None], [Some(true); 2]).unwrap();
        assert_eq!(lib.match_info(video).unwrap().ignored, [true, true]);
        assert!(lib.team_ignored(team).unwrap() && lib.side_choice(video, 0).unwrap().is_none());
        assert_eq!(lib.side_choice(video, 1).unwrap(), Some(true));
        lib.save_ignored(video, [Some(team), None], [Some(false); 2]).unwrap();
        assert_eq!(lib.side_choice(video, 1).unwrap(), Some(false));
        assert_eq!(lib.match_info(video).unwrap(), info);
        assert!(
            lib.save_match_info(&MatchInfo {
                team2: Some(team),
                ..info.clone()
            })
            .is_err()
        );
        lib.save_game(video, "{}").unwrap();
        lib.save_external_index(video, "{}").unwrap();
        lib.save_technique(video, "100-1", b"{}").unwrap();
        lib.save_faces(video, b"numbers").unwrap();

        let copy = lib.backup(&out).unwrap();
        lib.remove_team(team).unwrap();
        // One of a video the backup has, and one of a video added since.
        std::fs::create_dir_all(dir.join("proxies")).unwrap();
        let proxy = |id: i64| dir.join("proxies").join(format!("{id}.mp4"));
        std::fs::write(proxy(video), "this").unwrap();
        std::fs::write(proxy(video + 1), "another").unwrap();
        assert_eq!(lib.match_info(video).unwrap().team1, None);
        drop(lib);
        let kept = restore(&copy, &dir).unwrap();
        assert!(kept.join("library.db").is_file());
        assert!(proxy(video).is_file() && !proxy(video + 1).exists());
        assert!(kept.join("proxies").join(format!("{}.mp4", video + 1)).is_file());
        let lib = Library::open(&dir).unwrap();
        assert_eq!(lib.teams().unwrap().len(), 1);
        assert_eq!(lib.match_info(video).unwrap().team1, Some(team));
        assert_eq!(lib.match_winner(video).unwrap(), Some(2));
        lib.set_match_winner(video, None).unwrap();
        assert_eq!(lib.match_winner(video).unwrap(), None);
        assert_eq!(lib.game(video).unwrap().as_deref(), Some("{}"));
        assert_eq!(lib.external_index(video).unwrap().as_deref(), Some("{}"));
        assert!(lib.technique(video, "100-1").unwrap().is_some());
        // Faces are never put in a backup, nor left for another library's videos.
        assert!(!copy.join("faces").exists());
        assert_eq!(lib.faces(video).unwrap(), None);
        assert!(restore(&out, &dir).is_err());
        drop(lib);
        // One that can't be finished leaves the library as it was. Windows won't
        // move a folder with a file open in it.
        #[cfg(windows)]
        {
            std::fs::create_dir_all(dir.join("sound")).unwrap();
            let open = std::fs::File::create(dir.join("sound").join("open")).unwrap();
            assert!(restore(&copy, &dir).is_err());
            drop(open);
            let lib = Library::open(&dir).unwrap();
            assert_eq!(lib.game(video).unwrap().as_deref(), Some("{}"));
            assert_eq!(lib.match_winner(video).unwrap(), None);
            assert!(proxy(video).is_file());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
