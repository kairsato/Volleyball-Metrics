//! What a team should do about its figures: things to work on, what each
//! player is good at, and the order to serve in. Team 1 of the record is the
//! team being coached.
//!
//! The order comes from a simple model whose weights are judgement, not fitted
//! to matches. It says so on screen, with how often its choice survives a
//! redraw of the same touches.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::report::{Figure, PlayerReport, Report, TeamReport};
use crate::{Act, Action, Clip, Grade, Record, Why};

const US: u8 = 1;
/// Points a set is played to.
const TARGET: usize = 25;
/// Orders of more players than this are searched by swapping, not tried all.
const ALL_UP_TO: usize = 8;
const REDRAWS: u32 = 100;

/// Someone on the team's roster.
#[derive(Clone, Debug)]
pub struct Squad {
    pub key: u32,
    pub name: String,
    pub setter: bool,
    pub libero: bool,
    pub height_cm: Option<u32>,
}

/// What the user chose; `None` leaves it to the roster and the matches.
#[derive(Deserialize, TS, Clone, Debug, Default)]
pub struct Choices {
    pub available: Option<Vec<u32>>,
    pub setters: Option<Vec<u32>>,
}

#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    /// Too few to lean on: something to watch for.
    Early,
    /// Beyond what chance would usually give.
    Likely,
    /// The same, on many events.
    Clear,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Advice {
    pub area: String,
    /// What to do.
    pub title: String,
    /// What was seen.
    pub why: String,
    pub strength: Strength,
    /// Points at stake, roughly.
    pub points: f32,
    pub clips: Vec<Clip>,
}

/// How far above or below the team's average someone is, and from how many
/// touches. Pulled towards the average while there are few.
#[derive(Serialize, TS, Clone, Copy, Debug, Default)]
pub struct Skill {
    pub value: f32,
    pub n: u32,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Candidate {
    pub key: u32,
    pub name: String,
    pub playing: bool,
    pub setter: bool,
    pub libero: bool,
    pub serve: Skill,
    pub receive: Skill,
    pub set: Skill,
    pub attack: Skill,
    pub block: Skill,
    pub dig: Skill,
    /// What they are best at, in words.
    pub best_at: String,
}

/// The court at one point of the rotation.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Turn {
    /// Who is at positions 1 to 6. Position 1 serves.
    pub positions: Vec<u32>,
    pub off: Vec<u32>,
    /// The model's chance of winning a rally, receiving and serving.
    pub side_out: f32,
    pub break_point: f32,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Lineup {
    /// The serving order, from whoever starts when the team serves first.
    pub order: Vec<u32>,
    /// `turns[k]` has `order[k]` at position 1.
    pub turns: Vec<Turn>,
    /// Which turn to start in when receiving first.
    pub receiving: u32,
    /// The model's chance of winning a set against these opponents.
    pub win: f32,
}

/// A serving order read from who served in the matches.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Watched {
    pub order: Vec<u32>,
    /// Changes of server that follow the order, of those seen.
    pub fits: u32,
    pub of: u32,
}

/// Rallies with one player at position 1, or last to have served.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Slot {
    pub key: u32,
    pub side_out: Figure,
    pub break_point: Figure,
}

/// Rallies that ended one way.
#[derive(Serialize, TS, Clone, Debug)]
pub struct Ending {
    pub how: String,
    /// Points the team lost that way, to watch.
    pub ours: Vec<Clip>,
    /// Points its opponents lost the same way.
    pub theirs: u32,
}

#[derive(Serialize, TS, Clone, Debug)]
pub struct Coach {
    pub matches: u32,
    pub rallies: u32,
    pub advice: Vec<Advice>,
    /// How points were lost, most of the team's first.
    pub endings: Vec<Ending>,
    pub players: Vec<Candidate>,
    pub suggested: Option<Lineup>,
    /// The order the team has been using, judged the same way.
    pub played: Option<Lineup>,
    pub watched: Option<Watched>,
    pub by_server: Vec<Slot>,
    /// Share of redraws of the touches in which the suggestion still beats the
    /// order used. Only when both have the same players.
    pub holds: Option<f32>,
    /// Why there is no suggestion.
    pub note: String,
}

// Serving order.

/// One stretch of serving by the team.
struct Service {
    set: (i64, u32),
    server: Option<u32>,
    rallies: Vec<usize>,
}

fn services(record: &Record) -> Vec<Service> {
    let by_rally = record.by_rally();
    let mut out: Vec<Service> = Vec::new();
    let mut votes: Vec<Vec<u32>> = Vec::new();
    let mut open = false;
    for (i, r) in record.rallies.iter().enumerate() {
        if r.served != US {
            open &= r.served == 0;
            continue;
        }
        let set = (r.video, r.set);
        if !open || out.last().is_none_or(|s| s.set != set) {
            out.push(Service {
                set,
                server: None,
                rallies: Vec::new(),
            });
            votes.push(Vec::new());
            open = true;
        }
        out.last_mut().expect("just made").rallies.push(i);
        let server = by_rally[i]
            .iter()
            .find(|a| a.action == Action::Serve && a.team == US && a.player != 0);
        votes.last_mut().expect("just made").extend(server.map(|a| a.player));
    }
    // Who is named most often over a stretch served it.
    for (service, votes) in out.iter_mut().zip(votes) {
        let mut count: BTreeMap<u32, u32> = BTreeMap::new();
        for v in votes {
            *count.entry(v).or_default() += 1;
        }
        service.server = count.into_iter().max_by_key(|c| c.1).map(|c| c.0);
    }
    out
}

/// Every circular order of `items`, the first kept in place.
fn each_order(items: &[u32], visit: &mut dyn FnMut(&[u32])) {
    fn go(row: &mut Vec<u32>, from: usize, visit: &mut dyn FnMut(&[u32])) {
        if from >= row.len() {
            return visit(row);
        }
        for i in from..row.len() {
            row.swap(from, i);
            go(row, from + 1, visit);
            row.swap(from, i);
        }
    }
    go(&mut items.to_vec(), 1, visit);
}

