//! Technique on screen: what the body did around each touch, and the reading of
//! it from the video for matches analysed before that was part of analysis, or
//! whose touches have changed since.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::State as Shared;
use ts_rs::TS;
use vball_analyser::group;
use vball_analyser::season::ignored;
use vball_analyser::technique::{self as poses, Touched};
use vball_stats::Member;
use vball_stats::technique::{Analysis, Motion, analyse, steadied};
use vball_vision::manifest::Manifest;

use crate::people::own_library;
use crate::{App, Folders, Reply, jobs, lock, say};

/// What is read from videos in the background.
#[derive(Clone, Copy)]
pub enum Reads {
    /// The poses around each touch.
    Poses,
    /// How players look, to know them in other matches.
    Players,
}

impl Reads {
    fn flag(self) -> &'static str {
        match self {
            Reads::Poses => "--technique",
            Reads::Players => "--recognise",
        }
    }

    fn available(self, models: &Path) -> bool {
        match self {
            Reads::Poses => poses::available(models),
            Reads::Players => vball_analyser::recognise::available(models),
        }
    }

    fn trouble(self) -> String {
        let what = match self {
            Reads::Poses => "Reading the poses",
            Reads::Players => "Looking at the players",
        };
        format!("{what} stopped with an error. Its log is in the library folder, under logs")
    }
}

/// Reads one video at a time, in a program of its own.
pub struct Reader {
    what: Reads,
    /// Videos waiting, first first.
    waiting: VecDeque<i64>,
    running: Option<Running>,
    /// Videos that couldn't be read; not tried again until asked.
    failed: BTreeMap<i64, String>,
    /// Waiting for an analysis to finish.
    held: bool,
}

struct Running {
    id: i64,
    child: Child,
    /// Touches read, and to be read, as the program last said.
    said: Arc<Mutex<(usize, usize)>>,
}

impl Running {
    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Reader {
    pub fn new(what: Reads) -> Reader {
        Reader { what, waiting: VecDeque::new(), running: None, failed: BTreeMap::new(), held: false }
    }

    /// How far it has got.
    pub fn progress(&self) -> Reading {
        let (done, total) = self.running.as_ref().map_or((0, 0), |r| *lock(&r.said));
        Reading {
            video: self.running.as_ref().map(|r| r.id),
            done,
            total,
            waiting: self.waiting.iter().copied().collect(),
            failed: self.failed.iter().map(|(&id, why)| (id, why.clone())).collect(),
            held: self.held,
        }
    }

    /// Tries again a video that couldn't be read.
    pub fn retry(&mut self, id: i64) {
        self.failed.remove(&id);
        self.want(id);
    }

    /// Puts a video in the queue, unless it is already there or couldn't be read.
    pub fn want(&mut self, id: i64) {
        let there = self.running.as_ref().is_some_and(|r| r.id == id) || self.waiting.contains(&id);
        if !there && !self.failed.contains_key(&id) {
            self.waiting.push_back(id);
        }
    }

    /// Stops reading `id`, as when it is removed.
    pub fn forget(&mut self, id: i64) {
        if self.running.as_ref().is_some_and(|r| r.id == id)
            && let Some(running) = self.running.take()
        {
            running.stop();
        }
        self.waiting.retain(|&w| w != id);
        self.failed.remove(&id);
    }

    /// Stops reading, and forgets every video asked for, as when the library is replaced.
    pub fn clear(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop();
        }
        self.waiting.clear();
        self.failed.clear();
    }

    /// Moves the queue on. While a video is being analysed reading waits: both
    /// want the graphics card, and analysis reads technique itself when done.
    pub fn step(&mut self, library: &Path, folders: &Folders, analysing: bool) {
        self.held = analysing;
        if let Some(running) = &mut self.running {
            match running.child.try_wait() {
                Ok(None) if analysing => {
                    // What it has read is kept, so it carries on from there.
                    let id = running.id;
                    if let Some(running) = self.running.take() {
                        running.stop();
                    }
                    self.waiting.push_front(id);
                }
                Ok(None) => return,
                ended => {
                    if !ended.is_ok_and(|status| status.is_some_and(|s| s.success())) {
                        self.failed.insert(running.id, self.what.trouble());
                    }
                    self.running = None;
                }
            }
        }
        if analysing || !self.what.available(&folders.models) {
            return;
        }
        if let Some(id) = self.waiting.pop_front() {
            match start(library, folders, id, self.what) {
                Ok(running) => self.running = Some(running),
                Err(e) => {
                    self.failed.insert(id, format!("{e:#}"));
                }
            }
        }
    }
}

fn start(library: &Path, folders: &Folders, id: i64, what: Reads) -> Result<Running> {
    let mut command = jobs::analyser(library, folders, id)?;
    command.arg(what.flag()).stdout(Stdio::piped());
    let mut child = command.spawn().context("starting the analyser")?;
    let said = Arc::new(Mutex::new((0, 0)));
    if let Some(out) = child.stdout.take() {
        let said = said.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let words: Vec<&str> = line.split_whitespace().collect();
                if let ["technique" | "faces", done, total] = words[..]
                    && let (Ok(done), Ok(total)) = (done.parse(), total.parse())
                {
                    *lock(&said) = (done, total);
                }
            }
        });
    }
    Ok(Running { id, child, said })
}

