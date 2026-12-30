//! Who stood where on one half of the court at a moment, and which of that half
//! a ball struck from somewhere could be reached in time: by the players on it,
//! or, struck at it from the other side, past them and their block.
//!
//! A player reaches a spot if they can be within arm's reach of it before the
//! ball comes down there: a quarter of a second to read it, then moving as
//! quickly as that player does (`athlete`). The ball's time to each spot is the measured flight's own,
//! scaled by distance, so a hard attack and a floated serve are each as quick
//! as they really were. See DECISIONS.md, "Predictive insights".

use serde::Serialize;
use ts_rs::TS;
use vball_geometry::Camera;

use super::aim::{Half, fly};
use super::athlete::Athletes;
use super::plan::REACTION_S;
use super::{V3, flown, length, sub};
use crate::technique::Boxes;

/// How far a player can play the ball from where they stand, arms out or
/// lunging, without diving.
pub const ARM_M: f64 = 0.9;
/// How high a block reaches over the net, for club players.
const BLOCK_OVER_M: f64 = 0.45;
/// How wide a blocker's hands cover, either side of them.
const BLOCK_HALF_M: f64 = 0.45;
/// How near the net a player stands to be a blocker.
pub(super) const BLOCKER_M: f64 = 1.2;
/// The squares the half is judged in.
const CELL_M: f64 = 0.5;

/// A player on the court, where they stood.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Placed {
    /// Who, or 0 when nobody is named on them.
    pub person: u16,
    pub at: [f32; 2],
    /// At the net, to block.
    pub blocking: bool,
}

/// One half of the court in squares, each with how it went for the team
/// looked at: from 1 (theirs by a second or more) to -1.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Zones {
    /// The half: -1 where y < 9, else 1.
    pub side: i8,
    /// The squares' size, and how many across and how many back from the net.
    pub cell: f32,
    pub across: u8,
    pub deep: u8,
    /// Where the ball is struck from.
    pub from: [f32; 3],
    /// Square by square, across first, from the net back: seconds to spare,
    /// more than nought is good for the team looked at, -1 is behind the block.
    pub good: Vec<f32>,
    /// The share of the half that is good.
    pub share: f32,
}

impl Zones {
    /// How it went at `p`, if it is on the half.
    pub fn at(&self, p: V3) -> Option<f32> {
        let half = Half { side: f64::from(self.side) };
        let (x, off) = (half.across(p), half.off(p));
        if !(0.0..9.0).contains(&x) || !(0.0..9.0).contains(&off) {
            return None;
        }
        let (i, j) = ((x / f64::from(self.cell)) as usize, (off / f64::from(self.cell)) as usize);
        self.good.get(j * usize::from(self.across) + i).copied()
    }
}

/// Everyone at `t_ms` and where on the floor their boxes stand.
pub(super) fn placed(boxes: &Boxes, camera: &Camera, t_ms: i64) -> Vec<(u16, V3)> {
    let nearest = boxes.frames(t_ms - 80, t_ms + 80).min_by_key(|(t, _)| (t - t_ms).abs());
    nearest
        .into_iter()
        .flat_map(|(_, all)| all)
        .filter_map(|(person, b)| {
            let pixel = [f64::from(b[0] + b[2]) / 2.0 * camera.width, f64::from(b[3]) * camera.height];
            camera.floor_point(pixel).map(|p| (*person, [p[0], p[1], 0.0]))
        })
        .collect()
}

