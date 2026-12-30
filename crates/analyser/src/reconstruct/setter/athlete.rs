//! What each player can do, as far as their own video shows it, so that a
//! better play is one they could make: how tall they are and how high they
//! reach, how high they jump, how quickly they cover the court, which hand
//! they hit with and how hard. Everything is what they were seen to do in this
//! match, steadied towards what is usual where little was seen, and never a
//! professional's. See DECISIONS.md, "The better play fits the player".

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::Result;
use serde::Serialize;
use ts_rs::TS;
use vball_events::touch::{Action, Player, Touch};
use vball_geometry::Camera;
use vball_store::Library;

use super::super::bodies::{Bodies, Body};
use super::aim::Half;
use super::plan::{BACKING, Hitting, Mover, PASSER, SETTER};
use super::{WRISTS, body_at};
use crate::technique::Boxes;

/// One thing known of a player, in words.
#[derive(Serialize, TS, Clone, Debug, PartialEq)]
pub struct Trait {
    pub key: String,
    pub name: String,
    pub value: String,
    /// Where it is from.
    pub from: String,
    /// It was seen of them, or given on the roster; if not, it is only usual.
    pub known: bool,
}

/// What one player can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Athlete {
    /// Standing height, in metres.
    pub height: f64,
    /// How high the palm meets a ball, stood with the arm up.
    pub reach: f64,
    /// How high their feet get off the floor in a good jump.
    pub jump: f64,
    /// How quick they are about the court, against `plan::SETTER`.
    pub pace: f64,
    /// How hard they speed up when they go, in metres a second each second,
    /// averaged from standing to full speed.
    pub burst: f64,
    /// How fast the ball leaves their hand when they hit it well.
    pub hit: f64,
    pub right_handed: bool,
    known: Known,
}

/// What each number rests on: how many times it was seen, 0 when it is only
/// what is usual.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Known {
    given_height: bool,
    given_reach: bool,
    height: u32,
    jumps: u32,
    /// Only from their box, against the others'.
    compared: bool,
    /// Runs quicker than their jump alone would have them.
    runs: u32,
    bursts: u32,
    hits: u32,
    hand: u32,
}

/// What a player is taken to be where nobody in the match was seen to be
/// otherwise. Jump: spike jumps measured 0.50 m for a junior national team's
/// girls and 0.60 m for college women, so a little under. Hit: under-14s spike
/// at 46-56 km/h, 13-16 m/s.
const USUAL_HEIGHT: f64 = 1.75;
const USUAL_JUMP: f64 = 0.45;
const USUAL_HIT: f64 = 13.0;
/// How many sightings what is usual is worth against what was seen: as many as
/// it takes for their own to be the surer. One jump is read to about 0.2 m,
/// twice as widely as players differ (0.1 m); a hit about as widely as they do.
const JUMPS_WORTH: f64 = 4.0;
const HITS_WORTH: f64 = 2.0;
/// A burst is read to about 1 m/s², and players differ by about half that.
const BURSTS_WORTH: f64 = 4.0;
/// How near across the net two hits are to be from the same place.
const SAME_SPOT_M: f64 = 2.0;
/// Nobody on a volleyball court goes quicker than this: a misreading.
const FASTEST: f64 = 6.0;
/// Those who jump higher run faster (r = -0.68 between a jump and a 10 m sprint
/// in 15-year-olds). Boys jumping 42 cm with an arm swing ran 5 m in 1.09 s and
/// girls jumping 30 cm in 1.25 s; a spike jump is about 12 cm higher than such a
/// jump, so the first are `SETTER` as it stands and the second 0.87 of it.
const QUICK_JUMP: f64 = 0.54;
const PACE_PER_M: f64 = 1.08;
/// The lowest height a body is ever read at: one read there may be anything.
const LEAST_READ: f64 = 1.56;
/// Standing reach over height: 1.27 to 1.30 in every group measured (2.28 m at
/// 1.79 m, 2.28 m at 1.76 m, 2.37 m at 1.84 m).
const REACH_SHARE: f64 = 1.28;
/// From the fingertips down to the middle of a ball met on the palm.
const PALM_M: f64 = 0.1;

