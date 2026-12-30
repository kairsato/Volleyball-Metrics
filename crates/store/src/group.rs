//! Groups: several videos that are one match, in the order they were played. A
//! group only says which videos belong together. Nothing of theirs is copied or
//! changed, so taking a group apart leaves every video as it was.
//!
//! Each video numbers its two teams for itself. A group's numbering is that of its
//! first video, and a video whose teams are the other way round is `turned`.
//! Everything asked by a video's number here is in that video's own numbering.

use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Library;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS groups(
    id INTEGER PRIMARY KEY AUTOINCREMENT, winner INTEGER CHECK(winner IN (1, 2)));
CREATE TABLE IF NOT EXISTS group_parts(
    video_id INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    place INTEGER NOT NULL, carries_on INTEGER NOT NULL DEFAULT 0,
    turned INTEGER NOT NULL DEFAULT 0, said INTEGER NOT NULL DEFAULT 0);
";

/// Where a video is in a group.
#[derive(Serialize, TS, Clone, Copy, Debug, PartialEq)]
pub struct InGroup {
    #[ts(type = "number")]
    pub id: i64,
    /// 0 for the first video.
    pub place: u32,
    pub carries_on: bool,
    pub turned: bool,
    pub said: bool,
}

/// One video of a group.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    #[ts(type = "number")]
    pub video: i64,
    /// The score goes on from the video before. Otherwise a new set starts.
    pub carries_on: bool,
    /// Its team 1 is the group's team 2.
    pub turned: bool,
    /// The user said which team is which. Otherwise the app works it out.
    pub said: bool,
}

const PARTS: &str = "SELECT video_id, carries_on, turned, said FROM group_parts WHERE group_id = ?1 ORDER BY place";

