//! Matches in several videos: which team is which in each, one score counted
//! through them all, and one set of statistics.
//!
//! Each video goes on numbering its teams, people and times for itself. What is
//! read here by a video's number is in that video's own numbering, unless it says
//! that it is in the match's: that of its first video.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use anyhow::{Result, bail};
use serde::Serialize;
use ts_rs::TS;
use vball_core::rules::{Count, Rules, Standing};
use vball_events::game::{Game, Rally};
use vball_events::why::explain;
use vball_stats::acts::Seen;
use vball_store::{Library, Part};

use crate::events::saved;
use crate::season::{alike, kit};

/// The other of teams 1 and 2.
pub fn other(team: u8) -> u8 {
    match team {
        1 => 2,
        2 => 1,
        none => none,
    }
}

/// A pair given for teams 1 and 2, the other way round if `turned`.
pub fn pair<T>([a, b]: [T; 2], turned: bool) -> [T; 2] {
    if turned { [b, a] } else { [a, b] }
}

/// Whether a video's team 1 is team 2 of the match it is part of.
pub fn turned(library: &Library, id: i64) -> Result<bool> {
    Ok(library.parts(id)?.iter().any(|p| p.video == id && p.turned))
}

/// What to put after the number of someone nobody has named, as each video of a
/// match numbers people for itself.
pub fn suffix(library: &Library, id: i64) -> Result<String> {
    let parts = library.parts(id)?;
    Ok(match parts.iter().position(|p| p.video == id) {
        Some(at) if parts.len() > 1 => format!(" · video {}", at + 1),
        _ => String::new(),
    })
}

/// A video's rallies with its teams numbered the other way round.
pub fn turn(game: &mut Game) {
    for r in &mut game.rallies {
        (r.served, r.won, r.near_team) = (other(r.served), other(r.won), other(r.near_team));
        r.score.reverse();
        r.rotation.reverse();
    }
}

/// One video of a match, with the score counted through from the first.
pub struct Counted {
    pub part: Part,
    /// `None` until its rallies are worked out.
    pub game: Option<Game>,
    /// The set and score as the video starts, in the match's numbering.
    pub starts: (u32, [u32; 2]),
}

/// Whoever serves first in a video where the score goes on won the last rally of
/// the one before, which had no next serve to go by.
fn settle_last(before: &mut Counted, after: &Counted) {
    let first = after.game.as_ref().and_then(|g| g.rallies.iter().find(|r| !r.void));
    let last = before.game.as_mut().and_then(|g| g.rallies.iter_mut().rfind(|r| !r.void));
    let (Some(first), Some(last)) = (first, last) else { return };
    // What the user said stands.
    if first.served != 0 && last.won_sure < 1.0 {
        last.won = if before.part.turned != after.part.turned { other(first.served) } else { first.served };
        last.won_sure = first.near_serve.max(1.0 - first.near_serve);
        explain(std::slice::from_mut(last));
    }
}

/// The videos of a match with sets, score and rotations counted through them.
pub fn count(library: &Library, parts: &[Part]) -> Result<Vec<Counted>> {
    let mut out = Vec::with_capacity(parts.len());
    for &part in parts {
        out.push(Counted { part, game: saved(library, part.video)?, starts: (1, [0, 0]) });
    }
    // Alone it has its score already.
    if parts.len() > 1 {
        count_through(&mut out);
    }
    Ok(out)
}

fn count_through(out: &mut [Counted]) {
    for i in 1..out.len() {
        if out[i].part.carries_on {
            let (before, after) = out.split_at_mut(i);
            settle_last(&mut before[i - 1], &after[0]);
        }
    }
    let rules = Rules::default();
    let mut count = Count::new(&rules);
    for (i, Counted { part, game, starts }) in out.iter_mut().enumerate() {
        if i > 0 && !part.carries_on {
            count.new_set();
        }
        *starts = (count.set, count.score);
        let whose = |team: u8| if part.turned { other(team) } else { team };
        for r in game.iter_mut().flat_map(|g| &mut g.rallies) {
            let (set, score, rotation) = if r.void {
                (count.set, count.score, count.rotation)
            } else {
                count.rally(whose(r.served), whose(r.won))
            };
            (r.set, r.score, r.rotation) = (set, pair(score, part.turned), pair(rotation, part.turned));
        }
    }
}

