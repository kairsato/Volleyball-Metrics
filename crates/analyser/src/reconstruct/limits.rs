//! What a body can't do, put right.
//!
//! The fit to the pictures knows limbs keep their length and move no faster
//! than a body does, but it can still bend a knee backwards, turn a foot round,
//! or put an arm through the chest, where the picture can't tell them apart.
//! Here every reading is brought within what joints allow, turning limbs about
//! their joints so their lengths are kept, and the changes are smoothed so that
//! a limit is met without a twitch.

use super::smooth::N;

type V3 = [f64; 3];

const HEAD: [usize; 5] = [0, 1, 2, 3, 4];
const UPPER: [usize; 17] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 21, 22, 23, 24, 25, 26];
const PAIRS: [(usize, usize); 13] = [
    (1, 2),
    (3, 4),
    (5, 6),
    (7, 8),
    (9, 10),
    (11, 12),
    (13, 14),
    (15, 16),
    (17, 18),
    (19, 20),
    (21, 22),
    (23, 24),
    (25, 26),
];
/// The fastest a body turns round, radians a second.
const TURN: f64 = 9.0;

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn long(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    mul(a, 1.0 / long(a).max(1e-9))
}
fn mid(a: V3, b: V3) -> V3 {
    mul(add(a, b), 0.5)
}
/// `a` without its part along the unit `n`.
fn flat_to(a: V3, n: V3) -> V3 {
    sub(a, mul(n, dot(a, n)))
}
fn angle(a: V3, b: V3) -> f64 {
    dot(unit(a), unit(b)).clamp(-1.0, 1.0).acos()
}
fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Turns the points listed by `by` radians about the unit `axis` through
/// `pivot`.
fn turn(p: &mut [V3], which: &[usize], pivot: V3, axis: V3, by: f64) {
    let (s, c) = by.sin_cos();
    for &j in which {
        let v = sub(p[j], pivot);
        let turned = add(
            add(mul(v, c), mul(cross(axis, v), s)),
            mul(axis, dot(axis, v) * (1.0 - c)),
        );
        p[j] = add(pivot, turned);
    }
}

/// The way a body is turned: up its trunk, to its left and ahead of it.
#[derive(Clone, Copy)]
struct Frame {
    hips: V3,
    chest: V3,
    up: V3,
    left: V3,
    ahead: V3,
}

fn frame(p: &[V3]) -> Frame {
    let hips = mid(p[11], p[12]);
    let chest = mid(p[5], p[6]);
    let up = unit(sub(chest, hips));
    let left = unit(flat_to(add(sub(p[5], p[6]), sub(p[11], p[12])), up));
    Frame {
        hips,
        chest,
        up,
        left,
        ahead: cross(left, up),
    }
}

/// Whether the trunk is upright enough for turning round to mean something.
fn upright(f: &Frame) -> bool {
    f.up[2] > 0.5
}

/// Which way the trunk faces across the floor.
fn heading(f: &Frame) -> f64 {
    f.ahead[1].atan2(f.ahead[0])
}

/// How much knees, feet and face say the body faces the way its left and
/// right points put it: positive if they agree.
fn agrees(p: &[V3], face: [f64; 2]) -> f64 {
    let f = frame(p);
    let mut sum = 0.0;
    for side in 0..2 {
        let (hip, knee, ankle) = (p[11 + side], p[13 + side], p[15 + side]);
        let axis = unit(sub(ankle, hip));
        let out = flat_to(sub(knee, hip), axis);
        // The more bent, the clearer which way the knee points.
        let bend = angle(sub(knee, hip), sub(ankle, knee));
        sum += dot(unit(out), f.ahead) * (bend - 0.25).clamp(0.0, 1.0);
        let mut foot = sub(p[17 + side], p[19 + side]);
        foot[2] = 0.0;
        sum += 0.5 * dot(unit(foot), f.ahead);
    }
    sum += 1.5 * (face[0] * f.ahead[0] + face[1] * f.ahead[1]);
    sum
}

