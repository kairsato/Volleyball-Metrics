//! Players the video loses, mostly behind others. Six a side stay on court
//! through a rally, so what wasn't seen of them is filled in. Their parts are
//! joined up; where they went is worked out from where they were before and
//! after, what their side did meanwhile, keeping clear of others and of the
//! net, and leaning to places the camera couldn't see them; and they are posed
//! stepping there, facing the ball, and playing it where they touched it.
//! What is filled in is marked by its sureness of nought.

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

use vball_events::touch::Action;
use vball_geometry::Camera;

use super::bodies::{Body, PoseFrame, UNNAMED, motion};
use super::smooth::N;

/// On court for each side.
const SIDE: usize = 6;
/// The fastest someone unseen is taken to have got about, joining parts of one
/// player, and how much further on top they may appear.
const QUICK: f64 = 4.5;
const SLACK: f64 = 0.6;
/// Frames are read this far apart, give or take.
const STEP_MS: i64 = 33;
/// Between real and predicted, over this long.
const BLEND_MS: f64 = 300.0;

type V2 = [f64; 2];
type V3 = [f64; 3];

/// A touch in the rally, with who made it and where from.
pub(super) struct Played {
    pub t_ms: i64,
    pub person: u16,
    pub at: Option<V2>,
    pub action: Action,
}

