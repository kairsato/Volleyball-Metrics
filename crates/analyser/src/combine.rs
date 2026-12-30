//! Every version of a video put together into one: where versions say different
//! things about the same moment, the one that is surest is taken.
//!
//! What counts as surest, in order: something a person made by hand, then the
//! higher `confidence`, then a record that gives no confidence at all. A tie goes
//! to the earlier version in the list, so the analysis done here goes first.
//! Corrections made here are never undone: what was deleted stays deleted.
//!
//! Versions share nothing but time and the picture, so before records can be
//! compared each version's people are matched to the others' (by name, else by
//! their boxes) and its team numbers turned round if it counts them the other way.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::external::{ActionRow, COCO17, External, FORMAT, Move, PersonRow, PlayerRow, RallyRow, Source};

/// Pictures this close in time are the same picture.
const SAME_PICTURE_MS: i64 = 40;
/// Boxes in one picture that overlap this much are the same body.
const SAME_BODY: f32 = 0.3;
/// Two versions saying the same action this close together mean one touch.
const SAME_ACTION_MS: i64 = 400;
/// Two versions saying different actions mean one touch only this close: the
/// ball isn't played twice in less, except at the net.
const SAME_MOMENT_MS: i64 = 150;
/// How far a touch may be from a player's box, or from a deleted touch.
const NEAR_MS: i64 = 250;
/// Someone the first version didn't have, and who is neither named nor credited
/// with a touch, is listed only if seen in this many different seconds: less is
/// a scrap of another tool's tracking and not a person.
const SEEN_S: usize = 10;

/// What the user has taken away in the analysis done here.
#[derive(Debug, Default)]
pub struct Removed {
    /// Stretches said not to be rallies.
    pub rallies: Vec<(i64, i64)>,
    /// Times of touches said not to be there.
    pub touches: Vec<i64>,
    /// Where someone said not to be playing was seen.
    pub not_playing: Vec<(i64, [f32; 4])>,
}

/// How much a record is to be believed. The higher one wins.
type Rank = (u8, f32, Reverse<usize>);

fn rank(confidence: Option<f32>, source: Option<Source>, version: usize) -> Rank {
    let tier = match (source, confidence) {
        (Some(Source::Manual), _) => 2,
        (_, Some(_)) => 1,
        _ => 0,
    };
    (tier, confidence.unwrap_or(0.0), Reverse(version))
}

fn over(a: &Rank, b: &Rank) -> Ordering {
    a.partial_cmp(b).unwrap_or(Ordering::Equal)
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let both = w * h;
    both / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - both).max(1e-9)
}

/// The rows within `within` of `t_ms`, of rows in time order.
fn around(rows: &[PlayerRow], t_ms: i64, within: i64) -> std::ops::Range<usize> {
    rows.partition_point(|p| p.t_ms < t_ms - within)..rows.partition_point(|p| p.t_ms <= t_ms + within)
}

fn named(name: &Option<String>) -> Option<&str> {
    name.as_deref().map(str::trim).filter(|n| !n.is_empty())
}

struct Who {
    row: PersonRow,
    name: Option<Rank>,
    team: Option<Rank>,
}

/// One version's people, as they are known in the combined file.
struct Matched {
    /// The combined id of each of its ids. Absent: nobody who can be told.
    ids: HashMap<u32, u32>,
    /// For each of its rows, who that body is in the combined file.
    rows: Vec<Option<u32>>,
    /// Its 1 is our 2.
    swapped: bool,
}

#[derive(Default)]
struct People {
    who: BTreeMap<u32, Who>,
    /// In time order.
    rows: Vec<PlayerRow>,
}

impl People {
    /// Each of a version's rows paired with the row already held that shows the
    /// same body, no row taken twice.
    fn same_bodies(&self, rows: &[PlayerRow]) -> Vec<Option<usize>> {
        let mut out = vec![None; rows.len()];
        let mut taken = vec![false; self.rows.len()];
        let mut from = 0;
        while from < rows.len() {
            let t = rows[from].t_ms;
            let to = from + rows[from..].iter().take_while(|p| p.t_ms == t).count();
            let mut pairs: Vec<(f32, i64, usize, usize)> = Vec::new();
            for (i, p) in rows.iter().enumerate().take(to).skip(from) {
                let Some(mine) = p.bbox else { continue };
                for k in around(&self.rows, t, SAME_PICTURE_MS) {
                    let Some(theirs) = self.rows[k].bbox else { continue };
                    let shared = iou(mine, theirs);
                    if shared >= SAME_BODY && !taken[k] {
                        pairs.push((shared, (self.rows[k].t_ms - t).abs(), i, k));
                    }
                }
            }
            pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            for (_, _, i, k) in pairs {
                if out[i].is_none() && !taken[k] {
                    out[i] = Some(k);
                    taken[k] = true;
                }
            }
            from = to;
        }
        out
    }

