//! Gathers pieces of track into people, then places the short and hidden pieces.

use std::collections::{BTreeMap, HashMap, HashSet};

use vball_core::court;
use vball_core::tracks::LOOK;

use crate::learn::{self, Lesson};
use crate::{Example, Faults, Identities, Person, Scene, Settings, Who, looks, overlap};

/// Clean sightings a piece needs before its colours can found a person.
const SOLID: usize = 4;
/// At most this many descriptions of one piece are used to learn from.
const PER_PIECE: usize = 24;
/// Seen less than this, a group is not yet a person of its own.
const MIN_SECONDS: f64 = 8.0;
const MIN_SHARE: f64 = 0.015;
const MAX_NEEDED_SECONDS: f64 = 45.0;
/// Two groups beside each other for more than this share of the smaller one's
/// pictures are two people. Less can be a detector or tracking mistake, and one
/// mistake shouldn't keep one person as two for good.
const MAX_AGAINST: f32 = 0.03;
/// How many such pictures a move nobody could make counts for.
const IMPOSSIBLE_MOVE: u32 = 12;
const LAYERS: u64 = 3;
/// Seen less than this share of the most seen person, nobody counts as playing.
const MIN_PLAYING_SHARE: f32 = 0.15;
/// Gaps longer than this say nothing about where someone could be.
const NEAR_MS: i64 = 3000;