/// One video's rallies, with the score its whole match had. `None` until they are
/// worked out.
pub fn game(library: &Library, id: i64) -> Result<Option<Game>> {
    Ok(one(library, id)?.and_then(|c| c.game))
}

/// One video of the match it is part of.
pub fn one(library: &Library, id: i64) -> Result<Option<Counted>> {
    Ok(count(library, &library.parts(id)?)?.into_iter().find(|c| c.part.video == id))
}

/// How a match stood when its last video ended, in the match's numbering.
pub fn standing(counted: &[Counted]) -> Standing {
    let won: Vec<Vec<(u8, f32)>> = counted
        .iter()
        .map(|c| {
            let rallies = c.game.iter().flat_map(|g| &g.rallies).filter(|r| !r.void);
            rallies.map(|r: &Rally| (if c.part.turned { other(r.won) } else { r.won }, r.won_sure)).collect()
        })
        .collect();
    let parts: Vec<(bool, &[(u8, f32)])> = counted.iter().zip(&won).map(|(c, w)| (c.part.carries_on, w.as_slice())).collect();
    Rules::default().standing_over(&parts)
}

/// Changes whenever a video's rallies, or the score its match gives them, do. 0
/// until they are worked out. A whole number small enough for the screen's code.
pub fn version(library: &Library, id: i64) -> Result<u64> {
    let parts = library.parts(id)?;
    let own = library.game_version(id);
    if own == 0 || parts.len() < 2 {
        return Ok(own);
    }
    let mut hash = DefaultHasher::new();
    for p in &parts {
        (p.video, p.carries_on, p.turned, library.game_version(p.video)).hash(&mut hash);
    }
    Ok((hash.finish() >> 12).max(1))
}

/// Which team is which over the videos of a match.
struct Sides {
    /// The library's teams that are teams 1 and 2 of the match, as far as known.
    teams: [Option<i64>; 2],
    /// For each video, whether its teams are the other way round, and whether
    /// that is certain enough not to ask.
    turned: Vec<(bool, bool)>,
}

/// Two videos' colours tell their sides apart when they fit this much better one
/// way round than the other. Measured: see RESULTS.md.
const COLOURS_APART: f32 = 0.03;

/// Works out which team is which: as the user said, by the teams' names, and
/// otherwise by the colours they wear.
fn sides(library: &Library, parts: &[Part]) -> Result<Sides> {
    let mut teams = [None; 2];
    let mut turned = Vec::with_capacity(parts.len());
    // How well a video's names fit the match's: the same is one better, another one worse.
    let fits = |own: [Option<i64>; 2], teams: [Option<i64>; 2]| -> i32 {
        own.iter().zip(teams).map(|(a, b)| if a.is_none() || b.is_none() { 0 } else if *a == b { 1 } else { -1 }).sum()
    };
    let owns = parts.iter().map(|p| library.own_teams(p.video)).collect::<Result<Vec<_>>>()?;
    for (i, (part, &own)) in parts.iter().zip(&owns).enumerate() {
        let (straight, crossed) = (fits(own, teams), fits(pair(own, true), teams));
        let answer = if i == 0 {
            (false, true)
        } else if part.said {
            (part.turned, true)
        } else if straight != crossed {
            (crossed > straight, true)
        } else {
            // Every video before it has a say.
            let mut better = 0.0;
            for (before, &(way, _)) in parts.iter().zip(&turned) {
                better += crossed_by(library, before.video, part.video)?.map_or(0.0, |b| if way { -b } else { b });
            }
            better /= turned.len() as f32;
            (better > 0.0, better.abs() >= COLOURS_APART)
        };
        for (slot, own) in teams.iter_mut().zip(pair(own, answer.0)) {
            *slot = slot.or(own);
        }
        turned.push(answer);
    }
    Ok(Sides { teams, turned })
}

