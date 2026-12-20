//! Touches, found where the ball's flight changes in a way gravity doesn't
//! explain, and named by the order of play. From one camera and no body pose
//! these are guesses: who was in reach, and what the order of touches implies.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ball::Point;
use crate::flight::Flight;

/// Which half of the court.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The end nearest the camera, or the camera's right for a side view.
    Near,
    Far,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Near => Side::Far,
            Side::Far => Side::Near,
        }
    }
}

#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Serve,
    Reception,
    Set,
    Attack,
    Block,
    Dig,
    FreeBall,
}

/// A player as they appear at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Player {
    pub t_ms: i64,
    /// Box, as fractions of the picture.
    pub bbox: [f32; 4],
    /// Who it is, or 0.
    pub person: u16,
    /// Metres across and along the court.
    pub at: [f32; 2],
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Touch {
    #[ts(type = "number")]
    pub t_ms: i64,
    /// Where the ball was in the picture, as fractions.
    pub x: f32,
    pub y: f32,
    /// Who was in reach, or 0 if nobody clearly was.
    pub person: u16,
    pub side: Option<Side>,
    /// Where they stood, in metres.
    pub from: Option<[f32; 2]>,
    pub action: Action,
    /// 0 to 1.
    pub sure: f32,
    /// The ball's path from this touch, where it could be worked out.
    #[serde(default)]
    pub flight: Option<Flight>,
    /// The nearest player in reach on the near side and on the far side. Kept
    /// only while the rally is being put together.
    #[serde(skip)]
    #[ts(skip)]
    pub reach: [Option<Reach>; 2],
    /// How far along the court the ball was, judged from its flight alone: as
    /// the flight before it ended, and as the flight after it began.
    #[serde(skip)]
    #[ts(skip)]
    pub depth: [Option<f32>; 2],
    /// The toss or the serve seen again.
    #[serde(skip)]
    #[ts(skip)]
    pub serving: bool,
}

/// A player who could have touched the ball.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub person: u16,
    /// Where they stood, if their feet were in the picture.
    pub at: Option<[f32; 2]>,
    /// How far out of their box the ball was, in box heights.
    pub out: f32,
    /// Their box's height, as a share of the picture.
    pub tall: f32,
}

/// Sightings each side of a moment used to tell its speed.
const WINDOW_MS: i64 = 170;
/// The smallest change of velocity, in picture widths a second, that gravity
/// couldn't make in one window.
const KINK: f32 = 0.22;
/// Touches closer than this are one.
const APART_MS: i64 = 250;
/// How far outside a box the ball may be and still be in reach, in box heights.
const REACH: f32 = 0.45;

/// Average velocity of the points, in picture widths a second.
fn velocity(points: &[Point], aspect: f32) -> Option<[f32; 2]> {
    let (first, last) = (points.first()?, points.last()?);
    let dt = (last.t_ms - first.t_ms) as f32 / 1000.0;
    if dt < 0.04 {
        return None;
    }
    Some([(last.x - first.x) / dt, (last.y - first.y) * aspect / dt])
}

/// Moments in one stretch of play when the ball was turned: the point index and
/// how hard the turn was.
fn kinks(ball: &[Point], aspect: f32) -> Vec<(usize, f32)> {
    let mut found: Vec<(usize, f32)> = Vec::new();
    for k in 1..ball.len().saturating_sub(1) {
        let t = ball[k].t_ms;
        let a = ball.partition_point(|p| p.t_ms < t - WINDOW_MS);
        let b = ball.partition_point(|p| p.t_ms <= t + WINDOW_MS);
        let (Some(before), Some(after)) = (
            velocity(&ball[a..=k], aspect),
            velocity(&ball[k..b], aspect),
        ) else {
            continue;
        };
        let change = (after[0] - before[0]).hypot(after[1] - before[1]);
        let faster = before[0].hypot(before[1]).max(after[0].hypot(after[1]));
        if change > KINK.max(0.45 * faster) {
            found.push((k, change));
        }
    }
    // The hardest turn stands for all those close to it.
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<(usize, f32)> = Vec::new();
    for (k, change) in found {
        if kept
            .iter()
            .all(|&(j, _)| (ball[j].t_ms - ball[k].t_ms).abs() >= APART_MS)
        {
            kept.push((k, change));
        }
    }
    kept.sort_by_key(|&(k, _)| k);
    kept
}

