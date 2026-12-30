//! Bodies given real movement. Once a rally's players have been read and stood
//! on the court, each stretch of each player is read again as one movement
//! (`vball_vision::motion`), which gives every joint's turn. Only where the
//! body is, and one size for each player, is worked out here: by where the
//! joints are seen, by the floor under feet that are still, and by gravity
//! while neither foot is down. Then feet that are still are held still.

use std::sync::mpsc::sync_channel;

use nalgebra::{Matrix3, Quaternion, Rotation3, UnitQuaternion, Vector3};
use vball_vision::motion::{
    BATCH, JOINTS, Look, Motion, MotionModel, PARENTS, Pending, Pinhole, STILL, Square, ready,
};
use vball_vision::runtime::Device;

use vball_events::touch::Action;

use super::super::smooth::{Band, Eye};
use super::arms::{self, FirstRead};
use super::*;

type Vec3 = Vector3<f64>;
type Turn = UnitQuaternion<f64>;
/// Every joint's turn, or place, at one moment.
type Turns = [Turn; JOINTS];
type Places = [Vec3; JOINTS];

/// The joints whose turns are kept, in the order they are kept: hips, spine,
/// chest, neck and head; each side's shoulder, arm, forearm, hand, thigh, shin,
/// foot and toes; then three bones for each finger, thumbs first.
pub const TURNED: [usize; 52] = [
    0, 1, 2, 3, 4, 6, 11, 12, 13, 14, 67, 68, 69, 70, 39, 40, 41, 42, 72, 73, 74, 75, 15, 16, 17,
    20, 21, 22, 25, 26, 27, 30, 31, 32, 35, 36, 37, 43, 44, 45, 48, 49, 50, 53, 54, 55, 58, 59, 60,
    63, 64, 65,
];
/// A kept turn's numbers are this much to one.
const FINE: f64 = 10_000.0;

/// Hip, knee, ankle and ball of the foot, left and right.
const LEGS: [[usize; 4]; 2] = [[67, 68, 69, 70], [72, 73, 74, 75]];
/// Upper arm, forearm and hand, left and right, and each hand's first finger joint.
const ARMS: [[usize; 3]; 2] = [[12, 13, 14], [40, 41, 42]];
const FINGERS: [std::ops::Range<usize>; 2] = [15..39, 43..67];
/// Each finger's three joints, thumbs first.
const KNUCKLES: [[[usize; 3]; 5]; 2] = [
    [
        [15, 16, 17],
        [20, 21, 22],
        [25, 26, 27],
        [30, 31, 32],
        [35, 36, 37],
    ],
    [
        [43, 44, 45],
        [48, 49, 50],
        [53, 54, 55],
        [58, 59, 60],
        [63, 64, 65],
    ],
];
/// How far apart the wrists are with the hands clasped, in metres.
const CLASPED: f64 = 0.07;
const HEAD: usize = 6;
const HEAD_TOP: usize = 7;
/// How high the ankle and the ball of a foot are when it stands flat.
const FLAT: [f64; 2] = [0.085, 0.036];
/// Stretches with fewer pictures than this are left as they were.
const FEWEST: usize = LEAST;
/// A stretch ends where a player isn't seen for this long.
const APART_MS: i64 = 400;
/// How quickly bodies usually change speed towards the camera or away from it,
/// in metres a second each second. The picture hardly shows that, so a leg read
/// a little too long or short came out as the whole body lurching to and fro,
/// which only showed from somewhere else. Across the picture, where it would be
/// seen, it is twice this.
const UNSEEN: f64 = 3.0;
/// How firmly the hips go by feet that are still, away from the camera and
/// across the picture. The legs are bent to those feet afterwards (`hold`).
const TIED: [f64; 2] = [60.0, 250.0];
/// Someone read as somebody else for longer than this isn't noticed.
const STRAY_MS: i64 = 600;

/// One stretch of one player.
struct Stretch {
    body: usize,
    /// Which of their frames, from and to.
    from: usize,
    to: usize,
    times: Vec<i64>,
    squares: Vec<Square>,
    looks: Vec<Option<Look>>,
}

/// Whether bodies can be given movement here: the models are there, and
/// something quick enough to run them.
pub fn able(manifest: &Manifest, models: &Path, device: Device) -> bool {
    device != Device::Cpu && ready(manifest, models)
}

fn point(f: &PoseFrame, j: usize) -> Vec3 {
    Vec3::from_fn(|c, _| f64::from(f.joints[j * 3 + c]) / 1000.0)
}

/// Every kept point of a frame, in the court.
fn points(f: &PoseFrame) -> [Vec3; 27] {
    let around: [Vec3; 27] = std::array::from_fn(|j| point(f, j));
    let low = FEET
        .iter()
        .map(|&(j, up)| around[j].z - up)
        .fold(f64::INFINITY, f64::min);
    let hips = Vec3::new(
        f64::from(f.at[0]),
        f64::from(f.at[1]),
        f64::from(f.lift) - low,
    );
    around.map(|p| p + hips)
}

/// The squares to look in: around the body as first read, steadied over five
/// pictures, with the room the models were taught to expect.
fn squares(camera: &Camera, frames: &[PoseFrame]) -> Option<Vec<Square>> {
    let boxes: Vec<[f64; 4]> = frames
        .iter()
        .map(|f| {
            let seen: Vec<[f64; 2]> = points(f)
                .iter()
                .filter_map(|p| camera.project([p.x, p.y, p.z]))
                .collect();
            let least = |c: usize| seen.iter().map(|p| p[c]).fold(f64::INFINITY, f64::min);
            let most = |c: usize| seen.iter().map(|p| p[c]).fold(f64::NEG_INFINITY, f64::max);
            let b = [least(0), least(1), most(0), most(1)];
            let pad = 0.05 * (b[3] - b[1]);
            (seen.len() == 27).then(|| [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad])
        })
        .collect::<Option<_>>()?;
    let last = boxes.len() as isize - 1;
    Some(
        (0..=last)
            .map(|i| {
                let b: [f64; 4] = std::array::from_fn(|c| {
                    (i - 2..=i + 2)
                        .map(|k| boxes[k.clamp(0, last) as usize][c])
                        .sum::<f64>()
                        / 5.0
                });
                let side = (b[3] - b[1]).max((b[2] - b[0]) / 0.75) * 1.2;
                [
                    ((b[0] + b[2]) / 2.0) as f32,
                    ((b[1] + b[3]) / 2.0) as f32,
                    side as f32,
                ]
            })
            .collect(),
    )
}

/// Each body's frames cut where they were unseen, or where they leapt.
fn stretches(camera: &Camera, bodies: &[Body]) -> Vec<Stretch> {
    let mut out = Vec::new();
    for (body, b) in bodies.iter().enumerate() {
        let mut from = 0;
        for k in 1..=b.frames.len() {
            let on = k < b.frames.len() && {
                let (p, q) = (&b.frames[k - 1], &b.frames[k]);
                let dt = q.t_ms - p.t_ms;
                let went = f64::from(q.at[0] - p.at[0]).hypot(f64::from(q.at[1] - p.at[1]));
                dt <= APART_MS && went <= 0.6 + 8.0 * dt as f64 / 1000.0
            };
            if on {
                continue;
            }
            let frames = &b.frames[from..k];
            if frames.len() >= FEWEST
                && let Some(squares) = squares(camera, frames)
            {
                out.push(Stretch {
                    body,
                    from,
                    to: k,
                    times: frames.iter().map(|f| f.t_ms).collect(),
                    squares,
                    looks: vec![None; frames.len()],
                });
            }
            from = k;
        }
    }
    out
}

/// Turns kept `f` of the way from one frame to another.
pub(in crate::reconstruct) fn between(a: &[i16], b: &[i16], f: f64) -> Vec<i16> {
    let whole = |q: &[i16]| {
        let [x, y, z] = [q[0], q[1], q[2]].map(|v| f64::from(v) / FINE);
        [x, y, z, (1.0 - x * x - y * y - z * z).max(0.0).sqrt()]
    };
    a.chunks_exact(3)
        .zip(b.chunks_exact(3))
        .flat_map(|(a, b)| {
            let (a, b) = (whole(a), whole(b));
            let same = if a.iter().zip(&b).map(|(a, b)| a * b).sum::<f64>() < 0.0 {
                -1.0
            } else {
                1.0
            };
            let q: [f64; 4] = std::array::from_fn(|i| a[i] * (1.0 - f) + b[i] * same * f);
            let long = q.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-9);
            let long = if q[3] < 0.0 { -long } else { long };
            [q[0], q[1], q[2]].map(|v| (v / long * FINE).round() as i16)
        })
        .collect()
}

/// What a video's pictures are read from.
pub(super) struct Film<'a> {
    pub path: &'a Path,
    pub size: (u32, u32),
    /// When the video's first picture is, by its own clock.
    pub start_ms: i64,
}