/// The players on `half` at `t_ms`, as their boxes have them: the six nearest
/// the middle of it, within a metre of the sidelines and `deep` metres behind
/// the end line.
pub fn players(boxes: &Boxes, camera: &Camera, t_ms: i64, half: Half, deep: f64) -> Vec<Placed> {
    let mut out: Vec<(f64, Placed)> = Vec::new();
    for (person, p) in placed(boxes, camera, t_ms) {
        let (x, off) = (half.across(p), half.off(p));
        if !(-1.0..=10.0).contains(&x) || !(-0.3..=9.0 + deep).contains(&off) {
            continue;
        }
        if out.iter().any(|(_, q)| (f64::from(q.at[0]) - p[0]).hypot(f64::from(q.at[1]) - p[1]) < 0.35) {
            continue;
        }
        let middle = (x - 4.5).hypot(off - 4.5);
        out.push((middle, Placed { person, at: [p[0] as f32, p[1] as f32], blocking: off <= BLOCKER_M }));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().take(6).map(|(_, p)| p).collect()
}

/// The time `player` needs to be within reach of `p`, at their own pace.
fn time_to(player: &Placed, own: &Athletes, p: V3) -> f64 {
    let d = (f64::from(player.at[0]) - p[0]).hypot(f64::from(player.at[1]) - p[1]);
    let own = own.of(player.person);
    REACTION_S + own.passing().time((d - own.arm()).max(0.0))
}

/// Seconds the ball takes from `from` to `p`, as quick as `flown` metres took
/// `took` seconds.
fn ball_time(from: V3, p: V3, flown: f64, took: f64) -> f64 {
    took * length(sub(p, from)) / flown.max(0.5)
}

fn squares(half: Half, mut judge: impl FnMut(V3) -> f64, from: V3) -> Zones {
    let n = (9.0 / CELL_M) as usize;
    let mut good = Vec::with_capacity(n * n);
    for j in 0..n {
        for i in 0..n {
            let p = half.place((i as f64 + 0.5) * CELL_M, (j as f64 + 0.5) * CELL_M, 0.4);
            good.push(judge(p).clamp(-1.0, 1.0) as f32);
        }
    }
    let share = good.iter().filter(|g| **g > 0.0).count() as f32 / good.len() as f32;
    Zones {
        side: if half.side < 0.0 { -1 } else { 1 },
        cell: CELL_M as f32,
        across: n as u8,
        deep: n as u8,
        from: from.map(|v| v as f32),
        good,
        share,
    }
}

/// How well `players` cover their half, `half`, against a ball struck from
/// `from` that took `took` seconds to go `flown` metres: good where one of them
/// gets there first.
pub fn cover(half: Half, players: &[Placed], own: &Athletes, from: V3, flown: f64, took: f64) -> Zones {
    squares(
        half,
        |p| {
            let first = players.iter().map(|q| time_to(q, own, p)).fold(f64::INFINITY, f64::min);
            ball_time(from, p, flown, took) - first
        },
        from,
    )
}

/// Where an attack from `from` on to `half`, as quick as `flown` metres in
/// `took` seconds, would find open court past `players`: good where none of
/// them gets there first and the block doesn't cover it.
pub fn open(half: Half, players: &[Placed], own: &Athletes, from: V3, flown: f64, took: f64, net: f64) -> Zones {
    let us = Half { side: -half.side };
    squares(
        half,
        |p| {
            // Straight past the net: where and how high it crosses.
            let (a, b) = (us.off(from).max(0.0), half.off(p));
            let k = a / (a + b).max(1e-6);
            let over = from[2] + (p[2] - from[2]) * k;
            let across = from[0] + (p[0] - from[0]) * k;
            let blocked = players
                .iter()
                .filter(|q| q.blocking)
                .any(|q| (across - f64::from(q.at[0])).abs() <= BLOCK_HALF_M && over <= net + BLOCK_OVER_M);
            if blocked {
                return -1.0;
            }
            let first = players.iter().filter(|q| !q.blocking).map(|q| time_to(q, own, p)).fold(f64::INFINITY, f64::min);
            first - ball_time(from, p, flown, took)
        },
        from,
    )
}

/// A ball's radius.
const BALL_R: f64 = 0.105;
/// The least room a better attack leaves over the tape: a shot that has to
/// skim it isn't one to advise.
const OVER_TAPE_M: f64 = 0.2;
/// How far in from the lines it is aimed, at the least.
const INSIDE_M: f64 = 1.0;
/// How far a hitter can turn the ball from the way they came in, in degrees,
/// before it costs: straight on and across the body come easily.
const EASY_TURN: f64 = 35.0;
/// The slowest a better attack is slowed to, to get over the net.
const SLOWEST: f64 = 9.0;

/// An attack that finds open court.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    /// Where it lands.
    pub to: V3,
    /// How it leaves the hand, in metres a second, and how long it flies.
    pub v: V3,
    pub lasts: f64,
    /// How long before the first defender could be there.
    pub spare: f64,
}

