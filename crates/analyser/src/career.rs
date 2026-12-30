//! Players as people: one player over every team they are on.
//!
//! A roster belongs to a team, so someone on two teams is on two rosters. The
//! same name on both is taken to be one person, unless a match has the name on
//! both sides of the net.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use serde::Serialize;
use ts_rs::TS;
use vball_stats::report::{PlayerReport, Report};
use vball_store::{Library, RosterEntry, Team};

use crate::identify::active_summary;
use crate::season::{Cache, Counted, Gathered, LOOSE, Trend, gather, together};

/// Added to the keys of the players on the other side, who may be teammates in
/// other matches.
const AWAY: u32 = LOOSE >> 1;

/// A player's place on one team.
#[derive(Serialize, TS, Clone, Debug)]
pub struct OnTeam {
    pub team: Team,
    /// Their key in the team's own figures, and in those of one match.
    pub key: u32,
    /// The newest of their seasons.
    pub entry: RosterEntry,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Player {
    /// The lowest of their keys.
    pub key: u32,
    pub name: String,
    /// Every team they are on.
    pub teams: Vec<OnTeam>,
    /// Nothing until they have been named in a match that has been counted.
    pub report: Option<PlayerReport>,
    /// Matches they touched the ball in.
    pub matches: u32,
}

#[derive(Serialize, TS, Clone, Debug, Default)]
pub struct Players {
    pub players: Vec<Player>,
    /// Videos that can't be counted yet.
    pub waiting: Vec<String>,
}

/// One player, with the matches of the teams asked about. In `report` those
/// teams are team 1 and everyone they played against is team 2.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Career {
    pub player: Player,
    pub report: Report,
    /// Oldest first.
    pub matches: Vec<Trend>,
}