/// Swaps left and right in the readings where what they show says the body
/// faces the other way, taking each run of readings together.
fn right_way_round(frames: &mut [V3], faces: &[[f64; 2]]) {
    let n = frames.len() / N;
    if n == 0 {
        return;
    }
    let score: Vec<f64> = (0..n)
        .map(|i| agrees(&frames[i * N..(i + 1) * N], faces[i]))
        .collect();
    // The best way through, a change from one way to the other costing what a
    // few clear readings are worth.
    const CHANGE: f64 = 4.0;
    let mut best = [0.3, -0.3];
    best[0] += score[0];
    best[1] -= score[0];
    let mut from = vec![[0usize, 1]];
    for &s in &score[1..] {
        let mut next = [0.0; 2];
        let mut back = [0usize; 2];
        for (way, sign) in [(0usize, 1.0), (1, -1.0)] {
            let stay = best[way];
            let come = best[1 - way] - CHANGE;
            back[way] = if stay >= come { way } else { 1 - way };
            next[way] = stay.max(come) + sign * s + if way == 0 { 0.05 } else { 0.0 };
        }
        best = next;
        from.push(back);
    }
    let mut way = usize::from(best[1] > best[0]);
    for i in (0..n).rev() {
        if way == 1 {
            let p = &mut frames[i * N..(i + 1) * N];
            for (a, b) in PAIRS {
                p.swap(a, b);
            }
        }
        way = from[i][way];
    }
}

/// Turns readings that spin faster than a body can towards those around.
fn steady_heading(times: &[i64], frames: &mut [V3]) {
    let n = frames.len() / N;
    let headings: Vec<Option<f64>> = (0..n)
        .map(|i| {
            let f = frame(&frames[i * N..(i + 1) * N]);
            upright(&f).then(|| heading(&f))
        })
        .collect();
    // As far as a turning body could have got, from either side.
    let follow = |order: &mut dyn Iterator<Item = usize>| {
        let mut out = vec![None; n];
        let mut last: Option<(usize, f64)> = None;
        for i in order {
            let Some(now) = headings[i] else {
                continue;
            };
            let next = match last {
                Some((k, was)) => {
                    let dt = (times[i] - times[k]).unsigned_abs() as f64 / 1000.0;
                    was + wrap(now - was).clamp(-TURN * dt, TURN * dt)
                }
                None => now,
            };
            out[i] = Some(next);
            last = Some((i, next));
        }
        out
    };
    let ahead = follow(&mut (0..n));
    let behind = follow(&mut (0..n).rev());
    for i in 0..n {
        let (Some(a), Some(b), Some(now)) = (ahead[i], behind[i], headings[i]) else {
            continue;
        };
        let aim = a + wrap(b - a) / 2.0;
        let off = wrap(aim - now);
        if off.abs() > 0.1 {
            let p = &mut frames[i * N..(i + 1) * N];
            let hips = mid(p[11], p[12]);
            let all: Vec<usize> = (0..N).collect();
            turn(p, &all, hips, [0.0, 0.0, 1.0], off);
        }
    }
}

/// The trunk twists only so far, and the head turns only so far on it.
fn trunk_and_head(p: &mut [V3]) {
    let up = [0.0, 0.0, 1.0];
    let level = |v: V3| [v[0], v[1], 0.0];
    let f = frame(p);
    if !upright(&f) {
        return;
    }
    let (hips, shoulders) = (level(sub(p[11], p[12])), level(sub(p[5], p[6])));
    if long(hips) > 0.05 && long(shoulders) > 0.1 {
        let twist = cross(hips, shoulders)[2].atan2(dot(hips, shoulders));
        let most = 40f64.to_radians();
        if twist.abs() > most {
            let chest = mid(p[5], p[6]);
            turn(p, &UPPER, chest, up, -(twist - most * twist.signum()));
        }
    }
    let ears = mid(p[3], p[4]);
    let nose = level(sub(p[0], ears));
    let chest_way = level(frame(p).ahead);
    if long(nose) > 0.03 && long(chest_way) > 0.3 {
        let off = cross(chest_way, nose)[2].atan2(dot(chest_way, nose));
        let most = 70f64.to_radians();
        if off.abs() > most {
            turn(p, &HEAD, ears, up, -(off - most * off.signum()));
        }
    }
}

/// A leg's points below the hip.
fn leg(side: usize) -> [usize; 4] {
    [13 + side, 15 + side, 17 + side, 19 + side]
}

