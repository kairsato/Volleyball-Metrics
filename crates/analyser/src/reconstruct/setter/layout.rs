//! How each team was laid out through a play, and through the match: which
//! known system their places are nearest, who was out of place for it, and
//! what to do about it. The serve receive, the attackers as the ball is set
//! and the cover round the hitter for the team with the ball; the block and
//! the floor behind it for the other.
//!
//! Coaches agree on the systems and what each is good for. They give few
//! distances: a perimeter's wings about 6.1 m (20 ft) off the net, the player
//! up about 3 m off it, deep wings 1.5 m in from the line. The other places
//! and every allowance here are this app's own. See DECISIONS.md, "Layouts".

use std::collections::BTreeMap;

use anyhow::Result;
use serde::Serialize;
use ts_rs::TS;
use vball_events::game::Rally;
use vball_events::touch::{Action, Side, Touch};
use vball_geometry::Camera;
use vball_store::Library;

use super::aim::Half;
use super::court::{self, Placed};
use super::{V3, across_net, attack_after, pass_before, struck_before};
use crate::group;
use crate::technique::Boxes;

/// This near their place for the system is in it, and this far is nowhere near.
const IN_PLACE_M: f64 = 1.0;
const OUT_OF_PLACE_M: f64 = 3.5;
/// Further than this from their place is worth saying.
const WORTH_SAYING_M: f64 = 1.75;
/// Nearer their places than this, on the whole, is playing the system.
const PLAYS_IT: f64 = 0.5;
/// Further off the net than this as the ball is served is there to pass it.
const PASSER_M: f64 = 3.5;
/// Within this of the hitter is covering close.
const CLOSE_M: f64 = 3.2;
/// Along the net from the ball, a player at the net is in the block.
const IN_BLOCK_M: f64 = 2.5;
/// Nearer the net than this as the ball is set can attack it at the net.
const READY_M: f64 = 5.0;
/// A jump puts someone further from the camera than they were, so those near
/// the net are placed this long before the hit, from the floor.
const BEFORE_JUMP_MS: i64 = 400;
const NEAR_NET_M: f64 = 2.5;
/// The most a jump makes a hitter look further off than they were.
const MOST_LIFTED_M: f64 = 3.0;
/// Someone known to be on the other team is only taken to be on this half when
/// they are at least this far into it.
const OTHERS_M: f64 = 2.5;
/// Hit from further off the net than this, there is nothing to block, and so
/// no ball to cover.
const AT_NET_M: f64 = 4.0;
/// A place read from the picture this much further off for a hundredth of its
/// height is only rough.
const ROUGH_M: f64 = 0.8;
/// Fewer than this of a kind says nothing about a team's habits.
const ENOUGH: usize = 4;

/// Someone in a layout: where they stood, and where the system has them.
#[derive(Serialize, TS, Clone, Debug, PartialEq)]
pub struct Stander {
    pub person: u16,
    pub name: String,
    pub at: [f32; 2],
    pub role: String,
    pub better: Option<[f32; 2]>,
    /// Far enough from their place to be worth putting right.
    pub out: bool,
}

/// One team's layout at one moment.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Layout {
    /// "receive", "attackers", "cover" or "defence".
    pub key: String,
    /// The team with the ball: their offence, not the other side's defence.
    pub offence: bool,
    pub team: u8,
    pub side: i8,
    #[ts(type = "number")]
    pub t_ms: i64,
    pub title: String,
    /// The system it is nearest; none when too few were seen.
    pub system: Option<String>,
    /// Whether they were near enough to it to call it theirs.
    pub plays_it: bool,
    /// How near their places they were, from 0 to 1.
    pub fit: Option<f32>,
    /// What the system is good for, and what it gives up.
    pub about: String,
    pub found: String,
    pub improve: Vec<String>,
    pub players: Vec<Stander>,
    /// Where the ball was, over the floor.
    pub ball: Option<[f32; 2]>,
    /// The places are only rough: filmed too flat, or from too far.
    pub rough: bool,
}

/// How often a team used a system.
#[derive(Serialize, TS, Clone, Debug, PartialEq)]
pub struct Tally {
    pub system: String,
    pub times: u32,
}

/// A team's habit through the match.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Habit {
    pub key: String,
    pub title: String,
    pub offence: bool,
    pub team: u8,
    pub tallies: Vec<Tally>,
    /// How many of them could be judged, and how many there were.
    pub judged: u32,
    pub of: u32,
    /// What they mostly do, and what to change.
    pub found: String,
    pub improve: Option<String>,
}

/// The layouts of one play, and both teams' habits through the match.
#[derive(Serialize, TS, Clone, Debug, Default)]
pub struct Layouts {
    pub teams: [String; 2],
    pub layouts: Vec<Layout>,
    pub habits: Vec<Habit>,
}

/// Everything needed to place people and say who they are.
struct Match<'a> {
    camera: &'a Camera,
    boxes: &'a Boxes,
    names: BTreeMap<u16, (String, u8)>,
}

fn metres(v: f64) -> String {
    format!("{v:.1} m")
}

fn side_of(half: Half) -> i8 {
    if half.side < 0.0 { -1 } else { 1 }
}

fn at(p: &Placed) -> V3 {
    [f64::from(p.at[0]), f64::from(p.at[1]), 0.0]
}

fn gap(a: V3, b: V3) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn floor(p: V3) -> [f32; 2] {
    [p[0] as f32, p[1] as f32]
}

/// How well a player `d` metres from their place is in it.
fn in_place(d: f64) -> f64 {
    (1.0 - (d - IN_PLACE_M) / (OUT_OF_PLACE_M - IN_PLACE_M)).clamp(0.0, 1.0)
}

/// Which of `people` takes each of `places`, nobody twice, so that together
/// they are nearest; and how near they are, from 0 to 1.
fn matched(people: &[V3], places: &[V3]) -> Option<(Vec<usize>, f64)> {
    fn go(people: &[V3], places: &[V3], taken: &mut Vec<usize>, so_far: f64, best: &mut Option<(Vec<usize>, f64)>) {
        if best.as_ref().is_some_and(|b| so_far >= b.1) {
            return;
        }
        let Some(place) = places.get(taken.len()) else {
            *best = Some((taken.clone(), so_far));
            return;
        };
        for i in 0..people.len() {
            if !taken.contains(&i) {
                taken.push(i);
                go(people, places, taken, so_far + gap(people[i], *place).powi(2), best);
                taken.pop();
            }
        }
    }
    if places.is_empty() || people.len() < places.len() {
        return None;
    }
    let mut best = None;
    go(people, places, &mut Vec::new(), 0.0, &mut best);
    best.map(|(who, _)| {
        let fit = who.iter().zip(places).map(|(&i, p)| in_place(gap(people[i], *p))).sum::<f64>() / places.len() as f64;
        (who, fit)
    })
}

