//! What to practise, read from one player's or one team's touches. Each tip says
//! what was seen, how many touches it rests on, and a common way to practise it.
//! The drills are general coaching advice, not something measured here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::coach::Strength;
use crate::{Act, Action, Clip, Grade, Record};

/// Fewer touches of a kind than this carry no tip about it.
const ENOUGH: u32 = 4;
/// From this many, a tip is called likely rather than an early sign.
const MANY: u32 = 20;

#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Tip {
    pub action: Action,
    /// What to do.
    pub title: String,
    /// What was seen.
    pub why: String,
    /// How to practise it.
    pub drill: String,
    pub strength: Strength,
    /// Points at stake, roughly, for putting tips in order.
    pub points: f32,
    pub clips: Vec<Clip>,
}

struct Found<'a> {
    record: &'a Record,
    out: Vec<Tip>,
}

impl Found<'_> {
    fn add(&mut self, action: Action, n: u32, points: f32, title: &str, why: String, drill: &str, acts: &[&Act]) {
        self.out.push(Tip {
            action,
            title: title.into(),
            why,
            drill: drill.into(),
            strength: if n >= MANY { Strength::Likely } else { Strength::Early },
            points,
            clips: acts.iter().map(|a| self.record.moment(a)).collect(),
        });
    }
}

fn share(part: usize, of: usize) -> f32 {
    part as f32 / of.max(1) as f32
}

fn percent(part: usize, of: usize) -> String {
    format!("{:.0}%", share(part, of) * 100.0)
}

fn graded<'a>(acts: &[&'a Act], grade: Grade) -> Vec<&'a Act> {
    acts.iter().copied().filter(|a| a.grade == Some(grade)).collect()
}

/// Which third of the other court a ball came down in, as the attacker saw it:
/// 0 left, 1 middle, 2 right.
fn third(act: &Act) -> Option<usize> {
    let (from, to) = (act.from?, act.to?);
    let across = if from[1] > 9.0 { 9.0 - to[0] } else { to[0] };
    (0.0..=9.0).contains(&across).then(|| ((across / 3.0) as usize).min(2))
}

fn serving(found: &mut Found, serves: &[&Act], by_rally: &[Vec<&Act>]) {
    let n = serves.len();
    if n < ENOUGH as usize {
        return;
    }
    let errors = graded(serves, Grade::Error);
    let aces = graded(serves, Grade::Perfect).len();
    if errors.len() >= 2 && share(errors.len(), n) >= 0.2 {
        found.add(
            Action::Serve,
            n as u32,
            errors.len() as f32 - aces as f32 * 0.5,
            "Get more serves in",
            format!("{} of {n} serves were missed, against {aces} {}.", errors.len(), if aces == 1 { "ace" } else { "aces" }),
            "Use the same toss and routine every time. Serve 10 in a row into the court before adding pace, then aim at one zone.",
            &errors,
        );
        return;
    }
    let easy: Vec<(u8, &Act)> = serves
        .iter()
        .filter_map(|&a| {
            let reply = by_rally[a.rally as usize].get(1)?;
            let pass = reply.pass.filter(|_| reply.action == Action::Reception)?;
            Some((pass, a))
        })
        .collect();
    if easy.len() < ENOUGH as usize {
        return;
    }
    let mean = easy.iter().map(|e| f32::from(e.0)).sum::<f32>() / easy.len() as f32;
    if mean >= 2.2 {
        let acts: Vec<&Act> = easy.iter().filter(|e| e.0 >= 2).map(|e| e.1).collect();
        found.add(
            Action::Serve,
            easy.len() as u32,
            (mean - 1.8) * easy.len() as f32 / 2.0,
            "Serve tougher",
            format!("The other side passed these serves at {mean:.1} out of 3 on average ({} serves).", easy.len()),
            "Aim at the seams between passers and deep to the corners; practise a float that moves late.",
            &acts,
        );
    }
}

fn receiving(found: &mut Found, receptions: &[&Act]) {
    let rated: Vec<&Act> = receptions.iter().copied().filter(|a| a.pass.is_some()).collect();
    let n = rated.len();
    if n < ENOUGH as usize {
        return;
    }
    let mean = rated.iter().map(|a| f32::from(a.pass.unwrap_or(0))).sum::<f32>() / n as f32;
    let good = rated.iter().filter(|a| a.pass >= Some(2)).count();
    if mean < 1.8 {
        let poor: Vec<&Act> = rated.iter().copied().filter(|a| a.pass <= Some(1)).collect();
        found.add(
            Action::Reception,
            n as u32,
            (1.8 - mean) * n as f32,
            "Get more passes to the setter",
            format!("Average pass {mean:.1} out of 3 from {n}; {} were good enough to run an attack (2 or 3).", percent(good, n)),
            "Feet first, platform early, face the target. A partner serves from across the net: count the 2s and 3s out of 10.",
            &poor,
        );
    }
    let lost = graded(&rated, Grade::Error);
    if lost.len() >= 2 && share(lost.len(), n) >= 0.12 {
        found.add(
            Action::Reception,
            n as u32,
            lost.len() as f32,
            "Cut down the aces",
            format!("{} of {n} receptions lost the point straight away.", lost.len()),
            "Call the ball before it crosses the net. Practise serve-receive at the seams, moving your feet before your arms.",
            &lost,
        );
    }
    let over = graded(&rated, Grade::Over);
    if over.len() >= 2 && share(over.len(), n) >= 0.15 {
        found.add(
            Action::Reception,
            n as u32,
            over.len() as f32 * 0.7,
            "Keep the pass on your side",
            format!("{} of {n} passes went straight back over.", over.len()),
            "Angle the platform back towards your setter and aim 1 to 2 m off the net.",
            &over,
        );
    }
}

