//! Teams across videos: who each person is on a roster, figures for a team over
//! many matches, suggestions for naming the players of a new video, and
//! forgetting a player.
//!
//! A person is tied to a roster by the name the user gave them, so the tie
//! holds however often a video is worked out again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::tracks::LOOK;
use vball_geometry::Camera;
use vball_stats::acts::Seen;
use vball_stats::coach::{Choices, Coach, Squad};
use vball_stats::load::{Load, Stand, defence};
use vball_stats::ratings::Rating;
use vball_stats::report::{Figure, Report, report};
use vball_stats::{Action, Member, Record};
use vball_store::{Library, MatchInfo, RosterEntry, Team, Video};

use crate::events::{self, players};
use crate::identify::{camera, forget_name, summary};
use crate::stats;

/// Keys of players on no roster start here, above any roster id.
const LOOSE: u32 = 1 << 30;

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The key of a name on a roster: the same in every season.
fn key_of(roster: &[RosterEntry], name: &str) -> Option<u32> {
    roster
        .iter()
        .filter(|p| same(&p.name, name))
        .map(|p| p.id as u32)
        .min()
}

fn rosters(library: &Library, info: &MatchInfo) -> Result<[Vec<RosterEntry>; 2]> {
    let of = |team: Option<i64>| team.map_or_else(|| Ok(Vec::new()), |t| library.roster(t));
    Ok([of(info.team1)?, of(info.team2)?])
}

/// Everyone playing in a video, keyed so that one name on one team is one player
/// everywhere. `teams` says what the video's sides 1 and 2 are to be known as.
pub fn seen(library: &Library, id: i64, teams: [u8; 2]) -> Result<Vec<Seen>> {
    let rosters = rosters(library, &library.match_info(id)?)?;
    Ok(crate::identify::active_summary(library, id)?
        .map(|s| {
            s.people
                .iter()
                .filter(|p| p.player && (1..=2).contains(&p.team))
                .map(|p| {
                    let side = usize::from(p.team) - 1;
                    let key = p.name.as_deref().and_then(|n| key_of(&rosters[side], n));
                    Seen {
                        local: p.id,
                        member: Member {
                            key: key.unwrap_or(LOOSE + id as u32 * 1000 + u32::from(p.id)),
                            name: p.name.clone().unwrap_or_else(|| format!("#{}", p.id)),
                            team: teams[side],
                        },
                    }
                })
                .collect()
        })
        .unwrap_or_default())
}

/// What the two sides of a video are called.
pub fn team_names(library: &Library, id: i64) -> Result<[String; 2]> {
    let info = library.match_info(id)?;
    let teams = library.teams()?;
    let name = |id: Option<i64>, or: &str| {
        id.and_then(|id| teams.iter().find(|t| t.id == id))
            .map_or_else(|| or.to_string(), |t| t.name.clone())
    };
    Ok([name(info.team1, "Team 1"), name(info.team2, "Team 2")])
}

/// One player's figures in one match.
#[derive(Serialize, TS, Clone, Debug)]
pub struct TrendPlayer {
    pub key: u32,
    pub name: String,
    pub touches: u32,
    pub efficiency: Figure,
    pub pass: Figure,
    pub points_added: Figure,
    /// Rallies won, of those they touched the ball in.
    pub involved: Figure,
    /// Points won directly and given away.
    pub scored: Figure,
    pub gave: Figure,
    pub kills: u32,
    pub aces: u32,
    pub blocks: u32,
    pub ratings: Vec<Rating>,
}

/// A team's figures in one match.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Trend {
    #[ts(type = "number")]
    pub video: i64,
    pub date: String,
    pub name: String,
    pub opponent: String,
    pub points: Figure,
    pub side_out: Figure,
    pub efficiency: Figure,
    pub pass: Figure,
    pub players: Vec<TrendPlayer>,
    /// The last score seen in each set, the team first.
    pub scores: Vec<[u32; 2]>,
}

/// A team over its matches. In `report` the team is team 1 and everyone it
/// played against is team 2.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Season {
    pub team: Team,
    pub report: Report,
    /// Oldest first.
    pub matches: Vec<Trend>,
    /// Videos of this team that can't be counted yet.
    pub waiting: Vec<String>,
    /// Seasons the team has matches in.
    pub seasons: Vec<String>,
}