/// The way from `from` to `to` for the team on `half`, in words.
fn way(half: Half, from: V3, to: V3) -> String {
    let (along, back) = (half.across(to) - half.across(from), half.off(to) - half.off(from));
    let mut parts = Vec::new();
    if back.abs() >= 0.7 {
        parts.push(format!("{} {}", metres(back.abs()), if back > 0.0 { "deeper" } else { "nearer the net" }));
    }
    if along.abs() >= 0.7 {
        parts.push(format!("{} to the {}", metres(along.abs()), if along > 0.0 { "right" } else { "left" }));
    }
    parts.join(" and ")
}

impl Match<'_> {
    fn name(&self, person: u16) -> String {
        match self.names.get(&person) {
            Some((n, _)) => n.clone(),
            None if person == 0 => "someone not named".into(),
            None => format!("Player {person}"),
        }
    }

    fn team(&self, person: u16) -> u8 {
        self.names.get(&person).map_or(0, |n| n.1)
    }

    /// Those of `team` on `half` at `t`, as their boxes have them. Depth read a
    /// little off puts people the wrong side of the net, so someone known to be
    /// on the other team there is left out, and one of theirs is kept.
    fn seen(&self, half: Half, team: u8, t: i64) -> Vec<Placed> {
        let kept: Vec<Placed> = court::placed(self.boxes, self.camera, t)
            .into_iter()
            .filter_map(|(person, p)| {
                let (x, off) = (half.across(p), half.off(p));
                let theirs = self.team(person);
                let ours = team != 0 && theirs == team;
                let other = team != 0 && theirs != 0 && theirs != team;
                let (least, wide) = if ours { (-1.5, 1.5) } else if other { (OTHERS_M, 1.0) } else { (-0.3, 1.0) };
                if off < least || off > 12.5 || !(-wide..=9.0 + wide).contains(&x) {
                    return None;
                }
                let p = half.place(x, off.max(0.3), 0.0);
                Some(Placed { person, at: floor(p), blocking: off <= court::BLOCKER_M })
            })
            .collect();
        let mut out: Vec<Placed> = Vec::new();
        for p in kept {
            if !out.iter().any(|q| gap(at(q), at(&p)) < 0.35) {
                out.push(p);
            }
        }
        out.sort_by(|a, b| {
            let from_middle = |p: &Placed| gap(at(p), half.place(4.5, 4.5, 0.0));
            from_middle(a).total_cmp(&from_middle(b))
        });
        out.truncate(6);
        out
    }

    /// Who was on `half` at `t`, up to six: those hidden just then taken from
    /// a moment either side, those near the net from before they jumped.
    fn stood(&self, half: Half, team: u8, t: i64, jumping: bool) -> Vec<Placed> {
        let mut out = self.seen(half, team, t);
        for by in [-200, 200, -400, 400] {
            if out.len() >= 6 {
                break;
            }
            for p in self.seen(half, team, t + by) {
                let known = |q: &Placed| (p.person != 0 && q.person == p.person) || gap(at(q), at(&p)) < 0.9;
                if out.len() < 6 && !out.iter().any(known) {
                    out.push(p);
                }
            }
        }
        if jumping {
            let before = self.seen(half, team, t - BEFORE_JUMP_MS);
            for p in out.iter_mut().filter(|p| p.person != 0) {
                if let Some(q) = before.iter().find(|q| q.person == p.person)
                    && half.off(at(q)).min(half.off(at(p))) < NEAR_NET_M
                {
                    *p = q.clone();
                }
            }
        }
        out
    }

    /// Where a hitter was over the floor as they hit. In the air they look
    /// further from the camera than they were: which way they were is right,
    /// so it is the point that way nearest where they last stood.
    fn hit_from(&self, a: &Touch) -> Option<V3> {
        let seen = touched_at(a)?;
        let when = |t: i64| court::placed(self.boxes, self.camera, t).into_iter().find(|p| p.0 == a.person && a.person != 0).map(|p| p.1);
        let stood = when(a.t_ms - BEFORE_JUMP_MS).unwrap_or(seen);
        let eye = self.camera.position();
        let (dx, dy) = (seen[0] - eye[0], seen[1] - eye[1]);
        let l = dx.hypot(dy).max(1e-6);
        let along = ((stood[0] - eye[0]) * dx + (stood[1] - eye[1]) * dy) / l;
        // Never further than it looked.
        let mut along = along.min(l);
        // Nor from outside the antennas, when nearer that way is between them:
        // the ball has to cross there.
        let x = |along: f64| eye[0] + dx / l * along;
        let edge = x(along).clamp(0.3, 8.7);
        if (x(along) - edge).abs() > 0.3 && dx.abs() > 0.2 * l {
            let to_edge = (edge - eye[0]) * l / dx;
            if to_edge > 0.0 && to_edge < along && along - to_edge < MOST_LIFTED_M {
                along = to_edge;
            }
        }
        Some([x(along), eye[1] + dy / l * along, 0.0])
    }

    /// Whether a box a hundredth of the picture off would move these a lot.
    fn rough(&self, players: &[Stander]) -> bool {
        let mut off: Vec<f64> = players
            .iter()
            .filter_map(|p| {
                let here = [f64::from(p.at[0]), f64::from(p.at[1]), 0.0];
                let q = self.camera.project(here)?;
                let r = self.camera.floor_point([q[0], q[1] + 0.01 * self.camera.height])?;
                Some((r[0] - here[0]).hypot(r[1] - here[1]))
            })
            .collect();
        off.sort_by(f64::total_cmp);
        off.get(off.len() / 2).is_some_and(|&m| m > ROUGH_M)
    }

    /// Those furthest from their places, told where to go, two at most.
    fn put_right(&self, half: Half, spots: &[Stander]) -> Vec<String> {
        if self.rough(spots) {
            return Vec::new();
        }
        let v = |p: [f32; 2]| [f64::from(p[0]), f64::from(p[1]), 0.0];
        let mut out: Vec<(f64, String)> = spots
            .iter()
            .filter(|s| s.out)
            .filter_map(|s| {
                let better = v(s.better?);
                let d = gap(v(s.at), better);
                let go = way(half, v(s.at), better);
                (!go.is_empty()).then(|| (d, format!("{} ({}): {go}.", self.name(s.person), s.role)))
            })
            .collect();
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.into_iter().take(2).map(|x| x.1).collect()
    }
}

