//! Who is who. Takes every person found in a video, with the colours they wear
//! and the court the camera sees, and gives each sighting a person.
//!
//! Nothing here assumes a tidy match. The number of people is not known or
//! fixed, the video may hold warm-up, breaks, spectators and other courts, and
//! no rule of play (rotation, sides, serve order) is relied on.

mod group;
mod learn;
mod link;
pub mod score;

use std::ops::Range;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::court;
use vball_core::tracks::{LOOK, Look};
use vball_geometry::Camera;

/// One person box in one picture.
#[derive(Clone, Copy, Debug)]
pub struct Sighting {
    pub t_ms: i64,
    /// x1, y1, x2, y2 as fractions of the picture.
    pub bbox: [f32; 4],
    pub look: Look,
}

/// The answer for one sighting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Who {
    /// The person's number, from 1. 0 is nobody: off this court, or unplaceable.
    pub person: u16,
    /// How sure, 0 to 100. A low number is a guess.
    pub sure: u8,
}

/// Somewhere to see a person well, for showing them to the user.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug)]
pub struct Example {
    #[ts(type = "number")]
    pub t_ms: i64,
    pub bbox: [f32; 4],
}

#[derive(Serialize, Deserialize, TS, Clone, Debug)]
pub struct Person {
    pub id: u16,
    /// What the user calls them, once they have said.
    pub name: Option<String>,
    pub seconds: f32,
    /// Share of their sightings inside the court lines.
    pub on_court: f32,
    /// Likely playing, rather than a referee, someone on the bench or a passer-by.
    pub player: bool,
    /// 1 or 2 for players, from who is on whose side of the net; otherwise 0.
    pub team: u8,
    pub examples: Vec<Example>,
}

/// Things that can't be true of real people, counted in an answer. Each is a
/// sign of a mistake, and needs no hand-checked names to find.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Faults {
    /// Pictures in which one person is in two places.
    pub doubled: usize,
    /// Times a person moves further than anyone could between two clear views.
    pub jumps: usize,
}

#[derive(Debug, Default)]
pub struct Identities {
    /// One for each sighting given.
    pub who: Vec<Who>,
    pub people: Vec<Person>,
    /// What was left after putting right what could be.
    pub faults: Faults,
}

/// The knobs, with the values chosen on the videos in `RESULTS.md`.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Pieces merge while they are more alike than this share of pairs of
    /// pieces known to be different people.
    pub strictness: f32,
    pub seed: u64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            strictness: 0.97,
            seed: 1,
        }
    }
}

pub(crate) fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let inter = overlap(a, b);
    let union = area(a) + area(b) - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

pub(crate) fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0)
}

fn area(b: [f32; 4]) -> f32 {
    (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
}

/// Where someone's feet are, and how far off that could easily be.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub at: [f64; 2],
    pub slack: f64,
}

/// The sightings, with what is worked out about each once.
pub(crate) struct Scene<'a> {
    pub sightings: &'a [Sighting],
    /// Boxes in pixels.
    pub boxes: Vec<[f32; 4]>,
    pub spots: Vec<Option<Spot>>,
    /// Seen well enough for the colours to mean something.
    pub clean: Vec<bool>,
    lengths: Vec<f32>,
}

/// How far a foot point is taken to be uncertain, in pixels.
const FOOT_PX: f64 = 8.0;
/// Fastest a player is taken to move over the floor, metres a second.
const MAX_SPEED: f64 = 7.0;

