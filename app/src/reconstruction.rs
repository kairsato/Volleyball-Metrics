//! One rally shown in 3D: the hall it was played in, everyone's bodies, and the
//! ball. The hall and bodies are made from the video by the analyser, a program
//! of its own, the first time they are asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::State;
use ts_rs::TS;
use vball_analyser::events;
use vball_analyser::reconstruct::bodies::{self, Bodies};
use vball_analyser::reconstruct::hall::{self, Hall};
use vball_analyser::reconstruct::{self, ball};
use vball_analyser::season::seen;
use vball_analyser::technique::Touched;
use vball_store::Library;

use crate::people::own_library;
use crate::{App, Folders, Reply, jobs, lock, say};

/// What a rally's reconstruction is made for.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Job {
    id: i64,
    from_ms: i64,
    to_ms: i64,
}

/// Makes one rally's reconstruction at a time.
#[derive(Default)]
pub struct Builder {
    /// The one asked for last, next to be made.
    waiting: Option<Job>,
    running: Option<Running>,
    /// Those that couldn't be made, and why; not tried again until asked.
    failed: BTreeMap<Job, String>,
    /// Those made since the app was opened.
    made: BTreeSet<Job>,
    /// Waiting for an analysis to finish.
    held: bool,
}

/// The stage the program is in, and how much of it is done of how much.
type Said = Arc<Mutex<(String, usize, usize)>>;

struct Running {
    job: Job,
    child: Child,
    said: Said,
    /// Where this run's part of the video's log starts.
    log: (PathBuf, u64),
}

impl Running {
    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Builder {
    fn want(&mut self, job: Job) {
        if self.running.as_ref().is_some_and(|r| r.job == job) {
            self.waiting = None;
        } else if !self.failed.contains_key(&job) {
            self.waiting = Some(job);
        }
    }

    /// Stops making anything of `id`, as when it is removed.
    pub fn forget(&mut self, id: i64) {
        if self.running.as_ref().is_some_and(|r| r.job.id == id)
            && let Some(running) = self.running.take()
        {
            running.stop();
        }
        self.waiting = self.waiting.filter(|j| j.id != id);
        self.failed.retain(|job, _| job.id != id);
        self.made.retain(|job| job.id != id);
    }

    /// Moves on. While a video is being analysed this waits, as both want the
    /// graphics card.
    pub fn step(&mut self, library: &Path, folders: &Folders, analysing: bool) {
        self.held = analysing;
        // A rally no longer looked at is given up for the one that is; the hall
        // of the same video is finished first, as it is wanted either way.
        if let (Some(next), Some(running)) = (self.waiting, &self.running)
            && next != running.job
            && (next.id != running.job.id || lock(&running.said).0 == "bodies")
            && let Some(running) = self.running.take()
        {
            running.stop();
        }
        if let Some(running) = &mut self.running {
            match running.child.try_wait() {
                Ok(None) if analysing => {
                    let job = running.job;
                    if let Some(running) = self.running.take() {
                        running.stop();
                    }
                    self.waiting.get_or_insert(job);
                }
                Ok(None) => return,
                ended => {
                    if ended.is_ok_and(|status| status.is_some_and(|s| s.success())) {
                        self.made.insert(running.job);
                    } else {
                        let why = why(&running.log.0, running.log.1);
                        self.failed.insert(running.job, why);
                    }
                    self.running = None;
                }
            }
        }
        if analysing {
            return;
        }
        if let Some(job) = self.waiting.take() {
            match start(library, folders, job) {
                Ok(running) => self.running = Some(running),
                Err(e) => {
                    self.failed.insert(job, format!("{e:#}"));
                }
            }
        }
    }
}

/// What the program said went wrong, from its log.
fn why(log: &Path, from: u64) -> String {
    let mut said = String::new();
    if let Ok(mut file) = File::open(log)
        && file.seek(SeekFrom::Start(from)).is_ok()
    {
        let _ = file.read_to_string(&mut said);
    }
    said.lines()
        .rev()
        .find_map(|l| l.strip_prefix("Error: "))
        .map_or_else(
            || {
                "Making it stopped with an error. Its log is in the library folder, under logs"
                    .into()
            },
            str::to_string,
        )
}

fn start(library: &Path, folders: &Folders, job: Job) -> Result<Running> {
    let log = library.join("logs").join(format!("{}.log", job.id));
    let before = std::fs::metadata(&log).map_or(0, |m| m.len());
    let mut command = jobs::analyser(library, folders, job.id)?;
    command
        .arg("--reconstruct")
        .arg(format!("{}:{}", job.from_ms, job.to_ms))
        .stdout(Stdio::piped());
    let mut child = command.spawn().context("starting the analyser")?;
    let said = Said::default();
    if let Some(out) = child.stdout.take() {
        let said = said.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let words: Vec<&str> = line.split_whitespace().collect();
                if let ["reconstruct", stage, done, total] = words[..]
                    && let (Ok(done), Ok(total)) = (done.parse(), total.parse())
                {
                    *lock(&said) = (stage.to_string(), done, total);
                }
            }
        });
    }
    Ok(Running {
        job,
        child,
        said,
        log: (log, before),
    })
}