/// What one match adds to a team's figures.
struct Counted {
    record: Record,
    loads: HashMap<u32, Vec<Load>>,
    stands: Vec<Stand>,
    trend: Option<Trend>,
}

/// Matches already counted, so that choosing a season doesn't read every one of
/// them again.
#[derive(Default)]
pub struct Cache(HashMap<String, Arc<Counted>>);

/// The last score seen in each set of a match.
fn set_scores(record: &Record) -> Vec<[u32; 2]> {
    let mut out: BTreeMap<u32, [u32; 2]> = BTreeMap::new();
    for rally in &record.rallies {
        out.insert(rally.set, rally.score);
    }
    out.into_values().collect()
}

/// Counts one match for the team that is `ours` of `[1, 2]`. `None` until its
/// rallies are worked out.
fn count(
    library: &Library,
    info: &MatchInfo,
    video: &Video,
    ours: [u8; 2],
    seen: &[Seen],
    opponent: &str,
) -> Result<Option<Counted>> {
    let Some((mut record, mut loads)) = stats::of_video(library, video.id, seen, ours)? else {
        return Ok(None);
    };
    let mut stands = Vec::new();
    if let Some(camera) = camera(library, video.id)? {
        let by_local: HashMap<u16, &Member> = seen.iter().map(|s| (s.local, &s.member)).collect();
        stands = defence(&record, &players(library, video.id, &camera)?, &by_local);
    }
    // Who someone unnamed is can't be carried from one match to the next, so
    // over matches they count for their team and for nobody in particular.
    for act in &mut record.acts {
        if act.player >= LOOSE {
            act.player = 0;
        }
    }
    record.members.retain(|m| m.key < LOOSE);
    loads.retain(|&key, _| key < LOOSE);
    stands.retain(|s| s.player < LOOSE);
    let one = report(&record, &loads);
    let trend = one.teams.iter().find(|t| t.team == 1).map(|t| Trend {
        video: video.id,
        date: info.date.clone(),
        name: video.name.clone(),
        opponent: opponent.to_string(),
        points: t.points.clone(),
        side_out: t.side_out.clone(),
        efficiency: t.attacking.efficiency.clone(),
        pass: t.pass.clone(),
        players: one
            .players
            .iter()
            .filter(|p| p.team == 1)
            .map(|p| TrendPlayer {
                key: p.key,
                name: p.name.clone(),
                touches: p.touches,
                efficiency: p.attacking.efficiency.clone(),
                pass: p.pass.clone(),
                points_added: p.points_added.clone(),
                involved: p.involved.clone(),
                scored: p.scored.clone(),
                gave: p.gave.clone(),
                kills: p.attacking.kills.count,
                aces: p.serving.aces.count,
                blocks: p.block_points.count,
                ratings: p.ratings.clone(),
            })
            .collect(),
        scores: set_scores(&record),
    });
    Ok(Some(Counted {
        record,
        loads,
        stands,
        trend,
    }))
}