/// How much better the colours of two videos' sides fit crossed over than straight.
/// `None` if a side of either hasn't been seen.
fn crossed_by(library: &Library, a: i64, b: i64) -> Result<Option<f32>> {
    // Colours are read under the analysis's own numbers, which another version's may not be.
    for id in [a, b] {
        if !crate::versions::is_own(library, id, "people")? {
            return Ok(None);
        }
    }
    let (Some(a1), Some(a2), Some(b1), Some(b2)) = (kit(library, a, 1)?, kit(library, a, 2)?, kit(library, b, 1)?, kit(library, b, 2)?) else {
        return Ok(None);
    };
    Ok(Some((alike(&a1, &b2) + alike(&a2, &b1) - alike(&a1, &b1) - alike(&a2, &b2)) / 2.0))
}

/// Looks again at which team is which in the videos of a match, as when one of
/// them has just been analysed or its teams named.
pub fn settle(library: &Library, id: i64) -> Result<()> {
    let parts = library.parts(id)?;
    if parts.len() < 2 || parts.iter().all(|p| p.said) {
        return Ok(());
    }
    for (p, (turned, _)) in parts.iter().zip(sides(library, &parts)?.turned) {
        if p.turned != turned {
            library.turn_part(p.video, turned)?;
        }
    }
    Ok(())
}

/// The teams named over these videos, if there are more than a match has.
fn too_many(library: &Library, parts: &[Part]) -> Result<Option<String>> {
    let mut named: Vec<i64> = Vec::new();
    for p in parts {
        for team in library.own_teams(p.video)?.into_iter().flatten() {
            if !named.contains(&team) {
                named.push(team);
            }
        }
    }
    if named.len() < 3 {
        return Ok(None);
    }
    let teams = library.teams()?;
    let names: Vec<&str> = named.iter().filter_map(|id| teams.iter().find(|t| t.id == *id)).map(|t| t.name.as_str()).collect();
    Ok(Some(format!("These videos name {} teams, and a match has two: {}. Leave out the videos of other matches, or put the names right first.", names.len(), names.join(", "))))
}

/// Makes one match of these videos. Which team is which is as said, or worked out.
pub fn save(library: &mut Library, parts: &[Part]) -> Result<i64> {
    if let Some(problem) = too_many(library, parts)? {
        bail!(problem);
    }
    let mut parts = parts.to_vec();
    // A video that now comes first gives the match its numbering.
    let first = parts.first().is_some_and(|p| p.turned);
    for p in &mut parts {
        p.turned = p.turned != first;
    }
    let found = sides(library, &parts)?;
    for (p, &(turned, _)) in parts.iter_mut().zip(&found.turned) {
        p.turned = turned;
        // The user has said that this video's names are on the wrong sides.
        let own = pair(library.own_teams(p.video)?, turned);
        if own.iter().zip(found.teams).any(|(own, team)| own.is_some() && team.is_some() && *own != team) {
            library.swap_own_teams(p.video)?;
        }
    }
    library.save_group(&parts)
}

/// One video of a match being put together.
#[derive(Serialize, TS, Clone, Debug)]
pub struct DraftPart {
    #[serde(flatten)]
    pub part: Part,
    /// Whether it is certain which team is which. The user is asked when it isn't.
    pub sure: bool,
    /// The sets it has points in, with the points made in it.
    pub sets: Vec<(u32, [u32; 2])>,
    /// Whether its rallies are worked out.
    pub ready: bool,
}

/// How a match would come out from some videos.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Draft {
    pub teams: [String; 2],
    pub parts: Vec<DraftPart>,
    /// Points in each set.
    pub sets: Vec<[u32; 2]>,
    pub winner: Option<u8>,
    pub sure: bool,
    /// Why these videos can't be one match.
    pub problem: Option<String>,
}