struct Piece {
    sightings: Vec<usize>,
    from_ms: i64,
    to_ms: i64,
    /// Pieces seen at the same moment in another place: certainly other people.
    others: HashSet<usize>,
    /// For each of those, in how many pictures.
    beside: HashMap<usize, u32>,
    /// Sum of the placed descriptions, and how many.
    sum: Vec<f32>,
    count: f32,
    solid: bool,
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn add(to: &mut [f32], from: &[f32]) {
    to.iter_mut().zip(from).for_each(|(a, b)| *a += b);
}

/// Whether two boxes in one picture are clearly two people. A detector can put a
/// second, smaller box inside the first, which is not a second person.
fn apart(a: [f32; 4], b: [f32; 4]) -> bool {
    let size = |r: [f32; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    overlap(a, b) < 0.3 * size(a).min(size(b))
}

/// Pieces seen together in at least two pictures, in clearly different places.
fn seen_together(scene: &Scene, pieces: &mut [Piece]) {
    let mut owner = vec![usize::MAX; scene.sightings.len()];
    for (p, piece) in pieces.iter().enumerate() {
        for &i in &piece.sightings {
            owner[i] = p;
        }
    }
    let mut count: HashMap<(usize, usize), u32> = HashMap::new();
    for picture in scene.pictures() {
        for i in picture.clone() {
            for j in i + 1..picture.end {
                let (a, b) = (owner[i], owner[j]);
                if a != usize::MAX && b != usize::MAX && apart(scene.boxes[i], scene.boxes[j]) {
                    *count.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
        }
    }
    for ((a, b), n) in count {
        if n >= 2 {
            pieces[a].others.insert(b);
            pieces[b].others.insert(a);
            pieces[a].beside.insert(b, n);
            pieces[b].beside.insert(a, n);
        }
    }
}

/// Learns from this video and places every piece's descriptions.
fn describe(scene: &Scene, pieces: &mut [Piece], seed: u64) {
    let clean_of = |piece: &Piece| -> Vec<usize> {
        piece
            .sightings
            .iter()
            .copied()
            .filter(|&i| scene.clean[i])
            .collect()
    };
    // What to learn from: clean descriptions, thinned in long pieces.
    let mut rows: Vec<usize> = Vec::new();
    let mut lesson_of = vec![usize::MAX; pieces.len()];
    let mut lessons: Vec<Lesson> = Vec::new();
    for (p, piece) in pieces.iter().enumerate() {
        let clean = clean_of(piece);
        if clean.len() < 2 {
            continue;
        }
        let step = clean.len().div_ceil(PER_PIECE);
        let first = rows.len();
        rows.extend(clean.into_iter().step_by(step));
        lesson_of[p] = lessons.len();
        lessons.push(Lesson {
            rows: (first..rows.len()).collect(),
            others: Vec::new(),
        });
    }
    for (p, piece) in pieces.iter().enumerate() {
        if lesson_of[p] == usize::MAX {
            continue;
        }
        let mut others: Vec<usize> = piece
            .others
            .iter()
            .map(|&o| lesson_of[o])
            .filter(|&l| l != usize::MAX)
            .collect();
        others.sort_unstable();
        lessons[lesson_of[p]].others = others;
    }
    let mut average = vec![0.0f32; LOOK];
    let taught = looks(scene, &rows);
    for look in &taught {
        for (a, &v) in average.iter_mut().zip(look.iter()) {
            *a += v as f32 / 255.0 / taught.len().max(1) as f32;
        }
    }
    // Several layers from different starts, side by side, so that no one start
    // decides a close call.
    let taught_rows = learn::inputs(&taught, &average);
    let layers: Vec<_> = std::thread::scope(|scope| {
        let running: Vec<_> = (0..LAYERS)
            .map(|k| {
                let (rows, lessons) = (&taught_rows, &lessons);
                scope.spawn(move || learn::train(rows, lessons, seed * 1000 + k))
            })
            .collect();
        running
            .into_iter()
            .map(|t| t.join().expect("training doesn't panic"))
            .collect()
    });
    for piece in pieces.iter_mut() {
        let clean = clean_of(piece);
        piece.solid = clean.len() >= SOLID;
        let used = if clean.is_empty() {
            &piece.sightings
        } else {
            &clean
        };
        let mut placed: Vec<Vec<f32>> = Vec::new();
        for (k, w) in layers.iter().enumerate() {
            // Scaled so that the joined rows are again of length one.
            let scale = 1.0 / (LAYERS as f32).sqrt();
            for (i, mut row) in learn::place(&looks(scene, used), &average, w)
                .into_iter()
                .enumerate()
            {
                row.iter_mut().for_each(|v| *v *= scale);
                if k == 0 {
                    placed.push(row);
                } else {
                    placed[i].extend(row);
                }
            }
        }
        let mut sum = vec![0.0; placed.first().map_or(0, Vec::len)];
        for e in &placed {
            add(&mut sum, e);
        }
        piece.sum = sum;
        piece.count = placed.len() as f32;
    }
}

struct Group {
    pieces: Vec<usize>,
    sum: Vec<f32>,
    count: f32,
    /// For other groups, how many pictures say they are different people.
    against: HashMap<usize, u32>,
    /// Pictures the group appears in.
    pictures: u32,
    alive: bool,
}

/// The average likeness between a description of one and a description of the other.
fn likeness(a: (&[f32], f32), b: (&[f32], f32)) -> f32 {
    dot(a.0, b.0) / (a.1 * b.1).max(1e-9)
}

/// Merges the most alike pair of groups that may be one person, until none is
/// alike enough.
fn cluster(scene: &Scene, pieces: &[Piece], strictness: f32) -> Vec<Vec<usize>> {
    let solid: Vec<usize> = (0..pieces.len()).filter(|&p| pieces[p].solid).collect();
    let place: HashMap<usize, usize> = solid.iter().enumerate().map(|(g, &p)| (p, g)).collect();
    let mut groups: Vec<Group> = solid
        .iter()
        .map(|&p| Group {
            pieces: vec![p],
            sum: pieces[p].sum.clone(),
            count: pieces[p].count,
            against: pieces[p]
                .beside
                .iter()
                .filter_map(|(o, &n)| Some((*place.get(o)?, n)))
                .collect(),
            pictures: pieces[p].sightings.len() as u32,
            alive: true,
        })
        .collect();
    // Pieces close in time but too far apart in space are different people too.
    let mut by_start: Vec<usize> = (0..groups.len()).collect();
    by_start.sort_by_key(|&g| pieces[solid[g]].from_ms);
    for (k, &a) in by_start.iter().enumerate() {
        let first = &pieces[solid[a]];
        for &b in &by_start[k + 1..] {
            let second = &pieces[solid[b]];
            if second.from_ms > first.to_ms + NEAR_MS {
                break;
            }
            if second.from_ms > first.to_ms {
                let end = first.sightings.iter().rev().find(|&&i| scene.clean[i]);
                let start = second.sightings.iter().find(|&&i| scene.clean[i]);
                if let (Some(&end), Some(&start)) = (end, start)
                    && scene.too_far(end, start) > 0.0
                {
                    *groups[a].against.entry(b).or_default() += IMPOSSIBLE_MOVE;
                    *groups[b].against.entry(a).or_default() += IMPOSSIBLE_MOVE;
                }
            }
        }
    }
    // How alike known-different people get in this video sets the bar.
    let mut different: Vec<f32> = Vec::new();
    for (a, group) in groups.iter().enumerate() {
        for &b in pieces[solid[a]].others.iter().filter_map(|o| place.get(o)) {
            if a < b {
                different.push(likeness(
                    (&group.sum, group.count),
                    (&groups[b].sum, groups[b].count),
                ));
            }
        }
    }
    different.sort_by(f32::total_cmp);
    let bar = if different.is_empty() {
        0.5
    } else {
        different[((different.len() - 1) as f32 * strictness) as usize]
    };

    let n = groups.len();
    let score = |groups: &[Group], a: usize, b: usize| {
        let fewer = groups[a].pictures.min(groups[b].pictures) as f32;
        let against = groups[a].against.get(&b).copied().unwrap_or(0);
        if a == b || !groups[b].alive || against as f32 > fewer * MAX_AGAINST {
            f32::MIN
        } else {
            likeness(
                (&groups[a].sum, groups[a].count),
                (&groups[b].sum, groups[b].count),
            )
        }
    };
    let best_for = |groups: &[Group], a: usize| {
        (0..n)
            .map(|b| (score(groups, a, b), b))
            .max_by(|x, y| x.0.total_cmp(&y.0))
            .unwrap_or((f32::MIN, a))
    };
    let mut best: Vec<(f32, usize)> = (0..n).map(|a| best_for(&groups, a)).collect();
    while let Some(a) = (0..n)
        .filter(|&a| groups[a].alive)
        .max_by(|&a, &b| best[a].0.total_cmp(&best[b].0))
    {
        let (value, b) = best[a];
        if value < bar {
            break;
        }
        let taken = std::mem::take(&mut groups[b].pieces);
        let sum = std::mem::take(&mut groups[b].sum);
        let count = groups[b].count;
        let against: Vec<(usize, u32)> = groups[b].against.iter().map(|(&c, &n)| (c, n)).collect();
        groups[a].pictures += groups[b].pictures;
        groups[b].alive = false;
        groups[a].pieces.extend(taken);
        add(&mut groups[a].sum, &sum);
        groups[a].count += count;
        for (c, n) in against {
            if c != a {
                *groups[a].against.entry(c).or_default() += n;
                *groups[c].against.entry(a).or_default() += n;
            }
        }
        // Only what involved the two merged groups can have changed.
        best[a] = best_for(&groups, a);
        for c in 0..n {
            if c == a || !groups[c].alive {
                continue;
            }
            if best[c].1 == a || best[c].1 == b {
                best[c] = best_for(&groups, c);
            } else {
                let now = score(&groups, c, a);
                if now > best[c].0 {
                    best[c] = (now, a);
                }
            }
        }
    }
    groups
        .into_iter()
        .filter(|g| g.alive)
        .map(|g| g.pieces)
        .collect()
}

/// One person being put together.
struct One {
    sum: Vec<f32>,
    count: f32,
    /// When they were seen, to which sighting.
    seen: BTreeMap<i64, usize>,
}

/// How well a piece fits a person, or `None` if it can't be them.
fn fit(scene: &Scene, piece: &Piece, one: &One) -> Option<f32> {
    let (first, last) = (
        piece.sightings[0],
        piece.sightings[piece.sightings.len() - 1],
    );
    // They can't be in two places at once.
    let clashes = piece
        .sightings
        .iter()
        .filter(|&&i| {
            one.seen
                .get(&scene.sightings[i].t_ms)
                .is_some_and(|&j| apart(scene.boxes[i], scene.boxes[j]))
        })
        .count();
    if clashes >= 2 {
        return None;
    }
    let mut value = likeness((&piece.sum, piece.count), (&one.sum, one.count));
    let before = one
        .seen
        .range(piece.from_ms - NEAR_MS..piece.from_ms)
        .next_back();
    let after = one
        .seen
        .range(piece.to_ms + 1..=piece.to_ms + NEAR_MS)
        .next();
    for (neighbour, end) in [(before, first), (after, last)] {
        let Some((_, &j)) = neighbour else {
            continue;
        };
        // A box cut off or half hidden can put its owner metres from where they are.
        if scene.clean[j] && scene.clean[end] && scene.too_far(j, end) > 0.0 {
            return None;
        }
        // Carrying on from where they just were counts in their favour.
        if let (Some(a), Some(b)) = (scene.spots[j], scene.spots[end]) {
            let apart = (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]);
            let gap = (scene.sightings[j].t_ms - scene.sightings[end].t_ms).abs() as f64 / 1000.0;
            value += (0.2 * (-apart / 1.5).exp() * (-gap).exp()) as f32;
        }
    }
    Some(value)
}

/// How sure, from the lead of the best answer over the next.
fn sureness(lead: f32) -> u8 {
    (50.0 + lead * 120.0).clamp(10.0, 99.0) as u8
}

pub(crate) fn group(scene: &Scene, pieces: Vec<Vec<usize>>, settings: Settings) -> Identities {
    let mut out = Identities {
        who: vec![Who::default(); scene.sightings.len()],
        people: Vec::new(),
        faults: Faults::default(),
    };
    let mut pieces: Vec<Piece> = pieces
        .into_iter()
        .map(|sightings| Piece {
            from_ms: scene.sightings[sightings[0]].t_ms,
            to_ms: scene.sightings[sightings[sightings.len() - 1]].t_ms,
            sightings,
            others: HashSet::new(),
            beside: HashMap::new(),
            sum: Vec::new(),
            count: 0.0,
            solid: false,
        })
        .collect();
    if pieces.is_empty() {
        return out;
    }
    seen_together(scene, &mut pieces);
    describe(scene, &mut pieces, settings.seed);
    let groups = cluster(scene, &pieces, settings.strictness);

    // How long a group must have been seen to count as a person.
    let mut times: Vec<i64> = scene
        .pictures()
        .iter()
        .map(|p| scene.sightings[p.start].t_ms)
        .collect();
    times.sort_unstable();
    let mut steps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    steps.sort_unstable();
    let step = steps.get(steps.len() / 2).copied().unwrap_or(83).max(1) as f64 / 1000.0;
    let length = times.len() as f64 * step;
    let needed = (length * MIN_SHARE).clamp(MIN_SECONDS.min(length * 0.2), MAX_NEEDED_SECONDS);
    let seconds =
        |g: &[usize]| g.iter().map(|&p| pieces[p].sightings.len()).sum::<usize>() as f64 * step;
    let mut people: Vec<&Vec<usize>> = groups.iter().filter(|g| seconds(g) >= needed).collect();
    people.sort_by(|a, b| seconds(b).total_cmp(&seconds(a)));
    let mut ones: Vec<One> = Vec::new();
    let mut given: Vec<Option<(usize, u8)>> = vec![None; pieces.len()];
    for (n, group) in people.iter().enumerate() {
        let mut one = One {
            sum: vec![0.0; pieces[group[0]].sum.len()],
            count: 0.0,
            seen: BTreeMap::new(),
        };
        for &p in group.iter() {
            add(&mut one.sum, &pieces[p].sum);
            one.count += pieces[p].count;
            for &i in &pieces[p].sightings {
                one.seen.insert(scene.sightings[i].t_ms, i);
            }
        }
        for &p in group.iter() {
            let piece = &pieces[p];
            let own = likeness((&piece.sum, piece.count), (&one.sum, one.count));
            given[p] = Some((n, sureness(own - 0.3)));
        }
        ones.push(one);
    }
    // Everything else goes to whoever it fits best, longest pieces first.
    let mut rest: Vec<usize> = (0..pieces.len()).filter(|&p| given[p].is_none()).collect();
    rest.sort_by_key(|&p| std::cmp::Reverse(pieces[p].sightings.len()));
    for p in rest {
        let piece = &pieces[p];
        let mut fits: Vec<(f32, usize)> = ones
            .iter()
            .enumerate()
            .filter_map(|(n, one)| Some((fit(scene, piece, one)?, n)))
            .collect();
        fits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let Some(&(value, n)) = fits.first() else {
            continue;
        };
        let lead = fits.get(1).map_or(0.3, |second| value - second.0);
        given[p] = Some((n, sureness(lead) / 2 + 5));
        for &i in &piece.sightings {
            ones[n].seen.entry(scene.sightings[i].t_ms).or_insert(i);
        }
    }

    settle(scene, &pieces, &ones, &given, &mut out.who);
    out.faults = faults(scene, &out.who, ones.len());
    out.people = summarise(scene, &out.who, ones.len(), step);
    out
}

/// Longest gap over which a move is judged.
const JUMP_MS: i64 = 1500;
/// A piece this much of which would break the rules belongs to someone else.
const MOSTLY_WRONG: f32 = 0.4;

/// Where one person has been placed so far.
#[derive(Default, Clone)]
struct Timeline {
    /// Every box given to them in each picture: duplicates of one body are fine.
    all: BTreeMap<i64, Vec<usize>>,
    clean: BTreeMap<i64, usize>,
}

impl Timeline {
    /// Whether they could also be at sighting `i`: not already somewhere else in
    /// that picture, and able to get there from where they were.
    fn allows(&self, scene: &Scene, i: usize) -> bool {
        let t = scene.sightings[i].t_ms;
        let elsewhere = |&j: &usize| apart(scene.boxes[i], scene.boxes[j]);
        if self
            .all
            .get(&t)
            .is_some_and(|there| there.iter().any(elsewhere))
        {
            return false;
        }
        if !scene.clean[i] {
            return true;
        }
        let before = self.clean.range(t - JUMP_MS..t).next_back();
        let after = self.clean.range(t + 1..=t + JUMP_MS).next();
        [before, after]
            .into_iter()
            .flatten()
            .all(|(_, &j)| scene.too_far(j, i) <= 0.0)
    }

    fn add(&mut self, scene: &Scene, i: usize) {
        let t = scene.sightings[i].t_ms;
        self.all.entry(t).or_default().push(i);
        if scene.clean[i] {
            self.clean.insert(t, i);
        }
    }

    /// Places what it can of a piece, unless too much of it can't be theirs.
    fn take(&mut self, scene: &Scene, piece: &Piece) -> Option<Vec<usize>> {
        let mut trial = self.clone_near(piece);
        let mut fitting = Vec::with_capacity(piece.sightings.len());
        for &i in &piece.sightings {
            if trial.allows(scene, i) {
                trial.add(scene, i);
                fitting.push(i);
            }
        }
        let refused = piece.sightings.len() - fitting.len();
        if refused as f32 > piece.sightings.len() as f32 * MOSTLY_WRONG {
            return None;
        }
        for &i in &fitting {
            self.add(scene, i);
        }
        Some(fitting)
    }

    /// Just the part that could matter to a piece.
    fn clone_near(&self, piece: &Piece) -> Timeline {
        let span = piece.from_ms - JUMP_MS..=piece.to_ms + JUMP_MS;
        Timeline {
            all: self
                .all
                .range(span.clone())
                .map(|(&t, there)| (t, there.clone()))
                .collect(),
            clean: self.clean.range(span).map(|(&t, &i)| (t, i)).collect(),
        }
    }
}

/// Turns answers for pieces into answers for sightings, so that nobody is in two
/// places or jumps across the court. The strongest evidence is placed first:
/// pieces that founded a person, then the longest.
fn settle(
    scene: &Scene,
    pieces: &[Piece],
    ones: &[One],
    given: &[Option<(usize, u8)>],
    who: &mut [Who],
) {
    let mut lines = vec![Timeline::default(); ones.len()];
    let mut order: Vec<usize> = (0..pieces.len()).filter(|&p| given[p].is_some()).collect();
    let rank = |p: usize| (pieces[p].solid, pieces[p].sightings.len());
    order.sort_by(|&a, &b| rank(b).cmp(&rank(a)).then(a.cmp(&b)));
    let mut again = Vec::new();
    let place = |who: &mut [Who], sightings: &[usize], n: usize, sure: u8| {
        for &i in sightings {
            who[i] = Who {
                person: n as u16 + 1,
                sure,
            };
        }
    };
    for p in order {
        let Some((n, sure)) = given[p] else {
            continue;
        };
        match lines[n].take(scene, &pieces[p]) {
            Some(taken) => place(who, &taken, n, sure),
            None => again.push((p, n)),
        }
    }
    // What didn't fit where it was put is offered to the next most alike.
    for (p, not) in again {
        let piece = &pieces[p];
        let mut others: Vec<(f32, usize)> = ones
            .iter()
            .enumerate()
            .filter(|&(n, _)| n != not)
            .map(|(n, one)| {
                let like = likeness((&piece.sum, piece.count), (&one.sum, one.count));
                (like, n)
            })
            .collect();
        others.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, n) in others {
            if let Some(taken) = lines[n].take(scene, piece) {
                place(who, &taken, n, 15);
                break;
            }
        }
    }
}

fn faults(scene: &Scene, who: &[Who], count: usize) -> Faults {
    let mut out = Faults::default();
    for picture in scene.pictures() {
        let doubled = picture.clone().any(|i| {
            who[i].person > 0
                && (i + 1..picture.end).any(|j| {
                    who[j].person == who[i].person && apart(scene.boxes[i], scene.boxes[j])
                })
        });
        out.doubled += usize::from(doubled);
    }
    let mut last: Vec<Option<usize>> = vec![None; count];
    for (i, w) in who.iter().enumerate() {
        let Some(p) = (w.person as usize).checked_sub(1) else {
            continue;
        };
        if !scene.clean[i] {
            continue;
        }
        if let Some(j) = last[p]
            && scene.sightings[i].t_ms - scene.sightings[j].t_ms <= JUMP_MS
            && scene.too_far(j, i) > 0.0
        {
            out.jumps += 1;
        }
        last[p] = Some(i);
    }
    out
}

fn inside(at: [f64; 2]) -> bool {
    (-0.5..=court::WIDTH + 0.5).contains(&at[0]) && (-1.0..=court::LENGTH + 1.0).contains(&at[1])
}

/// What can be said about each person once everyone is named.
fn summarise(scene: &Scene, who: &[Who], count: usize, step: f64) -> Vec<Person> {
    let mut mine: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, w) in who.iter().enumerate() {
        if w.person > 0 {
            mine[w.person as usize - 1].push(i);
        }
    }
    let mut people: Vec<Person> = mine
        .iter()
        .enumerate()
        .map(|(n, sightings)| {
            let seconds = sightings.len() as f64 * step;
            let on = sightings
                .iter()
                .filter(|&&i| scene.spots[i].is_some_and(|s| inside(s.at)))
                .count();
            let on_court = on as f32 / sightings.len().max(1) as f32;
            // The tallest clean views, spread through the video.
            let mut examples = Vec::new();
            let good: Vec<usize> = sightings
                .iter()
                .copied()
                .filter(|&i| scene.clean[i] && who[i].sure >= 50)
                .collect();
            for part in good.chunks(good.len().div_ceil(4).max(1)) {
                let height = |i: usize| scene.boxes[i][3] - scene.boxes[i][1];
                if let Some(&i) = part
                    .iter()
                    .max_by(|&&a, &&b| height(a).total_cmp(&height(b)))
                {
                    examples.push(Example {
                        t_ms: scene.sightings[i].t_ms,
                        bbox: scene.sightings[i].bbox,
                    });
                }
            }
            Person {
                id: n as u16 + 1,
                name: None,
                seconds: seconds as f32,
                on_court,
                player: on_court >= 0.5,
                team: 0,
                examples,
            }
        })
        .collect();
    // Someone seen only briefly, however central, is more likely passing through.
    let longest = people.iter().map(|p| p.seconds).fold(0.0, f32::max);
    for p in &mut people {
        p.player &= p.seconds >= longest * MIN_PLAYING_SHARE;
    }
    teams(scene, who, &mut people);
    people
}

/// Splits players into two teams from who shares a side of the net with whom at
/// each moment. This holds when teams change ends, unlike the side itself.
fn teams(scene: &Scene, who: &[Who], people: &mut [Person]) {
    let n = people.len();
    let mut together = vec![0.0f64; n * n];
    for picture in scene.pictures() {
        let here: Vec<(usize, bool)> = picture
            .filter_map(|i| {
                let p = (who[i].person as usize).checked_sub(1)?;
                let spot = scene.spots[i].filter(|s| inside(s.at))?;
                people[p]
                    .player
                    .then_some((p, spot.at[1] < court::LENGTH / 2.0))
            })
            .collect();
        for &(a, near_a) in &here {
            for &(b, near_b) in &here {
                if a != b {
                    together[a * n + b] += if near_a == near_b { 1.0 } else { -1.0 };
                }
            }
        }
    }
    // The leading direction of the shifted matrix separates the two sides.
    let shift = (0..n)
        .map(|a| (0..n).map(|b| together[a * n + b].abs()).sum::<f64>())
        .fold(1.0, f64::max);
    let mut v: Vec<f64> = (0..n).map(|i| (1.0 + i as f64 * 0.37).sin()).collect();
    for _ in 0..200 {
        let next: Vec<f64> = (0..n)
            .map(|a| shift * v[a] + (0..n).map(|b| together[a * n + b] * v[b]).sum::<f64>())
            .collect();
        let size = next.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
        v = next.into_iter().map(|x| x / size).collect();
    }
    let first = people
        .iter()
        .position(|p| p.player)
        .map_or(1.0, |i| v[i].signum());
    for (p, person) in people.iter_mut().enumerate() {
        if person.player {
            person.team = if v[p].signum() == first { 1 } else { 2 };
        }
    }
}
