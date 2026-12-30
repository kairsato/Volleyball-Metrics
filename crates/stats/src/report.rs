//! Team and player figures, by the brief's definitions.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::load::{Load, Stand};
use crate::ratings::{Rating, ratings};
use crate::tips::{Tip, tips};
use crate::{Act, Action, Clip, Grade, Member, Record, Why, cards, insights};

/// One number, what it was counted from, and the moments behind it.
#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct Figure {
    /// A share from 0 to 1, a mean, or a count, as the figure's place says.
    pub value: Option<f32>,
    /// How many counted towards it, and out of how many.
    pub count: u32,
    pub of: u32,
    /// A range likely to hold the true value nine times in ten, if the events
    /// behind it were a fair sample.
    pub low: Option<f32>,
    pub high: Option<f32>,
    /// What counted, and the rest.
    pub clips: Vec<Clip>,
    pub rest: Vec<Clip>,
}

const Z: f32 = 1.645;

impl Figure {
    /// `count` of `of`, with Wilson's range.
    pub fn share(clips: Vec<Clip>, rest: Vec<Clip>) -> Figure {
        let (count, of) = (clips.len() as u32, (clips.len() + rest.len()) as u32);
        let mut out = Figure {
            count,
            of,
            clips,
            rest,
            ..Figure::default()
        };
        if of > 0 {
            let (p, n) = (count as f32 / of as f32, of as f32);
            let spread = 1.0 + Z * Z / n;
            let middle = (p + Z * Z / (2.0 * n)) / spread;
            let half = Z * (p * (1.0 - p) / n + Z * Z / (4.0 * n * n)).sqrt() / spread;
            out.value = Some(p);
            out.low = Some((middle - half).max(0.0));
            out.high = Some((middle + half).min(1.0));
        }
        out
    }

    /// The mean of some values.
    pub fn mean(values: &[(f32, Clip)]) -> Figure {
        let n = values.len();
        let mut out = Figure {
            count: n as u32,
            of: n as u32,
            clips: values.iter().map(|v| v.1).collect(),
            ..Figure::default()
        };
        if n > 0 {
            let mean = values.iter().map(|v| v.0).sum::<f32>() / n as f32;
            out.value = Some(mean);
            if n > 1 {
                let spread =
                    values.iter().map(|v| (v.0 - mean).powi(2)).sum::<f32>() / (n - 1) as f32;
                let half = Z * (spread / n as f32).sqrt();
                out.low = Some(mean - half);
                out.high = Some(mean + half);
            }
        }
        out
    }

    pub fn tally(clips: Vec<Clip>) -> Figure {
        Figure {
            value: Some(clips.len() as f32),
            count: clips.len() as u32,
            of: clips.len() as u32,
            clips,
            ..Figure::default()
        }
    }

    /// The sum of some values.
    pub fn total(values: &[(f32, Clip)]) -> Figure {
        let mut out = Figure::mean(values);
        out.value = Some(values.iter().map(|v| v.0).sum());
        (out.low, out.high) = (None, None);
        out
    }
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct Serving {
    pub total: u32,
    /// Shares of serves.
    pub aces: Figure,
    pub errors: Figure,
    /// Mean pass rating of the receptions they forced.
    pub forced: Figure,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct Attacking {
    pub attempts: u32,
    /// Shares of attempts.
    pub kills: Figure,
    pub errors: Figure,
    pub blocked: Figure,
    /// (Kills − errors − blocked) ÷ attempts.
    pub efficiency: Figure,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default)]
pub struct RotationLine {
    pub rotation: u8,
    pub side_out: Figure,
    pub break_point: Figure,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default)]
pub struct PassLine {
    pub rating: u8,
    pub side_out: Figure,
    /// Side-out after a pass of this rating over every team in the record.
    pub usual: Option<f32>,
}

/// One set and the attack that followed it.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct SetChoice {
    pub rotation: u8,
    pub pass: Option<u8>,
    pub setter: u32,
    pub attacker: u32,
    pub result: Option<Grade>,
    pub clip: Clip,
}

/// Where the ball went from an attack or a serve.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Path {
    pub from: Option<[f32; 2]>,
    pub to: [f32; 2],
    pub result: Option<Grade>,
    /// The pass rating a serve drew.
    pub pass: Option<u8>,
    pub player: u32,
    pub clip: Clip,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default)]