    fn take(&mut self, version: usize, x: &External, removed: &Removed, skeleton_fits: bool) -> Matched {
        let mut listed: BTreeMap<u32, PersonRow> = x.people.iter().map(|p| (p.id, p.clone())).collect();
        for id in x.players.iter().filter_map(|p| p.id).chain(x.actions.iter().filter_map(|a| a.player)) {
            listed.entry(id).or_insert(PersonRow { id, name: None, team: None, confidence: None, source: None });
        }
        let first = self.who.is_empty() && self.rows.is_empty();
        let pairs = self.same_bodies(&x.players);

        // For each of its people: how many rows, and whose bodies they share.
        let mut seen: HashMap<u32, (usize, BTreeMap<u32, usize>)> = HashMap::new();
        for (p, k) in x.players.iter().zip(&pairs) {
            let Some(id) = p.id else { continue };
            let entry = seen.entry(id).or_default();
            entry.0 += usize::from(p.bbox.is_some());
            if let Some(there) = k.and_then(|k| self.rows[k].id) {
                *entry.1.entry(there).or_default() += 1;
            }
        }
        let not_playing: BTreeSet<u32> = x
            .players
            .iter()
            .filter(|p| {
                removed.not_playing.iter().any(|&(t, b)| {
                    (p.t_ms - t).abs() <= SAME_PICTURE_MS && p.bbox.is_some_and(|mine| iou(mine, b) > 0.5)
                })
            })
            .filter_map(|p| p.id)
            .collect();

        let mut ids = HashMap::new();
        let mut new = self.who.keys().next_back().map_or(1, |&id| id + 1);
        for (&id, person) in &listed {
            if first {
                ids.insert(id, id);
                continue;
            }
            let by_name = named(&person.name).and_then(|name| {
                self.who
                    .values()
                    .find(|w| named(&w.row.name).is_some_and(|n| n.eq_ignore_ascii_case(name)))
                    .map(|w| w.row.id)
            });
            // Most of the bodies they share are one person's, and not by chance.
            let by_box = seen.get(&id).and_then(|(rows, shared)| {
                let all: usize = shared.values().sum();
                let (&there, &most) = shared.iter().max_by_key(|&(_, n)| n)?;
                (most * 2 > all && most * 5 >= *rows).then_some(there)
            });
            if let Some(there) = by_name.or(by_box) {
                ids.insert(id, there);
            } else if seen.get(&id).is_some_and(|s| s.0 > 0) && !not_playing.contains(&id) {
                // Someone the others didn't have. Without a box or a name there
                // is no telling who an id means, so those are left out.
                ids.insert(id, new);
                new += 1;
            }
        }

        // Which way round it numbers the teams, from the people in common.
        let (mut same, mut other) = (0, 0);
        for (id, person) in &listed {
            let ours = ids.get(id).and_then(|m| self.who.get(m)).and_then(|w| w.row.team);
            if let (Some(a), Some(b)) = (ours, person.team) {
                if a == b {
                    same += 1;
                } else {
                    other += 1;
                }
            }
        }
        let swapped = other > same;

        for (id, person) in &listed {
            let Some(&there) = ids.get(id) else { continue };
            let claim = rank(person.confidence, person.source, version);
            let held = self.who.entry(there).or_insert_with(|| Who {
                row: PersonRow { id: there, name: None, team: None, confidence: person.confidence, source: person.source },
                name: None,
                team: None,
            });
            if let Some(name) = named(&person.name)
                && held.name.is_none_or(|had| over(&claim, &had).is_gt())
            {
                held.row.name = Some(name.to_string());
                held.row.confidence = person.confidence;
                held.row.source = person.source;
                held.name = Some(claim);
            }
            if let Some(team) = person.team
                && held.team.is_none_or(|had| over(&claim, &had).is_gt())
            {
                held.row.team = Some(if swapped { 3 - team } else { team });
                held.team = Some(claim);
            }
        }

        // Who is in each picture already: one person can't be in two places.
        let present = |rows: &[PlayerRow], t: i64, id: u32| {
            rows[around(rows, t, SAME_PICTURE_MS)].iter().any(|p| p.id == Some(id))
        };
        let mut matched = vec![None; x.players.len()];
        let mut added: Vec<PlayerRow> = Vec::new();
        let mut just_added: BTreeSet<(i64, u32)> = BTreeSet::new();
        for (i, (p, k)) in x.players.iter().zip(&pairs).enumerate() {
            let there = p.id.and_then(|id| ids.get(&id).copied());
            let pose = if skeleton_fits { (p.keypoints.clone(), p.keypoints_m.clone()) } else { (None, None) };
            if let Some(k) = *k {
                if self.rows[k].id.is_none()
                    && let Some(there) = there
                    && !present(&self.rows, self.rows[k].t_ms, there)
                {
                    self.rows[k].id = Some(there);
                }
                let held = &mut self.rows[k];
                held.at_m = held.at_m.or(p.at_m);
                held.keypoints = held.keypoints.take().or(pose.0);
                held.keypoints_m = held.keypoints_m.take().or(pose.1);
                matched[i] = held.id;
                continue;
            }
            if p.id.is_some_and(|id| not_playing.contains(&id)) && there.is_none() {
                continue;
            }
            // The first version is taken as it is.
            if !first
                && let Some(there) = there
                && (present(&self.rows, p.t_ms, there) || !just_added.insert((p.t_ms, there)))
            {
                continue;
            }
            matched[i] = there;
            added.push(PlayerRow { id: there, keypoints: pose.0, keypoints_m: pose.1, ..p.clone() });
        }
        self.rows.extend(added);
        self.rows.sort_by_key(|p| p.t_ms);
        Matched { ids, rows: matched, swapped }
    }
}