/// The hip: the thigh goes only so far back, up and out.
fn hip(p: &mut [V3], side: usize) {
    let f = frame(p);
    let at = p[11 + side];
    let thigh = unit(sub(p[13 + side], at));
    let (ahead, out, down) = (
        dot(thigh, f.ahead),
        dot(thigh, f.left) * if side == 0 { 1.0 } else { -1.0 },
        -dot(thigh, f.up),
    );
    if down > -0.2 {
        // Behind the body.
        let back = (-ahead).atan2(down);
        let most = 35f64.to_radians();
        if back > most {
            turn(p, &leg(side), at, f.left, most - back);
        }
        // Forward and up, to the chest.
        let forward = ahead.atan2(down);
        let most = 135f64.to_radians();
        if forward > most {
            turn(p, &leg(side), at, f.left, forward - most);
        }
    }
    let f = frame(p);
    let thigh = unit(sub(p[13 + side], at));
    let out = if down > -0.2 {
        dot(thigh, f.left) * if side == 0 { 1.0 } else { -1.0 }
    } else {
        out
    };
    let spread = out.atan2((-dot(thigh, f.up)).max(0.0));
    let (inward, outward) = (-30f64.to_radians(), 70f64.to_radians());
    let beyond = if spread > outward {
        spread - outward
    } else if spread < inward {
        spread - inward
    } else {
        0.0
    };
    if beyond != 0.0 {
        let sign = if side == 0 { -1.0 } else { 1.0 };
        turn(p, &leg(side), at, f.ahead, sign * beyond);
    }
}

/// The knee bends one way, forward of the line from hip to ankle, and not
/// shut.
fn knee(p: &mut [V3], side: usize) {
    let f = frame(p);
    let (hip, kn, ankle) = (p[11 + side], p[13 + side], p[15 + side]);
    let (thigh, shin) = (sub(kn, hip), sub(ankle, kn));
    let bend = angle(thigh, shin);
    let most = 150f64.to_radians();
    let below = [15 + side, 17 + side, 19 + side];
    if bend > most {
        let axis = unit(cross(thigh, shin));
        turn(p, &below, kn, axis, most - bend);
    }
    let ankle = p[15 + side];
    let line = unit(sub(ankle, hip));
    let out = flat_to(sub(kn, hip), line);
    let ahead = flat_to(f.ahead, line);
    // Barely bent, or a leg held straight ahead: nothing to tell.
    if long(out) < 0.04 || long(ahead) < 0.3 {
        return;
    }
    let off = dot(cross(ahead, out), line).atan2(dot(ahead, out));
    let most = 70f64.to_radians();
    if off.abs() > most {
        // Straight back: round by the outside of the leg.
        let outside = if side == 0 { 1.0 } else { -1.0 };
        let way = if off.abs() > 2.9 {
            dot(cross(ahead, mul(f.left, outside)), line).signum()
        } else {
            off.signum()
        };
        let by = way * most - off;
        turn(p, &[13 + side], hip, line, wrap(by));
    }
}

/// The foot points roughly where the body faces, and only tips so far on the
/// ankle.
fn foot(p: &mut [V3], side: usize) {
    let f = frame(p);
    let ankle = p[15 + side];
    let points = [17 + side, 19 + side];
    let level = |v: V3| [v[0], v[1], 0.0];
    let along = level(sub(p[17 + side], p[19 + side]));
    let ahead = level(f.ahead);
    if upright(&f) && long(along) > 0.04 && long(ahead) > 0.3 {
        let off = cross(ahead, along)[2].atan2(dot(ahead, along));
        let out = if side == 0 { 1.0 } else { -1.0 };
        // Toes turn out further than in.
        let (low, high) = if out > 0.0 {
            (-35f64.to_radians(), 55f64.to_radians())
        } else {
            (-55f64.to_radians(), 35f64.to_radians())
        };
        if off < low || off > high {
            turn(
                p,
                &points,
                ankle,
                [0.0, 0.0, 1.0],
                off.clamp(low, high) - off,
            );
        }
    }
    let shin = sub(p[15 + side], p[13 + side]);
    let along = sub(p[17 + side], p[19 + side]);
    let tip = angle(shin, along);
    let (low, high) = (45f64.to_radians(), 115f64.to_radians());
    if tip < low || tip > high {
        let axis = unit(cross(shin, along));
        turn(p, &points, ankle, axis, tip.clamp(low, high) - tip);
    }
}

