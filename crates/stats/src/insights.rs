//! Findings written from the statistics, ranked by the points at stake. Each
//! states what was found, against what, and from how many events. Nothing is said
//! about samples too small to carry it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::report::{Figure, Report, TeamReport};
use crate::{Clip, Grade};

/// Fewer events than this carry no finding.
const ENOUGH: u32 = 8;
/// A difference in a rate smaller than this is not worth saying.
const NOTABLE: f32 = 0.12;

#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Insight {
    pub team: u8,
    pub text: String,
    /// Points won or lost against the comparison, roughly.
    pub points: f32,
    pub clips: Vec<Clip>,
}

fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

/// A rate with its sample and likely range.
fn said(f: &Figure) -> String {
    format!(
        "{} ({} of {}, likely {} to {})",
        percent(f.value.unwrap_or(0.0)),
        f.count,
        f.of,
        percent(f.low.unwrap_or(0.0)),
        percent(f.high.unwrap_or(1.0)),
    )
}

/// Each rotation against the rest of them.
fn rotations(team: &TeamReport, out: &mut Vec<Insight>) {
    for (label, pick) in [("sides out", true), ("wins on serve", false)] {
        let of = |i: usize| {
            let l = &team.rotations[i];
            if pick { &l.side_out } else { &l.break_point }
        };
        let won: u32 = (0..team.rotations.len()).map(|i| of(i).count).sum();
        let all: u32 = (0..team.rotations.len()).map(|i| of(i).of).sum();
        for i in 0..team.rotations.len() {
            let f = of(i);
            let rest = all - f.of;
            if f.of < ENOUGH || rest < ENOUGH {
                continue;
            }
            let other = (won - f.count) as f32 / rest as f32;
            let gap = f.value.unwrap_or(0.0) - other;
            if gap.abs() < NOTABLE {
                continue;
            }
            out.push(Insight {
                team: team.team,
                text: format!(
                    "Rotation {} {label} at {}, against {} in the other rotations.",
                    team.rotations[i].rotation,
                    said(f),
                    percent(other),
                ),
                points: gap.abs() * f.of as f32,
                clips: if gap < 0.0 {
                    f.rest.clone()
                } else {
                    f.clips.clone()
                },
            });
        }
    }
}

fn passing(team: &TeamReport, out: &mut Vec<Insight>) {
    let line = |ratings: &[usize]| {
        let lines = ratings.iter().map(|&r| &team.by_pass[r].side_out);
        let clips: Vec<Clip> = lines.clone().flat_map(|f| f.clips.clone()).collect();
        let rest: Vec<Clip> = lines.flat_map(|f| f.rest.clone()).collect();
        Figure::share(clips, rest)
    };
    let (good, poor) = (line(&[2, 3]), line(&[0, 1]));
    if good.of < ENOUGH || poor.of < ENOUGH {
        return;
    }
    let gap = good.value.unwrap_or(0.0) - poor.value.unwrap_or(0.0);
    if gap < NOTABLE {
        return;
    }
    out.push(Insight {
        team: team.team,
        text: format!(
            "Passing decides side-out: {} after a pass rated 2 or 3, against {} after 0 or 1.",
            said(&good),
            percent(poor.value.unwrap_or(0.0)),
        ),
        points: gap * poor.of as f32,
        clips: poor.rest,
    });
}

fn attackers(report: &Report, team: &TeamReport, out: &mut Vec<Insight>) {
    let attempts = team.attacking.attempts;
    let all = team.attacking.efficiency.value.unwrap_or(0.0);
    for p in report.players.iter().filter(|p| p.team == team.team) {
        let mine = &p.attacking;
        if mine.attempts < ENOUGH || attempts - mine.attempts < ENOUGH {
            continue;
        }
        let value = mine.efficiency.value.unwrap_or(0.0);
        let others = (all * attempts as f32 - value * mine.attempts as f32)
            / (attempts - mine.attempts) as f32;
        let gap = value - others;
        if gap.abs() < NOTABLE {
            continue;
        }
        out.push(Insight {
            team: team.team,
            text: format!(
                "{} attacks at an efficiency of {value:+.2} on {} attempts ({} {}), against {others:+.2} for the rest of the team.",
                p.name,
                mine.attempts,
                mine.kills.count,
                if mine.kills.count == 1 { "kill" } else { "kills" },
            ),
            points: gap.abs() * mine.attempts as f32,
            clips: mine.efficiency.clips.clone(),
        });
    }
}

fn setting(report: &Report, team: &TeamReport, out: &mut Vec<Insight>) {
    let known: Vec<_> = team.setting.iter().filter(|s| s.attacker != 0).collect();
    if (known.len() as u32) < ENOUGH + 2 {
        return;
    }
    let mut to: std::collections::BTreeMap<u32, Vec<Clip>> = Default::default();
    for s in &known {
        to.entry(s.attacker).or_default().push(s.clip);
    }
    let Some((&most, clips)) = to.iter().max_by_key(|(_, c)| c.len()) else {
        return;
    };
    let share = clips.len() as f32 / known.len() as f32;
    if share < 0.45 {
        return;
    }
    let name = report
        .members
        .iter()
        .find(|m| m.key == most)
        .map_or("one attacker", |m| m.name.as_str());
    let kills = known
        .iter()
        .filter(|s| s.attacker == most && s.result == Some(Grade::Perfect))
        .count();
    out.push(Insight {
        team: team.team,
        text: format!(
            "{} of sets go to {name} ({} of {}), who killed {kills} of them.",
            percent(share),
            clips.len(),
            known.len(),
        ),
        points: (share - 0.33) * known.len() as f32 * 0.5,
        clips: clips.clone(),
    });
}

fn serving(team: &TeamReport, out: &mut Vec<Insight>) {
    let s = &team.serving;
    if s.total < ENOUGH || s.errors.count <= s.aces.count + 2 {
        return;
    }
    out.push(Insight {
        team: team.team,
        text: format!(
            "Serving gave away more than it took: {} errors against {} aces in {} serves.",
            s.errors.count, s.aces.count, s.total,
        ),
        points: (s.errors.count - s.aces.count) as f32,
        clips: s.errors.clips.clone(),
    });
}

/// The findings, the ones with most at stake first.
pub fn find(report: &Report) -> Vec<Insight> {
    let mut out = Vec::new();
    for team in &report.teams {
        rotations(team, &mut out);
        passing(team, &mut out);
        attackers(report, team, &mut out);
        setting(report, team, &mut out);
        serving(team, &mut out);
    }
    out.sort_by(|a, b| b.points.total_cmp(&a.points));
    out
}
