//! The user's changes to a version other than the analysis done here. The version
//! itself is never touched: the changes are kept apart and laid over it, so that
//! it can still be read as it was given. (Changes to the analysis are kept with
//! it, as before: its corrections, its identity notes and its court.)

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vball_events::game::Edit;
use vball_events::touch::Action;
use vball_geometry::Camera;
use vball_geometry::entry::{CourtEntry, fit};
use vball_identity::Example;

use crate::external::{ActionRow, CameraRow, Court, External, Picture, RallyRow, Source, mirrored};

/// How near in time a box has to be to count as the same sighting.
const NEAR_MS: i64 = 250;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(crate) enum What {
    /// A correction to a rally or a touch.
    Match(Edit),
    /// What someone is called, whether they play and for which team. Who is meant
    /// is kept as places they were seen, so that it holds however they are
    /// numbered.
    Person {
        anchors: Vec<Example>,
        name: Option<String>,
        playing: Option<bool>,
        #[serde(default)]
        team: Option<u8>,
    },
    Court(CourtEntry),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(crate) struct Change {
    pub made_ms: i64,
    pub what: What,
}

/// The changes made to one step while it was read from one version.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub(crate) struct Layer {
    pub step: String,
    pub base: String,
    pub changes: Vec<Change>,
}

impl Layer {
    /// How many changes it makes. A court that was never confirmed makes none.
    pub fn count(&self) -> usize {
        if self.step == "court" {
            usize::from(self.court().is_some())
        } else {
            self.changes.len()
        }
    }

    /// The court as last confirmed.
    pub fn court(&self) -> Option<&CourtEntry> {
        self.changes.iter().rev().find_map(|c| match &c.what {
            What::Court(entry) if entry.confirmed => Some(entry),
            _ => None,
        })
    }

    /// The court as last placed, confirmed or not.
    pub fn draft(&self) -> Option<&CourtEntry> {
        self.changes.iter().rev().find_map(|c| match &c.what {
            What::Court(entry) => Some(entry),
            _ => None,
        })
    }
}

fn shared(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let both = w * h;
    both / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - both).max(1e-6)
}