fn setting(found: &mut Found, sets: &[&Act], by_rally: &[Vec<&Act>]) {
    let errors = graded(sets, Grade::Error);
    if sets.len() >= ENOUGH as usize && errors.len() >= 2 && share(errors.len(), sets.len()) >= 0.1 {
        found.add(
            Action::Set,
            sets.len() as u32,
            errors.len() as f32,
            "Cleaner contact when setting",
            format!("{} of {} sets lost the point.", errors.len(), sets.len()),
            "Wall sets, 50 clean contacts. Get your feet under the ball before your hands go up.",
            &errors,
        );
    }
    let followed: Vec<&Act> = sets
        .iter()
        .filter_map(|s| {
            let next = by_rally[s.rally as usize].get(s.n as usize + 1)?;
            (next.team == s.team && next.action == Action::Attack).then_some(*next)
        })
        .collect();
    let n = followed.len();
    if n < ENOUGH as usize + 1 {
        return;
    }
    let kills = graded(&followed, Grade::Perfect).len();
    let mut lost = graded(&followed, Grade::Error);
    lost.extend(graded(&followed, Grade::Over));
    let efficiency = (kills as f32 - lost.len() as f32) / n as f32;
    if efficiency < 0.1 {
        found.add(
            Action::Set,
            n as u32,
            (0.2 - efficiency) * n as f32,
            "Give your hitters a better ball",
            format!("After these sets the attack efficiency was {efficiency:+.2} ({kills} {} and {} lost, from {n}).", if kills == 1 { "kill" } else { "kills" }, lost.len()),
            "Set to one spot every time: the same height, half a metre to a metre off the net. Practise from good and poor passes.",
            &lost,
        );
    }
    let mut to: BTreeMap<u32, Vec<&Act>> = BTreeMap::new();
    for attack in followed.iter().filter(|a| a.player != 0) {
        to.entry(attack.player).or_default().push(attack);
    }
    let known: usize = to.values().map(Vec::len).sum();
    let Some((&most, acts)) = to.iter().max_by_key(|(_, a)| a.len()) else {
        return;
    };
    if known >= 8 && share(acts.len(), known) >= 0.5 && to.len() > 1 {
        let name = found
            .record
            .members
            .iter()
            .find(|m| m.key == most)
            .map_or("one hitter", |m| m.name.as_str())
            .to_string();
        found.add(
            Action::Set,
            known as u32,
            (share(acts.len(), known) - 0.4) * known as f32,
            "Spread the sets around",
            format!("{} of sets went to {name} ({} of {known}).", percent(acts.len(), known), acts.len()),
            "Pick two options before each rally; practise back sets and quick sets so blockers can't wait for one hitter.",
            acts,
        );
    }
}