/// The order the servers came in, if they kept to one.
fn watched(services: &[Service]) -> Option<Watched> {
    let players: BTreeSet<u32> = services.iter().filter_map(|s| s.server).collect();
    let players: Vec<u32> = players.into_iter().collect();
    let n = players.len();
    if !(2..=ALL_UP_TO + 1).contains(&n) {
        return None;
    }
    // Each known server, the next known one in the same set, and how far on.
    let mut pairs = Vec::new();
    for (i, a) in services.iter().enumerate() {
        let Some(first) = a.server else { continue };
        let later = services[i + 1..]
            .iter()
            .enumerate()
            .take_while(|(_, b)| b.set == a.set)
            .find_map(|(gap, b)| b.server.map(|s| (s, gap + 1)));
        if let Some((second, gap)) = later {
            pairs.push((first, second, gap));
        }
    }
    let mut best: (u32, Vec<u32>) = (0, Vec::new());
    each_order(&players, &mut |order| {
        let at = |p: u32| order.iter().position(|&q| q == p).expect("a server");
        let fits = pairs
            .iter()
            .filter(|&&(a, b, gap)| (at(a) + gap) % n == at(b))
            .count() as u32;
        if fits > best.0 {
            best = (fits, order.to_vec());
        }
    });
    let of = pairs.len() as u32;
    (of >= n as u32 && best.0 * 10 >= of * 6).then_some(Watched {
        order: best.1,
        fits: best.0,
        of,
    })
}

/// Rallies won, and lost.
type WonLost = (Vec<Clip>, Vec<Clip>);

/// Rallies by who was at position 1, or served last, when they were played.
fn by_server(record: &Record, services: &[Service], order: Option<&[u32]>) -> Vec<Slot> {
    // Who each stretch of serving belongs to, filling gaps from the order.
    let mut who: Vec<Option<u32>> = services.iter().map(|s| s.server).collect();
    if let Some(order) = order {
        let n = order.len() as isize;
        for i in 0..services.len() {
            let same = |j: &usize| services[*j].set == services[i].set && services[*j].server.is_some();
            let near = (0..i).rev().find(same).or_else(|| (i + 1..services.len()).find(same));
            if who[i].is_none()
                && let Some(j) = near
                && let Some(at) = order.iter().position(|&p| Some(p) == services[j].server)
            {
                who[i] = Some(order[(at as isize + i as isize - j as isize).rem_euclid(n) as usize]);
            }
        }
    }
    let mut won: BTreeMap<u32, [WonLost; 2]> = BTreeMap::new();
    let mut put = |key: u32, serving: usize, i: usize| {
        let r = &record.rallies[i];
        if r.won != 0 {
            let slot = &mut won.entry(key).or_default()[serving];
            if r.won == US { &mut slot.0 } else { &mut slot.1 }.push(record.whole(i));
        }
    };
    for (service, &key) in services.iter().zip(&who) {
        if let Some(key) = key {
            for &i in &service.rallies {
                put(key, 1, i);
            }
        }
    }
    for (i, r) in record.rallies.iter().enumerate() {
        if r.served == US || r.served == 0 {
            continue;
        }
        let set = (r.video, r.set);
        // The stretch of serving before this rally, or the one still to come.
        let before = services
            .iter()
            .enumerate()
            .rfind(|(_, s)| s.set == set && s.rallies[0] < i);
        let key = match (before, order) {
            (Some((j, _)), _) => who[j],
            (None, Some(order)) => services
                .iter()
                .position(|s| s.set == set)
                .and_then(|j| who[j])
                .and_then(|p| order.iter().position(|&q| q == p))
                .map(|at| order[(at + order.len() - 1) % order.len()]),
            (None, None) => None,
        };
        if let Some(key) = key {
            put(key, 0, i);
        }
    }
    let mut out: Vec<Slot> = won
        .into_iter()
        .map(|(key, [receive, serve])| Slot {
            key,
            side_out: Figure::share(receive.0, receive.1),
            break_point: Figure::share(serve.0, serve.1),
        })
        .collect();
    if let Some(order) = order {
        out.sort_by_key(|s| order.iter().position(|&p| p == s.key));
    }
    out
}

/// How points were lost, by the reason each rally was won.
fn endings(record: &Record) -> Vec<Ending> {
    const HOW: [&str; 7] = [
        "Serve missed",
        "Serve not returned",
        "Attack out or in the net",
        "Beaten by an attack or block",
        "Ball lost in play",
        "Net touch or other fault",
        "Not clear",
    ];
    let mut out: Vec<Ending> = HOW
        .iter()
        .map(|how| Ending {
            how: (*how).into(),
            ours: Vec::new(),
            theirs: 0,
        })
        .collect();
    for (i, r) in record.rallies.iter().enumerate() {
        if r.won == 0 {
            continue;
        }
        let how = match r.why {
            Why::ServeError => 0,
            Why::Ace => 1,
            Why::AttackError => 2,
            Why::Kill | Why::Block => 3,
            Why::BallError => 4,
            Why::NetTouch | Why::Fault => 5,
            Why::Unclear => 6,
        };
        if r.won != US {
            out[how].ours.push(record.whole(i));
        } else {
            out[how].theirs += 1;
        }
    }
    out.retain(|e| !e.ours.is_empty() || e.theirs > 0);
    // The unclear go last whatever their number.
    out.sort_by_key(|e| (e.how == HOW[6], std::cmp::Reverse(e.ours.len())));
    out
}

// What each player is good at.

const SERVE: usize = 0;
const RECEIVE: usize = 1;
const SET: usize = 2;
const ATTACK: usize = 3;
const BLOCK: usize = 4;
const DIG: usize = 5;
/// Touches of the average added to each player's own, per skill.
const PULL: [f32; 6] = [6.0, 5.0, 6.0, 6.0, 4.0, 5.0];

