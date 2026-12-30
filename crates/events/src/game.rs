//! A whole match: its rallies, who served and won each, and the touches in them,
//! with the user's corrections on top. Corrections are kept apart from what was
//! worked out, so that they can be undone and survive working it out again.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::rules::{Evidence, Rules, decide};

use vball_geometry::Camera;

use crate::ball::Point;
use crate::flight::{End, Fitted, Flight, Sight, ends_once, fit_once};
use crate::period::{Period, periods};
use crate::rally::Span;
use crate::touch::{Action, Player, Side, Touch, name_actions, settle_sides, touches};
use crate::why::{Why, explain};

/// One change the user made. Times say what it applies to.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Edit {
    /// About the rally that covers `at_ms`.
    Rally {
        #[ts(type = "number")]
        at_ms: i64,
        /// Team that served, 1 or 2.
        served: Option<u8>,
        /// Team that won the point.
        won: Option<u8>,
        /// Not a rally at all.
        void: Option<bool>,
        /// Why the point was won.
        #[serde(default)]
        why: Option<Why>,
    },
    /// A rally that was missed, or whose ends were wrong: it replaces any it
    /// overlaps.
    Span {
        #[ts(type = "number")]
        from_ms: i64,
        #[ts(type = "number")]
        to_ms: i64,
    },
    /// About the touch at `at_ms`.
    Touch {
        #[ts(type = "number")]
        at_ms: i64,
        person: Option<u16>,
        action: Option<Action>,
        gone: Option<bool>,
        /// Where the player chosen stood, as `x1, y1, x2, y2`. People can be
        /// numbered differently when they are worked out again; this finds
        /// the same one.
        #[serde(default)]
        spot: Option<[f32; 4]>,
    },
    /// A touch that was missed.
    NewTouch {
        #[ts(type = "number")]
        t_ms: i64,
        person: u16,
        action: Action,
        #[serde(default)]
        spot: Option<[f32; 4]>,
    },
    /// Whether what was found in a stretch of video is part of the match, or the
    /// warm-up, a break or what came after.
    Period {
        #[ts(type = "number")]
        from_ms: i64,
        #[ts(type = "number")]
        to_ms: i64,
        counts: bool,
    },
}

/// Whoever is now standing where the user's chosen player stood at `t_ms`.
fn still(players: &[Player], t_ms: i64, spot: Option<[f32; 4]>, person: u16) -> u16 {
    let Some([x1, y1, x2, y2]) = spot else {
        return person;
    };
    let shared = |b: &[f32; 4]| {
        let w = (x2.min(b[2]) - x1.max(b[0])).max(0.0);
        let h = (y2.min(b[3]) - y1.max(b[1])).max(0.0);
        let both = w * h;
        both / ((x2 - x1) * (y2 - y1) + (b[2] - b[0]) * (b[3] - b[1]) - both).max(1e-6)
    };
    between(players, |p| p.t_ms, t_ms - 250, t_ms + 250)
        .iter()
        .filter(|p| p.person != 0)
        .map(|p| (shared(&p.bbox), p.person))
        .filter(|&(overlap, _)| overlap > 0.5)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(person, |(_, now)| now)
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Rally {
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    /// 0 to 1: how sure it is that this was a rally.
    pub sure: f32,
    pub void: bool,
    /// Teams 1 and 2; 0 if unknown.
    pub served: u8,
    pub won: u8,
    /// 0 to 1: how much to trust `won`.
    pub won_sure: f32,
    pub set: u32,
    pub score: [u32; 2],
    pub rotation: [u8; 2],
    /// Who served, or 0.
    pub server: u16,
    /// Which team played at the near end, or 0.
    pub near_team: u8,
    /// 0 to 1: how likely the serve came from the near end, judged from this
    /// rally alone.
    pub near_serve: f32,
    /// The user has said something about this rally.
    pub checked: bool,
    pub touches: Vec<Touch>,
    /// Why the point was won, whether that can be believed without looking,
    /// and whether it was the user who said it.
    #[serde(default)]
    pub why: Why,
    #[serde(default)]
    pub why_sure: bool,
    #[serde(default)]
    pub why_said: bool,
}

#[derive(Serialize, Deserialize, TS, Clone, Debug, Default, PartialEq)]
pub struct Game {
    pub rallies: Vec<Rally>,
    /// The warm-up, the breaks and the time after the match, as far as the video
    /// has them. `None` if they were never looked for.
    #[serde(default)]
    pub periods: Option<Vec<Period>>,
    /// Which [`MADE`] put it together.
    #[serde(default)]
    #[ts(skip)]
    pub made: u32,
    /// What it was put together from, before any corrections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub found: Option<Found>,
}

/// The rallies found in a video, and what looked like one outside the match.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub spans: Vec<Span>,
    pub outside: Vec<Span>,
    /// The saved court they were found with.
    pub court: String,
}