fn spot(p: &Placed, role: &str, better: Option<V3>) -> Stander {
    Stander {
        person: p.person,
        name: String::new(),
        at: p.at,
        role: role.into(),
        better: better.map(floor),
        out: better.is_some_and(|b| gap(at(p), b) > WORTH_SAYING_M),
    }
}

/// What was made of one layout, before it is said whose and when.
struct Read {
    system: Option<&'static str>,
    fit: Option<f64>,
    about: &'static str,
    found: String,
    improve: Vec<String>,
    players: Vec<Stander>,
}

fn too_few(seen: &[Placed], needed: usize) -> Read {
    Read {
        system: None,
        fit: None,
        about: "",
        found: format!("Only {} of the six were seen, and {needed} are needed to tell.", seen.len()),
        improve: Vec::new(),
        players: seen.iter().map(|p| spot(p, "", None)).collect(),
    }
}

const PERIMETER: &str = "Perimeter";
const ONE_UP: &str = "Middle-up";
const ROTATION: &str = "Rotation";

fn about_defence(system: &str) -> &'static str {
    match system {
        PERIMETER => "Three back players round the edge of the court. Strong against hard, deep hits; tips and roll shots into the short middle find its gap.",
        ROTATION => "The back player on the hitter's line comes up behind the block for the tip, and the others turn round behind. Good against teams that tip; it leans on the middle back's range to the deep line and corner.",
        _ => "One back player up at about 3 m behind the block, two deep. Takes tips away; hard hits between the two deep players find its gap.",
    }
}