/// What one touch was worth for its skill, if that can be told.
pub(crate) fn worth(act: &Act) -> Option<(usize, f32)> {
    use Grade::{Error, Ok, Over, Perfect, Poor, Positive};
    Some(match act.action {
        Action::Serve => (
            SERVE,
            match act.grade? {
                Perfect => 1.0,
                Over => 0.5,
                Positive => 0.3,
                Ok => 0.0,
                Poor => -0.3,
                Error => -1.0,
            },
        ),
        Action::Reception => (RECEIVE, f32::from(act.pass?) / 3.0),
        Action::Set => (
            SET,
            match act.grade? {
                Perfect => 1.0,
                Error => -1.0,
                _ => 0.0,
            },
        ),
        Action::Attack | Action::Block => (
            if act.action == Action::Attack { ATTACK } else { BLOCK },
            match act.grade {
                Some(Perfect) => 1.0,
                Some(Error | Over) => -1.0,
                _ => 0.0,
            },
        ),
        Action::Dig => (DIG, f32::from(u8::from(act.grade? != Error))),
        Action::FreeBall => return None,
    })
}

/// Every touch's worth, by player (0 for nobody named).
type Worths = BTreeMap<u32, [Vec<f32>; 6]>;

fn worths(record: &Record) -> Worths {
    let mut out = Worths::new();
    for act in record.acts.iter().filter(|a| a.team == US) {
        if let Some((skill, value)) = worth(act) {
            out.entry(act.player).or_default()[skill].push(value);
        }
    }
    out
}

fn rate(worths: &Worths, squad: &[Squad]) -> HashMap<u32, [Skill; 6]> {
    let mean: [f32; 6] = std::array::from_fn(|s| {
        let n: usize = worths.values().map(|w| w[s].len()).sum();
        let sum: f32 = worths.values().flat_map(|w| &w[s]).sum();
        if n > 0 { sum / n as f32 } else { 0.0 }
    });
    let heights: Vec<f32> = squad.iter().filter_map(|p| p.height_cm).map(|h| h as f32).collect();
    let usual = heights.iter().sum::<f32>() / heights.len().max(1) as f32;
    squad
        .iter()
        .map(|p| {
            let mine = worths.get(&p.key);
            let mut skills: [Skill; 6] = std::array::from_fn(|s| {
                let values = mine.map_or(&[][..], |w| &w[s][..]);
                let n = values.len() as f32;
                Skill {
                    value: (values.iter().sum::<f32>() + PULL[s] * mean[s]) / (n + PULL[s]) - mean[s],
                    n: values.len() as u32,
                }
            });
            // Height given on the roster helps at the net.
            if heights.len() > 1 && let Some(h) = p.height_cm {
                let over = h as f32 - usual;
                skills[BLOCK].value += over * 0.01;
                skills[ATTACK].value += over * 0.005;
            }
            (p.key, skills)
        })
        .collect()
}

// The model.

struct Model<'a> {
    skills: &'a HashMap<u32, [Skill; 6]>,
    setters: &'a [u32],
    /// The team's own rates of winning a rally, receiving and serving.
    side_out: f32,
    break_point: f32,
}

/// `order[k]` at position 1: who is at positions 1 to 6. A seventh or later
/// player waits, and comes on to serve.
fn on_court(order: &[u32], k: usize) -> [u32; 6] {
    let n = order.len();
    let back = |steps: usize| order[(k + n - steps) % n];
    [order[k], back(5), back(4), back(3), back(2), back(1)]
}

impl Model<'_> {
    fn turn(&self, order: &[u32], k: usize) -> (f32, f32) {
        let court = on_court(order, k);
        let of = |position: usize, skill: usize| {
            self.skills.get(&court[position - 1]).map_or(0.0, |s| s[skill].value)
        };
        let mut attack = [2, 3, 4].map(|p| of(p, ATTACK));
        attack.sort_by(|a, b| b.total_cmp(a));
        // The best hitter at the net gets most of the sets.
        let attack = 0.55 * attack[0] + 0.3 * attack[1] + 0.15 * attack[2];
        let block = (of(2, BLOCK) + of(3, BLOCK) + of(4, BLOCK)) / 3.0;
        let back = [1, 5, 6].map(|p| of(p, RECEIVE));
        let front = [2, 3, 4].map(|p| of(p, RECEIVE));
        let passing = (back.iter().sum::<f32>() + 0.4 * front.iter().sum::<f32>()) / 4.2;
        // Servers look for the weakest passer.
        let weakest = back.iter().copied().fold(f32::INFINITY, f32::min);
        let receive = 0.75 * passing + 0.25 * weakest;
        let set = if self.setters.is_empty() {
            // Whoever is at the middle of the net sets.
            of(3, SET)
        } else {
            (1..=6)
                .filter(|&p| self.setters.contains(&court[p - 1]))
                .map(|p| of(p, SET) + 0.15)
                .reduce(f32::max)
                .unwrap_or(-0.15)
        };
        let dig = (of(1, DIG) + of(5, DIG) + of(6, DIG)) / 3.0;
        let side_out = self.side_out + 0.35 * receive + 0.2 * attack + 0.1 * set;
        let break_point = self.break_point + 0.25 * of(1, SERVE) + 0.08 * block + 0.07 * dig + 0.05 * attack;
        (side_out.clamp(0.05, 0.95), break_point.clamp(0.05, 0.95))
    }

    fn rates(&self, order: &[u32]) -> Vec<(f32, f32)> {
        (0..order.len()).map(|k| self.turn(order, k)).collect()
    }
}