fn plain(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Everyone on a roster, each once however many teams and seasons they are in.
pub fn people(library: &Library) -> Result<Vec<Player>> {
    let mut named: BTreeMap<String, Vec<OnTeam>> = BTreeMap::new();
    for team in library.teams()? {
        let mut here: BTreeMap<String, OnTeam> = BTreeMap::new();
        for entry in library.roster(team.id)? {
            let key = entry.id as u32;
            let found = here
                .entry(plain(&entry.name))
                .or_insert_with(|| OnTeam { team: team.clone(), key, entry: entry.clone() });
            found.key = found.key.min(key);
            if entry.id > found.entry.id {
                found.entry = entry;
            }
        }
        for (name, place) in here {
            named.entry(name).or_default().push(place);
        }
    }
    let shared: HashSet<&str> = named.iter().filter(|(_, on)| on.len() > 1).map(|(n, _)| n.as_str()).collect();
    let met = met(library, &shared)?;
    let mut out = Vec::new();
    for (name, mut places) in named {
        places.sort_by_key(|p| p.key);
        let mut apart: Vec<Vec<OnTeam>> = Vec::new();
        for place in places {
            let other = |p: &OnTeam| met.contains(&(name.clone(), p.team.id.min(place.team.id), p.team.id.max(place.team.id)));
            match apart.iter_mut().find(|who| !who.iter().any(other)) {
                Some(who) => who.push(place),
                None => apart.push(vec![place]),
            }
        }
        out.extend(apart.into_iter().filter_map(|teams| {
            Some(Player {
                key: teams.first()?.key,
                name: teams.iter().max_by_key(|p| p.entry.id)?.entry.name.clone(),
                teams,
                report: None,
                matches: 0,
            })
        }));
    }
    Ok(out)
}

/// Which of these names were on both sides of a match, and the two teams, the
/// lower number first.
fn met(library: &Library, names: &HashSet<&str>) -> Result<HashSet<(String, i64, i64)>> {
    let mut out = HashSet::new();
    if names.is_empty() {
        return Ok(out);
    }
    for entry in library.list()? {
        let info = library.match_info(entry.video.id)?;
        let (Some(a), Some(b)) = (info.team1, info.team2) else { continue };
        let Some(saved) = active_summary(library, entry.video.id)? else { continue };
        let side = |side: u8| -> HashSet<String> {
            let there = saved.people.iter().filter(|p| p.player && p.team == side);
            there.filter_map(|p| p.name.as_deref().map(plain)).collect()
        };
        for name in side(1).intersection(&side(2)).filter(|n| names.contains(n.as_str())) {
            out.insert((name.clone(), a.min(b), a.max(b)));
        }
    }
    Ok(out)
}

/// A match with every player of the team under the key they have over all their
/// teams, given by the key they have on this one.
fn renumbered(counted: &Counted, keys: &HashMap<u32, u32>) -> Counted {
    let mut out = counted.clone();
    let now: HashMap<u32, u32> = out
        .record
        .members
        .iter()
        .map(|m| (m.key, if m.team == 1 { keys.get(&m.key).copied().unwrap_or(m.key) } else { m.key + AWAY }))
        .collect();
    let key = |k: u32| now.get(&k).copied().unwrap_or(k);
    for member in &mut out.record.members {
        member.key = key(member.key);
    }
    for act in &mut out.record.acts {
        act.player = key(act.player);
    }
    for stand in &mut out.stands {
        stand.player = key(stand.player);
    }
    out.loads = out.loads.into_iter().map(|(k, lines)| (key(k), lines)).collect();
    // Only the team's own players are in a match's line.
    for player in out.trend.iter_mut().flat_map(|t| &mut t.players) {
        player.key = key(player.key);
    }
    out
}

/// The matches of several teams added up as if they were one. A match between
/// two of them is in it twice, once from each side.
fn added_up(teams: &[i64], gathered: &HashMap<i64, Gathered>, keys: &HashMap<u32, u32>) -> (Report, Vec<Trend>) {
    let mut all: Vec<_> = teams.iter().filter_map(|t| gathered.get(t)).flat_map(|g| &g.matches).collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let counted: Vec<Counted> = all.into_iter().map(|(_, m)| renumbered(m, keys)).collect();
    let (report, matches, _) = together(counted.iter());
    (report, matches)
}

/// The key everyone has over all their teams, by the key they have on each.
fn keys(people: &[Player]) -> HashMap<u32, u32> {
    people.iter().flat_map(|p| p.teams.iter().map(|on| (on.key, p.key))).collect()
}

fn fill(player: &mut Player, report: &Report, matches: &[Trend]) {
    player.report = report.players.iter().find(|r| r.team == 1 && r.key == player.key).cloned();
    player.matches = matches.iter().filter(|m| m.players.iter().any(|p| p.key == player.key)).count() as u32;
}

/// Every player with their figures over all their teams, or those of one team
/// with their figures for it alone.
pub fn players(library: &Library, team: Option<i64>, cache: &mut Cache) -> Result<Players> {
    let mut people = people(library)?;
    let keys = keys(&people);
    let mut gathered = HashMap::new();
    let mut waiting: Vec<String> = Vec::new();
    for t in library.teams()?.into_iter().filter(|t| team.is_none_or(|only| only == t.id)) {
        let found = gather(library, &t, None, cache)?;
        for name in &found.waiting {
            if !waiting.contains(name) {
                waiting.push(name.clone());
            }
        }
        gathered.insert(t.id, found);
    }
    people.retain(|p| p.teams.iter().any(|on| gathered.contains_key(&on.team.id)));
    // Those on the same teams are held against the same teammates.
    let mut alike: BTreeMap<Vec<i64>, Vec<&mut Player>> = BTreeMap::new();
    for player in &mut people {
        let mut on: Vec<i64> = player.teams.iter().map(|on| on.team.id).filter(|id| gathered.contains_key(id)).collect();
        on.sort_unstable();
        alike.entry(on).or_default().push(player);
    }
    for (teams, players) in alike {
        let (report, matches) = added_up(&teams, &gathered, &keys);
        for player in players {
            fill(player, &report, &matches);
        }
    }
    Ok(Players { players: people, waiting })
}

/// One player over all their teams, or for one of them. `None` if nobody on a
/// roster has this key.
pub fn career(library: &Library, key: u32, team: Option<i64>, cache: &mut Cache) -> Result<Option<Career>> {
    let people = people(library)?;
    let keys = keys(&people);
    let Some(mut player) = people.into_iter().find(|p| p.key == key) else {
        return Ok(None);
    };
    let mut gathered = HashMap::new();
    let mut teams = Vec::new();
    for on in player.teams.iter().filter(|on| team.is_none_or(|only| only == on.team.id)) {
        gathered.insert(on.team.id, gather(library, &on.team, None, cache)?);
        teams.push(on.team.id);
    }
    let (report, matches) = added_up(&teams, &gathered, &keys);
    fill(&mut player, &report, &matches);
    Ok(Some(Career { player, report, matches }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use vball_stats::{Act, Action, Member, Rally, Record};
    use vball_store::{MatchInfo, NewVideo};

    fn library(name: &str) -> (std::path::PathBuf, Library) {
        let dir = std::env::temp_dir().join(format!("vball-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = Library::open(&dir).unwrap();
        (dir, lib)
    }

    fn join(lib: &Library, team: i64, season: &str, name: &str) -> u32 {
        let entry = RosterEntry { team, season: season.into(), name: name.into(), ..RosterEntry::default() };
        lib.save_player(&entry).unwrap() as u32
    }

    #[test]
    fn one_name_on_two_teams_is_one_player_unless_they_met() {
        let (dir, mut lib) = library("two-teams");
        let [hawks, owls] = ["Hawks", "Owls"].map(|n| lib.team_named(n).unwrap());
        let ana = join(&lib, hawks, "2025", "Ana");
        join(&lib, hawks, "2026", "Ana");
        let bo = join(&lib, hawks, "", "Bo");
        let ana_owls = join(&lib, owls, "", "ana ");
        let names = |lib: &Library| -> Vec<(u32, Vec<u32>)> {
            people(lib).unwrap().iter().map(|p| (p.key, p.teams.iter().map(|t| t.key).collect())).collect()
        };
        assert_eq!(names(&lib), [(ana, vec![ana, ana_owls]), (bo, vec![bo])]);

        // The two teams play each other, with an Ana in one of them only.
        let shape = NewVideo { width: 1920, height: 1080, fps: 30.0, duration_s: 20.0, start_s: 0.0 };
        let id = lib.add(std::path::Path::new("a.mp4"), &shape).unwrap();
        let info = MatchInfo { team1: Some(hawks), team2: Some(owls), ..lib.match_info(id).unwrap() };
        lib.save_match_info(&info).unwrap();
        let person = |id: u16, team: u8| format!(r#"{{"id":{id},"name":"Ana","team":{team},"player":true"#);
        let save = |people: &[String]| {
            let rest = r#","seconds":1.0,"on_court":1.0,"examples":[]}"#;
            let all: Vec<String> = people.iter().map(|p| format!("{p}{rest}")).collect();
            lib.save_identity(id, &[], &format!(r#"{{"people":[{}]}}"#, all.join(","))).unwrap();
        };
        save(&[person(1, 1)]);
        assert_eq!(names(&lib).len(), 2);
        // With one on each side, they are two people.
        save(&[person(1, 1), person(2, 2)]);
        assert_eq!(names(&lib), [(ana, vec![ana]), (ana_owls, vec![ana_owls]), (bo, vec![bo])]);
        drop(lib);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn matches_for_both_teams_add_up_and_opponents_stay_apart() {
        // Ana is 2 for one team and 10 for the other; Bo, 3, is only on the first.
        let counted = |video: i64, members: &[(u32, u8)], touched: &[u32]| {
            let rally = Rally {
                video, game: video, set: 1, from_ms: 0, to_ms: 9000, served: 1, won: 1, score: [1, 0], rotation: [1, 1],
                sure: 1.0, why: Default::default(), why_sure: false,
            };
            let act = |(n, &player): (usize, &u32)| Act {
                rally: 0, n: n as u32, t_ms: 1000 * n as i64, team: members.iter().find(|m| m.0 == player).unwrap().1, player,
                action: Action::Dig, grade: None, from: None, to: None, contact_m: None, speed_mps: None,
                pass: None, points_added: None, sure: 1.0,
            };
            Arc::new(Counted {
                record: Record {
                    rallies: vec![rally],
                    acts: touched.iter().enumerate().map(act).collect(),
                    members: members.iter().map(|&(key, team)| Member { key, name: key.to_string(), team }).collect(),
                },
                loads: HashMap::new(),
                stands: Vec::new(),
                trend: None,
            })
        };
        let gathered = |matches| Gathered { matches, waiting: Vec::new(), seasons: Vec::new() };
        let all = HashMap::from([
            (1, gathered(vec![(("2026-02".into(), 0), counted(1, &[(2, 1), (3, 1)], &[2, 2, 3]))])),
            // Bo plays against Ana here.
            (4, gathered(vec![(("2026-01".into(), 0), counted(2, &[(10, 1), (3, 2)], &[10, 3, 3, 3]))])),
        ]);
        let keys = HashMap::from([(2, 2), (10, 2), (3, 3)]);
        let touches = |teams: &[i64], key: u32| {
            let (report, _) = added_up(teams, &all, &keys);
            report.players.iter().find(|p| p.team == 1 && p.key == key).map(|p| p.touches)
        };
        assert_eq!((touches(&[1, 4], 2), touches(&[1], 2), touches(&[4], 2)), (Some(3), Some(2), Some(1)));
        assert_eq!((touches(&[1, 4], 3), touches(&[4], 3)), (Some(1), None));
    }
}