impl Game {
    /// What a match the user has corrected goes on being put together from. They
    /// have looked at its rallies, so a finder that has since changed doesn't add
    /// or take away any. `None` if nothing was corrected, or the court is another
    /// one now. `now` is what is found today.
    pub fn as_left(&self, edits: &[Edit], now: &Found) -> Option<Found> {
        if edits.is_empty() || self.rallies.is_empty() {
            return None;
        }
        if let Some(found) = &self.found {
            return (found.court == now.court).then(|| found.clone());
        }
        // Saved before that was kept: the rallies it has, but for those added by hand.
        let added = |r: &Rally| {
            edits.iter().any(|e| matches!(*e, Edit::Span { from_ms, to_ms } if (from_ms, to_ms) == (r.from_ms, r.to_ms)))
        };
        let had = |s: &Span| self.rallies.iter().any(|r| overlap((s.from_ms, s.to_ms), (r.from_ms, r.to_ms)));
        Some(Found {
            spans: self
                .rallies
                .iter()
                .filter(|r| !added(r))
                .map(|r| Span { from_ms: r.from_ms, to_ms: r.to_ms, sure: r.sure })
                .collect(),
            outside: now.outside.iter().filter(|s| !had(s)).copied().collect(),
            court: now.court.clone(),
        })
    }
}

/// Goes up when a match put together from the same facts comes out differently,
/// so that those saved before are put together again.
pub const MADE: u32 = 2;

/// What the rallies are built from.
pub struct Facts<'a> {
    pub spans: &'a [Span],
    /// What looked like rallies in the warm-up, in breaks and after the match.
    pub outside: &'a [Span],
    /// Length of the video.
    pub end_ms: i64,
    pub ball: &'a [Point],
    /// In time order.
    pub players: &'a [Player],
    /// Team of each person who is playing.
    pub teams: &'a BTreeMap<u16, u8>,
    /// Picture height over width.
    pub aspect: f32,
    /// The solved camera, and flights already fitted with it. Without them no
    /// heights or speeds are worked out.
    pub camera: Option<(&'a Camera, &'a Fitted)>,
}

fn between<T>(items: &[T], time: impl Fn(&T) -> i64, from: i64, to: i64) -> &[T] {
    let a = items.partition_point(|i| time(i) < from);
    let b = items.partition_point(|i| time(i) <= to);
    &items[a..b]
}

/// Which team mostly stood at the near end through a rally.
fn near_team(facts: &Facts, from: i64, to: i64) -> u8 {
    let mut near = [0u32; 3];
    for p in between(facts.players, |p| p.t_ms, from, to) {
        let Some(&team) = facts.teams.get(&p.person) else {
            continue;
        };
        if (1..=2).contains(&team) {
            let at_near = p.at[1] < 9.0;
            // Count for team 1 at the near end, or team 2 at the far end.
            near[usize::from(at_near == (team == 1))] += 1;
        }
    }
    match near[1].cmp(&near[0]) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => 2,
        std::cmp::Ordering::Equal => 0,
    }
}

/// How much the ball's place along the court counts for in judging a serve.
const SIDE_CUE: f32 = 4.0;

/// Where something at serving height is along the court, read off the picture
/// by where it falls between the two ends.
#[derive(Clone, Copy)]
struct Lengthwise {
    near: [f64; 2],
    far: [f64; 2],
    width: f64,
    height: f64,
    /// 0 to 1: how much that can be trusted. Little when the camera looks down
    /// the court, since then the ends are almost on top of each other in the
    /// picture and a metre of height moves the ball as far as a metre of length.
    trust: f32,
}

impl Lengthwise {
    const END: f64 = 1.0;
    const HEIGHT: f64 = 2.2;

    fn of(camera: &Camera) -> Option<Lengthwise> {
        let at = |y: f64, z: f64| camera.project([4.5, y, z]);
        let near = at(-Self::END, Self::HEIGHT)?;
        let far = at(vball_core::court::LENGTH + Self::END, Self::HEIGHT)?;
        let apart = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let along = apart(near, far);
        // What a metre either way of height does to the ball's place.
        let slack = apart(at(9.0, Self::HEIGHT + 1.0)?, at(9.0, Self::HEIGHT - 1.0)?).max(1.0);
        Some(Lengthwise {
            near,
            far,
            width: camera.width,
            height: camera.height,
            trust: (((along / slack - 1.0) / 2.0).clamp(0.0, 1.0)) as f32,
        })
    }