impl People {
    /// Takes out the people who are no more than scraps of tracking. Their boxes
    /// stay, as nobody's.
    fn drop_scraps(&mut self, first: &BTreeSet<u32>, actions: &[ActionRow]) {
        let mut seconds: HashMap<u32, BTreeSet<i64>> = HashMap::new();
        for p in &self.rows {
            if let Some(id) = p.id {
                seconds.entry(id).or_default().insert(p.t_ms / 1000);
            }
        }
        let credited: BTreeSet<u32> = actions.iter().filter_map(|a| a.player).collect();
        self.who.retain(|id, w| {
            first.contains(id)
                || credited.contains(id)
                || named(&w.row.name).is_some()
                || seconds.get(id).is_some_and(|s| s.len() >= SEEN_S)
        });
        for p in &mut self.rows {
            p.id = p.id.filter(|id| self.who.contains_key(id));
        }
    }
}

/// Who a version means by the player of one of its actions.
fn player_of(x: &External, m: &Matched, a: &ActionRow) -> Option<u32> {
    let id = a.player?;
    let by_id = m.ids.get(&id).copied();
    if x.people.iter().any(|p| p.id == id && named(&p.name).is_some()) {
        return by_id;
    }
    // Unnamed: whoever's body it is at that moment, which holds up even where a
    // version has mixed two people up under one number.
    let near = around(&x.players, a.t_ms, NEAR_MS);
    x.players[near.clone()]
        .iter()
        .zip(&m.rows[near])
        .filter(|(p, _)| p.id == Some(id))
        .min_by_key(|(p, _)| (p.t_ms - a.t_ms).abs())
        .and_then(|(_, &there)| there)
        .or(by_id)
}

fn shared_ms(a: (i64, i64), b: (i64, i64)) -> i64 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0)
}

fn manual(source: Option<Source>) -> bool {
    source == Some(Source::Manual)
}

/// The rallies of all versions. Those that are about the same stretch of play are
/// settled together, and one version's account of that stretch is taken whole, so
/// that a rally one version splits in two is never counted as three.
fn rallies(all: Vec<(usize, RallyRow)>) -> Vec<RallyRow> {
    let span = |r: &RallyRow| (r.from_ms, r.to_ms);
    let mut group: Vec<usize> = (0..all.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|&i| all[i].1.from_ms);
    for (n, &i) in order.iter().enumerate() {
        for &j in order[n + 1..].iter().take_while(|&&j| all[j].1.from_ms < all[i].1.to_ms) {
            let (a, b) = (&all[i], &all[j]);
            let shorter = (a.1.to_ms - a.1.from_ms).min(b.1.to_ms - b.1.from_ms).max(1);
            if a.0 != b.0 && shared_ms(span(&a.1), span(&b.1)) * 10 > shorter * 3 {
                let (x, y) = (root(&mut group, i), root(&mut group, j));
                group[x] = y;
            }
        }
    }
    let mut stretches: BTreeMap<usize, BTreeMap<usize, Vec<RallyRow>>> = BTreeMap::new();
    for (i, (version, r)) in all.iter().enumerate() {
        stretches.entry(root(&mut group, i)).or_default().entry(*version).or_default().push(r.clone());
    }

    let length = |rows: &[RallyRow]| rows.iter().map(|r| (r.to_ms - r.from_ms).max(1)).sum::<i64>();
    // How sure a version is of its account: the average, longer rallies counting for more.
    let sure = |version: usize, rows: &[RallyRow]| -> Rank {
        let weighted: f64 =
            rows.iter().map(|r| f64::from(r.confidence.unwrap_or(0.0)) * (r.to_ms - r.from_ms).max(1) as f64).sum();
        let tier = if rows.iter().any(|r| manual(r.source)) {
            2
        } else {
            u8::from(rows.iter().any(|r| r.confidence.is_some()))
        };
        (tier, (weighted / length(rows) as f64) as f32, Reverse(version))
    };
    let mut out: Vec<RallyRow> = Vec::new();
    for mut versions in stretches.into_values() {
        let most = versions.values().map(|r| length(r)).max().unwrap_or(0);
        // A version that only covers a small part of the stretch can't speak for
        // all of it, however sure it is of that part.
        let Some(best) = versions
            .iter()
            .filter(|(_, rows)| length(rows) * 2 >= most || rows.iter().any(|r| manual(r.source)))
            .map(|(&v, rows)| (sure(v, rows), v))
            .max_by(|a, b| over(&a.0, &b.0))
            .map(|(_, v)| v)
        else {
            continue;
        };
        let mut chosen = versions.remove(&best).unwrap_or_default();
        // What the chosen one doesn't say, the next surest may.
        if let [rally] = chosen.as_mut_slice() {
            let mut rest: Vec<(Rank, &RallyRow)> = versions
                .iter()
                .filter_map(|(&v, rows)| match rows.as_slice() {
                    [other] => Some((sure(v, rows), other)),
                    _ => None,
                })
                .collect();
            rest.sort_by(|a, b| over(&b.0, &a.0));
            let team = |t: Option<u8>| t.filter(|t| (1..=2).contains(t));
            for (_, other) in rest {
                rally.served = team(rally.served).or(team(other.served));
                rally.won = team(rally.won).or(team(other.won));
            }
        }
        out.extend(chosen);
    }

    // Rallies that are different ones but still run into each other are parted,
    // moving whichever was not set by hand.
    out.sort_by_key(|r| (r.from_ms, r.to_ms));
    let mut apart: Vec<RallyRow> = Vec::new();
    for mut r in out {
        if let Some(last) = apart.last_mut()
            && r.from_ms < last.to_ms
        {
            let at = match (manual(last.source), manual(r.source)) {
                (true, false) => last.to_ms,
                (false, true) => r.from_ms,
                _ => (r.from_ms + last.to_ms.min(r.to_ms)) / 2,
            };
            last.to_ms = last.to_ms.min(at);
            r.from_ms = r.from_ms.max(at);
            if r.to_ms <= r.from_ms {
                continue;
            }
        }
        apart.push(r);
    }
    apart
}

