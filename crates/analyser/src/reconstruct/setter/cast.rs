//! Everyone on court through a whole play, both teams. Their bodies are the
//! rally's, as Reconstruction has them, and those read closely for the play
//! take over while they last. Until the rally has been read, a made-up ready
//! stance goes where each player's box went.

use serde::Serialize;
use ts_rs::TS;
use vball_geometry::Camera;

use super::athlete::Athletes;
use super::aim::Half;
use super::court::{self, Placed};
use super::{Bodies, Body, PoseFrame, V3, flat, passer, rig, stood_at, sub};
use crate::reconstruct::bodies::{UNNAMED, motion};
use crate::reconstruct::hidden;
use crate::technique::Boxes;

/// One reading takes over from another over this long.
const TAKE_OVER_MS: i64 = 300;
/// A gap in a close reading longer than this is left to the rally's.
const GAP_MS: i64 = 150;
/// Someone made up is placed this often, their way smoothed over this long.
const PLACED_MS: i64 = 200;
const EVEN_MS: i64 = 400;
/// Made-up blockers have their hands up this long either side of the hit.
const BLOCK_MS: i64 = 500;
/// On court for each side.
const SIDE: usize = 6;
/// Someone is taken for another when they were seen where that one was only
/// guessed to be, this near; and further off when they'd make a seventh.
const SAME_M: f64 = 0.8;
const SAME_SEVENTH_M: f64 = 1.5;

/// Someone on court through the play.
#[derive(Serialize, TS, Clone, Debug)]
pub struct OnCourt {
    /// Who, or 0 when nobody is named on them.
    pub person: u16,
    /// Which end they play from: -1 or 1, as the set's own `side`.
    pub side: i8,
    pub body: Body,
    /// Their body was read from the video; if not, a made-up ready stance goes
    /// where they went.
    pub read: bool,
}

fn side_of(half: Half) -> i8 {
    if half.side < 0.0 { -1 } else { 1 }
}

fn mix(a: &PoseFrame, b: &PoseFrame, f: f64, t_ms: i64) -> PoseFrame {
    let k = f as f32;
    let part = |x: f32, y: f32| x + (y - x) * k;
    PoseFrame {
        t_ms,
        at: [part(a.at[0], b.at[0]), part(a.at[1], b.at[1])],
        lift: part(a.lift, b.lift),
        joints: a.joints.iter().zip(&b.joints).map(|(&x, &y)| part(f32::from(x), f32::from(y)).round() as i16).collect(),
        sure: if f < 0.5 { a.sure } else { b.sure },
        turns: a.turns.as_ref().zip(b.turns.as_ref()).map(|(x, y)| motion::between(x, y, f)),
    }
}

/// `frames` at `t`, between the readings either side of it.
fn at(frames: &[PoseFrame], t: i64) -> Option<PoseFrame> {
    let i = frames.partition_point(|f| f.t_ms < t);
    match (i.checked_sub(1).map(|j| &frames[j]), frames.get(i)) {
        (Some(a), Some(b)) if b.t_ms - a.t_ms <= 2 * PLACED_MS => {
            Some(mix(a, b, (t - a.t_ms) as f64 / (b.t_ms - a.t_ms).max(1) as f64, t))
        }
        (a, b) => [a, b].into_iter().flatten().find(|f| (f.t_ms - t).abs() <= 100).cloned(),
    }
}

/// `whole`, with `close` in its place while that lasts, each easing into the
/// other.
fn stitched(whole: &Body, close: &Body) -> Body {
    let mut runs: Vec<&[PoseFrame]> = close.frames.chunk_by(|a, b| b.t_ms - a.t_ms <= GAP_MS).collect();
    runs.retain(|r| r.len() >= 3);
    let span = |r: &[PoseFrame]| (r[0].t_ms, r[r.len() - 1].t_ms);
    let mut frames: Vec<PoseFrame> =
        whole.frames.iter().filter(|f| runs.iter().all(|r| f.t_ms < span(r).0 || f.t_ms > span(r).1)).cloned().collect();
    for run in runs {
        let (start, end) = span(run);
        let goes_on = |from: i64, to: i64| whole.frames.iter().any(|f| (from..=to).contains(&f.t_ms));
        let (before, after) = (goes_on(start - 2 * PLACED_MS, start - 1), goes_on(end + 1, end + 2 * PLACED_MS));
        for f in run {
            let mut k = 1.0f64;
            if before {
                k = k.min((f.t_ms - start) as f64 / TAKE_OVER_MS as f64);
            }
            if after {
                k = k.min((end - f.t_ms) as f64 / TAKE_OVER_MS as f64);
            }
            let eased = (k < 1.0).then(|| at(&whole.frames, f.t_ms)).flatten().map(|w| mix(&w, f, rig::ease(k), f.t_ms));
            frames.push(eased.unwrap_or_else(|| f.clone()));
        }
    }
    frames.sort_by_key(|f| f.t_ms);
    Body {
        person: close.person,
        height: close.height,
        shirt: whole.shirt.or(close.shirt),
        shorts: whole.shorts.or(close.shorts),
        hair: whole.hair.or(close.hair),
        frames,
    }
}