/// The chance of winning a set from 0-0 in each turn of the rotation, serving
/// first and receiving first. `rates[k]` are the side-out and break-point
/// chances in turn `k`.
fn set_wins(rates: &[(f32, f32)]) -> [Vec<f32>; 2] {
    const EDGE: usize = TARGET + 1;
    let n = rates.len();
    let at = |serving: usize, a: usize, b: usize, k: usize| ((a * EDGE + b) * 2 + serving) * n + k;
    let mut v = vec![0.5f32; EDGE * EDGE * 2 * n];
    let after = |v: &[f32], serving: usize, a: usize, b: usize, k: usize| {
        if a >= TARGET && a >= b + 2 {
            1.0
        } else if b >= TARGET && b >= a + 2 {
            0.0
        } else if a == b && a >= TARGET {
            // Level again: the same as one point earlier.
            v[at(serving, TARGET - 1, TARGET - 1, k)]
        } else {
            v[at(serving, a, b, k)]
        }
    };
    // Sets the four states of a score, and says how far the furthest moved.
    let settle = |v: &mut [f32], a: usize, b: usize| {
        let mut moved = 0.0f32;
        for (k, &(side_out, break_point)) in rates.iter().enumerate() {
            let serving = break_point * after(v, 0, a + 1, b, k)
                + (1.0 - break_point) * after(v, 1, a, b + 1, k);
            let receiving = side_out * after(v, 0, a + 1, b, (k + 1) % n)
                + (1.0 - side_out) * after(v, 1, a, b + 1, k);
            for (s, value) in [serving, receiving].into_iter().enumerate() {
                moved = moved.max((v[at(s, a, b, k)] - value).abs());
                v[at(s, a, b, k)] = value;
            }
        }
        moved
    };
    // The scores that can lead back to each other, gone over until they settle.
    let (last, level) = (TARGET - 1, TARGET);
    for _ in 0..400 {
        let moved = settle(&mut v, last, last)
            .max(settle(&mut v, level, last))
            .max(settle(&mut v, last, level));
        if moved < 1e-6 {
            break;
        }
    }
    for total in (0..2 * last).rev() {
        for a in total.saturating_sub(last)..=total.min(last) {
            settle(&mut v, a, total - a);
        }
    }
    [0, 1].map(|s| (0..n).map(|k| v[at(s, 0, 0, k)]).collect())
}

fn best(values: &[f32]) -> (usize, f32) {
    values
        .iter()
        .copied()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0))
}

/// The chance of a set with the best turn chosen to start in, serving or
/// receiving first as the toss falls.
fn worth_of(model: &Model, order: &[u32]) -> f32 {
    let [serving, receiving] = set_wins(&model.rates(order));
    (best(&serving).1 + best(&receiving).1) / 2.0
}

/// Two setters are kept on opposite sides of the rotation.
fn allowed(order: &[u32], setters: &[u32]) -> bool {
    let at: Vec<usize> = order
        .iter()
        .enumerate()
        .filter(|(_, p)| setters.contains(p))
        .map(|(i, _)| i)
        .collect();
    let n = order.len();
    at.len() != 2 || {
        let apart = at[1] - at[0];
        apart.min(n - apart) >= n / 2
    }
}

fn search(model: &Model, players: &[u32]) -> Vec<u32> {
    let mut found = (f32::NEG_INFINITY, players.to_vec());
    if players.len() <= ALL_UP_TO {
        each_order(players, &mut |order| {
            if allowed(order, model.setters) {
                let worth = worth_of(model, order);
                if worth > found.0 {
                    found = (worth, order.to_vec());
                }
            }
        });
        return found.1;
    }
    // Swap pairs for as long as that helps.
    let mut order = players.to_vec();
    let score = |o: &[u32]| worth_of(model, o) - if allowed(o, model.setters) { 0.0 } else { 1.0 };
    let mut now = score(&order);
    loop {
        let mut better = false;
        for i in 0..order.len() {
            for j in i + 1..order.len() {
                order.swap(i, j);
                let then = score(&order);
                if then > now + 1e-5 {
                    (now, better) = (then, true);
                } else {
                    order.swap(i, j);
                }
            }
        }
        if !better {
            return order;
        }
    }
}

fn lineup(model: &Model, order: &[u32]) -> Lineup {
    let n = order.len();
    let [serving, receiving] = set_wins(&model.rates(order));
    let (start, on_serve) = best(&serving);
    let (other, on_receive) = best(&receiving);
    let order: Vec<u32> = (0..n).map(|i| order[(start + i) % n]).collect();
    let turns = (0..n)
        .map(|k| {
            let positions = on_court(&order, k).to_vec();
            let (side_out, break_point) = model.turn(&order, k);
            Turn {
                off: order.iter().copied().filter(|p| !positions.contains(p)).collect(),
                positions,
                side_out,
                break_point,
            }
        })
        .collect();
    Lineup {
        turns,
        receiving: ((other + n - start) % n) as u32,
        win: (on_serve + on_receive) / 2.0,
        order,
    }
}

/// How often `first` still beats `second` when every player's touches are
/// drawn again, with repeats, from the ones seen.
fn holds(worths: &Worths, squad: &[Squad], model: &Model, first: &[u32], second: &[u32]) -> f32 {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut pick = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut won = 0;
    for _ in 0..REDRAWS {
        let drawn: Worths = worths
            .iter()
            .map(|(&key, skills)| {
                let again = std::array::from_fn(|s| {
                    let had = &skills[s];
                    (0..had.len()).map(|_| had[pick(had.len())]).collect()
                });
                (key, again)
            })
            .collect();
        let skills = rate(&drawn, squad);
        let model = Model {
            skills: &skills,
            ..*model
        };
        won += u32::from(worth_of(&model, first) > worth_of(&model, second));
    }
    won as f32 / REDRAWS as f32
}

// Advice.

fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

/// How far a rate can be told apart from `other`.
fn told_apart(f: &Figure, other: f32) -> Strength {
    let apart = f.low.is_some_and(|l| l > other) || f.high.is_some_and(|h| h < other);
    match (apart, f.of >= 30) {
        (false, _) => Strength::Early,
        (true, false) => Strength::Likely,
        (true, true) => Strength::Clear,
    }
}

fn rate_of(f: &Figure) -> f32 {
    f.value.unwrap_or(0.0)
}

fn advise(area: &str, title: String, why: String, strength: Strength, points: f32, clips: Vec<Clip>) -> Advice {
    Advice {
        area: area.into(),
        title,
        why,
        strength,
        points,
        clips,
    }
}

