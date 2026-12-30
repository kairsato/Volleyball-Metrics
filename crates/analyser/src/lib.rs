//! The analysis pipeline: video in, tracks in the library out.
//!
//! One thread decodes, each model has a thread of its own, and the calling
//! thread collects results and saves them a segment at a time. Queues between
//! them are short, so memory stays flat however long the video is.

mod combine;
pub mod career;
pub mod court;
pub mod events;
pub mod external;
pub mod group;
pub mod highlight;
pub mod identify;
pub mod interpolate;
pub mod keyframes;
pub mod motion;
pub mod recognise;
pub mod reconstruct;
mod manual;
pub mod season;
pub mod stats;
pub mod technique;
pub mod versions;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use vball_core::ball::{BALL_POOL, Det, PLAYER_MODEL, agreed};
use vball_core::tracks::{BallRow, Look, POOLED, PersonRow, Tracks};
use vball_media::Frame;
use vball_store::{Library, NewVideo, Request, State};
use vball_vision::ball::{self, BallModel};
use vball_vision::look;
use vball_vision::manifest::Manifest;
use vball_vision::players::{Found, PlayerModel};
use vball_vision::runtime::{Device, Runtime, has_nvidia_libraries};

/// Pictures handed to the models at a time: one pass of the nine-frame ball
/// models, three of the three-frame one.
const CHUNK: usize = 9;
/// Pictures in a saved segment. A multiple of `CHUNK`, so that a job resumed at
/// a segment boundary feeds the models exactly as an uninterrupted one does.
const SEGMENT: usize = 60 * CHUNK;
/// Chunks each model may fall behind the decoder.
const QUEUE: usize = 2;
/// How often players are looked for, per second of video.
const PLAYER_RATE: f64 = 12.0;

#[derive(Clone, Debug)]
pub struct Options {
    /// Folder with `manifest.toml` and the model files.
    pub models: PathBuf,
    /// Folder holding NVIDIA's libraries, for `Device::Cuda`.
    pub nvidia: Option<PathBuf>,
    pub device: Device,
    /// Also make the copy used for playback.
    pub proxy: bool,
}

/// Makes the FFmpeg processes started from here end when this one does, however
/// it ends. Call it once, from a program that runs `analyse`.
#[cfg(windows)]
pub fn take_children_with_us() -> Result<()> {
    let job = win32job::Job::create()?;
    let mut info = job.query_extended_limit_info()?;
    info.limit_kill_on_job_close();
    job.set_extended_limit_info(&info)?;
    job.assign_current_process()?;
    // Closing the job would end this process too, so it stays open until exit.
    std::mem::forget(job);
    Ok(())
}

#[cfg(not(windows))]
pub fn take_children_with_us() -> Result<()> {
    Ok(())
}

/// The first of `candidates` that holds NVIDIA's libraries.
pub fn find_nvidia(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|d| has_nvidia_libraries(d)).cloned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Paused,
    Cancelled,
}

/// Adds a video to the library, after checking that it can be analysed.
pub fn import(library: &mut Library, path: &Path) -> Result<i64> {
    let path = std::path::absolute(path)?;
    let info = vball_media::probe(&path)?;
    if info.is_hdr() {
        bail!("this is HDR video, which can't be analysed yet. Record in SDR, or convert it first");
    }
    // The container's start time and the first picture's can differ.
    let first = vball_media::stream(&path, None, 16, 16)?
        .read()?
        .context("the video has no pictures")?;
    library.add(
        &path,
        &NewVideo {
            width: info.analysis_size().0,
            height: info.analysis_size().1,
            fps: info.fps,
            duration_s: info.duration_s,
            start_s: first.t_ms as f64 / 1000.0,
        },
    )
}

struct Chunk {
    /// Position of the first picture within its segment.
    offset: usize,
    frames: Vec<Frame>,
}

enum Message {
    Times(usize, Vec<i64>),
    Ball(usize, usize, Vec<Option<Det>>),
    /// Pictures looked at, by position in the chunk.
    People(usize, Vec<(usize, Found, Look)>),
    Failed(anyhow::Error),
}

