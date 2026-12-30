//! Score, sets, server and rotation, worked out from who served each rally.
//! The one rule that does most of the work: whoever serves next won the last.

use std::collections::HashMap;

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

    /// Adds a point to a match, unless it is over. One in several videos may be a
    /// row of games to time, which goes on however many sets were won.
    fn point(&self, (mut sets, mut score): Tally, side: usize, goes_on: bool) -> Tally {
        if !goes_on && sets.iter().any(|&n| n >= self.sets_to_win) {
            return (sets, score);
        }
        score[side] += 1;
        if let Some(took) = self.set_winner(sets, score) {
            sets[took] += 1;
            score = [0, 0];
        }
        (sets, score)
    }

    /// Who was ahead when the recording ended, from who won each rally and how
    /// sure that is. Games are often played to time, so no set has to be over.
    pub fn standing(&self, rallies: &[(u8, f32)]) -> Standing {
        self.standing_over(&[(true, rallies)])
    }

    /// The same over a match in several videos, each with whether the score goes
    /// on from the one before. Where it doesn't, whoever was ahead took the set
    /// that was being played. That is a set played to time, and then so is the
    /// last one.
    pub fn standing_over(&self, parts: &[(bool, &[(u8, f32)])]) -> Standing {
        let mut out = Standing::default();
        let goes_on = parts.len() > 1;
        let mut to_time = false;
        let mut now = Tally::default();
        // How likely each score is, as any rally may have gone the other way.
        let mut likely: HashMap<Tally, f64> = HashMap::from([(now, 1.0)]);
        let close = |likely: HashMap<Tally, f64>| {
            let mut then = HashMap::with_capacity(likely.len());
            for (tally, p) in likely {
                *then.entry(closed(tally)).or_default() += p;
            }
            then
        };
        for (i, &(carries_on, rallies)) in parts.iter().enumerate() {
            if i > 0 && !carries_on {
                to_time |= now.1 != [0, 0];
                now = closed(now);
                likely = close(likely);
            }
            for &(won, sure) in rallies.iter().filter(|r| r.0 == 1 || r.0 == 2) {
                let side = usize::from(won - 1);
                let next = self.point(now, side, goes_on);
                if next != now {
                    if now.1 == [0, 0] {
                        out.sets.push([0, 0]);
                    }
                    if let Some(set) = out.sets.last_mut() {
                        set[side] += 1;
                    }
                }
                now = next;
                let right = if sure >= TOLD { 1.0 } else { f64::from(sure.min(RIGHT)) };
                let mut then = HashMap::with_capacity(likely.len() * 2);
                for (tally, p) in likely {
                    for (side, p) in [(side, p * right), (1 - side, p * (1.0 - right))] {
                        if p > 1e-9 {
                            *then.entry(self.point(tally, side, goes_on)).or_default() += p;
                        }
                    }
                }
                likely = then;
            }
        }
        if to_time {
            now = closed(now);
            likely = close(likely);
        }
        out.winner = ahead(now);
        let same: f64 = likely.iter().filter(|(t, _)| ahead(**t) == out.winner).map(|(_, p)| p).sum();
        out.sure = out.winner.is_some() && same >= SURE;
        // Level in sets played to time: the points decide, which are close then.
        if out.winner.is_none() && to_time {
            let points = out.sets.iter().fold([0, 0], |t, s| [t[0] + s[0], t[1] + s[1]]);
            out.winner = ahead(([0, 0], points));
        }
        out
    }
}

/// A set that stops where it is: whoever is ahead has it, and nobody if level.
fn closed((mut sets, score): Tally) -> Tally {
    if let Some(team) = ahead(([0, 0], score)) {
        sets[usize::from(team) - 1] += 1;
    }
    (sets, [0, 0])
}

/// Counts sets, points and rotations, rally by rally.
#[derive(Clone, Debug)]
pub struct Count<'a> {
    rules: &'a Rules,
    pub set: u32,
    pub score: [u32; 2],
    pub rotation: [u8; 2],
    sets: [u32; 2],
}

