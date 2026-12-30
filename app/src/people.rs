//! The court screen and the people in a match.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{Manager, State as Shared};
use ts_rs::TS;
use vball_analyser::events;
use vball_analyser::group;
use vball_analyser::identify::{active_summary, identify};
use vball_analyser::versions;
use vball_core::court;
use vball_geometry::auto::Sureness;
use vball_geometry::entry::{CourtEntry, describe, mark};
use vball_identity::Person;
use vball_store::{Library, State};

use crate::{App, Reply, lock, say};

#[derive(Serialize, TS)]
pub struct People {
    people: Vec<Person>,
    /// Whether the court of this video has been confirmed.
    court: bool,
    finding: bool,
    automatic: bool,
    review_court: bool,
    /// Whether they are being worked out right now.
    working: bool,
    /// Changes whenever the answers for the boxes do.
    #[ts(type = "number")]
    version: u64,
}

#[tauri::command(async)]
pub fn people(handle: tauri::AppHandle, id: i64) -> Reply<People> {
    let app = handle.state::<App>();
    let finding = queue_court(&handle, id);
    let working = lock(&app.identifying).contains(&id);
    let library = lock(&app.library);
    let entry = library
        .court(id)
        .map_err(say)?
        .and_then(|text| serde_json::from_str::<CourtEntry>(&text).ok());
    let imported = !versions::is_own(&library, id, "court").map_err(say)?
        && versions::active(&library, id)
            .map_err(say)?
            .is_some_and(|x| x.court.as_ref().is_some_and(|c| c.camera.is_some()));
    let automatic = !imported
        && entry
            .as_ref()
            .is_some_and(|e| e.placed_by.starts_with("automatic search"));
    let court = imported || entry.as_ref().is_some_and(|e| e.confirmed);
    let mut people = active_summary(&library, id)
        .map_err(say)?
        .map_or_else(Vec::new, |s| s.people);
    // On screen a team keeps its number through all the videos of a match.
    if group::turned(&library, id).map_err(say)? {
        for p in &mut people {
            p.team = group::other(p.team);
        }
    }
    Ok(People {
        people,
        court,
        finding: finding && !imported,
        automatic,
        review_court: automatic && !court,
        working,
        // Choosing another version changes who is who too.
        version: library.identity_version(id).max(library.external_stamp(id)),
    })
}

/// A connection of its own, so that slow work doesn't hold up the screen.
pub fn own_library(app: &App) -> Reply<Library> {
    let dir = lock(&app.library).dir().to_path_buf();
    Library::open(&dir).map_err(say)
}

#[tauri::command(async)]
pub fn say_about(
    app: Shared<App>,
    id: i64,
    person: u16,
    name: Option<String>,
    playing: Option<bool>,
    team: Option<u8>,
) -> Reply<()> {
    let mut library = own_library(&app)?;
    let person = versions::own_numbers(&library, id, &[person]).map_err(say)?[0];
    let turned = group::turned(&library, id).map_err(say)?;
    let team = team.map(|t| if turned { group::other(t) } else { t });
    if versions::say_about(&mut library, id, person, name.as_deref(), playing, team).map_err(say)? {
        // Teams and names have changed, so the match is put together again.
        events::work_out(&library, id).map_err(say)?;
    }
    Ok(())
}

/// Works out who is who again, in the background. An analysis that is still
/// running does this itself when it finishes.
pub fn work_out(handle: tauri::AppHandle, id: i64) {
    let app = handle.state::<App>();
    let finished = lock(&app.library)
        .get(id)
        .is_ok_and(|e| e.job.state == State::Done);
    if !finished || !lock(&app.identifying).insert(id) {
        return;
    }
    std::thread::spawn(move || {
        let app = handle.state::<App>();
        let before = lock(&app.library).court(id).ok().flatten();
        let done = own_library(&app).and_then(|mut library| {
            identify(&mut library, id).map_err(say)?;
            events::work_out(&library, id).map_err(say)
        });
        match done {
            // There are touches now that the analysis may not have had, when
            // the court was confirmed after it, so technique is read for them.
            Ok(Some(_)) => lock(&app.reader).want(id),
            Ok(None) => {}
            Err(e) => eprintln!("working out video {id}: {e}"),
        }
        lock(&app.identifying).remove(&id);
        // A manual override can arrive while the automatic fit is being
        // analysed. Recompute once on the latest court in that case.
        if lock(&app.library).court(id).ok().flatten() != before {
            work_out(handle.clone(), id);
        }
    });
}

#[derive(Default)]
pub struct Searches {
    pending: VecDeque<i64>,
    finished: HashMap<i64, Reply<Vec<Value>>>,
}

impl Searches {
    /// Whether a court is being looked for, or waits to be.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Forgets the courts found, as when the library is replaced.
    pub fn clear(&mut self) {
        self.finished.clear();
    }
}