/// Everyone's, by number, with what is usual in this match for anyone else.
#[derive(Clone, Debug)]
pub struct Athletes {
    all: BTreeMap<u16, Athlete>,
    usual: Athlete,
    /// Where each has hit from through the match: metres across from their left
    /// sideline and off the net.
    spots: BTreeMap<u16, Vec<[f64; 2]>>,
}

impl Athlete {
    fn mover(&self, usual: Mover) -> Mover {
        Mover { accel: usual.accel * self.burst / SETTER.accel, decel: usual.decel * self.pace, top: usual.top * self.pace }
    }

    /// Getting under a pass to set it: running.
    pub fn setting(&self) -> Mover {
        self.mover(SETTER)
    }

    /// Getting to a serve or an attack, low.
    pub fn passing(&self) -> Mover {
        self.mover(PASSER)
    }

    /// How far they can play a ball from where they stand, without diving.
    pub fn arm(&self) -> f64 {
        super::court::ARM_M * self.height / 1.8
    }

    /// How they attack: `quick` for a quick set, off a shorter approach.
    pub fn hitting(&self, quick: bool) -> Hitting {
        // Approach speeds measured 2.9 m/s in women and 3.75 in men, who
        // jump higher, and those who come in faster jump higher (r = 0.71).
        Hitting {
            reach: self.reach,
            jump: self.jump,
            run_up: self.height * if quick { 1.1 } else { 1.62 },
            speed: (2.9 + 3.0 * (self.jump - 0.42)).clamp(2.6, 3.9),
            accel: self.burst,
            backing: self.mover(BACKING),
            right_handed: self.right_handed,
        }
    }

    /// Where their palm meets a ball at the top of a good jump.
    pub fn contact(&self) -> f64 {
        self.reach + self.jump
    }

    /// What is known, to be shown beside the better play. `role` says which
    /// of it matters.
    pub fn traits(&self, role: Role) -> Vec<Trait> {
        let k = self.known;
        let times = |n: u32, what: &str| format!("seen in {n} {what}{}", if n == 1 { "" } else { "s" });
        let make = |key: &str, name: &str, value: String, from: String, known: bool| Trait {
            key: key.into(),
            name: name.into(),
            value,
            from,
            known,
        };
        let or_usual = |n: u32, what: &str| if n > 0 { times(n, what) } else { "not seen: what is usual here".to_string() };
        let mut out = vec![make(
            "height",
            "Height",
            super::metres(self.height),
            if k.given_height { "from the roster".into() } else { or_usual(k.height, "reading") },
            k.given_height || k.height > 0,
        )];
        let speed = make(
            "speed",
            "Top speed",
            format!("about {:.1} m/s", self.setting().top),
            if k.runs > 0 {
                times(k.runs, "run")
            } else if k.jumps > 0 {
                "judged from their jump".into()
            } else {
                "not seen: what is usual here".into()
            },
            k.runs > 0 || k.jumps > 0,
        );
        let burst = make(
            "burst",
            "Speeds up at",
            format!("about {:.1} m/s²", self.burst),
            if k.bursts > 0 { times(k.bursts, "burst") } else { "not seen: what is usual here".into() },
            k.bursts > 0,
        );
        match role {
            Role::Receiver | Role::Setter => {
                out.push(burst);
                out.push(speed);
            }
            Role::Hitter => {
                out.push(make(
                    "reach",
                    "Reach, stood",
                    super::metres(self.reach + PALM_M),
                    if k.given_reach { "from the roster".into() } else { "judged from their height".into() },
                    k.given_reach || k.given_height || k.height > 0,
                ));
                out.push(make("jump", "Jump", super::centimetres(self.jump), if k.compared { format!("judged against the others', from {} of theirs", k.jumps) } else { or_usual(k.jumps, "jump") }, k.jumps > 0));
                out.push(make("contact", "Meets the ball at", super::metres(self.contact()), "their palm, at the top of that jump".into(), k.jumps > 0));
                out.push(make("hit", "Hits at", format!("{:.0} m/s", self.hit), or_usual(k.hits, "attack"), k.hits > 0));
                out.push(make(
                    "hand",
                    "Hits with",
                    if self.right_handed { "the right hand".into() } else { "the left hand".into() },
                    if k.hand > 0 { times(k.hand, "hit") } else { "not clear: most are".into() },
                    k.hand > 0,
                ));
                out.push(burst);
                out.push(speed);
            }
        }
        out
    }
}