impl<'a> Count<'a> {
    pub fn new(rules: &'a Rules) -> Count<'a> {
        Count { rules, set: 1, score: [0, 0], rotation: [1, 1], sets: [0, 0] }
    }

    /// Adds a rally that `served` served and `won` won, each 1, 2 or 0 if that
    /// isn't known. Returns its set, the points after it and the rotations at its
    /// serve.
    pub fn rally(&mut self, served: u8, won: u8) -> (u32, [u32; 2], [u8; 2]) {
        let at_serve = self.rotation;
        if won != 0 {
            let w = usize::from(won - 1);
            self.score[w] += 1;
            // The receiving team rotates when it wins the right to serve.
            if served != 0 && served != won {
                self.rotation[w] = self.rotation[w] % self.rules.positions + 1;
            }
        }
        let out = (self.set, self.score, at_serve);
        if let Some(side) = self.rules.set_winner(self.sets, self.score) {
            self.sets[side] += 1;
            self.next_set();
        }
        out
    }

    /// Starts a new set where another video does, unless one is just starting.
    pub fn new_set(&mut self) {
        if self.score != [0, 0] {
            (self.sets, _) = closed((self.sets, self.score));
            self.next_set();
        }
    }

    fn next_set(&mut self) {
        self.set += 1;
        self.score = [0, 0];
        self.rotation = [1, 1];
    }
}

/// Sets, and points in the set being played.
type Tally = ([u32; 2], [u32; 2]);

/// The team (1 or 2) ahead in sets, or if level in points.
fn ahead((sets, score): Tally) -> Option<u8> {
    match sets[0].cmp(&sets[1]).then(score[0].cmp(&score[1])) {
        std::cmp::Ordering::Greater => Some(1),
        std::cmp::Ordering::Less => Some(2),
        std::cmp::Ordering::Equal => None,
    }
}

/// Winners read from the picture were right this often on the one match with a
/// scoreboard to hold them against (26 of 29), whatever they said of themselves.
const RIGHT: f32 = 0.9;
/// How likely it has to be that a team won for it to be said outright.
const SURE: f64 = 0.9;

/// How a match stood when its recording ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standing {
    /// Points in each set, the last of which may not be over.
    pub sets: Vec<[u32; 2]>,
    /// Team 1 or 2, or `None` if they were level.
    pub winner: Option<u8>,
    /// Whether a few points counted wrongly would leave the same winner.
    pub sure: bool,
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
    let mut count = Count::new(rules);
    let mut n = 0;
    for i in 0..evidence.len() {
        if evidence[i].void {
            out[i] = Decided { set: count.set, score: count.score, rotation: count.rotation, ..out[i] };
            continue;
        }
        let (winner, sure) = won[n];
        let server = served[n];
        n += 1;
        let (set, score, rotation) = count.rally(server, winner);
        out[i] = Decided { served: server, won: winner, sure, set, score, rotation };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::Rng;

    /// Rallies giving this many points to each team, a set at a time, the loser's first.
    fn sets(scores: &[[u32; 2]], sure: f32) -> Vec<(u8, f32)> {
        let mut out = Vec::new();
        for s in scores {
            let (low, high) = if s[0] < s[1] { (0, 1) } else { (1, 0) };
            out.extend((0..s[low]).map(|_| (low as u8 + 1, sure)));
            out.extend((0..s[high]).map(|_| (high as u8 + 1, sure)));
        }
        out
    }

    #[test]
    fn whoever_is_ahead_when_the_recording_ends_has_won() {
        let rules = Rules::default();
        let of = |scores: &[[u32; 2]]| rules.standing(&sets(scores, 0.99));
        // A game to time, well ahead and barely ahead.
        assert_eq!(of(&[[22, 13]]), Standing { sets: vec![[22, 13]], winner: Some(1), sure: true });
        assert_eq!(of(&[[18, 20]]), Standing { sets: vec![[18, 20]], winner: Some(2), sure: false });
        // Sets count before points.
        let got = of(&[[8, 25], [6, 2]]);
        assert_eq!((got.sets, got.winner), (vec![[8, 25], [6, 2]], Some(2)));
        // One set each: the third decides, and two points are easily miscounted.
        let got = of(&[[25, 21], [19, 25], [14, 12]]);
        assert_eq!((got.winner, got.sure), (Some(1), false));
        assert_eq!(of(&[[10, 10]]).winner, None);
        assert_eq!(rules.standing(&[]), Standing::default());
        // What the user said isn't doubted, and a rally nobody won counts for nobody.
        let mut told = sets(&[[18, 20]], 1.0);
        told.push((0, 0.0));
        assert_eq!(rules.standing(&told), Standing { sets: vec![[18, 20]], winner: Some(2), sure: true });
        // Nothing after the third set won counts.
        let got = of(&[[25, 3], [25, 4], [25, 5], [0, 9]]);
        assert_eq!((got.sets.len(), got.winner, got.sure), (3, Some(1), true));
    }

    #[test]
    fn a_match_in_several_videos_is_counted_through() {
        let rules = Rules::default();
        let of = |parts: &[(bool, &[[u32; 2]])]| {
            let rallies: Vec<_> = parts.iter().map(|p| (p.0, sets(p.1, 0.99))).collect();
            rules.standing_over(&rallies.iter().map(|p| (p.0, p.1.as_slice())).collect::<Vec<_>>())
        };
        // Three games to time: the last counts as a set too, and points alone don't decide.
        let got = of(&[(false, &[[22, 13]]), (false, &[[18, 20]]), (false, &[[19, 21]])]);
        assert_eq!((got.sets, got.winner), (vec![[22, 13], [18, 20], [19, 21]], Some(2)));
        // One each, so the points do, and nobody is sure of it.
        let got = of(&[(false, &[[22, 13]]), (false, &[[18, 24]])]);
        assert_eq!((got.winner, got.sure), (Some(1), false));
        // A set in two videos is one set, and it ends as it would in one.
        let got = of(&[(false, &[[8, 12]]), (true, &[[17, 3], [4, 9]])]);
        assert_eq!((got.sets, got.winner), (vec![[25, 15], [4, 9]], Some(1)));
        // Video that ends with a set doesn't leave an empty one behind.
        let got = of(&[(false, &[[25, 9]]), (false, &[[25, 11]]), (false, &[])]);
        assert_eq!((got.sets.len(), got.winner, got.sure), (2, Some(1), true));
        // A row of games goes on after three are won.
        let got = of(&[(false, &[[25, 3], [25, 4]]), (false, &[[25, 5], [9, 25], [8, 25]])]);
        assert_eq!((got.sets.len(), got.winner), (5, Some(1)));
        assert_eq!(of(&[(false, &[[19, 19]]), (false, &[[6, 6]])]).winner, None);

        let mut count = Count::new(&rules);
        for _ in 0..3 {
            count.rally(1, 1);
        }
        assert_eq!(count.rally(1, 2), (1, [3, 1], [1, 1]));
        count.new_set();
        assert_eq!(count.rally(2, 1), (2, [1, 0], [1, 1]));
        assert_eq!(count.rotation, [2, 1]);
        count.new_set();
        count.new_set();
        assert_eq!((count.set, count.score, count.sets), (3, [0, 0], [2, 0]));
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