/// What these videos would come to as one match, in this order. Nothing is saved.
pub fn draft(library: &Library, parts: &[Part]) -> Result<Draft> {
    let mut parts = parts.to_vec();
    let first = parts.first().is_some_and(|p| p.turned);
    for p in &mut parts {
        p.turned = p.turned != first;
    }
    let found = sides(library, &parts)?;
    for (p, &(turned, _)) in parts.iter_mut().zip(&found.turned) {
        p.turned = turned;
    }
    let counted = count(library, &parts)?;
    let Standing { sets, winner, sure } = standing(&counted);
    let all = library.teams()?;
    let name = |side: usize| {
        found.teams[side].and_then(|id| all.iter().find(|t| t.id == id)).map_or_else(|| format!("Team {}", side + 1), |t| t.name.clone())
    };
    let shown = counted.iter().zip(&found.turned).map(|(c, &(_, sure))| {
        let mut sets: Vec<(u32, [u32; 2])> = Vec::new();
        for r in c.game.iter().flat_map(|g| &g.rallies).filter(|r| !r.void && r.won != 0) {
            if sets.last().is_none_or(|s| s.0 != r.set) {
                sets.push((r.set, [0, 0]));
            }
            let won = if c.part.turned { other(r.won) } else { r.won };
            if let Some(set) = sets.last_mut() {
                set.1[usize::from(won) - 1] += 1;
            }
        }
        DraftPart { part: c.part, sure, sets, ready: c.game.is_some() }
    });
    Ok(Draft { parts: shown.collect(), teams: [name(0), name(1)], sets, winner, sure, problem: too_many(library, &parts)? })
}

/// Everyone playing in each video of a match, on the match's teams, with the keys a
/// season has for them.
pub fn seen(library: &Library, parts: &[Part]) -> Result<Vec<Vec<Seen>>> {
    let all = parts.iter().map(|p| crate::season::seen(library, p.video, pair([1, 2], p.turned))).collect::<Result<Vec<_>>>()?;
    Ok(if parts.len() > 1 { same_players(all) } else { all })
}