/// Who on each side could have touched a ball at `(x, y)` at `t`, near side
/// first. Arms reach well above the head.
fn in_reach(players: &[Player], t: i64, x: f32, y: f32, aspect: f32) -> [Option<Reach>; 2] {
    let mut best: [Option<Reach>; 2] = [None, None];
    let from = players.partition_point(|p| p.t_ms < t - 100);
    for p in players[from..].iter().take_while(|p| p.t_ms <= t + 100) {
        let [x1, y1, x2, y2] = p.bbox;
        let tall = ((y2 - y1) * aspect).max(1e-3);
        let across = (x1 - x).max(x - x2).max(0.0);
        // Above the head counts for less than beside or below.
        let above = ((y1 - y) * aspect - 0.3 * tall).max(0.0);
        let below = ((y - y2) * aspect).max(0.0);
        let out = across.hypot(above.max(below)) / tall;
        let side = usize::from(p.at[1] >= 9.0);
        if out <= REACH && best[side].is_none_or(|b| out < b.out) {
            best[side] = Some(Reach {
                person: p.person,
                // Feet cut off by the bottom of the picture give no position.
                at: (y2 < 0.985).then_some(p.at),
                out,
                tall: y2 - y1,
            });
        }
    }
    best
}

/// How much more a box of half the height says than one twice as tall: a large
/// box covers much of the picture, so the ball being in it means less.
const SMALL_BOX: f32 = 1.0;
/// How often a side plays the ball again after its first, second and third
/// touch.
const AGAIN: [f32; 3] = [0.75, 0.65, 0.05];
/// How often the touch after the serve is the toss or the serve seen again.
const SERVE_AGAIN: f32 = 0.05;
const TOSS_MS: i64 = 2500;
/// A serve can't reach the other side sooner than this after it was last played.
const SERVE_FLIGHT_MS: i64 = 600;

/// A flight's own idea of where an end of it was is this far out, in metres.
const DEPTH_M: f32 = 1.5;

/// The likelihood that the near side and the far side made a touch, from who
/// was in reach and from the flights each side of it.
fn evidence(touch: &Touch) -> [f32; 2] {
    let mut out = reached(&touch.reach);
    for y in touch.depth.into_iter().flatten() {
        let near = (1.0 / (1.0 + ((y - 9.0) / DEPTH_M).exp())).clamp(0.1, 0.9);
        out = [out[0] * near, out[1] * (1.0 - near)];
    }
    out
}

fn reached(reach: &[Option<Reach>; 2]) -> [f32; 2] {
    let score = reach.map(|r| {
        r.map_or(0.0, |r| {
            (-r.out / 0.2).exp() / r.tall.max(0.02).powf(SMALL_BOX)
        })
    });
    let total = score[0] + score[1];
    if total <= 0.0 {
        return [0.5, 0.5];
    }
    [0, 1].map(|i| (score[i] / total).clamp(0.12, 0.88))
}

/// Decides which side made each touch, over the whole rally at once, from who
/// was in reach and what volleyball allows: a serve crosses the net, and a side
/// has three touches. Each touch then goes to the player in reach on that side.
pub fn settle_sides(touches: &mut [Touch], serving: Side) {
    let n = touches.len();
    if n == 0 {
        return;
    }
    let served = usize::from(serving == Side::Far);
    // States: side and touches so far in this possession, 0 for the serve.
    const STATES: usize = 8;
    let at = |side: usize, count: usize| side * 4 + count;
    let mut score = [f32::NEG_INFINITY; STATES];
    score[at(served, 0)] = 0.0;
    let mut back: Vec<[usize; STATES]> = vec![[0; STATES]; n];
    for i in 1..n {
        let seen = evidence(&touches[i]);
        let soon = touches[i].t_ms - touches[0].t_ms < TOSS_MS;
        let at_once = touches[i].t_ms - touches[i - 1].t_ms < SERVE_FLIGHT_MS;
        let mut next = [f32::NEG_INFINITY; STATES];
        for side in 0..2 {
            for count in 0..4 {
                let from = at(side, count);
                if score[from] == f32::NEG_INFINITY {
                    continue;
                }
                let mut go = |to: usize, odds: f32, played: usize| {
                    let s = score[from] + odds.ln() + seen[played].ln();
                    if s > next[to] {
                        next[to] = s;
                        back[i][to] = from;
                    }
                };
                if count == 0 && at_once {
                    // Too soon to have been received: the toss, or the serve.
                    go(at(side, 0), 1.0, side);
                } else if count == 0 {
                    go(at(1 - side, 1), 1.0 - SERVE_AGAIN, 1 - side);
                    if soon {
                        go(at(side, 0), SERVE_AGAIN, side);
                    }
                } else {
                    let again = AGAIN[count - 1];
                    go(at(side, (count + 1).min(3)), again, side);
                    go(at(1 - side, 1), 1.0 - again, 1 - side);
                }
            }
        }
        score = next;
    }
    let mut state = (0..STATES)
        .max_by(|&a, &b| score[a].total_cmp(&score[b]))
        .unwrap_or(0);
    for i in (0..n).rev() {
        let side = state / 4;
        let touch = &mut touches[i];
        touch.side = Some(if side == 0 { Side::Near } else { Side::Far });
        touch.serving = i > 0 && state % 4 == 0;
        // The first touch keeps what was found: the serve is settled apart.
        if i > 0 {
            match touch.reach[side] {
                Some(r) => (touch.person, touch.from) = (r.person, r.at),
                None => {
                    (touch.person, touch.from) = (0, None);
                    touch.sure *= 0.6;
                }
            }
            state = back[i][state];
        }
    }
    // The server, if anyone on the serving side was in reach.
    let serve = &mut touches[0];
    if let Some(r) = serve.reach[served] {
        (serve.person, serve.from) = (r.person, r.at);
    }
}

