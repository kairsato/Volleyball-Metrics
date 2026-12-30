//! Teams across videos: who each person is on a roster, figures for a team over
//! many matches, suggestions for naming the players of a new video, and
//! forgetting a player.
//!
//! A person is tied to a roster by the name the user gave them, so the tie
//! holds however often a video is worked out again.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::tracks::LOOK;
use vball_stats::acts::Seen;
use vball_stats::coach::{Choices, Coach, Squad};
use vball_stats::load::{Load, Stand};
use vball_stats::ratings::Rating;
use vball_stats::report::{Figure, Report, report};
use vball_stats::{Member, Record};
use vball_store::{Library, MatchInfo, RosterEntry, Team, Video};

use crate::events;
use crate::group;
use crate::identify::{forget_name, summary};
use crate::recognise::{self, Looks};
use crate::stats::{self, Whole};

/// Keys of players on no roster start here, above any roster id.
pub(crate) const LOOSE: u32 = 1 << 30;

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

/// Heights and standing reaches the user gave on the roster, in metres, by the
/// player's number in the video. Of one name's seasons, the video's own counts
/// first, then the latest that says.
pub fn measured(library: &Library, id: i64) -> Result<BTreeMap<u16, [Option<f64>; 2]>> {
    let info = library.match_info(id)?;
    let rosters = rosters(library, &info)?;
    let mut out = BTreeMap::new();
    for p in crate::identify::active_summary(library, id)?.iter().flat_map(|s| &s.people) {
        let (Some(name), 1..=2) = (&p.name, p.team) else { continue };
        let mut mine: Vec<&RosterEntry> = rosters[usize::from(p.team) - 1].iter().filter(|r| same(&r.name, name)).collect();
        mine.sort_by_key(|r| (r.season == info.season, r.season.clone()));
        let said = |of: fn(&RosterEntry) -> Option<u32>| mine.iter().rev().find_map(|r| of(r)).map(|cm| f64::from(cm) / 100.0);
        let found = [said(|r| r.height_cm), said(|r| r.reach_cm)];
        if found.iter().any(Option::is_some) {
            out.insert(p.id, found);
        }
    }
    Ok(out)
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

/// One video of a match.
#[derive(Serialize, TS, Clone, Debug)]
pub struct InVideo {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
}

/// A team's figures in one match.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Trend {
    /// Its first video.
    #[ts(type = "number")]
    pub video: i64,
    /// All of them, in order.
    pub videos: Vec<InVideo>,
    pub date: String,
    pub name: String,
    /// What the team is called.
    pub team: String,
    /// Nothing if nobody has said who they were.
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
#[derive(Clone)]
pub(crate) struct Counted {
    pub record: Record,
    pub loads: HashMap<u32, Vec<Load>>,
    pub stands: Vec<Stand>,
    pub trend: Option<Trend>,
}

/// A team's matches, each counted with the team as team 1.
pub(crate) struct Gathered {
    /// Oldest first, each with what it is put in order by.
    pub matches: Vec<((String, i64), Arc<Counted>)>,
    pub waiting: Vec<String>,
    pub seasons: Vec<String>,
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

/// Counts one match for the team that is `ours` of `[1, 2]`, over all its videos.
/// `names` are the team's and its opponent's. `None` until some of its rallies are
/// worked out.
fn count(
    library: &Library,
    info: &MatchInfo,
    videos: &[Video],
    counted: &[group::Counted],
    ours: [u8; 2],
    seen: &[Vec<Seen>],
    names: [&str; 2],
) -> Result<Option<Counted>> {
    let Some(Whole { mut record, mut loads, mut stands }) = stats::whole(library, counted, seen, ours)? else {
        return Ok(None);
    };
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
        video: videos[0].id,
        videos: videos.iter().map(|v| InVideo { id: v.id, name: v.name.clone() }).collect(),
        date: info.date.clone(),
        name: videos.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(" + "),
        team: names[0].to_string(),
        opponent: names[1].to_string(),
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
    let Gathered { matches, waiting, seasons } = gather(library, &team, season, cache)?;
    let (report, matches, all) = together(matches.iter().map(|(_, m)| m.as_ref()));
    Ok((
        Season {
            team,
            report,
            matches,
            waiting,
            seasons,
        },
        all,
    ))
}

/// Counts every match of a team, or those of one season.
pub(crate) fn gather(library: &Library, team: &Team, season: Option<&str>, cache: &mut Cache) -> Result<Gathered> {
    let mut found = Vec::new();
    let mut seasons = Vec::new();
    let entries = library.list()?;
    for entry in &entries {
        // A match in several videos is met once, at its first.
        if entry.group.is_some_and(|g| g.place > 0) {
            continue;
        }
        let info = library.match_info(entry.video.id)?;
        if info.team1 != Some(team.id) && info.team2 != Some(team.id) {
            continue;
        }
        if !info.season.is_empty() && !seasons.contains(&info.season) {
            seasons.push(info.season.clone());
        }
        if season.is_none_or(|s| s == info.season) {
            let parts = library.parts(entry.video.id)?;
            let videos: Vec<Video> = parts.iter().filter_map(|p| entries.iter().find(|e| e.video.id == p.video)).map(|e| e.video.clone()).collect();
            found.push((info, parts, videos));
        }
    }
    seasons.sort();
    found.sort_by(|a, b| (&a.0.date, a.2[0].added_ms).cmp(&(&b.0.date, b.2[0].added_ms)));

    let mut matches = Vec::new();
    let mut waiting = Vec::new();
    for (info, parts, videos) in found {
        // The team asked about is always team 1.
        let ours = if info.team2 == Some(team.id) {
            [2, 1]
        } else {
            [1, 2]
        };
        let seen = parts.iter().map(|p| seen(library, p.video, group::pair(ours, p.turned))).collect::<Result<Vec<_>>>()?;
        // Nothing for a side nobody has named: "Team 2" in one match isn't the
        // "Team 2" of another, and the two would be counted as one opponent.
        let opponent = match if ours[0] == 1 { info.team2 } else { info.team1 } {
            Some(_) => team_names(library, info.video)?[usize::from(ours[0] == 1)].clone(),
            None => String::new(),
        };
        // Everything a count depends on. Names and rosters are in `seen`.
        let key = format!(
            "{} {} {} {opponent} {:?} {:?}",
            info.practice,
            info.date,
            team.name,
            parts
                .iter()
                .map(|p| (p, library.game_version(p.video), library.identity_version(p.video)))
                .collect::<Vec<_>>(),
            seen.iter()
                .map(|s| s.iter().map(|s| (s.local, &s.member)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
        // Videos of it that can't be counted yet leave the rest to count.
        waiting.extend(videos.iter().filter(|v| library.game_version(v.id) == 0).map(|v| v.name.clone()));
        let counted = match cache.0.get(&key) {
            Some(counted) => counted.clone(),
            None => {
                let scored = group::count(library, &parts)?;
                let Some(counted) = count(library, &info, &videos, &scored, ours, &seen, [&team.name, &opponent])? else {
                    waiting.extend(videos.into_iter().map(|v| v.name));
                    continue;
                };
                let counted = Arc::new(counted);
                cache.0.insert(key, counted.clone());
                counted
            }
        };
        matches.push(((info.date, videos[0].added_ms), counted));
    }
    waiting.sort();
    waiting.dedup();
    Ok(Gathered { matches, waiting, seasons })
}

/// Adds matches up, in the order given.
pub(crate) fn together<'a>(counted: impl Iterator<Item = &'a Counted>) -> (Report, Vec<Trend>, Record) {
    let mut all = Record::default();
    let mut loads = HashMap::new();
    let mut stands = Vec::new();
    let mut matches = Vec::new();
    for counted in counted {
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
    (out, matches, all)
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

/// The colours each side wore.
type Kits = [Option<Vec<u8>>; 2];

/// The colours a side wore, averaged over its players. Working it out reads the
/// whole video's tracks and it is asked for often, so it is kept until people
/// are told apart again.
pub(crate) fn kit(library: &Library, id: i64, side: u8) -> Result<Option<Vec<u8>>> {
    static KEPT: LazyLock<Mutex<HashMap<(PathBuf, i64), (u64, Kits)>>> = LazyLock::new(Mutex::default);
    let version = library.identity_version(id);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let key = (library.dir().to_path_buf(), id);
    if kept.get(&key).is_none_or(|k| k.0 != version) {
        kept.insert(key.clone(), (version, kits(library, id)?));
    }
    Ok(kept[&key].1[usize::from(side) - 1].clone())
}

fn kits(library: &Library, id: i64) -> Result<Kits> {
    let Some(saved) = summary(library, id)? else {
        return Ok([None, None]);
    };
    let sides: HashMap<u16, usize> = saved
        .people
        .iter()
        .filter(|p| p.player && (1..=2).contains(&p.team))
        .map(|p| (p.id, usize::from(p.team) - 1))
        .collect();
    let mut sum = [[0u64; LOOK]; 2];
    let mut n = [0u64; 2];
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        let who = library.identity_segment(id, segment.n)?;
        for (p, &(person, sure)) in tracks.people.iter().zip(&who) {
            let Some(&side) = sides.get(&person) else { continue };
            if sure >= 50 && p.look.iter().any(|&v| v > 0) {
                for (total, &v) in sum[side].iter_mut().zip(&p.look) {
                    *total += u64::from(v);
                }
                n[side] += 1;
            }
        }
    }
    Ok([0, 1].map(|s| (n[s] > 0).then(|| sum[s].iter().map(|&t| (t / n[s]) as u8).collect())))
}

pub(crate) fn alike(a: &[u8], b: &[u8]) -> f32 {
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

/// Sides nobody has said anything about that are ignored: one whose team isn't
/// known, by name or by its colours, while the other's is. With neither known
/// both count, or a first match would have no players in it at all. `named` says
/// which sides have a name, and `teams` which of the library's teams they are.
/// A side left without a name beside one that has it isn't guessed at, as in
/// `suggest`.
fn unknown(library: &Library, id: i64, teams: [Option<i64>; 2], named: [bool; 2]) -> Result<[bool; 2]> {
    let mut like = teams;
    let saved = library.match_saved(id)?;
    for side in 0..2 {
        if !named[side] && !(saved && named[1 - side]) {
            // The same colours can't be both sides.
            like[side] = team_like(library, id, side as u8 + 1)?.filter(|t| like[1 - side] != Some(*t));
        }
    }
    let known = [named[0] || like[0].is_some(), named[1] || like[1].is_some()];
    Ok([!known[0] && known[1], !known[1] && known[0]])
}

/// Sides whose players aren't of interest: as was said of this video or of the
/// team, and otherwise a side whose team isn't known.
pub fn ignored(library: &Library, id: i64) -> Result<[bool; 2]> {
    let info = library.match_info(id)?;
    let teams = [info.team1, info.team2];
    ignored_as(library, id, teams, teams.map(|t| t.is_some()))
}

/// As `ignored`, if these were the video's teams.
fn ignored_as(library: &Library, id: i64, teams: [Option<i64>; 2], named: [bool; 2]) -> Result<[bool; 2]> {
    let mut out = [false; 2];
    let usual = unknown(library, id, teams, named)?;
    for side in 0..2 {
        out[side] = library.side_choice(id, side)?.unwrap_or(usual[side])
            || match teams[side] {
                Some(team) => library.team_ignored(team)?,
                None => false,
            };
    }
    Ok(out)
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

/// Which of the library's teams a video's sides are, as chosen, saved or known
/// by their colours.
fn teams_of(library: &Library, id: i64, chosen: &[Option<String>; 2]) -> Result<[Option<i64>; 2]> {
    let info = library.match_info(id)?;
    let teams = library.teams()?;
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
    Ok(ids)
}

/// Which of the library's teams a video's sides are, as saved or as guessed.
pub(crate) fn known_teams(library: &Library, id: i64) -> Result<[Option<i64>; 2]> {
    teams_of(library, id, &[None, None])
}

pub fn suggest(library: &Library, id: i64, chosen: [Option<String>; 2]) -> Result<Suggestions> {
    let info = library.match_info(id)?;
    let teams = library.teams()?;
    let mut out = Suggestions::default();
    let ids = teams_of(library, id, &chosen)?;
    for side in 0..2 {
        out.teams[side] = chosen[side].clone().unwrap_or_else(|| {
            teams
                .iter()
                .find(|t| Some(t.id) == ids[side])
                .map_or_else(String::new, |t| t.name.clone())
        });
    }
    let named = [0, 1].map(|s| ids[s].is_some() || chosen[s].as_deref().is_some_and(|n| !n.trim().is_empty()));
    out.ignored = ignored_as(library, id, ids, named)?;
    // Giving an ignored side a name that is new doesn't bring it back.
    let now = ignored(library, id)?;
    for side in 0..2 {
        let nameless = [info.team1, info.team2][side].is_none();
        out.ignored[side] |= named[side] && ids[side].is_none() && nameless && now[side];
    }
    // People are guessed at from what the analysis saw of each, under its own
    // numbering of them, so not for another version's people.
    if !crate::versions::is_own(library, id, "people")? {
        return Ok(out);
    }
    let Some(saved) = summary(library, id)? else {
        return Ok(out);
    };
    let here = recognise::looks(library, id)?;
    if here.is_empty() {
        return Ok(out);
    }
    let known = known_people(library, Some(id))?;
    let used = |name: &str| saved.people.iter().any(|p| p.name.as_deref().is_some_and(|n| same(n, name)));
    for (side, team) in ids.iter().enumerate() {
        let Some(team) = *team else { continue };
        if out.ignored[side] {
            continue;
        }
        let waiting: Vec<(u16, &Looks)> = saved
            .people
            .iter()
            .filter(|p| p.player && usize::from(p.team) == side + 1 && p.name.is_none())
            .filter_map(|p| Some((p.id, here.get(&p.id)?)))
            .collect();
        // Everyone is in a match once, so a name that is taken goes to nobody else.
        let known: Vec<&Known> = known.iter().filter(|k| !used(&k.name)).collect();
        let roster: Vec<String> = library.roster(team)?.into_iter().map(|p| p.name).filter(|n| !used(n)).collect();
        out.guesses.extend(guess(&waiting, &roster, team, &known));
    }
    Ok(out)
}

/// Someone named in a match, and how they looked in it.
struct Known {
    video: i64,
    team: i64,
    name: String,
    looks: Looks,
}

/// Everyone named in any match but one. Read afresh each time, so that every
/// name given or put right counts at once.
fn known_people(library: &Library, but: Option<i64>) -> Result<Vec<Known>> {
    let mut out = Vec::new();
    for entry in library.list()? {
        let video = entry.video.id;
        if Some(video) == but {
            continue;
        }
        let info = library.match_info(video)?;
        let Some(saved) = summary(library, video)?.filter(|_| info.team1.or(info.team2).is_some()) else {
            continue;
        };
        let mut looks = recognise::looks(library, video)?;
        for person in saved.people.into_iter().filter(|p| p.player) {
            let team = match person.team {
                1 => info.team1,
                2 => info.team2,
                _ => None,
            };
            if let (Some(team), Some(name), Some(looks)) = (team, person.name, looks.remove(&person.id)) {
                out.push(Known { video, team, name, looks });
            }
        }
    }
    Ok(out)
}

/// Faces of different people are about this alike, and of the same about 0.79.
const FACE_APART: f32 = 0.55;
/// The same for bodies in one team's clothes, which say less.
const BODY_APART: f32 = 0.75;
const BODY_COUNTS: f32 = 0.6;
/// Pictures of a face before it says half of what many would.
const FACES_HALF: f32 = 3.0;
/// A guess is sure when it scores this, which strangers seldom do, and is this
/// far clear of any other. Measured: see RESULTS.md.
const SURE: f32 = 0.20;
const CLEAR: f32 = 0.04;

/// How much someone looks like a person was in other matches: above 0 is more
/// like than not. Clothes only say anything within one team.
fn likeness(mine: &Looks, team: i64, then: &[&Known]) -> Option<f32> {
    let (mut faces, mut weight, mut most) = (0.0, 0.0, 0f32);
    let mut bodies = Vec::new();
    for k in then {
        if let (Some(a), Some(b)) = (&mine.face, &k.looks.face) {
            let n = mine.faces.min(k.looks.faces) as f32;
            let w = n / (n + FACES_HALF);
            faces += w * (vball_vision::face::alike(a, b) - FACE_APART);
            weight += w;
            most = most.max(w);
        }
        if let (true, Some(a), Some(b)) = (k.team == team, &mine.body, &k.looks.body) {
            bodies.push(BODY_COUNTS * (vball_vision::face::alike(a, b) - BODY_APART));
        }
    }
    if weight == 0.0 && bodies.is_empty() {
        return None;
    }
    let face = if weight > 0.0 { most * faces / weight } else { 0.0 };
    Some(face + bodies.iter().sum::<f32>() / bodies.len().max(1) as f32)
}

/// Who each of these people most likely is, no name twice, so that they fit best
/// taken together. Names come from the team's roster, and from another team only
/// when that is all but certain.
fn guess(people: &[(u16, &Looks)], roster: &[String], team: i64, known: &[&Known]) -> Vec<Guess> {
    let mut names: Vec<(&str, bool)> = Vec::new();
    for (name, listed) in roster.iter().map(|n| (n, true)).chain(known.iter().map(|k| (&k.name, false))) {
        if !names.iter().any(|(n, _)| same(n, name)) {
            names.push((name, listed));
        }
    }
    let table: Vec<Vec<Option<f32>>> = people
        .iter()
        .map(|(_, looks)| {
            names
                .iter()
                .map(|&(name, listed)| {
                    let then: Vec<&Known> = known.iter().copied().filter(|k| same(&k.name, name)).collect();
                    likeness(looks, team, &then).filter(|&how| listed || how > SURE)
                })
                .collect()
        })
        .collect();
    // Any guess is worth more than none, and a likelier one more than that.
    let worth: Vec<Vec<i64>> =
        table.iter().map(|row| row.iter().map(|how| how.map_or(0, |h| ((h + 4.0) * 1e6) as i64)).collect()).collect();
    if names.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, chosen) in vball_identity::score::assign(&worth).into_iter().enumerate() {
        let Some((j, how)) = chosen.and_then(|j| Some((j, table[i][j]?))) else {
            continue;
        };
        let across = (0..names.len()).filter(|&n| n != j).filter_map(|n| table[i][n]);
        let down = (0..people.len()).filter(|&p| p != i).filter_map(|p| table[p][j]);
        let next = across.chain(down).fold(f32::NEG_INFINITY, f32::max);
        out.push(Guess { person: people[i].0, name: names[j].0.to_string(), sure: how > SURE && how - next > CLEAR });
    }
    out
}

/// How well one match's players are guessed from the others.
#[derive(Clone, Debug)]
pub struct Checked {
    pub video: String,
    pub team: String,
    /// Players named, each with the guess at them, if there was one.
    pub players: Vec<(String, Option<Guess>)>,
}

/// Guesses at everyone who has been named, as if their match hadn't been, from
/// up to `most` other matches, to be held against the names.
pub fn check(library: &Library, most: usize) -> Result<Vec<Checked>> {
    let teams = library.teams()?;
    let all = known_people(library, None)?;
    let mut sides: Vec<(i64, i64)> = all.iter().map(|k| (k.video, k.team)).collect();
    sides.sort_unstable();
    sides.dedup();
    let mut out = Vec::new();
    for (video, team) in sides {
        let mine: Vec<&Known> = all.iter().filter(|k| (k.video, k.team) == (video, team)).collect();
        let mut others: Vec<i64> = all.iter().filter(|k| k.video != video && k.team == team).map(|k| k.video).collect();
        others.dedup();
        others.truncate(most);
        let known: Vec<&Known> = all.iter().filter(|k| others.contains(&k.video)).collect();
        // Numbered by their place in `mine`.
        let people: Vec<(u16, &Looks)> = mine.iter().enumerate().map(|(i, k)| (i as u16, &k.looks)).collect();
        let roster: Vec<String> = library.roster(team)?.into_iter().map(|p| p.name).collect();
        let guesses = guess(&people, &roster, team, &known);
        out.push(Checked {
            video: library.get(video)?.video.name,
            team: teams.iter().find(|t| t.id == team).map_or_else(String::new, |t| t.name.clone()),
            players: mine
                .iter()
                .enumerate()
                .map(|(i, k)| (k.name.clone(), guesses.iter().find(|g| usize::from(g.person) == i).cloned()))
                .collect(),
        });
    }
    Ok(out)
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
    // What would be so anyway isn't kept as something the user said, so that it
    // still follows from which teams are known.
    let usual = unknown(library, id, side_team, side_team.map(|t| t.is_some()))?;
    let mut said = [None; 2];
    for side in 0..2 {
        if side_team[side].is_some() || info.ignored[side] != usual[side] || library.side_choice(id, side)?.is_some() {
            said[side] = Some(info.ignored[side]);
        }
    }
    library.save_ignored(id, side_team, said)?;
    group::settle(library, id)?;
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
    // The other videos of the match show the same teams.
    for part in library.parts(id)? {
        learn(library, part.video)?;
    }
    // Naming a team or ignoring one changes whose measurements may be kept, and
    // a team is ignored in every match it is in.
    for video in library.list()? {
        let other = library.match_info(video.video.id)?;
        let shares = [other.team1, other.team2].into_iter().flatten().any(|t| side_team.contains(&Some(t)));
        if video.video.id == id || shares {
            recognise::tidy(library, video.video.id)?;
        }
    }
    Ok(())
}

/// Adds named players to the rosters, and remembers what their teams wore in
/// this video. How the players themselves look is measured by `recognise`.
pub fn learn(library: &Library, id: i64) -> Result<()> {
    let info = library.match_info(id)?;
    let Some(saved) = crate::identify::active_summary(library, id)? else {
        return Ok(());
    };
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
        // One further in is an inch mark, as in 5'10".
        if c == '"' && (quoted || last.is_empty()) {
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

/// A height written in centimetres, metres, or feet and inches such as 5'10".
fn centimetres(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let feet = text.split_once('\'').or_else(|| text.split_once('\u{2019}')).or_else(|| text.split_once("ft"));
    if let Some((feet, inches)) = feet {
        let feet: f32 = feet.trim().parse().ok()?;
        let inches = inches.trim_end_matches(['"', '\'', '\u{201d}', 'i', 'n', '.', ' ']).trim_start_matches(['.', ' ']);
        let inches: f32 = if inches.is_empty() { 0.0 } else { inches.parse().ok()? };
        let cm = (feet * 12.0 + inches) * 2.54;
        return ((0.0..12.0).contains(&inches) && (80.0..=380.0).contains(&cm)).then(|| cm.round() as u32);
    }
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

    /// Someone whose face and body point along `face` and `body`, a little off.
    fn looks(face: usize, faces: usize, body: usize) -> Looks {
        let along = |n: usize, k: usize| {
            let mut v = vec![0.5 / (n as f32).sqrt(); n];
            v[k] = 1.0;
            vball_vision::face::unit(v).unwrap()
        };
        Looks { face: (faces > 0).then(|| along(16, face)), faces, body: Some(along(16, body)) }
    }

    fn known(video: i64, team: i64, name: &str, looks: Looks) -> Known {
        Known { video, team, name: name.into(), looks }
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
        let feet = "name,height,reach,libero\nAna,5'10\",7 ft 8 in,yes\nBo,\"6'1\"\"\",7',\nCy,5'14\",,";
        let got: Vec<_> = parse_roster(feet, 1, "").unwrap().iter().map(|p| (p.height_cm, p.reach_cm, p.libero)).collect();
        assert_eq!(got, [(Some(178), Some(234), true), (Some(185), Some(213), false), (None, None, false)]);
    }

    #[test]
    fn a_team_that_is_not_known_is_ignored_until_told_otherwise() {
        let dir = std::env::temp_dir().join(format!("vball-ignored-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut lib = Library::open(&dir).unwrap();
        let video = vball_store::NewVideo { width: 1920, height: 1080, fps: 30.0, duration_s: 20.0, start_s: 0.0 };
        let id = lib.add(std::path::Path::new("a.mp4"), &video).unwrap();
        let other = lib.add(std::path::Path::new("b.mp4"), &video).unwrap();
        // As the Teams panel does it: what is ignored under the new names is saved with them.
        let name = |lib: &mut Library, id: i64, names: [&str; 2]| {
            let mut info = lib.match_info(id).unwrap();
            info.ignored = suggest(lib, id, names.map(|n| Some(n.to_string()))).unwrap().ignored;
            name_players(lib, &info, names.map(String::from), &[]).unwrap();
            ignored(lib, id).unwrap()
        };
        let tick = |lib: &mut Library, id: i64, on: [bool; 2]| {
            let info = MatchInfo { ignored: on, ..lib.match_info(id).unwrap() };
            let names = [info.team1, info.team2].map(|t| lib.teams().unwrap().into_iter().find(|x| Some(x.id) == t).map_or(String::new(), |x| x.name));
            name_players(lib, &info, names, &[]).unwrap();
            ignored(lib, id).unwrap()
        };
        // With neither known, both count.
        assert_eq!(ignored(&lib, id).unwrap(), [false, false]);
        assert_eq!(name(&mut lib, id, ["Hawks", ""]), [false, true]);
        assert_eq!(lib.side_choice(id, 1).unwrap(), None);
        // Unticked, it stays so.
        assert_eq!(tick(&mut lib, id, [false, false]), [false, false]);
        assert_eq!(name(&mut lib, id, ["Hawks", ""]), [false, false]);
        assert_eq!(tick(&mut lib, id, [false, true]), [false, true]);
        // A new name keeps it ignored, there and in other videos.
        assert_eq!(name(&mut lib, id, ["Hawks", "Owls"]), [false, true]);
        assert_eq!(name(&mut lib, other, ["Owls", "Hawks"]), [true, false]);
        // A team that counts elsewhere counts once a side is named as it.
        assert_eq!(tick(&mut lib, id, [false, false]), [false, false]);
        assert_eq!(name(&mut lib, other, ["Owls", ""]), [false, true]);
        assert_eq!(name(&mut lib, other, ["Owls", "Hawks"]), [false, false]);
        drop(lib);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn once_a_name_is_taken_the_next_best_guess_takes_its_place() {
        let past = [known(1, 7, "Ana", looks(1, 20, 1)), known(1, 7, "Bo", looks(2, 20, 2)), known(2, 7, "Ana", looks(1, 20, 1))];
        let roster = ["Ana".to_string(), "Bo".into(), "Cy".into()];
        let (ana, bo) = (looks(1, 20, 1), looks(2, 20, 2));
        let all: Vec<&Known> = past.iter().collect();
        let got = guess(&[(4, &ana), (5, &bo)], &roster, 7, &all);
        assert_eq!(got.iter().map(|g| (g.person, g.name.as_str(), g.sure)).collect::<Vec<_>>(), [(4, "Ana", true), (5, "Bo", true)]);
        // Two cards that look like Ana: only one gets the name, and it isn't sure.
        let again = looks(1, 20, 1);
        let got = guess(&[(4, &ana), (5, &bo), (6, &again)], &roster, 7, &all);
        assert_eq!(got.iter().filter(|g| g.name == "Ana").count(), 1);
        assert!(got.iter().all(|g| g.name != "Ana" || !g.sure));
        // Ana named: the other card is guessed as whoever is left, unsurely.
        let left: Vec<&Known> = past.iter().filter(|k| k.name != "Ana").collect();
        let got = guess(&[(6, &again)], &roster[1..], 7, &left);
        assert_eq!((got[0].name.as_str(), got[0].sure), ("Bo", false));
        // Nobody has seen Cy, so nobody is guessed to be them.
        assert!(guess(&[(6, &again)], &roster[2..], 7, &[]).is_empty());
    }

    #[test]
    fn clothes_count_within_a_team_and_faces_across_teams() {
        let past = [known(1, 7, "Ana", looks(1, 20, 1)), known(1, 7, "Bo", looks(2, 20, 2))];
        let all: Vec<&Known> = past.iter().collect();
        let roster = ["Ana".to_string(), "Bo".into()];
        // No face to be seen: the clothes say who.
        let faceless = looks(1, 0, 2);
        assert_eq!(guess(&[(3, &faceless)], &roster, 7, &all)[0].name, "Bo");
        // In another team's clothes that would say nothing.
        assert!(guess(&[(3, &faceless)], &roster, 8, &all).is_empty());
        // Someone known elsewhere is found by face without being on the roster.
        let ana = looks(1, 20, 9);
        let got = guess(&[(3, &ana)], &[], 8, &all);
        assert_eq!((got.len(), got[0].name.as_str()), (1, "Ana"));
        // A stranger is nobody from elsewhere.
        let stranger = looks(5, 20, 5);
        assert!(guess(&[(3, &stranger)], &[], 8, &all).is_empty());
    }
}
