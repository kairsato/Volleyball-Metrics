//! Filling in where the ball or a player wasn't seen, between two sightings. It
//! is asked for per match, and only changes what is shown and measured from where
//! people stood: rallies and touches are still found from what was seen.
//!
//! The limits come from hiding stretches that had been seen in two matches and
//! filling them again. Within half a second the ball is put within 40 pixels (of
//! a picture 1920 wide) four times in five; at 750 ms, less than half the time.
//! Within two seconds a player is put within 0.55 m nine times in ten. The speed
//! limits refuse under 1 in 100 real movements.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use vball_events::touch::Player;

use crate::external::PlayerRow;

/// The longest the ball may go unseen and still be filled in.
pub const BALL_GAP_MS: i64 = 500;
/// The longest a player may go unseen and still be filled in.
pub const PLAYER_GAP_MS: i64 = 2000;

/// Picture, x, y, models that saw it, and whether it was filled in.
pub type BallAt = [f32; 5];
/// Picture, the box, its score (-1 where filled across a hole), person or 0, how sure.
pub type BoxAt = [f32; 8];

/// Whether the ball could have got from one place to the other in the time.
fn ball_could(a: [f32; 2], b: [f32; 2], gap_ms: i64, aspect: f32) -> bool {
    let moved = ((b[0] - a[0]) * 1920.0).hypot((b[1] - a[1]) * 1920.0 * aspect);
    moved <= 60.0 + 3.0 * gap_ms as f32
}

/// Whether someone could have walked or run from one box to the other in the
/// time. A box's height stands in for a person's, so no court is needed.
pub(crate) fn person_could(a: [f32; 4], b: [f32; 4], gap_ms: i64, aspect: f32) -> bool {
    let across = ((b[0] + b[2]) - (a[0] + a[2])) / 2.0;
    let down = (b[3] - a[3]) * aspect;
    let tall = ((a[3] - a[1]) + (b[3] - b[1])) / 2.0 * aspect;
    tall > 0.0 && across.hypot(down) / tall * 1.7 <= 1.0 + 3.0 * gap_ms as f32 / 1000.0
}

fn mix<const N: usize>(a: [f32; N], b: [f32; N], along: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * along)
}

/// Fills the ball in, picture by picture, between two sightings in one rally.
pub fn ball(balls: &mut Vec<BallAt>, times: &[i64], rallies: &[(i64, i64)], aspect: f32) {
    balls.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut added = Vec::new();
    for pair in balls.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (from, to) = (a[0] as usize, b[0] as usize);
        let (Some(&t0), Some(&t1)) = (times.get(from), times.get(to)) else { continue };
        if to <= from + 1
            || t1 - t0 > BALL_GAP_MS
            || !rallies.iter().any(|&(start, end)| start <= t0 && t1 <= end)
            || !ball_could([a[1], a[2]], [b[1], b[2]], t1 - t0, aspect)
        {
            continue;
        }
        for (i, &t) in times.iter().enumerate().take(to).skip(from + 1) {
            let along = (t - t0) as f32 / (t1 - t0).max(1) as f32;
            let [x, y] = mix([a[1], a[2]], [b[1], b[2]], along);
            added.push([i as f32, x, y, 0.0, 1.0]);
        }
    }
    balls.extend(added);
    balls.sort_by(|a, b| a[0].total_cmp(&b[0]));
}

