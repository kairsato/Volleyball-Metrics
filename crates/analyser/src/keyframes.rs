//! Keyframes: places the user set for the ball or a player's box at chosen
//! pictures. Between two no more than `SPAN_MS` apart the thing is placed from
//! them, as in a video editor, and what was found in those pictures is left out.
//! A keyframe on its own moves only its own picture.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_events::touch::Player;
use vball_geometry::Camera;

use crate::external::{BallSeen, External, PlayerRow};
use crate::interpolate::{BallAt, BoxAt};

/// Keyframes farther apart than this are separate: nothing is filled between.
pub const SPAN_MS: i64 = 10_000;
/// How far from a keyframe's time a picture may be and still be its picture.
const SAME_MS: i64 = 8;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, TS)]
pub struct Key {
    #[ts(type = "number")]
    pub t_ms: i64,
    /// The ball: x, y. A player: their box's left, top, right and bottom. All
    /// as fractions of the picture.
    pub at: Vec<f32>,
    /// Passed through in a curve rather than at a corner.
    #[serde(default)]
    pub curved: bool,
}

#[derive(Serialize, Clone, Debug, TS)]
pub struct PersonKeys {
    pub person: u16,
    pub keys: Vec<Key>,
}

/// The keyframes in use for a video, each list in time order.
#[derive(Serialize, Clone, Debug, Default, TS)]
pub struct Keyframes {
    pub ball: Vec<Key>,
    pub people: Vec<PersonKeys>,
}

/// Puts a keyframe in a list, in place of any at the same picture.
pub(crate) fn put(keys: &mut Vec<Key>, key: Key) {
    keys.retain(|k| (k.t_ms - key.t_ms).abs() > SAME_MS);
    let at = keys.partition_point(|k| k.t_ms < key.t_ms);
    keys.insert(at, key);
}

/// Takes the keyframe at `t_ms` out of a list.
pub(crate) fn take(keys: &mut Vec<Key>, t_ms: i64) {
    keys.retain(|k| (k.t_ms - t_ms).abs() > SAME_MS);
}

/// Where a list of keyframes puts its thing at `t`: at one of them, or between
/// two near enough. A straight line, unless a keyframe at either end is curved,
/// when the path leaves or arrives the way it goes from the keyframe before to
/// the one after.
pub fn value(keys: &[Key], t: i64) -> Option<Vec<f32>> {
    let i = keys.partition_point(|k| k.t_ms < t - SAME_MS);
    let next = keys.get(i)?;
    if (next.t_ms - t).abs() <= SAME_MS {
        return Some(next.at.clone());
    }
    let prev = keys.get(i.checked_sub(1)?)?;
    let span = next.t_ms - prev.t_ms;
    if span > SPAN_MS || next.at.len() != prev.at.len() {
        return None;
    }
    let u = (t - prev.t_ms) as f32 / span as f32;
    let before = i.checked_sub(2).map(|j| &keys[j]).filter(|k| prev.curved && prev.t_ms - k.t_ms <= SPAN_MS);
    let after = keys.get(i + 1).filter(|k| next.curved && k.t_ms - next.t_ms <= SPAN_MS);
    let (u2, u3) = (u * u, u * u * u);
    Some(
        (0..prev.at.len())
            .map(|c| {
                let (p0, p1) = (prev.at[c], next.at[c]);
                let straight = (p1 - p0) / span as f32;
                let m0 = before.and_then(|k| Some((p1 - *k.at.get(c)?) / (next.t_ms - k.t_ms) as f32)).unwrap_or(straight);
                let m1 = after.and_then(|k| Some((*k.at.get(c)? - p0) / (k.t_ms - prev.t_ms) as f32)).unwrap_or(straight);
                (2.0 * u3 - 3.0 * u2 + 1.0) * p0
                    + (u3 - 2.0 * u2 + u) * span as f32 * m0
                    + (-2.0 * u3 + 3.0 * u2) * p1
                    + (u3 - u2) * span as f32 * m1
            })
            .collect(),
    )
}