fn serving_advice(us: &TeamReport, them: Option<&TeamReport>, players: &[&PlayerReport], out: &mut Vec<Advice>) {
    let s = &us.serving;
    if s.total >= 10 && s.errors.count > s.aces.count {
        let theirs = them.filter(|t| t.serving.total >= 8).map(|t| &t.serving);
        let against = theirs.map_or(rate_of(&s.aces), |t| rate_of(&t.errors));
        let compared = theirs.map_or_else(String::new, |t| {
            format!(" Your opponents missed {} of {}.", t.errors.count, t.total)
        });
        out.push(advise(
            "Serving",
            "Get more serves in".into(),
            format!(
                "{} of {} serves were missed ({}), against {} aces.{compared}",
                s.errors.count,
                s.total,
                percent(rate_of(&s.errors)),
                s.aces.count,
            ),
            told_apart(&s.errors, against),
            (s.errors.count - s.aces.count) as f32,
            s.errors.clips.clone(),
        ));
    }
    for p in players {
        let mine = &p.serving.errors;
        let (rest, of) = (s.errors.count - mine.count, s.total - mine.of);
        if mine.of < 4 || mine.count < 2 || of < 6 {
            continue;
        }
        let rest = rest as f32 / of as f32;
        let gap = rate_of(mine) - rest;
        if gap < 0.15 {
            continue;
        }
        out.push(advise(
            "Serving",
            format!("{}: make sure the serve goes in", p.name),
            format!(
                "Missed {} of {} serves, against {} for everyone else.",
                mine.count,
                mine.of,
                percent(rest)
            ),
            told_apart(mine, rest),
            gap * mine.of as f32,
            mine.clips.clone(),
        ));
    }
}

fn passing_advice(us: &TeamReport, players: &[&PlayerReport], out: &mut Vec<Advice>) {
    let mut passers: Vec<&&PlayerReport> = players.iter().filter(|p| p.pass.of >= 4).collect();
    passers.sort_by(|a, b| rate_of(&b.pass).total_cmp(&rate_of(&a.pass)));
    if let [best, .., worst] = passers[..] {
        let gap = rate_of(&best.pass) - rate_of(&worst.pass);
        if gap >= 0.5 {
            let apart = best.pass.low.zip(worst.pass.high).is_some_and(|(l, h)| l > h);
            let strength = match (apart, best.pass.of >= 15 && worst.pass.of >= 15) {
                (false, _) => Strength::Early,
                (true, false) => Strength::Likely,
                (true, true) => Strength::Clear,
            };
            out.push(advise(
                "Receiving",
                format!("Let {} take more of the serve, and help {}", best.name, worst.name),
                format!(
                    "Passing out of 3: {} {:.1} from {}, {} {:.1} from {}.",
                    best.name,
                    rate_of(&best.pass),
                    best.pass.of,
                    worst.name,
                    rate_of(&worst.pass),
                    worst.pass.of
                ),
                strength,
                gap / 3.0 * worst.pass.of as f32,
                worst.pass.clips.clone(),
            ));
        }
    }
    let line = |ratings: [usize; 2]| {
        let lines = ratings.map(|r| us.by_pass.get(r).map(|l| l.side_out.clone()).unwrap_or_default());
        Figure::share(
            lines.iter().flat_map(|f| f.clips.clone()).collect(),
            lines.iter().flat_map(|f| f.rest.clone()).collect(),
        )
    };
    let (good, poor) = (line([2, 3]), line([0, 1]));
    let gap = rate_of(&good) - rate_of(&poor);
    if good.of >= 6 && poor.of >= 6 && gap >= 0.12 {
        out.push(advise(
            "Receiving",
            "Make the first pass the thing you practise".into(),
            format!(
                "You win {} of receiving rallies after a good pass ({} of them), and {} after a poor one ({}).",
                percent(rate_of(&good)),
                good.of,
                percent(rate_of(&poor)),
                poor.of
            ),
            told_apart(&poor, rate_of(&good)),
            gap * poor.of as f32,
            poor.rest.clone(),
        ));
    }
}

/// How many touches the team took each time before the ball went back over.
fn touches_advice(record: &Record, out: &mut Vec<Advice>) {
    let (mut three, mut few) = ((Vec::new(), Vec::new()), (Vec::new(), Vec::new()));
    for acts in record.by_rally() {
        let mut taken = 0;
        for (i, a) in acts.iter().enumerate() {
            if a.team != US || matches!(a.action, Action::Serve | Action::Block) {
                taken = 0;
                continue;
            }
            taken += 1;
            if acts.get(i + 1).is_some_and(|next| next.team == US) {
                continue;
            }
            let rally = &record.rallies[a.rally as usize];
            if rally.won != 0 {
                let side = if taken >= 3 { &mut three } else { &mut few };
                if rally.won == US { &mut side.0 } else { &mut side.1 }.push(record.moment(a));
            }
            taken = 0;
        }
    }
    let three = Figure::share(three.0, three.1);
    let few = Figure::share(few.0, few.1);
    let all = three.of + few.of;
    let gap = rate_of(&three) - rate_of(&few);
    if all < 12 || three.of < 4 || few.of * 10 < all * 3 || gap < 0.08 {
        return;
    }
    let mut clips = few.rest.clone();
    clips.extend(few.clips.clone());
    out.push(advise(
        "Teamwork",
        "Use all three touches".into(),
        format!(
            "{} of {all} times the ball went back on the first or second touch. You won {} of those rallies, against {} after three. A hard first ball causes some of this.",
            few.of,
            percent(rate_of(&few)),
            percent(rate_of(&three)),
        ),
        told_apart(&few, rate_of(&three)),
        gap * few.of as f32 / 2.0,
        clips,
    ));
}

