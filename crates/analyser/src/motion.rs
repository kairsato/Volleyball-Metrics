//! Smoothing and predicting where players are, for what is drawn: the video, the
//! 3D view and the map. Exports and figures stay on what was seen.
//!
//! The methods were chosen by hiding stretches in which players had been seen,
//! in two matches and in a file brought in for one of them:
//!
//! * Seen again afterwards, a straight line between the two sightings missed by
//!   least at every length: a median of 0.2 m over 2 s and 0.85 m over 8 s.
//! * Not seen again, carrying on for a moment and then drifting towards where
//!   they usually are did as well as standing still, and better by 8 s, a median
//!   of 1.1 m. Following the rest of the team made it worse.
//! * Players turn sharply, so averaging over more than about a twentieth of a
//!   second pulls them away from where they were. A curve through the sightings
//!   is as close as a straight line and has no corner at each one.

use std::collections::BTreeMap;

use anyhow::Result;
use vball_store::Library;

use crate::external::External;
use crate::interpolate::{BoxAt, person_could};
use crate::versions::person_of;

/// Smoothing glides across holes no longer than this.
pub const BRIDGE_MS: i64 = 700;
/// The longest between two sightings that is still predicted.
pub const LINE_MS: i64 = 10_000;
/// How long someone is predicted from a sighting on one side only.
pub const AHEAD_MS: i64 = 8_000;
/// How far back a player's usual place is taken from.
pub const USUAL_MS: i64 = 60_000;

/// How near in time sightings count when the jitter between them is taken out.
const STEADY_MS: f32 = 60.0;
/// Seconds over which a player's last movement dies away.
const COAST_S: f32 = 0.5;
/// Seconds over which the guess drifts to where they usually are.
const DRIFT_S: f32 = 8.0;
/// No more than this many of a team are shown when some are guesses.
const ON_COURT: usize = 6;

/// A box's score where its place is a guess.
pub const PREDICTED: f32 = -2.0;

/// Where one person was seen, in time order.
pub struct Path<const N: usize> {
    t: Vec<i64>,
    v: Vec<[f32; N]>,
}

fn mix<const N: usize>(a: [f32; N], b: [f32; N], along: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * along)
}

impl<const N: usize> Path<N> {
    pub fn new(mut seen: Vec<(i64, [f32; N])>) -> Self {
        seen.sort_by_key(|s| s.0);
        seen.dedup_by_key(|s| s.0);
        let (t, v) = seen.into_iter().unzip();
        Path { t, v }
    }

    /// The same without the jitter from one sighting to the next: each is put on
    /// a straight line fitted to those around it, the nearer counting more.
    pub fn steadied(self) -> Self {
        let near = (3.0 * STEADY_MS) as i64;
        let v = (0..self.t.len())
            .map(|i| {
                let from = self.t.partition_point(|&u| u < self.t[i] - near);
                let to = self.t.partition_point(|&u| u <= self.t[i] + near);
                std::array::from_fn(|c| {
                    let [mut w, mut d, mut dd, mut y, mut dy] = [0.0f32; 5];
                    for j in from..to {
                        let off = (self.t[j] - self.t[i]) as f32;
                        let counts = (-0.5 * (off / STEADY_MS).powi(2)).exp();
                        w += counts;
                        d += counts * off;
                        dd += counts * off * off;
                        y += counts * self.v[j][c];
                        dy += counts * off * self.v[j][c];
                    }
                    let spread = w * dd - d * d;
                    if spread > 1e-3 { (dd * y - d * dy) / spread } else { self.v[i][c] }
                })
            })
            .collect();
        Path { t: self.t, v }
    }

    /// The sighting at or before `t` and the next after it.
    fn around(&self, t: i64) -> (Option<usize>, Option<usize>) {
        let after = self.t.partition_point(|&u| u <= t);
        (after.checked_sub(1), (after < self.t.len()).then_some(after))
    }