/// The block and the floor behind it, for the team on `half`, as the other
/// side hit from `hit`. `set` is where they stood as the ball was set.
fn defence(m: &Match, half: Half, stood: &[Placed], set: &[Placed], hit: V3) -> Read {
    if stood.len() < 5 {
        return too_few(stood, 5);
    }
    let x = half.across(hit);
    let from_net = -half.off(hit);
    let left = x < 4.5;
    // Across from the hitter's line, whichever side they hit from.
    let place = |u: f64, off: f64| half.place(if left { u } else { 9.0 - u }, off, 0.0);
    let u = |p: V3| if left { half.across(p) } else { 9.0 - half.across(p) };
    let u_hit = u(hit).clamp(0.6, 4.5);
    let pin = u_hit < 3.0;
    let (net, floor): (Vec<&Placed>, Vec<&Placed>) = stood.iter().partition(|p| p.blocking);
    let (mut block, idle): (Vec<&Placed>, Vec<&Placed>) = net.into_iter().partition(|p| (half.across(at(p)) - x).abs() <= IN_BLOCK_M);
    block.sort_by(|a, b| u(at(a)).total_cmp(&u(at(b))));
    let places = |up: bool| -> [(&'static str, V3); 3] {
        if up {
            let behind = if pin { u_hit + 0.8 } else { 4.5 };
            [("up behind the block", place(behind, 3.0)), ("deep line", place(1.5, 8.5)), ("deep cross-court", place(7.5, 8.5))]
        } else {
            [("line", place(0.9, 6.1)), ("middle back", place(4.5, 8.5)), ("cross-court", place(8.1, 6.1))]
        }
    };
    let people: Vec<V3> = floor.iter().map(|p| at(p)).collect();
    let tried = [false, true].map(|up| (up, matched(&people, &places(up).map(|p| p.1))));
    let Some((up, (who, fit))) = tried
        .into_iter()
        .filter_map(|(up, m)| Some((up, m?)))
        .max_by(|a, b| a.1.1.total_cmp(&b.1.1))
    else {
        return too_few(&floor.iter().map(|p| (*p).clone()).collect::<Vec<_>>(), 5);
    };
    // Up from the hitter's line it is a rotation; from the middle, not. Told
    // by where they stood among the back three as the ball was set.
    let system = if !up {
        PERIMETER
    } else {
        let was = |i: usize| set.iter().find(|q| q.person != 0 && q.person == floor[i].person).map(|q| u(at(q)));
        match (was(who[0]), was(who[1]), was(who[2])) {
            (Some(a), Some(b), Some(c)) if pin && a < b && a < c => ROTATION,
            _ => ONE_UP,
        }
    };
    let mut players: Vec<Stander> = block.iter().map(|p| spot(p, "block", None)).collect();
    for (&i, (role, to)) in who.iter().zip(places(up)) {
        players.push(spot(floor[i], role, Some(to)));
    }
    // Those left are the front players not blocking: the nearest make the block
    // up to two against an outside hitter, one more pulls off the net for the
    // sharp angle.
    let near = from_net <= AT_NET_M;
    let mut spare: Vec<&Placed> = idle;
    spare.extend(floor.iter().enumerate().filter(|(i, _)| !who.contains(i)).map(|x| *x.1));
    spare.sort_by(|a, b| u(at(a)).total_cmp(&u(at(b))));
    let mut wanted = if pin && near { 2usize.saturating_sub(block.len()) } else { 0 };
    let mut pulled = false;
    for p in spare {
        if wanted > 0 {
            wanted -= 1;
            players.push(spot(p, "to the block", Some(place(u_hit + if block.is_empty() && wanted == 1 { 0.0 } else { 1.0 }, 0.5))));
        } else {
            let angle = (pin && !pulled && half.off(at(p)) < 5.0).then(|| place(7.8, 3.0));
            pulled = true;
            players.push(spot(p, "off the block", angle));
        }
    }
    let mut improve = Vec::new();
    let gaps = block.windows(2).map(|w| u(at(w[1])) - u(at(w[0]))).fold(0.0, f64::max);
    match block.len() {
        _ if !near => {}
        0 => improve.push("Nobody was at the net in front of the hitter: get at least one blocker up, so the floor defence has less court to cover.".into()),
        1 if pin => improve.push("One blocker against a hitter on the outside: the middle blocker closes to them to make it two.".into()),
        _ if gaps > 1.2 => improve.push(format!("The blockers were {} apart: close it, or the ball goes between them.", metres(gaps))),
        _ => {}
    }
    improve.extend(m.put_right(half, &players));
    let short = place(if pin { u_hit + 1.0 } else { 4.5 }, 3.2);
    if !up && !stood.iter().any(|p| !p.blocking && gap(at(p), short) < 2.8) {
        improve.push("Nobody had the tip: before the serve, agree who comes in for a ball dropped behind the block.".into());
    }
    let sum = floor.iter().fold([0.0; 2], |s, p| [s[0] + at(p)[0], s[1] + at(p)[1]]);
    let middle = [sum[0] / floor.len() as f64, sum[1] / floor.len() as f64, 0.0];
    let spread = floor.iter().map(|p| gap(at(p), middle)).sum::<f64>() / floor.len() as f64;
    if spread < 2.0 {
        improve.push(format!("The floor defenders were bunched, {} from their middle on average: spread out to the lines.", metres(spread)));
    }
    let blockers = match block.len() {
        0 => "No block".to_string(),
        1 => "One blocker".into(),
        n => format!("{n} blockers"),
    };
    Read {
        system: Some(system),
        fit: Some(fit),
        about: about_defence(system),
        found: format!("{blockers}, {} on the floor behind.", floor.len()),
        improve,
        players,
    }
}

/// How the team on `half` stood to pass a serve; `setter` is left out of it.
fn receive(m: &Match, half: Half, stood: &[Placed], setter: u16) -> Read {
    if stood.len() < 5 {
        return too_few(stood, 5);
    }
    let (mut passers, rest): (Vec<&Placed>, Vec<&Placed>) =
        stood.iter().partition(|p| (p.person == 0 || p.person != setter) && half.off(at(p)) >= PASSER_M);
    passers.sort_by(|a, b| half.across(at(a)).total_cmp(&half.across(at(b))));
    let n = passers.len();
    let deep = passers.iter().map(|p| half.off(at(p))).sum::<f64>() / n.max(1) as f64;
    // Even lanes, as deep as they mostly stood; five make two rows.
    let places: Vec<V3> = match n {
        5 => [(1.5, -1.2), (4.5, -1.2), (7.5, -1.2), (3.0, 1.8), (6.0, 1.8)]
            .map(|(x, by)| half.place(x, (deep + by).clamp(3.5, 9.0), 0.0))
            .to_vec(),
        _ => (0..n).map(|i| half.place((i as f64 + 0.5) * 9.0 / n.max(1) as f64, deep.clamp(5.0, 8.0), 0.0)).collect(),
    };
    let (system, about) = match n {
        5 => (Some("Five-passer (W)"), "Everyone but the setter passes. Little floor each, and good for short serves; but the most seams, and the weakest passers get served."),
        4 => (Some("Four-passer (U)"), "Four pass and one attacker is let off. Fewer seams than five, less floor each than three."),
        3 => (Some("Three-passer"), "The best three take every serve, so it is clear whose ball it is and the rest are free to attack. Each has more floor to cover."),
        2 => (Some("Two-passer"), "Two take the whole court. Only for two very good passers."),
        _ => (None, ""),
    };
    let people: Vec<V3> = passers.iter().map(|p| at(p)).collect();
    let (Some(system), Some((who, fit))) = (system, matched(&people, &places)) else {
        return Read {
            system: None,
            fit: None,
            about: "",
            found: format!("{n} stood back to pass, which is no usual way to receive."),
            improve: Vec::new(),
            players: stood.iter().map(|p| spot(p, "", None)).collect(),
        };
    };
    let mut players: Vec<Stander> = who.iter().zip(&places).map(|(&i, to)| spot(passers[i], "passer", Some(*to))).collect();
    players.extend(rest.iter().map(|p| spot(p, if p.person == setter && setter != 0 { "setter" } else { "up at the net" }, None)));
    let mut improve = Vec::new();
    // The widest gap between neighbours, against what even lanes leave.
    if n < 5 {
        let even = 9.0 / n as f64;
        let widest = passers.windows(2).map(|w| (half.across(at(w[1])) - half.across(at(w[0])), w)).max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((g, w)) = widest
            && g > even + 1.0
        {
            improve.push(format!(
                "The seam between {} and {} was {} wide, against {} with even lanes: close it, and settle who takes it.",
                m.name(w[0].person),
                m.name(w[1].person),
                metres(g),
                metres(even)
            ));
        }
    }
    improve.extend(m.put_right(half, &players));
    Read { system: Some(system), fit: Some(fit), about, found: format!("{n} stood back to pass, {} off the net on average.", metres(deep)), improve, players }
}

/// Who could attack as the ball was set, and from where along the net.
fn attackers(half: Half, stood: &[Placed], setter: u16) -> Read {
    if stood.len() < 5 {
        return too_few(stood, 5);
    }
    let up = |p: &&Placed| p.person != setter && half.off(at(p)) <= READY_M;
    let lane = |p: &Placed| match half.across(at(p)) {
        x if x < 3.0 => 0,
        x if x < 6.0 => 1,
        _ => 2,
    };
    const LANES: [&str; 3] = ["left", "middle", "right"];
    let ready: Vec<&Placed> = stood.iter().filter(up).collect();
    let covered: Vec<usize> = (0..3).filter(|l| ready.iter().any(|p| lane(p) == *l)).collect();
    let (system, about) = match ready.len() {
        0 | 1 => ("One attacker or none", "The block knows where the ball is going."),
        2 => ("Two attackers up", "As with a setter in the front row: the block can put two on each. A back-row attack adds the third choice."),
        _ => ("Three attackers up", "As with a setter from the back row: more hitters than the block can double."),
    };
    let mut improve = Vec::new();
    let open: Vec<&str> = (0..3).filter(|l| !covered.contains(l)).map(|l| LANES[l]).collect();
    if ready.len() < 2 {
        improve.push("Get off the net and ready to attack as soon as the pass is up, so the setter has at least two to choose from.".into());
    } else if covered.len() < 2 {
        improve.push(format!("All of them were on the {}: spread along the net, so the block has to move.", LANES[covered[0]]));
    } else if !open.is_empty() && ready.len() >= 3 {
        improve.push(format!("Nobody was on the {}: one of the {} there would stretch the block.", open.join(" or "), ready.len()));
    }
    Read {
        system: Some(system),
        fit: None,
        about,
        found: if covered.is_empty() {
            "Nobody but the setter was near enough the net to attack there.".into()
        } else {
            format!("{} near enough the net to attack there: {}.", ready.len(), covered.iter().map(|&l| LANES[l]).collect::<Vec<_>>().join(", "))
        },
        improve,
        players: stood
            .iter()
            .map(|p| spot(p, if p.person == setter && setter != 0 { "setter" } else if up(&p) { "attacker" } else { "back" }, None))
            .collect(),
    }
}

/// The cover round the hitter as they hit from `hit`.
fn cover(m: &Match, half: Half, stood: &[Placed], hitter: u16, hit: V3) -> Read {
    let others: Vec<&Placed> = stood.iter().filter(|p| p.person != hitter).collect();
    if others.len() < 4 || stood.len() == others.len() && stood.len() < 6 {
        return too_few(stood, 5);
    }
    if half.off(hit) > AT_NET_M {
        return Read {
            system: None,
            fit: None,
            about: "",
            found: format!("Hit from {} off the net, too far back to be blocked down on them.", metres(half.off(hit))),
            improve: Vec::new(),
            players: stood.iter().map(|p| spot(p, if p.person == hitter { "hitter" } else { "" }, None)).collect(),
        };
    }
    let from = half.place(half.across(hit).clamp(0.3, 8.7), half.off(hit).max(0.8), 0.0);
    // Without the hitter's own place, whoever is under the ball is them.
    let mut others = others;
    if others.len() == 6 {
        let nearest = (0..6).min_by(|&a, &b| gap(at(others[a]), from).total_cmp(&gap(at(others[b]), from))).unwrap_or(0);
        others.remove(nearest);
    }
    let close = others.iter().filter(|p| gap(at(p), from) <= CLOSE_M).count();
    let (x, off) = (half.across(from), half.off(from));
    // Inwards, away from the nearer sideline.
    let inward = if x < 4.5 { 1.0 } else { -1.0 };
    let place = |along: f64, back: f64| half.place((x + inward * along).clamp(0.5, 8.5), (off + back).clamp(0.7, 8.5), 0.0);
    let outside = !(3.0..=6.0).contains(&x);
    let places: Vec<(&str, V3)> = match (close >= 3 || close < 2, outside) {
        (true, true) => vec![("close", place(2.2, 0.0)), ("close", place(1.6, 1.8)), ("close", place(-0.2, 2.3)), ("deep", place(4.8, 3.8)), ("deep", place(1.4, 5.6))],
        (true, false) => vec![("close", place(2.2, 0.4)), ("close", place(-2.2, 0.4)), ("close", place(0.0, 2.3)), ("deep", place(2.4, 5.2)), ("deep", place(-2.4, 5.2))],
        (false, true) => vec![("close", place(2.0, 0.8)), ("close", place(0.2, 2.2)), ("deep", place(4.6, 2.2)), ("deep", place(3.6, 4.8)), ("deep", place(0.6, 5.6))],
        (false, false) => vec![("close", place(1.8, 1.3)), ("close", place(-1.8, 1.3)), ("deep", place(0.0, 5.4)), ("deep", place(3.6, 4.0)), ("deep", place(-3.6, 4.0))],
    };
    let people: Vec<V3> = others.iter().map(|p| at(p)).collect();
    // With one unseen, the nearest places are the ones that count.
    let places = &places[..others.len().min(5)];
    let Some((who, fit)) = matched(&people, &places.iter().map(|p| p.1).collect::<Vec<_>>()) else {
        return too_few(stood, 5);
    };
    let system = match close {
        0 => "No close cover",
        1 => "One close",
        2 => "2-3 cover",
        3 => "3-2 cover",
        _ => "Four or more close",
    };
    let mut players: Vec<Stander> = who.iter().zip(places).map(|(&i, (role, to))| spot(others[i], role, Some(*to))).collect();
    players.extend(stood.iter().filter(|p| p.person == hitter).map(|p| Stander { at: floor(from), ..spot(p, "hitter", None) }));
    let mut improve = Vec::new();
    if close < 2 {
        improve.push(format!(
            "{} within {} of the hitter: the nearest two or three step in low as the ball is hit, for a ball blocked straight down.",
            if close == 0 { "Nobody was" } else { "Only one was" },
            metres(CLOSE_M)
        ));
    } else if close > 3 {
        improve.push("Too many came in: two stay back, for a ball blocked deep.".into());
    }
    improve.extend(m.put_right(half, &players));
    Read {
        system: Some(system),
        fit: Some(if close < 2 { fit.min(0.4) } else { fit }),
        about: match close {
            2 | 3 => "Two lines round the hitter: the near one for a ball blocked straight down, the far one for one blocked deep.",
            _ => "The usual ways are three close and two deep, or two close and three deep: the near line should never be empty.",
        },
        found: format!("{close} close to the hitter, {} further off.", others.len() - close),
        improve,
        players,
    }
}

/// A play's moments: enough to read every layout in it.
struct Moments<'a> {
    half: Half,
    setter: u16,
    set: &'a Touch,
    struck: Option<&'a Touch>,
    attack: Option<&'a Touch>,
    /// The other side's touch after the attack, if they got one.
    dug: Option<&'a Touch>,
    /// They kept it: another touch came after that one.
    kept: bool,
}