    /// 1 for a ball at the near end, -1 at the far end, from a place in the
    /// picture given as fractions.
    fn cue(&self, x: f32, y: f32) -> f32 {
        let p = [f64::from(x) * self.width, f64::from(y) * self.height];
        let line = [self.far[0] - self.near[0], self.far[1] - self.near[1]];
        let along =
            ((p[0] - self.near[0]) * line[0] + (p[1] - self.near[1]) * line[1])
                / (line[0] * line[0] + line[1] * line[1]).max(1e-9);
        let length = vball_core::court::LENGTH;
        let at = -Self::END + along * (length + 2.0 * Self::END);
        (((length / 2.0 - at) / (length / 2.0)) as f32).clamp(-1.2, 1.2)
    }
}

/// How likely the serve came from the near end, and who seems to have served
/// from each end.
///
/// Five things count: how long someone stood behind each end line as the rally
/// began, which side first played the ball, and how low in the picture the ball
/// was, since a near server's toss starts low and large. The weights were fitted
/// on 40 serves of one game, noted by watching it.
fn serve(facts: &Facts, ball: &[Point], from: i64, found: &[Touch]) -> (f32, [u16; 2]) {
    // A server may only step into the picture after the rally has begun.
    let mut pictures = 0u32;
    let mut behind = [0u32; 2];
    let mut who: [BTreeMap<u16, u32>; 2] = Default::default();
    let mut last = [i64::MIN; 2];
    let mut shown = i64::MIN;
    for p in between(facts.players, |p| p.t_ms, from, from + 3000) {
        if p.t_ms != shown {
            pictures += 1;
            shown = p.t_ms;
        }
        let end = if p.at[1] < -0.2 {
            0
        } else if p.at[1] > 18.2 {
            1
        } else {
            continue;
        };
        if !(-1.0..=10.0).contains(&p.at[0]) {
            continue;
        }
        // Counted once a picture, however many stand there.
        if p.t_ms != last[end] {
            behind[end] += 1;
            last[end] = p.t_ms;
        }
        if p.person != 0 {
            *who[end].entry(p.person).or_default() += 1;
        }
    }
    let share = |n: u32| n as f32 / pictures.max(1) as f32;
    let first = match found.first().and_then(|t| t.side) {
        Some(Side::Near) => 1.0,
        Some(Side::Far) => -1.0,
        None => 0.0,
    };
    // Down the picture: 0 at the top, 1 at the bottom.
    let early = between(ball, |p| p.t_ms, from - 500, from + 3000);
    let lowest = early.iter().map(|p| p.y).reduce(f32::max).unwrap_or(0.5);
    let start = early.first().map_or(0.5, |p| p.y);
    // How far to go by where the ball is along the court, which works from the
    // side of the court. From an end the picture says little of that, and what
    // was learnt there (how low the ball starts in the picture) is used instead.
    let lengthwise = facts.camera.and_then(|(camera, _)| Lengthwise::of(camera));
    let (trust, cue) = lengthwise.map_or((0.0, 0.0), |l| {
        let at: Vec<f32> = between(ball, |p| p.t_ms, from - 500, from + 1500)
            .iter()
            .filter(|p| !p.estimated)
            .map(|p| l.cue(p.x, p.y))
            .collect();
        match at.len() {
            0..=2 => (0.0, 0.0),
            n => {
                let mut at = at;
                at.sort_by(f32::total_cmp);
                (l.trust, at[n / 2])
            }
        }
    });

    // Learnt from an end, where the near server is often behind the camera and
    // so seldom seen; from the side both ends are seen alike.
    let mix = |end: f32, side: f32| end + (side - end) * trust;
    let near = (1.0 - trust) * (-1.54 + 1.73 * lowest - 2.02 * start)
        + mix(4.89, 3.5) * share(behind[0])
        - mix(2.68, 3.5) * share(behind[1])
        + 0.44 * first
        + trust * SIDE_CUE * cue;
    let most = |m: &BTreeMap<u16, u32>| {
        m.iter()
            .max_by_key(|&(_, n)| n)
            .map_or(0, |(&person, _)| person)
    };
    (1.0 / (1.0 + (-near).exp()), [most(&who[0]), most(&who[1])])
}