/// One touch, as the technique screen lists it.
#[derive(Serialize, TS)]
pub struct Tried {
    #[ts(type = "number")]
    video: i64,
    touch: Touched,
    /// Whoever made it: their key as the reports have it, or 0, and their name
    /// or number.
    key: u32,
    name: String,
    /// Nothing until the pose has been read.
    analysis: Option<Analysis>,
}

#[derive(Serialize, TS)]
pub struct Filmed {
    #[ts(type = "number")]
    id: i64,
    name: String,
    /// Touches asked about whose pose has still to be read.
    unread: usize,
}

#[derive(Serialize, TS)]
pub struct TechniqueState {
    touches: Vec<Tried>,
    videos: Vec<Filmed>,
    /// Why poses can't be read, if they can't.
    problem: Option<String>,
}

fn no_model(models: &Path) -> Option<String> {
    if poses::available(models) {
        return None;
    }
    let file = Manifest::read(models)
        .ok()
        .and_then(|m| m.get(poses::POSE_MODEL).ok().map(|s| s.file.clone()))
        .unwrap_or_else(|| poses::POSE_MODEL.into());
    Some(format!("The model that reads poses, {file}, isn't in the models folder"))
}

/// The touches of these videos, by one player if `keys` says so, with what their
/// poses show. Someone on several teams has a key on each. Videos with poses still to read are put in the queue.
#[tauri::command(async)]
pub fn technique(app: Shared<App>, videos: Vec<i64>, keys: Option<Vec<u32>>) -> Reply<TechniqueState> {
    let library = own_library(&app)?;
    let models = app.folders().models;
    let problem = no_model(&models);
    let mut touches = Vec::new();
    let mut filmed = Vec::new();
    for id in videos {
        // One removed since the screen was drawn is left out.
        let Ok(entry) = library.get(id) else {
            continue;
        };
        let parts = library.parts(id).map_err(say)?;
        let who: HashMap<u16, Member> = group::seen(&library, &parts)
            .map_err(say)?
            .into_iter()
            .zip(&parts)
            .filter(|(_, p)| p.video == id)
            .flat_map(|(seen, _)| seen)
            .map(|s| (s.local, s.member))
            .collect();
        // Asked about nobody in particular, a team that is ignored is left out.
        let ignored = ignored(&library, parts[0].video).map_err(say)?;
        let nobody = group::suffix(&library, id).map_err(say)?;
        let wanted = |t: &Touched| {
            let member = who.get(&t.person);
            match &keys {
                Some(keys) => member.is_some_and(|m| keys.contains(&m.key)),
                None => member.is_none_or(|m| !ignored[usize::from(m.team) - 1]),
            }
        };
        let theirs: Vec<Touched> = poses::touches(&library, id)
            .map_err(say)?
            .into_iter()
            .filter(wanted)
            .collect();
        let unread = if problem.is_none() {
            poses::unread(&library, id, &models, &theirs).map_err(say)?
        } else {
            0
        };
        if unread > 0 {
            lock(&app.reader).want(id);
        }
        for (touch, analysis) in poses::judged(&library, id, &theirs).map_err(say)? {
            let member = who.get(&touch.person);
            touches.push(Tried {
                video: id,
                touch,
                key: member.map_or(0, |m| m.key),
                name: member.map_or_else(|| format!("#{}{nobody}", touch.person), |m| m.name.clone()),
                analysis,
            });
        }
        filmed.push(Filmed {
            id,
            name: entry.video.name,
            unread,
        });
    }
    Ok(TechniqueState {
        touches,
        videos: filmed,
        problem,
    })
}

#[derive(Serialize, TS)]
pub struct Reading {
    /// The video being read now, and how many of its touches or pictures are
    /// done of how many; both 0 while it starts.
    #[ts(type = "number | null")]
    video: Option<i64>,
    done: usize,
    total: usize,
    #[ts(type = "number[]")]
    waiting: Vec<i64>,
    /// Videos that couldn't be read, and why.
    #[ts(type = "[number, string][]")]
    failed: Vec<(i64, String)>,
    /// Waiting for an analysis to finish.
    held: bool,
}

#[tauri::command]
pub fn technique_progress(app: Shared<App>) -> Reading {
    lock(&app.reader).progress()
}

/// Tries again a video that couldn't be read.
#[tauri::command]
pub fn technique_retry(app: Shared<App>, id: i64) {
    lock(&app.reader).retry(id);
}

/// One touch to go through picture by picture.
#[derive(Serialize, TS)]
pub struct PoseClip {
    motion: Motion,
    analysis: Analysis,
    /// The picture's size, for laying the skeleton over it.
    width: u32,
    height: u32,
    fps: f64,
}

/// Nothing if its pose hasn't been read.
#[tauri::command(async)]
pub fn technique_clip(app: Shared<App>, id: i64, touch: Touched) -> Reply<Option<PoseClip>> {
    let library = own_library(&app)?;
    let video = library.get(id).map_err(say)?.video;
    Ok(poses::motion(&library, id, touch.t_ms, touch.person)
        .map_err(say)?
        .map(|motion| PoseClip {
            analysis: analyse(touch.action, &motion),
            // Drawn as they were judged.
            motion: Motion {
                frames: steadied(&motion),
                ..motion
            },
            width: video.width,
            height: video.height,
            fps: video.fps,
        }))
}