/// Which half a touch was made from.
fn half_of(rally: &Rally, i: usize) -> Option<Half> {
    let t = &rally.touches[i];
    if let Some(f) = t.from {
        return Some(Half::of(f64::from(f[1])));
    }
    // By another touch on the same side that was placed.
    let side: Side = t.side?;
    rally.touches.iter().find_map(|o| {
        let y = f64::from(o.from?[1]);
        let same = o.side? == side;
        Some(Half { side: if same { Half::of(y).side } else { -Half::of(y).side } })
    })
}

fn moments(rally: &Rally, i: usize) -> Option<Moments<'_>> {
    let set = &rally.touches[i];
    let struck = pass_before(rally, i)
        .and_then(|p| struck_before(rally, i - 1).filter(|s| p.t_ms - s.t_ms <= super::play::MAX_OVER_MS));
    let attack = attack_after(rally, i);
    let dug = attack.and(rally.touches.get(i + 2)).filter(|n| attack.is_some_and(|a| n.t_ms - a.t_ms <= 2500 && across_net(a, n)));
    let kept = dug.is_some() && rally.touches.get(i + 3).is_some();
    Some(Moments { half: half_of(rally, i)?, setter: set.person, set, struck, attack, dug, kept })
}

/// Where a touch was made, over the floor: the ball's own place where it was
/// worked out, else where the player stood.
fn touched_at(t: &Touch) -> Option<V3> {
    t.from
        .map(|f| [f64::from(f[0]), f64::from(f[1]), 0.0])
        .or_else(|| t.flight.map(|f| [f64::from(f.start[0]), f64::from(f.start[1]), 0.0]))
}