fn needs_court(library: &Library, id: i64) -> bool {
    let unplaced = match library.court(id) {
        Ok(None) => true,
        // Earlier versions saved this exact label before the first edit.
        Ok(Some(text)) => serde_json::from_str::<CourtEntry>(&text)
            .is_ok_and(|e| !e.confirmed && e.placed_by == "automatic search, so check it"),
        Err(_) => false,
    };
    unplaced && versions::is_own(library, id, "court").unwrap_or(false)
}

/// Serialise the expensive searches, even on a whole folder import. Opening
/// an existing match also queues it once if it has no saved court or draft.
pub fn queue_court(handle: &tauri::AppHandle, id: i64) -> bool {
    let app = handle.state::<App>();
    let mut jobs = lock(&app.courts);
    if jobs.pending.contains(&id) {
        return true;
    }
    if jobs.finished.contains_key(&id) || !needs_court(&lock(&app.library), id) {
        return false;
    }
    jobs.pending.push_back(id);
    if jobs.pending.len() == 1 {
        let handle = handle.clone();
        std::thread::spawn(move || {
            loop {
                let app = handle.state::<App>();
                let id = *lock(&app.courts).pending.front().unwrap();
                let result = auto_place(&handle, id);
                let mut jobs = lock(&app.courts);
                jobs.finished.insert(id, result);
                jobs.pending.pop_front();
                if jobs.pending.is_empty() {
                    break;
                }
            }
        });
    }
    true
}

fn auto_place(handle: &tauri::AppHandle, id: i64) -> Reply<Vec<Value>> {
    let app = handle.state::<App>();
    if !needs_court(&lock(&app.library), id) {
        return Ok(vec![]);
    }
    let guesses = search(&app, id, court::NET_HEIGHT_MEN)?;
    let best = &guesses[0];
    let mut entry: CourtEntry = serde_json::from_value(best["entry"].clone()).map_err(say)?;
    entry.confirmed = best["usable"] == true;
    entry.placed_by = format!(
        "automatic search ({})",
        best["sure"].as_str().unwrap_or("unsure")
    );
    {
        // A manual edit, version switch or removal during detection wins.
        let library = lock(&app.library);
        if library.get(id).is_err() || !needs_court(&library, id) {
            return Ok(vec![]);
        }
        library
            .set_court(id, &serde_json::to_string(&entry).map_err(say)?)
            .map_err(say)?;
    }
    if entry.confirmed {
        work_out(handle.clone(), id);
    }
    Ok(guesses)
}

/// A copied court is never evidence for a new camera position.
#[tauri::command(async)]
pub fn court_get(handle: tauri::AppHandle, id: i64) -> Reply<Value> {
    let app = handle.state::<App>();
    let finding = queue_court(&handle, id);
    let result = lock(&app.courts).finished.get(&id).cloned();
    let library = lock(&app.library);
    let video = library.get(id).map_err(say)?.video;
    let (w, h) = (video.width as f64, video.height as f64);
    let read = |text: Option<String>| -> Option<CourtEntry> { serde_json::from_str(&text?).ok() };
    // Read from another version, it is that version's court that is adjusted.
    let theirs = versions::court_to_adjust(&library, id)
        .map_err(say)?
        .flatten();
    let entry = theirs
        .or(read(library.court(id).map_err(say)?))
        .unwrap_or_else(|| CourtEntry {
            points: BTreeMap::new(),
            net_height: court::NET_HEIGHT_MEN,
            placed_by: "you".into(),
            confirmed: false,
            fit: None,
        });
    drop(library);
    let (guesses, error) = match result {
        Some(Ok(list)) if entry.placed_by.starts_with("automatic search") => (list, None),
        Some(Err(e)) if entry.points.is_empty() => (vec![], Some(e)),
        _ => (vec![], None),
    };
    let landmarks: Vec<Value> = court::LANDMARKS
        .iter()
        .map(|l| json!({ "id": l.id, "label": l.label, "x": l.x, "y": l.y, "floor": l.on_floor() }))
        .collect();
    let shown = describe(&entry, w, h);
    Ok(json!({ "landmarks": landmarks, "videos": [{
        "id": id.to_string(), "hall": "", "view": video.name, "width": video.width,
        "height": video.height, "entry": entry, "result": shown, "finding": finding,
        "guesses": guesses, "search_error": error }] }))
}

#[derive(Deserialize)]
pub struct CourtInput {
    points: BTreeMap<String, [f64; 2]>,
    net_height: f64,
    confirmed: bool,
    #[serde(default)]
    preview: bool,
}