fn sub2(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn add2(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul2(a: V2, k: f64) -> V2 {
    [a[0] * k, a[1] * k]
}
fn long2(a: V2) -> f64 {
    a[0].hypot(a[1])
}
fn lerp2(a: V2, b: V2, f: f64) -> V2 {
    add2(a, mul2(sub2(b, a), f))
}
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
fn unit(a: V3) -> V3 {
    mul(a, 1.0 / dot(a, a).sqrt().max(1e-9))
}
fn lerp(a: V3, b: V3, f: f64) -> V3 {
    add(a, mul(sub(b, a), f))
}
fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}
fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn at_of(f: &PoseFrame) -> V2 {
    [f64::from(f.at[0]), f64::from(f.at[1])]
}

fn middle(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mid = values.len() / 2;
    *values.select_nth_unstable_by(mid, f64::total_cmp).1
}

/// Where someone mostly was.
pub(super) fn mostly(frames: &[PoseFrame]) -> V2 {
    [0, 1].map(|c| middle(frames.iter().map(|f| at_of(f)[c]).collect()))
}

/// Whether one person could have been at `f` and then at `g`: no quicker
/// than anyone gets about, and not through the net.
fn one_person(f: &PoseFrame, g: &PoseFrame) -> bool {
    let (a, b) = (at_of(f), at_of(g));
    let crossed = (a[1] < 8.0 && b[1] > 10.0) || (a[1] > 10.0 && b[1] < 8.0);
    let dt = (g.t_ms - f.t_ms) as f64 / 1000.0;
    !crossed && long2(sub2(a, b)) <= 2.0 * SLACK + QUICK * dt
}

/// Splits any number that was put on two people, each run of frames one person
/// could make kept together. The longest keeps the number; the others become
/// unnamed, to be joined to whoever they carry on.
fn untangled(people: &mut Vec<Body>) {
    let mut next = people
        .iter()
        .map(|b| b.person)
        .max()
        .map_or(UNNAMED, |p| p.max(UNNAMED - 1) + 1);
    let mut split = Vec::new();
    for body in people.iter_mut() {
        let mut runs: Vec<Vec<PoseFrame>> = Vec::new();
        for frame in body.frames.drain(..) {
            let fits = runs
                .iter()
                .enumerate()
                .filter(|(_, run)| run.last().is_some_and(|l| one_person(l, &frame)))
                .max_by_key(|(_, run)| run.last().map(|l| l.t_ms));
            match fits {
                Some((k, _)) => runs[k].push(frame),
                None => runs.push(vec![frame]),
            }
        }
        runs.sort_by_key(|run| std::cmp::Reverse(run.len()));
        let mut runs = runs.into_iter();
        body.frames = runs.next().unwrap_or_default();
        for frames in runs {
            split.push(Body {
                person: next,
                frames,
                ..body.clone()
            });
            next = next.saturating_add(1);
        }
    }
    people.extend(split);
    people.retain(|b| b.frames.len() >= 3);
}

/// How unlike two shirts are, if both were seen.
fn unlike(a: Option<[u8; 3]>, b: Option<[u8; 3]>) -> Option<f64> {
    let (a, b) = (a?, b?);
    Some(
        (0..3)
            .map(|c| (f64::from(a[c]) - f64::from(b[c])).powi(2))
            .sum::<f64>()
            .sqrt(),
    )
}

/// Each body's side of the net, 0 near and 1 far. From behind an end line how
/// far off someone is can't be told well, so those near the net fill whichever
/// side those clearly on one leave short.
fn sides_of(people: &[Body]) -> Vec<usize> {
    let ys: Vec<f64> = people.iter().map(|b| mostly(&b.frames)[1]).collect();
    let clear = |i: usize| (ys[i] - 9.0).abs() > 0.6 && on_court(&people[i]);
    let mut sides: Vec<usize> = ys.iter().map(|&y| usize::from(y > 9.0)).collect();
    let mut count = [0, 1].map(|side| {
        (0..people.len())
            .filter(|&i| clear(i) && sides[i] == side)
            .count()
    });
    // The surer are placed first.
    let mut unsure: Vec<usize> = (0..people.len())
        .filter(|&i| !clear(i) && on_court(&people[i]))
        .collect();
    unsure.sort_by(|&a, &b| (ys[b] - 9.0).abs().total_cmp(&(ys[a] - 9.0).abs()));
    for i in unsure {
        if count[sides[i]] >= SIDE && count[1 - sides[i]] < SIDE {
            sides[i] = 1 - sides[i];
        }
        count[sides[i]] += 1;
    }
    sides
}

/// Whether they were about the court, not on a stand or bench beside it.
pub(super) fn on_court(body: &Body) -> bool {
    let [x, y] = mostly(&body.frames);
    (-0.6..=9.6).contains(&x) && (-3.5..=21.5).contains(&y)
}

/// The frame nearest `t`, within `reach` ms.
fn near(frames: &[PoseFrame], t: i64, reach: i64) -> Option<&PoseFrame> {
    let after = frames.partition_point(|f| f.t_ms < t);
    [after.checked_sub(1), Some(after)]
        .into_iter()
        .flatten()
        .filter_map(|i| frames.get(i))
        .min_by_key(|f| (f.t_ms - t).abs())
        .filter(|f| (f.t_ms - t).abs() <= reach)
}

/// Drops what is a second box on somebody else from those nobody is named on.
fn without_doubles(people: &mut Vec<Body>) {
    for i in 0..people.len() {
        if people[i].person < UNNAMED {
            continue;
        }
        for k in 0..people.len() {
            if k == i
                || (people[k].person >= UNNAMED && people[k].frames.len() <= people[i].frames.len())
            {
                continue;
            }
            let other = &people[k].frames;
            let apart: Vec<(i64, f64)> = people[i]
                .frames
                .iter()
                .filter_map(|f| {
                    let o = near(other, f.t_ms, STEP_MS / 2)?;
                    Some((f.t_ms, long2(sub2(at_of(f), at_of(o)))))
                })
                .collect();
            if apart.len() >= 3 && middle(apart.iter().map(|a| a.1).collect()) < 0.45 {
                let doubled: BTreeSet<i64> =
                    apart.iter().filter(|a| a.1 < 0.8).map(|a| a.0).collect();
                people[i].frames.retain(|f| !doubled.contains(&f.t_ms));
            }
        }
    }
    people.retain(|b| !b.frames.is_empty());
}

/// How well two tracks make one person, lower better, if they could: never
/// seen at once, and every change from one to the other one could have made.
fn joins(a: &Body, b: &Body, quick: f64, slack: f64) -> Option<f64> {
    let mut all: Vec<(&PoseFrame, bool)> = a
        .frames
        .iter()
        .map(|f| (f, false))
        .chain(b.frames.iter().map(|f| (f, true)))
        .collect();
    all.sort_by_key(|f| f.0.t_ms);
    let mut cost = 0.0;
    for pair in all.windows(2) {
        let ((f, from), (g, to)) = (pair[0], pair[1]);
        if from == to {
            continue;
        }
        let dt = (g.t_ms - f.t_ms) as f64 / 1000.0;
        if dt < 0.02 {
            return None;
        }
        let reach = slack + quick * dt;
        let far = long2(sub2(at_of(f), at_of(g)));
        if far > reach {
            return None;
        }
        cost += far / reach;
    }
    Some(cost + unlike(a.shirt, b.shirt).unwrap_or(30.0) / 100.0)
}

/// Joins the parts of players followed under more than one number: mostly
/// ones lost behind others and picked up again as someone new.
fn joined_up(people: &mut Vec<Body>) {
    loop {
        let mut best: Option<(f64, usize, usize)> = None;
        let sides = sides_of(people);
        for side in 0..2 {
            let here: Vec<usize> = (0..people.len())
                .filter(|&i| on_court(&people[i]) && sides[i] == side)
                .collect();
            // More than six on a side must be six seen in parts.
            let (quick, slack) = if here.len() > SIDE {
                (QUICK * 1.4, SLACK * 2.5)
            } else {
                (QUICK, SLACK)
            };
            for &i in &here {
                for &k in &here {
                    let (a, b) = (&people[i], &people[k]);
                    // `b` is taken into `a`: never one named into another,
                    // unless it is a moment's misnaming that makes a seventh.
                    let misnamed = here.len() > SIDE
                        && b.frames.len() < 30
                        && a.frames.len() > 3 * b.frames.len();
                    if i == k
                        || (b.person < UNNAMED && !misnamed)
                        || (a.person >= UNNAMED && a.frames.len() < b.frames.len())
                    {
                        continue;
                    }
                    if let Some(cost) = joins(a, b, quick, slack)
                        && best.is_none_or(|x| cost < x.0)
                    {
                        best = Some((cost, i, k));
                    }
                }
            }
        }
        let Some((_, i, k)) = best else {
            return;
        };
        let taken = people.remove(k);
        let into = &mut people[i - usize::from(k < i)];
        into.frames.extend(taken.frames);
        into.frames.sort_by_key(|f| f.t_ms);
        into.shirt = into.shirt.or(taken.shirt);
        into.shorts = into.shorts.or(taken.shorts);
        into.hair = into.hair.or(taken.hair);
    }
}

/// Who plays: on each side the six seen most, named ones first among equals.
/// Someone unnamed has to have been about a second to count.
fn playing(people: &[Body], sides: &[usize]) -> Vec<usize> {
    let mut out = Vec::new();
    for side in 0..2 {
        let mut here: Vec<usize> = (0..people.len())
            .filter(|&i| {
                let b = &people[i];
                on_court(b) && sides[i] == side && (b.person < UNNAMED || b.frames.len() >= 30)
            })
            .collect();
        here.sort_by_key(|&i| {
            let b = &people[i];
            (
                std::cmp::Reverse(b.frames.len() + if b.person < UNNAMED { 30 } else { 0 }),
                b.person,
            )
        });
        out.extend(here.into_iter().take(SIDE));
    }
    out
}

/// Keeps every player on court for the whole rally, predicting what wasn't
/// seen of them.
pub(super) fn keep(people: &mut Vec<Body>, camera: &Camera, played: &[Played]) {
    untangled(people);
    without_doubles(people);
    joined_up(people);
    let grid: Vec<i64> = people
        .iter()
        .flat_map(|b| b.frames.iter().map(|f| f.t_ms))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if grid.len() < 2 {
        return;
    }
    let sides = sides_of(people);
    let mut chosen = playing(people, &sides);
    // Those seen most first, for the others to keep clear of.
    chosen.sort_by_key(|&i| std::cmp::Reverse(people[i].frames.len()));
    for &i in &chosen {
        let filled = fill(people, &sides, i, &grid, camera, played);
        people[i].frames.extend(filled);
        people[i].frames.sort_by_key(|f| f.t_ms);
    }
    // No one's middle is nearer the net than their own body allows, nor past
    // it: from behind an end line the depth alone can put them there.
    for &i in &chosen {
        for f in &mut people[i].frames {
            f.at[1] = if sides[i] == 0 {
                f.at[1].min(8.85)
            } else {
                f.at[1].max(9.15)
            };
        }
    }
    // Others on court would be a seventh: mostly a second box on one of the
    // six, or a moment's mistake. A named one seen a while is left to show.
    let full = [0, 1].map(|s| chosen.iter().filter(|&&i| sides[i] == s).count() == SIDE);
    let mut i = 0;
    people.retain(|b| {
        let at = i;
        i += 1;
        chosen.contains(&at)
            || !on_court(b)
            || b.frames.len() >= 30 && (b.person < UNNAMED || !full[sides[at]])
    });
}

/// The frames of `people[i]` at the times of `grid` it has none.
fn fill(
    people: &[Body],
    sides: &[usize],
    i: usize,
    grid: &[i64],
    camera: &Camera,
    played: &[Played],
) -> Vec<PoseFrame> {
    let body = &people[i];
    let have: BTreeSet<i64> = body.frames.iter().map(|f| f.t_ms).collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k < grid.len() {
        if have.contains(&grid[k]) {
            k += 1;
            continue;
        }
        let start = k;
        while k < grid.len() && !have.contains(&grid[k]) {
            k += 1;
        }
        let times = &grid[start..k];
        let before = body.frames.iter().rev().find(|f| f.t_ms < times[0]);
        let after = body.frames.iter().find(|f| f.t_ms > times[times.len() - 1]);
        let gap = Gap {
            people,
            sides,
            i,
            times,
            before,
            after,
            camera,
            played,
        };
        out.extend(gap.frames());
    }
    out
}

/// A stretch one player wasn't seen for.
struct Gap<'a> {
    people: &'a [Body],
    sides: &'a [usize],
    i: usize,
    times: &'a [i64],
    before: Option<&'a PoseFrame>,
    after: Option<&'a PoseFrame>,
    camera: &'a Camera,
    played: &'a [Played],
}

