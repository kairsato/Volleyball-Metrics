//! The desktop app: the library, playback, and the queue of analysis jobs.
//! Analysis itself runs in the separate `vball-analyser` program.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod export;
mod game;
mod jobs;
mod people;
mod reconstruction;
mod report;
mod season;
mod setter;
mod technique;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{Manager, State as Shared};
use ts_rs::TS;
use vball_analyser::reconstruct::{POSE3D_MODEL, SEGMENT_MODEL};
use vball_analyser::technique::POSE_MODEL;
use vball_analyser::{events, find_nvidia, import, interpolate, motion, versions};
use vball_core::ball::{BALL_POOL, PLAYER_MODEL};
use vball_core::tracks::POOLED;
use vball_store::{Entry, Library, Request, Segment, State};
use vball_vision::manifest::{self, Manifest};

use crate::jobs::Runner;

/// Where the models and NVIDIA's libraries are.
#[derive(Clone)]
pub struct Folders {
    pub models: PathBuf,
    pub nvidia: Option<PathBuf>,
}

impl Folders {
    /// DirectML, which any recent Windows graphics card offers and which needs
    /// nothing downloaded, unless the user has pointed at NVIDIA's libraries.
    /// Elsewhere there is only the processor so far.
    pub fn device(&self) -> &'static str {
        if self.nvidia.is_some() {
            "cuda"
        } else if cfg!(windows) {
            "directml"
        } else {
            "cpu"
        }
    }
}

/// What the user chose.
#[derive(Serialize, Deserialize, Default)]
struct Settings {
    /// The folder with NVIDIA's libraries.
    nvidia: Option<PathBuf>,
}

struct App {
    library: Mutex<Library>,
    runner: Mutex<Runner>,
    /// Reads the poses of matches that haven't got them.
    reader: Mutex<technique::Reader>,
    /// Measures players, to know them again in other matches.
    players: Mutex<technique::Reader>,
    /// Makes rallies to be shown in 3D.
    builder: Mutex<reconstruction::Builder>,
    settings: Mutex<Settings>,
    settings_file: PathBuf,
    started: Instant,
    /// Videos whose people are being worked out right now.
    identifying: Mutex<HashSet<i64>>,
    courts: Mutex<people::Searches>,
    /// What each open match is put together from.
    matches: game::Cache,
    /// Matches the app has already been asked to work out.
    worked_out: Mutex<HashSet<i64>>,
    /// Matches already counted towards a team's figures.
    seasons: Mutex<vball_analyser::season::Cache>,
    /// Writes moments to video files.
    exporter: export::Exporter,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `env`, then `beside` the program, then the same place in each folder above it,
/// which is where a build from source finds the repository.
fn candidates(env: &str, beside: &str, in_source: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::env::var_os(env)
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Ok(exe) = std::env::current_exe() {
        let above: Vec<&Path> = exe.ancestors().skip(1).collect();
        out.extend(above.first().map(|d| d.join(beside)));
        out.extend(above.iter().map(|d| d.join(in_source)));
    }
    out
}

impl App {
    fn folders(&self) -> Folders {
        let settings = lock(&self.settings);
        // The library's own models, ahead of ones next to the program. A library opened from
        // somewhere else, as in tests, does without its own and uses the usual library's.
        let own = self.settings_file.with_file_name("models");
        let mut places = candidates("VBALL_MODELS", "models", "models");
        let after_env = usize::from(std::env::var_os("VBALL_MODELS").is_some());
        places.splice(after_env..after_env, [own.clone()].into_iter().chain(manifest::models_folder()));
        let models = find_models(&places).unwrap_or(own);
        let chosen = std::env::var_os("VBALL_NVIDIA")
            .map(PathBuf::from)
            .or_else(|| settings.nvidia.clone());
        let nvidia = chosen.and_then(|d| find_nvidia(&[d]));
        Folders { models, nvidia }
    }
}

type Reply<T> = Result<T, String>;

fn say<E: std::fmt::Display>(e: E) -> String {
    format!("{e:#}")
}

#[derive(Serialize, TS)]
struct Status {
    library: String,
    models: String,
    /// Why analysis can't run, if it can't.
    problem: Option<String>,
    /// `directml`, `cuda` or `cpu`.
    device: String,
    nvidia: Option<String>,
}

/// The models analysis needs that aren't in this folder, or `None` if it has no model list.
fn missing(models: &Path) -> Option<Vec<&'static str>> {
    let manifest = Manifest::read(models).ok()?;
    Some(
        BALL_POOL
            .iter()
            .chain([&PLAYER_MODEL])
            .copied()
            .filter(|name| {
                !manifest
                    .get(name)
                    .is_ok_and(|m| models.join(&m.file).is_file())
            })
            .collect(),
    )
}

