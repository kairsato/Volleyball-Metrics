//! How much each player moved and jumped during rallies, from their tracked
//! boxes. All of it is estimated: nothing here has been checked against a
//! measurement.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_events::touch::Player;

use crate::{Action, Clip, Member, Rally, Record};

/// One player's movement in one set.
#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct Load {
    #[ts(type = "number")]
    pub video: i64,
    pub set: u32,
    pub jumps: u32,
    /// Mean height of those jumps in metres, if there were any.
    pub jump_m: Option<f32>,
    pub distance_m: f32,
    /// The speed only a twentieth of their movement was faster than.
    pub top_speed_mps: f32,
    /// Where the jumps were.
    pub clips: Vec<Clip>,
}

/// The height of a standing player, taken to turn a rise in the picture into
/// metres.
const PERSON_M: f32 = 1.8;
/// Nobody covers ground faster than this, so a quicker step is a mistake.
const FASTEST: f32 = 7.0;
const STEP_MS: i64 = 500;

/// The jumps in one player's boxes, in time order: when, and how high. A jump
/// lifts the feet and the head together and puts them back within a second.
/// Walking away from the camera lifts them too, but they stay up.
pub fn jumps(boxes: &[&Player]) -> Vec<(i64, f32)> {
    let mut out: Vec<(i64, f32)> = Vec::new();
    for (i, peak) in boxes.iter().enumerate() {
        let [_, top, _, bottom] = peak.bbox;
        let near = |p: &&&Player| (p.t_ms - peak.t_ms).abs() <= 600;
        // The lowest the feet and head were on each side of this moment.
        let side = |range: &[&Player]| {
            range
                .iter()
                .filter(near)
                .fold(None, |low: Option<(f32, f32)>, p| {
                    let (b, t) = (p.bbox[3], p.bbox[1]);
                    Some(low.map_or((b, t), |l| (l.0.max(b), l.1.max(t))))
                })
        };
        let (Some(before), Some(after)) = (side(&boxes[..i]), side(&boxes[i + 1..])) else {
            continue;
        };
        let tall = (before.0 - before.1).max(after.0 - after.1);
        // A box cut off by the bottom of the picture says nothing.
        if tall <= 0.0 || before.0 > 0.98 || after.0 > 0.98 {
            continue;
        }
        let feet = before.0.min(after.0) - bottom;
        let head = before.1.min(after.1) - top;
        if feet > 0.12 * tall && head > 0.6 * feet {
            let height = (feet / tall * PERSON_M).min(1.2);
            match out.last_mut() {
                // The same jump seen in its neighbouring pictures.
                Some(last) if peak.t_ms - last.0 < 800 => {
                    if height > last.1 {
                        *last = (peak.t_ms, height);
                    }
                }
                _ => out.push((peak.t_ms, height)),
            }
        }
    }
    out
}

/// A set's figures so far, and the jump heights and speeds behind them.
type Tally = (Load, Vec<f32>, Vec<f32>);

/// Each player's load by set. `players` is in time order, `key` says who each
/// tracked number is.
pub fn loads(
    rallies: &[Rally],
    players: &[Player],
    key: &HashMap<u16, u32>,
) -> HashMap<u32, Vec<Load>> {
    let mut out: HashMap<u32, BTreeMap<(i64, u32), Tally>> = HashMap::new();
    for rally in rallies {
        let from = players.partition_point(|p| p.t_ms < rally.from_ms);
        let mut by_person: BTreeMap<u32, Vec<&Player>> = BTreeMap::new();
        for p in players[from..].iter().take_while(|p| p.t_ms <= rally.to_ms) {
            if let Some(&k) = key.get(&p.person) {
                by_person.entry(k).or_default().push(p);
            }
        }
        for (k, boxes) in by_person {
            let (load, heights, speeds) = out
                .entry(k)
                .or_default()
                .entry((rally.video, rally.set))
                .or_default();
            (load.video, load.set) = (rally.video, rally.set);
            for (t, height) in jumps(&boxes) {
                load.jumps += 1;
                heights.push(height);
                load.clips.push(Clip {
                    video: rally.video,
                    from_ms: (t - 1500).max(0),
                    to_ms: t + 1500,
                });
            }
            // The mean place in each half second, so that jitter adds no ground.
            let mut steps: BTreeMap<i64, ([f32; 2], f32)> = BTreeMap::new();
            for p in boxes {
                let step = steps.entry(p.t_ms / STEP_MS).or_default();
                step.0 = [step.0[0] + p.at[0], step.0[1] + p.at[1]];
                step.1 += 1.0;
            }
            let mut before: Option<(i64, [f32; 2])> = None;
            for (step, (sum, n)) in steps {
                let at = [sum[0] / n, sum[1] / n];
                if let Some((had, was)) = before
                    && step == had + 1
                {
                    let moved = (at[0] - was[0]).hypot(at[1] - was[1]);
                    let speed = moved / (STEP_MS as f32 / 1000.0);
                    if speed <= FASTEST {
                        load.distance_m += moved;
                        speeds.push(speed);
                    }
                }
                before = Some((step, at));
            }
        }
    }
    out.into_iter()
        .map(|(k, sets)| {
            let lines = sets
                .into_values()
                .map(|(mut load, heights, mut speeds)| {
                    load.jump_m = (!heights.is_empty())
                        .then(|| heights.iter().sum::<f32>() / heights.len() as f32);
                    speeds.sort_by(f32::total_cmp);
                    load.top_speed_mps = speeds
                        .get((speeds.len().saturating_sub(1) * 95) / 100)
                        .copied()
                        .unwrap_or(0.0);
                    load
                })
                .collect();
            (k, lines)
        })
        .collect()
}