/// One player posed at one moment: points around the hips, court metres.
#[derive(Clone, Copy)]
struct Posed {
    joints: [V3; N],
    at: V2,
    lift: f64,
    heading: f64,
}

fn posed(f: &PoseFrame) -> Posed {
    let joints: [V3; N] = std::array::from_fn(|j| {
        std::array::from_fn(|c| {
            f.joints
                .get(j * 3 + c)
                .map_or(0.0, |&v| f64::from(v) / 1000.0)
        })
    });
    Posed {
        joints,
        at: at_of(f),
        lift: f64::from(f.lift),
        heading: heading_of(&joints),
    }
}

/// Which way a body faces across the floor.
fn heading_of(j: &[V3; N]) -> f64 {
    let left = add(sub(j[5], j[6]), sub(j[11], j[12]));
    (-left[0]).atan2(left[1])
}

/// Points as ahead, left and up of a body facing `h`.
fn local(j: &[V3; N], h: f64) -> [V3; N] {
    let (s, c) = h.sin_cos();
    j.map(|[x, y, z]| [x * c + y * s, -x * s + y * c, z])
}

fn court(j: &[V3; N], h: f64) -> [V3; N] {
    let (s, c) = h.sin_cos();
    j.map(|[a, l, z]| [a * c - l * s, a * s + l * c, z])
}

/// `b` taken `f` of the way into `a`, each about its own facing.
fn blend(a: &Posed, b: &Posed, f: f64) -> Posed {
    let heading = a.heading + wrap(b.heading - a.heading) * f;
    let (x, y) = (local(&a.joints, a.heading), local(&b.joints, b.heading));
    let joints: [V3; N] = std::array::from_fn(|j| lerp(x[j], y[j], f));
    Posed {
        joints: court(&joints, heading),
        at: lerp2(a.at, b.at, f),
        lift: a.lift + (b.lift - a.lift) * f,
        heading,
    }
}

/// `values` smoothed over time, `sigma` in ms, the ends held.
fn eased(times: &[i64], values: &[f64], sigma: f64) -> Vec<f64> {
    let n = values.len();
    let reach = (3.0 * sigma / STEP_MS as f64).ceil() as isize;
    (0..n as isize)
        .map(|i| {
            let (mut sum, mut all) = (0.0, 0.0);
            for k in i - reach..=i + reach {
                let at = k.clamp(0, n as isize - 1) as usize;
                let apart = (times[at] - times[i as usize]) as f64
                    + (k - at as isize) as f64 * STEP_MS as f64;
                let w = (-0.5 * (apart / sigma).powi(2)).exp();
                sum += w * values[at];
                all += w;
            }
            sum / all
        })
        .collect()
}

/// How fast they moved across the floor around `t`, going by the frames
/// towards `way` (-1 earlier, 1 later).
fn moving(frames: &[PoseFrame], t: i64, way: i64) -> V2 {
    let Some(here) = near(frames, t, 1) else {
        return [0.0; 2];
    };
    let Some(there) = near(frames, t + way * 200, 120) else {
        return [0.0; 2];
    };
    let dt = (there.t_ms - here.t_ms) as f64 / 1000.0;
    if dt.abs() < 0.05 {
        return [0.0; 2];
    }
    let v = mul2(sub2(at_of(there), at_of(here)), 1.0 / dt);
    let speed = long2(v);
    if speed > 3.0 { mul2(v, 3.0 / speed) } else { v }
}