fn attacking(found: &mut Found, attacks: &[&Act]) {
    let n = attacks.len();
    if n < ENOUGH as usize + 1 {
        return;
    }
    let kills = graded(attacks, Grade::Perfect).len();
    let errors = graded(attacks, Grade::Error);
    let blocked = graded(attacks, Grade::Over);
    if errors.len() >= 2 && share(errors.len(), n) >= 0.2 {
        found.add(
            Action::Attack,
            n as u32,
            errors.len() as f32,
            "Keep your attack in",
            format!("{} of {n} attacks were out or in the net.", errors.len()),
            "From sets off the net, hit high and deep with topspin. Land 10 in a row before adding power.",
            &errors,
        );
    }
    if blocked.len() >= 2 && share(blocked.len(), n) >= 0.15 {
        found.add(
            Action::Attack,
            n as u32,
            blocked.len() as f32,
            "Find a way past the block",
            format!("{} of {n} attacks were blocked back.", blocked.len()),
            "Practise line, sharp cross and off-the-block shots; watch the blocker's hands on your approach.",
            &blocked,
        );
    }
    if n >= 6 && share(kills, n) < 0.25 && share(errors.len(), n) < 0.2 && share(blocked.len(), n) < 0.15 {
        found.add(
            Action::Attack,
            n as u32,
            (0.3 - share(kills, n)) * n as f32,
            "Hit with more intent",
            format!("{kills} {} from {n} attacks: few were lost, but few scored.", if kills == 1 { "kill" } else { "kills" }),
            "Full approach every time and contact at full reach; aim for the corners and deep seams.",
            attacks,
        );
    }
    let mut landed: [Vec<&Act>; 3] = Default::default();
    for &a in attacks {
        if let Some(t) = third(a) {
            landed[t].push(a);
        }
    }
    let known: usize = landed.iter().map(Vec::len).sum();
    if known >= 6
        && let Some((side, acts)) = landed.iter().enumerate().max_by_key(|(_, a)| a.len())
        && share(acts.len(), known) >= 0.65
    {
        let side = ["left", "middle", "right"][side];
        found.add(
            Action::Attack,
            known as u32,
            (share(acts.len(), known) - 0.5) * known as f32,
            "Mix up where you hit",
            format!("{} of {known} attacks with a known landing went to the {side} third.", acts.len()),
            "Call the target before the set (line, cross or deep middle) and practise hitting it.",
            acts,
        );
    }
    let poor: Vec<&Act> = attacks.iter().copied().filter(|a| a.pass.is_some_and(|p| p <= 1)).collect();
    let m = poor.len();
    if m >= ENOUGH as usize {
        let k = graded(&poor, Grade::Perfect).len();
        let l = graded(&poor, Grade::Error).len() + graded(&poor, Grade::Over).len();
        if l > k {
            found.add(
                Action::Attack,
                m as u32,
                (l - k) as f32 * 0.8,
                "Have a plan for poor passes",
                format!("After poor passes, attacks scored {k} and lost {l} of {m}."),
                "Practise high balls off the net: aim deep to the corners or off the block rather than swinging flat.",
                &poor,
            );
        }
    }
}

fn blocking(found: &mut Found, blocks: &[&Act]) {
    let n = blocks.len();
    let points = graded(blocks, Grade::Perfect).len();
    let errors = graded(blocks, Grade::Error);
    if n >= ENOUGH as usize && errors.len() > points {
        found.add(
            Action::Block,
            n as u32,
            (errors.len() - points) as f32,
            "Press over the net, don't swing",
            format!("{} of {n} block touches lost the point and {points} scored.", errors.len()),
            "Hands over the net, thumbs up, still at the top. Jump just after the hitter does.",
            &errors,
        );
    }
}

fn digging(found: &mut Found, digs: &[&Act]) {
    let judged: Vec<&Act> = digs.iter().copied().filter(|a| a.grade.is_some()).collect();
    let n = judged.len();
    let lost = graded(&judged, Grade::Error);
    if n >= ENOUGH as usize && share(n - lost.len(), n) < 0.6 {
        found.add(
            Action::Dig,
            n as u32,
            lost.len() as f32 * 0.8,
            "Get lower and read the hitter",
            format!("{} of {n} digs weren't kept in play.", lost.len()),
            "Be still and low as they hit. A coach hits from a box: platform out early, dig high to the middle of your court.",
            &lost,
        );
    }
}

/// The tips for the touches picked out, those with most at stake first.
pub fn tips(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Vec<Tip> {
    let by_rally = record.by_rally();
    let of = |action: Action| -> Vec<&Act> {
        record
            .acts
            .iter()
            .filter(|a| a.action == action && mine(a))
            .collect()
    };
    let mut found = Found {
        record,
        out: Vec::new(),
    };
    serving(&mut found, &of(Action::Serve), &by_rally);
    receiving(&mut found, &of(Action::Reception));
    setting(&mut found, &of(Action::Set), &by_rally);
    attacking(&mut found, &of(Action::Attack));
    blocking(&mut found, &of(Action::Block));
    digging(&mut found, &of(Action::Dig));
    let mut out = found.out;
    out.sort_by(|a, b| b.points.total_cmp(&a.points));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::grade;
    use crate::acts::tests::{act, rally};

    #[test]
    fn missed_serves_and_blocked_attacks_are_each_given_a_tip() {
        // Player 1 serves five times and misses three; player 2 attacks five
        // times and is blocked twice.
        let mut record = Record::default();
        for n in 0..5u32 {
            let lost = n < 3;
            record.rallies.push(rally(n, 1, if lost { 2 } else { 1 }, 1));
            record.acts.push(act(n, 0, 1, 1, Action::Serve));
        }
        for n in 5..10u32 {
            let blocked = n < 7;
            record.rallies.push(rally(n, 1, if blocked { 1 } else { 2 }, 2));
            record.acts.push(act(n, 0, 2, 2, Action::Attack));
            record.acts.push(act(n, 1, 1, 1, if blocked { Action::Block } else { Action::Dig }));
        }
        grade(&mut record);
        let serve: Vec<Tip> = tips(&record, &|a| a.player == 1);
        assert!(serve.iter().any(|t| t.title == "Get more serves in" && t.clips.len() == 3), "{serve:?}");
        let attack = tips(&record, &|a| a.player == 2);
        assert!(attack.iter().any(|t| t.title == "Find a way past the block"), "{attack:?}");
        assert!(tips(&record, &|a| a.player == 9).is_empty());
    }
}