/// The part a player has in the play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Receiver,
    Setter,
    Hitter,
}

impl Athletes {
    pub fn of(&self, person: u16) -> Athlete {
        self.all.get(&person).copied().unwrap_or(self.usual)
    }

    /// Where `person` usually hits from about `across` metres in from their
    /// left: the middle of what was seen there, across and off the net, and how
    /// many times. Nothing under two.
    pub fn usual_spot(&self, person: u16, across: f64) -> Option<([f64; 2], usize)> {
        let near: Vec<[f64; 2]> = self.spots.get(&person)?.iter().copied().filter(|s| (s[0] - across).abs() <= SAME_SPOT_M).collect();
        let middle = |i: usize| median(&near.iter().map(|s| s[i]).collect::<Vec<_>>());
        (near.len() >= 2).then(|| Some(([middle(0)?, middle(1)?], near.len())))?
    }
}

/// Everything seen of one player, before it is made one number each.
#[derive(Clone, Debug, Default)]
struct Seen {
    heights: Vec<f64>,
    /// Jumps of their body, and of their box: when, and how high.
    jumps: Vec<(i64, f64)>,
    box_jumps: Vec<(i64, f64)>,
    runs: Vec<f64>,
    bursts: Vec<f64>,
    hits: Vec<f64>,
    spots: Vec<[f64; 2]>,
    /// Hits with the left hand, and with the right.
    hands: [u32; 2],
}

impl Seen {
    fn bodily(&self) -> Vec<f64> {
        self.jumps.iter().map(|j| j.1).collect()
    }

    /// The jumps of their box while their body wasn't read.
    fn boxed(&self) -> Vec<f64> {
        self.box_jumps.iter().filter(|b| self.jumps.iter().all(|j| (j.0 - b.0).abs() > 800)).map(|j| j.1).collect()
    }
}

fn median(values: &[f64]) -> Option<f64> {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    (n > 0).then(|| (v[(n - 1) / 2] + v[n / 2]) / 2.0)
}

/// Their good ones: the middle of the best third, so that neither one misread
/// nor all the easy ones decide it.
fn best(values: &[f64]) -> Option<f64> {
    let mut v = values.to_vec();
    v.sort_by(|a, b| b.total_cmp(a));
    v.truncate(v.len().div_ceil(3));
    median(&v)
}

/// What was seen, drawn towards what is usual while it is little.
fn steadied(seen: Option<f64>, n: usize, usual: f64, worth: f64) -> f64 {
    seen.map_or(usual, |s| (s * n as f64 + usual * worth) / (n as f64 + worth))
}

/// The jumps in a body as read. One camera reads how high the feet are and how
/// long they are up apart from each other, and a true jump has them agree: up
/// for as long as it takes to fall from there. One that doesn't is left out.
fn body_jumps(body: &Body) -> Vec<(i64, f64)> {
    const OFF: f64 = 0.05;
    let mut out = Vec::new();
    let frames: Vec<_> = body.frames.iter().filter(|f| f.sure > 0.0).collect();
    let mut i = 0;
    while i < frames.len() {
        if f64::from(frames[i].lift) <= OFF {
            i += 1;
            continue;
        }
        let from = i;
        while i < frames.len() && f64::from(frames[i].lift) > OFF && (i == from || frames[i].t_ms - frames[i - 1].t_ms <= 120) {
            i += 1;
        }
        let up = &frames[from..i];
        let Some(top) = up.iter().max_by(|a, b| a.lift.total_cmp(&b.lift)) else { continue };
        let high = f64::from(top.lift);
        let air = (up[up.len() - 1].t_ms - up[0].t_ms) as f64 / 1000.0;
        let fell = 9.81 * air * air / 8.0 + OFF;
        if high >= 0.15 && (0.67..=1.5).contains(&(fell / high)) {
            out.push((top.t_ms, ((high + fell) / 2.0).min(1.0)));
        }
    }
    out
}