    /// Straight between two sightings no more than `gap` apart, or at one.
    pub fn line(&self, t: i64, gap: i64) -> Option<[f32; N]> {
        let (Some(i), next) = self.around(t) else { return None };
        if self.t[i] == t {
            return Some(self.v[i]);
        }
        let j = next?;
        let span = self.t[j] - self.t[i];
        (span <= gap).then(|| mix(self.v[i], self.v[j], (t - self.t[i]) as f32 / span as f32))
    }

    /// As `line`, along a curve through the sightings that heads through each one
    /// the way those either side of it say.
    pub fn curve(&self, t: i64, gap: i64) -> Option<[f32; N]> {
        let (Some(i), next) = self.around(t) else { return None };
        if self.t[i] == t {
            return Some(self.v[i]);
        }
        let j = next?;
        let span = self.t[j] - self.t[i];
        if span > gap {
            return None;
        }
        // Change per millisecond through sighting `k`, where it has near neighbours.
        let heading = |k: usize, c: usize| {
            let (before, after) = (k.checked_sub(1)?, k + 1);
            let near = after < self.t.len() && self.t[k] - self.t[before] <= gap && self.t[after] - self.t[k] <= gap;
            near.then(|| (self.v[after][c] - self.v[before][c]) / (self.t[after] - self.t[before]) as f32)
        };
        let u = (t - self.t[i]) as f32 / span as f32;
        let (u2, u3) = (u * u, u * u * u);
        Some(std::array::from_fn(|c| {
            let (p0, p1) = (self.v[i][c], self.v[j][c]);
            let straight = (p1 - p0) / span as f32;
            let m0 = heading(i, c).unwrap_or(straight);
            let m1 = heading(j, c).unwrap_or(straight);
            (2.0 * u3 - 3.0 * u2 + 1.0) * p0
                + (u3 - 2.0 * u2 + u) * span as f32 * m0
                + (-2.0 * u3 + 3.0 * u2) * p1
                + (u3 - u2) * span as f32 * m1
        }))
    }

    /// Whether whoever was at the sighting before `t` could have been at the one
    /// after it; if not they are two different things and nothing goes between.
    fn possible(&self, t: i64, could: impl Fn([f32; N], [f32; N], i64) -> bool) -> bool {
        match self.around(t) {
            (Some(i), Some(j)) => could(self.v[i], self.v[j], self.t[j] - self.t[i]),
            _ => true,
        }
    }
}

fn paths(seen: BTreeMap<u16, Vec<(i64, [f32; 4])>>) -> BTreeMap<u16, Path<4>> {
    seen.into_iter().map(|(person, rows)| (person, Path::new(rows))).collect()
}

/// Where each person was from `from_ms` to `to_ms` in a file that was brought in.
pub fn seen_in_file(x: &External, from_ms: i64, to_ms: i64) -> BTreeMap<u16, Path<4>> {
    let mut seen: BTreeMap<u16, Vec<(i64, [f32; 4])>> = BTreeMap::new();
    let start = x.players.partition_point(|p| p.t_ms < from_ms);
    for p in x.players[start..].iter().take_while(|p| p.t_ms <= to_ms) {
        if let (Some(id), Some(bbox)) = (p.id, p.bbox) {
            seen.entry(person_of(id)).or_default().push((p.t_ms, bbox));
        }
    }
    paths(seen)
}

/// The same in the analysis, from each segment that reaches into the stretch.
pub fn seen_in_tracks(library: &Library, id: i64, from_ms: i64, to_ms: i64) -> Result<BTreeMap<u16, Path<4>>> {
    let mut seen: BTreeMap<u16, Vec<(i64, [f32; 4])>> = BTreeMap::new();
    for segment in library.segments(id)? {
        if segment.last_ms < from_ms || segment.first_ms > to_ms {
            continue;
        }
        let tracks = library.read_segment(id, segment.n)?;
        let who = library.identity_segment(id, segment.n)?;
        for (p, &(person, _)) in tracks.people.iter().zip(&who) {
            if person > 0 && let Some(&t) = tracks.times_ms.get(p.frame as usize) {
                seen.entry(person).or_default().push((t, [p.x1, p.y1, p.x2, p.y2]));
            }
        }
    }
    Ok(paths(seen))
}