fn overlap(a: (i64, i64), b: (i64, i64)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// Rallies found again may begin and end a little differently, and what the user
/// said about one may then fall just past its edge. Who won or served is still
/// about the nearest rally that counts; a near miss brings back nothing that was
/// left out. That something is not a rally doesn't follow: that would take a real
/// one away.
fn follow(edits: &[Edit], found: &[Span], outside: &[Span]) -> Vec<Edit> {
    const NEAR_MS: i64 = 5000;
    let added = edits.iter().filter_map(|e| match *e {
        Edit::Span { from_ms, to_ms } => Some((from_ms, to_ms)),
        _ => None,
    });
    let counting: Vec<(i64, i64)> = found.iter().map(|s| (s.from_ms, s.to_ms)).chain(added).collect();
    let left_out = |t: i64| outside.iter().any(|s| (s.from_ms..s.to_ms).contains(&t));
    let covers = |r: &(i64, i64), t: i64| (r.0..r.1).contains(&t);
    let spoken_of = |r: &(i64, i64)| edits.iter().any(|e| matches!(e, Edit::Rally { at_ms, .. } if covers(r, *at_ms)));
    let mut out = edits.to_vec();
    for edit in &mut out {
        if let Edit::Rally { at_ms, served, won, void, .. } = edit
            && (served.is_some() || won.is_some())
            && *void != Some(true)
            && !left_out(*at_ms)
            && !counting.iter().any(|r| covers(r, *at_ms))
        {
            let off = |r: &(i64, i64)| (r.0 - *at_ms).max(*at_ms - r.1);
            let nearest = counting.iter().min_by_key(|r| off(r));
            if let Some(r) = nearest.filter(|r| off(r) <= NEAR_MS && !spoken_of(r)) {
                *at_ms = (r.0 + r.1) / 2;
            }
        }
    }
    out
}

/// Which of what was found counts, and which doesn't, after what the user said.
fn counted(found: &[Span], outside: &[Span], edits: &[Edit]) -> (Vec<Span>, Vec<Span>) {
    let says = |s: &Span, counts: bool| {
        let middle = (s.from_ms + s.to_ms) / 2;
        edits.iter().fold(counts, |counts, edit| match *edit {
            Edit::Period { from_ms, to_ms, counts } if (from_ms..to_ms).contains(&middle) => counts,
            // Whoever says who won or served a rally says that it is one.
            Edit::Rally { at_ms, served, won, void, .. }
                if (s.from_ms..s.to_ms).contains(&at_ms)
                    && (served.is_some() || won.is_some() || void == Some(false)) =>
            {
                true
            }
            _ => counts,
        })
    };
    let mut all: Vec<(Span, bool)> = found.iter().map(|s| (*s, says(s, true))).collect();
    all.extend(outside.iter().map(|s| (*s, says(s, false))));
    all.sort_by_key(|(s, _)| s.from_ms);
    let only = |counts: bool| all.iter().filter(|a| a.1 == counts).map(|a| a.0).collect();
    (only(true), only(false))
}

/// The stretches to treat as rallies once the user's added ones are in.
fn spans(found: &[Span], edits: &[Edit]) -> Vec<(Span, bool)> {
    let mut out: Vec<(Span, bool)> = found.iter().map(|&s| (s, false)).collect();
    for edit in edits {
        if let &Edit::Span { from_ms, to_ms } = edit
            && to_ms > from_ms
        {
            out.retain(|(s, _)| !overlap((s.from_ms, s.to_ms), (from_ms, to_ms)));
            out.push((
                Span {
                    from_ms,
                    to_ms,
                    sure: 1.0,
                },
                true,
            ));
        }
    }
    out.sort_by_key(|(s, _)| s.from_ms);
    out
}

/// A server's toss turns the ball too, and so can a ball picked up elsewhere
/// just before. Among the first few touches that could be the serve, it is the
/// earliest from which one free flight reaches what comes after; without a
/// camera to judge that, the last of them.
fn one_serve(facts: &Facts, ball: &[Point], found: &mut Vec<Touch>, side: Side) {
    const TOSS_MS: i64 = 2500;
    let Some(first) = found.first().cloned() else {
        return;
    };
    // By the same player, or by someone behind an end line.
    let could_be = |t: &Touch| {
        t.t_ms - first.t_ms < TOSS_MS
            && (t.serving
                || (t.person != 0 && t.person == first.person)
                || t.from.is_some_and(|p| p[1] < 0.0 || p[1] > 18.0))
    };
    let last = found[1..].iter().take_while(|t| could_be(t)).count();
    if last > 0 {
        let after = found.get(last + 1);
        let serve = (0..=last)
            .find(|&i| {
                facts.camera.is_some()
                    && flight(facts, ball, &found[i], after, Some(side)).is_some()
            })
            .unwrap_or(last);
        // The others were the toss, or the serve seen again.
        found.drain(serve + 1..=last);
        found.drain(..serve);
    }
    // Someone on the other half didn't serve: a box in front of the far server,
    // or behind the near one.
    let serve = &mut found[0];
    let half = |p: [f32; 2]| if p[1] < 9.0 { Side::Near } else { Side::Far };
    if serve.from.is_some_and(|p| half(p) != side) {
        (serve.from, serve.person) = (None, 0);
    }
}

/// What was seen of the ball from one touch to the next, or for three seconds,
/// and how long that flight lasted.
fn seen(ball: &[Point], from: i64, next: Option<i64>) -> (Vec<Sight>, f64) {
    let to = next.unwrap_or(from + 3000);
    let sights: Vec<Sight> = between(ball, |p| p.t_ms, from, to)
        .iter()
        .filter(|p| !p.estimated)
        .map(|p| Sight {
            t: (p.t_ms - from) as f64 / 1000.0,
            x: f64::from(p.x),
            y: f64::from(p.y),
        })
        .collect();
    let lasted = match next {
        Some(t) => (t - from) as f64 / 1000.0,
        None => sights.last().map_or(0.0, |s| s.t),
    };
    (sights, lasted)
}

/// Asks each flight where it started and ended, without regard to who was
/// there, and notes the answers on the touches at its two ends.
fn judge_depth(facts: &Facts, ball: &[Point], found: &mut [Touch]) {
    let Some((camera, done)) = facts.camera else {
        return;
    };
    for i in 0..found.len() {
        let from = found[i].t_ms;
        let (sights, lasted) = seen(ball, from, found.get(i + 1).map(|t| t.t_ms));
        let Some([start, end]) = ends_once(done, camera, &sights, lasted, from) else {
            continue;
        };
        found[i].depth[1] = Some(start);
        if let Some(next) = found.get_mut(i + 1) {
            next.depth[0] = Some(end);
        }
    }
}

/// The ball's path from a touch up to the next, or to where it was last seen.
/// `serving` is given for a serve.
fn flight(
    facts: &Facts,
    ball: &[Point],
    touch: &Touch,
    next: Option<&Touch>,
    serving: Option<Side>,
) -> Option<Flight> {
    let (camera, done) = facts.camera?;
    // A player's position pins an end of the path only if it is likely theirs.
    let stood = |t: &Touch| End {
        stood: t.from.filter(|_| t.sure >= 0.6).map(|p| p.map(f64::from)),
        behind: None,
    };
    let from = touch.t_ms;
    let (sights, lasted) = seen(ball, from, next.map(|t| t.t_ms));
    let mut start = stood(touch);
    if let Some(side) = serving {
        // A server stands behind their own end line.
        let near = side == Side::Near;
        start.stood = start
            .stood
            .filter(|p| if near { p[1] < 0.5 } else { p[1] > 17.5 });
        start.behind = Some(near);
    }
    let end = next.map_or_else(End::default, stood);
    fit_once(
        done,
        camera,
        &sights,
        lasted,
        [start, end],
        serving.is_some(),
        from,
    )
}

/// Fits the ball's path after each touch.
fn fly(facts: &Facts, ball: &[Point], found: &mut [Touch], side: Side) {
    for i in 0..found.len() {
        let serving = (i == 0).then_some(side);
        found[i].flight = flight(facts, ball, &found[i], found.get(i + 1), serving);
    }
}

pub fn assemble(facts: &Facts, edits: &[Edit], rules: &Rules) -> Game {
    let mut rallies = Vec::new();
    let mut evidence = Vec::new();
    let edits = &follow(edits, facts.spans, facts.outside)[..];
    let (found, outside) = counted(facts.spans, facts.outside, edits);
    for (span, added) in spans(&found, edits) {
        let (from, to) = (span.from_ms, span.to_ms);
        let ball = between(facts.ball, |p| p.t_ms, from, to);
        let mut found = touches(ball, facts.players, facts.aspect);
        let (near, behind) = serve(facts, facts.ball, from, &found);
        let near_team = near_team(facts, from, to);
        let side = if near >= 0.5 { Side::Near } else { Side::Far };
        judge_depth(facts, ball, &mut found);
        settle_sides(&mut found, side);
        one_serve(facts, ball, &mut found, side);
        name_actions(&mut found, Some(side));

        // Later statements about the same thing replace earlier ones.
        let (mut served, mut won, mut void) = (None, None, false);
        let mut said = None;
        let mut checked = added;
        for edit in edits {
            if let &Edit::Rally {
                at_ms,
                served: s,
                won: w,
                void: v,
                why,
            } = edit
                && (from..to).contains(&at_ms)
            {
                served = s.or(served);
                won = w.or(won);
                void = v.unwrap_or(void);
                said = why.or(said);
                // A word on the reason alone doesn't vouch for the winner.
                checked |= s.is_some() || w.is_some() || v.is_some();
            }
        }
        for edit in edits {
            match *edit {
                Edit::Touch {
                    at_ms,
                    person,
                    action,
                    gone,
                    spot,
                } if (from..to).contains(&at_ms) => {
                    if let Some(i) = found.iter().position(|t| t.t_ms == at_ms) {
                        if gone == Some(true) {
                            found.remove(i);
                        } else {
                            let t = &mut found[i];
                            if let Some(person) = person {
                                t.person = still(facts.players, at_ms, spot, person);
                            }
                            t.action = action.unwrap_or(t.action);
                            t.sure = 1.0;
                        }
                        checked = true;
                    }
                }
                Edit::NewTouch {
                    t_ms,
                    person,
                    action,
                    spot,
                } if (from..to).contains(&t_ms) => {
                    let at = found.partition_point(|t| t.t_ms < t_ms);
                    let near_ball = ball.iter().min_by_key(|p| (p.t_ms - t_ms).abs());
                    found.insert(
                        at,
                        Touch {
                            t_ms,
                            x: near_ball.map_or(0.5, |p| p.x),
                            y: near_ball.map_or(0.5, |p| p.y),
                            person: still(facts.players, t_ms, spot, person),
                            side: None,
                            from: None,
                            action,
                            sure: 1.0,
                            flight: None,
                            reach: [None, None],
                            depth: [None, None],
                            serving: false,
                        },
                    );
                    checked = true;
                }
                _ => {}
            }
        }

        fly(facts, ball, &mut found, side);

        let team_of = |end: Side| match (end, near_team) {
            (_, 0) => None,
            (Side::Near, t) => Some(t),
            (Side::Far, t) => Some(3 - t),
        };
        let one = team_of(Side::Near).map(|t| if t == 1 { near } else { 1.0 - near });
        let last_side = found.last().and_then(|t| t.side);
        evidence.push(Evidence {
            team_one_served: one,
            served,
            won,
            ended_well_for: last_side.and_then(team_of),
            void,
        });
        let server = found.first().map_or(0, |t| t.person);
        let server = match behind[usize::from(side == Side::Far)] {
            0 => server,
            behind => behind,
        };
        rallies.push(Rally {
            from_ms: from,
            to_ms: to,
            sure: span.sure,
            void,
            served: 0,
            won: 0,
            won_sure: 0.0,
            set: 1,
            score: [0, 0],
            rotation: [1, 1],
            server,
            near_team,
            near_serve: near,
            checked,
            touches: found,
            why: said.unwrap_or_default(),
            why_sure: said.is_some(),
            why_said: said.is_some(),
        });
    }
    for (rally, d) in rallies.iter_mut().zip(decide(&evidence, rules)) {
        rally.served = d.served;
        rally.won = d.won;
        rally.won_sure = d.sure;
        rally.set = d.set;
        rally.score = d.score;
        rally.rotation = d.rotation;
    }
    explain(&mut rallies);
    let live: Vec<(i64, i64)> = rallies.iter().filter(|r| !r.void).map(|r| (r.from_ms, r.to_ms)).collect();
    // One the user has put back by hand is no longer left out.
    let outside: Vec<Span> = outside
        .into_iter()
        .filter(|s| !live.iter().any(|&r| overlap((s.from_ms, s.to_ms), r)))
        .collect();
    let periods = Some(periods(&live, &outside, facts.end_ms));
    Game { rallies, periods, made: MADE, found: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two teams of one. The server stands behind their end line as each rally
    /// begins: near, far, far.
    fn facts() -> (Vec<Span>, Vec<Player>, BTreeMap<u16, u8>) {
        let spans: Vec<Span> = (0..3)
            .map(|n| Span {
                from_ms: 10_000 * n + 5000,
                to_ms: 10_000 * n + 9000,
                sure: 0.9,
            })
            .collect();
        let mut players = Vec::new();
        for t in (0..30_000).step_by(250) {
            let serving_near = t < 10_000;
            let near_at = if serving_near { -1.0 } else { 3.0 };
            let far_at = if serving_near { 15.0 } else { 19.0 };
            for (person, along) in [(1u16, near_at), (2, far_at)] {
                players.push(Player {
                    t_ms: t,
                    bbox: [0.4, 0.4, 0.45, 0.6],
                    person,
                    at: [4.5, along],
                });
            }
        }
        (spans, players, BTreeMap::from([(1, 1), (2, 2)]))
    }

    fn run(edits: &[Edit]) -> Game {
        let (spans, players, teams) = facts();
        let facts = Facts {
            spans: &spans,
            outside: &[],
            end_ms: 30_000,
            ball: &[],
            players: &players,
            teams: &teams,
            aspect: 0.5625,
            camera: None,
        };
        assemble(&facts, edits, &Rules::default())
    }

    /// The cameras solved for game 4 (from an end of the court) and for a match
    /// filmed from the side of it.
    fn cameras() -> (Camera, Camera) {
        let make = |rotation, translation, focal_px, k1| Camera {
            rotation,
            translation,
            focal_px,
            k1,
            width: 1920.0,
            height: 1080.0,
        };
        (
            make([1.5837, -0.0085, -0.0448], [-4.7674, 1.8073, 3.5024], 781.48, 0.0096),
            make([1.6276, 1.5519, -1.0381], [-8.3943, -2.137, 14.9307], 703.95, 0.0085),
        )
    }

    #[test]
    fn the_ball_along_the_court_is_read_from_the_side_and_not_from_an_end() {
        let (end, side) = cameras();
        assert!(Lengthwise::of(&end).unwrap().trust < 0.3);
        let from_side = Lengthwise::of(&side).unwrap();
        assert!(from_side.trust > 0.8, "{}", from_side.trust);
        let seen = |at: f64| {
            let p = side.project([4.5, at, 2.2]).unwrap();
            from_side.cue((p[0] / 1920.0) as f32, (p[1] / 1080.0) as f32)
        };
        assert!(seen(-0.5) > 0.7 && seen(3.0) > 0.2);
        assert!(seen(18.5) < -0.7 && seen(15.0) < -0.2);
    }

    #[test]
    fn the_server_behind_the_line_gives_the_winner_of_the_rally_before() {
        let game = run(&[]);
        let served: Vec<u8> = game.rallies.iter().map(|r| r.served).collect();
        assert_eq!(served, [1, 2, 2]);
        assert_eq!(game.rallies[0].won, 2);
        assert_eq!(game.rallies[1].won, 2);
        assert_eq!(game.rallies[1].score, [0, 2]);
        assert_eq!(game.rallies[0].server, 1);
    }

    #[test]
    fn corrections_apply_and_can_be_taken_back() {
        let fix = Edit::Rally {
            at_ms: 6000,
            served: None,
            won: Some(1),
            void: None,
            why: None,
        };
        let fixed = run(std::slice::from_ref(&fix));
        assert_eq!((fixed.rallies[0].won, fixed.rallies[0].checked), (1, true));
        // The winner serves next.
        assert_eq!(fixed.rallies[1].served, 1);
        assert_eq!(run(&[]).rallies[0].won, 2);
    }

    #[test]
    fn a_winner_follows_a_rally_whose_edges_moved() {
        let said = |at_ms, won, void| Edit::Rally { at_ms, served: None, won, void, why: None };
        // The rallies are 5 to 9, 15 to 19 and 25 to 29 s.
        let checked = |edits: &[Edit]| run(edits).rallies.iter().map(|r| r.checked).collect::<Vec<_>>();
        let ends = run(&[]).rallies[0].to_ms;
        let moved = run(&[said(ends + 2000, Some(1), None)]);
        assert_eq!((moved.rallies[0].won, moved.rallies[0].checked), (1, true));
        // What was said about the rally itself goes first.
        let both = run(&[said(6000, Some(2), None), said(ends + 2000, Some(1), None)]);
        assert_eq!(both.rallies[0].won, 2);
        // Not a rally there says nothing about the one beside it, nor does anything far off.
        assert_eq!(checked(&[said(ends + 2000, None, Some(true))]), [false; 3]);
        assert_eq!(checked(&[said(60_000, Some(1), None)]), [false; 3]);
        // Nor does it bring back something left out that is nearer.
        let span = |from_ms, to_ms| Span { from_ms, to_ms, sure: 0.9 };
        let moved = follow(&[said(11_500, Some(1), None)], &[span(5000, 9000)], &[span(12_000, 15_000)]);
        assert_eq!(moved, [said(7000, Some(1), None)]);
    }

    #[test]
    fn a_corrected_match_keeps_its_rallies_when_the_finder_changes() {
        let span = |from_ms, to_ms| Span { from_ms, to_ms, sure: 0.9 };
        let edits = [Edit::Span { from_ms: 11_000, to_ms: 13_000 }];
        let mut game = run(&edits);
        assert_eq!(game.rallies.len(), 4);
        let now = Found { spans: vec![span(1000, 2000)], outside: vec![span(5500, 8000), span(40_000, 41_000)], court: "a".into() };
        // Saved before what was found was kept: all but the one added by hand.
        let left = game.as_left(&edits, &now).unwrap();
        assert_eq!(left.spans.iter().map(|s| s.from_ms).collect::<Vec<_>>(), [5000, 15_000, 25_000]);
        assert_eq!(left.outside, [span(40_000, 41_000)]);
        // Nothing corrected, so the newer finder has its way.
        assert_eq!(game.as_left(&[], &now), None);
        let kept = Found { court: "a".into(), ..left };
        game.found = Some(kept.clone());
        assert_eq!(game.as_left(&edits, &now), Some(kept));
        // Another court means the rallies are looked for again.
        assert_eq!(game.as_left(&edits, &Found { court: "b".into(), ..now }), None);
    }

    #[test]
    fn what_lies_outside_the_match_is_left_out_until_the_user_says_otherwise() {
        let (spans, players, teams) = facts();
        let run = |edits: &[Edit]| {
            let facts = Facts {
                spans: &spans[1..],
                outside: &spans[..1],
                end_ms: 30_000,
                ball: &[],
                players: &players,
                teams: &teams,
                aspect: 0.5625,
                camera: None,
            };
            let game = assemble(&facts, edits, &Rules::default());
            let left: Vec<u32> = game.periods.unwrap().iter().map(|p| p.left_out).collect();
            (game.rallies.iter().map(|r| r.from_ms).collect::<Vec<_>>(), left)
        };
        assert_eq!(run(&[]), (vec![15_000, 25_000], vec![1]));
        let all = Edit::Period { from_ms: 0, to_ms: 15_000, counts: true };
        assert_eq!(run(std::slice::from_ref(&all)), (vec![5000, 15_000, 25_000], vec![]));
        // Saying who won a rally says that it is one.
        let won = Edit::Rally { at_ms: 6000, served: None, won: Some(1), void: None, why: None };
        assert_eq!(run(&[won.clone()]).0.len(), 3);
        // The last word counts.
        let starts = Edit::Period { from_ms: 0, to_ms: 25_000, counts: false };
        assert_eq!(run(&[won, all, starts]), (vec![25_000], vec![2]));
    }

    #[test]
    fn a_chosen_player_is_found_again_after_being_renumbered() {
        // One player, who was number 1 when chosen and is 11 now.
        let (_, mut players, _) = facts();
        players.retain(|p| p.person == 1);
        for p in &mut players {
            p.person += 10;
        }
        assert_eq!(still(&players, 6000, Some([0.4, 0.4, 0.45, 0.6]), 1), 11);
        assert_eq!(still(&players, 6000, Some([0.8, 0.4, 0.85, 0.6]), 1), 1);
        assert_eq!(still(&players, 6000, None, 1), 1);
    }

    #[test]
    fn a_toss_and_the_hit_that_follows_are_one_serve() {
        let (spans, players, teams) = facts();
        let facts = Facts {
            spans: &spans,
            outside: &[],
            end_ms: 30_000,
            ball: &[],
            players: &players,
            teams: &teams,
            aspect: 0.5625,
            camera: None,
        };
        let touch = |t_ms, person, along| Touch {
            t_ms,
            x: 0.5,
            y: 0.5,
            person,
            side: Some(Side::Near),
            from: Some([4.5, along]),
            action: Action::Dig,
            sure: 0.8,
            flight: None,
            reach: [None, None],
            depth: [None, None],
            serving: false,
        };
        let times = |found: &[Touch]| found.iter().map(|t| t.t_ms).collect::<Vec<_>>();
        let mut found = vec![touch(0, 4, -1.0), touch(700, 4, -0.5), touch(2000, 5, 14.0)];
        one_serve(&facts, &[], &mut found, Side::Near);
        assert_eq!(times(&found), [700, 2000]);
        // Two players in turn inside the court are two touches, and someone on
        // the other half is not the server.
        let mut found = vec![touch(0, 4, 3.0), touch(900, 5, 14.0)];
        one_serve(&facts, &[], &mut found, Side::Far);
        assert_eq!(times(&found), [0, 900]);
        assert_eq!((found[0].person, found[0].from), (0, None));
    }

    #[test]
    fn an_added_rally_replaces_what_it_covers_and_a_void_one_scores_nothing() {
        let game = run(&[
            Edit::Span {
                from_ms: 14_000,
                to_ms: 19_500,
            },
            Edit::Rally {
                at_ms: 26_000,
                served: None,
                won: None,
                void: Some(true),
                why: None,
            },
        ]);
        assert_eq!(game.rallies.len(), 3);
        assert_eq!(game.rallies[1].from_ms, 14_000);
        assert!(game.rallies[2].void);
        let last = game.rallies[2].score;
        // The last real rally has no next serve and no ball to judge it by.
        assert_eq!(last[0] + last[1], 1);
    }
}
