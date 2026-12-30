//! The record of one analysed match. Grades and pass ratings aren't seen
//! directly: they are read from what happened next, and left out where that
//! says too little.

use std::collections::HashMap;

use vball_events::flight::{Flight, path};
use vball_events::game::Game;
use vball_events::touch::{Side, Touch};

use crate::{Act, Action, Grade, Member, Rally, Record};

/// A rally that runs on longer than this after its last touch has touches that
/// weren't found, so how that touch turned out can't be told.
const ENDS_MS: i64 = 5000;

/// A person in one match: their number there, and who they are.
#[derive(Clone, Debug)]
pub struct Seen {
    pub local: u16,
    pub member: Member,
}

/// Where a flight came down, if it did.
fn landing(flight: &Flight) -> Option<[f32; 2]> {
    let wide = |v: [f32; 3]| v.map(f64::from);
    let end = path(
        wide(flight.start),
        wide(flight.velocity),
        f64::from(flight.drag),
        wide(flight.spin),
        &[f64::from(flight.duration_s)],
    )
    .pop()?;
    (end[2] < 0.6).then_some([end[0] as f32, end[1] as f32])
}

fn team_of(side: Option<Side>, near_team: u8) -> u8 {
    match (side, near_team) {
        (_, 0) | (None, _) => 0,
        (Some(Side::Near), t) => t,
        (Some(Side::Far), t) => 3 - t,
    }
}

/// The record of one match. `teams` says which team numbers its sides 1 and 2
/// are to be known by.
pub fn record(video: i64, game: &Game, seen: &[Seen], teams: [u8; 2]) -> Record {
    let by_local: HashMap<u16, &Member> = seen.iter().map(|s| (s.local, &s.member)).collect();
    let global = |local: u8| match local {
        1 => teams[0],
        2 => teams[1],
        _ => 0,
    };
    let mut out = Record::default();
    for s in seen {
        // Someone lost and found again can have two numbers in the video.
        if !out.members.iter().any(|m| m.key == s.member.key) {
            out.members.push(s.member.clone());
        }
    }
    for rally in game.rallies.iter().filter(|r| !r.void) {
        let index = out.rallies.len() as u32;
        let mut score = [0u32; 2];
        let mut rotation = [1u8; 2];
        for local in 1..=2u8 {
            let to = usize::from(global(local).saturating_sub(1)).min(1);
            score[to] = rally.score[usize::from(local - 1)];
            rotation[to] = rally.rotation[usize::from(local - 1)];
        }
        out.rallies.push(Rally {
            video,
            game: video,
            set: rally.set,
            from_ms: rally.from_ms,
            to_ms: rally.to_ms,
            served: global(rally.served),
            won: global(rally.won),
            score,
            rotation,
            sure: rally.won_sure,
            why: rally.why,
            why_sure: rally.why_sure,
        });
        let acts = rally
            .touches
            .iter()
            .enumerate()
            .map(|(n, t): (usize, &Touch)| {
                let mut team = global(team_of(t.side, rally.near_team));
                if n == 0 && rally.served != 0 {
                    team = global(rally.served);
                }
                let who = by_local.get(&t.person).copied();
                if team == 0 {
                    team = who.map_or(0, |m| m.team);
                }
                let next = rally.touches.get(n + 1);
                Act {
                    rally: index,
                    n: n as u32,
                    t_ms: t.t_ms,
                    team,
                    // A player on the other team can't have made this touch.
                    player: who.filter(|m| m.team == team).map_or(0, |m| m.key),
                    action: t.action,
                    grade: None,
                    from: t.from,
                    to: next
                        .and_then(|x| x.from)
                        .or_else(|| t.flight.as_ref().and_then(landing)),
                    contact_m: t.flight.as_ref().map(|f| f.contact_m.mid),
                    speed_mps: t.flight.as_ref().map(|f| f.speed_mps.mid),
                    pass: None,
                    points_added: None,
                    sure: t.sure,
                }
            });
        out.acts.extend(acts);
    }
    grade(&mut out);
    crate::report::add_points(&mut out);
    out
}

/// How a pass is rated by how near the net it was set from.
fn rating(set_from: [f32; 2]) -> (Grade, u8) {
    match (set_from[1] - 9.0).abs() {
        d if d <= 1.5 => (Grade::Perfect, 3),
        d if d <= 3.0 => (Grade::Positive, 2),
        _ => (Grade::Poor, 1),
    }
}

/// Grades every touch from what followed it.
pub fn grade(record: &mut Record) {
    let mut start = 0;
    while start < record.acts.len() {
        let rally = record.acts[start].rally;
        let end = start
            + record.acts[start..]
                .iter()
                .take_while(|a| a.rally == rally)
                .count();
        let ran = record.rallies[rally as usize].clone();
        grade_rally(&ran, &mut record.acts[start..end]);
        start = end;
    }
}