/// One touch, as each version that has it tells it.
struct Seen {
    versions: Vec<(Rank, usize, ActionRow)>,
}

impl Seen {
    fn best(&self) -> &(Rank, usize, ActionRow) {
        let mut best = &self.versions[0];
        for v in &self.versions[1..] {
            if over(&v.0, &best.0).is_gt() {
                best = v;
            }
        }
        best
    }
}

/// Whether two versions' actions can be the same touch.
fn same_touch(a: &ActionRow, b: &ActionRow) -> bool {
    let apart = (a.t_ms - b.t_ms).abs();
    let by_hand = manual(a.source) || manual(b.source);
    // Named as the same or not, in the same picture it is the same touch once
    // someone has corrected one of them.
    if by_hand && apart <= SAME_PICTURE_MS {
        return true;
    }
    if a.action == b.action {
        // Two players can block at once, so two blocks need to be closer.
        let two = a.action == Move::Block && a.player.zip(b.player).is_some_and(|(p, q)| p != q);
        return apart <= if two { SAME_MOMENT_MS } else { SAME_ACTION_MS };
    }
    // An attack and the block of it are two touches, however close.
    let at_net = matches!((a.action, b.action), (Move::Attack, Move::Block) | (Move::Block, Move::Attack));
    !at_net && apart <= SAME_MOMENT_MS
}

fn touches(versions: Vec<Vec<ActionRow>>) -> Vec<Seen> {
    let mut held: Vec<Seen> = Vec::new();
    for (v, actions) in versions.into_iter().enumerate() {
        let times: Vec<i64> = held.iter().map(|s| s.best().2.t_ms).collect();
        let mut pairs: Vec<((bool, bool, i64), usize, usize)> = Vec::new();
        for (i, a) in actions.iter().enumerate() {
            let from = times.partition_point(|&t| t < a.t_ms - SAME_ACTION_MS);
            for (k, &t) in times.iter().enumerate().skip(from) {
                if t > a.t_ms + SAME_ACTION_MS {
                    break;
                }
                let b = &held[k].best().2;
                if same_touch(a, b) {
                    let others = a.player.zip(b.player).is_some_and(|(p, q)| p != q);
                    pairs.push(((a.action != b.action, others, (a.t_ms - t).abs()), i, k));
                }
            }
        }
        pairs.sort();
        let mut taken = vec![false; held.len()];
        let mut with = vec![None; actions.len()];
        for (_, i, k) in pairs {
            if with[i].is_none() && !taken[k] {
                with[i] = Some(k);
                taken[k] = true;
            }
        }
        for (a, k) in actions.into_iter().zip(with) {
            let told = (rank(a.confidence, a.source, v), v, a);
            match k {
                Some(k) => held[k].versions.push(told),
                None => held.push(Seen { versions: vec![told] }),
            }
        }
        held.sort_by_key(|s| s.best().2.t_ms);
    }
    held
}

/// A rally has one serve and begins with it: the surest is kept.
fn one_serve_each(touches: &[Seen], rallies: &[RallyRow]) -> Vec<bool> {
    let mut keep = vec![true; touches.len()];
    for r in rallies {
        let from = touches.partition_point(|s| s.best().2.t_ms < r.from_ms);
        let to = touches.partition_point(|s| s.best().2.t_ms < r.to_ms);
        let serves: Vec<usize> = (from..to).filter(|&i| touches[i].best().2.action == Move::Serve).collect();
        let Some(&serve) = serves.iter().max_by(|&&a, &&b| over(&touches[a].best().0, &touches[b].best().0)) else {
            continue;
        };
        for &i in serves.iter().filter(|&&i| i != serve) {
            keep[i] = false;
        }
        let of = touches[serve].best().1;
        for i in from..serve {
            // Before the serve only what was set by hand, or what the version
            // that found the serve saw too, can stand.
            let s = &touches[i];
            if !manual(s.best().2.source) && !s.versions.iter().any(|v| v.1 == of) {
                keep[i] = false;
            }
        }
    }
    keep
}