impl<'a> Scene<'a> {
    fn new(sightings: &'a [Sighting], camera: &Camera) -> Scene<'a> {
        let (w, h) = (camera.width as f32, camera.height as f32);
        let boxes: Vec<[f32; 4]> = sightings
            .iter()
            .map(|s| [s.bbox[0] * w, s.bbox[1] * h, s.bbox[2] * w, s.bbox[3] * h])
            .collect();
        let spots = boxes
            .iter()
            .map(|b| {
                let foot = [(b[0] + b[2]) as f64 / 2.0, b[3] as f64];
                let at = camera.floor_point(foot)?;
                let below = camera.floor_point([foot[0], foot[1] + FOOT_PX])?;
                let slack = (at[0] - below[0]).hypot(at[1] - below[1]).min(6.0);
                Some(Spot { at, slack })
            })
            .collect();
        let lengths = sightings
            .iter()
            .map(|s| {
                (s.look.iter().map(|&v| v as u32 * v as u32).sum::<u32>() as f32)
                    .sqrt()
                    .max(1.0)
            })
            .collect();
        let mut scene = Scene {
            sightings,
            boxes,
            spots,
            clean: vec![false; sightings.len()],
            lengths,
        };
        for picture in scene.pictures() {
            for i in picture.clone() {
                let [x1, y1, x2, y2] = sightings[i].bbox;
                let whole = x1 > 0.002 && y1 > 0.002 && x2 < 0.998 && y2 < 0.998;
                let covered = picture
                    .clone()
                    .filter(|&j| j != i)
                    .map(|j| overlap(scene.boxes[i], scene.boxes[j]))
                    .fold(0.0, f32::max)
                    / area(scene.boxes[i]).max(1.0);
                scene.clean[i] = whole && y2 - y1 >= 0.055 && covered < 0.35;
            }
        }
        scene
    }

    /// The sightings of each picture in turn.
    pub fn pictures(&self) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        for i in 1..=self.sightings.len() {
            if i == self.sightings.len() || self.sightings[i].t_ms != self.sightings[start].t_ms {
                out.push(start..i);
                start = i;
            }
        }
        out
    }

    /// How alike two sightings' colours are, from 0 to 1.
    pub fn likeness(&self, i: usize, j: usize) -> f32 {
        let dot: u32 = self.sightings[i]
            .look
            .iter()
            .zip(&self.sightings[j].look)
            .map(|(&a, &b)| a as u32 * b as u32)
            .sum();
        dot as f32 / (self.lengths[i] * self.lengths[j])
    }

    /// Metres further apart than anyone could have got in the time between two
    /// sightings. Above zero, they are not the same person.
    pub fn too_far(&self, i: usize, j: usize) -> f64 {
        let (Some(a), Some(b)) = (self.spots[i], self.spots[j]) else {
            return 0.0;
        };
        let gap = (self.sightings[i].t_ms - self.sightings[j].t_ms).abs() as f64 / 1000.0;
        let apart = (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]);
        apart - (1.5 + a.slack + b.slack + MAX_SPEED * gap)
    }

    /// Whether a piece of track stands on or just around this court, going by
    /// the middle of its foot points so that one bad box doesn't decide.
    fn at_this_court(&self, piece: &[usize]) -> bool {
        let middle = |axis: usize| {
            let mut v: Vec<f64> = piece
                .iter()
                .filter_map(|&i| self.spots[i].map(|s| s.at[axis]))
                .collect();
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied()
        };
        let tall = piece
            .iter()
            .any(|&i| self.sightings[i].bbox[3] - self.sightings[i].bbox[1] >= 0.04);
        match (middle(0), middle(1)) {
            (Some(x), Some(y)) => {
                tall && (-1.5..=court::WIDTH + 1.5).contains(&x)
                    && (-3.0..=court::LENGTH + 3.0).contains(&y)
            }
            _ => false,
        }
    }
}

/// Names every sighting. They must be in time order, those of one picture together.
pub fn identify(sightings: &[Sighting], camera: &Camera, settings: Settings) -> Identities {
    let scene = Scene::new(sightings, camera);
    let pieces: Vec<Vec<usize>> = link::link(&scene)
        .into_iter()
        .filter(|p| scene.at_this_court(p))
        .collect();
    group::group(&scene, pieces, settings)
}