#[tauri::command(async)]
pub fn court_save(handle: tauri::AppHandle, id: i64, input: CourtInput) -> Reply<Value> {
    let app = handle.state::<App>();
    let video = lock(&app.library).get(id).map_err(say)?.video;
    // Solving the perspective during a drag must not block playback or jobs.
    if input.preview {
        let entry = CourtEntry {
            points: input.points,
            net_height: input.net_height,
            ..Default::default()
        };
        return Ok(describe(&entry, video.width.into(), video.height.into()));
    }
    let (entry, shown) = mark(
        input.points,
        input.net_height,
        input.confirmed,
        video.width.into(),
        video.height.into(),
    )
    .map_err(say)?;
    let shown = {
        let library = lock(&app.library);
        // What the court was, to know whether the analysis has one of its own.
        let had = library
            .court(id)
            .map_err(say)?
            .and_then(|t| serde_json::from_str::<CourtEntry>(&t).ok());
        // Dragging, clearing and trying alternatives are previews. A confirmed
        // calibration remains usable until its replacement passes validation.
        if !entry.confirmed
            && (input.confirmed
                || had.as_ref().is_some_and(|h| h.confirmed)
                || !versions::is_own(&library, id, "court").map_err(say)?)
        {
            return Ok(shown);
        }
        let adjusting = versions::adjust_court(&library, id, &entry).map_err(say)?;
        // The analysis needs a court of its own; without one it takes this too.
        if adjusting && had.is_some_and(|h| h.confirmed) {
            (false, shown)
        } else {
            let text = serde_json::to_string(&entry).map_err(say)?;
            library.set_court(id, &text).map_err(say)?;
            (entry.confirmed, shown)
        }
    };
    if shown.0 {
        lock(&app.matches).remove(&id);
        work_out(handle.clone(), id);
    }
    Ok(shown.1)
}

/// The lens, as a share of the picture's width, that the courts confirmed so far on
/// other videos agree on: the middle of them, if there are two or more and they are
/// within a tenth of each other. One phone in one mode gives much the same lens each
/// time, and knowing it settles a good deal that the picture alone can't.
fn known_lens(library: &Library, not: i64) -> Option<f64> {
    let mut shares: Vec<f64> = library
        .list()
        .ok()?
        .iter()
        .filter(|e| e.video.id != not)
        .filter_map(|e| {
            let entry: CourtEntry = serde_json::from_str(&library.court(e.video.id).ok()??).ok()?;
            let camera = entry
                .fit
                .filter(|_| entry.confirmed && !entry.placed_by.starts_with("automatic search"))?
                .camera;
            Some(camera.focal_px / camera.width)
        })
        .collect();
    shares.sort_by(f64::total_cmp);
    let (low, high) = (*shares.first()?, *shares.last()?);
    (shares.len() >= 2 && high / low < 1.1).then(|| shares[shares.len() / 2])
}

/// Looks through the video for the court and puts it on the court screen to be
/// checked. Takes several seconds. It is never confirmed here.
#[tauri::command(async)]
pub fn court_find(app: Shared<App>, id: i64, net_height: Option<f64>) -> Reply<Value> {
    let guesses = search(&app, id, net_height.unwrap_or(court::NET_HEIGHT_MEN))?;
    Ok(json!({ "entry": guesses[0]["entry"], "result": guesses[0]["result"], "guesses": guesses }))
}

fn search(app: &App, id: i64, net_height: f64) -> Reply<Vec<Value>> {
    let video = lock(&app.library).get(id).map_err(say)?.video;
    let lens = known_lens(&lock(&app.library), id);
    let models = app.folders().models;
    let found = vball_analyser::court::propose(video.path.as_ref(), &models, net_height, lens)
        .map_err(|e| format!("Couldn't find the court by itself: {e:#}. Mark it by hand."))?;
    let (w, h) = (video.width as f64, video.height as f64);
    let mut guesses = Vec::new();
    for g in found.guesses {
        let (mut entry, shown) = mark(g.points, net_height, false, w, h).map_err(say)?;
        entry.placed_by = "automatic search, so check it".into();
        let sure = match g.sure {
            Sureness::Good => "good",
            Sureness::Unsure => "unsure",
            Sureness::Poor => "poor",
        };
        let usable = g.usable && entry.fit.is_some() && shown["rejected"].is_null();
        guesses.push(json!({ "entry": entry, "result": shown, "spread": g.spread, "sure": sure, "usable": usable }));
    }
    Ok(guesses)
}

/// A picture from the video to mark the court on, `at` being how far through it,
/// from 0 to 1.
#[tauri::command(async)]
pub fn court_picture(app: Shared<App>, id: i64, at: f64) -> Reply<tauri::ipc::Response> {
    let (video, dir) = {
        let library = lock(&app.library);
        let video = library.get(id).map_err(say)?.video;
        (
            video,
            library.dir().join("court-pictures").join(id.to_string()),
        )
    };
    let span = vball_media::Span {
        start_s: video.start_s + at.clamp(0.0, 0.99) * video.duration_s,
        count: 1,
        width: video.width,
        height: video.height,
    };
    vball_media::export_jpegs(video.path.as_ref(), span, &dir).map_err(say)?;
    let bytes = std::fs::read(dir.join("0000.jpg")).map_err(say)?;
    // It is a picture of the match, so it isn't left lying about.
    let _ = std::fs::remove_dir_all(&dir);
    Ok(tauri::ipc::Response::new(bytes))
}