/// One player's movement through a match in several videos, with a set that goes on
/// from one to the next made one again.
pub fn by_set(lines: Vec<Load>) -> Vec<Load> {
    let mut out: Vec<Load> = Vec::new();
    for line in lines {
        let Some(had) = out.iter_mut().find(|l| l.set == line.set) else {
            out.push(line);
            continue;
        };
        had.jump_m = match (had.jump_m, line.jump_m) {
            (Some(a), Some(b)) => Some((a * had.jumps as f32 + b * line.jumps as f32) / (had.jumps + line.jumps).max(1) as f32),
            (a, b) => a.or(b),
        };
        had.jumps += line.jumps;
        had.distance_m += line.distance_m;
        had.top_speed_mps = had.top_speed_mps.max(line.top_speed_mps);
        had.clips.extend(line.clips);
    }
    out
}

/// Where one player stood as the other team attacked.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Stand {
    /// The defending team.
    pub team: u8,
    pub player: u32,
    /// Metres across and along the court.
    pub at: [f32; 2],
    pub clip: Clip,
}

/// How near in time a sighting must be to stand for the moment of an attack.
const SEEN_MS: i64 = 150;

/// The defenders' places at every attack. `players` is one video's, in time
/// order.
pub fn defence(record: &Record, players: &[Player], key: &HashMap<u16, &Member>) -> Vec<Stand> {
    let mut out = Vec::new();
    for act in &record.acts {
        if act.action != Action::Attack || act.team == 0 {
            continue;
        }
        let from = players.partition_point(|p| p.t_ms < act.t_ms - SEEN_MS);
        // Each defender's sighting nearest the moment.
        let mut near: BTreeMap<u32, (i64, &Member, [f32; 2])> = BTreeMap::new();
        for p in players[from..]
            .iter()
            .take_while(|p| p.t_ms <= act.t_ms + SEEN_MS)
        {
            let Some(&member) = key.get(&p.person) else {
                continue;
            };
            if member.team == 0 || member.team == act.team {
                continue;
            }
            let off = (p.t_ms - act.t_ms).abs();
            let had = near.entry(member.key).or_insert((off, member, p.at));
            if off < had.0 {
                *had = (off, member, p.at);
            }
        }
        out.extend(near.into_values().map(|(_, member, at)| Stand {
            team: member.team,
            player: member.key,
            at,
            clip: record.moment(act),
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(rise: impl Fn(i64) -> f32) -> Vec<Player> {
        (0..40)
            .map(|i| {
                let t_ms = i * 100;
                let up = rise(t_ms);
                Player {
                    t_ms,
                    bbox: [0.4, 0.4 - up, 0.45, 0.6 - up],
                    person: 1,
                    at: [4.5, 5.0],
                }
            })
            .collect()
    }

    #[test]
    fn a_jump_comes_back_down_and_a_walk_does_not() {
        // Up a quarter of their height for 600 ms.
        let jumping = boxes(|t| {
            let s = (t - 2000) as f32 / 300.0;
            0.05 * (1.0 - s * s).max(0.0)
        });
        let found = jumps(&jumping.iter().collect::<Vec<_>>());
        assert_eq!(found.len(), 1);
        assert!((found[0].0 - 2000).abs() <= 100);
        assert!((found[0].1 - 0.45).abs() < 0.1, "{}", found[0].1);
        let walking = boxes(|t| 0.00005 * t as f32);
        assert!(jumps(&walking.iter().collect::<Vec<_>>()).is_empty());
    }
}