/// The first place that holds every model, or failing that the first with a model
/// list. A list on its own, as an installer leaves beside the program, mustn't hide
/// the models further on.
fn find_models(places: &[PathBuf]) -> Option<PathBuf> {
    places
        .iter()
        .find(|d| missing(d).is_some_and(|m| m.is_empty()))
        .or_else(|| places.iter().find(|d| d.join("manifest.toml").is_file()))
        .cloned()
}

fn problem(models: &Path) -> Option<String> {
    let Some(missing) = missing(models) else {
        return Some("The library's models folder has no model list (manifest.toml)".into());
    };
    if !missing.is_empty() {
        return Some(format!("Missing models: {}", missing.join(", ")));
    }
    if !jobs::analyser_path().is_ok_and(|p| p.is_file()) {
        return Some("The analyser program is missing beside the app".into());
    }
    None
}

#[tauri::command(async)]
fn status(app: Shared<App>) -> Reply<Status> {
    let folders = app.folders();
    Ok(Status {
        library: lock(&app.library).dir().display().to_string(),
        problem: problem(&folders.models),
        device: folders.device().into(),
        models: folders.models.display().to_string(),
        nvidia: folders.nvidia.map(|p| p.display().to_string()),
    })
}

#[derive(Serialize, TS)]
struct ModelFile {
    name: String,
    /// The part of the app that needs it, or `None` if the app doesn't run it.
    used_for: Option<String>,
    file: String,
    /// Its size on disk, or `None` if it isn't there.
    bytes: Option<u64>,
    /// Whether `vball models` can download it as it is.
    downloadable: bool,
}

fn used_for(name: &str) -> Option<&'static str> {
    if BALL_POOL.contains(&name) {
        Some("Finding the ball")
    } else if name == PLAYER_MODEL {
        Some("Finding players")
    } else if name == POSE_MODEL {
        Some("Technique")
    } else if [POSE3D_MODEL, SEGMENT_MODEL].contains(&name) {
        Some("Reconstruction")
    } else if vball_vision::motion::MODELS.contains(&name) {
        Some("How players move")
    } else if name == "gfpgan-v1.4" {
        Some("Faces of players built from footage")
    } else if vball_vision::face::MODELS.contains(&name) {
        Some("Guessing who players are")
    } else {
        None
    }
}

/// Every model in the list, and whether its file is there.
#[tauri::command(async)]
fn model_files(app: Shared<App>) -> Reply<Vec<ModelFile>> {
    let dir = app.folders().models;
    let manifest = Manifest::read(&dir).map_err(say)?;
    let rally = events::rally_model_path();
    let rally = ModelFile {
        name: "rally finder".into(),
        used_for: Some("Finding rallies".into()),
        file: "rally.json".into(),
        bytes: std::fs::metadata(rally).ok().map(|f| f.len()),
        downloadable: false,
    };
    let mut files: Vec<ModelFile> = manifest
        .model
        .iter()
        .map(|m| ModelFile {
            name: m.name.clone(),
            used_for: used_for(&m.name).map(Into::into),
            file: m.file.clone(),
            bytes: std::fs::metadata(dir.join(&m.file)).ok().filter(|f| f.is_file()).map(|f| f.len()),
            downloadable: m.url.is_some(),
        })
        .collect();
    files.push(rally);
    Ok(files)
}

/// The names of the models whose files aren't the ones the list describes. Reads every file.
#[tauri::command(async)]
fn check_models(app: Shared<App>) -> Reply<Vec<String>> {
    let dir = app.folders().models;
    let manifest = Manifest::read(&dir).map_err(say)?;
    Ok(manifest
        .model
        .iter()
        .filter(|m| dir.join(&m.file).is_file() && m.verified_path(&dir).is_err())
        .map(|m| m.name.clone())
        .collect())
}

