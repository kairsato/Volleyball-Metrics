//! Working out who is who in an analysed video, from what was saved about it.
//! The video isn't read again, so this takes seconds and can be run whenever the
//! court or the user's names change.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use vball_geometry::Camera;
use vball_geometry::entry::{CourtEntry, fit};
use vball_identity::{Example, Person, Settings, Sighting, Who, identify as name_everyone};
use vball_store::{Library, Note, State};

/// What is saved beside the answers for each sighting.
#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Summary {
    pub people: Vec<Person>,
}

/// The sightings of a video, and where each one is stored.
pub struct Sightings {
    pub all: Vec<Sighting>,
    /// Each segment's number and how many people rows it has.
    segments: Vec<(u32, usize)>,
}

pub fn sightings(library: &Library, id: i64) -> Result<Sightings> {
    let mut out = Sightings {
        all: Vec::new(),
        segments: Vec::new(),
    };
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        out.segments.push((segment.n, tracks.people.len()));
        for p in &tracks.people {
            let t_ms = *tracks
                .times_ms
                .get(p.frame as usize)
                .context("a box in a picture that doesn't exist")?;
            out.all.push(Sighting {
                t_ms,
                bbox: [p.x1, p.y1, p.x2, p.y2],
                look: p.look,
            });
        }
    }
    Ok(out)
}

/// The camera for a video, if its court has been confirmed.
pub fn camera(library: &Library, id: i64) -> Result<Option<Camera>> {
    let Some(text) = library.court(id)? else {
        return Ok(None);
    };
    let entry: CourtEntry = serde_json::from_str(&text).context("the saved court is unreadable")?;
    if !entry.confirmed {
        return Ok(None);
    }
    let video = library.get(id)?.video;
    let (camera, _) = fit(&entry, video.width as f64, video.height as f64)?;
    Ok(Some(camera.camera))
}