/// One key for everyone who is the same player over the videos of a match: the
/// same name on the same team. People nobody has named are somebody else in each.
fn same_players(parts: Vec<Vec<Seen>>) -> Vec<Vec<Seen>> {
    let mut known: HashMap<(u8, String), u32> = HashMap::new();
    parts
        .into_iter()
        .enumerate()
        .map(|(n, mut seen)| {
            for s in &mut seen {
                let nobody = format!("#{}", s.local);
                if s.member.name == nobody {
                    s.member.name = format!("{nobody} · video {}", n + 1);
                } else {
                    s.member.key = *known.entry((s.member.team, s.member.name.trim().to_lowercase())).or_insert(s.member.key);
                }
            }
            seen
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use vball_store::{MatchInfo, NewVideo};

    use super::*;
    use crate::season::{Cache, season};
    use crate::stats::report_of;

    /// A rally that `served` served and `won` won, seven seconds long. The serve is
    /// by player `served` and the pass by the other team's.
    fn rally(n: usize, served: u8, won: u8, sure: f32, score: [usize; 2]) -> String {
        let from = 10_000 * n;
        let touch = |t: usize, person: u8, side: &str, action: &str| {
            format!(r#"{{"t_ms":{t},"x":0.5,"y":0.5,"person":{person},"side":"{side}","from":[4.5,3.0],"action":"{action}","sure":0.9}}"#)
        };
        let ends = if served == 1 { ["near", "far"] } else { ["far", "near"] };
        format!(
            r#"{{"from_ms":{from},"to_ms":{},"sure":1.0,"void":false,"served":{served},"won":{won},"won_sure":{sure},"set":1,"score":{score:?},
            "rotation":[1,1],"server":{served},"near_team":1,"near_serve":0.9,"checked":false,"touches":[{},{}]}}"#,
            from + 7000,
            touch(from + 500, served, ends[0], "serve"),
            touch(from + 1500, 3 - served, ends[1], "reception"),
        )
    }

    /// A video in which team 1 made `points[0]` points and then team 2 `points[1]`.
    fn video(lib: &mut Library, name: &str, points: [usize; 2], people: [&str; 2]) -> i64 {
        let shape = NewVideo { width: 1920, height: 1080, fps: 30.0, duration_s: 600.0, start_s: 0.0 };
        let id = lib.add(Path::new(name), &shape).unwrap();
        let total = points[0] + points[1];
        let won = |n: usize| if n < points[0] { 1 } else { 2 };
        let score = |n: usize| [(n + 1).min(points[0]), (n + 1).saturating_sub(points[0])];
        let rallies: Vec<String> = (0..total)
            .map(|n| rally(n, if n == 0 { 1 } else { won(n - 1) }, won(n), if n + 1 == total { 0.4 } else { 0.99 }, score(n)))
            .collect();
        lib.save_game(id, &format!(r#"{{"rallies":[{}],"made":2}}"#, rallies.join(","))).unwrap();
        let person = |i: usize| {
            let name = if people[i].is_empty() { "null".to_string() } else { format!("\"{}\"", people[i]) };
            format!(r#"{{"id":{0},"name":{name},"team":{0},"player":true,"seconds":9.0,"on_court":1.0,"examples":[]}}"#, i + 1)
        };
        lib.save_identity(id, &[], &format!(r#"{{"people":[{},{}]}}"#, person(0), person(1))).unwrap();
        id
    }

    fn library(name: &str) -> (PathBuf, Library) {
        let dir = std::env::temp_dir().join(format!("vball-match-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = Library::open(&dir).unwrap();
        (dir, lib)
    }

    fn part(video: i64) -> Part {
        Part { video, ..Part::default() }
    }

    fn names(lib: &Library, video: i64, team1: Option<i64>, team2: Option<i64>) {
        lib.save_match_info(&MatchInfo { video, team1, team2, ..MatchInfo::default() }).unwrap();
    }

    #[test]
    fn a_group_is_one_match_with_one_score_and_one_set_of_figures() {
        let (dir, mut lib) = library("one");
        let [hawks, owls] = ["Hawks", "Owls"].map(|n| lib.team_named(n).unwrap());
        for (team, name) in [(hawks, "Ana"), (owls, "Bo")] {
            lib.save_player(&vball_store::RosterEntry { team, name: name.into(), ..Default::default() }).unwrap();
        }
        let a = video(&mut lib, "a.mp4", [12, 10], ["Ana", "Bo"]);
        // The teams are the other way round here, and nobody has named Ana.
        let b = video(&mut lib, "b.mp4", [8, 11], ["Bo", ""]);
        let c = video(&mut lib, "c.mp4", [3, 9], ["ana ", ""]);
        names(&lib, a, Some(hawks), None);
        names(&lib, b, Some(owls), None);

        let alone = report_of(&lib, a).unwrap().unwrap();
        let mut cache = Cache::default();
        let before = season(&lib, hawks, None, &mut cache).unwrap().0;
        assert_eq!((before.matches.len(), before.matches[0].scores.clone()), (1, vec![[12, 10]]));

        // The score goes on from the first video to the second; the third is a new set.
        let parts = [part(a), Part { carries_on: true, ..part(b) }, part(c)];
        let shown = draft(&lib, &parts).unwrap();
        assert_eq!(shown.teams, ["Hawks", "Owls"]);
        assert_eq!(shown.sets, [[23, 18], [3, 9]]);
        assert_eq!(shown.parts[1].sets, [(1, [11, 8])]);
        assert!(shown.parts[1].part.turned && shown.parts[1].sure && !shown.parts[2].sure);
        assert!(lib.list().unwrap().iter().all(|e| e.group.is_none()), "a draft saves nothing");

        save(&mut lib, &parts).unwrap();
        let counted = count(&lib, &lib.parts(b).unwrap()).unwrap();
        assert_eq!(counted[1].starts, (1, [12, 10]));
        assert_eq!(counted[2].starts, (2, [0, 0]));
        // In its own numbering, team 2 has the first video's 12.
        assert_eq!(game(&lib, b).unwrap().unwrap().rallies[0].score, [11, 12]);

        let (record, report) = report_of(&lib, c).unwrap().unwrap();
        assert_eq!(record.rallies.len(), 22 + 19 + 12);
        assert!(record.rallies.iter().all(|r| r.game == a) && record.rallies.last().unwrap().set == 2);
        let points = |team: u8| record.rallies.iter().filter(|r| r.won == team).count();
        assert_eq!((points(1), points(2)), (26, 27));
        // Ana is one player over the two videos that name them, and nobody else's.
        let ana = report.players.iter().find(|p| p.name == "Ana").unwrap();
        let served = |r: &vball_stats::Record, name: &str| {
            let key = r.members.iter().find(|m| m.name == name).unwrap().key;
            r.acts.iter().filter(|x| x.player == key).count()
        };
        assert_eq!(ana.touches as usize, served(&record, "Ana"));
        assert_eq!(served(&record, "Ana"), served(&alone.0, "Ana") + 12);
        assert_eq!(report.players.iter().filter(|p| p.team == 1).map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Ana", "#2 · video 2"]);

        // For the team it is one match, however many videos it is in.
        let after = season(&lib, hawks, None, &mut cache).unwrap().0;
        assert_eq!(after.matches.len(), 1);
        assert_eq!(after.matches[0].videos.iter().map(|v| v.id).collect::<Vec<_>>(), [a, b, c]);
        assert_eq!(after.matches[0].opponent, "Owls");
        assert_eq!(after.matches[0].scores, [[23, 18], [3, 9]]);
        let theirs = season(&lib, owls, None, &mut cache).unwrap().0;
        assert_eq!(theirs.matches[0].scores, [[18, 23], [9, 3]]);

        // Taken apart, everything is as it was.
        lib.ungroup(lib.get(a).unwrap().group.unwrap().id).unwrap();
        assert_eq!(report_of(&lib, a).unwrap().unwrap().0.rallies, alone.0.rallies);
        assert_eq!(lib.own_teams(b).unwrap(), [Some(owls), None]);
        assert_eq!(season(&lib, hawks, None, &mut cache).unwrap().0.matches[0].scores, [[12, 10]]);
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn whoever_serves_first_won_the_rally_before_the_break() {
        let (dir, mut lib) = library("break");
        // Team 2 seemed to win the last rally, but team 1 serves next.
        let a = video(&mut lib, "a.mp4", [5, 4], ["", ""]);
        let b = video(&mut lib, "b.mp4", [2, 0], ["", ""]);
        let version = |lib: &Library| version(lib, a).unwrap();
        let alone = version(&lib);
        save(&mut lib, &[part(a), Part { carries_on: true, ..part(b) }]).unwrap();
        let last = |lib: &Library| game(lib, a).unwrap().unwrap().rallies.last().unwrap().clone();
        assert_eq!((last(&lib).won, last(&lib).score), (1, [6, 3]));
        assert_eq!(game(&lib, b).unwrap().unwrap().rallies[1].score, [8, 3]);
        assert!(version(&lib) != alone && version(&lib) < 1 << 53);
        // A new set says nothing about the last point of the one before.
        save(&mut lib, &[part(a), part(b)]).unwrap();
        assert_eq!((last(&lib).won, last(&lib).score), (2, [5, 4]));
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn three_teams_are_not_one_match_and_the_user_can_turn_a_video() {
        let (dir, mut lib) = library("three");
        let [hawks, owls, larks] = ["Hawks", "Owls", "Larks"].map(|n| lib.team_named(n).unwrap());
        let v: Vec<i64> = (0..3).map(|n| video(&mut lib, &format!("{n}.mp4"), [3, 2], ["", ""])).collect();
        names(&lib, v[0], Some(hawks), Some(owls));
        names(&lib, v[1], Some(owls), None);
        names(&lib, v[2], Some(larks), None);
        let all = [part(v[0]), part(v[1]), part(v[2])];
        assert!(draft(&lib, &all).unwrap().problem.unwrap().contains("3 teams"));
        assert!(save(&mut lib, &all).is_err());
        assert!(lib.list().unwrap().iter().all(|e| e.group.is_none()));

        save(&mut lib, &all[..2]).unwrap();
        assert!(turned(&lib, v[1]).unwrap());
        // The name was put on the wrong side: the user says so, and it moves over.
        save(&mut lib, &[part(v[0]), Part { said: true, turned: false, ..part(v[1]) }]).unwrap();
        assert!(!turned(&lib, v[1]).unwrap());
        assert_eq!(lib.own_teams(v[1]).unwrap(), [None, Some(owls)]);
        assert_eq!(crate::season::team_names(&lib, v[1]).unwrap(), ["Hawks", "Owls"]);
        // Named later, a video finds its own way round.
        lib.save_match_info(&MatchInfo { video: v[2], ..MatchInfo::default() }).unwrap();
        save(&mut lib, &all).unwrap();
        assert!(!turned(&lib, v[2]).unwrap());
        lib.ungroup(lib.get(v[0]).unwrap().group.unwrap().id).unwrap();
        names(&lib, v[2], None, Some(hawks));
        save(&mut lib, &all).unwrap();
        settle(&lib, v[0]).unwrap();
        assert!(turned(&lib, v[2]).unwrap());
        drop(lib);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