/// Runs the models with NVIDIA's libraries in this folder or, without one, goes back to the default.
#[tauri::command(async)]
fn set_nvidia(app: Shared<App>, path: Option<PathBuf>) -> Reply<()> {
    if path.is_some() && find_nvidia(path.as_slice()).is_none() {
        return Err("NVIDIA's CUDA 13 and cuDNN libraries aren't in that folder".into());
    }
    let mut settings = lock(&app.settings);
    settings.nvidia = path;
    let text = serde_json::to_vec_pretty(&*settings).map_err(say)?;
    std::fs::write(&app.settings_file, text).map_err(say)
}

#[tauri::command(async)]
fn list_videos(app: Shared<App>) -> Reply<Vec<Entry>> {
    lock(&app.library).list().map_err(say)
}

#[derive(Serialize, TS)]
struct Added {
    path: String,
    error: Option<String>,
}

const VIDEO_TYPES: [&str; 6] = ["mp4", "mov", "mkv", "m4v", "avi", "webm"];

/// A folder stands for the videos directly inside it.
fn expand(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(&p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|f| {
                    f.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| VIDEO_TYPES.contains(&e.to_ascii_lowercase().as_str()))
                })
                .collect();
            inside.sort();
            out.extend(inside);
        } else {
            out.push(p);
        }
    }
    out
}

#[tauri::command(async)]
fn add_videos(handle: tauri::AppHandle, paths: Vec<PathBuf>) -> Reply<Vec<Added>> {
    let app = handle.state::<App>();
    Ok(expand(paths)
        .into_iter()
        .map(|p| {
            let result = import(&mut lock(&app.library), &p);
            if let Ok(id) = &result {
                people::queue_court(&handle, *id);
            }
            Added { error: result.err().map(say), path: p.display().to_string() }
        })
        .collect())
}

#[tauri::command(async)]
fn control(app: Shared<App>, id: i64, action: String) -> Reply<()> {
    let mut runner = lock(&app.runner);
    let mut library = lock(&app.library);
    let entry = library.get(id).map_err(say)?;
    let state = entry.job.state;
    let running = state == State::Running;
    match action.as_str() {
        // A running job stops itself at the end of its segment.
        "pause" if running => library.request(id, Some(Request::Pause)),
        "cancel" if running => library.request(id, Some(Request::Cancel)),
        "pause" if state == State::Queued => library.set_state(id, State::Paused, None),
        "cancel" if matches!(state, State::Queued | State::Paused) => {
            library.set_state(id, State::Cancelled, None)
        }
        // It finished just before the button was pressed, and stays finished.
        "pause" | "cancel" => Ok(()),
        "resume" => library
            .request(id, None)
            .and_then(|()| library.set_state(id, State::Queued, None)),
        "reanalyse" if running || state == State::Queued => return Err("It is already being analysed".into()),
        // Refused where it couldn't finish, so that what was found before is kept.
        "reanalyse" => {
            if !Path::new(&entry.video.path).is_file() {
                return Err(format!("The video is no longer at {}", entry.video.path));
            }
            if let Some(problem) = problem(&app.folders().models) {
                return Err(format!("Analysis can't run. {problem}"));
            }
            lock(&app.reader).forget(id);
            lock(&app.players).forget(id);
            lock(&app.builder).forget(id);
            library.start_over(id)
        }
        "remove" => {
            runner.kill(id);
            lock(&app.reader).forget(id);
            lock(&app.players).forget(id);
            lock(&app.builder).forget(id);
            library.remove(id)
        }
        _ => return Err("unknown action".into()),
    }
    .map_err(say)
}

#[derive(Serialize, TS)]
struct Playback {
    path: String,
    /// The copy made for playback, rather than the original.
    is_copy: bool,
}

#[tauri::command(async)]
fn playback(app: Shared<App>, handle: tauri::AppHandle, id: i64) -> Reply<Playback> {
    let library = lock(&app.library);
    let copy = library.proxy_path(id);
    let is_copy = copy.is_file();
    let path = if is_copy {
        copy
    } else {
        PathBuf::from(library.get(id).map_err(say)?.video.path)
    };
    // The interface may read this one file and nothing else.
    handle
        .asset_protocol_scope()
        .allow_file(&path)
        .map_err(say)?;
    Ok(Playback {
        path: path.display().to_string(),
        is_copy,
    })
}