/// Gives `bodies` real movement, wherever they were seen for long enough.
pub(super) fn act(
    bodies: &mut [Body],
    camera: &Camera,
    film: &Film,
    model: Result<MotionModel>,
    played: &[hidden::Played],
    first_read: &FirstRead,
    progress: &mut dyn FnMut(usize) -> Result<()>,
) -> Result<()> {
    let mut stretches = stretches(camera, bodies);
    // Who is wanted from each picture.
    let mut wanted: BTreeMap<i64, Vec<(usize, usize)>> = BTreeMap::new();
    for (s, stretch) in stretches.iter().enumerate() {
        for (i, &t) in stretch.times.iter().enumerate() {
            wanted.entry(t).or_default().push((s, i));
        }
    }
    let (Some((&first, _)), Some((&last, _))) = (wanted.first_key_value(), wanted.last_key_value())
    else {
        return Ok(());
    };
    let mut model = model?;
    let lens = Pinhole {
        focal: camera.focal_px as f32,
        middle: [camera.width as f32 / 2.0, camera.height as f32 / 2.0],
    };
    let scale = f64::from(film.size.0) / camera.width;
    let mut looks: Vec<Vec<Option<Look>>> = stretches
        .iter_mut()
        .map(|s| std::mem::take(&mut s.looks))
        .collect();
    let squares: Vec<&[Square]> = stretches.iter().map(|s| s.squares.as_slice()).collect();
    // People are cut out on one thread while those before are looked at.
    std::thread::scope(|scope| {
        let (send, waiting) = sync_channel::<(Pending, Vec<(usize, usize)>, i64)>(2);
        let (wanted, squares) = (&wanted, &squares);
        let reader = scope.spawn(move || -> Result<()> {
            let from = (first as f64 / 1000.0 - 0.1).max(0.0);
            let mut source = vball_media::stream(film.path, Some(from), film.size.0, film.size.1)?;
            let mut next = (Pending::default(), Vec::new(), first);
            while let Some(picture) = source.read()? {
                let t = picture.t_ms - film.start_ms;
                if t > last {
                    break;
                }
                for &(s, i) in wanted.get(&t).into_iter().flatten() {
                    next.0
                        .add(&picture.rgb, film.size, squares[s][i], scale as f32);
                    next.1.push((s, i));
                    next.2 = t;
                    // Nobody is listening any more once a look has failed.
                    if next.0.len() == BATCH && send.send(std::mem::take(&mut next)).is_err() {
                        return Ok(());
                    }
                }
            }
            if !next.0.is_empty() {
                let _ = send.send(next);
            }
            Ok(())
        });
        for (mut pending, whose, t) in waiting {
            for ((s, i), look) in whose.into_iter().zip(model.look(&mut pending, lens)?) {
                looks[s][i] = Some(look);
            }
            progress(((t - first) * 100 / (last - first).max(1)).max(0) as usize)?;
        }
        reader.join().expect("reading the video failed")
    })?;
    for (stretch, looks) in stretches.iter_mut().zip(looks) {
        stretch.looks = looks;
    }
    let mut moves = Vec::new();
    for stretch in &stretches {
        // A picture the second reading didn't come to leaves the stretch be.
        let Some(looks) = stretch
            .looks
            .iter()
            .map(Option::as_ref)
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let motion = model.follow(&stretch.times, &stretch.squares, &looks, lens)?;
        moves.push((stretch, looks, motion));
    }
    let eye = Eye::new(camera);
    let mut takes: Vec<(usize, Take)> = moves
        .iter()
        .map(|(s, looks, motion)| {
            let person = bodies[s.body].person;
            let theirs = played.iter().filter(|p| p.person == person);
            let theirs = theirs.map(|p| (p.t_ms, p.action)).collect();
            let mut take = Take::new(&eye, s, looks, motion, theirs);
            take.first = take.second_opinion(|t| first_read.get(&(person, t)).copied());
            take.one_player();
            (s.body, take)
        })
        .collect();
    // Where each stretch would have them, and how big; then once more with the
    // one size a player has.
    each(&mut takes, |take| take.place(&eye, None));
    let mut sizes: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
    for (body, take) in &takes {
        let sum = sizes.entry(*body).or_default();
        sum.0 += take.size * take.times.len() as f64;
        sum.1 += take.times.len() as f64;
    }
    for (body, take) in &mut takes {
        let (sum, n) = sizes[body];
        take.size = sum / n;
    }
    each(&mut takes, |take| {
        let size = take.size;
        take.place(&eye, Some(size));
        take.hold();
        let clasped = take.clasped();
        take.put_arms(&eye, &clasped);
        take.open_hands();
        take.part_hands(&clasped);
    });
    for ((body, take), (stretch, ..)) in takes.iter().zip(&moves) {
        let frames = &mut bodies[*body].frames[stretch.from..stretch.to];
        if take.off(&eye) > 0.09 || take.away(frames) > 1.5 {
            continue;
        }
        take.write(frames);
        bodies[*body].height = take.height().clamp(1.45, 2.15) as f32;
    }
    Ok(())
}

fn each(takes: &mut [(usize, Take)], work: impl Fn(&mut Take) + Sync) {
    std::thread::scope(|scope| {
        for (_, take) in takes {
            let work = &work;
            scope.spawn(move || work(take));
        }
    });
}

/// How far apart two hands look, in metres, and whether that is beyond doubt.
#[derive(Clone, Copy)]
struct Gap {
    wide: f64,
    plain: bool,
}

/// A stretch of movement, in the court.
struct Take {
    times: Vec<i64>,
    /// Each joint's own turn; the first is the whole body's, in the court.
    own: Vec<Turns>,
    /// Joints with arms straight out, metres from the hips, y up.
    rest: Places,
    size: f64,
    /// Where the hips are.
    hips: Vec<Vec3>,
    /// Joints as seen in the picture, and how surely.
    seen: Vec<[[f64; 3]; JOINTS]>,
    /// How tall they look, in pixels.
    tall: Vec<f64>,
    /// Whether the left ankle and ball of the foot, and the right's, are still.
    down: Vec<[bool; 4]>,
    /// When they played the ball, and how.
    played: Vec<(i64, Action)>,
    /// Both arms as first read, in the picture: a second opinion.
    first: Vec<Option<[[[f64; 3]; 3]; 2]>>,
}

fn turn_of(m: Matrix3<f64>) -> Turn {
    UnitQuaternion::from_rotation_matrix(&Rotation3::from_matrix_unchecked(m))
}

/// The court's axes as the player models have them: x left, y up, z ahead.
fn to_model() -> Turn {
    turn_of(Matrix3::new(1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0))
}

/// Every joint's turn from arms straight out, in the court.
fn whole(own: &Turns) -> Turns {
    let mut out = *own;
    for j in 1..JOINTS {
        out[j] = out[PARENTS[j]] * own[j];
    }
    out
}

/// Where the joints are around the hips, for a body of size one.
fn reach(whole: &Turns, rest: &Places) -> Places {
    let mut out = [Vec3::zeros(); JOINTS];
    for j in 1..JOINTS {
        let p = PARENTS[j];
        out[j] = out[p] + whole[p] * (rest[j] - rest[p]);
    }
    out
}