/// Whether a video is part way through being analysed, its tracks still being
/// added to. Anything worked out from them then would be out of date with the
/// next segment.
pub(crate) fn unfinished(library: &Library, id: i64) -> Result<bool> {
    Ok(library.get(id)?.job.state == State::Running && library.identity_version(id) == 0)
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let inter =
        (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let union = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

/// Who holds most of the places a note was made about.
pub fn person_at(sightings: &[Sighting], who: &[Who], anchors: &[Example]) -> Option<u16> {
    let mut votes: BTreeMap<u16, u32> = BTreeMap::new();
    for anchor in anchors {
        let from = sightings.partition_point(|s| s.t_ms < anchor.t_ms);
        let found = sightings[from..]
            .iter()
            .take_while(|s| s.t_ms == anchor.t_ms)
            .enumerate()
            .map(|(k, s)| (iou(s.bbox, anchor.bbox), from + k))
            .filter(|&(overlap, _)| overlap > 0.5)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = found
            && who[i].person > 0
        {
            *votes.entry(who[i].person).or_default() += 1;
        }
    }
    votes.into_iter().max_by_key(|&(_, n)| n).map(|(p, _)| p)
}

/// Applies what the user has said: names, who isn't playing, and that two people
/// given the same name are one.
fn apply(
    notes: &[Note],
    sightings: &[Sighting],
    who: &mut [Who],
    people: &mut Vec<Person>,
) -> Result<()> {
    for note in notes {
        let anchors: Vec<Example> = serde_json::from_str(&note.anchors)?;
        let Some(id) = person_at(sightings, who, &anchors) else {
            continue;
        };
        let Some(at) = people.iter().position(|p| p.id == id) else {
            continue;
        };
        if let Some(playing) = note.player {
            people[at].player = playing;
            if !playing {
                people[at].team = 0;
            }
        }
        if let Some(team @ 1..=2) = note.team {
            people[at].player = true;
            people[at].team = team;
        }
        let Some(name) = note
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        let same = people.iter().position(|p| {
            p.id != id
                && p.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
        });
        match same {
            None => people[at].name = Some(name.to_string()),
            Some(other) => {
                let gone = people[at].clone();
                let kept = &mut people[other];
                let total = (kept.seconds + gone.seconds).max(0.001);
                kept.on_court =
                    (kept.on_court * kept.seconds + gone.on_court * gone.seconds) / total;
                kept.seconds = total;
                kept.player |= gone.player;
                if kept.team == 0 {
                    kept.team = gone.team;
                }
                kept.examples.truncate(2);
                kept.examples.extend(gone.examples.iter().take(2));
                let into = kept.id;
                for w in who.iter_mut().filter(|w| w.person == gone.id) {
                    w.person = into;
                }
                people.remove(at);
            }
        }
    }
    Ok(())
}

/// What was last worked out about a video, if anything.
/// Who is who in the version in use: the analysis, or a file that was brought in.
pub fn active_summary(library: &Library, id: i64) -> Result<Option<Summary>> {
    Ok(match crate::versions::active(library, id)? {
        Some(x) => Some(crate::versions::summary_of(&x)),
        None => summary(library, id)?,
    })
}

pub fn summary(library: &Library, id: i64) -> Result<Option<Summary>> {
    Ok(library
        .identity(id)?
        .map(|text| serde_json::from_str(&text))
        .transpose()?)
}

/// Places to remember a person by, spread through the video.
fn anchors(sightings: &[Sighting], who: &[Who], person: u16) -> Vec<Example> {
    let mine: Vec<usize> = (0..who.len())
        .filter(|&i| who[i].person == person && who[i].sure >= 50)
        .collect();
    let step = mine.len().div_ceil(40).max(1);
    mine.iter()
        .step_by(step)
        .map(|&i| Example {
            t_ms: sightings[i].t_ms,
            bbox: sightings[i].bbox,
        })
        .collect()
}

/// Records what the user says about one person: what they are called, whether
/// they are playing and for which team. Giving two people the same name makes them
/// one. Saying none of these takes back what was said before, and works everyone
/// out afresh.
pub fn say_about(
    library: &mut Library,
    id: i64,
    person: u16,
    name: Option<&str>,
    playing: Option<bool>,
    team: Option<u8>,
) -> Result<()> {
    let found = sightings(library, id)?;
    let Some(mut saved) = summary(library, id)? else {
        return Ok(());
    };
    let mut who = Vec::with_capacity(found.all.len());
    for &(n, rows) in &found.segments {
        let part = library.identity_segment(id, n)?;
        anyhow::ensure!(
            part.len() == rows,
            "the saved identities don't match the tracks"
        );
        who.extend(part.into_iter().map(|(person, sure)| Who { person, sure }));
    }
    // Earlier statements about this person are replaced.
    let mut replaced = Vec::new();
    let mut kept_name = None;
    let mut kept_playing = None;
    let mut kept_team = None;
    for note in library.notes(id)? {
        let at: Vec<Example> = serde_json::from_str(&note.anchors)?;
        if person_at(&found.all, &who, &at) == Some(person) {
            replaced.push(note.id);
            kept_name = note.name.or(kept_name);
            kept_playing = note.player.or(kept_playing);
            kept_team = note.team.or(kept_team);
        }
    }
    let name = name.map(str::trim);
    if name == Some("") || (name.is_none() && playing.is_none() && team.is_none()) {
        // Clearing a name leaves the team someone was moved to.
        let moved = kept_team.filter(|_| name == Some(""));
        let remember = serde_json::to_string(&anchors(&found.all, &who, person))?;
        library.save_note(id, &replaced, None, None, moved, &remember)?;
        identify(library, id)?;
        return Ok(());
    }
    let name = name.map(str::to_string).or(kept_name);
    let playing = playing.or(kept_playing);
    // Someone who isn't playing is on no team.
    let team = team.or(kept_team).filter(|_| playing != Some(false));
    let remember = serde_json::to_string(&anchors(&found.all, &who, person))?;
    library.save_note(id, &replaced, name.as_deref(), playing, team, &remember)?;
    let note = Note {
        id: 0,
        name,
        player: playing,
        team,
        anchors: remember,
    };
    apply(&[note], &found.all, &mut who, &mut saved.people)?;
    save(library, id, &found, &who, &saved)
}

fn save(
    library: &Library,
    id: i64,
    found: &Sightings,
    who: &[Who],
    summary: &Summary,
) -> Result<()> {
    library.save_identity(id, &by_segment(found, who), &serde_json::to_string(summary)?)
}

/// Takes a name back from anyone on one side of a video, without working the
/// others out again, and wipes what was saved of how they look.
pub fn forget_name(library: &mut Library, id: i64, side: u8, name: &str) -> Result<()> {
    let Some(mut saved) = summary(library, id)? else {
        return Ok(());
    };
    let gone: Vec<u16> = saved
        .people
        .iter()
        .filter(|p| {
            p.team == side
                && p.name
                    .as_deref()
                    .is_some_and(|n| n.to_lowercase() == name.to_lowercase())
        })
        .map(|p| p.id)
        .collect();
    if gone.is_empty() {
        return Ok(());
    }
    // While it is still known which numbers were theirs.
    crate::recognise::forget(library, id, &gone)?;
    let found = sightings(library, id)?;
    let mut who = Vec::with_capacity(found.all.len());
    for &(n, rows) in &found.segments {
        let part = library.identity_segment(id, n)?;
        anyhow::ensure!(
            part.len() == rows,
            "the saved identities don't match the tracks"
        );
        let theirs: Vec<usize> = (0..rows).filter(|&i| gone.contains(&part[i].0)).collect();
        library.blank_looks(id, n, &theirs)?;
        who.extend(part.into_iter().map(|(person, sure)| Who { person, sure }));
    }
    let theirs: Vec<_> = library
        .notes(id)?
        .into_iter()
        .filter(|note| {
            note.name
                .as_deref()
                .is_some_and(|n| n.to_lowercase() == name.to_lowercase())
        })
        .collect();
    let mine: Vec<i64> = theirs.iter().map(|note| note.id).collect();
    library.save_note(id, &mine, None, None, None, "[]")?;
    // The name goes; which team someone was moved to isn't part of it.
    for note in theirs.iter().filter(|note| note.team.is_some()) {
        library.save_note(id, &[], None, note.player, note.team, &note.anchors)?;
    }
    for person in saved.people.iter_mut().filter(|p| gone.contains(&p.id)) {
        person.name = None;
    }
    save(library, id, &found, &who, &saved)
}

/// Who is who with nothing the user has said applied, and the person each row
/// of each segment was taken to be. Nothing is saved.
pub(crate) fn unnamed(library: &Library, id: i64) -> Result<Option<(Summary, BySegment)>> {
    let Some(camera) = camera(library, id)? else {
        return Ok(None);
    };
    let found = sightings(library, id)?;
    if found.all.iter().all(|s| s.look.iter().all(|&v| v == 0)) {
        return Ok(None);
    }
    let answer = name_everyone(&found.all, &camera, Settings::default());
    let who = by_segment(&found, &answer.who);
    Ok(Some((Summary { people: answer.people }, who)))
}

/// Each segment's number, and who each of its rows is and how sure that is.
pub(crate) type BySegment = Vec<(u32, Vec<(u16, u8)>)>;

fn by_segment(found: &Sightings, who: &[Who]) -> BySegment {
    let mut at = 0;
    found
        .segments
        .iter()
        .map(|&(n, rows)| {
            let part = who[at..at + rows].iter().map(|w| (w.person, w.sure)).collect();
            at += rows;
            (n, part)
        })
        .collect()
}

/// The person, as saved, seen at these places.
pub(crate) fn saved_person_at(library: &Library, id: i64, anchors: &[Example]) -> Result<Option<u16>> {
    let (found, who) = saved_sightings(library, id)?;
    Ok(person_at(&found.all, &who, anchors))
}

/// Places to find a person by again, however they are numbered then.
pub(crate) fn places_of(library: &Library, id: i64, person: u16) -> Result<Vec<Example>> {
    let (found, who) = saved_sightings(library, id)?;
    Ok(anchors(&found.all, &who, person))
}

fn saved_sightings(library: &Library, id: i64) -> Result<(Sightings, Vec<Who>)> {
    let found = sightings(library, id)?;
    let mut who = Vec::with_capacity(found.all.len());
    for &(n, _) in &found.segments {
        who.extend(library.identity_segment(id, n)?.into_iter().map(|(person, sure)| Who { person, sure }));
    }
    anyhow::ensure!(who.len() == found.all.len(), "the saved identities don't match the tracks");
    Ok((found, who))
}

/// Names everyone in a video and saves the result. `None` if the court hasn't
/// been confirmed yet, which this needs.
pub fn identify(library: &mut Library, id: i64) -> Result<Option<Summary>> {
    let Some(camera) = camera(library, id)? else {
        return Ok(None);
    };
    let found = sightings(library, id)?;
    // Analysed by an earlier version, which didn't save what people look like.
    if found.all.iter().all(|s| s.look.iter().all(|&v| v == 0)) {
        return Ok(None);
    }
    let mut answer = name_everyone(&found.all, &camera, Settings::default());
    apply(
        &library.notes(id)?,
        &found.all,
        &mut answer.who,
        &mut answer.people,
    )?;
    let summary = Summary {
        people: answer.people,
    };
    save(library, id, &found, &answer.who, &summary)?;
    Ok(Some(summary))
}