pub fn season(
    library: &Library,
    team: i64,
    season: Option<&str>,
    cache: &mut Cache,
) -> Result<(Season, Record)> {
    let teams = library.teams()?;
    let team = teams
        .iter()
        .find(|t| t.id == team)
        .context("there is no such team")?
        .clone();
    let mut videos = Vec::new();
    let mut seasons = Vec::new();
    for entry in library.list()? {
        let info = library.match_info(entry.video.id)?;
        if info.team1 != Some(team.id) && info.team2 != Some(team.id) {
            continue;
        }
        if !info.season.is_empty() && !seasons.contains(&info.season) {
            seasons.push(info.season.clone());
        }
        if season.is_none_or(|s| s == info.season) {
            videos.push((info, entry.video));
        }
    }
    seasons.sort();
    videos.sort_by(|a, b| (&a.0.date, a.1.added_ms).cmp(&(&b.0.date, b.1.added_ms)));

    let mut all = Record::default();
    let mut loads = HashMap::new();
    let mut stands = Vec::new();
    let mut matches = Vec::new();
    let mut waiting = Vec::new();
    for (info, video) in videos {
        // The team asked about is always team 1.
        let ours = if info.team2 == Some(team.id) {
            [2, 1]
        } else {
            [1, 2]
        };
        let seen = seen(library, video.id, ours)?;
        let opponent = team_names(library, video.id)?[usize::from(ours[0] == 1)].clone();
        // Everything a count depends on. Names and rosters are in `seen`.
        let key = format!(
            "{} {} {} {} {} {opponent} {:?}",
            video.id,
            library.game_version(video.id),
            library.identity_version(video.id),
            info.practice,
            info.date,
            seen.iter()
                .map(|s| (s.local, &s.member))
                .collect::<Vec<_>>()
        );
        let counted = match cache.0.get(&key) {
            Some(counted) => counted.clone(),
            None => {
                let Some(counted) = count(library, &info, &video, ours, &seen, &opponent)? else {
                    waiting.push(video.name);
                    continue;
                };
                let counted = Arc::new(counted);
                cache.0.insert(key, counted.clone());
                counted
            }
        };
        matches.extend(counted.trend.clone());
        stands.extend(counted.stands.iter().cloned());
        for (key, lines) in &counted.loads {
            loads
                .entry(*key)
                .or_insert_with(Vec::new)
                .extend(lines.iter().cloned());
        }
        all.append(counted.record.clone());
    }
    let mut out = report(&all, &loads);
    out.defence = stands;
    // A score line runs through one match, not through many.
    out.points.clear();
    Ok((
        Season {
            team,
            report: out,
            matches,
            waiting,
            seasons,
        },
        all,
    ))
}

/// What a team should work on and the order it should serve in, from the
/// matches counted for it.
pub fn coach(
    library: &Library,
    team: i64,
    of: Option<&str>,
    choices: &Choices,
    cache: &mut Cache,
) -> Result<Coach> {
    let (found, record) = season(library, team, of, cache)?;
    let roster = library.roster(team)?;
    let mut squad: Vec<Squad> = Vec::new();
    for entry in &roster {
        // One player however many seasons they are listed in.
        let Some(key) = key_of(&roster, &entry.name) else {
            continue;
        };
        if squad.iter().any(|p| p.key == key) {
            continue;
        }
        squad.push(Squad {
            key,
            name: entry.name.clone(),
            setter: entry.position.to_lowercase().starts_with("set"),
            libero: entry.libero,
            height_cm: entry.height_cm,
        });
    }
    let matches = found.matches.len() as u32;
    Ok(vball_stats::coach::coach(&record, &found.report, &squad, choices, matches))
}

/// How a person looked and played in a video.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct Profile {
    /// Standing height estimated from the picture, in metres.
    pub height_m: Option<f32>,
    /// Shares of their touches: serve, receive, set, attack, block, dig.
    pub shares: [f32; 6],
    pub touches: u32,
}

/// Touches it takes before what someone does says anything about who they are.
const ENOUGH_TOUCHES: u32 = 8;

