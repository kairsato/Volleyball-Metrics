//! Each player's report card: up to three strengths and three things to work on,
//! each against the other players in the record. A player is only judged on what
//! they did often enough, so a libero isn't judged on kills.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Clip;
use crate::report::{Figure, PlayerReport, Report};

/// Fewer events than this say nothing about a player.
const ENOUGH: u32 = 5;

#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Note {
    pub measure: String,
    pub value: f32,
    /// The mean of the other players judged on the same measure.
    pub others: f32,
    /// How many events it rests on.
    pub from: u32,
    /// Shown as a percentage.
    pub percent: bool,
    pub clips: Vec<Clip>,
}

struct Measure {
    name: &'static str,
    percent: bool,
    /// Whether more is better.
    up: bool,
    /// The size of difference that is worth remarking on.
    notable: f32,
    of: fn(&PlayerReport) -> &Figure,
}

const MEASURES: [Measure; 6] = [
    Measure {
        name: "Attack efficiency",
        percent: false,
        up: true,
        notable: 0.10,
        of: |p| &p.attacking.efficiency,
    },
    Measure {
        name: "Pass rating",
        percent: false,
        up: true,
        notable: 0.25,
        of: |p| &p.pass,
    },
    Measure {
        name: "Aces per serve",
        percent: true,
        up: true,
        notable: 0.05,
        of: |p| &p.serving.aces,
    },
    Measure {
        name: "Serve errors per serve",
        percent: true,
        up: false,
        notable: 0.05,
        of: |p| &p.serving.errors,
    },
    Measure {
        name: "Digs kept in play",
        percent: true,
        up: true,
        notable: 0.08,
        of: |p| &p.digs,
    },
    Measure {
        name: "Pass rating forced by serve (lower is better)",
        percent: false,
        up: false,
        notable: 0.25,
        of: |p| &p.serving.forced,
    },
];

/// Fills in each player's strengths and what to work on.
pub fn write(report: &mut Report) {
    let mut notes: Vec<Vec<(f32, Note)>> = vec![Vec::new(); report.players.len()];
    for m in &MEASURES {
        let judged: Vec<(usize, f32, u32)> = report
            .players
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let f = (m.of)(p);
                (f.of >= ENOUGH).then_some((i, f.value?, f.of))
            })
            .collect();
        if judged.len() < 2 {
            continue;
        }
        let total: f32 = judged.iter().map(|j| j.1).sum();
        for &(i, value, from) in &judged {
            let others = (total - value) / (judged.len() - 1) as f32;
            // How many notable steps better than the others, weighed down when
            // it rests on few events.
            let better = (value - others) * if m.up { 1.0 } else { -1.0 };
            let score = better / m.notable * (from as f32 / (from as f32 + 5.0));
            let figure = (m.of)(&report.players[i]);
            // For an error count, the errors are what to watch.
            let clips = figure.clips.clone();
            notes[i].push((
                score,
                Note {
                    measure: m.name.to_string(),
                    value,
                    others,
                    from,
                    percent: m.percent,
                    clips,
                },
            ));
        }
    }
    for (player, mut found) in report.players.iter_mut().zip(notes) {
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        player.strengths = found
            .iter()
            .filter(|n| n.0 >= 0.5)
            .take(3)
            .map(|n| n.1.clone())
            .collect();
        player.work_on = found
            .iter()
            .rev()
            .filter(|n| n.0 <= -0.5)
            .take(3)
            .map(|n| n.1.clone())
            .collect();
    }
}