/// Who stands in `bbox` at `t_ms`, give or take `near` milliseconds.
fn standing(x: &External, t_ms: i64, bbox: [f32; 4], near: i64) -> Option<u32> {
    let from = x.players.partition_point(|p| p.t_ms < t_ms - near);
    x.players[from..]
        .iter()
        .take_while(|p| p.t_ms <= t_ms + near)
        .filter_map(|p| Some((shared(p.bbox?, bbox), p.id?)))
        .filter(|&(overlap, _)| overlap > 0.5)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

/// Places to remember a person by, spread through the video.
pub(crate) fn anchors(x: &External, person: u32) -> Vec<Example> {
    let mine: Vec<Example> = x
        .players
        .iter()
        .filter(|p| p.id == Some(person))
        .filter_map(|p| Some(Example { t_ms: p.t_ms, bbox: p.bbox? }))
        .collect();
    let step = mine.len().div_ceil(40).max(1);
    mine.into_iter().step_by(step).collect()
}

/// Whoever most of the places were seen with.
pub(crate) fn person_at(x: &External, anchors: &[Example]) -> Option<u32> {
    let mut votes: BTreeMap<u32, u32> = BTreeMap::new();
    for a in anchors {
        if let Some(id) = standing(x, a.t_ms, a.bbox, 100) {
            *votes.entry(id).or_default() += 1;
        }
    }
    votes.into_iter().max_by_key(|&(_, n)| n).map(|(id, _)| id)
}

/// The team that stands in the same half as someone, for one said to be playing
/// with no team given.
fn team_beside(x: &External, person: u32) -> u8 {
    let team_of: BTreeMap<u32, u8> = x.people.iter().filter_map(|p| Some((p.id, p.team?))).collect();
    let mut votes = [0u32; 2];
    let theirs = x.players.iter().filter(|p| p.id == Some(person));
    for p in theirs.step_by(10) {
        let Some(at) = p.at_m else { continue };
        let from = x.players.partition_point(|o| o.t_ms < p.t_ms);
        for other in x.players[from..].iter().take_while(|o| o.t_ms == p.t_ms) {
            if let (Some(team @ 1..=2), Some(there)) = (other.id.and_then(|i| team_of.get(&i).copied()), other.at_m)
                && (there[1] < 9.0) == (at[1] < 9.0)
            {
                votes[usize::from(team - 1)] += 1;
            }
        }
    }
    if votes[1] > votes[0] { 2 } else { 1 }
}

fn say_about(x: &mut External, anchors: &[Example], name: Option<&str>, playing: Option<bool>, team: Option<u8>) {
    let Some(id) = person_at(x, anchors) else { return };
    let Some(at) = x.people.iter().position(|p| p.id == id) else { return };
    match playing {
        Some(false) => x.people[at].team = None,
        Some(true) if x.people[at].team.is_none() => x.people[at].team = Some(team_beside(x, id)),
        _ => {}
    }
    if let Some(team @ 1..=2) = team {
        x.people[at].team = Some(team);
    }
    x.people[at].source = Some(Source::Manual);
    x.people[at].confidence = None;
    let Some(name) = name.map(str::trim) else { return };
    // A name cleared: the version had one that was wrong.
    if name.is_empty() {
        x.people[at].name = None;
        return;
    }
    let same = x
        .people
        .iter()
        .find(|p| p.id != id && p.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .map(|p| p.id);
    // Two people given one name are one person.
    let Some(kept) = same else {
        x.people[at].name = Some(name.to_string());
        return;
    };
    let gone = x.people.remove(at);
    if let Some(p) = x.people.iter_mut().find(|p| p.id == kept) {
        p.team = p.team.or(gone.team);
    }
    for p in x.players.iter_mut().filter(|p| p.id == Some(id)) {
        p.id = Some(kept);
    }
    for a in x.actions.iter_mut().filter(|a| a.player == Some(id)) {
        a.player = Some(kept);
    }
}

fn overlaps(a: (i64, i64), b: (i64, i64)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

fn correct(x: &mut External, edit: &Edit) {
    // Whoever now stands where the chosen player stood, or else the number given.
    let chosen = |x: &External, t_ms: i64, spot: Option<[f32; 4]>, person: u16| {
        spot.and_then(|s| standing(x, t_ms, s, NEAR_MS))
            .or((person != 0).then_some(u32::from(person)))
    };
    match *edit {
        Edit::Rally { at_ms, served, won, void, why } => {
            let Some(r) = x.rallies.iter_mut().find(|r| (r.from_ms..r.to_ms).contains(&at_ms)) else {
                return;
            };
            r.served = served.or(r.served);
            r.won = won.or(r.won);
            r.why = why.or(r.why);
            // A word on the reason alone doesn't vouch for the winner.
            if served.is_some() || won.is_some() || void.is_some() {
                r.source = Some(Source::Manual);
                r.confidence = Some(1.0);
                r.sure = None;
            }
            let from = r.from_ms;
            if let Some(void) = void {
                x.voided.retain(|&v| v != from);
                if void {
                    x.voided.push(from);
                }
            }
        }
        Edit::Span { from_ms, to_ms } if to_ms > from_ms => {
            x.rallies.retain(|r| !overlaps((r.from_ms, r.to_ms), (from_ms, to_ms)));
            // Or one starting where a rally struck out did would be struck out too.
            x.voided.retain(|v| x.rallies.iter().any(|r| r.from_ms == *v));
            let at = x.rallies.partition_point(|r| r.from_ms < from_ms);
            x.rallies.insert(
                at,
                RallyRow {
                    from_ms,
                    to_ms,
                    served: None,
                    won: None,
                    confidence: Some(1.0),
                    source: Some(Source::Manual),
                    why: None,
                    sure: None,
                },
            );
        }
        Edit::Span { .. } => {}
        // Another version is as it was made: what isn't the match is struck out.
        Edit::Period { from_ms, to_ms, counts } => {
            let within: Vec<i64> = x
                .rallies
                .iter()
                .filter(|r| (from_ms..to_ms).contains(&((r.from_ms + r.to_ms) / 2)))
                .map(|r| r.from_ms)
                .collect();
            x.voided.retain(|v| !within.contains(v));
            if !counts {
                x.voided.extend(within);
            }
        }
        Edit::Touch { at_ms, person, action, gone, spot } => {
            let Some(i) = x.actions.iter().position(|a| a.t_ms == at_ms) else { return };
            if gone == Some(true) {
                x.actions.remove(i);
                return;
            }
            let player = person.map(|p| chosen(x, at_ms, spot, p));
            let a = &mut x.actions[i];
            if let Some(player) = player {
                a.player = player;
            }
            if let Some(action) = action {
                a.set(action);
            }
            a.confidence = Some(1.0);
            a.source = Some(Source::Manual);
        }
        Edit::NewTouch { t_ms, person, action, spot } => {
            let player = chosen(x, t_ms, spot, person);
            let at = x.actions.partition_point(|a| a.t_ms < t_ms);
            x.actions.insert(
                at,
                ActionRow {
                    t_ms,
                    action: action.into(),
                    player,
                    confidence: Some(1.0),
                    source: Some(Source::Manual),
                    free: action == Action::FreeBall,
                },
            );
        }
    }
}

/// A confirmed court in the format's terms, and the camera it gives.
fn court_of(entry: &CourtEntry, width: u32, height: u32) -> Option<(Court, Camera)> {
    let (found, swapped) = fit(entry, f64::from(width), f64::from(height)).ok()?;
    let camera = Camera { k1: 0.0, ..found.camera };
    let court = Court {
        // Named for the camera's world, as an export names them.
        points: entry
            .points
            .iter()
            .map(|(name, at)| (if swapped { mirrored(name) } else { name.clone() }, *at))
            .collect(),
        net_height_m: Some(entry.net_height),
        camera: Some(CameraRow {
            rotation: camera.rotation,
            translation: camera.translation,
            focal_px: camera.focal_px,
        }),
    };
    Some((court, camera))
}

/// Puts the court the user confirmed in place of the version's, and everyone
/// where it says their feet are.
fn place_court(x: &mut External, entry: &CourtEntry, width: u32, height: u32) {
    let Some((court, camera)) = court_of(entry, width, height) else { return };
    x.court = Some(court);
    x.picture = Some(Picture { width, height, fps: None });
    for p in &mut x.players {
        let Some(b) = p.bbox else { continue };
        let foot = [
            f64::from(b[0] + b[2]) / 2.0 * camera.width,
            f64::from(b[3]) * camera.height,
        ];
        p.at_m = camera.floor_point(foot).map(|[x, y]| [x as f32, y as f32]);
    }
}

/// Lays one layer's changes over a version, for a picture of the size given.
pub(crate) fn apply(x: &mut External, layer: &Layer, width: u32, height: u32) {
    if layer.step == "court" {
        if let Some(entry) = layer.court() {
            place_court(x, entry, width, height);
        }
        return;
    }
    for change in &layer.changes {
        match &change.what {
            What::Match(edit) => correct(x, edit),
            What::Person { anchors, name, playing, team } => say_about(x, anchors, name.as_deref(), *playing, *team),
            What::Court(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::external::{Move, PersonRow, PlayerRow};

    const LEFT: [f32; 4] = [0.1, 0.4, 0.2, 0.8];
    const RIGHT: [f32; 4] = [0.7, 0.4, 0.8, 0.8];

    fn person(id: u32, name: Option<&str>, team: Option<u8>) -> PersonRow {
        PersonRow { id, name: name.map(Into::into), team, confidence: None, source: None }
    }

    fn file() -> External {
        let mut x = External {
            people: vec![person(1, Some("Ana"), Some(1)), person(2, None, None)],
            rallies: vec![RallyRow {
                from_ms: 0,
                to_ms: 5000,
                served: Some(1),
                won: Some(1),
                confidence: Some(0.5),
                source: None,
                why: None,
                sure: None,
            }],
            actions: vec![ActionRow { t_ms: 1000, action: Move::Serve, player: Some(1), confidence: None, source: None, free: false }],
            ..Default::default()
        };
        for t in (0..5000).step_by(100) {
            for (id, bbox, at) in [(1, LEFT, [4.5, 3.0]), (2, RIGHT, [3.0, 4.0])] {
                x.players.push(PlayerRow {
                    t_ms: t,
                    id: Some(id),
                    bbox: Some(bbox),
                    at_m: Some(at),
                    keypoints: None,
                    keypoints_m: None,
                });
            }
        }
        x
    }

    fn layer(step: &str, what: Vec<What>) -> Layer {
        let changes = what.into_iter().map(|what| Change { made_ms: 0, what }).collect();
        Layer { step: step.into(), base: "import-1".into(), changes }
    }

    #[test]
    fn a_rally_can_be_given_another_winner_or_struck_out_and_put_back() {
        let mut x = file();
        let said = |won, void| What::Match(Edit::Rally { at_ms: 100, served: None, won, void, why: None });
        apply(&mut x, &layer("rallies", vec![said(Some(2), Some(true))]), 1920, 1080);
        assert_eq!((x.rallies[0].won, x.rallies[0].source), (Some(2), Some(Source::Manual)));
        assert_eq!(x.voided, [0]);
        apply(&mut x, &layer("rallies", vec![said(None, Some(false))]), 1920, 1080);
        assert!(x.voided.is_empty());
        // A rally marked in the place of one struck out counts.
        let marked = What::Match(Edit::Span { from_ms: 0, to_ms: 3000 });
        apply(&mut x, &layer("rallies", vec![said(None, Some(true)), marked]), 1920, 1080);
        assert_eq!((x.rallies[0].from_ms, x.rallies[0].to_ms), (0, 3000));
        assert!(x.voided.is_empty());
    }

    #[test]
    fn touches_are_changed_added_and_removed() {
        let mut x = file();
        let changes = vec![
            What::Match(Edit::Touch { at_ms: 1000, person: Some(9), action: Some(Action::Attack), gone: None, spot: Some(RIGHT) }),
            What::Match(Edit::NewTouch { t_ms: 500, person: 1, action: Action::Dig, spot: None }),
        ];
        apply(&mut x, &layer("actions", changes), 1920, 1080);
        // The place chosen wins over the number, which may have changed since.
        assert_eq!((x.actions[1].player, x.actions[1].action), (Some(2), Move::from(Action::Attack)));
        assert_eq!((x.actions[0].t_ms, x.actions[0].player), (500, Some(1)));
        // A free ball stays one, though a file has no word for it, until it is said to be something else.
        for action in [Action::FreeBall, Action::Attack] {
            let said = What::Match(Edit::Touch { at_ms: 1000, person: None, action: Some(action), gone: None, spot: None });
            apply(&mut x, &layer("actions", vec![said]), 1920, 1080);
            assert_eq!(x.actions[1].done(), action);
        }
        let gone = What::Match(Edit::Touch { at_ms: 500, person: None, action: None, gone: Some(true), spot: None });
        apply(&mut x, &layer("actions", vec![gone]), 1920, 1080);
        assert_eq!(x.actions.len(), 1);
    }

    #[test]
    fn a_person_is_named_found_a_team_and_merged_by_name() {
        let mut x = file();
        let at = anchors(&x, 2);
        let said = What::Person { anchors: at.clone(), name: Some("Ben".into()), playing: Some(true), team: None };
        apply(&mut x, &layer("people", vec![said]), 1920, 1080);
        assert_eq!((x.people[1].name.as_deref(), x.people[1].team), (Some("Ben"), Some(1)));
        let moved = What::Person { anchors: at.clone(), name: None, playing: Some(true), team: Some(2) };
        apply(&mut x, &layer("people", vec![moved]), 1920, 1080);
        assert_eq!((x.people[1].name.as_deref(), x.people[1].team), (Some("Ben"), Some(2)));
        let same = What::Person { anchors: at, name: Some("ana".into()), playing: None, team: None };
        apply(&mut x, &layer("people", vec![same]), 1920, 1080);
        assert_eq!(x.people.len(), 1);
        assert!(x.players.iter().all(|p| p.id == Some(1)));
    }
}