#[derive(Default)]
struct Pending {
    times: Option<Vec<i64>>,
    balls: [Option<Vec<Option<Det>>>; BALL_POOL.len()],
    people: Option<Vec<(usize, Found, Look)>>,
}

impl Pending {
    fn complete(&self) -> bool {
        self.times.is_some() && self.people.is_some() && self.balls.iter().all(Option::is_some)
    }

    /// Adds this chunk's results to the segment being built.
    fn add_to(self, tracks: &mut Tracks, width: u32, height: u32) {
        let base = tracks.times_ms.len() as u32;
        let times = self.times.unwrap_or_default();
        for i in 0..times.len() {
            let dets: Vec<Option<Det>> = self
                .balls
                .iter()
                .map(|m| m.as_ref().and_then(|d| d.get(i).copied().flatten()))
                .collect();
            let row = |source: usize, d: Det, votes: u32| BallRow {
                frame: base + i as u32,
                source: source as u8,
                x: d.x,
                y: d.y,
                score: d.score,
                votes: votes as u8,
            };
            if let Some((d, votes)) = agreed(&dets, width, height) {
                tracks.balls.push(row(POOLED as usize, d, votes));
            }
            for (m, d) in dets.iter().enumerate() {
                if let Some(d) = d {
                    tracks.balls.push(row(m + 1, *d, 1));
                }
            }
        }
        for (i, p, look) in self.people.unwrap_or_default() {
            tracks.people.push(PersonRow {
                frame: base + i as u32,
                x1: p.x1,
                y1: p.y1,
                x2: p.x2,
                y2: p.y2,
                score: p.score,
                look,
            });
        }
        tracks.times_ms.extend(times);
    }
}

/// Reads pictures after `after_ms` and hands them out in chunks.
fn decode(
    path: &Path,
    start_s: f64,
    after_ms: Option<i64>,
    (width, height): (u32, u32),
    workers: Vec<SyncSender<(usize, Arc<Chunk>)>>,
    out: &Sender<Message>,
) -> Result<()> {
    let start_ms = (start_s * 1000.0).round() as i64;
    // Seek a little early and drop what was already analysed.
    let seek = after_ms.map(|t| (t as f64 / 1000.0 - 0.25).max(0.0));
    let mut source = vball_media::stream(path, seek, width, height)?;
    let (mut number, mut taken) = (0usize, 0usize);
    loop {
        let mut frames = Vec::with_capacity(CHUNK);
        while frames.len() < CHUNK {
            let Some(mut f) = source.read()? else {
                break;
            };
            f.t_ms -= start_ms;
            if after_ms.is_none_or(|t| f.t_ms > t) {
                frames.push(f);
            }
        }
        if frames.is_empty() {
            return Ok(());
        }
        let last = frames.len() < CHUNK;
        let offset = taken % SEGMENT;
        taken += frames.len();
        if out
            .send(Message::Times(
                number,
                frames.iter().map(|f| f.t_ms).collect(),
            ))
            .is_err()
        {
            return Ok(());
        }
        let chunk = Arc::new(Chunk { offset, frames });
        for worker in &workers {
            // A closed queue means the job is stopping.
            if worker.send((number, chunk.clone())).is_err() {
                return Ok(());
            }
        }
        if last {
            return Ok(());
        }
        number += 1;
    }
}

fn run_ball(
    mut model: Box<dyn BallModel>,
    index: usize,
    (width, height): (u32, u32),
    chunks: Receiver<(usize, Arc<Chunk>)>,
    out: &Sender<Message>,
) -> Result<()> {
    let mut previous: Option<Arc<Chunk>> = None;
    for (number, chunk) in chunks {
        let n = chunk.frames.len();
        let mut pictures: Vec<&[u8]> = Vec::with_capacity(CHUNK);
        // A short last chunk borrows earlier pictures rather than repeating one.
        if let (true, Some(p)) = (n < CHUNK, &previous) {
            let from = p.frames.len().saturating_sub(CHUNK - n);
            pictures.extend(p.frames[from..].iter().map(|f| f.rgb.as_slice()));
        }
        pictures.extend(chunk.frames.iter().map(|f| f.rgb.as_slice()));
        let mut found = model.detect(&pictures, width, height)?;
        let found = found.split_off(found.len() - n);
        if out.send(Message::Ball(number, index, found)).is_err() {
            break;
        }
        previous = Some(chunk);
    }
    Ok(())
}