/// The height at which a point over `floor` shows at `row` of the picture.
fn height_at(camera: &Camera, floor: [f32; 2], row: f64) -> Option<f32> {
    let row_at = |z: f64| {
        camera
            .project([f64::from(floor[0]), f64::from(floor[1]), z])
            .map(|p| p[1])
    };
    let (mut low, mut high) = (0.5, 3.0);
    if row_at(low)? < row || row_at(high)? > row {
        return None;
    }
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if row_at(middle)? > row {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(low as f32)
}

/// Everyone playing in a video, by their number there.
pub fn profiles(library: &Library, id: i64) -> Result<BTreeMap<u16, Profile>> {
    let mut heights: BTreeMap<u16, Vec<f32>> = BTreeMap::new();
    if let Some(camera) = camera(library, id)? {
        for p in players(library, id, &camera)? {
            let on_court = (0.0..=9.0).contains(&p.at[0]) && (0.0..=18.0).contains(&p.at[1]);
            // A box cut off by the edge of the picture says nothing of height.
            if p.person == 0 || !on_court || p.bbox[1] < 0.01 || p.bbox[3] > 0.99 {
                continue;
            }
            if let Some(h) = height_at(&camera, p.at, f64::from(p.bbox[1]) * camera.height) {
                heights.entry(p.person).or_default().push(h);
            }
        }
    }
    let mut out: BTreeMap<u16, Profile> = BTreeMap::new();
    for (person, mut seen) in heights {
        seen.sort_by(f32::total_cmp);
        // Above the middle: people crouch more than they jump.
        out.entry(person).or_default().height_m = Some(seen[seen.len() * 3 / 4]);
    }
    if let Some(game) = events::saved(library, id)? {
        for touch in game
            .rallies
            .iter()
            .filter(|r| !r.void)
            .flat_map(|r| &r.touches)
        {
            let slot = match touch.action {
                Action::Serve => 0,
                Action::Reception => 1,
                Action::Set => 2,
                Action::Attack => 3,
                Action::Block => 4,
                Action::Dig => 5,
                _ => continue,
            };
            if touch.person != 0 {
                let p = out.entry(touch.person).or_default();
                p.shares[slot] += 1.0;
                p.touches += 1;
            }
        }
    }
    for p in out.values_mut() {
        if p.touches > 0 {
            p.shares = p.shares.map(|n| n / p.touches as f32);
        }
    }
    Ok(out)
}

/// How unlike two sightings of a player are: under 1 is a close match. `None`
/// if there is nothing to compare.
fn unlike(a: &Profile, b: &Profile) -> Option<f32> {
    let height = a
        .height_m
        .zip(b.height_m)
        .map(|(x, y)| (x - y).abs() / 0.07);
    let role = (a.touches >= ENOUGH_TOUCHES && b.touches >= ENOUGH_TOUCHES).then(|| {
        1.5 * a
            .shares
            .iter()
            .zip(b.shares)
            .map(|(x, y)| (x - y).abs())
            .sum::<f32>()
    });
    match (height, role) {
        (Some(h), Some(r)) => Some((h + r) / 1.6),
        // One clue alone is weaker than two.
        (Some(h), None) => Some(h + 0.4),
        (None, Some(r)) => Some(r + 0.4),
        (None, None) => None,
    }
}

/// The colours a side wore, averaged over its players.
fn kit(library: &Library, id: i64, side: u8) -> Result<Option<Vec<u8>>> {
    let Some(saved) = summary(library, id)? else {
        return Ok(None);
    };
    let team: HashSet<u16> = saved
        .people
        .iter()
        .filter(|p| p.player && p.team == side)
        .map(|p| p.id)
        .collect();
    let mut sum = [0u64; LOOK];
    let mut n = 0;
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        let who = library.identity_segment(id, segment.n)?;
        for (p, &(person, sure)) in tracks.people.iter().zip(&who) {
            if sure >= 50 && team.contains(&person) && p.look.iter().any(|&v| v > 0) {
                for (total, &v) in sum.iter_mut().zip(&p.look) {
                    *total += u64::from(v);
                }
                n += 1;
            }
        }
    }
    Ok((n > 0).then(|| sum.iter().map(|&t| (t / n) as u8).collect()))
}

fn alike(a: &[u8], b: &[u8]) -> f32 {
    let (mut shared, mut either) = (0u32, 0u32);
    for (&x, &y) in a.iter().zip(b) {
        shared += u32::from(x.min(y));
        either += u32::from(x.max(y));
    }
    shared as f32 / either.max(1) as f32
}

/// The library team whose colours a side of this video most resembles, if one
/// stands out.
fn team_like(library: &Library, id: i64, side: u8) -> Result<Option<i64>> {
    let Some(mine) = kit(library, id, side)? else {
        return Ok(None);
    };
    let mut best: BTreeMap<i64, f32> = BTreeMap::new();
    for (video, team, look) in library.kits()? {
        if video != id {
            let found = best.entry(team).or_default();
            *found = found.max(alike(&mine, &look));
        }
    }
    let mut ranked: Vec<(i64, f32)> = best.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(ranked.first().and_then(|&(team, how)| {
        let next = ranked.get(1).map_or(0.0, |r| r.1);
        (how > 0.5 && how - next > 0.03).then_some(team)
    }))
}

/// A guess at who a person is.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Guess {
    pub person: u16,
    pub name: String,
    /// Whether it stands well clear of the next best guess.
    pub sure: bool,
}

/// What to fill in when a video's players are first named.
#[derive(Serialize, TS, Clone, Debug, Default)]
pub struct Suggestions {
    /// Names of the teams of sides 1 and 2, as saved or as guessed; empty if
    /// there is no telling.
    pub teams: [String; 2],
    pub guesses: Vec<Guess>,
    /// Sides whose players aren't of interest, for this video or for the team.
    pub ignored: [bool; 2],
}