/// How quickly they got about: each time they went one way for `RUN_MS`, how
/// fast, counting each run once. `at` is where they were, in time order.
fn runs(at: &[(i64, [f64; 2])], jumps: &[(i64, f64)]) -> Vec<f64> {
    const RUN_MS: i64 = 600;
    let mut found: Vec<(i64, f64)> = Vec::new();
    let mut b = 0;
    for a in 0..at.len() {
        b = b.max(a);
        while b < at.len() && at[b].0 - at[a].0 < RUN_MS {
            b += 1;
        }
        if b >= at.len() {
            break;
        }
        let (t0, t1) = (at[a].0, at[b].0);
        // A gap says nothing of the way between, and a jump moves the foot of
        // the box, or the body, without a step.
        if t1 - t0 > RUN_MS + 150 || jumps.iter().any(|j| j.0 > t0 - 500 && j.0 < t1 + 500) {
            continue;
        }
        let gap = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
        let straight = gap(at[a].1, at[b].1);
        let walked: f64 = at[a..=b].windows(2).map(|w| gap(w[0].1, w[1].1)).sum();
        // One way, and steadily: a jump of the reading isn't a run.
        let most = at[a..=b].windows(2).map(|w| gap(w[0].1, w[1].1)).fold(0.0, f64::max);
        let speed = straight / ((t1 - t0) as f64 / 1000.0);
        if speed < 1.5 || speed > FASTEST || straight < 0.8 * walked || most > 0.6 * straight {
            continue;
        }
        match found.last_mut() {
            Some(l) if t0 - l.0 < 1000 => {
                if speed > l.1 {
                    *l = (t0, speed);
                }
            }
            _ => found.push((t0, speed)),
        }
    }
    found.into_iter().map(|f| f.1).collect()
}

/// How hard they sped up each time they went from about standing to 1.5 m/s or
/// more: averaged over that burst. `at` is where they were, in time order.
fn bursts(at: &[(i64, [f64; 2])], jumps: &[(i64, f64)]) -> Vec<f64> {
    const STEP_MS: i64 = 20;
    /// How far either side of a moment it is steadied over.
    const STEADY_MS: f64 = 80.0;
    let (Some(first), Some(last)) = (at.first(), at.last()) else { return Vec::new() };
    let steady = |t: i64| -> Option<[f64; 2]> {
        let from = at.partition_point(|p| p.0 < t - 240);
        let near = at[from..].iter().take_while(|p| p.0 <= t + 240);
        let (mut w, mut p, mut before, mut after) = (0.0, [0.0; 2], false, false);
        for (when, q) in near {
            let k = (-0.5 * ((when - t) as f64 / STEADY_MS).powi(2)).exp();
            w += k;
            p = [p[0] + k * q[0], p[1] + k * q[1]];
            before |= *when <= t && t - when <= 100;
            after |= *when >= t && when - t <= 100;
        }
        (before && after).then(|| [p[0] / w, p[1] / w])
    };
    let mut out = Vec::new();
    // Since when they have been speeding up, from what speed, the fastest yet,
    // and when they got to it: holding a speed isn't speeding up.
    let mut going: Option<(i64, f64, f64, i64)> = None;
    let mut done = |going: &mut Option<(i64, f64, f64, i64)>| {
        if let Some((since, from, speed, there)) = going.take() {
            let over = (there - since) as f64 / 1000.0;
            let push = (speed - from) / over.max(0.05);
            // Quicker than anyone moves, the reading jumped.
            if speed >= 1.5 && speed <= FASTEST && over >= 0.2 && push <= 7.0 {
                out.push(push);
            }
        }
    };
    let mut t = first.0 + 2 * STEP_MS;
    while t < last.0 - 2 * STEP_MS {
        let speed = steady(t - STEP_MS)
            .zip(steady(t + STEP_MS))
            .filter(|_| jumps.iter().all(|j| (j.0 - t).abs() > 500))
            .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]) / (2 * STEP_MS) as f64 * 1000.0);
        match (speed, &mut going) {
            (None, _) => going = None,
            (Some(v), Some(g)) if v >= g.2 - 0.02 => {
                if v > g.2 + 0.01 {
                    (g.2, g.3) = (v, t);
                }
            }
            (Some(v), Some(_)) => {
                done(&mut going);
                if v < 0.5 {
                    going = Some((t, v, v, t));
                }
            }
            (Some(v), None) if v < 0.5 => going = Some((t, v, v, t)),
            _ => {}
        }
        // Standing about, the burst hasn't started.
        if let (Some(v), Some(g)) = (speed, &mut going)
            && v < 0.5
        {
            *g = (t, v, v, t);
        }
        t += STEP_MS;
    }
    out
}