/// How far apart two bodies mostly were while both were there.
fn apart(a: &Body, b: &Body) -> Option<f64> {
    let mut gaps: Vec<f64> = a
        .frames
        .iter()
        .step_by(4)
        .filter_map(|f| {
            let g = at(&b.frames, f.t_ms)?;
            Some(f64::from((f.at[0] - g.at[0]).hypot(f.at[1] - g.at[1])))
        })
        .collect();
    gaps.sort_by(f64::total_cmp);
    gaps.get(gaps.len() / 2).copied()
}

/// Everyone who played in the rally, from its saved bodies.
pub fn of_rally(rally: &Bodies) -> Vec<OnCourt> {
    rally
        .people
        .iter()
        .filter(|b| hidden::on_court(b))
        .map(|b| OnCourt { person: b.person, side: side_of(Half::of(hidden::mostly(&b.frames)[1])), body: b.clone(), read: true })
        .collect()
}

/// Everyone on `half` stood in a ready stance where their boxes went from
/// `from` to `to`, facing `towards`: whoever was there at the one of `moments`
/// that most were seen at, and those lost behind others then but named at
/// another. The blockers' hands are up around `hit`.
#[allow(clippy::too_many_arguments)]
pub fn stand_ins(boxes: &Boxes, camera: &Camera, own: &Athletes, half: Half, moments: &[i64], towards: V3, hit: Option<i64>, from: i64, to: i64) -> Vec<OnCourt> {
    let mut there: Vec<Placed> = Vec::new();
    for &t in moments {
        let seen = court::players(boxes, camera, t, half, 4.0);
        if seen.len() > there.len() {
            there = seen;
        }
    }
    for &t in moments {
        for p in court::players(boxes, camera, t, half, 4.0) {
            // Where those there already were then: another number on one of them isn't a player.
            let taken = |q: &Placed| {
                let was = if q.person == 0 { None } else { stood_at(boxes, camera, q.person, t) };
                let was = was.map_or(q.at, |w| [w[0] as f32, w[1] as f32]);
                q.person == p.person || f64::from((was[0] - p.at[0]).hypot(was[1] - p.at[1])) < SAME_SEVENTH_M
            };
            if there.len() < SIDE && p.person != 0 && !there.iter().any(taken) {
                there.push(p);
            }
        }
    }
    // Who blocks is told as the ball was hit.
    let blockers: Vec<u16> =
        hit.map_or_else(Vec::new, |t| court::players(boxes, camera, t, half, 4.0).iter().filter(|p| p.blocking && p.person != 0).map(|p| p.person).collect());
    let times: Vec<i64> = (from..=to + PLACED_MS).step_by(PLACED_MS as usize).collect();
    there
        .iter()
        .map(|p| {
            let stood = [f64::from(p.at[0]), f64::from(p.at[1]), 0.0];
            let ready = passer::waiting(p.person, own.of(p.person).height, stood, sub(flat(towards), stood), false, &times);
            let mut body = ready;
            if let Some(t) = hit.filter(|_| blockers.contains(&p.person)) {
                let up = passer::waiting(p.person, own.of(p.person).height, stood, sub(flat(towards), stood), true, &times);
                for (f, u) in body.frames.iter_mut().zip(up.frames) {
                    if (f.t_ms - t).abs() <= BLOCK_MS {
                        *f = u;
                    }
                }
            }
            for (f, w) in body.frames.iter_mut().zip(way(boxes, camera, half, p, &times)) {
                f.at = [f.at[0] + w[0] - p.at[0], f.at[1] + w[1] - p.at[1]];
            }
            OnCourt { person: p.person, side: side_of(half), body, read: false }
        })
        .collect()
}