/// Puts the versions together. They are given in the order that settles ties: the
/// analysis done here first, if there is one.
pub fn combine(versions: &[&External], removed: &Removed) -> External {
    let names = |x: &External| -> Vec<String> {
        if x.skeleton.is_empty() { COCO17.iter().map(|s| s.to_string()).collect() } else { x.skeleton.clone() }
    };
    // Poses can only be held together if their joints are the same ones.
    let posed = versions.iter().find(|x| x.players.iter().any(|p| p.keypoints.is_some() || p.keypoints_m.is_some()));
    let skeleton = posed.map(|x| names(x));

    let mut people = People::default();
    let mut all_rallies = Vec::new();
    let mut all_actions = Vec::new();
    let mut ball = Vec::new();
    let mut first: BTreeSet<u32> = BTreeSet::new();
    for (v, x) in versions.iter().enumerate() {
        let fits = skeleton.as_ref().is_none_or(|s| *s == names(x));
        let matched = people.take(v, x, removed, fits);
        if v == 0 {
            first = people.who.keys().copied().collect();
        }
        let team = |t: Option<u8>| if matched.swapped { t.map(|t| if (1..=2).contains(&t) { 3 - t } else { t }) } else { t };
        for r in &x.rallies {
            let gone = removed.rallies.iter().any(|&(from, to)| {
                shared_ms((from, to), (r.from_ms, r.to_ms)) * 2 > (to - from).min(r.to_ms - r.from_ms)
            });
            if !gone {
                all_rallies.push((v, RallyRow { served: team(r.served), won: team(r.won), ..r.clone() }));
            }
        }
        all_actions.push(
            x.actions.iter().map(|a| ActionRow { player: player_of(x, &matched, a), ..a.clone() }).collect::<Vec<_>>(),
        );

        // The ball: the earlier version's where it saw it, others fill the gaps.
        let times: Vec<i64> = ball.iter().map(|b: &crate::external::BallSeen| b.t_ms).collect();
        let mut added = Vec::new();
        for b in &x.ball {
            let k = times.partition_point(|&t| t < b.t_ms - SAME_PICTURE_MS);
            match times.get(k).filter(|&&t| t <= b.t_ms + SAME_PICTURE_MS) {
                None => added.push(b.clone()),
                Some(_) => {
                    let held = &mut ball[k];
                    if (held.x - b.x).hypot(held.y - b.y) <= 0.02 {
                        held.pos_m = held.pos_m.or(b.pos_m);
                    }
                }
            }
        }
        ball.extend(added);
        ball.sort_by_key(|b| b.t_ms);
    }

    let rallies = rallies(all_rallies);
    let seen = touches(all_actions);
    let keep = one_serve_each(&seen, &rallies);
    let actions = seen
        .iter()
        .zip(keep)
        .filter(|(_, keep)| *keep)
        .filter_map(|(s, _)| {
            let t_ms = s.best().2.t_ms;
            // A touch deleted here isn't brought back by another version.
            if !s.versions.iter().any(|v| v.1 == 0) && removed.touches.iter().any(|&t| (t - t_ms).abs() <= NEAR_MS) {
                return None;
            }
            let mut ranked: Vec<_> = s.versions.iter().collect();
            ranked.sort_by(|a, b| over(&b.0, &a.0));
            let player = ranked.iter().find_map(|v| v.2.player);
            Some(ActionRow { player, ..s.best().2.clone() })
        })
        .collect::<Vec<ActionRow>>();
    people.drop_scraps(&first, &actions);

    let has_camera = |x: &&&External| x.court.as_ref().is_some_and(|c| c.camera.is_some());
    External {
        voided: Vec::new(),
        format: FORMAT.into(),
        video: versions.iter().find_map(|x| x.video.clone()),
        tool: Some("vball: all versions combined".into()),
        picture: versions.iter().find_map(|x| x.picture.clone()),
        court: versions
            .iter()
            .find(has_camera)
            .and_then(|x| x.court.clone())
            .or_else(|| versions.iter().find_map(|x| x.court.clone())),
        skeleton: posed.map(|x| x.skeleton.clone()).unwrap_or_default(),
        people: people.who.into_values().map(|w| w.row).collect(),
        players: people.rows,
        ball,
        rallies,
        actions,
    }
}

/// `x` with its people known as `base` knows them. Whoever is the same body in
/// the same pictures takes that person's number and name, and the teams are
/// counted the same way round. Someone `base` hasn't got keeps a number that
/// none of its people have.
pub fn align(base: &External, x: &External) -> External {
    let mut held = People::default();
    held.take(0, base, &Removed::default(), true);
    let pairs = held.same_bodies(&x.players);

    let mut listed: BTreeMap<u32, PersonRow> = x.people.iter().map(|p| (p.id, p.clone())).collect();
    for id in x.players.iter().filter_map(|p| p.id).chain(x.actions.iter().filter_map(|a| a.player)) {
        listed.entry(id).or_insert(PersonRow { id, name: None, team: None, confidence: None, source: None });
    }
    // The pictures each of its people is in, and whose bodies they share there.
    let mut pictures: HashMap<u32, BTreeSet<i64>> = HashMap::new();
    let mut shared: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (p, k) in x.players.iter().zip(&pairs) {
        let Some(id) = p.id else { continue };
        pictures.entry(id).or_default().insert(p.t_ms);
        if let Some(there) = k.and_then(|k| held.rows[k].id) {
            *shared.entry((id, there)).or_default() += 1;
        }
    }

    let mut ids: HashMap<u32, u32> = HashMap::new();
    for (&id, person) in &listed {
        let same = named(&person.name).and_then(|name| {
            base.people.iter().find(|p| named(&p.name).is_some_and(|n| n.eq_ignore_ascii_case(name)))
        });
        if let Some(there) = same {
            ids.insert(id, there.id);
        }
    }
    // The surest matches first. A person the file split in two can both be one
    // of ours, but only if the two are never in the same picture.
    let mut most: Vec<(usize, u32, u32)> = shared.iter().map(|(&(id, there), &n)| (n, id, there)).collect();
    most.sort_by_key(|&(n, id, there)| (Reverse(n), id, there));
    for (n, id, there) in most {
        let all: usize = shared.range((id, 0)..=(id, u32::MAX)).map(|(_, n)| n).sum();
        let mine = &pictures[&id];
        let clash = ids.iter().any(|(other, &has)| {
            has == there
                && pictures.get(other).is_some_and(|theirs| theirs.intersection(mine).count() * 20 > mine.len())
        });
        if !ids.contains_key(&id) && n * 2 > all && n * 5 >= mine.len() && !clash {
            ids.insert(id, there);
        }
    }
    let mut used: BTreeSet<u32> = base.people.iter().map(|p| p.id).chain(ids.values().copied()).collect();
    for &id in listed.keys() {
        if ids.contains_key(&id) {
            continue;
        }
        let new = if used.contains(&id) { used.last().map_or(1, |&l| l + 1) } else { id };
        used.insert(new);
        ids.insert(id, new);
    }

    let theirs: HashMap<u32, &PersonRow> = base.people.iter().map(|p| (p.id, p)).collect();
    let (mut same, mut other) = (0, 0);
    for (id, person) in &listed {
        if let (Some(a), Some(b)) = (theirs.get(&ids[id]).and_then(|p| p.team), person.team) {
            if a == b {
                same += 1;
            } else {
                other += 1;
            }
        }
    }
    let team = |t: Option<u8>| {
        if other > same { t.map(|t| if (1..=2).contains(&t) { 3 - t } else { t }) } else { t }
    };

    let mut people: BTreeMap<u32, PersonRow> = BTreeMap::new();
    for (id, person) in &listed {
        let new = ids[id];
        let row = people.entry(new).or_insert_with(|| PersonRow { id: new, team: team(person.team), ..person.clone() });
        row.name = row.name.take().or_else(|| person.name.clone());
        // A name given here wins over the file's.
        if let Some(ours) = theirs.get(&new)
            && named(&ours.name).is_some()
        {
            row.name = ours.name.clone();
            row.source = Some(Source::Manual);
        }
    }
    let mut out = x.clone();
    out.people = people.into_values().collect();
    for p in &mut out.players {
        p.id = p.id.map(|id| ids[&id]);
    }
    for a in &mut out.actions {
        a.player = a.player.map(|id| ids[&id]);
    }
    for r in &mut out.rallies {
        (r.served, r.won) = (team(r.served), team(r.won));
    }
    out
}