/// Where something leaves for somewhere else and comes back, quicker than a body
/// can: from the last moment before to the first after. `far` is how far apart
/// two moments are; `quick` how far a second is too quick, and `most` how far
/// off it has to get. Where players overlap in the picture, a moment of one is
/// now and then read off the other.
fn strays(
    times: &[i64],
    far: impl Fn(usize, usize) -> f64,
    quick: f64,
    most: f64,
) -> Vec<(usize, usize)> {
    let n = times.len();
    let fast = |i: usize| far(i - 1, i) > quick * (times[i] - times[i - 1]).max(1) as f64 / 1000.0;
    let mut out = Vec::new();
    let mut i = 1;
    while i < n {
        if fast(i) {
            // From before it began to go.
            let going = |k: usize| {
                far(k - 1, k) > quick / 3.0 * (times[k] - times[k - 1]).max(1) as f64 / 1000.0
            };
            let from = (1..i)
                .rev()
                .take_while(|&k| going(k) && times[i] - times[k - 1] <= 170)
                .last()
                .map_or(i - 1, |k| k - 1);
            let mut off: f64 = 0.0;
            let back = (i..n)
                .take_while(|&k| times[k] - times[from] <= STRAY_MS)
                .find_map(|k| {
                    off = off.max(far(from, k));
                    // It may still be settling just after it is back.
                    (k > i && fast(k) && off > most)
                        .then(|| (k..(k + 5).min(n)).find(|&m| far(from, m) < 0.4 * off))
                        .flatten()
                });
            if let Some(back) = back {
                out.push((from.saturating_sub(1), (back + 1).min(n - 1)));
                i = back + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Turns through time without the flicker between pictures: steadied well while
/// a joint turns slowly, and hardly at all in a quick swing.
fn steadied(times: &[i64], turns: &mut [Turn]) {
    let n = turns.len();
    for i in 1..n {
        if turns[i].coords.dot(&turns[i - 1].coords) < 0.0 {
            turns[i] = Turn::new_unchecked(-turns[i].into_inner());
        }
    }
    let mix = |i: usize, sigma: f64| {
        let mut sum = Quaternion::new(0.0, 0.0, 0.0, 0.0);
        let near = |k: &usize| (times[*k] - times[i]).abs() < 160;
        for k in (0..=i)
            .rev()
            .take_while(near)
            .chain((i + 1..n).take_while(near))
        {
            let dt = (times[k] - times[i]) as f64 / sigma;
            sum += turns[k].into_inner() * (-0.5 * dt * dt).exp();
        }
        Turn::new_normalize(sum)
    };
    let calm: Vec<Turn> = (0..n).map(|i| mix(i, 30.0)).collect();
    let speed: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
            calm[a].angle_to(&calm[b]) / ((times[b] - times[a]).max(1) as f64 / 1000.0)
        })
        .collect();
    let out: Vec<Turn> = (0..n)
        .map(|i| {
            let quick = speed[i.saturating_sub(1)..(i + 2).min(n)]
                .iter()
                .copied()
                .fold(0.0, f64::max);
            mix(i, 12.0 + 33.0 * (-(quick / 2.5).powi(2)).exp())
        })
        .collect();
    turns.copy_from_slice(&out);
}

/// Puts right the moments when a whole body, or an arm, was read off somebody
/// else, by going straight from the moment before to the one after. What was
/// seen then is left out of `seen`. Gives when whole bodies were.
fn mended(
    times: &[i64],
    own: &mut [Turns],
    rest: &Places,
    seen: &mut [[[f64; 3]; JOINTS]],
    played: &[(i64, Action)],
) -> Vec<(usize, usize)> {
    let mut bridge = |own: &mut [Turns], (a, b): (usize, usize), joints: &[usize]| {
        for i in a + 1..b {
            let f = (times[i] - times[a]) as f64 / (times[b] - times[a]).max(1) as f64;
            for &j in joints {
                // As short a way round as there is, and none if there isn't one.
                let mixed = own[a][j].try_slerp(&own[b][j], f, 1e-6);
                own[i][j] = mixed.unwrap_or(own[a][j]);
                seen[i][j][2] = 0.0;
            }
        }
    };
    let all: Vec<usize> = (0..JOINTS).collect();
    let bodies = strays(times, |a, b| own[a][0].angle_to(&own[b][0]), 9.0, 1.0);
    for &gap in &bodies {
        bridge(own, gap, &all);
    }
    for (arm, fingers) in ARMS.iter().zip(FINGERS) {
        // The hand, as the chest has it.
        let hands: Vec<Vec3> = own
            .iter()
            .map(|own| {
                let turns = whole(own);
                let at = reach(&turns, rest);
                turns[3].inverse() * (at[arm[2]] - at[arm[0]])
            })
            .collect();
        let joints: Vec<usize> = std::iter::once(PARENTS[arm[0]])
            .chain(*arm)
            .chain(fingers)
            .collect();
        for (a, b) in strays(times, |a, b| (hands[a] - hands[b]).norm(), 6.0, 0.4) {
            // Nobody else's arm, but their own swing at the ball.
            if !played
                .iter()
                .any(|p| (times[a] - 400..times[b] + 400).contains(&p.0))
            {
                bridge(own, (a, b), &joints);
            }
        }
    }
    bodies
}

/// Without moments too short to be a foot put down, or lifted.
fn settled(times: &[i64], still: &mut [bool]) {
    let n = still.len();
    for state in [false, true] {
        let mut i = 0;
        while i < n {
            let mut end = i;
            while end + 1 < n && still[end + 1] == still[i] {
                end += 1;
            }
            // A lift is from when it was last down to when it next is.
            let brief = if state {
                times[end] - times[i] < 60
            } else {
                i > 0 && end + 1 < n && times[end + 1] - times[i - 1] < 75
            };
            if still[i] == state && brief {
                still[i..=end].fill(!state);
            }
            i = end + 1;
        }
    }
}

impl Take {
    fn new(
        eye: &Eye,
        stretch: &Stretch,
        looks: &[&Look],
        motion: &Motion,
        played: Vec<(i64, Action)>,
    ) -> Take {
        let n = stretch.times.len();
        let camera = Matrix3::from_fn(|r, c| eye.rows[r][c]);
        let mut own: Vec<Turns> = motion
            .turns
            .iter()
            .map(|all| {
                std::array::from_fn(|j| {
                    let m = Matrix3::from_fn(|r, c| f64::from(all[j][r][c]));
                    turn_of(if j == 0 { camera.transpose() * m } else { m })
                })
            })
            .collect();
        let rest = motion.rest.map(|p| Vec3::from(p.map(f64::from)));
        let mut seen: Vec<[[f64; 3]; JOINTS]> = looks
            .iter()
            .map(|l| l.points.map(|p| p.map(f64::from)))
            .collect();
        let bodies = mended(&stretch.times, &mut own, &rest, &mut seen, &played);
        let mut track = vec![Turn::identity(); n];
        for j in 0..JOINTS {
            for (to, all) in track.iter_mut().zip(&own) {
                *to = all[j];
            }
            steadied(&stretch.times, &mut track);
            for (from, all) in track.iter().zip(&mut own) {
                all[j] = *from;
            }
        }
        let mut down = vec![[false; 4]; n];
        for k in 0..4 {
            let mut still: Vec<bool> = motion.still.iter().map(|s| s[k] > 0.5).collect();
            for &(a, b) in &bodies {
                let both = still[a] && still[b];
                still[a + 1..b].fill(both);
            }
            settled(&stretch.times, &mut still);
            for (d, s) in down.iter_mut().zip(still) {
                d[k] = s;
            }
        }
        let shift = Vec3::from(eye.shift);
        Take {
            times: stretch.times.clone(),
            own,
            rest,
            size: 1.0,
            hips: motion
                .place
                .iter()
                .map(|p| camera.transpose() * (Vec3::from(p.map(f64::from)) - shift))
                .collect(),
            seen,
            tall: stretch
                .squares
                .iter()
                .map(|s| (f64::from(s[2]) / 1.2).max(20.0))
                .collect(),
            down,
            played,
            first: vec![None; n],
        }
    }

    /// The arms by the first reading at each moment, left and right the way
    /// round they are here: it now and then has them swapped.
    fn second_opinion(
        &self,
        read: impl Fn(i64) -> Option<[[f64; 3]; 6]>,
    ) -> Vec<Option<[[[f64; 3]; 3]; 2]>> {
        let far = |i: usize, arms: &[[[f64; 3]; 3]; 2]| -> f64 {
            (0..6)
                .map(|k| (self.seen[i][ARMS[k / 3][k % 3]], arms[k / 3][k % 3]))
                .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) * a[2].min(b[2]).max(0.0))
                .sum()
        };
        let both = |i: usize, t: i64| {
            let f = read(t)?;
            let arms = [0, 1].map(|s| [f[s], f[2 + s], f[4 + s]]);
            let other = [arms[1], arms[0]];
            Some(if far(i, &other) < 0.5 * far(i, &arms) {
                other
            } else {
                arms
            })
        };
        self.times
            .iter()
            .enumerate()
            .map(|(i, &t)| both(i, t))
            .collect()
    }

    /// Where the two readings part and meet again, one of them has often gone to
    /// somebody else passing by. Nobody gets far from the way between where they
    /// were before and after in so short a time: the reading that does, when the
    /// other doesn't, is left out for as long as it lasts.
    fn one_player(&mut self) {
        let chest = |a: [f64; 3], b: [f64; 3]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let both: Vec<Option<[[f64; 2]; 2]>> = (self.seen.iter().zip(&self.first))
            .map(|(seen, first)| {
                let f = (*first)?;
                Some([
                    chest(seen[ARMS[0][0]], seen[ARMS[1][0]]),
                    chest(f[0][0], f[1][0]),
                ])
            })
            .collect();
        let agree = |i: usize| both[i].is_some_and(|[a, b]| far(a, b) < 0.06 * self.tall[i]);
        let met: Vec<usize> = (0..self.times.len()).filter(|&i| agree(i)).collect();
        let mut wrong = Vec::new();
        for ends in met.windows(2) {
            let (a, b) = (ends[0], ends[1]);
            let long = self.times[b] - self.times[a];
            let (Some([from, _]), Some([to, _])) = (both[a], both[b]) else {
                continue;
            };
            if b == a + 1 || long > 1500 {
                continue;
            }
            let mut off = [0.0; 2];
            let mut n = 0.0;
            for i in a + 1..b {
                let Some(two) = both[i] else { continue };
                let f = (self.times[i] - self.times[a]) as f64 / long as f64;
                let way = [0, 1].map(|c| from[c] + (to[c] - from[c]) * f);
                for (off, at) in off.iter_mut().zip(two) {
                    *off += far(at, way) / self.tall[i];
                }
                n += 1.0;
            }
            for (who, other) in [(0, 1), (1, 0)] {
                if off[who] > 0.08 * n && off[who] > 3.0 * off[other] {
                    wrong.push((who, a + 1..b));
                }
            }
        }
        for (who, when) in wrong {
            for i in when {
                if who == 0 {
                    self.seen[i].iter_mut().for_each(|p| p[2] = 0.0);
                } else {
                    self.first[i] = None;
                }
            }
        }
        // With nothing left to place them by, the first reading's shoulders do.
        for (seen, first) in self.seen.iter_mut().zip(&self.first) {
            if let Some(first) = first
                && seen.iter().all(|p| p[2] <= 0.0)
            {
                for (arm, read) in ARMS.iter().zip(first) {
                    seen[arm[0]] = read[0];
                }
            }
        }
    }

    fn reaches(&self) -> Vec<Places> {
        self.own
            .iter()
            .map(|own| reach(&whole(own), &self.rest))
            .collect()
    }

    /// How tall they stand.
    fn height(&self) -> f64 {
        self.size * (self.rest[HEAD_TOP].y - self.rest[LEGS[0][2]].y) + FLAT[0]
    }

    /// Finds where the hips were throughout, and how big they are unless told,
    /// by least squares, the pose left as it is.
    fn place(&mut self, eye: &Eye, size: Option<f64>) {
        let n = self.times.len();
        let reach = self.reaches();
        let mut s = size.unwrap_or(1.0);
        let at = |x: &[Vec3], s: f64, i: usize, j: usize| x[i] + reach[i][j] * s;
        let mut x = self.hips.clone();
        // From along the line of sight, to where the lowest foot is on the floor.
        let from = Vec3::from(eye.position());
        for (i, hips) in x.iter_mut().enumerate() {
            let under = (0..4)
                .map(|k| reach[i][STILL[k]].z * s - FLAT[k % 2])
                .fold(f64::INFINITY, f64::min);
            let way = *hips - from;
            if way.z < -1e-3 {
                let k = (-under - from.z) / way.z;
                if (0.3..3.0).contains(&k) {
                    *hips = from + way * k;
                }
            }
        }
        let gap = |i: usize| (self.times[i + 1] - self.times[i]).max(1) as f64 / 1000.0;
        for _ in 0..12 {
            // Level, away from the camera and across the picture, at each moment.
            let ways: Vec<[Vec3; 2]> = x
                .iter()
                .map(|hips| {
                    let off = *hips - from;
                    let away = Vec3::new(off.x, off.y, 0.0).normalize();
                    [away, Vec3::new(-away.y, away.x, 0.0)]
                })
                .collect();
            let mut sum = Sum::new(n);
            for i in 0..n {
                let weight = 1.0 / (0.02 * self.tall[i]);
                for (j, seen) in self.seen[i].iter().enumerate() {
                    // Fingers are too small in the picture to stand anyone by.
                    if seen[2] <= 0.5 || (15..39).contains(&j) || (43..67).contains(&j) {
                        continue;
                    }
                    let p = at(&x, s, i, j);
                    let Some((px, change)) = eye.look([p.x, p.y, p.z]) else {
                        continue;
                    };
                    for c in 0..2 {
                        let e = (px[c] - seen[c]) * weight;
                        let w = weight / (1.0 + (e / 2.0).powi(2)).sqrt();
                        let e = (px[c] - seen[c]) * w;
                        let way = Vec3::from(change[c]) * w;
                        sum.add(&[(i, way)], way.dot(&reach[i][j]), e);
                    }
                }
                for (k, &j) in STILL[..4].iter().enumerate() {
                    let up = at(&x, s, i, j).z - FLAT[k % 2];
                    // Still feet are on the floor, and none are under it.
                    if self.down[i][k] || up < 0.0 {
                        let w = 100.0;
                        sum.add(&[(i, Vec3::z() * w)], reach[i][j].z * w, up * w);
                    }
                    if i + 1 < n && self.down[i][k] && self.down[i + 1][k] {
                        let moved = at(&x, s, i + 1, j) - at(&x, s, i, j);
                        for (way, w) in ways[i].iter().zip(TIED) {
                            let way = way * w;
                            let grown = way.dot(&(reach[i + 1][j] - reach[i][j]));
                            sum.add(&[(i, -way), (i + 1, way)], grown, way.dot(&moved));
                        }
                    }
                }
            }
            for i in 1..n.saturating_sub(1) {
                let (before, after) = (gap(i - 1), gap(i));
                let mid = (before + after) / 2.0;
                let (a, b) = (1.0 / before / mid, 1.0 / after / mid);
                let on = |i: usize| self.down[i].iter().any(|&d| d);
                let clear = (0..4)
                    .map(|k| at(&x, s, i, STILL[k]).z - FLAT[k % 2])
                    .fold(f64::INFINITY, f64::min);
                let flying = !(on(i - 1) || on(i) || on(i + 1)) && clear > 0.03;
                let most = if flying { 3.0 } else { 6.0 };
                let mut speeding = (x[i + 1] - x[i]) * b - (x[i] - x[i - 1]) * a;
                if flying {
                    speeding.z += 9.81;
                }
                let [away, across] = ways[i];
                for (way, most) in [(away, UNSEEN.min(most)), (across, most), (Vec3::z(), most)] {
                    let way = way / most;
                    sum.add(
                        &[(i - 1, way * a), (i, way * -(a + b)), (i + 1, way * b)],
                        0.0,
                        way.dot(&speeding),
                    );
                }
            }
            // People differ in size by about so much; or they are as told.
            let w = if size.is_some() { 1e5 } else { 20.0 };
            sum.add(&[], w, (s - size.unwrap_or(1.0)) * w);
            let (step, grow) = sum.solve();
            let mut most = grow.abs();
            for (x, d) in x.iter_mut().zip(&step) {
                *x += d;
                most = most.max(d.amax());
            }
            s += grow;
            if most < 1e-3 {
                break;
            }
        }
        self.hips = x;
        self.size = s;
    }

    /// Holds still the feet that are: each leg bent afresh so its foot stays in
    /// one place on the floor while it is down, and eases in and out of that.
    fn hold(&mut self) {
        let n = self.times.len();
        let reach = self.reaches();
        let at = |i: usize, j: usize| self.hips[i] + reach[i][j] * self.size;
        let mut shifts = vec![[Vec3::zeros(); 2]; n];
        for (side, leg) in LEGS.iter().enumerate() {
            // Held by the ball of the foot, which stays put as the heel lifts,
            // or else by the ankle.
            let held = |i: usize| -> Option<usize> {
                let down = self.down[i];
                [1, 0]
                    .into_iter()
                    .find(|&k| down[side * 2 + k] && at(i, leg[2 + k]).z - FLAT[k] < 0.12)
            };
            let mut known: Vec<Option<Vec3>> = vec![None; n];
            let mut i = 0;
            while i < n {
                let Some(k) = held(i) else {
                    i += 1;
                    continue;
                };
                let mut end = i;
                while end + 1 < n && held(end + 1) == Some(k) {
                    end += 1;
                }
                let mid = |c: usize| {
                    middle_of(&mut (i..=end).map(|f| at(f, leg[2 + k])[c]).collect::<Vec<_>>())
                };
                let spot = Vec3::new(mid(0), mid(1), FLAT[k]);
                for (f, known) in known.iter_mut().enumerate().take(end + 1).skip(i) {
                    let d = spot - at(f, leg[2 + k]);
                    // Further than this it wasn't still after all.
                    *known = Some(d * (0.12 / d.norm().max(0.12)));
                }
                i = end + 1;
            }
            for i in 0..n {
                let near = |k: usize| (self.times[k] - self.times[i]).abs() as f64 / 130.0;
                let before = (0..=i).rev().find(|&k| known[k].is_some());
                let after = (i..n).find(|&k| known[k].is_some());
                let mut sum = Vec3::zeros();
                let mut all: f64 = 0.0;
                for k in [before, after].into_iter().flatten() {
                    let w = fade(1.0 - near(k));
                    sum += known[k].unwrap_or_default() * w;
                    all += w;
                }
                shifts[i][side] = sum / all.max(1.0);
                // Never into the floor.
                for k in 0..2 {
                    let z = at(i, leg[2 + k]).z + shifts[i][side].z;
                    shifts[i][side].z += (FLAT[k] * 0.8 - z).max(0.0);
                }
            }
        }
        // Where one hold hands over to the next, over a few pictures.
        let raw = shifts.clone();
        for i in 0..n {
            let near = i.saturating_sub(2)..(i + 3).min(n);
            for side in 0..2 {
                let (mut sum, mut all) = (Vec3::zeros(), 0.0);
                for k in near.clone() {
                    let dt = (self.times[k] - self.times[i]) as f64 / 22.0;
                    let w = (-0.5 * dt * dt).exp();
                    sum += raw[k][side] * w;
                    all += w;
                }
                shifts[i][side] = sum / all;
            }
        }
        for i in 0..n {
            let mut all = whole(&self.own[i]);
            for (side, leg) in LEGS.iter().enumerate() {
                let points = [leg[0], leg[1], leg[2]].map(|j| reach[i][j] * self.size);
                let foot = points[2] + shifts[i][side];
                let ahead = all[leg[0]] * Vec3::z();
                bend(&mut all, [leg[0], leg[1]], points, foot, ahead);
                // The hip, knee and ankle turned within what they hang from.
                for &j in &leg[..3] {
                    self.own[i][j] = all[PARENTS[j]].inverse() * all[j];
                }
            }
        }
    }

    /// How much a moment belongs to a touch: wholly within `near` ms of it, and
    /// not at all from `far` before it, or half of that after.
    fn during(t: i64, near: f64, far: f64, touches: &[i64]) -> f64 {
        touches
            .iter()
            .map(|&touch| {
                let late = (t - touch) as f64;
                let far = if late > 0.0 { far / 2.0 } else { far };
                fade(1.0 - (late.abs() - near) / (far - near).max(1.0))
            })
            .fold(0.0, f64::max)
    }

    /// When they played the ball off their forearms, and when with their hands
    /// over their heads. A set can be either, and so can a reception: it goes by
    /// where the hands were just before.
    fn ways(&self, reach: &[Places]) -> [Vec<i64>; 2] {
        let mut out = [Vec::new(), Vec::new()];
        for &(t, action) in &self.played {
            let i = self.times.partition_point(|&at| at < t - 60);
            let Some(r) = reach.get(i).filter(|_| (self.times[i] - t).abs() < 150) else {
                continue;
            };
            let hands = (r[ARMS[0][2]].z + r[ARMS[1][2]].z) / 2.0;
            let struck = matches!(action, Action::Attack | Action::Block | Action::Serve);
            out[usize::from(struck || hands > r[HEAD].z)].push(t);
        }
        out
    }

    /// How far apart the wrists look, if both are seen.
    fn gap(&self, i: usize) -> Option<Gap> {
        let far = |a: [f64; 3], b: [f64; 3]| {
            (a[0] - b[0]).hypot(a[1] - b[1]) / self.tall[i] * self.height()
        };
        let [a, b] = ARMS.map(|arm| self.seen[i][arm[2]]);
        let one = (a[2].min(b[2]) > 0.5).then(|| far(a, b));
        let other = self.first[i].map(|f| [f[0][2], f[1][2]]);
        match (one, other.filter(|[c, d]| c[2].min(d[2]) > 0.3)) {
            // Readings this unlike each other are guessing.
            (Some(one), Some([c, d])) if (one - far(c, d)).abs() > 0.15 => None,
            // Two that have both wrists in the same places aren't.
            (Some(one), Some([c, d])) => Some(Gap {
                wide: (one + far(c, d)) / 2.0,
                plain: far(a, c).max(far(b, d)) < 0.08,
            }),
            (Some(wide), None) => Some(Gap {
                wide,
                plain: a[2].min(b[2]) > 0.8,
            }),
            (None, Some([c, d])) => Some(Gap {
                wide: far(c, d),
                plain: false,
            }),
            (None, None) => None,
        }
    }

    /// How far the hands are clasped at each moment: around a pass, wherever they
    /// are seen together. One camera can't tell which of two hands is the nearer,
    /// and the models, which weren't taught this game, often leave them apart.
    fn clasped(&self) -> Vec<f64> {
        let mut shares = vec![0.0; self.times.len()];
        let reach = self.reaches();
        let [passes, _] = self.ways(&reach);
        // How surely they are together by how far apart they look, in metres.
        // Joined, the wrists read up to 14 cm apart.
        let gaps: Vec<Option<Gap>> = (0..self.times.len()).map(|i| self.gap(i)).collect();
        let known = self.times.iter().zip(&gaps);
        let together: Vec<(i64, f64, bool)> = known
            .filter_map(|(&t, gap)| {
                gap.map(|g| (t, fade((0.24 - g.wide) / 0.1), g.plain && g.wide > 0.24))
            })
            .collect();
        // Together just before and just after is together between, whatever a
        // blur in the middle of the swing looks like, unless plainly apart.
        let mut together: Vec<(i64, f64)> = together
            .iter()
            .map(|&(t, _, parted)| {
                // Of any two moments either side, not too far from each other.
                let near = together.iter().filter(|k| (k.0 - t).abs() <= 340);
                let (before, after): (Vec<&(i64, f64, bool)>, Vec<_>) = near.partition(|k| k.0 < t);
                let own = after.iter().filter(|k| k.0 == t).map(|k| k.1);
                let across = before.iter().flat_map(|a| {
                    let on = after.iter().filter(|b| b.0 - a.0 <= 340);
                    on.map(|b| b.1.min(a.1))
                });
                (
                    t,
                    if parted {
                        0.0
                    } else {
                        own.chain(across).fold(0.0, f64::max)
                    },
                )
            })
            .collect();
        // As the ball is played, it, the body or somebody else is often in front
        // of an arm, which is then guessed at. Hands together either side of
        // that stayed so, unless both are plainly seen apart.
        for &pass in &passes {
            let on = |k: &&(i64, f64)| k.1 > 0.5;
            let before = together
                .iter()
                .rfind(|k| on(k) && (pass - 350..=pass).contains(&k.0));
            let after = together
                .iter()
                .find(|k| on(k) && (pass..=pass + 450).contains(&k.0));
            let (Some(&(from, _)), Some(&(to, _))) = (before, after) else {
                continue;
            };
            let mut within = self
                .times
                .iter()
                .zip(&gaps)
                .filter(|(t, _)| (from..=to).contains(t));
            if !within.any(|(_, g)| g.is_some_and(|g| g.plain && g.wide > 0.24)) {
                together.retain(|k| k.0 <= from || k.0 >= to);
                let at = together.partition_point(|k| k.0 <= from);
                let between = self.times.iter().filter(|&&t| from < t && t < to);
                together.splice(at..at, between.map(|&t| (t, 1.0)));
            }
        }
        // Hands often stay clasped well after the ball has gone: until when they
        // are still seen together, for each pass.
        let clasped: Vec<(i64, i64)> = passes
            .iter()
            .map(|&pass| {
                let after = together.iter().filter(|k| k.0 >= pass - 60);
                let on = after.take_while(|k| k.1 > 0.5 && k.0 <= pass + 1500);
                (pass, on.last().map_or(pass, |k| k.0))
            })
            .collect();
        for i in 0..self.times.len() {
            let t = self.times[i];
            let still = clasped
                .iter()
                .filter(|(pass, _)| t >= *pass)
                .map(|&(_, until)| fade(1.0 - (t - until) as f64 / 300.0))
                .fold(0.0, f64::max);
            let near = Take::during(t, 250.0, 700.0, &passes).max(still);
            if near <= 0.0 {
                continue;
            }
            let after = together.partition_point(|k| k.0 < t);
            let around = after.saturating_sub(4)..(after + 4).min(together.len());
            let (mut sum, mut all) = (0.0, 0.0);
            for &(at, sure) in &together[around] {
                let dt = (at - t) as f64;
                if dt.abs() <= 250.0 {
                    let w = (-0.5 * (dt / 45.0).powi(2)).exp() + 1e-6;
                    sum += w * sure;
                    all += w;
                }
            }
            if all <= 0.0 {
                continue;
            }
            let share = near * sum / all;
            if share <= 1e-3 {
                continue;
            }
            shares[i] = share;
        }
        shares
    }

    /// Puts both arms where they are seen (see `arms`), the hands together as far
    /// as they are `clasped`.
    fn put_arms(&mut self, eye: &Eye, clasped: &[f64]) {
        let (reach, hips, size) = (self.reaches(), self.hips.clone(), self.size);
        let place = |i: usize, j: usize| hips[i] + reach[i][j] * size;
        let mut lefts = Vec::new();
        let moments: Vec<arms::Moment> = (0..self.times.len())
            .map(|i| {
                let was = ARMS.map(|arm| arm.map(|j| place(i, j)));
                let ahead = (was[0][2] + was[1][2] - was[0][0] - was[1][0]) / 2.0;
                let left = across(was[0][0] - was[1][0], ahead);
                lefts.push(left);
                let mut seen = vec![ARMS.map(|arm| arm.map(|j| self.seen[i][j]))];
                seen.extend(self.first[i]);
                arms::Moment {
                    t_ms: self.times[i],
                    was,
                    seen,
                    metres: self.height() / self.tall[i],
                    clasped: clasped[i],
                    apart: left * CLASPED,
                }
            })
            .collect();
        for (i, now) in arms::fitted(eye, &moments).into_iter().enumerate() {
            let mut all = whole(&self.own[i]);
            for (side, arm) in ARMS.iter().enumerate() {
                let (was, mut now) = (moments[i].was[side], now[side]);
                let collar = PARENTS[arm[0]];
                let root = place(i, collar);
                let between = |a: Vec3, b: Vec3| Turn::rotation_between(&a, &b).unwrap_or_default();
                all[collar] = between(was[0] - root, now[0] - root) * all[collar];
                // The collar only turns, so the shoulder may fall a little short:
                // the elbow and the wrist make it up.
                now[0] = root + (now[0] - root).normalize() * (was[0] - root).norm();
                now[1] = now[0] + (now[1] - now[0]).normalize() * (was[1] - was[0]).norm();
                all[arm[0]] = between(was[1] - was[0], now[1] - now[0]) * all[arm[0]];
                let lower = between(was[2] - was[1], now[2] - now[1]);
                all[arm[1]] = lower * all[arm[1]];
                all[arm[2]] = lower * all[arm[2]];
                // Within what they hang from; the hand goes round with its arm.
                self.own[i][collar] = all[PARENTS[collar]].inverse() * all[collar];
                for &j in arm {
                    self.own[i][j] = all[PARENTS[j]].inverse() * all[j];
                }
            }
            if clasped[i] > 0.0 {
                self.clasp(i, lefts[i], clasped[i]);
            }
        }
    }

    /// Turns the hands as they are under a pass, `share` of the way: along the
    /// arms, palms up and towards each other, the left's fingers round the
    /// right's. `left` is which way the left hand is from the right.
    fn clasp(&mut self, i: usize, left: Vec3, share: f64) {
        let mut all = whole(&self.own[i]);
        let at = reach(&all, &self.rest);
        let arms = ARMS.map(|arm| (at[arm[2]] - at[arm[1]]).normalize());
        let both = (arms[0] + arms[1]).normalize();
        for (side, arm) in ARMS.iter().enumerate() {
            let s = [1.0, -1.0][side];
            // Mostly the way both arms go: by its own arm's, each hand would
            // go through the other.
            let along = (arms[side] * 0.15 + both * 0.85).normalize();
            let left = across(left, along);
            let palm = along.cross(&left) * 0.75 - left * s;
            // With the arms straight out, palms are down.
            let to = facing(along, palm) * facing(Vec3::x() * s, -Vec3::y()).inverse();
            let hand = all[arm[2]].slerp(&to, share);
            // The forearm rolls with the hand, as far as a wrist won't.
            let twist = all[arm[1]].inverse() * hand;
            let twist = 2.0 * twist.i.atan2(twist.w);
            let twist = twist - std::f64::consts::TAU * (twist / std::f64::consts::TAU).round();
            let over = twist - twist.clamp(-1.0, 1.0);
            all[arm[1]] *= Turn::from_axis_angle(&Vec3::x_axis(), over * share);
            all[arm[2]] = hand;
            for &j in &arm[1..] {
                self.own[i][j] = all[PARENTS[j]].inverse() * all[j];
            }
            for (finger, joints) in KNUCKLES[side].iter().enumerate() {
                for (k, &j) in joints.iter().enumerate() {
                    let bent = if finger == 0 {
                        [0.0, 0.15, 0.2][k]
                    } else {
                        [[0.75, 0.9, 0.5], [1.05, 1.2, 0.7]][side][k]
                    };
                    let bent = Turn::from_axis_angle(&Vec3::z_axis(), -s * bent);
                    self.own[i][j] = self.own[i][j].slerp(&bent, share);
                }
            }
        }
    }

    /// Keeps the hands out of each other whenever they are close, and each on
    /// its own side: one camera often has them the wrong way round, or in one
    /// place. `clasped` is how far they are clasped, fingers round each other.
    fn part_hands(&mut self, clasped: &[f64]) {
        let n = self.times.len();
        let mut shifts = vec![Vec3::zeros(); n];
        for (i, shift) in shifts.iter_mut().enumerate() {
            let r = reach(&whole(&self.own[i]), &self.rest);
            let middle = |f: &dyn Fn(usize) -> Vec3| (f(0) + f(1)) / 2.0;
            let ahead = middle(&|k| r[ARMS[k][2]]) - middle(&|k| r[ARMS[k][0]]);
            let left = across(r[ARMS[0][0]] - r[ARMS[1][0]], ahead);
            // At the wrists, the middle knuckles and the middle fingers' ends.
            let short = [
                ARMS.map(|a| a[2]),
                KNUCKLES.map(|k| k[2][0]),
                KNUCKLES.map(|k| k[2][2]),
            ]
            .iter()
            .enumerate()
            .map(|(part, &[a, b])| {
                let apart = (r[a] - r[b]) * self.size;
                let over = apart.dot(&left);
                let beside = (apart - left * over).norm();
                // Arms well across each other are meant to be.
                let near = fade((0.17 - beside) / 0.09) * fade((over + 0.3) / 0.15);
                let held = if part == 0 { 0.0 } else { clasped[i] };
                (CLASPED - over).max(0.0) * near * (1.0 - held)
            })
            .fold(0.0, f64::max);
            *shift = left * (short / 2.0);
        }
        for i in 0..n {
            let (mut sum, mut all) = (Vec3::zeros(), 0.0);
            for k in i.saturating_sub(6)..(i + 7).min(n) {
                let dt = (self.times[k] - self.times[i]) as f64 / 30.0;
                let w = (-0.5 * dt * dt).exp();
                sum += shifts[k] * w;
                all += w;
            }
            let shift = sum / all;
            if shift.norm() < 5e-4 {
                continue;
            }
            let mut all = whole(&self.own[i]);
            let r = reach(&all, &self.rest);
            for (side, arm) in ARMS.iter().enumerate() {
                let s = [1.0, -1.0][side];
                let hand = all[arm[2]];
                let out = all[3] * Vec3::new(0.5 * s, -1.0, 0.0);
                let points = arm.map(|j| r[j] * self.size);
                bend(
                    &mut all,
                    [arm[0], arm[1]],
                    points,
                    points[2] + shift * s,
                    out,
                );
                all[arm[2]] = hand;
                for &j in arm {
                    self.own[i][j] = all[PARENTS[j]].inverse() * all[j];
                }
            }
        }
    }

    /// Opens the hands as they play the ball overhead: fingers are too small in
    /// most pictures to be read.
    fn open_hands(&mut self) {
        let reach = self.reaches();
        let [_, overhead] = self.ways(&reach);
        for i in 0..self.times.len() {
            let near = Take::during(self.times[i], 90.0, 350.0, &overhead);
            for (arm, fingers) in ARMS.iter().zip(FINGERS) {
                let over = reach[i][arm[2]].z - reach[i][arm[0]].z;
                let share = near * fade(over / 0.15) * 0.8;
                if share <= 0.0 {
                    continue;
                }
                for j in fingers {
                    // Straight, as with the arms out, is no turn at all.
                    self.own[i][j] = self.own[i][j].slerp(&Turn::identity(), share);
                }
            }
        }
    }

    /// How far the joints are from where they were seen, as a share of how tall
    /// they look: half are nearer.
    fn off(&self, eye: &Eye) -> f64 {
        let mut all = Vec::new();
        for (i, reach) in self.reaches().iter().enumerate() {
            for (j, seen) in self.seen[i].iter().enumerate() {
                if seen[2] <= 0.5 || (15..39).contains(&j) || (43..67).contains(&j) {
                    continue;
                }
                let p = self.hips[i] + reach[j] * self.size;
                if let Some((px, _)) = eye.look([p.x, p.y, p.z]) {
                    all.push((px[0] - seen[0]).hypot(px[1] - seen[1]) / self.tall[i]);
                }
            }
        }
        if all.is_empty() {
            f64::INFINITY
        } else {
            middle_of(&mut all)
        }
    }

    /// How far this is from where `frames` had them.
    fn away(&self, frames: &[PoseFrame]) -> f64 {
        middle_of(
            &mut self
                .hips
                .iter()
                .zip(frames)
                .map(|(h, f)| (h.x - f64::from(f.at[0])).hypot(h.y - f64::from(f.at[1])))
                .collect::<Vec<_>>(),
        )
    }

    /// Puts the movement in `frames`, which are the ones it was read from.
    fn write(&self, frames: &mut [PoseFrame]) {
        let to_model = to_model();
        for (i, f) in frames.iter_mut().enumerate() {
            let turns = whole(&self.own[i]);
            let reach = reach(&turns, &self.rest).map(|p| p * self.size);
            let kept = kept(&turns, &reach, self.size);
            let middle = (kept[LH] + kept[RH]) / 2.0;
            let hips = self.hips[i] + middle;
            let low = FEET
                .iter()
                .map(|&(j, up)| kept[j].z - middle.z - up)
                .fold(f64::INFINITY, f64::min);
            f.at = [hips.x as f32, hips.y as f32];
            f.lift = (hips.z + low).clamp(0.0, 1.5) as f32;
            f.joints = kept
                .iter()
                .flat_map(|p| (p - middle).iter().copied().collect::<Vec<_>>())
                .map(|v| (v * 1000.0).round().clamp(-30000.0, 30000.0) as i16)
                .collect();
            f.turns = Some(
                TURNED
                    .iter()
                    .flat_map(|&j| {
                        let q = (to_model * turns[j]).into_inner();
                        // Its last number is worked out from the others.
                        let q = if q.w < 0.0 { -q } else { q };
                        [q.i, q.j, q.k].map(|v| (v * FINE).round() as i16)
                    })
                    .collect(),
            );
        }
    }
}