fn attack_advice(us: &TeamReport, players: &[&PlayerReport], out: &mut Vec<Advice>) {
    let hitters: Vec<&&PlayerReport> = players.iter().filter(|p| p.attacking.attempts >= 4).collect();
    let efficiency = |p: &PlayerReport| rate_of(&p.attacking.efficiency);
    let best = hitters.iter().max_by(|a, b| efficiency(a).total_cmp(&efficiency(b)));
    let most = hitters.iter().max_by_key(|p| p.attacking.attempts);
    if let (Some(best), Some(most)) = (best, most) {
        let gap = efficiency(best) - efficiency(most);
        if best.key != most.key && gap >= 0.2 && best.attacking.attempts < most.attacking.attempts {
            out.push(advise(
                "Attacking",
                format!("Set {} more often", best.name),
                format!(
                    "Attack efficiency {:+.2} on {} attacks, against {:+.2} for {}, who had {}.",
                    efficiency(best),
                    best.attacking.attempts,
                    efficiency(most),
                    most.name,
                    most.attacking.attempts
                ),
                Strength::Early,
                gap * best.attacking.attempts as f32 / 2.0,
                best.attacking.efficiency.clips.clone(),
            ));
        }
    }
    let lost = |p: &PlayerReport| p.attacking.errors.count + p.attacking.blocked.count;
    let team_lost = us.attacking.errors.count + us.attacking.blocked.count;
    for p in hitters {
        let of = us.attacking.attempts - p.attacking.attempts;
        if of < 6 || lost(p) < 2 {
            continue;
        }
        let mine = lost(p) as f32 / p.attacking.attempts as f32;
        let rest = (team_lost - lost(p)) as f32 / of as f32;
        if mine < 0.3 || mine - rest < 0.15 {
            continue;
        }
        let mut clips = p.attacking.errors.clips.clone();
        clips.extend(p.attacking.blocked.clips.clone());
        out.push(advise(
            "Attacking",
            format!("{}: keep the attack in, over placing it for a kill", p.name),
            format!(
                "{} of {} attacks were out, in the net or blocked back, against {} for everyone else.",
                lost(p),
                p.attacking.attempts,
                percent(rest)
            ),
            Strength::Early,
            (mine - rest) * p.attacking.attempts as f32,
            clips,
        ));
    }
}

/// Where the team does worse than the teams it played.
fn against_advice(us: &TeamReport, them: &TeamReport, out: &mut Vec<Advice>) {
    let lines = [
        // How often each wins while serving is the same gap seen from the
        // other end, so it isn't said again.
        ("Receiving", "Win the serve back sooner", "You won", "receiving rallies", &us.side_out, &them.side_out),
        ("Attacking", "Finish more of your first attacks", "The first attack after receiving ended the rally in", "rallies", &us.first_ball, &them.first_ball),
        ("Defence", "Keep more digs off the floor", "Digs stayed in play for", "digs", &us.digs, &them.digs),
    ];
    for (area, title, start, what, mine, theirs) in lines {
        let gap = rate_of(theirs) - rate_of(mine);
        if mine.of < 10 || theirs.of < 10 || gap < 0.1 {
            continue;
        }
        out.push(advise(
            area,
            title.into(),
            format!(
                "{start} {} of {} {what} ({}). For your opponents it was {}.",
                mine.count,
                mine.of,
                percent(rate_of(mine)),
                percent(rate_of(theirs))
            ),
            told_apart(mine, rate_of(theirs)),
            gap * mine.of as f32 / 2.0,
            mine.rest.clone(),
        ));
    }
}