fn layouts_of(m: &Match, p: &Moments) -> Vec<Layout> {
    let ours = m.team(p.setter);
    let theirs = if ours == 0 { 0 } else { 3 - ours };
    let other = Half { side: -p.half.side };
    let layout = |key: &str, title: &str, offence: bool, team: u8, half: Half, t_ms: i64, ball: Option<V3>, r: Read| Layout {
        key: key.into(),
        offence,
        team,
        side: side_of(half),
        t_ms,
        title: title.into(),
        system: r.system.map(Into::into),
        plays_it: r.fit.is_some_and(|f| f >= PLAYS_IT),
        fit: r.fit.map(|f| f as f32),
        about: r.about.into(),
        found: match (r.system, r.players.len()) {
            (Some(_), 5) => format!("{} One of the six wasn't seen.", r.found),
            (Some(_), 4) => format!("{} Two of the six weren't seen.", r.found),
            _ => r.found,
        },
        improve: r.improve,
        rough: m.rough(&r.players),
        players: r.players.into_iter().map(|p| Stander { name: if p.person == 0 { "?".into() } else { m.name(p.person) }, ..p }).collect(),
        ball: ball.map(floor),
    };
    let mut out = Vec::new();
    if let Some(s) = p.struck {
        if s.action == Action::Serve {
            let r = receive(m, p.half, &m.stood(p.half, ours, s.t_ms, false), p.setter);
            out.push(layout("receive", "Serve receive", true, ours, p.half, s.t_ms, None, r));
        } else if let (Action::Attack, Some(hit)) = (s.action, m.hit_from(s)) {
            let r = defence(m, p.half, &m.stood(p.half, ours, s.t_ms, true), &m.stood(p.half, ours, s.t_ms - 1000, false), hit);
            out.push(layout("defence", "Block and defence", false, ours, p.half, s.t_ms, Some(hit), r));
        }
    }
    let r = attackers(p.half, &m.stood(p.half, ours, p.set.t_ms, false), p.setter);
    out.push(layout("attackers", "Attackers as it was set", true, ours, p.half, p.set.t_ms, touched_at(p.set), r));
    if let Some((a, hit)) = p.attack.and_then(|a| Some((a, m.hit_from(a)?))) {
        let r = cover(m, p.half, &m.stood(p.half, ours, a.t_ms, true), a.person, hit);
        out.push(layout("cover", "Cover round the hitter", true, ours, p.half, a.t_ms, Some(hit), r));
        let r = defence(m, other, &m.stood(other, theirs, a.t_ms, true), &m.stood(other, theirs, p.set.t_ms, false), hit);
        out.push(layout("defence", "Block and defence", false, theirs, other, a.t_ms, Some(hit), r));
    }
    out
}

/// What one play adds to a team's habits.
struct Seen {
    key: &'static str,
    team: u8,
    system: Option<String>,
    fits: bool,
    /// The pass it led to, from 0 to 3.
    pass: Option<f64>,
    /// Where the attack against it was played, metres off the net, and whether
    /// it was kept up.
    short: Option<bool>,
    kept: Option<bool>,
}

fn counted(systems: impl Iterator<Item = String>) -> Vec<Tally> {
    let mut n: BTreeMap<String, u32> = BTreeMap::new();
    for s in systems {
        *n.entry(s).or_default() += 1;
    }
    let mut out: Vec<Tally> = n.into_iter().map(|(system, times)| Tally { system, times }).collect();
    out.sort_by(|a, b| b.times.cmp(&a.times).then(a.system.cmp(&b.system)));
    out
}

const NO_SYSTEM: &str = "No clear system";

/// What a team does most, in words, once there is enough to go on.
fn mostly(tallies: &[Tally], judged: usize) -> String {
    let top = &tallies[0];
    if top.system == NO_SYSTEM && top.times as usize * 2 <= judged {
        return format!("No one system, and no clear one in {} of {judged}.", top.times);
    }
    if top.times as usize * 2 > judged && top.system == NO_SYSTEM {
        format!("Mostly no clear system, {} of {judged}.", top.times)
    } else if top.times as usize * 2 > judged {
        format!("Mostly {}, {} of {judged}.", top.system, top.times)
    } else {
        format!("No one system: {} most often, {} of {judged}.", top.system, top.times)
    }
}

fn habit(key: &str, title: &str, offence: bool, team: u8, all: &[&Seen]) -> Habit {
    let judged: Vec<&&Seen> = all.iter().filter(|s| s.system.is_some()).collect();
    let tallies = counted(judged.iter().map(|s| if s.fits { s.system.clone().unwrap_or_default() } else { NO_SYSTEM.into() }));
    let n = judged.len();
    let mut out = Habit {
        key: key.into(),
        title: title.into(),
        offence,
        team,
        judged: n as u32,
        of: all.len() as u32,
        found: format!("Too few to say: {n} judged."),
        improve: None,
        tallies,
    };
    if n < ENOUGH {
        return out;
    }
    out.found = mostly(&out.tallies, n);
    let top = out.tallies[0].clone();
    let settled = top.times as usize * 2 > n && top.system != NO_SYSTEM;
    let share = |of: &dyn Fn(&Seen) -> Option<bool>| {
        let known: Vec<bool> = judged.iter().filter_map(|s| of(s)).collect();
        (known.iter().filter(|k| **k).count(), known.len())
    };
    match key {
        "receive" => {
            let passes: Vec<f64> = judged.iter().filter_map(|s| s.pass).collect();
            let mean = passes.iter().sum::<f64>() / passes.len().max(1) as f64;
            if passes.len() >= ENOUGH {
                out.found += &format!(" Their passes from serve averaged {mean:.1} out of 3, over {}.", passes.len());
            }
            out.improve = if !settled {
                Some("Settle on one way to receive and rehearse it, so everyone knows which serves are theirs.".into())
            } else if passes.len() < ENOUGH {
                None
            } else if top.system.starts_with("Five") && mean >= 1.8 {
                Some("They pass well enough to try four passers or three: fewer seams, and another attacker free.".into())
            } else if (top.system.starts_with("Three") || top.system.starts_with("Two")) && mean < 1.5 {
                Some("The passing isn't holding up with so few: add a passer, so each has less floor.".into())
            } else {
                None
            };
        }
        "defence" => {
            let (short, landed) = share(&|s| s.short);
            let (kept, hit) = share(&|s| s.kept);
            if hit >= ENOUGH {
                out.found += &format!(" They kept up {kept} of {hit} attacks.");
            }
            if landed >= ENOUGH {
                out.found += &format!(" {short} of {landed} were played within 4 m of the net.");
            }
            let mostly_short = landed >= ENOUGH && short * 5 >= landed * 2;
            out.improve = if !settled {
                Some("Pick one defence to be in as the ball is hit, perimeter to start with, and get to it before the hitter swings.".into())
            } else if top.system == PERIMETER && mostly_short {
                Some("A lot of these attacks came down short, where a perimeter is thin: bring one player up behind the block, or have the player off the block take the tip.".into())
            } else if top.system != PERIMETER && landed >= ENOUGH && short * 5 <= landed {
                Some("Few of these attacks came down short: a perimeter would put that player where the hits go.".into())
            } else {
                None
            };
        }
        "cover" => {
            let empty = judged.iter().filter(|s| s.system.as_deref().is_some_and(|x| x == "No close cover" || x == "One close")).count();
            out.found = format!("{empty} of {n} attacks had nobody or only one close to the hitter.");
            if empty * 2 > n {
                out.improve = Some("Make covering a habit: as the set goes up, the nearest two or three go to the hitter and stay low.".into());
            }
        }
        _ => {
            let few = judged.iter().filter(|s| s.system.as_deref().is_some_and(|x| x.starts_with("One"))).count();
            if few * 3 > n {
                out.improve = Some(format!("{few} of {n} sets had one attacker up or none: after passing, get back out and call for the ball every time."));
            }
        }
    }
    out
}