impl Gap<'_> {
    fn frames(&self) -> Vec<PoseFrame> {
        let path = self.path();
        let body = &self.people[self.i];
        let tall = f64::from(body.height);
        let at = |t: i64| path.at(t);
        let speed_at = |t: i64| long2(path.velocity(t));

        // Which way they faced: the way they ran, else towards the ball.
        let mut heading = match (self.before, self.after) {
            (Some(f), _) => posed(f).heading,
            (None, Some(f)) => posed(f).heading,
            _ => {
                let to = sub2(self.ball(self.times[0]), at(self.times[0]));
                to[1].atan2(to[0])
            }
        };
        let mut last = self.before.map_or(self.times[0] - STEP_MS, |f| f.t_ms);
        let mut headings = Vec::with_capacity(self.times.len());
        // Coming round to how they faced when next seen, in time.
        let next = self.after.map(|f| (f.t_ms, posed(f).heading));
        for &t in self.times {
            let v = path.velocity(t);
            let to = if long2(v) > 2.5 {
                v
            } else {
                sub2(self.ball(t), at(t))
            };
            let mut aim = (long2(to) > 0.5).then(|| to[1].atan2(to[0]));
            if let Some((when, then)) = next {
                let w = smoothstep(1.0 - (when - t) as f64 / 800.0);
                if w > 0.0 {
                    let from = aim.unwrap_or(heading);
                    aim = Some(from + wrap(then - from) * w);
                }
            }
            if let Some(aim) = aim {
                let turn = wrap(aim - heading);
                let most = 4.5 * (t - last).max(0) as f64 / 1000.0;
                heading += turn.clamp(-most, most);
            }
            last = t;
            headings.push(heading);
        }
        let headings = eased(self.times, &headings, 130.0);

        let mut walk = Walk::new(tall, self.before.map(posed));
        let mine: Vec<&Played> = self
            .played
            .iter()
            .filter(|p| p.person == body.person)
            .collect();
        let start = self.before.map(|f| f.t_ms);
        let end = self.after.map(|f| f.t_ms);
        let short = matches!((start, end), (Some(a), Some(b)) if b - a <= 400);
        let mut out = Vec::with_capacity(self.times.len());
        for (&t, &h) in self.times.iter().zip(&headings) {
            let posed_now = if short {
                let (a, b) = (self.before.map(posed), self.after.map(posed));
                let (Some(a), Some(b), Some(from), Some(to)) = (a, b, start, end) else {
                    continue;
                };
                blend(&a, &b, (t - from) as f64 / (to - from).max(1) as f64)
            } else {
                let mut p = walk.pose(t, at(t), path.velocity(t), h, speed_at(t), &mine);
                let span = match (start, end) {
                    (Some(a), Some(b)) => BLEND_MS.min((b - a) as f64 / 2.0),
                    _ => BLEND_MS,
                };
                if let (Some(a), Some(from)) = (self.before, start) {
                    let w = smoothstep(1.0 - (t - from) as f64 / span);
                    if w > 0.0 {
                        p = blend(&p, &posed(a), w);
                    }
                }
                if let (Some(b), Some(to)) = (self.after, end) {
                    let w = smoothstep(1.0 - (to - t) as f64 / span);
                    if w > 0.0 {
                        p = blend(&p, &posed(b), w);
                    }
                }
                // Only the pose is eased into the seen one; the way there
                // already starts and ends where they were seen.
                p.at = at(t);
                p
            };
            // A moment out of sight: every bone goes on turning as it was.
            let turns = match (self.before, self.after) {
                (Some(a), Some(b)) if short => {
                    let f = (t - a.t_ms) as f64 / (b.t_ms - a.t_ms).max(1) as f64;
                    let (a, b) = (a.turns.as_ref(), b.turns.as_ref());
                    a.zip(b).map(|(a, b)| motion::between(a, b, f))
                }
                _ => None,
            };
            out.push(PoseFrame {
                t_ms: t,
                at: [posed_now.at[0] as f32, posed_now.at[1] as f32],
                lift: posed_now.lift as f32,
                joints: posed_now
                    .joints
                    .iter()
                    .flatten()
                    .map(|v| (v * 1000.0).round().clamp(-30000.0, 30000.0) as i16)
                    .collect(),
                sure: 0.0,
                turns,
            });
        }
        out
    }

    /// Where the ball was about, on the floor: between where it was played.
    fn ball(&self, t: i64) -> V2 {
        let spots: Vec<(i64, V2)> = self
            .played
            .iter()
            .filter_map(|p| Some((p.t_ms, p.at?)))
            .collect();
        let after = spots.partition_point(|s| s.0 <= t);
        match (after.checked_sub(1).map(|i| spots[i]), spots.get(after)) {
            (Some(a), Some(&b)) => lerp2(a.1, b.1, (t - a.0) as f64 / (b.0 - a.0).max(1) as f64),
            (Some(a), None) => a.1,
            (None, Some(&b)) => b.1,
            (None, None) => [4.5, 9.0],
        }
    }

    /// Where they went: found by trial moves from a smooth way between what
    /// was seen, weighing how they would have moved and could have been unseen.
    fn path(&self) -> Path {
        let body = &self.people[self.i];
        let frames = &body.frames;
        let side = self.sides[self.i];
        let from = self.before.map_or(self.times[0], |f| f.t_ms);
        let to = self
            .after
            .map_or(self.times[self.times.len() - 1], |f| f.t_ms);
        let count = (((to - from) as f64 / 100.0).round() as usize).max(1);
        let step = ((to - from) as f64 / count as f64).max(STEP_MS as f64);
        let h = step / 1000.0;
        let time = |k: usize| from + (k as f64 * step).round() as i64;

        let start = self.before.map(|f| (at_of(f), moving(frames, f.t_ms, -1)));
        let end = self.after.map(|f| (at_of(f), moving(frames, f.t_ms, 1)));
        let span = (to - from) as f64 / 1000.0;
        let coast = |s: f64| 0.4 * (1.0 - (-s / 0.4).exp());
        let mut p: Vec<V2> = (0..=count)
            .map(|k| {
                let s = k as f64 * h;
                match (start, end) {
                    (Some((a, v)), Some((b, w))) => {
                        let u = (s / span.max(1e-3)).clamp(0.0, 1.0);
                        let (u2, u3) = (u * u, u * u * u);
                        let reach = span.min(0.6);
                        std::array::from_fn(|c| {
                            (2.0 * u3 - 3.0 * u2 + 1.0) * a[c]
                                + (u3 - 2.0 * u2 + u) * v[c] * reach
                                + (3.0 * u2 - 2.0 * u3) * b[c]
                                + (u3 - u2) * w[c] * reach
                        })
                    }
                    (Some((a, v)), None) => add2(a, mul2(v, coast(s))),
                    (None, Some((b, w))) => sub2(b, mul2(w, coast(span - s))),
                    (None, None) => mostly(frames),
                }
            })
            .collect();

        // What the rest of their side did, and where everyone was, at each node.
        let drift: Vec<V2> = (0..=count)
            .map(|k| {
                let t = time(k);
                let moves: Vec<V2> = self
                    .people
                    .iter()
                    .enumerate()
                    .filter(|&(j, o)| j != self.i && on_court(o) && self.sides[j] == side)
                    .filter_map(|(_, o)| {
                        let a = near(&o.frames, t - 100, STEP_MS)?;
                        let b = near(&o.frames, t + 100, STEP_MS)?;
                        (a.sure > 0.0 && b.sure > 0.0 && b.t_ms > a.t_ms).then(|| {
                            mul2(sub2(at_of(b), at_of(a)), 1000.0 / (b.t_ms - a.t_ms) as f64)
                        })
                    })
                    .collect();
                let n = moves.len().max(1) as f64;
                mul2(moves.into_iter().fold([0.0; 2], add2), 0.5 / n)
            })
            .collect();
        let others: Vec<Vec<(V2, f64)>> = (0..=count)
            .map(|k| {
                self.people
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| j != self.i)
                    .filter_map(|(_, o)| {
                        let f = near(&o.frames, time(k), 100)?;
                        Some((at_of(f), f64::from(o.height)))
                    })
                    .collect()
            })
            .collect();
        let touched: Vec<(usize, V2)> = self
            .played
            .iter()
            .filter(|t| t.person == body.person && (from..=to).contains(&t.t_ms))
            .filter_map(|t| {
                let k = ((t.t_ms - from) as f64 / step).round() as usize;
                Some((k.min(count), t.at?))
            })
            .collect();

        let ghost_before = start.map(|(a, v)| sub2(a, mul2(v, h)));
        let ghost_after = end.map(|(b, w)| add2(b, mul2(w, h)));
        let tall = f64::from(body.height);
        let anchor = start.or(end).map(|s| s.0).unwrap_or(p[0]);
        // Their own side of the net, unless seen nearer or past it.
        let line =
            [start, end]
                .iter()
                .flatten()
                .fold(if side == 0 { 8.7_f64 } else { 9.3 }, |line, s| {
                    if side == 0 {
                        line.max(s.0[1])
                    } else {
                        line.min(s.0[1])
                    }
                });
        let node = |p: &[V2], k: usize| -> f64 {
            let q = p[k];
            let mut cost = 0.0;
            let off = if side == 0 { q[1] - line } else { line - q[1] };
            cost += 40.0 * off.max(0.0).powi(2);
            let out = (-2.5 - q[0])
                .max(q[0] - 11.5)
                .max(-6.0 - q[1])
                .max(q[1] - 24.0);
            cost += 10.0 * out.max(0.0).powi(2);
            for &(o, _) in &others[k] {
                cost += 10.0 * (0.7 - long2(sub2(q, o))).max(0.0).powi(2);
            }
            cost += 1.5
                * (seen(self.camera, q, tall, &others[k]) - 0.25)
                    .max(0.0)
                    .powi(2);
            for &(at, spot) in &touched {
                if at == k {
                    cost += 4.0 * long2(sub2(q, spot)).powi(2);
                }
            }
            // With nothing seen on one side of the stretch, not far off.
            if start.is_none() || end.is_none() {
                cost += 0.08 * long2(sub2(q, anchor)).powi(2);
            }
            cost
        };
        // The point at `k`, counting one past each end where it was seen.
        let point = |p: &[V2], k: isize| -> Option<V2> {
            if k < 0 {
                ghost_before
            } else if k as usize > count {
                ghost_after
            } else {
                Some(p[k as usize])
            }
        };
        let bend = |p: &[V2], k: isize| -> f64 {
            match (point(p, k - 1), point(p, k), point(p, k + 1)) {
                (Some(a), Some(b), Some(c)) => {
                    let turn = [a[0] - 2.0 * b[0] + c[0], a[1] - 2.0 * b[1] + c[1]];
                    0.15 * (long2(turn) / (h * h)).powi(2)
                }
                _ => 0.0,
            }
        };
        let pace = |p: &[V2], k: usize| -> f64 {
            if k >= count {
                return 0.0;
            }
            let v = mul2(sub2(p[k + 1], p[k]), 1.0 / h);
            let speed = long2(v);
            0.15 * long2(sub2(v, drift[k])).powi(2) + 5.0 * (speed - 4.0).max(0.0).powi(2)
        };
        let around = |p: &[V2], k: usize| -> f64 {
            let i = k as isize;
            node(p, k)
                + bend(p, i - 1)
                + bend(p, i)
                + bend(p, i + 1)
                + if k > 0 { pace(p, k - 1) } else { 0.0 }
                + pace(p, k)
        };
        let free = |k: usize| !(k == 0 && start.is_some() || k == count && end.is_some());
        let mut reach = 0.6;
        while reach > 0.004 {
            let mut better = false;
            for k in (0..=count).filter(|&k| free(k)) {
                let mut best = around(&p, k);
                let was = p[k];
                let mut to = was;
                for [dx, dy] in [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]] {
                    p[k] = [was[0] + dx * reach, was[1] + dy * reach];
                    let cost = around(&p, k);
                    if cost < best - 1e-6 {
                        best = cost;
                        to = p[k];
                        better = true;
                    }
                }
                p[k] = to;
            }
            if !better {
                reach *= 0.5;
            }
        }
        Path { from, step, p }
    }
}

