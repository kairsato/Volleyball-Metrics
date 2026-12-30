//! Predictive insights: one play looked at closely, from the ball struck over
//! the net to the attack. The setter's, hitter's and receiver's bodies are read
//! at every picture by the analyser, the first time it is asked for, and then
//! everyone else on court as Reconstruction has them. Each touch is held
//! against a better one worked out from the touch before it, as it really was.

use std::path::Path;

use serde::Serialize;
use tauri::State;
use ts_rs::TS;
use vball_analyser::group;
use vball_analyser::reconstruct::setter::{self, Aim, Layouts, Play};
use vball_analyser::reconstruct::{self, bodies, hall::{self, Hall}};
use vball_analyser::season::{ignored, seen};

use crate::people::own_library;
use crate::reconstruction::{Building, Job, Lens, looks_of};
use crate::{App, Reply, lock, say};

/// A player in the play: who, their team, and the body shape chosen for them.
#[derive(Serialize, TS, Clone)]
pub struct Actor {
    pub person: u16,
    pub name: String,
    pub team: u8,
    pub look: Option<String>,
}

/// One play, as Predictive insights shows it.
#[derive(Serialize, TS)]
pub struct SetterView {
    net_m: f64,
    lens: Option<Lens>,
    /// The video's hall, once made; a plain court till then.
    hall: Option<Hall>,
    /// The play studied, once the setter has been read.
    play: Option<Play>,
    /// The setter, and the hitter and receiver when there were any.
    setter: Actor,
    hitter: Option<Actor>,
    receiver: Option<Actor>,
    /// Who everyone on court is, as far as they are named.
    everyone: Vec<Actor>,
    /// Why it can't be shown, if it can't.
    problem: Option<String>,
    /// Something is still being made: ask how far it has got, then again.
    building: bool,
}

/// A play to go through: its set, and who received, set and attacked.
#[derive(Serialize, TS)]
pub struct PlayItem {
    video: i64,
    #[ts(type = "number")]
    t_ms: i64,
    setter: Actor,
    receiver: Option<Actor>,
    hitter: Option<Actor>,
    #[ts(type = "number | null")]
    receive_ms: Option<i64>,
    #[ts(type = "number | null")]
    attack_ms: Option<i64>,
}

fn actors(library: &vball_store::Library, id: i64) -> Reply<impl Fn(u16) -> Actor> {
    let teams = group::pair([1, 2], group::turned(library, id).map_err(say)?);
    let everyone = seen(library, id, teams).map_err(say)?;
    let nobody = group::suffix(library, id).map_err(say)?;
    let looks = looks_of(library, id).map_err(say)?;
    Ok(move |person: u16| {
        let who = everyone.iter().find(|s| s.local == person);
        Actor {
            person,
            name: match who.map(|w| &w.member.name) {
                Some(name) if *name != format!("#{person}") => name.clone(),
                Some(number) => format!("{number}{nobody}"),
                None => format!("Player {person}"),
            },
            team: who.map_or(0, |w| w.member.team),
            look: looks.people.get(&person).cloned().or(looks.everyone.clone()),
        }
    })
}

/// Every play with a set in these videos, but for those of a team that is ignored.
#[tauri::command(async)]
pub fn plays(app: State<App>, ids: Vec<i64>) -> Reply<Vec<PlayItem>> {
    let library = own_library(&app)?;
    let mut out = Vec::new();
    for id in ids {
        let named = actors(&library, id)?;
        let turned = group::turned(&library, id).map_err(say)?;
        let ignored = group::pair(ignored(&library, id).map_err(say)?, turned);
        for p in setter::plays(&library, id).map_err(say)? {
            let setter = named(p.setter);
            if setter.team != 0 && ignored[usize::from(setter.team) - 1] {
                continue;
            }
            out.push(PlayItem {
                video: id,
                t_ms: p.t_ms,
                setter,
                receiver: p.receiver.map(&named),
                hitter: p.hitter.map(&named),
                receive_ms: p.receive_ms,
                attack_ms: p.attack_ms,
            });
        }
    }
    Ok(out)
}