/// Who sets for a team, and the offence that makes.
fn setters(team: u8, sets: &[&str]) -> Habit {
    let of = sets.len() as u32;
    let mut by: BTreeMap<&str, u32> = BTreeMap::new();
    for s in sets {
        *by.entry(s).or_default() += 1;
    }
    let mut by: Vec<(&str, u32)> = by.into_iter().collect();
    by.sort_by_key(|&(p, n)| (std::cmp::Reverse(n), p));
    let share = |k: usize| by.iter().take(k).map(|x| x.1).sum::<u32>() as f64 / f64::from(of.max(1));
    let (system, improve) = if share(1) >= 0.65 {
        ("5-1", None)
    } else if share(2) >= 0.7 {
        ("6-2 or 4-2", Some("If both setters set from the back row it is a 6-2, with three attackers in front. If they set from the front it is a 4-2: moving to a 6-2 or 5-1 adds an attacker.".to_string()))
    } else {
        ("No regular setter", Some("Give the second touch to one or two players: hitters learn their timing, and nobody has to call for it.".to_string()))
    };
    let top = by.iter().take(3).map(|(p, n)| format!("{p} {n}")).collect::<Vec<_>>().join(", ");
    let enough = sets.len() >= 2 * ENOUGH;
    Habit {
        key: "setters".into(),
        title: "Who sets".into(),
        offence: true,
        team,
        tallies: if enough { vec![Tally { system: system.into(), times: of }] } else { Vec::new() },
        judged: of,
        of,
        found: if enough { format!("{system}. Of {of} sets: {top}.") } else { format!("Too few to say: {of} sets by someone named.") },
        improve: improve.filter(|_| enough),
    }
}