/// Everyone's abilities in one match, worked out once while what they rest on
/// stays the same.
pub fn athletes(library: &Library, id: i64, boxes: &Boxes, camera: Option<&Camera>) -> Result<Arc<Athletes>> {
    static MADE: Mutex<BTreeMap<i64, (u64, Arc<Athletes>)>> = Mutex::new(BTreeMap::new());
    let touches: Vec<Touch> = crate::events::saved(library, id)?
        .into_iter()
        .flat_map(|g| g.rallies)
        .filter(|r| !r.void)
        .flat_map(|r| r.touches)
        .collect();
    let given = crate::season::measured(library, id)?;
    let saved = library.reconstructions(id)?;
    let mut hash = DefaultHasher::new();
    library.dir().hash(&mut hash);
    saved.hash(&mut hash);
    boxes.hash(&mut hash);
    for t in &touches {
        (t.t_ms, t.person, t.action as u8, t.flight.map(|f| f.speed_mps.mid.to_bits())).hash(&mut hash);
    }
    for (p, said) in &given {
        (p, said.map(|v| v.map(f64::to_bits))).hash(&mut hash);
    }
    if let Some(c) = camera {
        c.rotation.iter().chain(&c.translation).for_each(|v| v.to_bits().hash(&mut hash));
    }
    let key = hash.finish();
    if let Some((_, made)) = MADE.lock().ok().as_deref().and_then(|m| m.get(&id)).filter(|m| m.0 == key) {
        return Ok(made.clone());
    }
    let seen = look(library, id, boxes, camera, &touches, &saved)?;
    let made = Arc::new(fit(&seen, &given));
    if let Ok(mut m) = MADE.lock() {
        m.insert(id, (key, made.clone()));
    }
    Ok(made)
}

/// What the video shows of everyone: their bodies wherever they have been read,
/// their boxes through every rally, and their touches.
fn look(
    library: &Library,
    id: i64,
    boxes: &Boxes,
    camera: Option<&Camera>,
    touches: &[Touch],
    saved: &[(String, SystemTime)],
) -> Result<BTreeMap<u16, Seen>> {
    let mut out: BTreeMap<u16, Seen> = BTreeMap::new();
    let mut read: Vec<Body> = Vec::new();
    // Bodies read closely first: they are the surer of two of one moment.
    let mut names: Vec<&str> = saved.iter().map(|s| s.0.as_str()).filter(|n| n.ends_with(".json") && (n.starts_with("close-") || n.starts_with("rally-"))).collect();
    names.sort_by_key(|n| !n.starts_with("close-"));
    for name in names {
        let Some(bodies) = library.reconstruction(id, name)?.and_then(|b| serde_json::from_slice::<Bodies>(&b).ok()) else { continue };
        for body in bodies.people {
            // Read when the players were numbered otherwise, it may be someone
            // else's: it must be where this number's box is.
            let off: Vec<f64> = body
                .frames
                .iter()
                .step_by(10)
                .filter_map(|f| {
                    let p = super::stood_at(boxes, camera?, body.person, f.t_ms)?;
                    Some((p[0] - f64::from(f.at[0])).hypot(p[1] - f64::from(f.at[1])))
                })
                .collect();
            if body.person != 0 && median(&off).is_some_and(|m| m < 1.5) {
                read.push(body);
            }
        }
    }
    for body in &read {
        let mine = out.entry(body.person).or_default();
        mine.heights.push(f64::from(body.height));
        let jumped = body_jumps(body);
        let at: Vec<_> = body.frames.iter().filter(|f| f.sure > 0.0).map(|f| (f.t_ms, f.at.map(f64::from))).collect();
        mine.runs.extend(runs(&at, &jumped));
        mine.bursts.extend(bursts(&at, &jumped));
        for j in jumped {
            if mine.jumps.iter().all(|k| (k.0 - j.0).abs() > 600) {
                mine.jumps.push(j);
            }
        }
    }
    if let Some(c) = camera {
        let mut by: BTreeMap<u16, Vec<Player>> = BTreeMap::new();
        for (t_ms, all) in boxes.frames(i64::MIN, i64::MAX) {
            for &(person, bbox) in all.iter().filter(|b| b.0 != 0) {
                let pixel = [f64::from(bbox[0] + bbox[2]) / 2.0 * c.width, f64::from(bbox[3]) * c.height];
                if let Some(p) = c.floor_point(pixel) {
                    by.entry(person).or_default().push(Player { t_ms, bbox, person, at: p.map(|v| v as f32) });
                }
            }
        }
        for (person, players) in by {
            let mine = out.entry(person).or_default();
            let all: Vec<&Player> = players.iter().collect();
            mine.box_jumps = vball_stats::load::jumps(&all).into_iter().map(|(t, h)| (t, f64::from(h))).collect();
            let at: Vec<_> = players.iter().map(|p| (p.t_ms, p.at.map(f64::from))).collect();
            if mine.runs.is_empty() {
                mine.runs = runs(&at, &mine.box_jumps);
            }
        }
    }
    for t in touches.iter().filter(|t| t.person != 0) {
        let mine = out.entry(t.person).or_default();
        if t.action == Action::Attack
            && let Some(f) = t.flight
        {
            mine.hits.push(f64::from(f.speed_mps.mid));
            let at = f.start.map(f64::from);
            let half = Half::of(at[1]);
            let (across, off) = (half.across(at), half.off(at));
            if (0.0..=9.0).contains(&across) && (0.2..=5.0).contains(&off) {
                mine.spots.push([across, off]);
            }
        }
        if matches!(t.action, Action::Attack | Action::Serve)
            && let Some(right) = hit_with(library, id, t, &read)?
        {
            mine.hands[usize::from(right)] += 1;
        }
    }
    Ok(out)
}