/// The version each step of a match is taken from. The same one may be given
/// for several.
pub struct Parts<'a> {
    pub court: &'a External,
    /// Who is who, and where each of them was.
    pub people: &'a External,
    pub ball: &'a External,
    pub rallies: &'a External,
    pub actions: &'a External,
}

/// One match made of each version's part. Rallies and actions from another
/// version than the people are put into the people's numbering, as versions
/// put together are. An action keeps its time and label but loses its player
/// if that person can't be told among them.
pub fn compose(parts: &Parts) -> External {
    let people = parts.people;
    let known: BTreeSet<u32> = people.people.iter().map(|p| p.id).collect();
    // How another version's people and teams are numbered here.
    let numbering = |x: &External| {
        (!std::ptr::eq(x, people)).then(|| {
            let mut held = People::default();
            held.take(0, people, &Removed::default(), true);
            held.take(1, x, &Removed::default(), true)
        })
    };

    let theirs = numbering(parts.rallies);
    let swapped = theirs.is_some_and(|m| m.swapped);
    let team = |t: Option<u8>| if swapped { t.map(|t| if (1..=2).contains(&t) { 3 - t } else { t }) } else { t };
    let rallies = parts.rallies.rallies.iter().map(|r| RallyRow { served: team(r.served), won: team(r.won), ..r.clone() }).collect();

    let theirs = numbering(parts.actions);
    let actions = parts
        .actions
        .actions
        .iter()
        .map(|a| match &theirs {
            Some(m) => ActionRow { player: player_of(parts.actions, m, a).filter(|id| known.contains(id)), ..a.clone() },
            None => a.clone(),
        })
        .collect();

    External {
        voided: Vec::new(),
        format: FORMAT.into(),
        video: people.video.clone().or_else(|| parts.court.video.clone()),
        tool: Some("vball: chosen step by step".into()),
        // The court's camera is read against this picture.
        picture: parts.court.picture.clone(),
        court: parts.court.court.clone(),
        skeleton: people.skeleton.clone(),
        people: people.people.clone(),
        players: people.players.clone(),
        ball: parts.ball.ball.clone(),
        rallies,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: [f32; 4] = [0.1, 0.4, 0.2, 0.8];
    const RIGHT: [f32; 4] = [0.7, 0.4, 0.8, 0.8];

    fn act(t_ms: i64, action: Move, player: Option<u32>, confidence: f32) -> ActionRow {
        ActionRow { t_ms, action, player, confidence: Some(confidence), source: None, free: false }
    }

    fn by_hand(a: ActionRow) -> ActionRow {
        ActionRow { source: Some(Source::Manual), ..a }
    }

    fn rally(from_ms: i64, to_ms: i64, won: u8, confidence: f32) -> RallyRow {
        RallyRow { from_ms, to_ms, served: Some(1), won: Some(won), confidence: Some(confidence), source: None, why: None, sure: None }
    }

    fn person(id: u32, name: Option<&str>, team: u8) -> PersonRow {
        PersonRow { id, name: name.map(Into::into), team: Some(team), confidence: None, source: None }
    }

    /// Two people standing still for ten seconds, seen ten times a second.
    fn with_people(a: u32, b: u32, teams: [u8; 2], offset: i64) -> External {
        let mut x = External { people: vec![person(a, None, teams[0]), person(b, None, teams[1])], ..Default::default() };
        for t in (0..10_000).step_by(100) {
            for (id, bbox) in [(a, LEFT), (b, RIGHT)] {
                x.players.push(PlayerRow {
                    t_ms: t + offset,
                    id: Some(id),
                    bbox: Some(bbox),
                    at_m: Some([4.5, 3.0]),
                    keypoints: None,
                    keypoints_m: None,
                });
            }
        }
        x
    }

    #[test]
    fn a_file_takes_our_numbers_names_and_team_order() {
        let mut ours = with_people(4, 10, [1, 2], 0);
        ours.people[0].name = Some("Robin".into());
        ours.people[1].name = Some("Kai".into());
        // The same two, numbered 1 and 2 and with the teams the other way
        // round, and one more that we haven't got.
        let mut theirs = with_people(1, 2, [2, 1], 10);
        theirs.people.push(person(4, None, 1));
        theirs.rallies = vec![rally(0, 5000, 2, 0.9)];
        theirs.actions = vec![act(100, Move::Serve, Some(1), 0.9), act(200, Move::Set, Some(4), 0.9)];

        let out = align(&ours, &theirs);
        let of = |id: u32| out.people.iter().find(|p| p.id == id).map(|p| (p.name.as_deref(), p.team));
        assert_eq!(of(4), Some((Some("Robin"), Some(1))));
        assert_eq!(of(10), Some((Some("Kai"), Some(2))));
        // Their number 4 was someone else, so it moves out of the way.
        assert_eq!(out.actions.iter().map(|a| a.player).collect::<Vec<_>>(), [Some(4), Some(11)]);
        assert_eq!(of(11), Some((None, Some(2))));
        assert_eq!((out.rallies[0].served, out.rallies[0].won), (Some(2), Some(1)));
    }

    fn actions(rows: Vec<ActionRow>) -> External {
        External { actions: rows, rallies: vec![rally(0, 20_000, 1, 0.9)], ..Default::default() }
    }

    fn both(a: &External, b: &External) -> External {
        combine(&[a, b], &Removed::default())
    }

    fn told(x: &External) -> Vec<(i64, Move)> {
        x.actions.iter().map(|a| (a.t_ms, a.action)).collect()
    }

    #[test]
    fn a_version_combined_with_itself_is_unchanged() {
        let mut x = with_people(1, 2, [1, 2], 0);
        x.rallies = vec![rally(0, 4000, 1, 0.7), rally(5000, 9000, 2, 0.6)];
        x.actions = vec![act(100, Move::Serve, Some(1), 0.9), act(1000, Move::Attack, Some(2), 0.5), act(1080, Move::Block, Some(1), 0.5)];
        let c = both(&x, &x.clone());
        assert_eq!((c.rallies, c.actions, c.people, c.players), (x.rallies, x.actions, x.people, x.players));
    }

    #[test]
    fn the_surer_label_wins_and_a_hand_made_one_beats_any_score() {
        let a = actions(vec![act(1000, Move::Dig, None, 0.4), by_hand(act(3000, Move::Set, None, 0.2))]);
        let b = actions(vec![act(1050, Move::Receive, None, 0.8), act(3050, Move::Attack, None, 0.99)]);
        assert_eq!(told(&both(&a, &b)), [(1050, Move::Receive), (3000, Move::Set)]);
    }

    #[test]
    fn no_confidence_counts_below_any_confidence() {
        let a = actions(vec![act(1000, Move::Dig, None, 0.1)]);
        let b = actions(vec![ActionRow { confidence: None, ..act(1000, Move::Set, None, 0.0) }]);
        assert_eq!(told(&both(&a, &b)), [(1000, Move::Dig)]);
    }

    #[test]
    fn an_attack_and_its_block_stay_two_touches() {
        let a = actions(vec![act(1000, Move::Attack, None, 0.9)]);
        let b = actions(vec![act(1100, Move::Block, None, 0.6)]);
        assert_eq!(told(&both(&a, &b)), [(1000, Move::Attack), (1100, Move::Block)]);
        // And each pairs with its own when both versions have both.
        let both_of = actions(vec![act(1000, Move::Attack, None, 0.9), act(1100, Move::Block, None, 0.9)]);
        let late = actions(vec![act(1060, Move::Attack, None, 0.5), act(1150, Move::Block, None, 0.5)]);
        assert_eq!(both(&both_of, &late).actions.len(), 2);
    }

    #[test]
    fn a_rally_has_one_serve() {
        let a = actions(vec![act(1000, Move::Serve, None, 0.5)]);
        let b = actions(vec![act(400, Move::Dig, None, 0.9), act(2500, Move::Serve, None, 0.8)]);
        // The surer serve stands, and what only the other version has before it
        // goes unless the surer one saw it too.
        assert_eq!(told(&both(&a, &b)), [(400, Move::Dig), (2500, Move::Serve)]);
        let b = actions(vec![act(2500, Move::Serve, None, 0.3)]);
        assert_eq!(told(&both(&a, &b)), [(1000, Move::Serve)]);
    }

    #[test]
    fn a_split_rally_is_taken_one_way_or_the_other_never_both() {
        let one = External { rallies: vec![rally(0, 20_000, 1, 0.9)], ..Default::default() };
        let two = External { rallies: vec![rally(0, 8000, 1, 0.6), rally(10_000, 20_000, 2, 0.6)], ..Default::default() };
        assert_eq!(both(&one, &two).rallies, one.rallies);
        assert_eq!(both(&two, &External { rallies: vec![rally(0, 20_000, 1, 0.3)], ..Default::default() }).rallies, two.rallies);
        // A short piece, however sure, doesn't wipe out the two around it.
        let piece = External { rallies: vec![rally(6000, 12_000, 1, 1.0)], ..Default::default() };
        assert_eq!(both(&two, &piece).rallies, two.rallies);
    }

    #[test]
    fn rallies_that_only_touch_are_parted_and_missing_results_are_filled() {
        let a = External { rallies: vec![rally(0, 10_000, 1, 0.9)], ..Default::default() };
        let b = External { rallies: vec![rally(9000, 19_000, 2, 0.8)], ..Default::default() };
        let c = both(&a, &b);
        assert_eq!(c.rallies.iter().map(|r| (r.from_ms, r.to_ms)).collect::<Vec<_>>(), [(0, 9500), (9500, 19_000)]);
        let silent = External { rallies: vec![RallyRow { won: None, ..rally(0, 10_000, 0, 0.99) }], ..Default::default() };
        assert_eq!(both(&a, &silent).rallies, [RallyRow { won: Some(1), ..rally(0, 10_000, 1, 0.99) }]);
    }

    #[test]
    fn people_are_matched_by_their_boxes_and_teams_turned_to_match() {
        let mut a = with_people(1, 2, [1, 2], 0);
        a.people[0].name = Some("Ana".into());
        // The other tool numbers people and teams its own way, and samples between ours.
        let mut b = with_people(7, 9, [2, 1], 30);
        b.rallies = vec![rally(0, 9000, 2, 0.9)];
        b.actions = vec![act(500, Move::Serve, Some(7), 0.9), act(2000, Move::Receive, Some(9), 0.9)];
        let c = both(&a, &b);
        assert_eq!(c.people.len(), 2);
        assert_eq!(c.players.len(), a.players.len());
        assert_eq!(c.actions.iter().map(|a| a.player).collect::<Vec<_>>(), [Some(1), Some(2)]);
        // Its team 2 is our team 1.
        assert_eq!((c.rallies[0].served, c.rallies[0].won), (Some(2), Some(1)));
        assert_eq!(c.people.iter().map(|p| p.team).collect::<Vec<_>>(), [Some(1), Some(2)]);
    }

    #[test]
    fn someone_only_one_version_saw_is_added_under_a_free_number() {
        let a = with_people(1, 2, [1, 2], 0);
        let mut b = with_people(1, 2, [1, 2], 0);
        for p in b.players.iter_mut().filter(|p| p.id == Some(2)) {
            p.bbox = Some([0.4, 0.1, 0.5, 0.3]);
        }
        let c = both(&a, &b);
        assert_eq!(c.people.iter().map(|p| p.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(c.players.len(), a.players.len() + 100);
        // Unless they were said here not to be playing.
        let removed = Removed { not_playing: vec![(0, [0.4, 0.1, 0.5, 0.3])], ..Default::default() };
        assert_eq!(combine(&[&a, &b], &removed).players.len(), a.players.len());
    }

    #[test]
    fn a_scrap_of_tracking_is_not_listed_as_a_person() {
        let a = with_people(1, 2, [1, 2], 0);
        let mut b = with_people(1, 2, [1, 2], 0);
        b.players.retain(|p| p.id == Some(2) && p.t_ms < 3000);
        for p in &mut b.players {
            p.bbox = Some([0.4, 0.1, 0.5, 0.3]);
        }
        let c = both(&a, &b);
        assert_eq!(c.people.len(), 2);
        // The boxes are still there, as nobody's.
        assert_eq!(c.players.iter().filter(|p| p.id.is_none()).count(), 30);
    }

    #[test]
    fn steps_from_different_versions_agree_on_who_is_who() {
        let ours = with_people(1, 2, [1, 2], 0);
        // The other numbers people and teams its own way.
        let mut theirs = with_people(7, 9, [2, 1], 30);
        theirs.rallies = vec![rally(0, 9000, 2, 0.9)];
        theirs.actions = vec![act(500, Move::Serve, Some(7), 0.9), act(2000, Move::Receive, Some(30), 0.9)];
        let c = compose(&Parts { court: &ours, people: &ours, ball: &ours, rallies: &theirs, actions: &theirs });
        assert_eq!((c.people.clone(), c.players.clone()), (ours.people.clone(), ours.players.clone()));
        // Their 7 is our 1; someone only they know is nobody here.
        assert_eq!(c.actions.iter().map(|a| a.player).collect::<Vec<_>>(), [Some(1), None]);
        assert_eq!((c.rallies[0].served, c.rallies[0].won), (Some(2), Some(1)));
    }

    #[test]
    fn a_player_with_no_box_or_name_is_not_guessed_from_their_number() {
        let a = with_people(1, 2, [1, 2], 0);
        let b = actions(vec![act(500, Move::Serve, Some(2), 0.9)]);
        assert_eq!(both(&a, &b).actions[0].player, None);
    }

    #[test]
    fn what_was_deleted_here_stays_deleted() {
        let ours = External { rallies: vec![rally(10_000, 15_000, 1, 0.9)], ..Default::default() };
        let theirs = External {
            rallies: vec![rally(0, 5000, 1, 1.0), rally(10_000, 15_000, 1, 0.5)],
            actions: vec![act(12_000, Move::Dig, None, 1.0)],
            ..Default::default()
        };
        let removed = Removed { rallies: vec![(0, 5000)], touches: vec![12_100], ..Default::default() };
        let c = combine(&[&ours, &theirs], &removed);
        assert_eq!((c.rallies.len(), c.rallies[0].from_ms, c.actions.len()), (1, 10_000, 0));
    }
}