/// Where `p` was at each of `times`, from their boxes, stood still while unseen.
fn way(boxes: &Boxes, camera: &Camera, half: Half, p: &Placed, times: &[i64]) -> Vec<[f32; 2]> {
    let seen: Vec<Option<[f32; 2]>> = times
        .iter()
        .map(|&t| {
            let q = stood_at(boxes, camera, p.person, t).filter(|_| p.person != 0)?;
            let near = (-2.0..=11.0).contains(&half.across(q)) && (-0.3..=14.0).contains(&half.off(q));
            near.then_some([q[0] as f32, q[1] as f32])
        })
        .collect();
    let mut last = seen.iter().flatten().next().copied().unwrap_or(p.at);
    let held: Vec<[f32; 2]> = seen
        .into_iter()
        .map(|s| {
            last = s.unwrap_or(last);
            last
        })
        .collect();
    let each = (EVEN_MS / PLACED_MS) as usize;
    (0..held.len())
        .map(|i| {
            let around = &held[i.saturating_sub(each)..(i + each + 1).min(held.len())];
            [0, 1].map(|c| around.iter().map(|q| q[c]).sum::<f32>() / around.len() as f32)
        })
        .collect()
}

/// `court` with `close`, someone read closely, taking over from the body they
/// are there; and with everyone kept to `from`..`to`.
pub fn with_close(mut court: Vec<OnCourt>, close: &[&Body], from: i64, to: i64) -> Vec<OnCourt> {
    for &body in close.iter().filter(|b| !b.frames.is_empty()) {
        let named = court.iter().position(|c| c.person == body.person);
        // Else whoever nobody is named on who was where they were is them.
        let mine = named.or_else(|| {
            court
                .iter()
                .enumerate()
                .filter(|(_, c)| c.person == 0 || c.person >= UNNAMED)
                .filter_map(|(i, c)| Some((i, apart(body, &c.body).filter(|&d| d < 0.8)?)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|x| x.0)
        });
        match mine {
            Some(i) => {
                court[i].body = stitched(&court[i].body, body);
                court[i].person = body.person;
                court[i].read = true;
            }
            None => court.push(OnCourt {
                person: body.person,
                side: side_of(Half::of(hidden::mostly(&body.frames)[1])),
                body: body.clone(),
                read: true,
            }),
        }
    }
    for c in &mut court {
        // The readings just outside are kept, to move smoothly at the ends.
        c.body.frames.retain(|f| (from - 2 * PLACED_MS..=to + 2 * PLACED_MS).contains(&f.t_ms));
    }
    court.retain(|c| !c.body.frames.is_empty());
    let known: Vec<u16> = close.iter().map(|b| b.person).collect();
    for side in [-1, 1] {
        while one_fewer(&mut court, side, &known) {}
    }
    court
}

/// How much of someone's frames were seen, not guessed.
fn seen(body: &Body) -> usize {
    body.frames.iter().filter(|f| f.sure > 0.0).count()
}

/// Makes one of the likeliest two on a side who are one player under two
/// numbers, each guessed while the other was seen: a side may be fewer than six.
/// With none and more than six, whoever was seen least goes. Those `known` to
/// have played a touch always stay. False when there is nothing to do.
fn one_fewer(court: &mut Vec<OnCourt>, side: i8, known: &[u16]) -> bool {
    let here: Vec<usize> = (0..court.len()).filter(|&i| court[i].side == side).collect();
    let near = if here.len() > SIDE { SAME_SEVENTH_M } else { SAME_M };
    let mut best: Option<(f64, usize, usize)> = None;
    for &i in &here {
        for &k in &here {
            let (extra, main) = (&court[i], &court[k]);
            let fewer = (seen(&extra.body), k) < (seen(&main.body), i);
            if i == k || !fewer || known.contains(&extra.person) && known.contains(&main.person) {
                continue;
            }
            let mut theirs = extra.body.clone();
            theirs.frames.retain(|f| f.sure > 0.0);
            let both = theirs.frames.iter().filter(|f| at(&main.body.frames, f.t_ms).is_some_and(|m| m.sure > 0.0)).count();
            if both * 5 > theirs.frames.len() {
                continue;
            }
            if let Some(d) = apart(&theirs, &main.body).filter(|&d| d < near && best.is_none_or(|b| d < b.0)) {
                best = Some((d, i, k));
            }
        }
    }
    if let Some((_, i, k)) = best {
        let mut theirs = court[i].body.clone();
        theirs.frames.retain(|f| f.sure > 0.0);
        let main = &mut court[k];
        let (person, height) = if known.contains(&theirs.person) { (theirs.person, theirs.height) } else { (main.person, main.body.height) };
        main.body = Body { person, height, ..stitched(&main.body, &theirs) };
        main.person = person;
        court.remove(i);
        return true;
    }
    // A number put for a moment on someone who has a body already.
    let most = here.iter().map(|&i| court[i].body.frames.len()).max().unwrap_or(0);
    let moment = here.iter().copied().find(|&i| {
        !known.contains(&court[i].person)
            && court[i].body.frames.len() * 4 < most
            && here.iter().any(|&k| k != i && apart(&court[i].body, &court[k].body).is_some_and(|d| d < SAME_M))
    });
    if let Some(i) = moment {
        court.remove(i);
        return true;
    }
    if here.len() <= SIDE {
        return false;
    }
    let least = here.into_iter().filter(|&i| !known.contains(&court[i].person)).min_by_key(|&i| seen(&court[i].body));
    least.map(|i| court.remove(i)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stood at `x`, `y` from `from` to `to`, read every `step` ms.
    fn stood(person: u16, x: f64, y: f64, from: i64, to: i64, step: usize) -> Body {
        let times: Vec<i64> = (from..=to).step_by(step).collect();
        passer::waiting(person, 1.8, [x, y, 0.0], [0.0, 1.0, 0.0], false, &times)
    }

    fn on(body: Body, side: i8) -> OnCourt {
        OnCourt { person: body.person, side, body, read: true }
    }

    #[test]
    fn a_close_reading_takes_over_smoothly_and_hands_back() {
        let court = vec![on(stood(7, 4.0, 4.0, 0, 4000, 33), -1)];
        let close = stood(7, 4.3, 4.0, 1000, 2500, 16);
        let out = with_close(court, &[&close], 0, 4000);
        assert_eq!(out.len(), 1);
        let frames = &out[0].body.frames;
        let x = |t: i64| at(frames, t).unwrap().at[0] - at(&stood(7, 4.0, 4.0, 0, 4000, 33).frames, t).unwrap().at[0];
        assert!(x(500).abs() < 0.01 && x(3500).abs() < 0.01, "the rally's own outside it");
        assert!((x(1800) - 0.3).abs() < 0.01, "the close one within it: {}", x(1800));
        // Never a jump, and never a time without them.
        for w in frames.windows(2) {
            assert!(w[1].t_ms > w[0].t_ms && w[1].t_ms - w[0].t_ms <= 50, "{} to {}", w[0].t_ms, w[1].t_ms);
            assert!((w[1].at[0] - w[0].at[0]).abs() < 0.06);
        }
    }

    #[test]
    fn one_player_under_two_numbers_is_shown_once() {
        // Five others, and one seen as 22 to begin with, then as 16 while 22 is guessed at.
        let mut court: Vec<OnCourt> = (1..=5).map(|p| on(stood(p, f64::from(p) * 1.6, 2.0, 0, 3000, 33), -1)).collect();
        let mut guessed = stood(22, 4.9, 6.0, 0, 3000, 33);
        for f in guessed.frames.iter_mut().filter(|f| f.t_ms > 1500) {
            f.sure = 0.0;
        }
        court.push(on(guessed, -1));
        court.push(on(stood(16, 5.2, 6.0, 1500, 3000, 33), -1));
        let shown = |known: &[&Body]| {
            let out = with_close(court.clone(), known, 0, 3000);
            assert_eq!(out.len(), 6, "with five others");
            let last = out[5].body.frames.last().unwrap();
            assert!(last.sure > 0.0 && last.t_ms > 2900 && out[5].body.frames[0].t_ms == 0);
            out[5].person
        };
        assert_eq!(shown(&[]), 22);
        // Nor is a number put on someone else for a moment another player.
        let mut misnamed = court.clone();
        misnamed.push(on(stood(12, 1.8, 2.1, 1400, 1550, 33), -1));
        assert_eq!(with_close(misnamed, &[], 0, 3000).len(), 6);
        // On a side of five as well.
        assert_eq!(with_close(court[2..].to_vec(), &[], 0, 3000).len(), 4);
        // Known to have played it as 16, that is who they are.
        assert_eq!(shown(&[&stood(16, 5.2, 6.0, 1500, 3000, 16)]), 16);
    }

    #[test]
    fn someone_lost_behind_a_teammate_is_not_them() {
        let mut lost = stood(2, 4.4, 2.0, 0, 3000, 33);
        for f in lost.frames.iter_mut().filter(|f| f.t_ms > 1000) {
            f.sure = 0.0;
        }
        let court = vec![on(stood(1, 4.0, 2.0, 0, 3000, 33), -1), on(lost, -1)];
        assert_eq!(with_close(court, &[], 0, 3000).len(), 2);
    }

    #[test]
    fn a_close_reading_is_never_a_second_body_on_one_player() {
        // The rally has them under no name; someone else is a metre and a half off.
        let court = vec![on(stood(UNNAMED, 4.0, 4.0, 0, 3000, 33), -1), on(stood(UNNAMED + 1, 5.5, 4.0, 0, 3000, 33), -1)];
        let close = stood(9, 4.2, 4.1, 1000, 2000, 16);
        let out = with_close(court, &[&close], 0, 3000);
        assert_eq!(out.iter().map(|c| c.person).collect::<Vec<_>>(), [9, UNNAMED + 1]);
        assert_eq!(out[0].body.frames[0].t_ms, 0);
    }
}