/// The best attack from `from` on to `half` at up to `speed` metres a second:
/// flown with the ball's own drag, over the tape, past the block, well inside
/// the lines, not far round from `way`, the way they came in, and landing with
/// the most time to spare on the defenders. Slowed only as far as it takes to
/// get over the net.
pub fn shot(half: Half, players: &[Placed], own: &Athletes, from: V3, way: V3, speed: f64, net: f64) -> Option<Shot> {
    let us = Half { side: -half.side };
    if us.off(from) < 0.1 {
        return None;
    }
    let n = (9.0 / CELL_M) as usize;
    let mut best: Option<(f64, Shot)> = None;
    for j in 1..n - 1 {
        for i in 1..n - 1 {
            let to = half.place((i as f64 + 0.5) * CELL_M, (j as f64 + 0.5) * CELL_M, BALL_R);
            let mut quick = speed;
            while quick >= SLOWEST - 1e-9 {
                if let Some(s) = over(half, players, own, from, to, quick, net) {
                    // Nothing much is gained past half a second; then safer inside the lines.
                    let edge = half.across(to).min(9.0 - half.across(to)).min(9.0 - half.off(to));
                    if edge < INSIDE_M {
                        break;
                    }
                    let round = (super::turned(sub(to, from), way) - EASY_TURN).max(0.0) / 45.0;
                    let worth = s.spare.min(0.5) + 0.12 * edge.min(1.5) - 0.4 * round;
                    if s.spare > 0.0 && best.as_ref().is_none_or(|b| worth > b.0) {
                        best = Some((worth, s));
                    }
                    break;
                }
                quick -= 1.5;
            }
        }
    }
    best.map(|b| b.1)
}