pub struct TeamReport {
    pub team: u8,
    pub points: Figure,
    pub side_out: Figure,
    pub first_ball: Figure,
    pub break_point: Figure,
    pub serving: Serving,
    /// Mean pass rating, and how many of each rating.
    pub pass: Figure,
    pub passes: Vec<Figure>,
    pub attacking: Attacking,
    pub block_points: Figure,
    pub blocks_per_set: Option<f32>,
    /// Digs kept in play, of digs made.
    pub digs: Figure,
    /// Side-out expected from the passes made, to set beside the actual.
    pub expected_side_out: Option<f32>,
    pub by_pass: Vec<PassLine>,
    pub rotations: Vec<RotationLine>,
    pub setting: Vec<SetChoice>,
    pub attacks: Vec<Path>,
    pub serves: Vec<Path>,
    /// Each kind of touch, and how the rallies with one went.
    pub doing: Vec<Doing>,
    /// Points won directly by a touch, and points a touch gave away.
    pub scored: Figure,
    pub gave: Figure,
    pub ratings: Vec<Rating>,
    pub tips: Vec<Tip>,
    /// Where serves were received and balls dug from.
    pub spots: Vec<PlayedAt>,
    /// Rallies won, by how many touches they had.
    pub lengths: Vec<LengthLine>,
}

/// What was done of one kind, and how the rallies it was done in went.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Doing {
    pub action: Action,
    /// The touches.
    pub touches: Figure,
    /// Rallies won, of those with such a touch.
    pub won: Figure,
}

/// Where a ball was played from.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct PlayedAt {
    pub action: Action,
    pub player: u32,
    pub at: [f32; 2],
    pub grade: Option<Grade>,
    pub pass: Option<u8>,
    pub clip: Clip,
}

/// Rallies of a certain length, and how many were won.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct LengthLine {
    pub label: String,
    pub won: Figure,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default)]
pub struct PlayerReport {
    pub key: u32,
    pub name: String,
    pub team: u8,
    pub touches: u32,
    pub serving: Serving,
    pub pass: Figure,
    pub attacking: Attacking,
    pub digs: Figure,
    pub block_points: Figure,
    pub sets: Figure,
    pub points_added: Figure,
    pub load: Vec<Load>,
    pub strengths: Vec<cards::Note>,
    pub work_on: Vec<cards::Note>,
    /// Passes of each rating, 0 to 3.
    pub passes: Vec<Figure>,
    /// Rallies won, of those they touched the ball in.
    pub involved: Figure,
    pub doing: Vec<Doing>,
    pub scored: Figure,
    pub gave: Figure,
    pub ratings: Vec<Rating>,
    pub tips: Vec<Tip>,
}

/// One point of a set, for the score line.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct PointLine {
    pub set: u32,
    pub score: [u32; 2],
    pub served: u8,
    pub won: u8,
    /// Team 1's chance of winning the set after this point, from the score, who
    /// serves next and how often the side receiving wins a rally in this match.
    pub chance: Option<f32>,
    /// How far this point moved that chance.
    pub swing: Option<f32>,
    pub clip: Clip,
}

/// The points won one way.
#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Scored {
    pub why: Why,
    /// The rallies each team won this way, team 1 first.
    pub clips: [Vec<Clip>; 2],
    /// How many of those are only a guess that hasn't been looked at.
    pub guessed: [u32; 2],
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default)]
pub struct Report {
    pub teams: Vec<TeamReport>,
    pub players: Vec<PlayerReport>,
    pub points: Vec<PointLine>,
    pub insights: Vec<insights::Insight>,
    pub members: Vec<Member>,
    /// Rallies counted, and how many of them have a winner worth checking.
    pub rallies: u32,
    pub doubtful: u32,
    /// Touches counted, and how many have nobody's name against them.
    pub touches: u32,
    pub unattributed: u32,
    /// Where defenders stood at each attack, if their places are known.
    pub defence: Vec<Stand>,
    /// How the points were won.
    pub scored: Vec<Scored>,
}

/// Every way points were won, in one order, leaving out those never seen.
fn scored(record: &Record) -> Vec<Scored> {
    use Why::{Ace, AttackError, BallError, Block, Fault, Kill, NetTouch, ServeError, Unclear};
    [Ace, Kill, Block, ServeError, AttackError, BallError, NetTouch, Fault, Unclear]
        .into_iter()
        .map(|why| {
            let mut out = Scored {
                why,
                clips: [Vec::new(), Vec::new()],
                guessed: [0, 0],
            };
            for (i, r) in record.rallies.iter().enumerate() {
                if r.why == why && (1..=2).contains(&r.won) {
                    let team = usize::from(r.won - 1);
                    out.clips[team].push(record.whole(i));
                    out.guessed[team] += u32::from(!r.why_sure);
                }
            }
            out
        })
        .filter(|s| s.clips.iter().any(|c| !c.is_empty()))
        .collect()
}