/// Where someone went through a gap, a point every `step` ms from `from`.
struct Path {
    from: i64,
    step: f64,
    p: Vec<V2>,
}

impl Path {
    fn at(&self, t: i64) -> V2 {
        let n = self.p.len() - 1;
        if n == 0 {
            return self.p[0];
        }
        let s = ((t - self.from) as f64 / self.step).clamp(0.0, n as f64);
        let k = (s.floor() as usize).min(n - 1);
        let u = s - k as f64;
        // Catmull-Rom through the points either side.
        let (a, b, c, d) = (
            self.p[k.saturating_sub(1)],
            self.p[k],
            self.p[k + 1],
            self.p[(k + 2).min(n)],
        );
        std::array::from_fn(|i| {
            b[i] + 0.5
                * u
                * (c[i] - a[i]
                    + u * (2.0 * a[i] - 5.0 * b[i] + 4.0 * c[i] - d[i]
                        + u * (3.0 * (b[i] - c[i]) + d[i] - a[i])))
        })
    }

    fn velocity(&self, t: i64) -> V2 {
        let (a, b) = (self.at(t - 60), self.at(t + 60));
        mul2(sub2(b, a), 1000.0 / 120.0)
    }
}

/// How much of someone standing at `p` the camera would have seen, 0 to 1:
/// less outside the picture or behind those nearer it.
fn seen(camera: &Camera, p: V2, tall: f64, others: &[(V2, f64)]) -> f64 {
    let outline = |q: V2, tall: f64| -> Option<[f64; 4]> {
        let feet = camera.project([q[0], q[1], 0.0])?;
        let head = camera.project([q[0], q[1], tall])?;
        let high = (feet[1] - head[1]).abs();
        let x = (feet[0] + head[0]) / 2.0;
        Some([x - 0.15 * high, head[1], x + 0.15 * high, feet[1]])
    };
    let area = |a: [f64; 4]| (a[2] - a[0]).max(0.0) * (a[3] - a[1]).max(0.0);
    let shared = |a: [f64; 4], b: [f64; 4]| {
        area([
            a[0].max(b[0]),
            a[1].max(b[1]),
            a[2].min(b[2]),
            a[3].min(b[3]),
        ])
    };
    let Some(mine) = outline(p, tall) else {
        return 0.0;
    };
    let whole = area(mine).max(1e-9);
    let mut left = shared(mine, [0.0, 0.0, camera.width, camera.height]) / whole;
    let eye = camera.position();
    let far = |q: V2| (q[0] - eye[0]).hypot(q[1] - eye[1]);
    for &(q, tall) in others {
        if far(q) < far(p) - 0.25
            && let Some(theirs) = outline(q, tall)
        {
            left *= 1.0 - shared(mine, theirs) / whole;
        }
    }
    left
}