#[tauri::command(async)]
fn segments(app: Shared<App>, id: i64) -> Reply<Vec<Segment>> {
    lock(&app.library).segments(id).map_err(say)
}

/// One segment as bytes, little-endian: counts of pictures, balls, people, and
/// how long a box stays up in ms or 0 for the usual (`u32`), then each picture's time in ms (`f64`), then six `f32` for each
/// ball position (picture, x, y, votes, filled in, 0) and eight for each person box
/// (picture, x1, y1, x2, y2, score, person or 0, how sure from 0 to 100).
#[tauri::command(async)]
fn tracks(app: Shared<App>, id: i64, n: u32) -> Reply<tauri::ipc::Response> {
    // The ball and the boxes come from the versions chosen for them.
    let library = people::own_library(&app)?;
    let theirs = |step| versions::is_own(&library, id, step).map(|own| !own).map_err(say);
    let (their_ball, their_people) = (theirs("ball")?, theirs("people")?);
    let other = if their_ball || their_people {
        versions::active(&library, id).map_err(say)?
    } else {
        None
    };
    let (t, who, chosen) = {
        let library = lock(&app.library);
        let t = library.read_segment(id, n).map_err(say)?;
        (
            t,
            library.identity_segment(id, n).map_err(say)?,
            library.ball(id).map_err(say)?,
        )
    };
    // Picture, x, y, models that saw it, and whether it was filled in.
    let balls: Vec<[f32; 5]> = match chosen {
        // The one ball being played, once the match has been worked out.
        Some(ball) => {
            let first = t.times_ms.first().map_or(0, |&ms| ms as u32);
            let from = ball.partition_point(|b| b.0 < first);
            ball[from..]
                .iter()
                .filter_map(|&(ms, x, y, votes, estimated)| {
                    let frame = t.times_ms.binary_search(&i64::from(ms)).ok()?;
                    Some([
                        frame as f32,
                        x,
                        y,
                        f32::from(votes),
                        f32::from(u8::from(estimated)),
                    ])
                })
                .collect()
        }
        None => t
            .balls
            .iter()
            .filter(|b| b.source == POOLED)
            .map(|b| [b.frame as f32, b.x, b.y, b.votes as f32, 0.0])
            .collect(),
    };
    let mut boxes: Vec<[f32; 8]> = t
        .people
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (person, sure) = who.get(i).copied().unwrap_or_default();
            [p.frame as f32, p.x1, p.y1, p.x2, p.y2, p.score, person as f32, sure as f32]
        })
        .collect();
    let mut balls = balls;
    // Zero leaves the screen its own time for keeping a box up.
    let mut box_hold_ms = 0;
    if let Some(x) = &other {
        let seen = versions::seen_at(x, &t.times_ms);
        if their_ball {
            balls = seen
                .balls
                .into_iter()
                .map(|(frame, x, y, filled)| [frame as f32, x, y, 0.0, f32::from(u8::from(filled))])
                .collect();
        }
        if their_people {
            box_hold_ms = seen.box_hold_ms as usize;
            // A file says who each box is without saying how sure it is.
            boxes = seen
                .boxes
                .into_iter()
                .map(|(frame, [x1, y1, x2, y2], person)| [frame as f32, x1, y1, x2, y2, 1.0, f32::from(person), 100.0])
                .collect();
        }
    }
    // Holes filled in between sightings, where that is asked for.
    let asked = |step| versions::interpolating(&library, id, step).map_err(say);
    let (fill_ball, fill_people) = (asked("ball")?, asked("people")?);
    if fill_ball || fill_people {
        let video = library.get(id).map_err(say)?.video;
        let aspect = video.height as f32 / video.width as f32;
        // The ball is only filled in during a rally.
        if fill_ball && let Some(game) = events::saved(&library, id).map_err(say)? {
            let rallies: Vec<(i64, i64)> = game.rallies.iter().filter(|r| !r.void).map(|r| (r.from_ms, r.to_ms)).collect();
            interpolate::ball(&mut balls, &t.times_ms, &rallies, aspect);
        }
        if fill_people {
            // As long as the screen holds a box, which zero leaves to it.
            let hold = if box_hold_ms == 0 { 100 } else { box_hold_ms as i64 };
            interpolate::boxes(&mut boxes, &t.times_ms, hold, aspect);
        }
    }
    // Players gliding between sightings, and guessed at where they aren't seen.
    let (smooth, predict) = versions::moving(&library, id).map_err(say)?;
    if (smooth || predict) && !t.times_ms.is_empty() {
        let (from, to) = (t.times_ms[0] - motion::LINE_MS, t.times_ms[t.times_ms.len() - 1] + motion::LINE_MS);
        let mut seen = match other.as_ref().filter(|_| their_people) {
            Some(x) => motion::seen_in_file(x, from, to),
            None => motion::seen_in_tracks(&lock(&app.library), id, from, to).map_err(say)?,
        };
        if smooth {
            seen = seen.into_iter().map(|(person, path)| (person, path.steadied())).collect();
        }
        let video = library.get(id).map_err(say)?.video;
        let hold = if box_hold_ms == 0 { 100 } else { box_hold_ms as i64 };
        motion::over_drawing(&mut boxes, &t.times_ms, &seen, smooth, predict, hold, video.height as f32 / video.width as f32);
    }
    // The user's keyframes go over everything.
    let keyed = versions::keyframes(&library, id).map_err(say)?;
    if !keyed.is_empty() {
        let hold = if box_hold_ms == 0 { 100 } else { box_hold_ms as i64 };
        keyed.over_drawing(&mut balls, &mut boxes, &t.times_ms, hold);
    }
    let mut out = Vec::new();
    for count in [t.times_ms.len(), balls.len(), boxes.len(), box_hold_ms] {
        out.extend((count as u32).to_le_bytes());
    }
    for &ms in &t.times_ms {
        out.extend((ms as f64).to_le_bytes());
    }
    let mut floats = |values: &[f32]| values.iter().for_each(|v| out.extend(v.to_le_bytes()));
    for [frame, x, y, votes, estimated] in balls {
        floats(&[frame, x, y, votes, estimated, 0.0]);
    }
    for b in &boxes {
        floats(b);
    }
    Ok(tauri::ipc::Response::new(out))
}