fn run_players(
    mut model: PlayerModel,
    stride: usize,
    (width, height): (u32, u32),
    chunks: Receiver<(usize, Arc<Chunk>)>,
    out: &Sender<Message>,
) -> Result<()> {
    for (number, chunk) in chunks {
        let mut found = Vec::new();
        for (i, f) in chunk.frames.iter().enumerate() {
            if (chunk.offset + i).is_multiple_of(stride) {
                let boxes = model.detect(&f.rgb, width, height)?;
                found.extend(boxes.into_iter().map(|b| {
                    let seen = look::describe(&f.rgb, width, height, [b.x1, b.y1, b.x2, b.y2]);
                    (i, b, seen)
                }));
            }
        }
        if out.send(Message::People(number, found)).is_err() {
            break;
        }
    }
    Ok(())
}

/// The playback copy being made alongside the analysis.
struct Proxy {
    child: Child,
    part: PathBuf,
    path: PathBuf,
    started: Instant,
}

impl Proxy {
    fn start(source: &Path, path: PathBuf) -> Result<Proxy> {
        let info = vball_media::probe(source)?;
        let part = path.with_extension("part");
        let child = vball_media::spawn_proxy(source, &part, &info, vball_media::has_nvenc())?;
        Ok(Proxy {
            child,
            part,
            path,
            started: Instant::now(),
        })
    }

    /// Puts the file in place if FFmpeg has finished, saying how long it took.
    fn poll(&mut self) -> Result<Option<String>> {
        match self.child.try_wait()? {
            None => Ok(None),
            Some(s) if s.success() => {
                std::fs::rename(&self.part, &self.path)?;
                Ok(Some(format!(
                    "playback copy ready after {:.1} s",
                    self.started.elapsed().as_secs_f64()
                )))
            }
            Some(s) => bail!("making the playback copy failed ({s})"),
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        // Does nothing to a copy that finished, whose part file has been renamed.
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.part);
    }
}

/// The models, and a line naming them that is stored with their results.
struct Models {
    balls: Vec<Box<dyn BallModel>>,
    players: PlayerModel,
    pipeline: String,
}

fn load(options: &Options, size: (u32, u32)) -> Result<Models> {
    let manifest = Manifest::read(&options.models)?;
    let nvidia = options.nvidia.clone().unwrap_or_default();
    let runtime = Runtime::new(options.device, &nvidia)?;
    // Devices differ in the last decimal places, so their results aren't mixed either.
    let mut pipeline = format!("2 {}x{} {:?}", size.0, size.1, options.device);
    let mut named = |name: &str| -> Result<_> {
        let spec = manifest.get(name)?;
        pipeline.push_str(&format!(" {name}:{}", &spec.sha256[..12]));
        Ok(spec)
    };
    let balls = BALL_POOL
        .iter()
        .map(|name| ball::open(named(name)?, &options.models, &runtime))
        .collect::<Result<_>>()?;
    let players = PlayerModel::open(named(PLAYER_MODEL)?, &options.models, &runtime)?;
    Ok(Models {
        balls,
        players,
        pipeline,
    })
}

/// Analyses one video, carrying on from the last saved segment. The job's state
/// in the library is kept up to date, including when this returns an error.
pub fn analyse(
    library: &mut Library,
    id: i64,
    options: &Options,
    log: &mut dyn FnMut(String),
) -> Result<Outcome> {
    library.set_state(id, State::Running, Some("Loading models"))?;
    let result = run_job(library, id, options, log);
    match &result {
        Ok(Outcome::Done) => library.set_state(id, State::Done, None)?,
        Ok(Outcome::Paused) => library.set_state(id, State::Paused, None)?,
        Ok(Outcome::Cancelled) => library.set_state(id, State::Cancelled, None)?,
        Err(e) => library.set_state(id, State::Failed, Some(&format!("{e:#}")))?,
    }
    library.request(id, None)?;
    result
}

