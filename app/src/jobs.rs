//! Runs one analyser at a time and starts it again if it dies.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use anyhow::{Context, Result};
use vball_store::{Library, State};

use crate::Folders;

/// Starts in a row that may end without saving anything before a job is given up.
const ATTEMPTS: u32 = 3;

struct Running {
    id: i64,
    child: Child,
    /// Segments saved when it started.
    had: usize,
}

#[derive(Default)]
pub struct Runner {
    running: Option<Running>,
    /// The job that last died, and how often in a row without progress.
    failures: (i64, u32),
}

impl Runner {
    /// Jobs left marked as running belonged to a program that has gone.
    pub fn recover(library: &Library) -> Result<()> {
        for e in library.list()? {
            if e.job.state == State::Running {
                library.set_state(e.video.id, State::Queued, None)?;
                library.request(e.video.id, None)?;
            }
        }
        Ok(())
    }

    pub fn step(&mut self, library: &Library, folders: &Folders) -> Result<()> {
        if let Some(r) = &mut self.running {
            if r.child.try_wait()?.is_none() {
                return Ok(());
            }
            let (id, had) = (r.id, r.had);
            self.running = None;
            self.ended(library, id, had)?;
        }
        // Oldest first; the list is newest first.
        let next = library
            .list()?
            .into_iter()
            .rev()
            .find(|e| e.job.state == State::Queued);
        if let Some(e) = next {
            let id = e.video.id;
            match self.start(library, folders, id) {
                Ok(r) => self.running = Some(r),
                Err(err) => library.set_state(id, State::Failed, Some(&format!("{err:#}")))?,
            }
        }
        Ok(())
    }

    /// The analyser records how it finished. A job still marked running means it
    /// was killed or crashed.
    fn ended(&mut self, library: &Library, id: i64, had: usize) -> Result<()> {
        let Ok(e) = library.get(id) else {
            return Ok(()); // Removed meanwhile.
        };
        if e.job.state != State::Running {
            return Ok(());
        }
        let progressed = library.segments(id)?.len() > had;
        let count = if progressed || self.failures.0 != id {
            1
        } else {
            self.failures.1 + 1
        };
        self.failures = (id, count);
        if count < ATTEMPTS {
            library.set_state(
                id,
                State::Queued,
                Some("The analyser stopped. Starting it again"),
            )
        } else {
            library.set_state(
                id,
                State::Failed,
                Some("The analyser stopped three times without getting further. Its log is in the library folder, under logs"),
            )
        }
    }

    fn start(&self, library: &Library, folders: &Folders, id: i64) -> Result<Running> {
        let had = library.segments(id)?.len();
        let mut command = analyser(library.dir(), folders, id)?;
        command.stdout(Stdio::null());
        library.set_state(id, State::Running, Some("Starting"))?;
        let child = command.spawn().context("starting the analyser")?;
        Ok(Running { id, child, had })
    }

    /// Ends the analyser if it is working on `id`, losing only its unsaved segment.
    pub fn kill(&mut self, id: i64) {
        if self.running.as_ref().is_some_and(|r| r.id == id)
            && let Some(mut r) = self.running.take()
        {
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    }

    pub fn process_id(&self) -> Option<u32> {
        self.running.as_ref().map(|r| r.child.id())
    }
}

/// The analyser, set up to work on one video of the library in `dir`: below
/// normal priority, ending if the app does, its messages kept in the video's log.
pub fn analyser(dir: &Path, folders: &Folders, id: i64) -> Result<Command> {
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs)?;
    let log = File::options()
        .create(true)
        .append(true)
        .open(logs.join(format!("{id}.log")))?;
    let mut command = Command::new(analyser_path()?);
    command
        .arg("--library")
        .arg(dir)
        .arg("--video")
        .arg(id.to_string())
        .arg("--models")
        .arg(&folders.models)
        .arg("--device")
        .arg(folders.device())
        .arg("--die-with-stdin")
        .stdin(Stdio::piped())
        .stderr(log);
    if let Some(nvidia) = &folders.nvidia {
        command.arg("--nvidia").arg(nvidia);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const BELOW_NORMAL: u32 = 0x0000_4000;
        const NO_WINDOW: u32 = 0x0800_0000;
        // Playback in the app comes before analysis.
        command.creation_flags(BELOW_NORMAL | NO_WINDOW);
    }
    Ok(command)
}

/// The analyser is installed beside the app.
pub fn analyser_path() -> Result<PathBuf> {
    let app = std::env::current_exe()?;
    Ok(app.with_file_name(format!("vball-analyser{}", std::env::consts::EXE_SUFFIX)))
}