/// An arm's points below the elbow.
fn forearm(side: usize) -> [usize; 4] {
    [9 + side, 21 + side, 23 + side, 25 + side]
}

/// Keeps the elbow from folding shut, and the upper arm from going far back.
fn arm(p: &mut [V3], side: usize) {
    let f = frame(p);
    let (shoulder, elbow) = (p[5 + side], p[7 + side]);
    let upper = unit(sub(elbow, shoulder));
    let back = (-dot(upper, f.ahead)).atan2(-dot(upper, f.up));
    let most = 80f64.to_radians();
    if back > most && dot(upper, f.up) < 0.5 {
        let mut whole = vec![7 + side];
        whole.extend(forearm(side));
        turn(p, &whole, shoulder, f.left, most - back);
    }
    let (shoulder, elbow, wrist) = (p[5 + side], p[7 + side], p[9 + side]);
    let (upper, lower) = (sub(elbow, shoulder), sub(wrist, elbow));
    let bend = angle(upper, lower);
    let most = 150f64.to_radians();
    if bend > most {
        let axis = unit(cross(upper, lower));
        turn(p, &forearm(side), elbow, axis, most - bend);
    }
}

/// Moves `p` out of the trunk, an oval about the line from hips to neck, and
/// clear of the head.
fn clear(f: &Frame, head: V3, p: V3) -> V3 {
    let up = sub(f.chest, f.hips);
    let tall = long(up);
    let along = (dot(sub(p, f.hips), f.up) / tall.max(1e-6)).clamp(0.0, 1.0);
    let centre = add(f.hips, mul(up, along));
    let off = flat_to(sub(p, centre), f.up);
    let (side, front) = (dot(off, f.left), dot(off, f.ahead));
    let (wide, deep) = (0.15, 0.11);
    let inside = (side / wide).powi(2) + (front / deep).powi(2);
    let mut q = p;
    let level = dot(sub(p, f.hips), f.up);
    if inside < 1.0 && level > -0.05 && level < tall + 0.05 {
        let grow = if inside < 1e-4 {
            // Right in the middle: out to the front.
            q = add(p, mul(f.ahead, deep));
            1.0
        } else {
            1.0 / inside.sqrt()
        };
        if grow > 1.0 {
            q = add(p, mul(off, grow - 1.0));
        }
    }
    let from_head = sub(q, head);
    if long(from_head) < 0.13 {
        q = add(head, mul(unit(from_head), 0.13));
    }
    q
}

/// Keeps elbows and hands outside the body, with the arm's lengths kept.
fn outside(p: &mut [V3], side: usize) {
    let f = frame(p);
    let head = mid(p[3], p[4]);
    let (shoulder, elbow, wrist) = (p[5 + side], p[7 + side], p[9 + side]);
    let (upper, lower) = (long(sub(elbow, shoulder)), long(sub(wrist, elbow)));
    let new_elbow = add(
        shoulder,
        mul(unit(sub(clear(&f, head, elbow), shoulder)), upper),
    );
    let moved = add(wrist, sub(new_elbow, elbow));
    let new_wrist = add(
        new_elbow,
        mul(unit(sub(clear(&f, head, moved), new_elbow)), lower),
    );
    p[7 + side] = new_elbow;
    let by = sub(new_wrist, wrist);
    for j in forearm(side) {
        p[j] = add(p[j], by);
    }
}