fn grade_rally(rally: &Rally, acts: &mut [Act]) {
    let n = acts.len();
    // Backwards, so that a set can ask how its attack went, and a serve how it
    // was received.
    for i in (0..n).rev() {
        let (act, later) = acts[i..].split_first_mut().expect("in range");
        let team = act.team;
        if team == 0 {
            continue;
        }
        let won = rally.won == team;
        let lost = rally.won != 0 && !won;
        // Whether the rally's end followed closely enough to be this touch's.
        let ended = |from: i64| rally.to_ms - from <= ENDS_MS;
        let last = later.is_empty() && ended(act.t_ms);
        let next = later.first();
        act.grade = match act.action {
            Action::Serve => match next {
                None if last && won => Some(Grade::Perfect),
                None if last && lost => Some(Grade::Error),
                Some(r) if r.team != team && r.action == Action::Reception => {
                    match (r.grade, r.pass) {
                        (Some(Grade::Error), _) => Some(Grade::Perfect),
                        (Some(Grade::Over), _) => Some(Grade::Over),
                        (_, Some(3)) => Some(Grade::Poor),
                        (_, Some(2)) => Some(Grade::Ok),
                        (_, Some(_)) => Some(Grade::Positive),
                        _ => None,
                    }
                }
                _ => None,
            },
            Action::Reception => {
                let (grade, pass) = match next {
                    None if last && lost => (Some(Grade::Error), Some(0)),
                    Some(x) if x.team == team => x
                        .from
                        .map(rating)
                        .map_or((None, None), |(g, p)| (Some(g), Some(p))),
                    Some(x) if x.team != 0 => (Some(Grade::Over), Some(1)),
                    _ => (None, None),
                };
                act.pass = pass;
                grade
            }
            Action::Set => match next {
                None if last && lost => Some(Grade::Error),
                Some(a) if a.team == team && a.grade == Some(Grade::Perfect) => {
                    Some(Grade::Perfect)
                }
                Some(_) => Some(Grade::Positive),
                None => None,
            },
            Action::Attack => {
                let answered = later.len() <= 1
                    && later.iter().all(|x| x.team != team)
                    && ended(later.last().map_or(act.t_ms, |x| x.t_ms));
                match next {
                    _ if won && answered => Some(Grade::Perfect),
                    None if last && lost => Some(Grade::Error),
                    Some(b) if b.action == Action::Block && lost && answered => Some(Grade::Over),
                    Some(b) if b.action == Action::Block => Some(Grade::Ok),
                    Some(_) => Some(Grade::Poor),
                    None => None,
                }
            }
            Action::Block => match next {
                None if last && won => Some(Grade::Perfect),
                None if last && lost => Some(Grade::Error),
                _ => Some(Grade::Positive),
            },
            Action::Dig | Action::FreeBall => match next {
                None if last && lost => Some(Grade::Error),
                Some(x) if x.team == team => Some(Grade::Positive),
                Some(_) => Some(Grade::Poor),
                None => None,
            },
        };
    }
    // The pass carries on to the set and attack it led to.
    for i in 1..n {
        if acts[i - 1].team == acts[i].team
            && matches!(acts[i].action, Action::Set | Action::Attack)
        {
            acts[i].pass = acts[i - 1].pass;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::Why;

    pub(crate) fn act(rally: u32, n: u32, team: u8, player: u32, action: Action) -> Act {
        Act {
            rally,
            n,
            t_ms: i64::from(rally) * 20_000 + i64::from(n) * 1000 + 1000,
            team,
            player,
            action,
            grade: None,
            from: Some([4.5, if team == 1 { 7.0 } else { 11.0 }]),
            to: None,
            contact_m: None,
            speed_mps: None,
            pass: None,
            points_added: None,
            sure: 1.0,
        }
    }

    pub(crate) fn rally(n: u32, served: u8, won: u8, touches: usize) -> Rally {
        let from_ms = i64::from(n) * 20_000;
        Rally {
            video: 1,
            game: 1,
            set: 1,
            from_ms,
            to_ms: from_ms + 1000 * touches as i64 + 1500,
            served,
            won,
            score: [0, 0],
            rotation: [1, 1],
            sure: 1.0,
            why: Why::Unclear,
            why_sure: false,
        }
    }

    fn graded(served: u8, won: u8, acts: &[(u8, Action)]) -> Vec<Option<Grade>> {
        let mut record = Record {
            rallies: vec![rally(0, served, won, acts.len())],
            acts: acts
                .iter()
                .enumerate()
                .map(|(n, &(team, a))| act(0, n as u32, team, 1, a))
                .collect(),
            members: Vec::new(),
        };
        grade(&mut record);
        record.acts.iter().map(|a| a.grade).collect()
    }

    use Action::{Attack, Block, Dig, Reception, Serve, Set};
    use Grade::{Error, Over, Perfect, Poor, Positive};

    #[test]
    fn an_ace_a_serve_error_and_a_kill_are_read_from_how_the_rally_ended() {
        assert_eq!(graded(1, 1, &[(1, Serve)]), [Some(Perfect)]);
        assert_eq!(graded(1, 2, &[(1, Serve)]), [Some(Error)]);
        assert_eq!(
            graded(1, 1, &[(1, Serve), (2, Reception)]),
            [Some(Perfect), Some(Error)]
        );
        // Passed to 2 m off the net, set, and put away.
        assert_eq!(
            graded(1, 2, &[(1, Serve), (2, Reception), (2, Set), (2, Attack)]),
            [
                Some(Grade::Ok),
                Some(Positive),
                Some(Perfect),
                Some(Perfect)
            ]
        );
    }

    #[test]
    fn a_blocked_attack_and_a_dug_one() {
        let blocked = graded(
            1,
            1,
            &[
                (1, Serve),
                (2, Reception),
                (2, Set),
                (2, Attack),
                (1, Block),
            ],
        );
        assert_eq!((blocked[3], blocked[4]), (Some(Over), Some(Perfect)));
        let dug = graded(1, 1, &[(2, Attack), (1, Dig), (1, Set), (1, Attack)]);
        assert_eq!(
            (dug[0], dug[1], dug[3]),
            (Some(Poor), Some(Positive), Some(Perfect))
        );
    }

    #[test]
    fn nothing_is_claimed_when_the_rally_ran_on_unseen() {
        let mut record = Record {
            rallies: vec![rally(0, 1, 1, 1)],
            acts: vec![act(0, 0, 1, 1, Serve)],
            members: Vec::new(),
        };
        record.rallies[0].to_ms += 10_000;
        grade(&mut record);
        assert_eq!(record.acts[0].grade, None);
    }
}
