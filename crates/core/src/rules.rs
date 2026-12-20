//! Score, sets, server and rotation, worked out from who served each rally.
//! The one rule that does most of the work: whoever serves next won the last.

use serde::{Deserialize, Serialize};

/// The numbers that differ between competitions.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rules {
    pub name: String,
    pub set_points: u32,
    pub deciding_set_points: u32,
    pub clear_by: u32,
    pub sets_to_win: u32,
    pub positions: u8,
}

impl Default for Rules {
    fn default() -> Rules {
        serde_json::from_str(include_str!("../rules/fivb-indoor.json"))
            .expect("the built-in rules are valid")
    }
}

impl Rules {
    /// The zero-based side that has taken the set, if it is over.
    fn set_winner(&self, sets: [u32; 2], score: [u32; 2]) -> Option<usize> {
        let deciding = sets.iter().all(|&n| n + 1 == self.sets_to_win);
        let target = if deciding {
            self.deciding_set_points
        } else {
            self.set_points
        };
        (score[0].max(score[1]) >= target && score[0].abs_diff(score[1]) >= self.clear_by)
            .then(|| usize::from(score[1] > score[0]))
    }

    /// Winning team (1 or 2) from the recorded set number and score after each
    /// rally. A recording can stop part way through a match.
    pub fn match_winner(&self, rallies: impl IntoIterator<Item = (u32, [u32; 2])>) -> Option<u8> {
        let mut sets = [0, 0];
        for (set, score) in rallies {
            if set != sets[0] + sets[1] + 1 {
                return None;
            }
            if let Some(side) = self.set_winner(sets, score) {
                sets[side] += 1;
                if sets[side] == self.sets_to_win {
                    return Some(side as u8 + 1);
                }
            }
        }
        None
    }
}

/// What is known about one rally.
#[derive(Clone, Copy, Debug, Default)]
pub struct Evidence {
    /// How likely it is that team 1 served: 0 to 1, or `None` if unknown.
    pub team_one_served: Option<f32>,
    /// What the user said, which outranks everything seen.
    pub served: Option<u8>,
    pub won: Option<u8>,
    /// Which team the end of the rally suggests won, for a rally with no next
    /// serve.
    pub ended_well_for: Option<u8>,
    /// The user says this stretch was not a rally.
    pub void: bool,
}

/// One rally with the score settled. Teams are 1 and 2.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Decided {
    /// 0 if nothing suggests who served.
    pub served: u8,
    pub won: u8,
    /// 0 to 1: how much to trust `won`.
    pub sure: f32,
    pub set: u32,
    /// Points after this rally.
    pub score: [u32; 2],
    /// Each team's rotation at the serve, 1 to `positions`.
    pub rotation: [u8; 2],
}

/// How sure an answer is that the user gave.
const TOLD: f32 = 1.0;

fn serving(e: &Evidence) -> Option<(u8, f32)> {
    if let Some(team) = e.served {
        return Some((team, TOLD));
    }
    let p = e.team_one_served?;
    Some(if p >= 0.5 { (1, p) } else { (2, 1.0 - p) })
}