/// A flight from `from` down to `to` at `quick`, if it clears the net and block.
fn over(half: Half, players: &[Placed], own: &Athletes, from: V3, to: V3, quick: f64, net: f64) -> Option<Shot> {
    let way = [to[0] - from[0], to[1] - from[1]];
    let far = way[0].hypot(way[1]);
    let dir = [way[0] / far, way[1] / far];
    let thrown = |pitch: f64| [dir[0] * quick * pitch.cos(), dir[1] * quick * pitch.cos(), quick * pitch.sin()];
    // Of the angles that reach it, the flattest: found between straight at the
    // floor there and as far up as still carries further.
    let mut low = ((to[2] - from[2]) / far).atan();
    let mut high = 0.6;
    if fly(from, thrown(high), to[2])?.1 < far {
        return None;
    }
    for _ in 0..18 {
        let mid = (low + high) / 2.0;
        if fly(from, thrown(mid), to[2])?.1 < far { low = mid } else { high = mid }
    }
    let v = thrown(high);
    let (_, _, lasts) = fly(from, v, to[2])?;
    let path = flown(0, from, v, lasts);
    let (a, b) = path.windows(2).map(|w| (w[0].1, w[1].1)).find(|(a, b)| (f64::from(a[1]) - 9.0) * (f64::from(b[1]) - 9.0) <= 0.0)?;
    let k = (9.0 - f64::from(a[1])) / (f64::from(b[1]) - f64::from(a[1])).abs().max(1e-9).copysign(f64::from(b[1]) - f64::from(a[1]));
    let x = f64::from(a[0]) + f64::from(b[0] - a[0]) * k;
    let z = f64::from(a[2]) + f64::from(b[2] - a[2]) * k;
    if z < net + BALL_R + OVER_TAPE_M || !(0.15..=8.85).contains(&x) {
        return None;
    }
    let blocked = players.iter().any(|q| q.blocking && (x - f64::from(q.at[0])).abs() <= BLOCK_HALF_M + BALL_R && z <= net + BLOCK_OVER_M + BALL_R);
    if blocked {
        return None;
    }
    let first = players.iter().filter(|q| !q.blocking).map(|q| time_to(q, own, to)).fold(f64::INFINITY, f64::min);
    debug_assert!(half.off(to) > 0.0);
    Some(Shot { to, v, lasts, spare: (first - lasts).min(9.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_court_is_away_from_the_defenders_and_behind_no_block() {
        // Attacking from y < 9 onto the far half.
        let far = Half { side: 1.0 };
        let defenders = [
            Placed { person: 1, at: [1.5, 15.0], blocking: false },
            Placed { person: 2, at: [7.5, 15.0], blocking: false },
            Placed { person: 3, at: [1.0, 9.4], blocking: true },
        ];
        let own = Athletes::alike(1.0);
        let hit = [1.0, 8.0, 3.0];
        let zones = open(far, &defenders, &own, hit, 8.0, 0.5, 2.43);
        // Behind the blocker, straight on from the hit: blocked.
        assert_eq!(zones.at([1.3, 10.8, 0.0]), Some(-1.0));
        // At a defender's feet: theirs.
        assert!(zones.at([7.5, 15.0, 0.0]).unwrap() < 0.0);
        // Deep in the far corner from the hitter, between and behind them: open.
        assert!(zones.at([8.0, 17.5, 0.0]).unwrap() > 0.0);
        assert!(zones.share > 0.0 && zones.share < 1.0);

        // The better attack lands in, over the net, away from everyone.
        let best = shot(far, &defenders, &own, hit, [0.3, 1.0, 0.0], 18.0, 2.43).unwrap();
        assert!(best.spare > 0.0 && far.off(best.to) > 0.5 && far.off(best.to) < 8.6);
        assert!((0.5..8.5).contains(&best.to[0]));
        let path = flown(0, hit, best.v, best.lasts);
        let end = path.last().unwrap().1;
        assert!((f64::from(end[0]) - best.to[0]).hypot(f64::from(end[1]) - best.to[1]) < 0.05, "{end:?} {:?}", best.to);
        let over = path.iter().find(|b| b.1[1] >= 9.0).unwrap().1;
        assert!(over[2] > 2.43 + 0.2, "over the tape at {}", over[2]);
        assert!(defenders.iter().all(|d| (f64::from(d.at[0]) - best.to[0]).hypot(f64::from(d.at[1]) - best.to[1]) > ARM_M));

        // Met below the tape, it still has to go over it.
        let low = shot(far, &defenders, &own, [4.5, 5.0, 2.0], [0.0, 1.0, 0.0], 18.0, 2.43).unwrap();
        let path = flown(0, [4.5, 5.0, 2.0], low.v, low.lasts);
        assert!(path.iter().find(|b| b.1[1] >= 9.0).unwrap().1[2] > 2.43 + 0.1);

        // The same players cover their own half against a slow ball.
        let cover = cover(far, &defenders, &own, [4.5, 0.0, 3.0], 15.0, 1.5);
        assert!(cover.at([7.5, 15.0, 0.0]).unwrap() > 0.0);

        // Slower defenders leave more of it open, and cover less.
        let slow = Athletes::alike(0.8);
        assert!(open(far, &defenders, &slow, hit, 8.0, 0.9, 2.43).share > open(far, &defenders, &own, hit, 8.0, 0.9, 2.43).share);
        let quick = Athletes::alike(1.0).with(2, |a| a.pace = 1.15);
        let near = [7.5, 12.0, 0.0];
        assert!(open(far, &defenders, &quick, hit, 8.0, 0.5, 2.43).at(near) <= zones.at(near));
    }
}