/// Called once the interface has drawn the library, to time start-up.
#[tauri::command(async)]
fn ui_ready(app: Shared<App>) -> u64 {
    let ms = app.started.elapsed().as_millis() as u64;
    eprintln!("interface ready after {ms} ms");
    ms
}

fn open_window(app: &tauri::App) -> tauri::Result<()> {
    let config = &app.config().app.windows[0];
    #[allow(unused_mut)]
    let mut window = tauri::WebviewWindowBuilder::from_config(app.handle(), config)?;
    #[cfg(all(windows, feature = "testing"))]
    if let Ok(port) = std::env::var("VBALL_TEST_PORT") {
        // The first switches are the ones the webview gets when nothing is set. The last keeps
        // it drawing while it is off the screen, and quiet.
        window = window.additional_browser_args(&format!(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --remote-debugging-port={port} --mute-audio"
        ));
        // Out of the way of whoever is using the computer, unless they ask to watch. A place off
        // every screen is ignored while a window is being made, so it is moved before it is shown,
        // and showing it the usual way would take the keyboard from them.
        if std::env::var_os("VBALL_TEST_SHOW").is_none() {
            let made = window
                .maximized(false)
                .focused(false)
                .skip_taskbar(true)
                .visible(false)
                .build()?;
            #[link(name = "user32")]
            unsafe extern "system" {
                fn SetWindowPos(
                    window: *mut std::ffi::c_void,
                    after: *mut std::ffi::c_void,
                    x: i32,
                    y: i32,
                    width: i32,
                    height: i32,
                    flags: u32,
                ) -> i32;
            }
            const NO_SIZE: u32 = 0x1;
            const NO_ORDER: u32 = 0x4;
            const NO_ACTIVATE: u32 = 0x10;
            const SHOW: u32 = 0x40;
            // SAFETY: the window was made just above, on this thread.
            unsafe {
                SetWindowPos(
                    made.hwnd()?.0,
                    std::ptr::null_mut(),
                    -20000,
                    -20000,
                    0,
                    0,
                    NO_SIZE | NO_ORDER | NO_ACTIVATE | SHOW,
                );
            }
            return Ok(());
        }
    }
    window.build()?;
    Ok(())
}