/// How each team was laid out in the play whose set is at `t_ms`, and how both
/// usually are in this match, over all its videos.
pub fn layouts(library: &Library, id: i64, t_ms: i64, person: u16) -> Result<Layouts> {
    let parts = library.parts(id)?;
    let turned = parts.iter().any(|p| p.video == id && p.turned);
    let teams = group::pair(crate::season::team_names(library, id)?, turned);
    let (mut here, mut seen, mut sets) = (Vec::new(), Vec::new(), Vec::<(u8, String)>::new());
    for part in &parts {
        let (Some(camera), Some(game)) = (super::super::camera(library, part.video)?, crate::events::saved(library, part.video)?) else {
            continue;
        };
        let boxes = Boxes::of(library, part.video)?;
        let nobody = group::suffix(library, part.video)?;
        let names = crate::season::seen(library, part.video, group::pair([1, 2], part.turned))?
            .into_iter()
            .map(|s| {
                let number = s.member.name == format!("#{}", s.local);
                (s.local, (if number { s.member.name + &nobody } else { s.member.name }, s.member.team))
            })
            .collect();
        let m = Match { camera: &camera, boxes: &boxes, names };
        for rally in game.rallies.iter().filter(|r| !r.void) {
            for (i, t) in rally.touches.iter().enumerate() {
                if t.action != Action::Set || t.person == 0 {
                    continue;
                }
                sets.push((m.team(t.person), m.name(t.person)));
                let Some(p) = moments(rally, i) else { continue };
                let all = layouts_of(&m, &p);
                for l in &all {
                    // Their own defence of the ball before was the last play's too.
                    if l.key == "defence" && l.team == m.team(p.setter) {
                        continue;
                    }
                    let pass = (l.key == "receive").then(|| touched_at(p.set)).flatten().map(|at| {
                        let d = gap(at, p.half.place(super::play::TARGET.0, super::play::TARGET.1, 0.0));
                        if d <= 1.0 { 3.0 } else if d <= 2.5 { 2.0 } else { 1.0 }
                    });
                    let against = l.key == "defence" && p.attack.is_some();
                    let short = p.dug.filter(|_| against).and_then(touched_at).map(|at| Half { side: -p.half.side }.off(at) < 4.0);
                    seen.push(Seen {
                        key: match l.key.as_str() {
                            "receive" => "receive",
                            "cover" => "cover",
                            "defence" => "defence",
                            _ => "attackers",
                        },
                        team: l.team,
                        system: l.system.clone(),
                        fits: l.plays_it || matches!(l.key.as_str(), "attackers" | "cover"),
                        pass,
                        short,
                        kept: against.then_some(p.kept),
                    });
                }
                if part.video == id && (t.t_ms - t_ms).abs() <= 60 && t.person == person {
                    here = all;
                }
            }
        }
    }
    if sets.is_empty() {
        return Ok(Layouts { teams, ..Layouts::default() });
    }
    let mut habits = Vec::new();
    for team in [1u8, 2] {
        let mine: Vec<&str> = sets.iter().filter(|s| s.0 == team).map(|s| s.1.as_str()).collect();
        habits.push(setters(team, &mine));
        for (key, title, offence) in [
            ("receive", "Serve receive", true),
            ("attackers", "Attackers as it was set", true),
            ("cover", "Cover round the hitter", true),
            ("defence", "Block and defence", false),
        ] {
            let all: Vec<&Seen> = seen.iter().filter(|s| s.team == team && s.key == key).collect();
            habits.push(habit(key, title, offence, team, &all));
        }
    }
    Ok(Layouts { teams, layouts: here, habits })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEAR: Half = Half { side: -1.0 };
    const FAR: Half = Half { side: 1.0 };

    fn stand(half: Half, places: &[(f64, f64)]) -> Vec<Placed> {
        places
            .iter()
            .enumerate()
            .map(|(i, &(x, off))| Placed { person: i as u16 + 1, at: floor(half.place(x, off, 0.0)), blocking: off <= 1.2 })
            .collect()
    }

    fn with(run: impl Fn(&Match)) {
        let camera = Camera { rotation: [0.0; 3], translation: [0.0, 0.0, 10.0], focal_px: 1000.0, k1: 0.0, width: 1920.0, height: 1080.0 };
        let boxes = Boxes::default();
        run(&Match { camera: &camera, boxes: &boxes, names: BTreeMap::new() });
    }

    /// Their left-side hitter is on the defenders' right.
    fn outside(half: Half) -> V3 {
        half.place(8.0, -0.6, 0.0)
    }

    #[test]
    fn a_perimeter_is_told_from_one_up_on_either_side() {
        with(|m| {
            for half in [NEAR, FAR] {
                let block = [(7.9, 0.5), (6.9, 0.5), (1.2, 3.0)];
                let round = stand(half, &[&block[..], &[(8.1, 6.0), (4.4, 8.4), (0.8, 6.2)]].concat());
                let r = defence(m, half, &round, &round, outside(half));
                assert_eq!(r.system, Some(PERIMETER));
                assert!(r.fit.unwrap() > 0.9);
                assert!(r.players.iter().all(|p| !p.out), "{:?}", r.players);

                let up = stand(half, &[&block[..], &[(7.2, 3.1), (7.4, 8.4), (1.6, 8.3)]].concat());
                // The one up came from the hitter's line, then from the middle.
                let line = stand(half, &[&block[..], &[(8.2, 6.0), (4.5, 8.0), (1.0, 6.0)]].concat());
                let middle = stand(half, &[&block[..], &[(4.5, 5.0), (8.0, 7.0), (1.0, 7.0)]].concat());
                assert_eq!(defence(m, half, &up, &line, outside(half)).system, Some(ROTATION));
                assert_eq!(defence(m, half, &up, &middle, outside(half)).system, Some(ONE_UP));
            }
        });
    }

    #[test]
    fn a_defence_bunched_in_the_middle_is_no_system_and_is_told_to_spread() {
        with(|m| {
            let all = stand(NEAR, &[(8.0, 0.5), (4.0, 5.0), (5.0, 5.2), (4.4, 6.0), (5.2, 4.2), (3.9, 4.1)]);
            let r = defence(m, NEAR, &all, &all, outside(NEAR));
            assert!(r.fit.unwrap() < PLAYS_IT, "{:?}", r.fit);
            assert!(r.improve.iter().any(|w| w.contains("bunched")), "{:?}", r.improve);
        });
    }

    #[test]
    fn passers_are_counted_without_the_setter_and_a_wide_seam_is_found() {
        with(|m| {
            let three = stand(FAR, &[(1.5, 6.5), (4.5, 6.8), (7.5, 6.4), (4.0, 1.0), (1.0, 1.5), (7.8, 6.9)]);
            let r = receive(m, FAR, &three, 6);
            assert_eq!(r.system, Some("Three-passer"));
            assert!(r.improve.is_empty(), "{:?}", r.improve);
            let wide = stand(FAR, &[(1.0, 6.5), (2.6, 6.8), (7.9, 6.4), (4.0, 1.0), (1.0, 1.5), (6.0, 1.0)]);
            assert!(receive(m, FAR, &wide, 6).improve[0].contains("Player 2 and Player 3"));
            let w = stand(NEAR, &[(1.5, 5.0), (4.5, 5.0), (7.5, 5.0), (3.0, 8.0), (6.0, 8.0), (6.0, 1.0)]);
            assert_eq!(receive(m, NEAR, &w, 6).system, Some("Five-passer (W)"));
        });
    }

    #[test]
    fn cover_counts_those_close_to_the_hitter() {
        with(|m| {
            let hit = NEAR.place(1.0, 0.8, 0.0);
            let good = stand(NEAR, &[(1.0, 0.8), (3.1, 0.9), (2.6, 2.6), (0.9, 3.1), (5.8, 4.6), (2.4, 6.4)]);
            let r = cover(m, NEAR, &good, 1, hit);
            assert_eq!(r.system, Some("3-2 cover"));
            assert!(r.fit.unwrap() > 0.9 && r.improve.is_empty(), "{:?} {:?}", r.fit, r.improve);
            let none = stand(NEAR, &[(1.0, 0.8), (6.0, 1.0), (8.0, 3.0), (4.5, 8.0), (7.5, 7.0), (1.5, 7.5)]);
            let r = cover(m, NEAR, &none, 1, hit);
            assert_eq!(r.system, Some("No close cover"));
            assert!(r.improve[0].starts_with("Nobody"));
        });
    }

    #[test]
    fn too_few_seen_is_said_and_not_guessed() {
        with(|m| {
            let four = stand(NEAR, &[(1.0, 6.0), (4.5, 8.0), (8.0, 6.0), (8.0, 0.5)]);
            assert_eq!(defence(m, NEAR, &four, &four, outside(NEAR)).system, None);
            assert_eq!(receive(m, NEAR, &four, 0).system, None);
        });
    }

    #[test]
    fn one_setter_is_a_5_1_and_a_dozen_is_none() {
        assert!(setters(1, &["4", "4", "4", "4", "4", "4", "4", "9"]).found.starts_with("5-1"));
        assert!(setters(1, &["4", "4", "4", "4", "7", "7", "7", "9"]).found.starts_with("6-2 or 4-2"));
        assert!(setters(1, &["1", "2", "3", "4", "5", "6", "7", "8"]).found.starts_with("No regular setter"));
        assert!(setters(1, &["4", "4"]).found.starts_with("Too few"));
    }
}