pub fn suggest(library: &Library, id: i64, chosen: [Option<String>; 2]) -> Result<Suggestions> {
    let info = library.match_info(id)?;
    let teams = library.teams()?;
    let mut out = Suggestions::default();
    let mut ids = [None::<i64>; 2];
    for side in 0..2 {
        ids[side] = match &chosen[side] {
            Some(name) => teams.iter().find(|t| same(&t.name, name)).map(|t| t.id),
            None => match [info.team1, info.team2][side] {
                Some(saved) => Some(saved),
                // Saved with no team: that was the user's choice, so no guess.
                None if library.match_saved(id)? => None,
                None => team_like(library, id, side as u8 + 1)?,
            },
        };
    }
    // The same colours can't be both sides.
    if ids[0].is_some() && ids[0] == ids[1] && chosen[1].is_none() {
        ids[1] = None;
    }
    for side in 0..2 {
        out.teams[side] = chosen[side].clone().unwrap_or_else(|| {
            teams
                .iter()
                .find(|t| Some(t.id) == ids[side])
                .map_or_else(String::new, |t| t.name.clone())
        });
    }
    for side in 0..2 {
        out.ignored[side] = library.side_ignored(id, side)?
            || match ids[side] {
                Some(team) => library.team_ignored(team)?,
                None => false,
            };
    }
    // People are guessed at from what the analysis saw of each, under its own
    // numbering of them, so not for another version's people.
    if !crate::versions::people_are_own(library, id)? {
        return Ok(out);
    }
    let Some(saved) = summary(library, id)? else {
        return Ok(out);
    };
    let here = profiles(library, id)?;
    for (side, team) in ids.iter().enumerate() {
        let Some(team) = *team else { continue };
        if out.ignored[side] {
            continue;
        }
        let roster = library.roster(team)?;
        let past = library.profiles(team)?;
        let taken: Vec<&str> = saved
            .people
            .iter()
            .filter(|p| usize::from(p.team) == side + 1)
            .filter_map(|p| p.name.as_deref())
            .collect();
        let mut pairs: Vec<(f32, u16, String)> = Vec::new();
        for person in saved
            .people
            .iter()
            .filter(|p| p.player && usize::from(p.team) == side + 1 && p.name.is_none())
        {
            let Some(mine) = here.get(&person.id) else {
                continue;
            };
            let mut names: HashSet<String> = HashSet::new();
            for entry in &roster {
                if !names.insert(entry.name.to_lowercase())
                    || taken.iter().any(|t| same(t, &entry.name))
                {
                    continue;
                }
                let key = key_of(&roster, &entry.name);
                let best = past
                    .iter()
                    .filter(|(video, player, _)| *video != id && Some(*player as u32) == key)
                    .filter_map(|(_, _, json)| serde_json::from_str::<Profile>(json).ok())
                    .filter_map(|then| unlike(mine, &then))
                    .min_by(f32::total_cmp)
                    .or_else(|| {
                        let listed = Profile {
                            height_m: entry.height_cm.map(|cm| cm as f32 / 100.0),
                            ..Profile::default()
                        };
                        unlike(mine, &listed)
                    });
                if let Some(how) = best {
                    pairs.push((how, person.id, entry.name.clone()));
                }
            }
        }
        out.guesses.extend(assign(pairs));
    }
    Ok(out)
}

/// Pairs people with names, closest first, each used once. A guess is sure if
/// it is close and nothing else comes near it.
fn assign(mut pairs: Vec<(f32, u16, String)>) -> Vec<Guess> {
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut people = HashSet::new();
    let mut names = HashSet::new();
    let mut out = Vec::new();
    for (how, person, name) in &pairs {
        if *how > 2.0 || people.contains(person) || names.contains(name) {
            continue;
        }
        let clear = pairs.iter().all(|(other, p, n)| {
            (p == person && n == name) || (p != person && n != name) || *other > how + 0.5
        });
        people.insert(*person);
        names.insert(name.clone());
        out.push(Guess {
            person: *person,
            name: name.clone(),
            sure: clear && *how < 1.0,
        });
    }
    out
}

/// One person's name, as the user has settled it.
#[derive(Deserialize, TS, Clone, Debug)]
pub struct Named {
    pub person: u16,
    pub name: String,
}