/// Reads the pose around each touch, saying how far it has got. The rest of the
/// analysis stands without it, so trouble here is only logged.
fn read_technique(library: &Library, id: i64, options: &Options, log: &mut dyn FnMut(String)) {
    let from = Instant::now();
    let nvidia = options.nvidia.clone().unwrap_or_default();
    let read = technique::extract(library, id, &options.models, &nvidia, options.device, &mut |done, total| {
        let message = format!("Reading technique ({done} of {total} touches)");
        library.set_state(id, State::Running, Some(&message))?;
        Ok(library.requested(id)?.is_none())
    });
    match read {
        Ok(n) => log(format!("technique read for {n} touches in {:.1} s", from.elapsed().as_secs_f64())),
        Err(e) => log(format!("technique not read: {e:#}")),
    }
}

/// Measures the players of a team that is known, to know them again.
fn read_faces(library: &Library, id: i64, options: &Options, log: &mut dyn FnMut(String)) {
    let from = Instant::now();
    let nvidia = options.nvidia.clone().unwrap_or_default();
    let read = recognise::read(library, id, &options.models, &nvidia, options.device, &mut |done, total| {
        let message = format!("Recognising players ({done} of {total} pictures)");
        library.set_state(id, State::Running, Some(&message))?;
        Ok(library.requested(id)?.is_none())
    });
    match read {
        Ok(n) => log(format!("players measured in {n} views in {:.1} s", from.elapsed().as_secs_f64())),
        Err(e) => log(format!("players not measured: {e:#}")),
    }
}

fn stop_for(request: Request) -> Outcome {
    match request {
        Request::Pause => Outcome::Paused,
        Request::Cancel => Outcome::Cancelled,
    }
}

