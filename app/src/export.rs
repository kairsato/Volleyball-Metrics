//! Playlists, and writing moments to video files in the background.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{Manager, State as Shared};
use ts_rs::TS;
use vball_analyser::highlight::{self, ExportOptions};
use vball_store::{Playlist, Shot};

use crate::people::own_library;
use crate::{App, Reply, lock, say};

#[tauri::command(async)]
pub fn playlists(app: Shared<App>) -> Reply<Vec<Playlist>> {
    own_library(&app)?.playlists().map_err(say)
}

#[tauri::command(async)]
pub fn add_playlist(app: Shared<App>, name: String) -> Reply<i64> {
    own_library(&app)?.add_playlist(&name).map_err(say)
}

#[tauri::command(async)]
pub fn rename_playlist(app: Shared<App>, id: i64, name: String) -> Reply<()> {
    own_library(&app)?.rename_playlist(id, &name).map_err(say)
}

#[tauri::command(async)]
pub fn remove_playlist(app: Shared<App>, id: i64) -> Reply<()> {
    own_library(&app)?.remove_playlist(id).map_err(say)
}

/// Returns how many weren't in it already.
#[tauri::command(async)]
pub fn add_to_playlist(app: Shared<App>, id: i64, shots: Vec<Shot>) -> Reply<u32> {
    own_library(&app)?.add_to_playlist(id, &shots).map_err(say)
}

#[tauri::command(async)]
pub fn remove_playlist_item(app: Shared<App>, item: i64) -> Reply<()> {
    own_library(&app)?.remove_playlist_item(item).map_err(say)
}

#[tauri::command(async)]
pub fn order_playlist(app: Shared<App>, id: i64, items: Vec<i64>) -> Reply<()> {
    own_library(&app)?.order_playlist(id, &items).map_err(say)
}

/// The export being made, or the last one.
#[derive(Serialize, TS, Clone)]
pub struct Export {
    /// What is being exported, as the user knows it.
    title: String,
    /// The file or folder it goes to.
    file: String,
    /// From 0 to 1.
    done: f64,
    running: bool,
    /// Faces were blurred in some of it.
    blurred: bool,
    stopped: bool,
    error: Option<String>,
}

#[derive(Default)]
pub struct Exporter {
    now: Mutex<Option<Export>>,
    stop: AtomicBool,
}

impl Exporter {
    pub fn running(&self) -> bool {
        lock(&self.now).as_ref().is_some_and(|e| e.running)
    }
}

/// A folder of this name that isn't there yet.
fn fresh(folder: &Path, name: &str) -> PathBuf {
    let name = match highlight::file_name(name) {
        n if n.is_empty() => "Export".to_string(),
        n => n,
    };
    (1..)
        .map(|n| folder.join(if n == 1 { name.clone() } else { format!("{name} ({n})") }))
        .find(|p| !p.exists())
        .expect("one of them is free")
}

/// Starts writing the moments. `to` is the file, or for a file each the folder
/// that a new folder of them goes in.
#[tauri::command(async)]
pub fn start_export(
    handle: tauri::AppHandle,
    title: String,
    shots: Vec<Shot>,
    to: PathBuf,
    options: ExportOptions,
) -> Reply<Export> {
    let app = handle.state::<App>();
    let library = own_library(&app)?;
    let models = app.folders().models;
    let out = if options.separate { fresh(&to, &title) } else { to };
    let export = Export {
        title,
        file: out.display().to_string(),
        done: 0.0,
        running: true,
        blurred: false,
        stopped: false,
        error: None,
    };
    {
        let mut now = lock(&app.exporter.now);
        if now.as_ref().is_some_and(|e| e.running) {
            return Err("Wait for the export under way to finish, or stop it, first".into());
        }
        app.exporter.stop.store(false, Ordering::Relaxed);
        *now = Some(export.clone());
    }
    std::thread::spawn(move || {
        let app = handle.state::<App>();
        let exporter = &app.exporter;
        // A slip in making it must not leave it looking as if it still runs.
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            highlight::make(&library, &shots, &out, &options, &models, &mut |done| {
                if let Some(e) = lock(&exporter.now).as_mut() {
                    e.done = done;
                }
                !exporter.stop.load(Ordering::Relaxed)
            })
            .map_err(say)
        }))
        .unwrap_or_else(|_| Err("the export failed unexpectedly".into()));
        if let Some(e) = lock(&exporter.now).as_mut() {
            e.running = false;
            match made {
                Ok(blurred) => (e.done, e.blurred) = (1.0, blurred),
                Err(_) if exporter.stop.load(Ordering::Relaxed) => e.stopped = true,
                Err(why) => e.error = Some(why),
            }
        }
    });
    Ok(export)
}

#[tauri::command(async)]
pub fn export_state(app: Shared<App>) -> Option<Export> {
    lock(&app.exporter.now).clone()
}

#[tauri::command(async)]
pub fn stop_export(app: Shared<App>) {
    app.exporter.stop.store(true, Ordering::Relaxed);
}