impl Keyframes {
    pub fn is_empty(&self) -> bool {
        self.ball.is_empty() && self.people.iter().all(|p| p.keys.is_empty())
    }

    pub fn ball_at(&self, t: i64) -> Option<[f32; 2]> {
        value(&self.ball, t)?.try_into().ok()
    }

    pub fn box_of(&self, person: u16, t: i64) -> Option<[f32; 4]> {
        value(&self.people.iter().find(|p| p.person == person)?.keys, t)?.try_into().ok()
    }

    /// Everyone with a keyed box at `t`.
    fn boxes_at(&self, t: i64) -> Vec<(u16, [f32; 4])> {
        self.people.iter().filter_map(|p| Some((p.person, value(&p.keys, t)?.try_into().ok()?))).collect()
    }

    /// Lays the keyframes over what is to be drawn on a stretch of pictures. A
    /// screen draws the newest picture that has any box, so a picture given a
    /// keyed one is given everybody's, held from the last look as the screen
    /// would have held them. `hold_ms` is how long that is.
    pub fn over_drawing(&self, balls: &mut Vec<BallAt>, boxes: &mut Vec<BoxAt>, times: &[i64], hold_ms: i64) {
        let keyed: Vec<(usize, [f32; 2])> = times.iter().enumerate().filter_map(|(i, &t)| Some((i, self.ball_at(t)?))).collect();
        if !keyed.is_empty() {
            let pictures: HashSet<usize> = keyed.iter().map(|&(i, _)| i).collect();
            balls.retain(|b| !pictures.contains(&(b[0] as usize)));
            balls.extend(keyed.iter().map(|&(i, [x, y])| [i as f32, x, y, 0.0, 0.0]));
            balls.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
        if self.people.iter().all(|p| p.keys.is_empty()) {
            return;
        }
        let mut seen: Vec<Vec<BoxAt>> = vec![Vec::new(); times.len()];
        for &b in boxes.iter() {
            if let Some(here) = seen.get_mut(b[0] as usize) {
                here.push(b);
            }
        }
        boxes.clear();
        let mut last: Option<usize> = None;
        for (i, &t) in times.iter().enumerate() {
            if !seen[i].is_empty() {
                last = Some(i);
            }
            let mine = self.boxes_at(t);
            if mine.is_empty() {
                boxes.extend(&seen[i]);
                continue;
            }
            let held = last.filter(|&l| t - times[l] <= hold_ms);
            let others = held.map(|l| seen[l].as_slice()).unwrap_or_default();
            for b in others.iter().filter(|b| !mine.iter().any(|&(p, _)| f32::from(p) == b[6])) {
                boxes.push([i as f32, b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            }
            for (person, [x1, y1, x2, y2]) in mine {
                boxes.push([i as f32, x1, y1, x2, y2, 1.0, f32::from(person), 100.0]);
            }
        }
    }

    /// The same over where players stood. Keyed boxes are put at the times
    /// anyone was looked for, and at the keyframes themselves.
    pub fn over_players(&self, rows: &mut Vec<Player>, camera: &Camera) {
        let added = self.rows_for(rows.iter().map(|p| p.t_ms), |person, t_ms, bbox| {
            Some(Player { t_ms, bbox, person, at: on_floor(camera, bbox)? })
        });
        if added.is_empty() {
            return;
        }
        let replaced: HashSet<(u16, i64)> = added.iter().map(|p| (p.person, p.t_ms)).collect();
        rows.retain(|p| !replaced.contains(&(p.person, p.t_ms)));
        rows.extend(added);
        rows.sort_by_key(|p| p.t_ms);
    }

    /// The same over the players of a version in the shared format.
    pub fn over_rows(&self, rows: &mut Vec<PlayerRow>, camera: Option<&Camera>) {
        let added = self.rows_for(rows.iter().map(|p| p.t_ms), |person, t_ms, bbox| {
            Some(PlayerRow {
                t_ms,
                id: Some(u32::from(person)),
                bbox: Some(bbox),
                at_m: camera.and_then(|c| on_floor(c, bbox)),
                keypoints: None,
                keypoints_m: None,
            })
        });
        if added.is_empty() {
            return;
        }
        let replaced: HashSet<(u32, i64)> = added.iter().filter_map(|p| Some((p.id?, p.t_ms))).collect();
        rows.retain(|p| p.id.is_none_or(|id| !replaced.contains(&(id, p.t_ms))));
        rows.extend(added);
        rows.sort_by_key(|p| p.t_ms);
    }

    fn rows_for<T>(&self, times: impl Iterator<Item = i64>, row: impl Fn(u16, i64, [f32; 4]) -> Option<T>) -> Vec<T> {
        if self.people.iter().all(|p| p.keys.is_empty()) {
            return Vec::new();
        }
        let mut times: BTreeSet<i64> = times.collect();
        times.extend(self.people.iter().flat_map(|p| p.keys.iter().map(|k| k.t_ms)));
        let mut out = Vec::new();
        for t in times {
            out.extend(self.boxes_at(t).into_iter().filter_map(|(person, bbox)| row(person, t, bbox)));
        }
        out
    }

    /// The ball over a list of where it was: keyed where keyframes say, at each
    /// of `times`.
    pub fn over_ball<T>(&self, rows: &mut Vec<T>, times: &[i64], t_of: impl Fn(&T) -> i64, row: impl Fn(i64, f32, f32) -> T) {
        if self.ball.is_empty() {
            return;
        }
        let mut all: BTreeMap<i64, T> = BTreeMap::new();
        for r in rows.drain(..) {
            let t = t_of(&r);
            if self.ball_at(t).is_none() {
                all.insert(t, r);
            }
        }
        for &t in times {
            if let Some([x, y]) = self.ball_at(t) {
                all.insert(t, row(t, x, y));
            }
        }
        rows.extend(all.into_values());
    }

    /// A whole match in the shared format, with the keyframes in it. `times` are
    /// the video's pictures.
    pub fn over_match(&self, x: &mut External, times: &[i64], camera: Option<&Camera>) {
        self.over_ball(&mut x.ball, times, |b| b.t_ms, |t_ms, px, py| BallSeen { t_ms, x: px, y: py, pos_m: None });
        self.over_rows(&mut x.players, camera);
    }
}

/// Where the feet of a box are on the court, in metres.
fn on_floor(camera: &Camera, bbox: [f32; 4]) -> Option<[f32; 2]> {
    let foot = [
        f64::from(bbox[0] + bbox[2]) / 2.0 * camera.width,
        f64::from(bbox[3]) * camera.height,
    ];
    camera.floor_point(foot).map(|[x, y]| [x as f32, y as f32])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(t_ms: i64, x: f32, y: f32) -> Key {
        Key { t_ms, at: vec![x, y], curved: false }
    }

    #[test]
    fn a_thing_goes_straight_between_keyframes_and_not_past_them() {
        let keys = [key(1000, 0.1, 0.5), key(2000, 0.3, 0.7)];
        assert_eq!(value(&keys, 1000), Some(vec![0.1, 0.5]));
        let middle = value(&keys, 1500).unwrap();
        assert!((middle[0] - 0.2).abs() < 1e-6 && (middle[1] - 0.6).abs() < 1e-6);
        assert_eq!(value(&keys, 900), None);
        assert_eq!(value(&keys, 2100), None);
        // Too far apart to be one movement.
        let apart = [key(0, 0.1, 0.1), key(SPAN_MS + 100, 0.9, 0.9)];
        assert_eq!(value(&apart, 5000), None);
        assert_eq!(value(&apart, SPAN_MS + 100), Some(vec![0.9, 0.9]));
    }

    #[test]
    fn a_curved_keyframe_rounds_the_path() {
        // Up and down again, as a ball over the net: the top is rounded.
        let mut keys = vec![key(0, 0.0, 0.8), key(1000, 0.5, 0.2), key(2000, 1.0, 0.8)];
        let corner = value(&keys, 500).unwrap();
        keys[1].curved = true;
        let round = value(&keys, 500).unwrap();
        assert_eq!(value(&keys, 1000), Some(vec![0.5, 0.2]));
        assert!(round[1] < corner[1], "{round:?} {corner:?}");
        // Level at the top, as the keys either side are level with each other.
        let near = value(&keys, 990).unwrap();
        assert!((near[1] - 0.2).abs() < 0.001, "{near:?}");
    }

    #[test]
    fn a_keyframe_replaces_one_at_the_same_picture() {
        let mut keys = vec![key(1000, 0.1, 0.1), key(2000, 0.2, 0.2)];
        put(&mut keys, key(1003, 0.5, 0.5));
        put(&mut keys, key(500, 0.4, 0.4));
        assert_eq!(keys.iter().map(|k| k.t_ms).collect::<Vec<_>>(), [500, 1003, 2000]);
        take(&mut keys, 1000);
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn keyed_pictures_show_the_keyed_things_and_everyone_else() {
        let times: Vec<i64> = (0..10).map(|i| i * 100).collect();
        // Two people looked for at pictures 0 and 4; a ball found at pictures 1 and 3.
        let at = |frame: usize, person: u16, x: f32| [frame as f32, x, 0.2, x + 0.1, 0.6, 0.9, f32::from(person), 90.0];
        let mut boxes = vec![at(0, 1, 0.1), at(0, 2, 0.7), at(4, 1, 0.1), at(4, 2, 0.7)];
        let mut balls = vec![[1.0, 0.9, 0.9, 2.0, 0.0], [3.0, 0.9, 0.9, 2.0, 0.0]];
        let keys = Keyframes {
            ball: vec![key(100, 0.1, 0.1), key(300, 0.3, 0.3)],
            people: vec![PersonKeys {
                person: 1,
                keys: vec![
                    Key { t_ms: 100, at: vec![0.3, 0.2, 0.4, 0.6], curved: false },
                    Key { t_ms: 300, at: vec![0.5, 0.2, 0.6, 0.6], curved: false },
                ],
            }],
        };
        keys.over_drawing(&mut balls, &mut boxes, &times, 250);
        assert_eq!(balls.iter().map(|b| (b[0] as usize, b[1])).collect::<Vec<_>>(), [(1, 0.1), (2, 0.2), (3, 0.3)]);
        let shown = |frame: usize| {
            let mut who: Vec<(u16, f32)> = boxes.iter().filter(|b| b[0] as usize == frame).map(|b| (b[6] as u16, b[1])).collect();
            who.sort_by_key(|w| w.0);
            who
        };
        assert_eq!(shown(0), [(1, 0.1), (2, 0.7)]);
        // Person 1 where keyed, person 2 held from the last look.
        assert_eq!(shown(1), [(1, 0.3), (2, 0.7)]);
        assert_eq!(shown(2), [(1, 0.4), (2, 0.7)]);
        // Held no longer than the screen would hold it.
        assert_eq!(shown(3), [(1, 0.5)]);
        assert_eq!(shown(4), [(1, 0.1), (2, 0.7)]);
    }

    #[test]
    fn keyed_balls_replace_those_found() {
        let keys = Keyframes { ball: vec![key(100, 0.1, 0.1), key(300, 0.3, 0.3)], people: Vec::new() };
        let mut rows = vec![(0, 0.5, 0.5), (200, 0.9, 0.9), (400, 0.7, 0.7)];
        keys.over_ball(&mut rows, &[0, 100, 200, 300, 400], |r| r.0, |t, x, y| (t, x, y));
        assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [0, 100, 200, 300, 400]);
        assert!((rows[2].1 - 0.2).abs() < 1e-6 && rows[4].1 == 0.7);
    }
}