/// Heights and lengths of a body 1.85 m tall, to be scaled.
const HIP: f64 = 0.916;
const ANKLE: f64 = 0.09;

/// A foot through the walk: where it is, which way it points, and the step it
/// is taking.
#[derive(Clone, Copy)]
struct Foot {
    at: V2,
    way: f64,
    step: Option<(V2, f64, i64, f64)>,
}

/// Stepping through a gap: feet planted until the body has moved off them.
struct Walk {
    scale: f64,
    feet: Option<[Foot; 2]>,
    last: Option<i64>,
    stride: f64,
    /// The hips' height as it was.
    high: Option<f64>,
}

/// Where arms go: each of upper and fore arm as out, ahead and up, for the
/// left and right.
type Arms = [[V3; 2]; 2];

const READY: Arms = [
    [[0.25, 0.3, -0.92], [-0.15, 0.85, -0.45]],
    [[0.25, 0.3, -0.92], [-0.15, 0.85, -0.45]],
];
/// Both arms together in front, to pass.
const PASS: Arms = [
    [[-0.15, 0.7, -0.7], [-0.35, 0.8, -0.5]],
    [[-0.15, 0.7, -0.7], [-0.35, 0.8, -0.5]],
];
/// Hands over the forehead, to set.
const SET: Arms = [
    [[0.55, 0.65, 0.2], [-0.65, 0.25, 0.72]],
    [[0.55, 0.65, 0.2], [-0.65, 0.25, 0.72]],
];
/// The right arm up and striking.
const HIT: Arms = [
    [[0.15, 0.6, 0.45], [0.0, 0.7, 0.6]],
    [[0.2, 0.25, 0.95], [0.0, 0.35, 0.94]],
];
const BLOCK: Arms = [
    [[0.1, 0.3, 0.95], [0.0, 0.25, 0.97]],
    [[0.1, 0.3, 0.95], [0.0, 0.25, 0.97]],
];

fn mix(a: Arms, b: Arms, f: f64) -> Arms {
    std::array::from_fn(|s| std::array::from_fn(|k| unit(lerp(unit(a[s][k]), unit(b[s][k]), f))))
}

impl Walk {
    fn new(tall: f64, from: Option<Posed>) -> Walk {
        let scale = tall / 1.85;
        let feet = from.map(|p| {
            std::array::from_fn(|side| {
                let ankle = p.joints[15 + side];
                let toe = sub(p.joints[17 + side], p.joints[19 + side]);
                Foot {
                    at: [p.at[0] + ankle[0], p.at[1] + ankle[1]],
                    way: toe[1].atan2(toe[0]),
                    step: None,
                }
            })
        });
        Walk {
            scale,
            feet,
            last: None,
            stride: 0.0,
            high: None,
        }
    }