fn parts_of(db: &Connection, group: i64) -> Result<Vec<Part>> {
    let mut q = db.prepare(PARTS)?;
    let rows = q
        .query_map([group], |r| Ok(Part { video: r.get(0)?, carries_on: r.get(1)?, turned: r.get(2)?, said: r.get(3)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn group_of(db: &Connection, video: i64) -> Result<Option<i64>> {
    Ok(db.query_row("SELECT group_id FROM group_parts WHERE video_id = ?1", [video], |r| r.get(0)).optional()?)
}

/// Writes a group's videos, numbered from the first, whose teams are the group's.
fn write(db: &Connection, group: i64, parts: &[Part]) -> Result<()> {
    let first = parts.first().is_some_and(|p| p.turned);
    db.execute("DELETE FROM group_parts WHERE group_id = ?1", [group])?;
    for (place, p) in parts.iter().enumerate() {
        db.execute(
            "INSERT OR REPLACE INTO group_parts(video_id, group_id, place, carries_on, turned, said)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![p.video, group, place as i64, p.carries_on && place > 0, p.turned != first, p.said && place > 0],
        )?;
    }
    if first {
        db.execute("UPDATE groups SET winner = 3 - winner WHERE id = ?1", [group])?;
    }
    Ok(())
}

/// Puts a group right after one of its videos has left it: one video is no group,
/// and a score can't go on from a video that is gone.
fn tidy(db: &Connection, group: i64, before: &[Part]) -> Result<()> {
    let left = parts_of(db, group)?;
    if left.len() < 2 {
        db.execute("DELETE FROM groups WHERE id = ?1", [group])?;
        return Ok(());
    }
    if left.len() == before.len() {
        return Ok(());
    }
    let after = |video: i64| before.iter().position(|p| p.video == video).and_then(|i| before.get(i.checked_sub(1)?)).map(|p| p.video);
    let parts: Vec<Part> = left
        .iter()
        .enumerate()
        .map(|(i, p)| Part { carries_on: p.carries_on && i > 0 && after(p.video) == Some(left[i - 1].video), ..*p })
        .collect();
    write(db, group, &parts)?;
    // What the user said of the result was about all of the videos.
    db.execute("UPDATE groups SET winner = NULL WHERE id = ?1", [group])?;
    Ok(())
}

impl Library {
    /// The videos of the match a video is part of, in order. Only that video if it
    /// is in no group.
    pub fn parts(&self, video: i64) -> Result<Vec<Part>> {
        match group_of(&self.db, video)? {
            Some(group) => parts_of(&self.db, group),
            None => Ok(vec![Part { video, ..Part::default() }]),
        }
    }

    /// The other videos of the match a video is part of, and whether their teams
    /// are the other way round from its own.
    pub(crate) fn others(&self, video: i64) -> Result<Vec<(i64, bool)>> {
        let parts = self.parts(video)?;
        let own = parts.iter().any(|p| p.video == video && p.turned);
        Ok(parts.iter().filter(|p| p.video != video).map(|p| (p.video, p.turned != own)).collect())
    }

    /// Makes one match of these videos, in this order. Videos that are in a group
    /// already leave it for this one.
    pub fn save_group(&mut self, parts: &[Part]) -> Result<i64> {
        ensure!(parts.len() > 1, "a group needs at least two videos");
        let mut ids: Vec<i64> = parts.iter().map(|p| p.video).collect();
        ids.sort_unstable();
        ids.dedup();
        ensure!(ids.len() == parts.len(), "a video can only be in a group once");
        let tx = self.db.transaction()?;
        let mut had: Vec<(i64, Vec<Part>)> = Vec::new();
        for p in parts {
            if let Some(group) = group_of(&tx, p.video)?
                && !had.iter().any(|h| h.0 == group)
            {
                had.push((group, parts_of(&tx, group)?));
            }
        }
        // The same videos in another order are the same group, with the result it had.
        let again = had.iter().find(|(_, old)| old.len() == parts.len() && old.iter().all(|p| ids.contains(&p.video)));
        let group = match again {
            Some((group, old)) => {
                let was = old.iter().find(|p| p.video == parts[0].video).is_some_and(|p| p.turned);
                if was != parts[0].turned {
                    tx.execute("UPDATE groups SET winner = 3 - winner WHERE id = ?1", [group])?;
                }
                *group
            }
            None => {
                tx.execute("INSERT INTO groups(winner) VALUES (NULL)", [])?;
                tx.last_insert_rowid()
            }
        };
        write(&tx, group, parts)?;
        for (old, before) in had.iter().filter(|h| h.0 != group) {
            tidy(&tx, *old, before)?;
        }
        tx.commit()?;
        Ok(group)
    }

    /// Takes a group apart. Its videos are matches of their own again.
    pub fn ungroup(&self, group: i64) -> Result<()> {
        self.db.execute("DELETE FROM groups WHERE id = ?1", [group])?;
        Ok(())
    }

    /// Says whether a video's teams are the other way round from its group's, as
    /// worked out. What the user said stays.
    pub fn turn_part(&self, video: i64, turned: bool) -> Result<()> {
        self.db.execute(
            "UPDATE group_parts SET turned = ?2 WHERE video_id = ?1 AND said = 0 AND place > 0",
            params![video, turned],
        )?;
        Ok(())
    }

    /// Who the user said won a video's group, in the video's own numbering.
    pub(crate) fn group_winner(&self, video: i64) -> Result<Option<Option<u8>>> {
        Ok(self
            .db
            .query_row(
                "SELECT CASE p.turned WHEN 1 THEN 3 - g.winner ELSE g.winner END
                 FROM group_parts p JOIN groups g ON g.id = p.group_id WHERE p.video_id = ?1",
                [video],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Whether the video was in a group, whose result this now is.
    pub(crate) fn set_group_winner(&self, video: i64, winner: Option<u8>) -> Result<bool> {
        let changed = self.db.execute(
            "UPDATE groups SET winner = (SELECT CASE turned WHEN 1 THEN 3 - ?2 ELSE ?2 END FROM group_parts WHERE video_id = ?1)
             WHERE id = (SELECT group_id FROM group_parts WHERE video_id = ?1)",
            params![video, winner],
        )?;
        Ok(changed > 0)
    }

    /// Takes a video out of the library's list, and puts right the group it was in.
    pub(crate) fn drop_video(&mut self, video: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        let group = group_of(&tx, video)?;
        let before = group.map_or_else(|| Ok(Vec::new()), |g| parts_of(&tx, g))?;
        tx.execute("DELETE FROM videos WHERE id = ?1", [video])?;
        if let Some(group) = group {
            tidy(&tx, group, &before)?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::{MatchInfo, NewVideo};

    fn library(name: &str, videos: usize) -> (PathBuf, Library, Vec<i64>) {
        let dir = std::env::temp_dir().join(format!("vball-group-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut lib = Library::open(&dir).unwrap();
        let new = NewVideo { width: 1920, height: 1080, fps: 60.0, duration_s: 10.0, start_s: 0.0 };
        let ids = (0..videos).map(|n| lib.add(Path::new(&format!("{n}.mp4")), &new).unwrap()).collect();
        (dir, lib, ids)
    }

    fn part(video: i64) -> Part {
        Part { video, ..Part::default() }
    }

    fn order(lib: &Library, video: i64) -> Vec<i64> {
        lib.parts(video).unwrap().iter().map(|p| p.video).collect()
    }

    #[test]
    fn videos_are_grouped_in_order_and_taken_apart_again() {
        let (dir, mut lib, v) = library("order", 4);
        assert_eq!(lib.parts(v[0]).unwrap(), vec![part(v[0])]);
        assert!(lib.save_group(&[part(v[0])]).is_err());
        assert!(lib.save_group(&[part(v[0]), part(v[0])]).is_err());
        let group = lib.save_group(&[part(v[2]), part(v[0]), Part { carries_on: true, ..part(v[1]) }]).unwrap();
        assert_eq!(order(&lib, v[1]), [v[2], v[0], v[1]]);
        let of = |lib: &Library, id| lib.get(id).unwrap().group;
        assert_eq!(of(&lib, v[1]), Some(InGroup { id: group, place: 2, carries_on: true, turned: false, said: false }));
        assert_eq!(of(&lib, v[3]), None);
        // Another order is the same group; another video makes it a new one.
        lib.set_match_winner(v[0], Some(2)).unwrap();
        assert_eq!(lib.save_group(&[part(v[0]), part(v[1]), part(v[2])]).unwrap(), group);
        assert_eq!(lib.match_winner(v[2]).unwrap(), Some(2));
        let bigger = lib.save_group(&[part(v[0]), part(v[1]), part(v[2]), part(v[3])]).unwrap();
        assert!(bigger != group && lib.match_winner(v[0]).unwrap().is_none());
        // One leaves for another group, and then there is nobody left to be with.
        lib.save_group(&[part(v[0]), part(v[1])]).unwrap();
        assert_eq!(order(&lib, v[3]), [v[2], v[3]]);
        lib.remove(v[3]).unwrap();
        assert_eq!(of(&lib, v[2]), None);
        lib.ungroup(of(&lib, v[0]).unwrap().id).unwrap();
        assert!(lib.list().unwrap().iter().all(|e| e.group.is_none()));
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_was_said_of_one_video_holds_for_its_match() {
        let (dir, mut lib, v) = library("info", 3);
        let [hawks, owls] = ["Hawks", "Owls"].map(|n| lib.team_named(n).unwrap());
        let says = |lib: &Library, video, team1, team2| {
            lib.save_match_info(&MatchInfo { video, team1, team2, ..MatchInfo::default() }).unwrap();
        };
        says(&lib, v[0], Some(hawks), None);
        says(&lib, v[1], Some(owls), None);
        lib.save_group(&[part(v[0]), Part { turned: true, ..part(v[1]) }, part(v[2])]).unwrap();
        let teams = |lib: &Library, video| {
            let info = lib.match_info(video).unwrap();
            [info.team1, info.team2]
        };
        assert_eq!(teams(&lib, v[0]), [Some(hawks), Some(owls)]);
        assert_eq!(teams(&lib, v[1]), [Some(owls), Some(hawks)]);
        assert_eq!(teams(&lib, v[2]), [Some(hawks), Some(owls)]);
        // The result and what is saved are said in the video's own numbering.
        lib.set_match_winner(v[1], Some(1)).unwrap();
        assert_eq!([v[0], v[1]].map(|id| lib.match_winner(id).unwrap()), [Some(2), Some(1)]);
        let mut info = lib.match_info(v[1]).unwrap();
        info.date = "2026-08-26".into();
        info.team1 = None;
        lib.save_match_info(&info).unwrap();
        assert_eq!(teams(&lib, v[0]), [Some(hawks), None]);
        assert_eq!(lib.match_info(v[2]).unwrap().date, "2026-08-26");
        lib.save_ignored(v[1], [None, Some(hawks)], [Some(true), None]).unwrap();
        assert_eq!(lib.side_choice(v[2], 1).unwrap(), Some(true));
        assert_eq!(lib.match_info(v[0]).unwrap().ignored, [false, true]);
        // A turned video that comes first gives the group its numbering.
        let parts = lib.parts(v[0]).unwrap();
        lib.save_group(&[parts[1], parts[0], parts[2]]).unwrap();
        let turned: Vec<bool> = lib.parts(v[0]).unwrap().iter().map(|p| p.turned).collect();
        assert_eq!(turned, [false, true, true]);
        assert_eq!([v[0], v[1]].map(|id| lib.match_winner(id).unwrap()), [Some(2), Some(1)]);
        lib.remove(v[1]).unwrap();
        let turned: Vec<bool> = lib.parts(v[0]).unwrap().iter().map(|p| p.turned).collect();
        assert_eq!(turned, [false, false]);
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