/// The turns of the ball during one rally, with whoever was in reach. Actions are
/// not yet named.
pub fn touches(ball: &[Point], players: &[Player], aspect: f32) -> Vec<Touch> {
    if ball.is_empty() {
        return Vec::new();
    }
    let mut moments: Vec<(usize, f32)> = kinks(ball, aspect);
    // The first sighting of the ball in a rally is the serve leaving the hand.
    if moments
        .first()
        .is_none_or(|&(k, _)| ball[k].t_ms - ball[0].t_ms > APART_MS)
    {
        moments.insert(0, (0, 1.0));
    }
    moments
        .into_iter()
        .map(|(k, change)| {
            let p = ball[k];
            let found = in_reach(players, p.t_ms, p.x, p.y, aspect);
            // Until the rally is looked at as a whole: whoever was closest.
            let closest = [Side::Near, Side::Far]
                .into_iter()
                .zip(found)
                .filter_map(|(side, r)| Some((side, r?)))
                .min_by(|a, b| a.1.out.total_cmp(&b.1.out));
            let reach = closest.map_or(0.0, |(_, r)| 1.0 - r.out / REACH);
            Touch {
                t_ms: p.t_ms,
                x: p.x,
                y: p.y,
                person: closest.map_or(0, |(_, r)| r.person),
                side: closest.map(|(side, _)| side),
                from: closest.and_then(|(_, r)| r.at),
                flight: None,
                reach: found,
                depth: [None, None],
                serving: false,
                action: Action::Dig,
                sure: (0.25 + 0.4 * reach + 0.35 * (change / 1.0).min(1.0)).min(0.95),
            }
        })
        // A turn with nobody near is the floor, the net or a mistake of the eye.
        .enumerate()
        .filter(|(i, t)| *i == 0 || t.side.is_some())
        .map(|(_, t)| t)
        .collect()
}