/// The points kept of every body (see `KEPT`), from this one's joints.
fn kept(turns: &Turns, at: &Places, size: f64) -> [Vec3; 27] {
    // Those that aren't joints, by where they are from one: y up, z ahead.
    let by = |j: usize, x: f64, y: f64, z: f64| at[j] + turns[j] * (Vec3::new(x, y, z) * size);
    [
        by(HEAD, 0.0, 0.012, 0.108),
        at[9],
        at[10],
        by(HEAD, 0.074, 0.042, -0.002),
        by(HEAD, -0.074, 0.042, -0.002),
        at[12],
        at[40],
        at[13],
        at[41],
        at[14],
        at[42],
        at[67],
        at[72],
        at[68],
        at[73],
        at[69],
        at[74],
        by(70, 0.0, -0.013, 0.045),
        by(75, 0.0, -0.013, 0.045),
        by(69, 0.0, -0.055, -0.045),
        by(74, 0.0, -0.055, -0.045),
        at[25],
        at[53],
        at[20],
        at[48],
        at[35],
        at[63],
    ]
}

/// From nought at 0 to one at 1, easing at both ends.
fn fade(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The part of `way` that is square to `along`, one long.
fn across(way: Vec3, along: Vec3) -> Vec3 {
    let along = along.normalize();
    (way - along * way.dot(&along)).normalize()
}

/// The turn that takes x to `along`, and y as near to `to` as it goes.
fn facing(along: Vec3, to: Vec3) -> Turn {
    let y = across(to, along);
    turn_of(Matrix3::from_columns(&[along, y, along.cross(&y)]))
}

/// Bends a leg so that its ankle is at `foot`, or an arm so that its wrist is:
/// the knee kept pointing the way it does, or `ahead` if the leg is straight.
fn bend(turns: &mut Turns, [hip, knee]: [usize; 2], [h, k, a]: [Vec3; 3], foot: Vec3, ahead: Vec3) {
    let (thigh, shin) = ((k - h).norm(), (a - k).norm());
    let way = foot - h;
    // No further than a leg reaches, nor nearer than one folds.
    let far = way
        .norm()
        .clamp((thigh - shin).abs() + 0.05, (thigh + shin) * 0.9995);
    let way = way.normalize();
    // Which side it bends to now, carried round with the limb.
    let was = (a - h).normalize();
    let bent = (k - h) + ahead * 0.02;
    let bent =
        Turn::rotation_between(&was, &way).unwrap_or_default() * (bent - was * bent.dot(&was));
    let out = (bent - way * bent.dot(&way)).normalize();
    let along = (thigh * thigh + far * far - shin * shin) / (2.0 * far);
    let new = h + way * along + out * (thigh * thigh - along * along).max(0.0).sqrt();
    let ankle = h + way * far;
    let between = |a: Vec3, b: Vec3| Turn::rotation_between(&a, &b).unwrap_or_default();
    turns[hip] = between(k - h, new - h) * turns[hip];
    turns[knee] = between(a - k, ankle - new) * turns[knee];
}

/// Least squares over the hips through time and one size: each error touches
/// at most three pictures in a row, so the sums are a narrow band and a border.
struct Sum {
    band: Band,
    border: Vec<f64>,
    corner: f64,
    down: Vec<f64>,
    shrink: f64,
}

impl Sum {
    fn new(frames: usize) -> Sum {
        let mut band = Band::new(frames * 3);
        for row in &mut band.low {
            row[0] = 1e-6;
        }
        Sum {
            band,
            border: vec![0.0; frames * 3],
            corner: 1e-6,
            down: vec![0.0; frames * 3],
            shrink: 0.0,
        }
    }

    /// An error now `e`, and how it changes with where the hips are in some
    /// pictures, earliest first, and with the size.
    fn add(&mut self, parts: &[(usize, Vec3)], size: f64, e: f64) {
        for &(i, a) in parts {
            for c in 0..3 {
                if a[c] == 0.0 {
                    continue;
                }
                let row = i * 3 + c;
                self.border[row] += a[c] * size;
                self.down[row] -= a[c] * e;
                for &(k, b) in parts {
                    for d in 0..3 {
                        let column = k * 3 + d;
                        if column <= row && b[d] != 0.0 {
                            self.band.low[row][row - column] += a[c] * b[d];
                        }
                    }
                }
            }
        }
        self.corner += size * size;
        self.shrink -= size * e;
    }

    fn solve(mut self) -> (Vec<Vec3>, f64) {
        self.band.factor();
        let (mut y, mut z) = (self.down.clone(), self.border.clone());
        self.band.solve(&mut y);
        self.band.solve(&mut z);
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let grow =
            (self.shrink - dot(&self.border, &y)) / (self.corner - dot(&self.border, &z)).max(1e-9);
        let step = y
            .chunks_exact(3)
            .zip(z.chunks_exact(3))
            .map(|(y, z)| Vec3::from_fn(|c, _| y[c] - z[c] * grow))
            .collect();
        (step, grow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body with arms straight out, as the models give one: the legs of
    /// someone 1.75 m tall, the rest only roughly.
    fn rest() -> Places {
        let mut at = [Vec3::zeros(); JOINTS];
        for j in 1..JOINTS {
            at[j] = at[PARENTS[j]] + Vec3::new(0.0, 0.05, 0.0);
        }
        at[HEAD_TOP] = Vec3::new(0.0, 0.743, 0.0);
        for (leg, x) in LEGS.iter().zip([0.11, -0.11]) {
            at[leg[0]] = Vec3::new(x, -0.081, 0.022);
            at[leg[1]] = Vec3::new(x, -0.488, 0.022);
            at[leg[2]] = Vec3::new(x, -0.883, 0.022);
            at[leg[3]] = Vec3::new(x, -0.932, 0.149);
            at[leg[3] + 1] = Vec3::new(x, -0.947, 0.207);
        }
        at
    }

    fn side_on() -> Camera {
        // Five metres up beside the court, looking across it and down a little.
        let mut camera = Camera {
            rotation: [0.0; 3],
            translation: [0.0; 3],
            focal_px: 1400.0,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let ahead = Vec3::new(1.0, 0.0, -0.3).normalize();
        let right = ahead.cross(&Vec3::z()).normalize();
        let down = ahead.cross(&right);
        let turn = Matrix3::from_rows(&[right.transpose(), down.transpose(), ahead.transpose()]);
        let axis = Rotation3::from_matrix_unchecked(turn).scaled_axis();
        camera.rotation = [axis.x, axis.y, axis.z];
        let shift = -(turn * Vec3::new(-10.0, 9.0, 5.0));
        camera.translation = [shift.x, shift.y, shift.z];
        camera
    }

    /// Someone standing straight at `at(i)`, their feet `up(i)` off the floor,
    /// swaying a little, as they would be seen.
    fn take(
        n: usize,
        size: f64,
        at: impl Fn(usize) -> [f64; 2],
        up: impl Fn(usize) -> f64,
    ) -> (Eye, Take) {
        let eye = Eye::new(&side_on());
        let rest = rest();
        let mut own = vec![[Turn::identity(); JOINTS]; n];
        let upright = to_model().inverse();
        let mut seen = Vec::new();
        let mut down = Vec::new();
        for (i, own) in own.iter_mut().enumerate() {
            own[0] = upright;
            let reach = reach(&whole(own), &rest);
            let hips = Vec3::new(at(i)[0], at(i)[1], up(i) + 0.968 * size);
            seen.push(std::array::from_fn(|j| {
                let p = hips + reach[j] * size;
                let (px, _) = eye.look([p.x, p.y, p.z]).unwrap();
                [px[0], px[1], 0.9]
            }));
            down.push([up(i) < 0.001; 4]);
        }
        let take = Take {
            times: (0..n as i64).map(|i| i * 100 / 3).collect(),
            own,
            rest,
            size: 1.0,
            // The models are poor judges of how far off someone is.
            hips: (0..n)
                .map(|i| Vec3::new(at(i)[0] + 0.8, at(i)[1], 1.3))
                .collect(),
            seen,
            tall: vec![200.0; n],
            down,
            played: Vec::new(),
            first: vec![None; n],
        };
        (eye, take)
    }

    #[test]
    fn someone_standing_is_put_where_they_are_and_sized() {
        let (eye, mut take) = take(40, 1.08, |_| [4.0, 7.0], |_| 0.0);
        take.place(&eye, None);
        // The ankle and ball of these feet are a little apart in height, so
        // to the centimetre.
        for h in &take.hips {
            assert!((h.x - 4.0).abs() < 0.06 && (h.y - 7.0).abs() < 0.02, "{h}");
        }
        assert!((take.size - 1.08).abs() < 0.02, "{}", take.size);
        assert!(take.off(&eye) < 0.01);
    }

    #[test]
    fn legs_read_wrong_dont_make_the_body_lurch_away_and_back() {
        // Walking away from the camera at 1 m/s, the feet planted in turn, and
        // the legs read as reaching up to 6 cm too far or too short.
        let (eye, mut take) = take(90, 1.0, |i| [4.0 + i as f64 / 30.0, 7.0], |_| 0.0);
        for (i, own) in take.own.iter_mut().enumerate() {
            let step = i % 20;
            let (planted, moving) = if i / 20 % 2 == 0 { (0, 1) } else { (1, 0) };
            let wrong = 0.07 * (i as f64 * 1.1).sin();
            let lean = (10.0 - step as f64) / 30.0 / 0.85;
            for (side, by) in [(planted, lean + wrong), (moving, -lean)] {
                // About the hips' own left and right, which are across here.
                own[LEGS[side][0]] = Turn::from_axis_angle(&Vec3::z_axis(), by);
            }
            take.down[i] = std::array::from_fn(|k| k / 2 == planted);
        }
        take.place(&eye, Some(1.0));
        let speeds: Vec<f64> = take
            .hips
            .windows(2)
            .map(|h| (h[1].x - h[0].x) * 30.0)
            .collect();
        let mean = speeds[10..79].iter().sum::<f64>() / 69.0;
        let off = speeds[10..79]
            .iter()
            .map(|v| (v - mean).powi(2))
            .sum::<f64>()
            / 69.0;
        assert!((mean - 1.0).abs() < 0.1, "{mean}");
        assert!(off.sqrt() < 0.25, "{}", off.sqrt());
    }

    #[test]
    fn a_jump_goes_up_and_comes_down() {
        // Up for half a second: 0.31 m at the most.
        let up = |i: usize| {
            let t = (i as f64 - 20.0) / 30.0;
            (2.4525 * t - 4.905 * t * t).max(0.0)
        };
        let (eye, mut take) = take(55, 1.0, |_| [4.0, 7.0], up);
        take.place(&eye, Some(1.0));
        let high = |i: usize| take.hips[i].z - 0.968;
        assert!((high(27) - 0.306).abs() < 0.04, "{}", high(27));
        assert!(high(5).abs() < 0.02 && high(50).abs() < 0.02);
    }

    #[test]
    fn feet_that_are_still_are_held_still() {
        let (_, mut take) = take(30, 1.0, |_| [4.0, 7.0], |_| 0.0);
        // The hips drift 6 cm over feet that are down.
        for (i, h) in take.hips.iter_mut().enumerate() {
            *h = Vec3::new(4.0, 7.0 + 0.002 * i as f64, 0.93);
        }
        let went = |take: &Take| {
            let reach = take.reaches();
            let at = |i: usize| take.hips[i] + reach[i][70] * take.size;
            (at(29) - at(0)).xy().norm()
        };
        assert!(went(&take) > 0.05);
        let before = take.hips.clone();
        take.hold();
        assert!(went(&take) < 0.002, "{}", went(&take));
        assert_eq!(before, take.hips);
        // And no leg is longer or shorter for it.
        let reach = take.reaches();
        for r in &reach {
            assert!(((r[68] - r[67]).norm() - 0.407).abs() < 1e-6);
            assert!(((r[69] - r[68]).norm() - 0.395).abs() < 1e-6);
        }
    }

    /// Arms straight out ahead, `by` round from out to the sides, of someone
    /// standing still side on to the camera; and all seen as they are.
    fn arms_ahead(take: &mut Take, eye: &Eye, by: f64) {
        let n = take.times.len();
        for (arm, x) in ARMS.iter().zip([1.0, -1.0]) {
            take.rest[arm[0]] = Vec3::new(0.17 * x, 0.42, 0.0);
            take.rest[arm[1]] = Vec3::new(0.44 * x, 0.42, 0.0);
            take.rest[arm[2]] = Vec3::new(0.69 * x, 0.42, 0.0);
        }
        take.rest[HEAD] = Vec3::new(0.0, 0.58, 0.0);
        take.hips = vec![Vec3::new(4.0, 7.0, 0.968); n];
        take.size = 1.0;
        for own in &mut take.own {
            for (arm, x) in ARMS.iter().zip([1.0, -1.0]) {
                own[arm[0]] = Turn::from_axis_angle(&Vec3::y_axis(), -by * x);
            }
        }
        for (i, reach) in take.reaches().iter().enumerate() {
            for j in ARMS.into_iter().flatten() {
                let p = take.hips[i] + reach[j];
                let (px, _) = eye.look([p.x, p.y, p.z]).unwrap();
                take.seen[i][j] = [px[0], px[1], 0.9];
            }
        }
    }

    /// How straight an arm is, in degrees.
    fn straight(r: &Places, side: usize) -> f64 {
        let [shoulder, elbow, wrist] = ARMS[side].map(|j| r[j]);
        (shoulder - elbow).angle(&(wrist - elbow)).to_degrees()
    }

    #[test]
    fn elbows_go_where_they_are_seen() {
        let (eye, mut take) = take(30, 1.0, |_| [4.0, 7.0], |_| 0.0);
        arms_ahead(&mut take, &eye, 1.2);
        let truth = take.reaches();
        // The movement has both arms bent by 25 degrees, and raised by 12.
        for own in &mut take.own {
            for (arm, x) in ARMS.iter().zip([1.0, -1.0]) {
                own[arm[0]] *= Turn::from_axis_angle(&Vec3::z_axis(), 0.21 * x);
                own[arm[1]] = Turn::from_axis_angle(&Vec3::z_axis(), -0.44 * x);
            }
        }
        let off = |r: &[Places], j: usize| (r[15][j] - truth[15][j]).norm();
        let before = take.reaches();
        take.put_arms(&eye, &[0.0; 30]);
        let after = take.reaches();
        for (side, arm) in ARMS.iter().enumerate() {
            assert!(off(&before, arm[1]) > 0.05 && straight(&before[15], side) < 160.0);
            assert!(off(&after, arm[1]) < 0.02, "{}", off(&after, arm[1]));
            assert!(
                straight(&after[15], side) > 170.0,
                "{}",
                straight(&after[15], side)
            );
            for bone in arm.windows(2) {
                let long = |r: &[Places]| (r[15][bone[0]] - r[15][bone[1]]).norm();
                assert!((long(&before) - long(&after)).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn joining_the_hands_leaves_straight_arms_straight() {
        let (eye, mut take) = take(30, 1.0, |_| [4.0, 7.0], |_| 0.0);
        // Hands 12 cm apart, which only shows along the line of sight.
        arms_ahead(&mut take, &eye, 1.36);
        take.put_arms(&eye, &[1.0; 30]);
        let r = take.reaches()[15];
        assert!((r[ARMS[0][2]] - r[ARMS[1][2]]).norm() < 0.09);
        for side in [0, 1] {
            assert!(straight(&r, side) > 165.0, "{}", straight(&r, side));
        }
    }

    #[test]
    fn a_reading_that_goes_to_somebody_else_is_left_out() {
        let (_, mut take) = take(30, 1.0, |i| [4.0 + 0.02 * i as f64, 7.0], |_| 0.0);
        let right: Vec<_> = (take.seen.iter())
            .map(|seen| Some(ARMS.map(|arm| arm.map(|j| seen[j]))))
            .collect();
        take.first = right.clone();
        take.one_player();
        assert!(take.first == right && take.seen.iter().flatten().all(|p| p[2] > 0.5));
        // The movement's own reading is of a neighbour for a third of a second.
        let clear = take.seen.clone();
        for p in take.seen[10..20].iter_mut().flatten() {
            p[0] += 60.0;
        }
        take.one_player();
        for i in 0..30 {
            let [shoulder, elbow, _] = ARMS[0];
            assert_eq!(take.seen[i][elbow][2] > 0.5, !(10..20).contains(&i), "{i}");
            // Those left to stand them by are the other reading's.
            assert_eq!(take.seen[i][shoulder], clear[i][shoulder]);
        }
        // Or the first reading is.
        take.seen = clear.clone();
        for p in take.first[10..20].iter_mut().flatten().flatten().flatten() {
            p[0] += 60.0;
        }
        take.one_player();
        assert_eq!(take.seen, clear);
        assert!((0..30).all(|i| take.first[i].is_some() != (10..20).contains(&i)));
    }

    fn join(take: &mut Take, eye: &Eye) {
        let clasped = take.clasped();
        take.put_arms(eye, &clasped);
    }

    #[test]
    fn hands_seen_together_at_a_pass_are_together() {
        let (eye, mut take) = take(30, 1.0, |_| [4.0, 7.0], |_| 0.0);
        // One hand nearer the camera, but seen as one.
        arms_ahead(&mut take, &eye, 1.45);
        let reach = take.reaches();
        let hand = |reach: &[Places], take: &Take, i: usize, s: usize| {
            take.hips[i] + reach[i][ARMS[s][2]] * take.size
        };
        let look = |p: Vec3| eye.look([p.x, p.y, p.z]).unwrap().0;
        let one = look((hand(&reach, &take, 0, 0) + hand(&reach, &take, 0, 1)) / 2.0);
        for seen in &mut take.seen {
            for arm in ARMS {
                seen[arm[2]] = [one[0], one[1], 0.9];
            }
        }
        let gap = |take: &Take, i: usize| {
            let r = take.reaches();
            let far = |s: usize| (hand(&r, take, i, s) - Vec3::from(eye.position())).norm();
            (far(0) - far(1)).abs()
        };
        let before = gap(&take, 15);
        assert!(before > 0.2, "{before}");
        join(&mut take, &eye);
        // Each arm goes to where it is seen, but nothing says they are joined.
        assert!(gap(&take, 15) > 0.15, "no pass: {}", gap(&take, 15));
        // A set, but played off the forearms.
        take.played = vec![(500, Action::Set)];
        let wide = |take: &Take, i: usize| {
            let r = take.reaches();
            // Which way the left hand is from the right, as the shoulders are.
            let left = (r[i][ARMS[0][0]] - r[i][ARMS[1][0]]).normalize();
            let apart = hand(&r, take, i, 0) - hand(&r, take, i, 1);
            (apart.dot(&left), apart.norm())
        };
        // One arm hidden as it is played, and guessed to be hanging down.
        let clear = take.seen.clone();
        for seen in &mut take.seen[11..20] {
            seen[ARMS[1][2]] = [one[0], one[1] + 90.0, 0.55];
        }
        let own = take.own.clone();
        join(&mut take, &eye);
        let (over, apart) = wide(&take, 15);
        assert!(over > 0.04 && apart < 0.1, "{over} {apart}");
        // Both plainly seen apart, though, they are.
        take.own = own.clone();
        for seen in &mut take.seen[11..20] {
            seen[ARMS[1][2]][2] = 0.95;
        }
        assert!(take.clasped()[15] < 0.05, "{}", take.clasped()[15]);
        join(&mut take, &eye);
        assert!(wide(&take, 15).1 > 0.12, "{}", wide(&take, 15).1);
        take.own = own;
        take.seen = clear;
        join(&mut take, &eye);
        // Side by side, the left on the left. Not quite as near as clasped:
        // these arms are straight, and don't stretch.
        for i in [15, 29] {
            let (over, apart) = wide(&take, i);
            assert!(over > 0.04 && apart < 0.1, "{over} {apart}");
        }
        let r = take.reaches();
        assert!(((r[15][14] - r[15][13]).norm() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn crossed_hands_are_parted_and_others_left_alone() {
        let (_, mut take) = take(30, 1.0, |_| [4.0, 7.0], |_| 0.0);
        for (side, x) in [1.0, -1.0].into_iter().enumerate() {
            let [shoulder, elbow, wrist] = ARMS[side];
            take.rest[shoulder] = Vec3::new(0.17 * x, 0.42, 0.0);
            take.rest[elbow] = Vec3::new(0.44 * x, 0.42, 0.0);
            take.rest[wrist] = Vec3::new(0.69 * x, 0.42, 0.0);
            for joints in KNUCKLES[side] {
                for (k, j) in joints.into_iter().enumerate() {
                    take.rest[j] = Vec3::new((0.77 + 0.03 * k as f64) * x, 0.42, 0.0);
                }
            }
        }
        // Forwards, and further round than meets in front.
        let ahead = |take: &mut Take, by: f64| {
            for own in &mut take.own {
                for (arm, x) in ARMS.iter().zip([1.0, -1.0]) {
                    own[arm[0]] = Turn::from_axis_angle(&Vec3::y_axis(), -by * x);
                }
            }
        };
        let over = |take: &Take, part: &dyn Fn(usize) -> usize| {
            let r = take.reaches()[15];
            let left = (r[ARMS[0][0]] - r[ARMS[1][0]]).normalize();
            (r[part(0)] - r[part(1)]).dot(&left)
        };
        let (wrist, tip) = (|s: usize| ARMS[s][2], |s: usize| KNUCKLES[s][2][2]);
        ahead(&mut take, 1.95);
        assert!(over(&take, &wrist) < 0.0 && over(&take, &tip) < 0.0);
        take.part_hands(&[0.0; 30]);
        assert!(over(&take, &wrist) > 0.05, "{}", over(&take, &wrist));
        assert!(over(&take, &tip) > 0.05, "{}", over(&take, &tip));
        ahead(&mut take, 1.3);
        let before = take.own.clone();
        take.part_hands(&[0.0; 30]);
        assert!(before.iter().zip(&take.own).all(|(a, b)| a == b));
    }

    #[test]
    fn a_swing_is_kept_and_flicker_is_not() {
        let times: Vec<i64> = (0..40).map(|i| i * 100 / 3).collect();
        let about = |a: f64| Turn::from_axis_angle(&Vec3::x_axis(), a);
        // Two degrees either way, picture by picture.
        let mut flicker: Vec<Turn> = (0..40)
            .map(|i| about(if i % 2 == 0 { 0.035 } else { -0.035 }))
            .collect();
        steadied(&times, &mut flicker);
        assert!(flicker[5..35].iter().all(|q| q.angle() < 0.006));
        // A swing through two radians in a sixth of a second.
        let swing: Vec<Turn> = (0..40)
            .map(|i| about((f64::from(i) - 17.0).clamp(0.0, 5.0) * 0.4))
            .collect();
        let mut kept = swing.clone();
        steadied(&times, &mut kept);
        for (a, b) in swing.iter().zip(&kept) {
            assert!(a.angle_to(b) < 0.12, "{}", a.angle_to(b));
        }
    }

    #[test]
    fn a_body_read_off_somebody_else_is_put_right_and_a_turn_is_kept() {
        let times: Vec<i64> = (0..40).map(|i| i * 100 / 3).collect();
        let faced = |way: &dyn Fn(usize) -> f64| -> Vec<Turns> {
            let turned = |i| Turn::from_axis_angle(&Vec3::z_axis(), way(i)) * to_model().inverse();
            (0..40)
                .map(|i| std::array::from_fn(|j| if j == 0 { turned(i) } else { Turn::identity() }))
                .collect()
        };
        let mut seen = vec![[[0.0, 0.0, 0.9]; JOINTS]; 40];
        // Facing the other way for a fifth of a second.
        let mut own = faced(&|i| if (15..21).contains(&i) { 2.9 } else { 0.1 });
        let want = own[5][0];
        let gaps = mended(&times, &mut own, &rest(), &mut seen, &[]);
        assert_eq!(gaps.len(), 1);
        assert!(own.iter().all(|o| o[0].angle_to(&want) < 1e-6));
        assert!(seen[17][0][2] == 0.0 && seen[5][0][2] == 0.9);
        // Turning right round in half a second, and staying so.
        let mut own = faced(&|i| (i as f64 - 10.0).clamp(0.0, 15.0) * 0.2);
        let was = own.clone();
        assert!(mended(&times, &mut own, &rest(), &mut seen, &[]).is_empty());
        assert!(
            own.iter()
                .zip(&was)
                .all(|(a, b)| a[0].angle_to(&b[0]) < 1e-9)
        );
    }

    #[test]
    fn a_moment_is_not_a_footfall() {
        let times: Vec<i64> = (0..12).map(|i| i * 33).collect();
        let mut still = [0, 0, 1, 0, 0, 1, 1, 0, 1, 1, 1, 1].map(|v| v == 1);
        settled(&times, &mut still);
        assert_eq!(still, [0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1].map(|v| v == 1));
    }

    #[test]
    fn kept_turns_can_be_put_back() {
        let (_, mut take) = take(3, 1.0, |_| [4.0, 7.0], |_| 0.0);
        take.own[1][12] = Turn::from_euler_angles(0.3, -1.2, 0.4);
        let mut frames: Vec<PoseFrame> = take
            .times
            .iter()
            .map(|&t_ms| PoseFrame {
                t_ms,
                at: [0.0; 2],
                lift: 0.0,
                joints: Vec::new(),
                sure: 1.0,
                turns: None,
            })
            .collect();
        take.write(&mut frames);
        let kept = frames[1].turns.as_ref().unwrap();
        assert_eq!(kept.len(), TURNED.len() * 3);
        let slot = TURNED.iter().position(|&j| j == 12).unwrap();
        let [x, y, z] = [0, 1, 2].map(|c| f64::from(kept[slot * 3 + c]) / FINE);
        let w = (1.0 - x * x - y * y - z * z).max(0.0).sqrt();
        let back = Turn::new_normalize(Quaternion::new(w, x, y, z));
        let want = to_model() * whole(&take.own[1])[12];
        assert!(back.angle_to(&want) < 0.001);
        assert_eq!(frames[1].joints.len(), 81);
        assert!((f64::from(frames[1].at[0]) - 4.8).abs() < 0.03);
    }
}