/// Fills players in, picture by picture. A screen draws the newest picture that
/// has any box, so every picture given one is given everybody's: those filled in,
/// and those still held from the last sighting. `hold_ms` is how long that is.
pub fn boxes(boxes: &mut Vec<BoxAt>, times: &[i64], hold_ms: i64, aspect: f32) {
    let mut seen: Vec<Vec<BoxAt>> = vec![Vec::new(); times.len()];
    let mut of: BTreeMap<u16, Vec<BoxAt>> = BTreeMap::new();
    for &b in boxes.iter() {
        let Some(here) = seen.get_mut(b[0] as usize) else { continue };
        here.push(b);
        if b[6] > 0.0 {
            of.entry(b[6] as u16).or_default().push(b);
        }
    }
    let mut filled: Vec<Vec<BoxAt>> = vec![Vec::new(); times.len()];
    for sightings in of.values_mut() {
        sightings.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for pair in sightings.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (from, to) = (a[0] as usize, b[0] as usize);
            let gap = times[to] - times[from];
            let place = |p: BoxAt| [p[1], p[2], p[3], p[4]];
            if to <= from + 1 || gap > PLAYER_GAP_MS || !person_could(place(a), place(b), gap, aspect) {
                continue;
            }
            // Between two ordinary looks it is only smoothing; longer is a hole.
            let hole = gap > hold_ms * 3 / 2;
            for i in from + 1..to {
                let [x1, y1, x2, y2] = mix(place(a), place(b), (times[i] - times[from]) as f32 / gap.max(1) as f32);
                filled[i].push([i as f32, x1, y1, x2, y2, if hole { -1.0 } else { a[5] }, a[6], a[7].min(b[7])]);
            }
        }
    }
    boxes.clear();
    let mut last: Option<usize> = None;
    for i in 0..times.len() {
        let had: HashSet<u16> = seen[i].iter().map(|b| b[6] as u16).filter(|&p| p > 0).collect();
        let extra: Vec<BoxAt> = filled[i].iter().filter(|b| !had.contains(&(b[6] as u16))).copied().collect();
        if !seen[i].is_empty() {
            boxes.extend(&seen[i]);
            boxes.extend(extra);
            last = Some(i);
        } else if !extra.is_empty() {
            let moved: HashSet<u16> = extra.iter().map(|b| b[6] as u16).collect();
            if let Some(held) = last.filter(|&l| times[i] - times[l] <= hold_ms) {
                for &b in seen[held].iter().filter(|b| !moved.contains(&(b[6] as u16))) {
                    boxes.push([i as f32, b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                }
            }
            boxes.extend(extra);
        }
    }
}

/// Where rows are to be added: the sighting before, the one after, the time and
/// how far along between them. Rows are added as often as people are usually
/// looked for, and only where someone went unseen for longer than that.
fn holes<T>(rows: &[T], aspect: f32, of: impl Fn(&T) -> Option<(u32, i64, [f32; 4])>) -> Vec<(usize, usize, i64, f32)> {
    let looked: BTreeSet<i64> = rows.iter().filter_map(|r| Some(of(r)?.1)).collect();
    let mut gaps: Vec<i64> = looked.iter().zip(looked.iter().skip(1)).map(|(a, b)| b - a).collect();
    gaps.sort_unstable();
    let Some(&step) = gaps.get(gaps.len().saturating_sub(1) / 2) else { return Vec::new() };
    let mut last: BTreeMap<u32, usize> = BTreeMap::new();
    let mut out = Vec::new();
    // Rows come in time order.
    for (i, row) in rows.iter().enumerate() {
        let Some((person, t, bbox)) = of(row) else { continue };
        if let Some(before) = last.insert(person, i)
            && let Some((_, t0, had)) = of(&rows[before])
            && t - t0 > step * 3 / 2
            && t - t0 <= PLAYER_GAP_MS
            && person_could(had, bbox, t - t0, aspect)
        {
            let mut at = t0 + step;
            while at < t - step / 2 {
                out.push((before, i, at, (at - t0) as f32 / (t - t0) as f32));
                at += step;
            }
        }
    }
    out
}

/// Fills the holes in where players stood. Nobody unknown (0) is filled.
pub fn players(rows: &mut Vec<Player>, aspect: f32) {
    let added: Vec<Player> = holes(rows, aspect, |p| (p.person > 0).then_some((u32::from(p.person), p.t_ms, p.bbox)))
        .into_iter()
        .map(|(a, b, t_ms, along)| Player {
            t_ms,
            bbox: mix(rows[a].bbox, rows[b].bbox, along),
            person: rows[a].person,
            at: mix(rows[a].at, rows[b].at, along),
        })
        .collect();
    rows.extend(added);
    rows.sort_by_key(|p| p.t_ms);
}

/// The same for the players of a file that was brought in.
pub fn player_rows(rows: &mut Vec<PlayerRow>, aspect: f32) {
    let added: Vec<PlayerRow> = holes(rows, aspect, |p| Some((p.id?, p.t_ms, p.bbox?)))
        .into_iter()
        .map(|(a, b, t_ms, along)| {
            let (before, after) = (&rows[a], &rows[b]);
            PlayerRow {
                t_ms,
                id: before.id,
                bbox: before.bbox.zip(after.bbox).map(|(x, y)| mix(x, y, along)),
                at_m: before.at_m.zip(after.at_m).map(|(x, y)| mix(x, y, along)),
                keypoints: None,
                keypoints_m: None,
            }
        })
        .collect();
    rows.extend(added);
    rows.sort_by_key(|p| p.t_ms);
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f32 = 9.0 / 16.0;

    #[test]
    fn the_ball_is_filled_only_in_rallies_across_short_and_possible_holes() {
        let times: Vec<i64> = (0..100).map(|i| i * 100).collect();
        let at = |frame: usize, x: f32| [frame as f32, x, 0.5, 2.0, 0.0];
        // 400 ms in a rally; 600 ms in it; then 400 ms outside any rally.
        let mut balls = vec![at(0, 0.1), at(4, 0.3), at(10, 0.4), at(20, 0.4), at(24, 0.5)];
        ball(&mut balls, &times, &[(0, 1500)], WIDE);
        let frames: Vec<usize> = balls.iter().map(|b| b[0] as usize).collect();
        assert_eq!(frames, [0, 1, 2, 3, 4, 10, 20, 24]);
        assert!((balls[2][1] - 0.2).abs() < 1e-6 && balls[2][4] == 1.0);
        // Right across the picture in a tenth of a second isn't the same ball.
        let mut jumped = vec![at(0, 0.05), at(2, 0.95)];
        ball(&mut jumped, &times, &[(0, 1500)], WIDE);
        assert_eq!(jumped.len(), 2);
    }

    #[test]
    fn a_player_is_filled_between_two_sightings_and_the_others_stay_drawn() {
        let times: Vec<i64> = (0..40).map(|i| i * 100).collect();
        let at = |frame: usize, person: u16, x: f32| [frame as f32, x, 0.2, x + 0.05, 0.6, 0.9, f32::from(person), 80.0];
        // Person 1 goes unseen for 400 ms; person 2 is seen once; person 3 is gone too long.
        let mut all = vec![at(0, 1, 0.1), at(0, 2, 0.7), at(0, 3, 0.4), at(4, 1, 0.2), at(30, 3, 0.4)];
        boxes(&mut all, &times, 100, WIDE);
        let people = |frame: usize| {
            let mut who: Vec<u16> = all.iter().filter(|b| b[0] as usize == frame).map(|b| b[6] as u16).collect();
            who.sort_unstable();
            who
        };
        assert_eq!(people(0), [1, 2, 3]);
        assert_eq!(people(1), [1, 2, 3]);
        assert_eq!(people(2), [1]);
        assert_eq!(people(4), [1]);
        assert!(people(20).is_empty());
        let middle = all.iter().find(|b| b[0] == 2.0).unwrap();
        assert!((middle[1] - 0.15).abs() < 1e-6 && middle[5] == -1.0);
    }

    #[test]
    fn places_on_the_court_are_filled_at_the_usual_rate() {
        let here = |t_ms: i64, person: u16, x: f32| Player { t_ms, bbox: [0.4, 0.2, 0.45, 0.6], person, at: [x, 3.0] };
        let mut rows = vec![here(0, 1, 1.0), here(100, 1, 1.0), here(200, 1, 1.0), here(600, 1, 3.0), here(3000, 1, 3.0)];
        players(&mut rows, WIDE);
        let times: Vec<i64> = rows.iter().map(|p| p.t_ms).collect();
        assert_eq!(times, [0, 100, 200, 300, 400, 500, 600, 3000]);
        assert!((rows[4].at[0] - 2.0).abs() < 1e-6);
    }
}