/// The camera, for showing what it saw.
#[derive(Serialize, TS)]
pub struct Lens {
    eye: [f64; 3],
    rotation: [f64; 3],
    /// Focal length as a share of the picture's width.
    focal: f64,
    k1: f64,
    /// The picture's height as a share of its width.
    aspect: f64,
}

/// Who a body is.
#[derive(Serialize, TS)]
pub struct Who {
    person: u16,
    name: String,
    team: u8,
}

/// The body shape chosen for each player, or for everyone not chosen.
#[derive(Serialize, Deserialize, TS, Default)]
pub struct Looks {
    everyone: Option<String>,
    #[serde(default)]
    people: BTreeMap<u16, String>,
}

#[derive(Serialize, TS)]
pub struct Reconstruction {
    net_m: f64,
    lens: Option<Lens>,
    /// The hall, once made.
    hall: Option<Hall>,
    /// The players' bodies, once made.
    bodies: Option<Bodies>,
    who: Vec<Who>,
    /// Where the ball is, 50 times a second.
    #[ts(type = "[number, [number, number, number]][]")]
    ball: Vec<(i64, [f32; 3])>,
    touches: Vec<Touched>,
    looks: Looks,
    /// Why it can't be made, if it can't.
    problem: Option<String>,
    /// Something is still being made: ask how far it has got, then again.
    building: bool,
}

fn looks_of(library: &Library, id: i64) -> Result<Looks> {
    Ok(library
        .looks(id)?
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default())
}

#[tauri::command(async)]
pub fn reconstruction(app: State<App>, id: i64, from_ms: i64, to_ms: i64) -> Reply<Reconstruction> {
    let library = own_library(&app)?;
    let video = library.get(id).map_err(say)?.video;
    let models = app.folders().models;
    let camera = reconstruct::camera(&library, id).map_err(say)?;
    let problem = if camera.is_none() {
        Some("Mark the court first".to_string())
    } else if !Path::new(&video.path).is_file() && !library.proxy_path(id).is_file() {
        Some(format!("The video is no longer at {}", video.path))
    } else {
        reconstruct::problem(&models)
    };
    let (hall, hall_current) = if problem.is_none() {
        hall::load(&library, id, &models).map_err(say)?
    } else {
        (None, false)
    };
    let (bodies, bodies_current) = if problem.is_none() {
        bodies::load(&library, id, &models, from_ms, to_ms).map_err(say)?
    } else {
        (None, false)
    };
    // Made just now yet not as this app would: the analyser beside it has been
    // replaced since the app was opened, and making it again would never end.
    let job = Job { id, from_ms, to_ms };
    let replaced = lock(&app.builder).made.contains(&job)
        && (hall.as_ref().is_some_and(hall::from_another)
            || bodies.as_ref().is_some_and(bodies::from_another));
    let problem = problem.or_else(|| {
        replaced.then(|| "The app has been updated. Close it and open it again".into())
    });
    let hall = hall.filter(|_| hall_current);
    let bodies = bodies.filter(|_| bodies_current);
    let building = problem.is_none() && (hall.is_none() || bodies.is_none());
    if building {
        lock(&app.builder).want(job);
    }
    let who = seen(&library, id, [1, 2])
        .map_err(say)?
        .into_iter()
        .map(|s| Who {
            person: s.local,
            name: s.member.name,
            team: s.member.team,
        })
        .collect();
    let ball = ball::track(&library, id, from_ms, to_ms, bodies.as_ref()).map_err(say)?;
    let touches = events::saved(&library, id)
        .map_err(say)?
        .into_iter()
        .flat_map(|g| g.rallies)
        .filter(|r| !r.void && r.from_ms < to_ms && r.to_ms > from_ms)
        .flat_map(|r| r.touches)
        .filter(|t| t.t_ms >= from_ms && t.t_ms <= to_ms)
        .map(|t| Touched {
            t_ms: t.t_ms,
            person: t.person,
            action: t.action,
        })
        .collect();
    let lens = camera.map(|c| Lens {
        eye: c.position(),
        rotation: c.rotation,
        focal: c.focal_px / c.width,
        k1: c.k1,
        aspect: c.height / c.width,
    });
    let net_m = hall::net_height(&library, id).map_err(say)?;
    Ok(Reconstruction {
        net_m,
        lens,
        hall,
        bodies,
        who,
        ball,
        touches,
        looks: looks_of(&library, id).map_err(say)?,
        problem,
        building,
    })
}