/// Raw descriptions of the given sightings.
pub(crate) fn looks<'a>(scene: &Scene<'a>, which: &[usize]) -> Vec<&'a [u8; LOOK]> {
    let sightings: &'a [Sighting] = scene.sightings;
    which.iter().map(|&i| &sightings[i].look).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vball_core::sample::Rng;

    /// Behind the near end line, three metres up, looking along the court.
    fn camera() -> Camera {
        Camera {
            rotation: [std::f64::consts::FRAC_PI_2, 0.0, 0.0],
            translation: [-4.5, 3.0, 6.0],
            focal_px: 1000.0,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    }

    /// Someone standing at `at`, wearing colour number `clothes`.
    fn seen(t_ms: i64, at: [f64; 2], clothes: usize, rng: &mut Rng) -> Sighting {
        let c = camera();
        let foot = c.project([at[0], at[1], 0.0]).unwrap();
        let head = c.project([at[0], at[1], 1.85]).unwrap();
        let wide = (foot[1] - head[1]) * 0.3;
        let mut look = [0u8; LOOK];
        for band in 0..5 {
            look[band * 56 + clothes * 4] = 200 + (rng.unit() * 40.0) as u8;
            // Some noise, so that no two sightings are identical.
            look[band * 56 + (rng.unit() * 56.0) as usize] += (rng.unit() * 15.0) as u8;
        }
        Sighting {
            t_ms,
            bbox: [
                ((foot[0] - wide / 2.0) / 1920.0) as f32,
                (head[1] / 1080.0) as f32,
                ((foot[0] + wide / 2.0) / 1920.0) as f32,
                (foot[1] / 1080.0) as f32,
            ],
            look,
        }
    }

    /// Sixty seconds: two people a side who keep crossing, and two spectators
    /// well beside the court. Returns who each sighting really is.
    fn scene() -> (Vec<Sighting>, Vec<usize>) {
        let mut rng = Rng::new(7);
        let (mut all, mut truth) = (Vec::new(), Vec::new());
        for f in 0..720i64 {
            let s = f as f64 / 12.0;
            let swing = |phase: f64| 4.5 + 3.0 * (s / 3.0 + phase).sin();
            let places = [
                [swing(0.0), 4.0],
                [swing(std::f64::consts::PI), 5.0],
                [swing(1.0), 13.0],
                [swing(4.0), 15.0],
                [-4.0, 8.0],
                [13.0, 10.0],
            ];
            for (who, at) in places.into_iter().enumerate() {
                // Everyone is missed now and then.
                if rng.unit() > 0.03 {
                    all.push(seen(f * 83, at, who, &mut rng));
                    truth.push(who);
                }
            }
        }
        (all, truth)
    }

    #[test]
    fn players_are_kept_apart_and_spectators_left_out() {
        let (all, truth) = scene();
        let answer = identify(&all, &camera(), Settings::default());
        let players: Vec<_> = answer.people.iter().filter(|p| p.player).collect();
        assert_eq!(players.len(), 4, "{:?}", answer.people);
        // Each number stands for one person.
        for number in 1..=answer.people.len() as u16 {
            let mut real: Vec<usize> = (0..all.len())
                .filter(|&i| answer.who[i].person == number)
                .map(|i| truth[i])
                .collect();
            let total = real.len();
            real.sort_unstable();
            let most = (0..4)
                .map(|p| real.iter().filter(|&&r| r == p).count())
                .max()
                .unwrap();
            assert!(
                most * 100 >= total * 98,
                "number {number}: {most} of {total}"
            );
        }
        for (i, &real) in truth.iter().enumerate() {
            if real >= 4 {
                assert_eq!(answer.who[i].person, 0, "a spectator was named");
            }
        }
        // Two against two, whichever team is called which.
        let team = |who: usize| {
            let i = (0..all.len()).rev().find(|&i| truth[i] == who).unwrap();
            answer.people[answer.who[i].person as usize - 1].team
        };
        assert_eq!(team(0), team(1));
        assert_eq!(team(2), team(3));
        assert_ne!(team(0), team(2));
        assert_eq!(answer.faults.doubled, 0);
        assert_eq!(answer.faults.jumps, 0);
    }

    #[test]
    fn twins_are_never_one_person_in_two_places() {
        let mut rng = Rng::new(11);
        let mut all = Vec::new();
        for f in 0..360i64 {
            // The same clothes, twelve metres apart.
            all.push(seen(f * 83, [2.0, 3.0], 1, &mut rng));
            all.push(seen(f * 83, [7.0, 15.0], 1, &mut rng));
        }
        let answer = identify(&all, &camera(), Settings::default());
        assert_eq!(answer.faults.doubled, 0);
        assert_eq!(answer.faults.jumps, 0);
        for pair in answer.who.chunks(2) {
            assert!(pair[0].person == 0 || pair[0].person != pair[1].person);
        }
    }

    #[test]
    fn a_jump_across_the_court_is_not_one_track() {
        let mut rng = Rng::new(3);
        let all: Vec<Sighting> = (0..24)
            .map(|f| {
                // The same colours, but suddenly six metres away.
                let at = if f < 12 { [2.0, 5.0] } else { [8.0, 14.0] };
                seen(f * 83, at, 1, &mut rng)
            })
            .collect();
        let scene = Scene::new(&all, &camera());
        assert_eq!(link::link(&scene).len(), 2);
        assert!(scene.too_far(11, 12) > 0.0);
    }

    #[test]
    fn nothing_in_nothing_out() {
        let answer = identify(&[], &camera(), Settings::default());
        assert!(answer.who.is_empty() && answer.people.is_empty());
    }
}