/// Names each touch from where it falls in the order of play. `serving` is who
/// served, if known.
pub fn name_actions(touches: &mut [Touch], serving: Option<Side>) {
    let mut side = serving.or_else(|| touches.first().and_then(|t| t.side));
    let mut count = 0;
    let mut last = Action::Serve;
    for i in 0..touches.len() {
        if i == 0 {
            touches[0].action = Action::Serve;
            touches[0].side = side;
            continue;
        }
        let before = side;
        let here = touches[i].side.or(side);
        let crossed = here != before;
        let action = if crossed {
            count = 1;
            match last {
                Action::Serve => Action::Reception,
                Action::Attack => {
                    // Sent straight back from the net: a block.
                    let at_net = touches[i].from.is_some_and(|p| (p[1] - 9.0).abs() < 1.5);
                    let quick = touches[i].t_ms - touches[i - 1].t_ms < 500;
                    if at_net && quick {
                        Action::Block
                    } else {
                        Action::Dig
                    }
                }
                _ => Action::FreeBall,
            }
        } else {
            count += 1;
            match (last, count) {
                // A block doesn't count among a side's three.
                (Action::Block, _) => {
                    count = 1;
                    Action::Dig
                }
                (_, 2) => Action::Set,
                _ => Action::Attack,
            }
        };
        if action == Action::Block {
            count = 0;
        }
        touches[i].action = action;
        touches[i].side = here;
        side = here;
        last = action;
    }
    // Whatever last sent the ball to the other side on purpose was an attack.
    for i in 1..touches.len() {
        let crosses = touches
            .get(i + 1)
            .is_none_or(|next| next.side != touches[i].side);
        if crosses && touches[i].action == Action::Set {
            touches[i].action = Action::Attack;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASPECT: f32 = 0.5625;

    /// A ball thrown from one point to another with an arc.
    fn arc(out: &mut Vec<Point>, from: (f32, f32), to: (f32, f32), ms: i64) {
        let start = out.last().map_or(0, |p| p.t_ms + 33);
        let steps = ms / 33;
        for k in 0..steps {
            let s = k as f32 / steps as f32;
            out.push(Point {
                t_ms: start + k * 33,
                x: from.0 + (to.0 - from.0) * s,
                y: from.1 + (to.1 - from.1) * s - 0.6 * s * (1.0 - s),
                votes: 3,
                estimated: false,
                flight: 1,
            });
        }
    }

    fn player(t_ms: i64, x: f32, y: f32, person: u16, along: f32) -> Player {
        Player {
            t_ms,
            bbox: [x - 0.03, y, x + 0.03, y + 0.3],
            person,
            at: [4.5, along],
        }
    }

    #[test]
    fn finds_turns_and_names_them_by_order() {
        let mut ball = Vec::new();
        // Serve, reception, set, attack back over.
        arc(&mut ball, (0.2, 0.5), (0.7, 0.55), 900);
        arc(&mut ball, (0.7, 0.55), (0.6, 0.45), 800);
        arc(&mut ball, (0.6, 0.45), (0.75, 0.40), 800);
        arc(&mut ball, (0.75, 0.40), (0.2, 0.6), 700);
        let mut players = Vec::new();
        for p in &ball {
            players.push(player(p.t_ms, 0.2, 0.5, 1, 1.0));
            players.push(player(p.t_ms, 0.7, 0.55, 2, 14.0));
            players.push(player(p.t_ms, 0.6, 0.45, 3, 11.0));
            players.push(player(p.t_ms, 0.75, 0.42, 4, 10.0));
        }
        let mut found = touches(&ball, &players, ASPECT);
        name_actions(&mut found, Some(Side::Near));
        let got: Vec<(Action, u16)> = found.iter().map(|t| (t.action, t.person)).collect();
        assert_eq!(
            got,
            vec![
                (Action::Serve, 1),
                (Action::Reception, 2),
                (Action::Set, 3),
                (Action::Attack, 4),
            ],
            "{found:?}"
        );
    }

    #[test]
    fn a_far_side_s_touches_are_not_given_to_near_players_in_front_of_them() {
        let near = Reach {
            person: 1,
            at: Some([4.5, 4.0]),
            out: 0.0,
            tall: 0.4,
        };
        let far = Reach {
            person: 2,
            at: Some([4.5, 14.0]),
            out: 0.1,
            tall: 0.15,
        };
        let touch = |t_ms, reach: [Option<Reach>; 2]| Touch {
            t_ms,
            x: 0.5,
            y: 0.4,
            person: 0,
            side: None,
            from: None,
            action: Action::Dig,
            sure: 1.0,
            flight: None,
            reach,
            depth: [None, None],
            serving: false,
        };
        // A near serve, then three touches in front of which a near player
        // stands, then one only a near player reaches.
        let both = [Some(near), Some(far)];
        let mut found = vec![
            touch(0, [Some(near), None]),
            touch(1500, both),
            touch(2800, both),
            touch(4000, both),
            touch(5200, [Some(near), None]),
        ];
        settle_sides(&mut found, Side::Near);
        let sides: Vec<Option<Side>> = found.iter().map(|t| t.side).collect();
        use Side::{Far, Near};
        assert_eq!(sides, [Near, Far, Far, Far, Near].map(Some));
        assert_eq!(found[1].person, 2);
    }

    #[test]
    fn a_plain_throw_is_not_touched_on_the_way() {
        let mut ball = Vec::new();
        arc(&mut ball, (0.2, 0.5), (0.8, 0.5), 1500);
        assert_eq!(touches(&ball, &[], ASPECT).len(), 1);
    }
}