/// Records which teams a video shows and who its players are, adds anyone new
/// to the rosters, and learns how they looked for next time.
pub fn name_players(
    library: &mut Library,
    info: &MatchInfo,
    teams: [String; 2],
    names: &[Named],
) -> Result<()> {
    let id = info.video;
    let mut info = info.clone();
    let mut side_team = [None; 2];
    for (side, name) in teams.iter().enumerate() {
        if !name.trim().is_empty() {
            side_team[side] = Some(library.team_named(name)?);
        }
    }
    [info.team1, info.team2] = side_team;
    library.save_match_info(&info)?;
    library.save_ignored(id, side_team, info.ignored)?;
    // Only what changed from what was on screen, so that nothing is worked out
    // again for nothing, and names that weren't shown are left alone.
    let shown = crate::identify::active_summary(library, id)?.map(|s| s.people).unwrap_or_default();
    let changed: Vec<&Named> = names
        .iter()
        .filter(|named| {
            shown
                .iter()
                .find(|p| p.id == named.person)
                .is_some_and(|p| p.name.as_deref().unwrap_or("") != named.name.trim())
        })
        .collect();
    let people: Vec<u16> = changed.iter().map(|n| n.person).collect();
    let own = crate::versions::own_numbers(library, id, &people)?;
    for (named, person) in changed.into_iter().zip(own) {
        crate::versions::say_about(library, id, person, Some(&named.name), None, None)?;
    }
    events::work_out(library, id)?;
    learn(library, id)
}

/// Adds named players to the rosters, and remembers how they and their teams
/// looked in this video.
pub fn learn(library: &Library, id: i64) -> Result<()> {
    let info = library.match_info(id)?;
    let Some(saved) = crate::identify::active_summary(library, id)? else {
        return Ok(());
    };
    // How people looked is only known for the analysis's own numbering of them.
    let ours = crate::versions::people_are_own(library, id)?;
    let here = if ours { profiles(library, id)? } else { Default::default() };
    for (side, team) in [info.team1, info.team2].into_iter().enumerate() {
        let Some(team) = team else { continue };
        if let Some(look) = kit(library, id, side as u8 + 1)? {
            library.save_kit(id, team, &look)?;
        }
        // Their colours are kept, to know them again; their players aren't.
        if info.ignored[side] {
            continue;
        }
        for person in saved
            .people
            .iter()
            .filter(|p| p.player && usize::from(p.team) == side + 1)
        {
            let Some(name) = &person.name else { continue };
            if key_of(&library.roster(team)?, name).is_none() {
                library.save_player(&RosterEntry {
                    team,
                    season: info.season.clone(),
                    name: name.clone(),
                    ..RosterEntry::default()
                })?;
            }
            if let (Some(key), Some(profile)) =
                (key_of(&library.roster(team)?, name), here.get(&person.id))
            {
                library.save_profile(id, i64::from(key), &serde_json::to_string(profile)?)?;
            }
        }
    }
    Ok(())
}

/// Deletes a player: their roster entries, the names given to them in videos,
/// and what was saved of how they look.
pub fn forget(library: &mut Library, player: i64) -> Result<()> {
    let Some(entry) = library.roster_entry(player)? else {
        return Ok(());
    };
    for video in library.list()? {
        let id = video.video.id;
        let info = library.match_info(id)?;
        for (side, team) in [info.team1, info.team2].into_iter().enumerate() {
            if team == Some(entry.team) {
                forget_name(library, id, side as u8 + 1, &entry.name)?;
            }
        }
    }
    for other in library.roster(entry.team)? {
        if same(&other.name, &entry.name) {
            library.remove_player(other.id)?;
        }
    }
    library.compact()
}

/// The cells of one line of a pasted or saved table.
fn cells(line: &str, separator: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let last = out.last_mut().expect("never empty");
        if c == '"' {
            if quoted && chars.peek() == Some(&'"') {
                last.push('"');
                chars.next();
            } else {
                quoted = !quoted;
            }
        } else if c == separator && !quoted {
            out.push(String::new());
        } else {
            last.push(c);
        }
    }
    out.iter().map(|c| c.trim().to_string()).collect()
}

const COLUMNS: [&str; 7] = [
    "name", "number", "position", "height", "reach", "libero", "captain",
];