fn serving(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Serving {
    let by_rally = record.by_rally();
    let serves: Vec<&Act> = record
        .acts
        .iter()
        .filter(|a| a.action == Action::Serve && mine(a))
        .collect();
    let share = |grade: Grade| {
        let (hit, miss): (Vec<&&Act>, Vec<&&Act>) =
            serves.iter().partition(|a| a.grade == Some(grade));
        Figure::share(
            hit.iter().map(|a| record.moment(a)).collect(),
            miss.iter().map(|a| record.moment(a)).collect(),
        )
    };
    let forced: Vec<(f32, Clip)> = serves
        .iter()
        .filter_map(|a| {
            let reply = by_rally[a.rally as usize].get(1)?;
            let pass = reply.pass.filter(|_| reply.action == Action::Reception)?;
            Some((f32::from(pass), record.moment(a)))
        })
        .collect();
    Serving {
        total: serves.len() as u32,
        aces: share(Grade::Perfect),
        errors: share(Grade::Error),
        forced: Figure::mean(&forced),
    }
}

fn attacking(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Attacking {
    let attacks: Vec<&Act> = record
        .acts
        .iter()
        .filter(|a| a.action == Action::Attack && mine(a))
        .collect();
    let share = |grade: Grade| {
        let (hit, miss): (Vec<&&Act>, Vec<&&Act>) =
            attacks.iter().partition(|a| a.grade == Some(grade));
        Figure::share(
            hit.iter().map(|a| record.moment(a)).collect(),
            miss.iter().map(|a| record.moment(a)).collect(),
        )
    };
    let values: Vec<(f32, Clip)> = attacks
        .iter()
        .map(|a| {
            let value = match a.grade {
                Some(Grade::Perfect) => 1.0,
                Some(Grade::Error | Grade::Over) => -1.0,
                _ => 0.0,
            };
            (value, record.moment(a))
        })
        .collect();
    Attacking {
        attempts: attacks.len() as u32,
        kills: share(Grade::Perfect),
        errors: share(Grade::Error),
        blocked: share(Grade::Over),
        efficiency: Figure::mean(&values),
    }
}

fn passing(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Figure {
    let values: Vec<(f32, Clip)> = record
        .acts
        .iter()
        .filter(|a| a.action == Action::Reception && mine(a))
        .filter_map(|a| Some((f32::from(a.pass?), record.moment(a))))
        .collect();
    Figure::mean(&values)
}

/// Digs kept in play, of those made.
fn digging(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Figure {
    let (kept, lost): (Vec<&Act>, Vec<&Act>) = record
        .acts
        .iter()
        .filter(|a| a.action == Action::Dig && a.grade.is_some() && mine(a))
        .partition(|a| a.grade != Some(Grade::Error));
    Figure::share(
        kept.iter().map(|a| record.moment(a)).collect(),
        lost.iter().map(|a| record.moment(a)).collect(),
    )
}

fn block_points(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Figure {
    Figure::tally(
        record
            .acts
            .iter()
            .filter(|a| a.action == Action::Block && a.grade == Some(Grade::Perfect) && mine(a))
            .map(|a| record.moment(a))
            .collect(),
    )
}

const KINDS: [Action; 7] = [
    Action::Serve,
    Action::Reception,
    Action::Set,
    Action::Attack,
    Action::Block,
    Action::Dig,
    Action::FreeBall,
];

/// The rallies with a touch picked out.
fn rallies_of(record: &Record, mine: &dyn Fn(&Act) -> bool) -> BTreeSet<usize> {
    record
        .acts
        .iter()
        .filter(|a| mine(a))
        .map(|a| a.rally as usize)
        .collect()
}

/// Each kind of touch picked out, and how `team` did in the rallies with it.
fn doing(record: &Record, team: u8, mine: &dyn Fn(&Act) -> bool) -> Vec<Doing> {
    KINDS
        .into_iter()
        .filter_map(|action| {
            let of = |a: &Act| a.action == action && mine(a);
            let touches: Vec<Clip> = record
                .acts
                .iter()
                .filter(|a| of(a))
                .map(|a| record.moment(a))
                .collect();
            if touches.is_empty() {
                return None;
            }
            let rallies = rallies_of(record, &of);
            Some(Doing {
                action,
                touches: Figure::tally(touches),
                won: won_of(record, team, &|i| rallies.contains(&i)),
            })
        })
        .collect()
}

/// Points won directly by a touch: aces, kills and blocks.
fn won_directly(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Figure {
    Figure::tally(
        record
            .acts
            .iter()
            .filter(|a| {
                mine(a)
                    && a.grade == Some(Grade::Perfect)
                    && matches!(a.action, Action::Serve | Action::Attack | Action::Block)
            })
            .map(|a| record.moment(a))
            .collect(),
    )
}

/// Points a touch gave away: errors of any kind, and attacks blocked back.
fn given_away(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Figure {
    Figure::tally(
        record
            .acts
            .iter()
            .filter(|a| {
                mine(a)
                    && (a.grade == Some(Grade::Error)
                        || (a.action == Action::Attack && a.grade == Some(Grade::Over)))
            })
            .map(|a| record.moment(a))
            .collect(),
    )
}

/// Rallies of those picked out that `team` won, and lost.
fn won_of(record: &Record, team: u8, pick: &dyn Fn(usize) -> bool) -> Figure {
    let (won, lost): (Vec<usize>, Vec<usize>) = (0..record.rallies.len())
        .filter(|&i| record.rallies[i].won != 0 && pick(i))
        .partition(|&i| record.rallies[i].won == team);
    Figure::share(
        won.into_iter().map(|i| record.whole(i)).collect(),
        lost.into_iter().map(|i| record.whole(i)).collect(),
    )
}

fn team_report(record: &Record, team: u8, usual: &[Option<f32>; 4]) -> TeamReport {
    let by_rally = record.by_rally();
    let mine = |a: &Act| a.team == team;
    let receiving = |i: usize| {
        let r = &record.rallies[i];
        r.served != 0 && r.served != team
    };
    let serving_rally = |i: usize| record.rallies[i].served == team;
    // The receiving team's pass in a rally, if it received one.
    let pass_of = |i: usize| {
        by_rally[i]
            .get(1)
            .filter(|a| a.action == Action::Reception && a.team == team)
            .and_then(|a| a.pass)
    };
    let first_ball: (Vec<usize>, Vec<usize>) = (0..record.rallies.len())
        .filter(|&i| receiving(i) && by_rally[i].get(1).is_some_and(|a| a.team == team))
        .partition(|&i| {
            by_rally[i]
                .iter()
                .find(|a| a.action == Action::Attack && a.team == team)
                .is_some_and(|a| a.grade == Some(Grade::Perfect))
        });
    let mut passes = Vec::new();
    for rating in 0..4u8 {
        passes.push(Figure::tally(
            record
                .acts
                .iter()
                .filter(|a| {
                    a.action == Action::Reception && a.team == team && a.pass == Some(rating)
                })
                .map(|a| record.moment(a))
                .collect(),
        ));
    }
    let by_pass: Vec<PassLine> = (0..4u8)
        .map(|rating| PassLine {
            rating,
            side_out: won_of(record, team, &|i| {
                receiving(i) && pass_of(i) == Some(rating)
            }),
            usual: usual[usize::from(rating)],
        })
        .collect();
    let made: u32 = by_pass.iter().map(|l| l.side_out.of).sum();
    let expected_side_out = (made > 0).then(|| {
        by_pass
            .iter()
            .map(|l| l.side_out.of as f32 / made as f32 * l.usual.unwrap_or(0.0))
            .sum()
    });
    let rotations = (1..=6u8)
        .map(|rotation| {
            let at = |i: usize| {
                record.rallies[i].rotation[usize::from(team.saturating_sub(1)).min(1)] == rotation
            };
            RotationLine {
                rotation,
                side_out: won_of(record, team, &|i| receiving(i) && at(i)),
                break_point: won_of(record, team, &|i| serving_rally(i) && at(i)),
            }
        })
        .collect();
    let mut setting = Vec::new();
    for acts in &by_rally {
        for pair in acts.windows(2) {
            let (set, attack) = (pair[0], pair[1]);
            if set.team == team
                && set.action == Action::Set
                && attack.team == team
                && attack.action == Action::Attack
            {
                let r = &record.rallies[set.rally as usize];
                setting.push(SetChoice {
                    rotation: r.rotation[usize::from(team.saturating_sub(1)).min(1)],
                    pass: set.pass,
                    setter: set.player,
                    attacker: attack.player,
                    result: attack.grade,
                    clip: record.moment(attack),
                });
            }
        }
    }
    let paths = |action: Action| -> Vec<Path> {
        record
            .acts
            .iter()
            .filter(|a| a.team == team && a.action == action)
            .filter_map(|a| {
                let reply = by_rally[a.rally as usize].get(a.n as usize + 1);
                Some(Path {
                    from: a.from,
                    to: a.to?,
                    result: a.grade,
                    pass: reply
                        .filter(|r| r.action == Action::Reception)
                        .and_then(|r| r.pass),
                    player: a.player,
                    clip: record.moment(a),
                })
            })
            .collect()
    };
    let blocks = block_points(record, &mine);
    let sets_played = {
        let mut seen: Vec<(i64, u32)> = record.rallies.iter().map(|r| (r.game, r.set)).collect();
        seen.sort_unstable();
        seen.dedup();
        seen.len()
    };
    TeamReport {
        team,
        points: won_of(record, team, &|_| true),
        side_out: won_of(record, team, &receiving),
        first_ball: Figure::share(
            first_ball.0.into_iter().map(|i| record.whole(i)).collect(),
            first_ball.1.into_iter().map(|i| record.whole(i)).collect(),
        ),
        break_point: won_of(record, team, &serving_rally),
        serving: serving(record, &mine),
        pass: passing(record, &mine),
        passes,
        attacking: attacking(record, &mine),
        blocks_per_set: (sets_played > 0).then(|| blocks.count as f32 / sets_played as f32),
        block_points: blocks,
        digs: digging(record, &mine),
        expected_side_out,
        by_pass,
        rotations,
        setting,
        attacks: paths(Action::Attack),
        serves: paths(Action::Serve),
        doing: doing(record, team, &mine),
        scored: won_directly(record, &mine),
        gave: given_away(record, &mine),
        ratings: ratings(record, &mine),
        tips: tips(record, &mine),
        spots: record
            .acts
            .iter()
            .filter(|a| a.team == team && matches!(a.action, Action::Reception | Action::Dig))
            .filter_map(|a| {
                Some(PlayedAt {
                    action: a.action,
                    player: a.player,
                    at: a.from?,
                    grade: a.grade,
                    pass: a.pass,
                    clip: record.moment(a),
                })
            })
            .collect(),
        lengths: [("1 or 2 touches", 1, 2), ("3 to 5 touches", 3, 5), ("6 or more", 6, usize::MAX)]
            .into_iter()
            .map(|(label, least, most)| LengthLine {
                label: label.into(),
                won: won_of(record, team, &|i| (least..=most).contains(&by_rally[i].len())),
            })
            .collect(),
    }
}

/// Side-out after each pass rating, over every team.
fn usual_side_out(record: &Record) -> [Option<f32>; 4] {
    let mut won = [0u32; 4];
    let mut of = [0u32; 4];
    for acts in record.by_rally() {
        let Some(a) = acts.get(1).filter(|a| a.action == Action::Reception) else {
            continue;
        };
        let winner = record.rallies[a.rally as usize].won;
        let (Some(pass), true) = (a.pass, winner != 0) else {
            continue;
        };
        of[usize::from(pass)] += 1;
        won[usize::from(pass)] += u32::from(winner == a.team);
    }
    std::array::from_fn(|i| (of[i] > 0).then(|| won[i] as f32 / of[i] as f32))
}

/// What a moment in a rally looks like to whoever has the next touch: the kind
/// of touch coming, and the pass behind it.
type State = (u8, u8);

fn state(next: &Act) -> State {
    (next.action as u8, next.pass.unwrap_or(4))
}

/// Sets how much each touch changed its team's chance of winning the rally.
/// The chance at any moment is how often, over the whole record, the team about
/// to play such a ball went on to win.
pub(crate) fn add_points(record: &mut Record) {
    // Wins and visits for each state, seen from whoever plays next.
    let mut seen: HashMap<State, (f32, f32)> = HashMap::new();
    let by_rally: BTreeMap<u32, Vec<usize>> =
        record
            .acts
            .iter()
            .enumerate()
            .fold(BTreeMap::new(), |mut map, (i, a)| {
                map.entry(a.rally).or_default().push(i);
                map
            });
    for (&rally, acts) in &by_rally {
        let winner = record.rallies[rally as usize].won;
        for &i in acts {
            let a = &record.acts[i];
            if winner == 0 || a.team == 0 {
                continue;
            }
            let entry = seen.entry(state(a)).or_default();
            entry.0 += f32::from(u8::from(winner == a.team));
            entry.1 += 1.0;
        }
    }
    // Pulled towards even while there is little to go on.
    let chance = |s: State| {
        let (won, of) = seen.get(&s).copied().unwrap_or_default();
        (won + 2.0) / (of + 4.0)
    };
    for (&rally, acts) in &by_rally {
        let winner = record.rallies[rally as usize].won;
        for (k, &i) in acts.iter().enumerate() {
            let team = record.acts[i].team;
            if winner == 0 || team == 0 {
                continue;
            }
            let before = chance(state(&record.acts[i]));
            let after = match acts.get(k + 1) {
                Some(&j) => {
                    let next = &record.acts[j];
                    if next.team == 0 {
                        continue;
                    }
                    let c = chance(state(next));
                    if next.team == team { c } else { 1.0 - c }
                }
                // A last touch that was graded as ending it gets the result;
                // otherwise what followed wasn't seen.
                None if record.acts[i].grade.is_some() => f32::from(u8::from(winner == team)),
                None => continue,
            };
            record.acts[i].points_added = Some(after - before);
        }
    }
}

/// Team 1's chance of winning a set from `score`, with `serving` to serve, when
/// each team wins a receiving rally with probability `side_out`.
pub fn set_chance(score: [u32; 2], serving: u8, side_out: [f32; 2], target: u32) -> f32 {
    fn go(
        a: u32,
        b: u32,
        serving: u8,
        p: [f32; 2],
        target: u32,
        seen: &mut HashMap<(u32, u32, u8), f32>,
    ) -> f32 {
        if a >= target && a >= b + 2 {
            return 1.0;
        }
        if b >= target && b >= a + 2 {
            return 0.0;
        }
        // Level near the end, the set goes to whoever wins two in a row, so the
        // score can be taken back down.
        if a >= target && b >= target {
            return go(a - 1, b - 1, serving, p, target, seen);
        }
        if a == b && a + 1 >= target {
            // From level: each pair of rallies settles it or returns to level.
            let receive_1 = p[0];
            let receive_2 = p[1];
            // Chance team 1 wins the next rally, by who serves.
            let next = |s: u8| if s == 1 { 1.0 - receive_2 } else { receive_1 };
            let (x, y) = (next(1), next(2));
            // w1, w2: team 1's chance from level with team 1 or 2 serving.
            // After two wins it is over; a split returns to level with the
            // winner of the second rally serving.
            let mut w = [0.5f32; 2];
            for _ in 0..200 {
                let from = |first: f32, w: [f32; 2]| {
                    first * x + first * (1.0 - x) * w[1] + (1.0 - first) * y * w[0]
                };
                w = [from(x, w), from(y, w)];
            }
            return w[usize::from(serving == 2)];
        }
        if let Some(&v) = seen.get(&(a, b, serving)) {
            return v;
        }
        let one = if serving == 1 { 1.0 - p[1] } else { p[0] };
        let v =
            one * go(a + 1, b, 1, p, target, seen) + (1.0 - one) * go(a, b + 1, 2, p, target, seen);
        seen.insert((a, b, serving), v);
        v
    }
    let p = side_out.map(|v| v.clamp(0.05, 0.95));
    go(score[0], score[1], serving, p, target, &mut HashMap::new())
}

fn point_lines(record: &Record, side_out: [f32; 2]) -> Vec<PointLine> {
    let mut before: Option<(i64, u32, f32)> = None;
    record
        .rallies
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let target = if r.set >= 5 { 15 } else { 25 };
            let chance = (r.won != 0).then(|| set_chance(r.score, r.won, side_out, target));
            let start = match before {
                Some((game, set, c)) if game == r.game && set == r.set => c,
                _ => set_chance([0, 0], if r.served == 2 { 2 } else { 1 }, side_out, target),
            };
            if let Some(c) = chance {
                before = Some((r.game, r.set, c));
            }
            PointLine {
                set: r.set,
                score: r.score,
                served: r.served,
                won: r.won,
                chance,
                swing: chance.map(|c| c - start),
                clip: record.whole(i),
            }
        })
        .collect()
}

/// Everything shown about a record. `loads` holds each player's movement, where
/// it is known.
pub fn report(record: &Record, loads: &HashMap<u32, Vec<Load>>) -> Report {
    let usual = usual_side_out(record);
    let mut team_ids: Vec<u8> = record
        .rallies
        .iter()
        .flat_map(|r| [r.served, r.won])
        .filter(|&t| t != 0)
        .collect();
    team_ids.sort_unstable();
    team_ids.dedup();
    let teams: Vec<TeamReport> = team_ids
        .iter()
        .map(|&t| team_report(record, t, &usual))
        .collect();
    let players: Vec<PlayerReport> = record
        .members
        .iter()
        .filter_map(|m| {
            let mine = |a: &Act| a.player == m.key;
            let touched: Vec<&Act> = record.acts.iter().filter(|a| mine(a)).collect();
            let load = loads.get(&m.key).cloned().unwrap_or_default();
            if touched.is_empty() && load.is_empty() {
                return None;
            }
            let added: Vec<(f32, Clip)> = touched
                .iter()
                .filter_map(|a| Some((a.points_added?, record.moment(a))))
                .collect();
            let sets = touched
                .iter()
                .filter(|a| a.action == Action::Set)
                .map(|a| record.moment(a))
                .collect();
            Some(PlayerReport {
                key: m.key,
                name: m.name.clone(),
                team: m.team,
                touches: touched.len() as u32,
                serving: serving(record, &mine),
                pass: passing(record, &mine),
                attacking: attacking(record, &mine),
                digs: digging(record, &mine),
                block_points: block_points(record, &mine),
                sets: Figure::tally(sets),
                points_added: Figure::total(&added),
                load,
                strengths: Vec::new(),
                work_on: Vec::new(),
                passes: (0..4u8)
                    .map(|rating| {
                        Figure::tally(
                            touched
                                .iter()
                                .filter(|a| a.action == Action::Reception && a.pass == Some(rating))
                                .map(|a| record.moment(a))
                                .collect(),
                        )
                    })
                    .collect(),
                involved: {
                    let rallies = rallies_of(record, &mine);
                    won_of(record, m.team, &|i| rallies.contains(&i))
                },
                doing: doing(record, m.team, &mine),
                scored: won_directly(record, &mine),
                gave: given_away(record, &mine),
                ratings: ratings(record, &mine),
                tips: tips(record, &mine),
            })
        })
        .collect();
    // One rate for both sides. With each team's own, which are known only once the
    // match is over, a set won 25-13 would be said to be won before it began.
    let received = |of: fn(&Figure) -> u32| teams.iter().map(|t| of(&t.side_out)).sum::<u32>() as f32;
    // Pulled towards a usual rate while there is little to go on.
    let side_out = (received(|f| f.count) + 6.0) / (received(|f| f.of) + 10.0);
    let mut out = Report {
        points: point_lines(record, [side_out; 2]),
        rallies: record.rallies.len() as u32,
        doubtful: record
            .rallies
            .iter()
            .filter(|r| r.won == 0 || r.sure < 0.8)
            .count() as u32,
        touches: record.acts.len() as u32,
        unattributed: record.acts.iter().filter(|a| a.player == 0).count() as u32,
        members: record.members.clone(),
        insights: Vec::new(),
        teams,
        players,
        defence: Vec::new(),
        scored: scored(record),
    };
    cards::write(&mut out);
    out.insights = insights::find(&out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::grade;
    use crate::acts::tests::{act, rally};
    use Action::{Attack, Block, Dig, Reception, Serve, Set};

    /// Who served, who won, and each touch's team, player and action.
    type Play = (u8, u8, &'static [(u8, u32, Action)]);

    /// Six rallies scored by hand. Team 1 serves first.
    ///
    /// 1. Ace by player 11.
    /// 2. 11 serves, 21 passes well, 22 sets, 23 kills: side-out for team 2.
    /// 3. 21 serves into the net.
    /// 4. 11 serves, 21 passes, 22 sets, 23 attacks, 12 blocks: point team 1.
    /// 5. 11 serves, 21 passes, 22 sets, 23 attacks into the net: point team 1.
    /// 6. 11 serves, 21 passes, 22 sets, 23 attacks, 12 digs, 13 sets, 14 kills.
    fn scored() -> Record {
        let plays: [Play; 6] = [
            (1, 1, &[(1, 11, Serve)]),
            (
                1,
                2,
                &[
                    (1, 11, Serve),
                    (2, 21, Reception),
                    (2, 22, Set),
                    (2, 23, Attack),
                ],
            ),
            (2, 1, &[(2, 21, Serve)]),
            (
                1,
                1,
                &[
                    (1, 11, Serve),
                    (2, 21, Reception),
                    (2, 22, Set),
                    (2, 23, Attack),
                    (1, 12, Block),
                ],
            ),
            (
                1,
                1,
                &[
                    (1, 11, Serve),
                    (2, 21, Reception),
                    (2, 22, Set),
                    (2, 23, Attack),
                ],
            ),
            (
                1,
                1,
                &[
                    (1, 11, Serve),
                    (2, 21, Reception),
                    (2, 22, Set),
                    (2, 23, Attack),
                    (1, 12, Dig),
                    (1, 13, Set),
                    (1, 14, Attack),
                ],
            ),
        ];
        let mut record = Record::default();
        for (n, (served, won, touches)) in plays.into_iter().enumerate() {
            record
                .rallies
                .push(rally(n as u32, served, won, touches.len()));
            for (k, &(team, player, action)) in touches.iter().enumerate() {
                record
                    .acts
                    .push(act(n as u32, k as u32, team, player, action));
            }
        }
        record.members = [11, 12, 13, 14, 21, 22, 23]
            .map(|key| Member {
                key,
                name: format!("P{key}"),
                team: if key < 20 { 1 } else { 2 },
            })
            .to_vec();
        grade(&mut record);
        add_points(&mut record);
        record
    }

    #[test]
    fn every_figure_matches_the_set_scored_by_hand() {
        let report = report(&scored(), &HashMap::new());
        let [one, two] = &report.teams[..] else {
            panic!("two teams")
        };
        let of = |f: &Figure| (f.count, f.of);
        assert_eq!(of(&one.points), (5, 6));
        // Team 1 received once (rally 3) and won it; served five and won four.
        assert_eq!(of(&one.side_out), (1, 1));
        assert_eq!(of(&one.break_point), (4, 5));
        // Team 2 received five serves and won one; it served once and lost.
        assert_eq!(of(&two.side_out), (1, 5));
        assert_eq!(of(&two.break_point), (0, 1));
        // Four serves were passed; one won on the first attack.
        assert_eq!(of(&two.first_ball), (1, 4));
        // Five serves by team 1, one an ace, none in error.
        assert_eq!(
            (
                one.serving.total,
                one.serving.aces.count,
                one.serving.errors.count
            ),
            (5, 1, 0)
        );
        assert_eq!((two.serving.total, two.serving.errors.count), (1, 1));
        // Team 2 attacked four times: one kill, one blocked, one error.
        let a = &two.attacking;
        assert_eq!(
            (a.attempts, a.kills.count, a.blocked.count, a.errors.count),
            (4, 1, 1, 1)
        );
        assert!((a.efficiency.value.unwrap() - (1.0 - 1.0 - 1.0) / 4.0).abs() < 1e-6);
        assert_eq!((one.attacking.attempts, one.attacking.kills.count), (1, 1));
        assert_eq!(one.block_points.count, 1);
        assert_eq!(of(&one.digs), (1, 1));
        // Passes were all set from 2 m off the net.
        assert_eq!(two.pass.value, Some(2.0));
        assert_eq!(two.setting.len(), 4);
        assert_eq!(report.unattributed, 0);
        // Every counted event can be played.
        assert_eq!(two.attacking.kills.clips.len(), 1);
        assert_eq!(two.side_out.clips.len() + two.side_out.rest.len(), 5);
        let player = report.players.iter().find(|p| p.key == 23).unwrap();
        assert_eq!(player.attacking.attempts, 4);
        // They won one of their four attacking rallies, and killed once.
        let attacks = player.doing.iter().find(|d| d.action == Attack).unwrap();
        assert_eq!((attacks.touches.count, of(&attacks.won)), (4, (1, 4)));
        assert_eq!((player.scored.count, player.gave.count), (1, 2));
        assert_eq!(of(&player.involved), (1, 4));
        assert_eq!(two.spots.len(), 4);
        assert_eq!(
            two.lengths.iter().map(|l| l.won.of).collect::<Vec<_>>(),
            [2, 3, 1]
        );
    }

    #[test]
    fn points_added_favour_the_touch_that_won_it() {
        let report = report(&scored(), &HashMap::new());
        let added = |key: u32| {
            report
                .players
                .iter()
                .find(|p| p.key == key)
                .unwrap()
                .points_added
                .value
                .unwrap()
        };
        assert!(added(14) > 0.0, "the kill: {}", added(14));
        assert!(added(12) > 0.0, "the block and dig: {}", added(12));
    }

    #[test]
    fn neither_team_is_ahead_before_the_first_rally() {
        let first = &report(&scored(), &HashMap::new()).points[0];
        let before = first.chance.unwrap() - first.swing.unwrap();
        assert!((before - 0.5).abs() < 0.05, "{before}");
    }

    #[test]
    fn the_chance_of_the_set_follows_the_score() {
        let even = [0.6, 0.6];
        let start = set_chance([0, 0], 1, even, 25) + set_chance([0, 0], 2, even, 25);
        assert!((start - 1.0).abs() < 0.02, "{start}");
        assert!(set_chance([24, 10], 1, even, 25) > 0.99);
        assert!(set_chance([10, 24], 1, even, 25) < 0.01);
        assert!(set_chance([20, 15], 1, even, 25) > set_chance([15, 15], 1, even, 25));
        let deuce = set_chance([30, 30], 2, even, 25);
        assert!(deuce > 0.4 && deuce < 0.8, "{deuce}");
    }
}