#[tauri::command(async)]
pub fn setter_study(app: State<App>, id: i64, t_ms: i64, person: u16, aim: Aim) -> Reply<SetterView> {
    let library = own_library(&app)?;
    let video = library.get(id).map_err(say)?.video;
    let models = app.folders().models;
    let camera = reconstruct::camera(&library, id).map_err(say)?;
    let mut problem = if camera.is_none() {
        Some("Mark the court first".to_string())
    } else if !Path::new(&video.path).is_file() && !library.proxy_path(id).is_file() {
        Some(format!("The video is no longer at {}", video.path))
    } else {
        setter::problem(&models)
    };
    let wanted = if problem.is_none() {
        match setter::readings(&library, id, t_ms, person) {
            Ok(w) => w,
            Err(e) => {
                problem = Some(format!("{e:#}"));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let mut read = Vec::new();
    for (stage, close) in &wanted {
        read.push((*stage, bodies::load_close(&library, id, &models, close).map_err(say)?));
    }
    let (close, current) = read.first().map(|r| r.1.clone()).unwrap_or((None, false));
    let other = |stage: &str| read.iter().find(|r| r.0 == stage).and_then(|r| r.1.0.clone().filter(|_| r.1.1));
    let hitter = other("hitter");
    let receiver = other("receiver");
    let (hall, hall_current) = if problem.is_none() {
        hall::load(&library, id, &models).map_err(say)?
    } else {
        (None, false)
    };
    // Everyone on court, as the whole rally's bodies have them.
    let (whole, whole_current) = if wanted.is_empty() {
        (None, false)
    } else {
        let (from_ms, to_ms) = setter::rally_of(&library, id, t_ms, person).map_err(say)?;
        bodies::load(&library, id, &models, from_ms, to_ms).map_err(say)?
    };
    let whole = whole.filter(|_| whole_current);
    let job = Job::setter(id, t_ms, person);
    let made = lock(&app.builder).made(&job);
    // Made just now yet not as this app would: the analyser beside it has been
    // replaced since the app was opened, and making it again would never end.
    if made && close.as_ref().is_some_and(bodies::from_another) {
        problem.get_or_insert_with(|| "The app has been updated. Close it and open it again".into());
    }
    let close = close.filter(|_| current);
    let hall = hall.filter(|_| hall_current);
    // The hall and the rest of the players are made after those three, when the
    // models for them are here; once tried, what couldn't be made isn't asked
    // for again.
    let rest_wanted = (hall.is_none() || whole.is_none()) && reconstruct::problem(&models).is_none() && !made;
    // The hitter and receiver, likewise, are asked for once: the play is
    // studied without them.
    let others_wanted = read.iter().skip(1).any(|r| !(r.1.0.is_some() && r.1.1)) && !made;
    let building = problem.is_none() && (close.is_none() || rest_wanted || others_wanted);
    if building {
        lock(&app.builder).want(job);
    }
    let play = match (&close, &problem) {
        (Some(close), None) => {
            match setter::play(&library, id, t_ms, person, aim, close, hitter.as_ref(), receiver.as_ref(), whole.as_ref()) {
                Ok(s) => Some(s),
                Err(e) => {
                    problem = Some(format!("{e:#}"));
                    None
                }
            }
        }
        _ => None,
    };
    let named = actors(&library, id)?;
    let striker = play.as_ref().and_then(|p| p.set.hitter.as_ref()).map(|h| h.person).filter(|&p| p != 0);
    let passer = play.as_ref().and_then(|p| p.receive.as_ref()).map(|r| r.person);
    let everyone = play.iter().flat_map(|p| &p.court).filter(|c| c.person != 0).map(|c| named(c.person)).collect();
    Ok(SetterView {
        net_m: hall::net_height(&library, id).map_err(say)?,
        lens: camera.as_ref().map(Lens::of),
        hall,
        play,
        setter: named(person),
        hitter: striker.map(&named),
        receiver: passer.map(&named),
        everyone,
        problem,
        building,
    })
}

/// How each team was laid out through one play, and is through the match. From
/// where everyone was, so it needs no bodies read.
#[tauri::command(async)]
pub fn play_layouts(app: State<App>, id: i64, t_ms: i64, person: u16) -> Reply<Layouts> {
    setter::layouts(&own_library(&app)?, id, t_ms, person).map_err(say)
}

/// How far the reading of the players and the making of the hall has got.
#[tauri::command]
pub fn setter_progress(app: State<App>, id: i64, t_ms: i64, person: u16) -> Building {
    lock(&app.builder).progress(Job::setter(id, t_ms, person))
}

/// Tries again a play that couldn't be read.
#[tauri::command]
pub fn setter_retry(app: State<App>, id: i64, t_ms: i64, person: u16) {
    lock(&app.builder).retry(Job::setter(id, t_ms, person));
}