/// Whether a ball was hit with the right hand: the wrist by the ball in the
/// picture, or else the higher one of the body as read, when it is clear.
fn hit_with(library: &Library, id: i64, touch: &Touch, read: &[Body]) -> Result<Option<bool>> {
    if let Some(m) = crate::technique::motion(library, id, touch.t_ms, touch.person)?
        && let Some(f) = m.frames.iter().min_by_key(|f| (f.t_ms - touch.t_ms).abs()).filter(|f| (f.t_ms - touch.t_ms).abs() <= 60)
        && let (Some(l), Some(r)) = (f.joints.get(WRISTS[0]), f.joints.get(WRISTS[1]))
        && l[2] > 0.3
        && r[2] > 0.3
    {
        let off = |w: &[f32; 3]| (w[0] - touch.x).hypot((w[1] - touch.y) * m.aspect);
        let (l, r) = (off(l), off(r));
        if l.min(r) < 0.6 * l.max(r) {
            return Ok(Some(r < l));
        }
    }
    let body = read.iter().filter(|b| b.person == touch.person).find_map(|b| body_at(b, touch.t_ms));
    Ok(body.map(|p| p[WRISTS[1]][2] - p[WRISTS[0]][2]).filter(|d| d.abs() > 0.15).map(|d| d > 0.0))
}