/// The nearest points of two segments, as how far along each.
fn nearest(a: (V3, V3), b: (V3, V3)) -> (f64, f64) {
    let (d1, d2, r) = (sub(a.1, a.0), sub(b.1, b.0), sub(a.0, b.0));
    let (aa, ee, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let c = dot(d1, r);
    let bb = dot(d1, d2);
    let denom = aa * ee - bb * bb;
    let mut s = if denom > 1e-12 {
        ((bb * f - c * ee) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let t = ((bb * s + f) / ee.max(1e-12)).clamp(0.0, 1.0);
    s = ((bb * t - c) / aa.max(1e-12)).clamp(0.0, 1.0);
    (s, t)
}

/// Legs don't pass through each other: shins and knees are kept apart, to each
/// one's own side.
fn legs_apart(p: &mut [V3]) {
    let f = frame(p);
    for _ in 0..3 {
        let left = (p[13], p[15]);
        let right = (p[14], p[16]);
        let (s, t) = nearest(left, right);
        let a = add(left.0, mul(sub(left.1, left.0), s));
        let b = add(right.0, mul(sub(right.1, right.0), t));
        let gap = long(sub(a, b));
        let need = 0.11;
        if gap >= need {
            return;
        }
        let away = if gap > 0.02 && dot(sub(a, b), f.left) > 0.0 {
            unit(sub(a, b))
        } else {
            f.left
        };
        let by = (need - gap) / 2.0 + 0.005;
        for side in 0..2 {
            let hip = p[11 + side];
            let sign = if side == 0 { 1.0 } else { -1.0 };
            // Turning the whole leg at the hip moves its middle that far.
            let middle = if side == 0 { a } else { b };
            let reach = sub(middle, hip);
            let goal = add(middle, mul(away, sign * by));
            let axis = cross(reach, sub(goal, hip));
            if long(axis) > 1e-9 {
                turn(p, &leg(side), hip, unit(axis), angle(reach, sub(goal, hip)));
            }
        }
    }
}

/// The hand turns only so far on the wrist.
fn wrist(p: &mut [V3], side: usize) {
    let (elbow, wrist, middle) = (p[7 + side], p[9 + side], p[21 + side]);
    let (lower, hand) = (sub(wrist, elbow), sub(middle, wrist));
    let bend = angle(lower, hand);
    let most = 75f64.to_radians();
    if bend > most {
        let axis = unit(cross(lower, hand));
        turn(
            p,
            &[21 + side, 23 + side, 25 + side],
            wrist,
            axis,
            most - bend,
        );
    }
}

/// Every joint of one reading within its limits.
fn within(p: &mut [V3]) {
    trunk_and_head(p);
    for side in 0..2 {
        hip(p, side);
        knee(p, side);
        arm(p, side);
    }
    for side in 0..2 {
        outside(p, side);
    }
    legs_apart(p);
    for side in 0..2 {
        // Again, for a leg moved since.
        knee(p, side);
        foot(p, side);
        wrist(p, side);
    }
}

/// Smooths what was changed, so that meeting a limit doesn't jerk.
fn smooth_changes(times: &[i64], frames: &mut [V3], was: &[V3]) {
    let n = times.len();
    let changes: Vec<V3> = frames.iter().zip(was).map(|(a, b)| sub(*a, *b)).collect();
    for i in 0..n {
        let near: Vec<(usize, f64)> = (i.saturating_sub(6)..(i + 7).min(n))
            .map(|k| {
                let apart = (times[k] - times[i]) as f64 / 60.0;
                (k, (-0.5 * apart * apart).exp())
            })
            .collect();
        let all: f64 = near.iter().map(|w| w.1).sum();
        for j in 0..N {
            let sum = near.iter().fold([0.0; 3], |sum, &(k, w)| {
                add(sum, mul(changes[k * N + j], w))
            });
            frames[i * N + j] = add(was[i * N + j], mul(sum, 1.0 / all));
        }
    }
}

/// Brings one stretch of readings within what a body can do. `faces` is which
/// way each faced by their feet and face in the picture, or nothing.
pub(super) fn enforce(times: &[i64], faces: &[[f64; 2]], frames: &mut [V3]) {
    debug_assert_eq!(frames.len(), times.len() * N);
    right_way_round(frames, faces);
    steady_heading(times, frames);
    let was = frames.to_vec();
    for p in frames.as_chunks_mut::<N>().0 {
        within(p);
    }
    smooth_changes(times, frames, &was);
    for p in frames.as_chunks_mut::<N>().0 {
        within(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Someone 1.8 m tall standing on the court facing along it, knees a little
    /// bent and arms hanging.
    fn standing() -> [V3; N] {
        let mut p = [[0.0; 3]; N];
        let at = |x: f64, y: f64, z: f64| [4.5 + x, 5.0 + y, z];
        // Facing +y, so their left is -x.
        p[0] = at(0.0, 0.1, 1.64);
        p[1] = at(-0.03, 0.09, 1.67);
        p[2] = at(0.03, 0.09, 1.67);
        p[3] = at(-0.075, 0.02, 1.66);
        p[4] = at(0.075, 0.02, 1.66);
        for (side, x) in [(0usize, -1.0), (1, 1.0)] {
            p[5 + side] = at(0.2 * x, 0.0, 1.46);
            p[7 + side] = at(0.24 * x, 0.0, 1.17);
            p[9 + side] = at(0.25 * x, 0.04, 0.9);
            p[11 + side] = at(0.095 * x, 0.0, 0.93);
            p[13 + side] = at(0.11 * x, 0.06, 0.52);
            p[15 + side] = at(0.12 * x, 0.0, 0.1);
            p[17 + side] = at(0.13 * x, 0.14, 0.03);
            p[19 + side] = at(0.12 * x, -0.06, 0.04);
            p[21 + side] = at(0.25 * x, 0.05, 0.81);
            p[23 + side] = at(0.23 * x, 0.06, 0.81);
            p[25 + side] = at(0.27 * x, 0.04, 0.82);
        }
        p
    }

    fn lengths(p: &[V3]) -> Vec<f64> {
        [(5, 7), (7, 9), (11, 13), (13, 15), (15, 17), (15, 19)]
            .iter()
            .flat_map(|&(a, b)| [long(sub(p[a], p[b])), long(sub(p[a + 1], p[b + 1]))])
            .collect()
    }

    fn kept_lengths(a: &[V3], b: &[V3]) {
        for (i, (x, y)) in lengths(a).iter().zip(lengths(b)).enumerate() {
            assert!((x - y).abs() < 0.01, "length {i}: {x} and {y}");
        }
    }

    #[test]
    fn a_body_within_its_limits_is_left_alone() {
        let was = standing();
        let mut p = was;
        within(&mut p);
        for (j, (a, b)) in was.iter().zip(&p).enumerate() {
            assert!(long(sub(*a, *b)) < 0.02, "point {j}: {a:?} {b:?}");
        }
    }

    #[test]
    fn a_knee_bent_backwards_and_a_foot_turned_round_are_put_right() {
        let mut p = standing();
        // The left knee behind the leg, the right foot pointing back.
        p[13][1] = 5.0 - 0.16;
        for j in [18, 20] {
            p[j] = [p[16][0] * 2.0 - p[j][0], p[16][1] * 2.0 - p[j][1], p[j][2]];
        }
        let was = p;
        within(&mut p);
        let f = frame(&p);
        let knee = flat_to(sub(p[13], p[11]), unit(sub(p[15], p[11])));
        assert!(dot(knee, f.ahead) >= -0.01, "knee still back: {knee:?}");
        assert!(dot(sub(p[18], p[20]), f.ahead) > 0.0, "foot still round");
        kept_lengths(&was, &p);
    }

    #[test]
    fn an_arm_through_the_chest_is_moved_out() {
        let mut p = standing();
        p[9] = [4.5, 5.0, 1.25];
        let by = sub(p[9], standing()[9]);
        for j in [21, 23, 25] {
            p[j] = add(p[j], by);
        }
        let was = p;
        within(&mut p);
        let f = frame(&p);
        let off = flat_to(sub(p[9], add(f.hips, mul(f.up, 0.32))), f.up);
        let (side, front) = (dot(off, f.left), dot(off, f.ahead));
        assert!(
            (side / 0.15).powi(2) + (front / 0.11).powi(2) > 0.85,
            "still inside: {side} {front}"
        );
        let len = |p: &[V3]| (long(sub(p[5], p[7])), long(sub(p[7], p[9])));
        let (a, b) = (len(&was), len(&p));
        assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
    }

    #[test]
    fn labels_taken_the_wrong_way_round_are_swapped_back() {
        let good = standing();
        let mut frames = Vec::new();
        let mut times = Vec::new();
        for i in 0..20 {
            let mut p = good;
            if (8..11).contains(&i) {
                for (a, b) in PAIRS {
                    p.swap(a, b);
                }
            }
            frames.extend(p);
            times.push(i64::from(i) * 33);
        }
        right_way_round(&mut frames, &vec![[0.0, 1.0]; 20]);
        for (i, p) in frames.as_chunks::<N>().0.iter().enumerate() {
            assert!(long(sub(p[5], good[5])) < 1e-9, "reading {i} still swapped");
        }
    }
}