/// How far the making of a rally's reconstruction has got.
#[derive(Serialize, TS)]
pub struct Building {
    /// Still to come.
    building: bool,
    /// "hall", "bodies", or empty while it starts or waits.
    stage: String,
    done: usize,
    total: usize,
    failed: Option<String>,
    /// Waiting for an analysis to finish.
    held: bool,
}

#[tauri::command]
pub fn reconstruction_progress(app: State<App>, id: i64, from_ms: i64, to_ms: i64) -> Building {
    let job = Job { id, from_ms, to_ms };
    let builder = lock(&app.builder);
    // The video's hall, being made for another rally, is made for this one too.
    let mine = builder
        .running
        .as_ref()
        .filter(|r| r.job == job || (r.job.id == id && lock(&r.said).0 == "hall"));
    let (stage, done, total) = mine.map_or_else(Default::default, |r| lock(&r.said).clone());
    let failed = builder.failed.get(&job).cloned();
    Building {
        building: failed.is_none() && (mine.is_some() || builder.waiting == Some(job)),
        stage,
        done,
        total,
        failed,
        held: builder.held,
    }
}

/// Tries again one that couldn't be made.
#[tauri::command]
pub fn reconstruction_retry(app: State<App>, id: i64, from_ms: i64, to_ms: i64) {
    let job = Job { id, from_ms, to_ms };
    let mut builder = lock(&app.builder);
    builder.failed.remove(&job);
    builder.want(job);
}

/// A picture of the hall: its floor, a wall, or something standing in it.
#[tauri::command(async)]
pub fn reconstruction_file(app: State<App>, id: i64, name: String) -> Reply<tauri::ipc::Response> {
    let library = own_library(&app)?;
    library
        .reconstruction(id, &name)
        .map_err(say)?
        .map(tauri::ipc::Response::new)
        .ok_or_else(|| format!("{name} hasn't been made"))
}

/// Chooses the body shape for a player, or for everyone without a choice of
/// their own.
#[tauri::command(async)]
pub fn set_look(app: State<App>, id: i64, person: Option<u16>, look: Option<String>) -> Reply<()> {
    if look
        .as_ref()
        .is_some_and(|l| l.len() > 32 || !l.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
    {
        return Err("unknown body".into());
    }
    let library = own_library(&app)?;
    let mut looks = looks_of(&library, id).map_err(say)?;
    match (person, look) {
        (Some(p), Some(l)) => {
            looks.people.insert(p, l);
        }
        (Some(p), None) => {
            looks.people.remove(&p);
        }
        (None, l) => looks.everyone = l,
    }
    library
        .save_looks(id, &serde_json::to_vec(&looks).map_err(say)?)
        .map_err(say)
}