/// One number each from all that was seen.
fn fit(seen: &BTreeMap<u16, Seen>, given: &BTreeMap<u16, [Option<f64>; 2]>) -> Athletes {
    let heights: Vec<f64> = seen.values().filter_map(|s| median(&s.heights)).collect();
    // What is usual here: the middle of everyone seen enough to say, drawn
    // towards what is usual anywhere.
    let usual_of = |of: &dyn Fn(&Seen) -> Vec<f64>, anywhere: f64, worth: f64| {
        let each: Vec<f64> = seen.values().map(of).filter(|v| v.len() >= 2).filter_map(|v| best(&v)).collect();
        steadied(median(&each), each.len(), anywhere, worth)
    };
    let usual_height = median(&heights).unwrap_or(USUAL_HEIGHT);
    let usual_jump = usual_of(&Seen::bodily, USUAL_JUMP, JUMPS_WORTH);
    let boxed: Vec<f64> = seen.values().map(Seen::boxed).filter(|v| v.len() >= 2).filter_map(|v| best(&v)).collect();
    let usual_boxed = median(&boxed);
    let usual_hit = usual_of(&|s| s.hits.clone(), USUAL_HIT, HITS_WORTH);
    let one = |s: &Seen, said: [Option<f64>; 2]| {
        let read = median(&s.heights).filter(|&h| h > LEAST_READ);
        let height = said[0].or(read).unwrap_or(usual_height).clamp(1.4, 2.2);
        // Boxes read every jump of a match too high or too low, by how it is
        // filmed, and other movements as jumps: they say only who jumps higher
        // than the others, and by half of what they show.
        let (bodily, boxed) = (s.bodily(), s.boxed());
        let against = best(&boxed).zip(usual_boxed).map(|(b, u)| usual_jump + (0.5 * (b - u)).clamp(-0.12, 0.12));
        let anyway = steadied(against, boxed.len().min(4), usual_jump, JUMPS_WORTH);
        let jump = steadied(best(&bodily), bodily.len(), anyway, JUMPS_WORTH).clamp(0.2, 0.9);
        let judged = (1.0 + PACE_PER_M * (jump - QUICK_JUMP)).clamp(0.8, 1.1);
        // Never slower than they were seen to go, more than once.
        let ran = best(&s.runs).filter(|_| s.runs.len() >= 3).map_or(0.0, |v| v / SETTER.top).min(1.15);
        let left = s.hands[0] >= 2 && s.hands[0] > s.hands[1];
        let pace = judged.max(ran);
        Athlete {
            height,
            reach: said[1].unwrap_or(REACH_SHARE * height) - PALM_M,
            jump,
            pace,
            burst: steadied(best(&s.bursts), s.bursts.len(), SETTER.accel * pace, BURSTS_WORTH).clamp(3.0, 6.0),
            hit: steadied(best(&s.hits), s.hits.len(), usual_hit, HITS_WORTH).clamp(10.0, 25.0),
            right_handed: !left,
            known: Known {
                given_height: said[0].is_some(),
                given_reach: said[1].is_some(),
                height: read.map_or(0, |_| s.heights.len() as u32),
                jumps: (bodily.len() + if against.is_some() { boxed.len() } else { 0 }) as u32,
                compared: bodily.is_empty() && against.is_some(),
                runs: if ran > judged { s.runs.len() as u32 } else { 0 },
                bursts: s.bursts.len() as u32,
                hits: s.hits.len() as u32,
                // One left-handed hit among none is as likely a misreading.
                hand: if left { s.hands[0] } else if s.hands[1] > s.hands[0] { s.hands[1] } else { 0 },
            },
        }
    };
    let nothing = Seen::default();
    let everyone: std::collections::BTreeSet<u16> = seen.keys().chain(given.keys()).copied().collect();
    Athletes {
        all: everyone
            .into_iter()
            .map(|p| (p, one(seen.get(&p).unwrap_or(&nothing), given.get(&p).copied().unwrap_or_default())))
            .collect(),
        usual: one(&nothing, [None; 2]),
        spots: seen.iter().map(|(&p, s)| (p, s.spots.clone())).collect(),
    }
}

#[cfg(test)]
impl Athletes {
    /// Everyone alike, `pace` as quick as `plan::SETTER`.
    pub fn alike(pace: f64) -> Athletes {
        let mut a = fit(&BTreeMap::new(), &BTreeMap::new());
        a.usual.pace = pace;
        a.usual.burst = SETTER.accel * pace;
        a.usual.height = 1.8;
        a
    }