/// Glides and predicts over the boxes to be drawn on a stretch of pictures.
/// `seen` is where each person was found, here and either side of the stretch. A
/// screen draws the newest picture that has any box, so every picture is given
/// everybody's: held from the last look as the screen would have held them
/// (`hold_ms`), moved along their path, or guessed.
pub fn over_drawing(boxes: &mut Vec<BoxAt>, times: &[i64], seen: &BTreeMap<u16, Path<4>>, smooth: bool, predict: bool, hold_ms: i64, aspect: f32) {
    let mut here: Vec<Vec<BoxAt>> = vec![Vec::new(); times.len()];
    let mut sure: BTreeMap<u16, f32> = BTreeMap::new();
    for &b in boxes.iter() {
        if let Some(picture) = here.get_mut(b[0] as usize) {
            picture.push(b);
            if b[6] > 0.0 {
                sure.entry(b[6] as u16).or_insert(b[7]);
            }
        }
    }
    boxes.clear();
    let mut last: Option<usize> = None;
    for (i, &t) in times.iter().enumerate() {
        if !here[i].is_empty() {
            last = Some(i);
        }
        let frame = i as f32;
        let mut shown: Vec<BoxAt> = last
            .filter(|&l| t - times[l] <= hold_ms)
            .map_or_else(Vec::new, |l| here[l].iter().map(|&b| [frame, b[1], b[2], b[3], b[4], b[5], b[6], b[7]]).collect());
        for (&person, path) in seen {
            let mine = shown.iter().position(|b| b[6] == f32::from(person));
            let certainty = sure.get(&person).copied().unwrap_or(100.0);
            let could = |a, b, gap| person_could(a, b, gap, aspect);
            if smooth
                && path.possible(t, could)
                && let Some([x1, y1, x2, y2]) = path.curve(t, BRIDGE_MS)
            {
                match mine {
                    Some(k) => shown[k][1..5].copy_from_slice(&[x1, y1, x2, y2]),
                    None => shown.push([frame, x1, y1, x2, y2, 1.0, f32::from(person), certainty]),
                }
            } else if predict
                && mine.is_none()
                && path.possible(t, could)
                && let Some([x1, y1, x2, y2]) = path.line(t, LINE_MS)
            {
                shown.push([frame, x1, y1, x2, y2, PREDICTED, f32::from(person), certainty]);
            }
        }
        boxes.extend(shown);
    }
}

/// Where one player was on the court at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub t_ms: i64,
    pub person: u16,
    pub team: u8,
    /// Metres across and along the court.
    pub at: [f32; 2],
    pub predicted: bool,
}

/// Where a player who isn't seen at `t` probably is, and how long it is since
/// or until they were.
fn guess(path: &Path<2>, t: i64) -> Option<([f32; 2], i64)> {
    let (before, after) = path.around(t);
    if let (Some(i), Some(j)) = (before, after)
        && path.t[j] - path.t[i] <= LINE_MS
    {
        return Some((path.line(t, LINE_MS)?, (t - path.t[i]).min(path.t[j] - t)));
    }
    // From one side only, whichever sighting is nearer in time.
    let (k, away) = [(before, 1), (after, -1)]
        .into_iter()
        .filter_map(|(k, away)| Some((k?, away)))
        .filter(|&(k, _)| (t - path.t[k]).abs() <= AHEAD_MS)
        .min_by_key(|&(k, _)| (t - path.t[k]).abs())?;
    let (when, last) = (path.t[k], path.v[k]);
    let gone = (t - when).abs();
    let s = gone as f32 / 1000.0;
    // Which way they were going as they went out of sight, per second.
    let going = path.line(when - away * 500, BRIDGE_MS).map_or([0.0; 2], |had| [(last[0] - had[0]) / 0.5, (last[1] - had[1]) / 0.5]);
    let carry = COAST_S * (1.0 - (-s / COAST_S).exp());
    let coasted = [last[0] + going[0] * carry, last[1] + going[1] * carry];
    let (from, to) = if away > 0 { (when - USUAL_MS, when) } else { (when, when + USUAL_MS) };
    let seen = &path.v[path.t.partition_point(|&u| u < from)..path.t.partition_point(|&u| u <= to)];
    let usual = if seen.len() < 3 {
        last
    } else {
        std::array::from_fn(|c| {
            let mut all: Vec<f32> = seen.iter().map(|p| p[c]).collect();
            all.sort_by(f32::total_cmp);
            all[all.len() / 2]
        })
    };
    let [x, y] = mix(coasted, usual, 1.0 - (-s / DRIFT_S).exp());
    Some(([x.clamp(-3.0, 12.0), y.clamp(-3.0, 21.0)], gone))
}