/// A height written in centimetres or metres.
fn centimetres(text: &str) -> Option<u32> {
    let value: f32 = text
        .trim_end_matches(['c', 'm', ' '])
        .replace(',', ".")
        .parse()
        .ok()?;
    let cm = if value < 4.0 { value * 100.0 } else { value };
    (80.0..=380.0).contains(&cm).then(|| cm.round() as u32)
}

/// A roster from a CSV file or a pasted table: a heading line naming the
/// columns, in any order, or without one the columns in the order of
/// `COLUMNS`.
pub fn parse_roster(text: &str, team: i64, season: &str) -> Result<Vec<RosterEntry>> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|l| !l.trim().is_empty()).peekable();
    let Some(first) = lines.peek() else {
        return Ok(Vec::new());
    };
    let separator = ['\t', ';', ',']
        .into_iter()
        .find(|&s| first.contains(s))
        .unwrap_or(',');
    let heading: Vec<String> = cells(first, separator)
        .iter()
        .map(|c| c.to_lowercase())
        .collect();
    let columns: Vec<Option<usize>> = if heading.iter().any(|c| c.starts_with("name")) {
        lines.next();
        COLUMNS
            .iter()
            .map(|name| heading.iter().position(|c| c.starts_with(name)))
            .collect()
    } else {
        (0..COLUMNS.len()).map(Some).collect()
    };
    let yes = |v: &str| matches!(v.to_lowercase().as_str(), "1" | "y" | "yes" | "true" | "x");
    Ok(lines
        .filter_map(|line| {
            let row = cells(line, separator);
            let at = |i: usize| {
                columns[i]
                    .and_then(|c| row.get(c))
                    .map_or("", String::as_str)
            };
            (!at(0).is_empty()).then(|| RosterEntry {
                id: 0,
                team,
                season: season.trim().to_string(),
                name: at(0).to_string(),
                number: at(1).to_string(),
                position: at(2).to_string(),
                height_cm: centimetres(at(3)),
                reach_cm: centimetres(at(4)),
                libero: yes(at(5)),
                captain: yes(at(6)),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(height: f32, shares: [f32; 6]) -> Profile {
        Profile {
            height_m: Some(height),
            shares,
            touches: 20,
        }
    }

    #[test]
    fn rosters_are_read_with_or_without_a_heading() {
        let saved =
            "\u{feff}Number;Name;Height;Libero\n7;\"Ng; Ana\";1,82;\n3;Bo;175 cm;yes\n;;;\n";
        let got = parse_roster(saved, 4, " 2026 ").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(
            (got[0].name.as_str(), got[0].number.as_str()),
            ("Ng; Ana", "7")
        );
        assert_eq!((got[0].height_cm, got[0].libero), (Some(182), false));
        assert_eq!(
            (got[1].height_cm, got[1].libero, got[1].team),
            (Some(175), true, 4)
        );
        assert_eq!(got[1].season, "2026");
        let pasted = "Ana\t7\tsetter\t182\nBo";
        let got = parse_roster(pasted, 1, "").unwrap();
        assert_eq!(got[0].position, "setter");
        assert_eq!((got.len(), got[1].height_cm), (2, None));
    }

    #[test]
    fn guesses_pair_the_closest_first_and_say_when_unsure() {
        let setter = [0.2, 0.0, 0.7, 0.0, 0.0, 0.1];
        let hitter = [0.2, 0.2, 0.0, 0.5, 0.1, 0.0];
        let a = profile(1.80, setter);
        let b = profile(1.92, hitter);
        assert!(unlike(&a, &profile(1.81, setter)).unwrap() < 0.3);
        assert!(unlike(&a, &b).unwrap() > 1.0);
        assert!(unlike(&Profile::default(), &a).is_none());
        let pairs = vec![
            (0.1, 1, "Ana".into()),
            (1.8, 1, "Bo".into()),
            (0.2, 2, "Bo".into()),
            (0.6, 3, "Cy".into()),
            (0.7, 3, "Di".into()),
        ];
        let got = assign(pairs);
        assert_eq!(got.len(), 3);
        assert!(got[0].sure && got[1].sure);
        // Two names fit the third about equally.
        assert!(!got[2].sure && got[2].name == "Cy");
    }
}
