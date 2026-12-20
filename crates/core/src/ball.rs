//! Ball detections, hand-checked truth, scoring and model agreement.

use serde::{Deserialize, Serialize};

/// A ball position in the image. `x` and `y` are fractions of frame width and height.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Det {
    pub x: f32,
    pub y: f32,
    pub score: f32,
}

/// What a person says about one frame.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Truth {
    Ball {
        x: f32,
        y: f32,
    },
    NoBall,
    /// The person can't tell. Excluded from scoring.
    Unsure,
}

/// Distance in pixels, measured as if the frame were 1920 wide, so that
/// thresholds mean the same thing on 1080p and 4K video.
pub fn distance_at_1920(a: (f32, f32), b: (f32, f32), width: u32, height: u32) -> f32 {
    let dx = (a.0 - b.0) * 1920.0;
    let dy = (a.1 - b.1) * 1920.0 * height as f32 / width as f32;
    dx.hypot(dy)
}

/// Frame counts for one model. A detection in the wrong place counts against
/// both precision and recall, because the ball was also missed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub hit: u32,
    pub wrong_place: u32,
    pub false_alarm: u32,
    pub miss: u32,
    pub correct_empty: u32,
}

impl Counts {
    pub fn add(&mut self, truth: Truth, det: Option<Det>, width: u32, height: u32, tolerance: f32) {
        match (truth, det) {
            (Truth::Unsure, _) => {}
            (Truth::NoBall, None) => self.correct_empty += 1,
            (Truth::NoBall, Some(_)) => self.false_alarm += 1,
            (Truth::Ball { .. }, None) => self.miss += 1,
            (Truth::Ball { x, y }, Some(d)) => {
                if distance_at_1920((x, y), (d.x, d.y), width, height) <= tolerance {
                    self.hit += 1;
                } else {
                    self.wrong_place += 1;
                }
            }
        }
    }

    pub fn merge(&mut self, o: Counts) {
        self.hit += o.hit;
        self.wrong_place += o.wrong_place;
        self.false_alarm += o.false_alarm;
        self.miss += o.miss;
        self.correct_empty += o.correct_empty;
    }

    pub fn frames(&self) -> u32 {
        self.hit + self.wrong_place + self.false_alarm + self.miss + self.correct_empty
    }

    pub fn precision(&self) -> Option<f32> {
        ratio(self.hit, self.hit + self.wrong_place + self.false_alarm)
    }

    pub fn recall(&self) -> Option<f32> {
        ratio(self.hit, self.hit + self.wrong_place + self.miss)
    }

    pub fn f1(&self) -> Option<f32> {
        ratio(
            2 * self.hit,
            2 * self.hit + 2 * self.wrong_place + self.false_alarm + self.miss,
        )
    }
}

fn ratio(n: u32, d: u32) -> Option<f32> {
    (d > 0).then(|| n as f32 / d as f32)
}

/// What several models together say about one frame.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Consensus {
    pub det: Option<Det>,
    pub votes: u32,
    /// True when the models disagree enough that a person should look closely.
    pub doubt: bool,
}

/// How far apart two models may be, in pixels at 1920 wide, and still agree.
pub const AGREE_PX: f32 = 15.0;

/// The models whose agreement gives the ball's position: the four small ones,
/// chosen at the end of milestone 0 (see `DECISIONS.md`).
pub const BALL_POOL: [&str; 4] = ["vballnet-v4c", "vballnet-gridv3", "ravel-vb-013", "wasb"];

/// The player detector the analyser runs. Not yet ranked: no players are labelled.
pub const PLAYER_MODEL: &str = "rfdetr-large";

/// The ball where at least two models agree, with how many did.
pub fn agreed(dets: &[Option<Det>], width: u32, height: u32) -> Option<(Det, u32)> {
    let c = consensus(dets, width, height, AGREE_PX);
    c.det.filter(|_| c.votes >= 2).map(|d| (d, c.votes))
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Picks the largest group of detections that lie within `radius` of one another.
pub fn consensus(dets: &[Option<Det>], width: u32, height: u32, radius: f32) -> Consensus {
    let found: Vec<Det> = dets.iter().flatten().copied().collect();
    if found.is_empty() {
        return Consensus {
            det: None,
            votes: dets.len() as u32,
            doubt: false,
        };
    }
    let near = |a: &Det, b: &Det| distance_at_1920((a.x, a.y), (b.x, b.y), width, height) <= radius;
    let group = found
        .iter()
        .map(|c| {
            found
                .iter()
                .filter(|d| near(c, d))
                .copied()
                .collect::<Vec<_>>()
        })
        .max_by(|a, b| {
            let score = |g: &[Det]| g.iter().map(|d| d.score).sum::<f32>();
            a.len().cmp(&b.len()).then(score(a).total_cmp(&score(b)))
        })
        .expect("found is not empty");
    let votes = group.len() as u32;
    let det = if votes >= 2 {
        Det {
            x: median(group.iter().map(|d| d.x).collect()),
            y: median(group.iter().map(|d| d.y).collect()),
            score: group.iter().map(|d| d.score).sum::<f32>() / votes as f32,
        }
    } else {
        *found
            .iter()
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .expect("found is not empty")
    };
    Consensus {
        det: Some(det),
        votes,
        doubt: (votes as usize) * 2 <= dets.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(x: f32, y: f32) -> Option<Det> {
        Some(Det { x, y, score: 0.9 })
    }

    #[test]
    fn tolerance_is_measured_at_1920_wide() {
        // 0.005 of the width is 9.6 px at 1920, whatever the real resolution.
        let near = distance_at_1920((0.5, 0.5), (0.505, 0.5), 3840, 2160);
        assert!((near - 9.6).abs() < 0.01);
    }

    #[test]
    fn counts_known_case() {
        let mut c = Counts::default();
        let ball = Truth::Ball { x: 0.5, y: 0.5 };
        c.add(ball, d(0.501, 0.5), 1920, 1080, 10.0); // hit
        c.add(ball, d(0.9, 0.5), 1920, 1080, 10.0); // wrong place
        c.add(ball, None, 1920, 1080, 10.0); // miss
        c.add(Truth::NoBall, d(0.1, 0.1), 1920, 1080, 10.0); // false alarm
        c.add(Truth::NoBall, None, 1920, 1080, 10.0); // correct empty
        c.add(Truth::Unsure, d(0.1, 0.1), 1920, 1080, 10.0); // ignored
        assert_eq!(c.frames(), 5);
        assert_eq!(c.precision(), Some(1.0 / 3.0));
        assert_eq!(c.recall(), Some(1.0 / 3.0));
        assert_eq!(c.f1(), Some(1.0 / 3.0));
    }

    #[test]
    fn nothing_to_score_gives_no_number() {
        assert_eq!(Counts::default().f1(), None);
    }

    #[test]
    fn consensus_follows_the_majority() {
        let c = consensus(
            &[d(0.2, 0.2), d(0.201, 0.2), d(0.8, 0.8), None],
            1920,
            1080,
            15.0,
        );
        assert_eq!(c.votes, 2);
        assert!((c.det.unwrap().x - 0.2005).abs() < 1e-4);
        assert!(c.doubt, "two of four is not a majority");
        let agreed = consensus(
            &[d(0.2, 0.2), d(0.2, 0.2), d(0.2, 0.2), None],
            1920,
            1080,
            15.0,
        );
        assert!(!agreed.doubt);
        assert_eq!(consensus(&[None, None], 1920, 1080, 15.0).det, None);
    }
}