fn main() {
    let started = Instant::now();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |handle| {
            let dir = match std::env::var_os("VBALL_LIBRARY") {
                Some(d) => PathBuf::from(d),
                None => {
                    let dir = handle.path().app_local_data_dir()?.join("library");
                    if let Err(e) = manifest::move_models(&dir) {
                        eprintln!("the models are still beside the library: {e:#}");
                    }
                    dir
                }
            };
            let library = Library::open(&dir)?;
            Runner::recover(&library)?;
            let settings_file = dir.join("settings.json");
            let settings = std::fs::read(&settings_file)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            handle.manage(App {
                library: Mutex::new(library),
                runner: Mutex::new(Runner::default()),
                reader: Mutex::new(technique::Reader::new(technique::Reads::Poses)),
                players: Mutex::new(technique::Reader::new(technique::Reads::Players)),
                builder: Mutex::default(),
                settings: Mutex::new(settings),
                settings_file,
                started,
                identifying: Mutex::default(),
                courts: Mutex::default(),
                matches: game::Cache::default(),
                worked_out: Mutex::default(),
                seasons: Default::default(),
                exporter: Default::default(),
            });
            open_window(handle)?;
            let handle = handle.handle().clone();
            let behind = handle.clone();
            std::thread::spawn(move || game::catch_up(&behind));
            std::thread::spawn(move || {
                loop {
                    let app = handle.state::<App>();
                    let folders = app.folders();
                    if problem(&folders.models).is_none() {
                        let mut runner = lock(&app.runner);
                        if let Err(e) = runner.step(&lock(&app.library), &folders) {
                            eprintln!("job queue: {e:#}");
                        }
                        // Printed once per start, so that tests can find the process.
                        static LAST: std::sync::atomic::AtomicU32 =
                            std::sync::atomic::AtomicU32::new(0);
                        let now = runner.process_id().unwrap_or(0);
                        if LAST.swap(now, std::sync::atomic::Ordering::Relaxed) != now && now != 0 {
                            eprintln!("analyser started, process {now}");
                        }
                        drop(runner);
                        let dir = lock(&app.library).dir().to_path_buf();
                        lock(&app.players).step(&dir, &folders, now != 0);
                        lock(&app.reader).step(&dir, &folders, now != 0);
                    }
                    let analysing = lock(&app.runner).process_id().is_some();
                    let dir = lock(&app.library).dir().to_path_buf();
                    lock(&app.builder).step(&dir, &folders, analysing);
                    std::thread::sleep(Duration::from_millis(300));
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            status,
            model_files,
            check_models,
            set_nvidia,
            list_videos,
            add_videos,
            control,
            playback,
            segments,
            tracks,
            ui_ready,
            people::people,
            people::say_about,
            people::court_get,
            people::court_save,
            people::court_find,
            people::court_picture,
            game::game,
            game::game_edit,
            game::game_undo,
            game::scene,
            reconstruction::reconstruction,
            reconstruction::reconstruction_progress,
            reconstruction::reconstruction_ahead,
            reconstruction::player_views,
            reconstruction::reconstruction_retry,
            reconstruction::set_look,
            setter::setter_study,
            setter::play_layouts,
            setter::setter_progress,
            setter::setter_retry,
            setter::plays,
            game::court_lines,
            report::version_steps,
            report::choose_step,
            report::set_interpolation,
            report::set_moving,
            report::keyframes,
            report::set_keyframe,
            report::remove_keyframe,
            report::report,
            report::export_stats,
            report::export_external,
            report::import_external,
            report::external_structure,
            report::versions,
            report::select_version,
            report::remove_version,
            season::teams,
            season::add_team,
            season::save_team,
            season::remove_team,
            season::roster,
            season::save_player,
            season::import_roster,
            season::read_table,
            season::forget_player,
            season::match_lines,
            season::match_line,
            season::match_preview,
            season::set_match_winner,
            season::save_match_info,
            season::filmed,
            season::draft_group,
            season::save_group,
            season::ungroup,
            season::suggest,
            season::look_at_players,
            season::name_players,
            season::season_report,
            season::people_known,
            season::players,
            season::career,
            season::export_season,
            season::coach,
            season::backup,
            season::restore,
            export::playlists,
            export::add_playlist,
            export::rename_playlist,
            export::remove_playlist,
            export::add_to_playlist,
            export::remove_playlist_item,
            export::order_playlist,
            export::start_export,
            export::export_state,
            export::stop_export,
            technique::technique,
            technique::technique_progress,
            technique::technique_retry,
            technique::technique_clip
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_model_list_does_not_hide_the_models() {
        let root = std::env::temp_dir().join(format!("vball-models-{}", std::process::id()));
        let (bare, full) = (root.join("bare"), root.join("full"));
        for dir in [&bare, &full] {
            std::fs::create_dir_all(dir).unwrap();
            let list = include_str!("../../models/manifest.toml");
            std::fs::write(dir.join("manifest.toml"), list).unwrap();
        }
        let manifest = Manifest::read(&full).unwrap();
        for name in BALL_POOL.iter().chain([&PLAYER_MODEL]) {
            std::fs::write(full.join(&manifest.get(name).unwrap().file), []).unwrap();
        }

        let found = find_models(&[bare.clone(), full.clone()]);
        assert_eq!(found, Some(full));
        assert_eq!(find_models(std::slice::from_ref(&bare)), Some(bare));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Writes the TypeScript types the interface uses, from the Rust ones.
    #[test]
    fn typescript_types() {
        let out = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/src/bindings");
        let config = ts_rs::Config::new()
            .with_out_dir(out)
            .with_large_int("number");
        Entry::export_all(&config).unwrap();
        Segment::export_all(&config).unwrap();
        Status::export_all(&config).unwrap();
        ModelFile::export_all(&config).unwrap();
        Added::export_all(&config).unwrap();
        Playback::export_all(&config).unwrap();
        people::People::export_all(&config).unwrap();
        game::MatchState::export_all(&config).unwrap();
        game::Scene::export_all(&config).unwrap();
        reconstruction::Reconstruction::export_all(&config).unwrap();
        reconstruction::Building::export_all(&config).unwrap();
        setter::SetterView::export_all(&config).unwrap();
        setter::PlayItem::export_all(&config).unwrap();
        vball_analyser::reconstruct::setter::Layouts::export_all(&config).unwrap();
        vball_analyser::reconstruct::setter::Aim::export_all(&config).unwrap();
        game::CourtLines::export_all(&config).unwrap();
        report::ReportState::export_all(&config).unwrap();
        technique::TechniqueState::export_all(&config).unwrap();
        technique::Reading::export_all(&config).unwrap();
        technique::PoseClip::export_all(&config).unwrap();

        vball_analyser::versions::VersionInfo::export_all(&config).unwrap();
        vball_analyser::versions::StepInfo::export_all(&config).unwrap();
        vball_analyser::keyframes::Keyframes::export_all(&config).unwrap();
        season::Line::export_all(&config).unwrap();
        season::MatchPreview::export_all(&config).unwrap();
        vball_analyser::group::Draft::export_all(&config).unwrap();
        vball_store::Part::export_all(&config).unwrap();
        vball_analyser::season::Season::export_all(&config).unwrap();
        vball_analyser::career::Players::export_all(&config).unwrap();
        vball_analyser::career::Career::export_all(&config).unwrap();
        vball_analyser::season::Suggestions::export_all(&config).unwrap();
        vball_analyser::season::Named::export_all(&config).unwrap();
        vball_stats::coach::Coach::export_all(&config).unwrap();
        vball_stats::coach::Choices::export_all(&config).unwrap();
        vball_store::Team::export_all(&config).unwrap();
        vball_store::RosterEntry::export_all(&config).unwrap();
        vball_store::Playlist::export_all(&config).unwrap();
        vball_store::Shot::export_all(&config).unwrap();
        vball_analyser::highlight::ExportOptions::export_all(&config).unwrap();
        export::Export::export_all(&config).unwrap();
        vball_events::game::Edit::export_all(&config).unwrap();
        vball_events::period::Period::export_all(&config).unwrap();
    }
}