fn run_job(
    library: &mut Library,
    id: i64,
    options: &Options,
    log: &mut dyn FnMut(String),
) -> Result<Outcome> {
    let video = library.get(id)?.video;
    let source = PathBuf::from(&video.path);
    if !source.is_file() {
        bail!("the video is no longer at {}", video.path);
    }
    let size = (video.width, video.height);
    let started = Instant::now();

    // The playback copy starts first, so that it isn't kept waiting by model loading.
    let target = library.proxy_path(id);
    let mut proxy = (options.proxy && !target.exists())
        .then(|| Proxy::start(&source, target))
        .transpose()?;

    let models = load(options, size)?;
    log(format!(
        "models loaded in {:.1} s",
        started.elapsed().as_secs_f64()
    ));
    library.use_pipeline(id, &models.pipeline)?;
    let done = library.segments(id)?;
    let mut next = done.last().map_or(0, |s| s.n + 1);
    let after_ms = done.last().map(|s| s.last_ms);
    library.set_state(id, State::Running, Some("Analysing"))?;
    if let Some(r) = library.requested(id)? {
        return Ok(stop_for(r));
    }

    let stride = (video.fps / PLAYER_RATE).round().max(1.0) as usize;
    let outcome = std::thread::scope(|scope| -> Result<Outcome> {
        let (out, results) = channel();
        let mut queues = Vec::new();
        for (index, model) in models.balls.into_iter().enumerate() {
            let (send, chunks) = sync_channel(QUEUE);
            queues.push(send);
            let out = out.clone();
            scope.spawn(move || {
                if let Err(e) = run_ball(model, index, size, chunks, &out) {
                    let _ = out.send(Message::Failed(e.context(BALL_POOL[index])));
                }
            });
        }
        let (send, chunks) = sync_channel(QUEUE);
        queues.push(send);
        let players = models.players;
        let players_out = out.clone();
        scope.spawn(move || {
            if let Err(e) = run_players(players, stride, size, chunks, &players_out) {
                let _ = players_out.send(Message::Failed(e.context(PLAYER_MODEL)));
            }
        });
        let source = &source;
        scope.spawn(move || {
            if let Err(e) = decode(source, video.start_s, after_ms, size, queues, &out) {
                let _ = out.send(Message::Failed(e));
            }
        });

        let mut pending: BTreeMap<usize, Pending> = BTreeMap::new();
        let mut expected = 0;
        let mut tracks = Tracks::default();
        let session = Instant::now();
        let mut since_save = Instant::now();
        let first_ms = after_ms.unwrap_or(0);
        let mut save = |library: &mut Library,
                        tracks: &mut Tracks,
                        log: &mut dyn FnMut(String)|
         -> Result<()> {
            let Some(&last) = tracks.times_ms.last() else {
                return Ok(());
            };
            let rate = (last - first_ms) as f64 / session.elapsed().as_millis().max(1) as f64;
            let busy = std::mem::replace(&mut since_save, Instant::now()).elapsed();
            library.save_segment(id, next, tracks, busy.as_millis() as i64, rate)?;
            log(format!(
                "segment {next}: to {:.1} s of video, {:.2}x real time, {:.1} s elapsed",
                last as f64 / 1000.0,
                rate,
                started.elapsed().as_secs_f64()
            ));
            next += 1;
            *tracks = Tracks::default();
            Ok(())
        };
        loop {
            if let Some(p) = &mut proxy
                && let Some(note) = p.poll()?
            {
                log(note);
                proxy = None;
            }
            match results.recv_timeout(Duration::from_millis(200)) {
                Ok(Message::Times(n, t)) => pending.entry(n).or_default().times = Some(t),
                Ok(Message::Ball(n, m, d)) => pending.entry(n).or_default().balls[m] = Some(d),
                Ok(Message::People(n, p)) => pending.entry(n).or_default().people = Some(p),
                Ok(Message::Failed(e)) => return Err(e),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
            while pending.get(&expected).is_some_and(Pending::complete) {
                let chunk = pending.remove(&expected).context("just seen")?;
                chunk.add_to(&mut tracks, size.0, size.1);
                expected += 1;
                if tracks.times_ms.len() >= SEGMENT {
                    save(library, &mut tracks, log)?;
                    if let Some(r) = library.requested(id)? {
                        // Returning closes the queues, which stops the threads.
                        return Ok(stop_for(r));
                    }
                }
            }
        }
        if !pending.is_empty() {
            return Err(anyhow!("a model stopped before the end of the video"));
        }
        save(library, &mut tracks, log)?;
        Ok(Outcome::Done)
    })?;

    if outcome == Outcome::Done
        && let Some(mut p) = proxy.take()
    {
        library.set_state(id, State::Running, Some("Finishing the playback copy"))?;
        let note = loop {
            if let Some(note) = p.poll()? {
                break note;
            }
            if let Some(r) = library.requested(id)? {
                return Ok(stop_for(r));
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        log(note);
    }
    if outcome == Outcome::Done {
        library.set_state(id, State::Running, Some("Working out who is who"))?;
        let from = Instant::now();
        match identify::identify(library, id)? {
            Some(s) => log(format!(
                "{} people told apart in {:.1} s",
                s.people.len(),
                from.elapsed().as_secs_f64()
            )),
            None => log("people not told apart: the court isn't confirmed yet".into()),
        }
        library.set_state(id, State::Running, Some("Finding rallies"))?;
        let from = Instant::now();
        // Without its sound a match can still be worked out from the picture.
        if let Err(e) = events::hear(library, id) {
            log(format!("the sound couldn't be read: {e:#}"));
        }
        if let Some(game) = events::work_out(library, id)? {
            log(format!(
                "{} rallies found in {:.1} s",
                game.rallies.len(),
                from.elapsed().as_secs_f64()
            ));
        }
        if recognise::available(&options.models) {
            read_faces(library, id, options, log);
            if let Some(r) = library.requested(id)? {
                return Ok(stop_for(r));
            }
        }
        if technique::available(&options.models) {
            library.set_state(id, State::Running, Some("Reading technique"))?;
            read_technique(library, id, options, log);
            if let Some(r) = library.requested(id)? {
                return Ok(stop_for(r));
            }
        }
    }
    log(format!(
        "{outcome:?} after {:.1} s",
        started.elapsed().as_secs_f64()
    ));
    Ok(outcome)
}