/// Where everyone is every tenth of a second from `from_ms` to `to_ms`: those
/// seen, placed along their paths, and with `predict` those who aren't. A team
/// is not given more guesses than it has places left on the court.
pub fn over_court(players: &[(u16, u8, Path<2>)], from_ms: i64, to_ms: i64, predict: bool) -> Vec<Placed> {
    let mut out = Vec::new();
    for t_ms in (from_ms..=to_ms).step_by(100) {
        let mut on_court: BTreeMap<u8, usize> = BTreeMap::new();
        let mut unseen = Vec::new();
        for &(person, team, ref path) in players {
            let seen = path.curve(t_ms, BRIDGE_MS).or_else(|| {
                let (before, after) = path.around(t_ms);
                let near = [before, after].into_iter().flatten().min_by_key(|&k| (path.t[k] - t_ms).abs())?;
                ((path.t[near] - t_ms).abs() <= 200).then(|| path.v[near])
            });
            match seen {
                Some(at) => {
                    *on_court.entry(team).or_default() += 1;
                    out.push(Placed { t_ms, person, team, at, predicted: false });
                }
                None if predict => {
                    if let Some((at, gone)) = guess(path, t_ms) {
                        unseen.push((gone, person, team, at));
                    }
                }
                None => {}
            }
        }
        // Those out of sight for the shortest are the likeliest to be there still.
        unseen.sort_by_key(|u| (u.0, u.1));
        for (_, person, team, at) in unseen {
            let had = on_court.entry(team).or_default();
            if *had < ON_COURT {
                *had += 1;
                out.push(Placed { t_ms, person, team, at, predicted: true });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_goes_through_the_sightings_and_keeps_an_even_walk_even() {
        let path = Path::new(vec![(0, [0.0]), (200, [2.0]), (400, [4.0]), (600, [6.0])]);
        for t in [0, 50, 200, 330, 599, 600] {
            assert!((path.curve(t, BRIDGE_MS).unwrap()[0] - t as f32 / 100.0).abs() < 1e-4, "{t}");
        }
        assert_eq!(path.curve(601, BRIDGE_MS), None);
        // A turn is rounded, but the sighting at it is still passed through.
        let turn = Path::new(vec![(0, [0.0]), (200, [2.0]), (400, [0.0])]);
        assert_eq!(turn.curve(200, BRIDGE_MS), Some([2.0]));
        assert!(turn.curve(100, BRIDGE_MS).unwrap()[0] > 1.0);
        // Not across a hole.
        assert_eq!(Path::new(vec![(0, [0.0]), (900, [1.0])]).curve(400, BRIDGE_MS), None);
    }

    #[test]
    fn steadying_takes_out_jitter_and_leaves_sparse_sightings_alone() {
        let jittery = Path::new((0..20).map(|i| (i * 50, [if i % 2 == 0 { 1.0 } else { -1.0 }])).collect());
        assert!(jittery.steadied().v[10][0].abs() < 0.6);
        let sparse = Path::new(vec![(0, [0.0]), (200, [5.0]), (400, [0.0])]);
        assert!((sparse.steadied().v[1][0] - 5.0).abs() < 0.05);
    }

    fn box_at(x: f32) -> [f32; 4] {
        [x, 0.3, x + 0.05, 0.6]
    }

    #[test]
    fn boxes_glide_between_looks_and_are_guessed_across_long_holes() {
        let times: Vec<i64> = (0..60).map(|i| i * 100).collect();
        let at = |frame: usize, person: u16, x: f32| [frame as f32, x, 0.3, x + 0.05, 0.6, 0.9, f32::from(person), 80.0];
        // Looked every 400 ms. Person 1 goes unseen from 0.8 s to 4.8 s.
        let looks = [(0, 1, 0.10), (4, 1, 0.14), (8, 1, 0.18), (48, 1, 0.58)];
        let mut boxes: Vec<BoxAt> = looks.iter().map(|&(f, p, x)| at(f, p, x)).collect();
        boxes.extend([0, 4, 8, 48].map(|f| at(f, 2, 0.8)));
        let seen: BTreeMap<u16, Path<4>> = [
            (1, Path::new(looks.iter().map(|&(f, _, x)| (times[f], box_at(x))).collect())),
            (2, Path::new([0, 4, 8, 48].map(|f| (times[f], box_at(0.8))).to_vec())),
        ]
        .into();
        over_drawing(&mut boxes, &times, &seen, true, true, 420, 9.0 / 16.0);
        let shown = |frame: usize, person: u16| boxes.iter().find(|b| b[0] as usize == frame && b[6] == f32::from(person)).copied();
        // Between looks: moved on, not held.
        assert!((shown(2, 1).unwrap()[1] - 0.12).abs() < 1e-4);
        // In the hole: a guess along the line, once the held box is let go.
        let guessed = shown(28, 1).unwrap();
        assert_eq!(guessed[5], PREDICTED);
        assert!((guessed[1] - 0.38).abs() < 1e-4, "{guessed:?}");
        assert!(shown(28, 2).is_some());
        // Without predicting they are simply not there.
        let mut plain: Vec<BoxAt> = looks.iter().map(|&(f, p, x)| at(f, p, x)).collect();
        over_drawing(&mut plain, &times, &seen, true, false, 420, 9.0 / 16.0);
        assert!(!plain.iter().any(|b| b[0] as usize == 28 && b[6] == 1.0));
    }

    #[test]
    fn the_unseen_drift_to_where_they_usually_are_and_a_team_keeps_to_six() {
        // Mostly at y = 3, last seen walking off at y = 6.
        let mut rows: Vec<(i64, [f32; 2])> = (0..100).map(|i| (i * 100, [2.0, 3.0])).collect();
        rows.extend((100..111).map(|i| (i * 100, [2.0, 3.0 + 0.3 * (i - 100) as f32])));
        let walker = vec![(1u16, 1u8, Path::new(rows))];
        let at = |t: i64| over_court(&walker, t, t, true)[0];
        assert!(!at(11_000).predicted);
        let (soon, later) = (at(11_500), at(17_000));
        assert!(soon.predicted && soon.at[1] > 6.0, "{soon:?}");
        assert!(later.at[1] < soon.at[1] && later.at[1] > 3.0, "{later:?}");
        assert!(over_court(&walker, 30_000, 30_000, true).is_empty());
        assert!(over_court(&walker, 11_500, 11_500, false).is_empty());
        // Six of a team in sight and a seventh gone: no guess for the seventh.
        let mut team: Vec<(u16, u8, Path<2>)> = (1..=6).map(|p| (p, 1, Path::new(vec![(1000, [1.0, 1.0])]))).collect();
        team.push((7, 1, Path::new(vec![(0, [1.0, 1.0])])));
        assert_eq!(over_court(&team, 1000, 1000, true).len(), 6);
    }
}