fn rotation_advice(slots: &[Slot], name: &dyn Fn(u32) -> String, out: &mut Vec<Advice>) {
    let won: u32 = slots.iter().map(|s| s.side_out.count).sum();
    let all: u32 = slots.iter().map(|s| s.side_out.of).sum();
    let worst = slots
        .iter()
        .filter(|s| s.side_out.of >= 5 && all - s.side_out.of >= 8)
        .map(|s| {
            let rest = (won - s.side_out.count) as f32 / (all - s.side_out.of) as f32;
            (rest - rate_of(&s.side_out), rest, s)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((gap, rest, slot)) = worst
        && gap >= 0.15
    {
        out.push(advise(
            "Line-up",
            format!("Win the serve back sooner with {} at back right", name(slot.key)),
            format!(
                "Receiving in that rotation you won {} of {} ({}), against {} in the others.",
                slot.side_out.count,
                slot.side_out.of,
                percent(rate_of(&slot.side_out)),
                percent(rest)
            ),
            told_apart(&slot.side_out, rest),
            gap * slot.side_out.of as f32,
            slot.side_out.rest.clone(),
        ));
    }
}

/// The ways of losing a point that take a bigger share of the team's losses
/// than of its opponents'.
fn endings_advice(endings: &[Ending], out: &mut Vec<Advice>) {
    let ours: usize = endings.iter().map(|e| e.ours.len()).sum();
    let theirs: u32 = endings.iter().map(|e| e.theirs).sum();
    if theirs < 5 {
        return;
    }
    for e in endings {
        let (area, title) = match e.how.as_str() {
            "Serve missed" => ("Serving", "Stop giving points away on the serve"),
            "Serve not returned" => ("Receiving", "Get their serve up: talk, and settle who takes it"),
            "Attack out or in the net" => ("Attacking", "Keep your attacks in: aim for the court first"),
            "Beaten by an attack or block" => ("Defence", "Set up for their attack: block and cover"),
            "Ball lost in play" => ("Teamwork", "Keep the ball alive: call it, and pass high to a teammate"),
            _ => continue,
        };
        let count = e.ours.len();
        let gap = count as f32 / ours.max(1) as f32 - e.theirs as f32 / theirs as f32;
        if count < 5 || gap < 0.1 {
            continue;
        }
        out.push(advise(
            area,
            title.into(),
            format!(
                "\"{}\" was {count} of your {ours} lost points, and {} of your opponents' {theirs}. The reasons are partly guesses, so check the clips.",
                e.how, e.theirs
            ),
            Strength::Early,
            gap * ours as f32,
            e.ours.clone(),
        ));
    }
}

/// What someone is best at, beside their teammates.
fn best_at(mine: &[Skill; 6], everyone: &[[Skill; 6]]) -> String {
    const WORDS: [&str; 6] = ["serving", "passing", "setting", "attacking", "blocking", "digging"];
    // A skill counts once there is something to go on and it is above average.
    let good = |s: usize| mine[s].n >= 3 && mine[s].value > 0.02;
    let top = |s: usize| {
        good(s) && everyone.iter().all(|o| o[s].n < 3 || o[s].value <= mine[s].value)
    };
    let leads: Vec<&str> = (0..6).filter(|&s| top(s)).map(|s| WORDS[s]).collect();
    if !leads.is_empty() {
        return format!("Team's best at {}", leads.join(" and "));
    }
    let strong = (0..6)
        .filter(|&s| good(s))
        .max_by(|&a, &b| mine[a].value.total_cmp(&mine[b].value));
    match strong {
        Some(s) => format!("Above average at {}", WORDS[s]),
        None if mine.iter().map(|s| s.n).sum::<u32>() < 8 => "Too little seen".into(),
        None => "Around or below average so far".into(),
    }
}

pub fn coach(record: &Record, report: &Report, squad: &[Squad], choices: &Choices, matches: u32) -> Coach {
    let us = report.teams.iter().find(|t| t.team == US);
    let them = report.teams.iter().find(|t| t.team != US);
    let players: Vec<&PlayerReport> = report.players.iter().filter(|p| p.team == US).collect();
    let services = services(record);
    let watched = watched(&services);
    let order = watched.as_ref().map(|w| &w.order[..]);
    let by_server = by_server(record, &services, order);
    let name = |key: u32| {
        squad
            .iter()
            .find(|p| p.key == key)
            .map_or_else(|| "nobody named".into(), |p| p.name.clone())
    };

    let mut advice = Vec::new();
    if let Some(us) = us {
        serving_advice(us, them, &players, &mut advice);
        passing_advice(us, &players, &mut advice);
        touches_advice(record, &mut advice);
        attack_advice(us, &players, &mut advice);
        if let Some(them) = them {
            against_advice(us, them, &mut advice);
        }
        rotation_advice(&by_server, &name, &mut advice);
    }
    let endings = endings(record);
    endings_advice(&endings, &mut advice);
    // Surer and weightier first.
    let weight = |a: &Advice| a.points * [1.0, 1.8, 2.5][a.strength as usize];
    advice.sort_by(|a, b| weight(b).total_cmp(&weight(a)));

    let worths = worths(record);
    let skills = rate(&worths, squad);
    let seen = |key: u32| players.iter().any(|p| p.key == key);
    let playing = |p: &Squad| {
        !p.libero
            && choices
                .available
                .as_ref()
                .map_or_else(|| seen(p.key), |a| a.contains(&p.key))
    };
    let setters: Vec<u32> = squad
        .iter()
        .filter(|p| {
            playing(p)
                && choices
                    .setters
                    .as_ref()
                    .map_or(p.setter, |s| s.contains(&p.key))
        })
        .map(|p| p.key)
        .collect();
    let everyone: Vec<[Skill; 6]> = squad.iter().filter_map(|p| skills.get(&p.key).copied()).collect();
    let candidates: Vec<Candidate> = squad
        .iter()
        .map(|p| {
            let s = skills.get(&p.key).copied().unwrap_or_default();
            Candidate {
                key: p.key,
                name: p.name.clone(),
                playing: playing(p),
                setter: setters.contains(&p.key),
                libero: p.libero,
                serve: s[SERVE],
                receive: s[RECEIVE],
                set: s[SET],
                attack: s[ATTACK],
                block: s[BLOCK],
                dig: s[DIG],
                best_at: best_at(&s, &everyone),
            }
        })
        .collect();

    // Pulled towards usual rates while there is little to go on.
    let pulled = |f: Option<&Figure>, usual: f32| {
        f.map_or(usual, |f| (f.count as f32 + 10.0 * usual) / (f.of as f32 + 10.0))
    };
    let model = Model {
        skills: &skills,
        setters: &setters,
        side_out: pulled(us.map(|t| &t.side_out), 0.6),
        break_point: pulled(us.map(|t| &t.break_point), 0.4),
    };
    let available: Vec<u32> = squad.iter().filter(|p| playing(p)).map(|p| p.key).collect();
    let note = if available.len() < 6 {
        format!("Six players are needed for a line-up; {} chosen.", available.len())
    } else {
        String::new()
    };
    let suggested = (available.len() >= 6).then(|| lineup(&model, &search(&model, &available)));
    let played = order
        .filter(|o| o.len() >= 6)
        .map(|o| lineup(&model, o));
    let holds = suggested.as_ref().zip(played.as_ref()).and_then(|(s, p)| {
        let set = |l: &Lineup| l.order.iter().copied().collect::<BTreeSet<u32>>();
        (set(s) == set(p)).then(|| holds(&worths, squad, &model, &s.order, &p.order))
    });
    Coach {
        matches,
        rallies: record.rallies.len() as u32,
        advice,
        endings,
        players: candidates,
        suggested,
        played,
        watched,
        by_server,
        holds,
        note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Member;
    use crate::acts::grade;
    use crate::acts::tests::{act, rally};
    use crate::report::{report, set_chance};

    fn squad(keys: &[u32]) -> Vec<Squad> {
        keys.iter()
            .map(|&key| Squad {
                key,
                name: format!("P{key}"),
                setter: false,
                libero: false,
                height_cm: None,
            })
            .collect()
    }

    /// A record of serves only: who served each rally (0 for the opponents,
    /// whose server isn't known) and who won it.
    fn served(rallies: &[(u32, u8)]) -> Record {
        let mut record = Record::default();
        for (n, &(server, won)) in rallies.iter().enumerate() {
            let team = if server == 0 { 2 } else { 1 };
            record.rallies.push(rally(n as u32, team, won, 1));
            let player = if server == 99 { 0 } else { server };
            record
                .acts
                .push(act(n as u32, 0, team, player, Action::Serve));
        }
        grade(&mut record);
        record
    }

    /// Turns of serving by each in order, the opponents winning it back between.
    fn turns(servers: &[u32]) -> Record {
        let rallies: Vec<(u32, u8)> = servers.iter().flat_map(|&s| [(s, 2), (0, 1)]).collect();
        served(&rallies)
    }

    #[test]
    fn the_serving_order_is_read_through_gaps_and_a_wrong_name() {
        // Seven take turns; one serve has nobody's name and one the wrong one.
        let seen = [1, 2, 3, 4, 5, 6, 7, 1, 2, 99, 4, 5, 6, 7, 1, 5, 3, 4];
        let record = turns(&seen);
        let got = watched(&services(&record)).expect("an order");
        assert_eq!(got.order, [1, 2, 3, 4, 5, 6, 7]);
        assert!(got.fits >= got.of - 2, "{} of {}", got.fits, got.of);
        let slots = by_server(&record, &services(&record), Some(&got.order));
        // The unnamed turn went to whoever was due: 3.
        let three = slots.iter().find(|s| s.key == 3).unwrap();
        assert_eq!(three.break_point.of, 3);
    }

    #[test]
    fn no_order_is_claimed_when_servers_came_at_random() {
        let record = turns(&[1, 4, 2, 6, 3, 1, 5, 2, 2, 6, 1, 4, 3, 3, 5, 1]);
        assert!(watched(&services(&record)).is_none());
    }

    #[test]
    fn lost_points_are_counted_by_their_reason() {
        let mut record = served(&[(1, 2), (1, 1), (0, 1)]);
        record.rallies[0].why = Why::ServeError;
        record.rallies[1].why = Why::Ace;
        let got: Vec<(String, usize, u32)> = endings(&record)
            .into_iter()
            .map(|e| (e.how, e.ours.len(), e.theirs))
            .collect();
        assert_eq!(
            got,
            [
                ("Serve missed".to_string(), 1, 0),
                ("Serve not returned".to_string(), 0, 1),
                ("Not clear".to_string(), 0, 1),
            ]
        );
    }

    #[test]
    fn the_next_to_serve_stands_at_position_two() {
        let six = [1, 2, 3, 4, 5, 6];
        assert_eq!(on_court(&six, 0), [1, 2, 3, 4, 5, 6]);
        assert_eq!(on_court(&six, 1), [2, 3, 4, 5, 6, 1]);
        // With seven, the one due next is off and comes on to serve.
        let seven = [1, 2, 3, 4, 5, 6, 7];
        assert_eq!(on_court(&seven, 0), [1, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn the_set_model_agrees_with_the_score_line_model() {
        for (side_out, break_point) in [(0.6, 0.4), (0.5, 0.5), (0.7, 0.45)] {
            let [serving, receiving] = set_wins(&[(side_out, break_point)]);
            let rates = [side_out, 1.0 - break_point];
            let want = set_chance([0, 0], 1, rates, 25);
            assert!((serving[0] - want).abs() < 0.003, "{} {want}", serving[0]);
            let want = set_chance([0, 0], 2, rates, 25);
            assert!((receiving[0] - want).abs() < 0.003, "{} {want}", receiving[0]);
        }
    }

    #[test]
    fn the_two_strong_hitters_are_spread_and_two_setters_opposed() {
        let players = [1, 2, 3, 4, 5, 6];
        let mut skills: HashMap<u32, [Skill; 6]> =
            players.iter().map(|&p| (p, [Skill::default(); 6])).collect();
        skills.get_mut(&1).unwrap()[ATTACK].value = 0.5;
        skills.get_mut(&2).unwrap()[ATTACK].value = 0.5;
        let model = Model {
            skills: &skills,
            setters: &[],
            side_out: 0.55,
            break_point: 0.45,
        };
        let order = search(&model, &players);
        let at = |p: u32| order.iter().position(|&q| q == p).unwrap() as i32;
        assert_eq!((at(1) - at(2)).abs(), 3, "{order:?}");
        let model = Model {
            setters: &[3, 4],
            ..model
        };
        let order = search(&model, &players);
        let at = |p: u32| order.iter().position(|&q| q == p).unwrap() as i32;
        assert_eq!((at(3) - at(4)).abs(), 3, "{order:?}");
    }

    #[test]
    fn too_few_players_or_nothing_at_all_gives_no_line_up() {
        let empty = Record::default();
        let out = coach(&empty, &report(&empty, &HashMap::new()), &[], &Choices::default(), 0);
        assert!(out.suggested.is_none() && out.advice.is_empty() && !out.note.is_empty());
        let mut record = turns(&[1, 2, 1, 2]);
        record.members = [1, 2]
            .map(|key| Member {
                key,
                name: format!("P{key}"),
                team: 1,
            })
            .to_vec();
        let out = coach(&record, &report(&record, &HashMap::new()), &squad(&[1, 2]), &Choices::default(), 1);
        assert!(out.suggested.is_none() && out.played.is_none());
    }

    #[test]
    fn missed_serves_are_raised_and_a_line_up_offered() {
        // Player 1 misses every other serve; the rest get theirs in.
        let mut rallies = Vec::new();
        for turn in 0..30u32 {
            let server = turn % 6 + 1;
            rallies.push((server, 1));
            rallies.push((server, 2));
            rallies.push((0, 1));
        }
        let mut record = served(&rallies);
        for (i, r) in record.rallies.iter().enumerate() {
            // Serves by others that were lost were still in play.
            let player = record.acts[i].player;
            if r.served == 1 && r.won == 2 && player != 1 {
                record.acts[i].grade = Some(Grade::Ok);
            }
        }
        record.members = (1..=6)
            .map(|key| Member {
                key,
                name: format!("P{key}"),
                team: 1,
            })
            .collect();
        let report = report(&record, &HashMap::new());
        let out = coach(&record, &report, &squad(&[1, 2, 3, 4, 5, 6]), &Choices::default(), 1);
        assert!(
            out.advice.iter().any(|a| a.title.starts_with("P1:")),
            "{:?}",
            out.advice.iter().map(|a| &a.title).collect::<Vec<_>>()
        );
        let suggested = out.suggested.expect("six players");
        assert_eq!(suggested.order.len(), 6);
        assert!((0.0..=1.0).contains(&suggested.win));
        assert_eq!(out.watched.expect("an order").order, [1, 2, 3, 4, 5, 6]);
        assert!(out.holds.is_some());
    }
}