    fn pose(
        &mut self,
        t: i64,
        at: V2,
        v: V2,
        heading: f64,
        speed: f64,
        touches: &[&Played],
    ) -> Posed {
        let s = self.scale;
        let (sin, cos) = heading.sin_cos();
        let (ahead, left) = ([cos, sin], [-sin, cos]);
        let dt = self
            .last
            .map_or(0.033, |l| (t - l).clamp(1, 100) as f64 / 1000.0);
        self.last = Some(t);
        self.stride += speed * dt;

        // Feet: left is side 0, kept out and a little forward of the hips.
        let home = |side: usize, lead: f64| {
            let out = if side == 0 { 1.0 } else { -1.0 };
            add2(
                add2(at, mul2(left, out * 0.17 * s)),
                add2(mul2(ahead, 0.03 * s), mul2(v, lead)),
            )
        };
        let toes = |side: usize| heading + if side == 0 { 0.12 } else { -0.12 };
        let feet = self.feet.get_or_insert_with(|| {
            std::array::from_fn(|side| Foot {
                at: home(side, 0.0),
                way: toes(side),
                step: None,
            })
        });
        let mut lifts = [0.0; 2];
        for (side, foot) in feet.iter_mut().enumerate() {
            if let Some((from, way, began, length)) = foot.step {
                let u = (t - began) as f64 / length;
                let target = home(side, 0.1 + length / 1000.0 * (1.0 - u.min(1.0)));
                if u >= 1.0 {
                    foot.at = target;
                    foot.way = toes(side);
                    foot.step = None;
                } else {
                    foot.at = lerp2(from, target, smoothstep(u));
                    foot.way = way + wrap(toes(side) - way) * smoothstep(u);
                    lifts[side] = 0.09 * s * (PI * u).sin();
                }
            }
        }
        let off = |side: usize, foot: &Foot| {
            let d = sub2(foot.at, home(side, 0.1));
            let turned = wrap(toes(side) - foot.way).abs();
            // A foot left on the wrong side of the other has to move.
            let across = sub2(foot.at, at);
            let out = if side == 0 { 1.0 } else { -1.0 };
            let crossed = (across[0] * left[0] + across[1] * left[1]) * out < 0.02;
            long2(d) + 0.3 * turned + if crossed { 0.3 } else { 0.0 }
        };
        let stepping = |f: &Foot| f.step.is_some();
        let busy = feet.iter().any(|f| {
            f.step.is_some_and(|(_, _, began, length)| {
                speed < 2.2 || ((t - began) as f64) < 0.55 * length
            })
        });
        if !busy {
            let need = if speed > 0.4 { 0.14 } else { 0.24 };
            let pick = (0..2)
                .filter(|&side| !stepping(&feet[side]))
                .map(|side| (off(side, &feet[side]), side))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((far, side)) = pick
                && far > need
            {
                let length = (320.0 - 35.0 * speed).clamp(200.0, 320.0);
                feet[side].step = Some((feet[side].at, feet[side].way, t, length));
            }
        }
        // No leg reaches further than this from the hips.
        for (side, foot) in feet.iter_mut().enumerate() {
            let out = if side == 0 { 1.0 } else { -1.0 };
            let hip = add2(at, mul2(left, out * 0.097 * s));
            let reach = sub2(foot.at, hip);
            if long2(reach) > 0.6 * s {
                foot.at = add2(hip, mul2(reach, 0.6 * s / long2(reach)));
            }
        }
        let feet = *feet;

        // What the arms and body are doing.
        let run = smoothstep((speed - 1.0) / 1.5);
        let swing = (self.stride / (1.4 * s) * TAU).sin();
        let mut running = READY;
        for (side, arm) in running.iter_mut().enumerate() {
            let w = if side == 0 { swing } else { -swing };
            *arm = [
                [0.15, 0.45 * w, -0.9],
                [-0.05, 0.75 + 0.2 * w, -0.3 + 0.3 * w.max(0.0)],
            ];
        }
        let mut arms = mix(READY, running, run);
        let mut crouch = 0.13 - 0.02 * run;
        let mut lean = 20.0 - 6.0 * run;
        let mut lift = 0.0;
        for touch in touches {
            let apart = (t - touch.t_ms) as f64;
            if apart.abs() >= 450.0 {
                continue;
            }
            let w = 0.5 * (1.0 + (PI * apart / 450.0).cos());
            let (to, down, tip, jump) = match touch.action {
                Action::Reception | Action::Dig | Action::FreeBall => (PASS, 0.25, 30.0, 0.0),
                Action::Set => (SET, 0.08, 5.0, 0.0),
                Action::Attack => (HIT, 0.0, -8.0, 0.55),
                Action::Serve => (HIT, 0.02, 0.0, 0.3),
                Action::Block => (BLOCK, 0.0, 0.0, 0.45),
            };
            let reach = (w * 1.6).min(1.0);
            arms = mix(arms, to, reach);
            crouch += (down - crouch) * w;
            lean += (tip - lean) * w;
            let u = apart / 320.0;
            if u.abs() < 1.0 {
                lift = f64::max(lift, jump * (1.0 - u * u));
            }
        }

        // The hips as high as the crouch and the legs' reach let them be.
        let (thigh, shin) = (0.416 * s, 0.411 * s);
        let ankles: [V3; 2] = std::array::from_fn(|side| {
            [feet[side].at[0], feet[side].at[1], ANKLE * s + lifts[side]]
        });
        let hips_at = |side: usize| {
            let out = if side == 0 { 1.0 } else { -1.0 };
            add2(at, mul2(left, out * 0.097 * s))
        };
        let mut aim = (HIP - crouch) * s;
        let mut most = f64::INFINITY;
        for (side, ankle) in ankles.iter().enumerate() {
            let flat = long2(sub2([ankle[0], ankle[1]], hips_at(side)));
            let top = |stretch: f64| {
                let room = (stretch * (thigh + shin)).powi(2) - flat * flat;
                ankle[2] + room.max(0.01).sqrt()
            };
            aim = aim.min(top(0.96));
            most = most.min(top(0.999));
        }
        let ease = 1.0 - (-dt / 0.12).exp();
        let was = self.high.unwrap_or(aim);
        let high = (was + (aim - was) * ease).min(most);
        self.high = Some(high);

        // Points around the hips: out to the side, ahead and up.
        let place = |out: f64, forward: f64, up: f64| -> V3 {
            [
                left[0] * out + ahead[0] * forward,
                left[1] * out + ahead[1] * forward,
                up,
            ]
        };
        let (tip_s, tip_c) = f64::to_radians(lean).sin_cos();
        let torso = |out: f64, forward: f64, up: f64| {
            place(
                out,
                forward * tip_c + up * tip_s,
                up * tip_c - forward * tip_s,
            )
        };
        let mut j = [[0.0; 3]; N];
        for side in 0..2 {
            let out = if side == 0 { 1.0 } else { -1.0 };
            j[5 + side] = torso(out * 0.2035 * s, 0.02 * s, 0.532 * s);
            j[11 + side] = place(out * 0.097 * s, 0.0, 0.0);
        }
        // The head is held up, looking ahead though the back leans.
        let neck = torso(0.0, 0.02 * s, 0.532 * s);
        let head_tip = f64::to_radians(lean * 0.3).sin_cos();
        let head = |out: f64, forward: f64, up: f64| {
            let (hs, hc) = head_tip;
            add(
                neck,
                place(
                    out,
                    (forward - 0.02 * s) * hc + up * hs,
                    up * hc - (forward - 0.02 * s) * hs,
                ),
            )
        };
        j[0] = head(0.0, 0.11 * s, 0.252 * s);
        for side in 0..2 {
            let out = if side == 0 { 1.0 } else { -1.0 };
            j[1 + side] = head(out * 0.0325 * s, 0.08 * s, 0.282 * s);
            j[3 + side] = head(out * 0.0785 * s, 0.0, 0.252 * s);
        }
        for side in 0..2 {
            let out = if side == 0 { 1.0 } else { -1.0 };
            let [upper, fore] = arms[side].map(unit);
            let shoulder = j[5 + side];
            let elbow = add(
                shoulder,
                mul(place(out * upper[0], upper[1], upper[2]), 0.3 * s),
            );
            let along = unit(place(out * fore[0], fore[1], fore[2]));
            let wrist = add(elbow, mul(along, 0.278 * s));
            let front = place(0.0, 1.0, 0.0);
            let across = unit(sub(front, mul(along, dot(front, along))));
            j[7 + side] = elbow;
            j[9 + side] = wrist;
            j[21 + side] = add(wrist, mul(along, 0.096 * s));
            j[23 + side] = add(add(wrist, mul(along, 0.087 * s)), mul(across, 0.03 * s));
            j[25 + side] = add(add(wrist, mul(along, 0.079 * s)), mul(across, -0.035 * s));
        }
        // Legs: the knee where thigh and shin meet, bent forward.
        for side in 0..2 {
            let out = if side == 0 { 1.0 } else { -1.0 };
            let hip = j[11 + side];
            let ankle = [
                ankles[side][0] - at[0],
                ankles[side][1] - at[1],
                ankles[side][2] - high,
            ];
            let to = sub(ankle, hip);
            let long = dot(to, to).sqrt();
            let u = unit(to);
            let d = long.clamp((thigh - shin).abs() + 0.02, thigh + shin - 1e-3);
            let ankle = add(hip, mul(u, d));
            let a = (thigh * thigh - shin * shin + d * d) / (2.0 * d);
            let r = (thigh * thigh - a * a).max(0.0).sqrt();
            let pole = place(out * 0.12, 1.0, 0.0);
            let bent = unit(sub(pole, mul(u, dot(pole, u))));
            j[13 + side] = add(add(hip, mul(u, a)), mul(bent, r));
            j[15 + side] = ankle;
            let way = feet[side].way;
            let toe = [way.cos(), way.sin()];
            let floor = lifts[side] - high;
            j[17 + side] = [
                ankle[0] + toe[0] * 0.19 * s,
                ankle[1] + toe[1] * 0.19 * s,
                floor + 0.02 * s,
            ];
            j[19 + side] = [
                ankle[0] - toe[0] * 0.062 * s,
                ankle[1] - toe[1] * 0.062 * s,
                floor + 0.03 * s,
            ];
        }
        Posed {
            joints: j,
            at,
            lift,
            heading,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at the side of the court, level with the net.
    fn side_on() -> Camera {
        Camera {
            rotation: [1.625_933_872, 1.549_944_649, -1.024_538_394],
            translation: [-8.494_178_027, -2.190_988_841, 15.346_367_310],
            focal_px: 757.126,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    }

    /// Someone standing ready at `at`, facing the net, as `Walk` poses them.
    fn standing(at: V2) -> Posed {
        let facing = if at[1] < 9.0 { PI / 2.0 } else { -PI / 2.0 };
        Walk::new(1.85, None).pose(0, at, [0.0; 2], facing, 0.0, &[])
    }

    fn frame(t: i64, at: V2) -> PoseFrame {
        let p = standing(at);
        PoseFrame {
            t_ms: t,
            at: [at[0] as f32, at[1] as f32],
            lift: 0.0,
            joints: p
                .joints
                .iter()
                .flatten()
                .map(|v| (v * 1000.0).round() as i16)
                .collect(),
            sure: 0.9,
            turns: None,
        }
    }

    fn body(person: u16, times: impl Iterator<Item = i64>, at: impl Fn(i64) -> V2) -> Body {
        Body {
            person,
            height: 1.85,
            shirt: Some([200, 40, 40]),
            shorts: None,
            hair: None,
            frames: times.map(|t| frame(t, at(t))).collect(),
        }
    }

    /// The times of three seconds of readings.
    fn every() -> impl Iterator<Item = i64> {
        (0..90).map(|i| i * STEP_MS)
    }

    #[test]
    fn parts_of_one_player_are_joined_and_the_gap_filled() {
        let walk = |t: i64| [2.0 + t as f64 / 3000.0, 4.0];
        let mut people = vec![
            body(3, every().filter(|&t| t < 900), walk),
            body(UNNAMED + 4, every().filter(|&t| t > 1900), walk),
            body(5, every(), |_| [6.0, 6.0]),
        ];
        keep(&mut people, &side_on(), &[]);
        assert_eq!(people.len(), 2);
        let three = people.iter().find(|b| b.person == 3).unwrap();
        assert_eq!(three.frames.len(), 90);
        for pair in three.frames.windows(2) {
            let moved = long2(sub2(at_of(&pair[1]), at_of(&pair[0])));
            assert!(moved < 0.2, "jumped {moved} at {}", pair[1].t_ms);
        }
        let between = three.frames.iter().filter(|f| f.sure == 0.0).count();
        assert!((28..=32).contains(&between), "{between}");
    }

    #[test]
    fn someone_seen_late_is_there_from_the_start_and_keeps_clear() {
        let mut people = vec![
            body(3, every().filter(|&t| t > 1500), |_| [3.0, 5.0]),
            body(5, every(), |_| [3.1, 5.6]),
        ];
        keep(&mut people, &side_on(), &[]);
        let late = &people[0];
        assert_eq!(late.frames.first().unwrap().t_ms, 0);
        for f in late.frames.iter().filter(|f| f.t_ms < 1200) {
            let at = at_of(f);
            assert!(long2(sub2(at, [3.1, 5.6])) > 0.45, "{at:?}");
            assert!(long2(sub2(at, [3.0, 5.0])) < 1.5, "{at:?}");
        }
    }

    #[test]
    fn a_predicted_walk_keeps_its_feet_down_and_its_knees_forward() {
        let path = |t: i64| [4.5, 2.0 + 1.5 * (t as f64 / 1000.0)];
        let mut walk = Walk::new(1.85, None);
        let mut planted: [Option<V2>; 2] = [None, None];
        let mut steps = 0;
        for i in 0..90 {
            let t = i * STEP_MS;
            let p = walk.pose(t, path(t), [0.0, 1.5], PI / 2.0, 1.5, &[]);
            for side in 0..2 {
                let ankle = p.joints[15 + side];
                let spot = [p.at[0] + ankle[0], p.at[1] + ankle[1]];
                let down = walk.feet.unwrap()[side].step.is_none();
                if down {
                    if let Some(was) = planted[side] {
                        assert!(long2(sub2(spot, was)) < 0.02, "slid at {t}");
                    } else {
                        steps += 1;
                    }
                }
                planted[side] = down.then_some(spot);
                // The knee ahead of the line from hip to ankle.
                let (hip, knee) = (p.joints[11 + side], p.joints[13 + side]);
                let along = sub(ankle, hip);
                let off = sub(
                    sub(knee, hip),
                    mul(along, dot(sub(knee, hip), along) / dot(along, along)),
                );
                assert!(off[1] > -0.02, "knee back at {t}: {off:?}");
            }
        }
        assert!((8..40).contains(&steps), "{steps}");
    }

    #[test]
    fn a_place_behind_someone_is_seen_less_than_beside_them() {
        let camera = side_on();
        let eye = camera.position();
        let near_one = [3.0, 9.0];
        let away = [near_one[0] - eye[0], near_one[1] - eye[1]];
        let behind = add2(near_one, mul2(away, 1.0 / long2(away)));
        let beside = [behind[0], behind[1] + 2.0];
        let others = [(near_one, 1.85)];
        assert!(seen(&camera, behind, 1.85, &others) < 0.5);
        assert!(seen(&camera, beside, 1.85, &others) > 0.9);
    }
}