    pub fn with(mut self, person: u16, change: impl Fn(&mut Athlete)) -> Athletes {
        let mut a = self.of(person);
        change(&mut a);
        self.all.insert(person, a);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(lift: impl Fn(i64) -> f64) -> Body {
        let mut body = super::super::passer::waiting(1, 1.8, [4.0, 4.0, 0.0], [0.0, 1.0, 0.0], false, &(0..60).map(|i| i * 33).collect::<Vec<_>>());
        for f in &mut body.frames {
            f.lift = lift(f.t_ms) as f32;
        }
        body
    }

    #[test]
    fn a_jump_counts_only_when_its_height_and_its_time_in_the_air_agree() {
        // Half a metre: 0.64 s in the air.
        let true_one = frames(|t| {
            let s = (t - 500) as f64 / 1000.0;
            (3.13 * s - 0.5 * 9.81 * s * s).max(0.0)
        });
        let found = body_jumps(&true_one);
        assert_eq!(found.len(), 1);
        assert!((found[0].1 - 0.5).abs() < 0.08, "{found:?}");
        // As high for a tenth of a second, or for a second and a half.
        assert!(body_jumps(&frames(|t| if (500..620).contains(&t) { 0.5 } else { 0.0 })).is_empty());
        assert!(body_jumps(&frames(|t| if (300..1800).contains(&t) { 0.5 } else { 0.0 })).is_empty());
    }

    #[test]
    fn a_run_is_one_way_and_steady() {
        let walk = |f: &dyn Fn(f64) -> f64| (0..40).map(|i| (i * 40, [f(f64::from(i as i32) * 0.04), 3.0])).collect::<Vec<_>>();
        let ran = runs(&walk(&|s| 3.0 * s), &[]);
        assert!(!ran.is_empty() && (ran[0] - 3.0).abs() < 0.05, "{ran:?}");
        // To and fro, or all at once, isn't a run; nor is one through a jump.
        assert!(runs(&walk(&|s| (s * 20.0).sin()), &[]).is_empty());
        assert!(runs(&walk(&|s| if s > 0.8 { 2.5 } else { 0.0 }), &[]).is_empty());
        assert!(runs(&walk(&|s| 3.0 * s), &[(800, 0.4)]).is_empty());
    }

    #[test]
    fn a_burst_is_how_hard_they_sped_up_from_standing() {
        // Stood for half a second, then up to 3 m/s at 4 m/s², and held.
        let at: Vec<(i64, [f64; 2])> = (0..90)
            .map(|i| {
                let s = (f64::from(i) * 0.02 - 0.5).max(0.0);
                let gone = if s < 0.75 { 2.0 * s * s } else { 1.125 + 3.0 * (s - 0.75) };
                (i64::from(i) * 20, [gone, 2.0])
            })
            .collect();
        let found = bursts(&at, &[]);
        assert!(found.len() == 1 && (3.0..4.4).contains(&found[0]), "{found:?}");
        assert!(bursts(&at, &[(900, 0.4)]).is_empty());
        assert!(bursts(&at[..25], &[]).is_empty());
    }

    #[test]
    fn each_player_is_what_they_were_seen_to_be_and_the_rest_what_is_usual() {
        let jumper = Seen {
            heights: vec![1.9, 1.92, 1.88],
            jumps: (0..9).map(|i| (i * 5000, 0.4 + 0.04 * i as f64)).collect(),
            hits: vec![12.0, 18.0, 19.0, 20.0, 15.0, 14.0],
            hands: [5, 1],
            bursts: vec![4.8, 5.4, 5.6, 3.1],
            spots: vec![[1.0, 0.8], [1.4, 1.2], [1.2, 1.0], [8.0, 1.0]],
            runs: Vec::new(),
            box_jumps: Vec::new(),
        };
        let small = Seen { heights: vec![1.6], jumps: vec![(0, 0.3), (5000, 0.25), (9000, 0.2)], hands: [1, 0], ..Seen::default() };
        let all = fit(&BTreeMap::from([(1, jumper), (2, small)]), &BTreeMap::from([(3, [Some(1.7), Some(2.25)])]));
        let (a, b, c, nobody) = (all.of(1), all.of(2), all.of(3), all.of(9));
        assert!((a.height - 1.9).abs() < 1e-9 && !a.right_handed && a.hit > 16.0);
        assert!(a.contact() > b.contact() + 0.5, "{} {}", a.contact(), b.contact());
        assert!(a.pace > b.pace && a.setting().time(3.0) < b.setting().time(3.0));
        // A single hit read as left-handed isn't enough to call it.
        assert!(b.right_handed);
        // The roster's word is taken over anything read.
        assert!((c.height - 1.7).abs() < 1e-9 && (c.reach - 2.15).abs() < 1e-9);
        assert!(nobody.traits(Role::Hitter).iter().all(|t| t.key == "hand" || !t.known));
        assert!(a.traits(Role::Hitter).iter().all(|t| t.known));
        // They hit from where they have hit before, on that side of the court.
        let (spot, times) = all.usual_spot(1, 0.6).unwrap();
        assert!(times == 3 && (spot[0] - 1.2).abs() < 1e-9 && (spot[1] - 1.0).abs() < 1e-9);
        assert!(all.usual_spot(1, 8.0).is_none() && all.usual_spot(2, 1.0).is_none());
        // How hard they speed up is what they showed, drawn to what is usual.
        assert!(a.burst > b.burst && (3.0..=6.0).contains(&a.burst), "{}", a.burst);
        // Whoever comes in faster and jumps higher needs less time.
        assert!(a.hitting(false).speed > b.hitting(false).speed);
    }
}