pub fn decide(evidence: &[Evidence], rules: &Rules) -> Vec<Decided> {
    let live: Vec<usize> = (0..evidence.len()).filter(|&i| !evidence[i].void).collect();
    // Who won each live rally, and who served it.
    let mut won: Vec<(u8, f32)> = Vec::with_capacity(live.len());
    for (n, &i) in live.iter().enumerate() {
        let next = live.get(n + 1).and_then(|&j| serving(&evidence[j]));
        let answer = match (evidence[i].won, next, evidence[i].ended_well_for) {
            (Some(team), _, _) => (team, TOLD),
            (None, Some(next), _) => next,
            (None, None, Some(team)) => (team, 0.4),
            (None, None, None) => (0, 0.0),
        };
        won.push(answer);
    }
    let mut served: Vec<u8> = live
        .iter()
        .map(|&i| serving(&evidence[i]).map_or(0, |s| s.0))
        .collect();
    // The winner serves next, so a winner the user gave settles the next serve.
    for n in 1..live.len() {
        if evidence[live[n]].served.is_none() && won[n - 1].0 != 0 {
            served[n] = won[n - 1].0;
        }
    }

    let mut out = vec![
        Decided {
            served: 0,
            won: 0,
            sure: 0.0,
            set: 1,
            score: [0, 0],
            rotation: [1, 1],
        };
        evidence.len()
    ];
    let mut set = 1u32;
    let mut score = [0u32; 2];
    let mut sets = [0u32; 2];
    let mut rotation = [1u8; 2];
    let mut n = 0;
    for i in 0..evidence.len() {
        if evidence[i].void {
            out[i] = Decided {
                set,
                score,
                rotation,
                ..out[i]
            };
            continue;
        }
        let (winner, sure) = won[n];
        let server = served[n];
        n += 1;
        let at_serve = rotation;
        if winner != 0 {
            let w = usize::from(winner - 1);
            score[w] += 1;
            // The receiving team rotates when it wins the right to serve.
            if server != 0 && server != winner {
                rotation[w] = rotation[w] % rules.positions + 1;
            }
        }
        out[i] = Decided {
            served: server,
            won: winner,
            sure,
            set,
            score,
            rotation: at_serve,
        };
        if let Some(side) = rules.set_winner(sets, score) {
            sets[side] += 1;
            set += 1;
            score = [0, 0];
            rotation = [1, 1];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::Rng;

    #[test]
    fn match_result_needs_enough_complete_sets() {
        let rules = Rules::default();
        let mut scores = vec![(1, [25, 10]), (2, [22, 25]), (3, [25, 21]), (4, [25, 24])];
        assert_eq!(rules.match_winner(scores.iter().copied()), None);
        assert_eq!(
            rules.match_winner(scores.iter().copied().chain([(4, [26, 24])])),
            Some(1)
        );
        scores.extend([(4, [25, 27]), (5, [14, 15])]);
        assert_eq!(rules.match_winner(scores.iter().copied()), None);
        scores.push((5, [14, 16]));
        assert_eq!(rules.match_winner(scores), Some(2));
        assert_eq!(
            rules.match_winner([(1, [25, 20]), (3, [25, 20]), (4, [25, 20])]),
            None
        );
    }

    /// Plays generated rallies by the rules and records what a perfect watcher
    /// would see.
    fn play(rallies: usize, seed: u64) -> (Vec<Evidence>, Vec<u8>) {
        let mut rng = Rng::new(seed);
        let mut server = 1u8;
        let (mut seen, mut winners) = (Vec::new(), Vec::new());
        for _ in 0..rallies {
            let winner = if rng.unit() < 0.5 { 1 } else { 2 };
            seen.push(Evidence {
                team_one_served: Some(if server == 1 { 0.9 } else { 0.1 }),
                ended_well_for: Some(winner),
                ..Evidence::default()
            });
            winners.push(winner);
            server = winner;
        }
        (seen, winners)
    }

    #[test]
    fn a_perfect_view_gives_the_right_score() {
        let (seen, winners) = play(120, 3);
        let decided = decide(&seen, &Rules::default());
        for (d, w) in decided.iter().zip(&winners) {
            assert_eq!(d.won, *w);
        }
        // Sets end at 25 with two clear, and the score starts again.
        let ends: Vec<[u32; 2]> = decided
            .windows(2)
            .filter(|p| p[1].set != p[0].set)
            .map(|p| p[0].score)
            .collect();
        assert!(!ends.is_empty());
        for [a, b] in ends {
            assert!(a.max(b) >= 25 && a.abs_diff(b) >= 2, "{a}-{b}");
        }
    }

    #[test]
    fn a_team_rotates_when_it_wins_the_serve_back() {
        let seen: Vec<Evidence> = [1, 1, 2, 2, 1]
            .iter()
            .map(|&s| Evidence {
                served: Some(s),
                ..Evidence::default()
            })
            .collect();
        let decided = decide(&seen, &Rules::default());
        let rotations: Vec<[u8; 2]> = decided.iter().map(|d| d.rotation).collect();
        assert_eq!(rotations, [[1, 1], [1, 1], [1, 2], [1, 2], [2, 2]]);
    }

    #[test]
    fn what_the_user_says_outranks_what_was_seen() {
        let (mut seen, _) = play(10, 5);
        seen[3].won = Some(2);
        seen[6].void = true;
        let decided = decide(&seen, &Rules::default());
        assert_eq!((decided[3].won, decided[3].sure), (2, 1.0));
        assert_eq!(decided[4].served, 2);
        let played = decided[9].score[0] + decided[9].score[1];
        assert_eq!(played, 9, "a stretch that wasn't a rally scores nothing");
    }

    #[test]
    fn with_nothing_to_go_on_nobody_is_given_the_point() {
        let decided = decide(&[Evidence::default(); 3], &Rules::default());
        assert!(decided.iter().all(|d| d.won == 0 && d.score == [0, 0]));
    }
}
