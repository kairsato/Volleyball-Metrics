//! Choosing clips and running the models over them.

use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use vball_core::sample::windows;
use vball_vision::ball;
use vball_vision::manifest::{Manifest, ModelSpec};
use vball_vision::players::PlayerModel;
use vball_vision::runtime::{Device, Runtime};

use crate::data::{self, Clip, Predictions, Root};

pub fn models(root: &Root) -> Result<()> {
    let dir = root.models();
    let manifest = Manifest::read(&dir)?;
    let mut bad = 0;
    for m in &manifest.model {
        let path = dir.join(&m.file);
        if !path.exists() {
            if let Some(url) = &m.url {
                println!("{}: downloading", m.name);
                download(url, &path)?;
            } else {
                println!("{}: MISSING. From {}", m.name, m.source);
                bad += 1;
                continue;
            }
        }
        match m.verified_path(&dir) {
            Ok(_) => println!("{}: ok ({}, {} pack)", m.name, m.licence, m.pack),
            Err(e) => {
                println!("{}: {e}", m.name);
                bad += 1;
            }
        }
    }
    if bad > 0 {
        bail!("{bad} model(s) not ready");
    }
    Ok(())
}

fn download(url: &str, to: &Path) -> Result<()> {
    let part = to.with_extension("part");
    let status = std::process::Command::new("curl")
        .args(["-sSfL", "--retry", "2", "-o"])
        .arg(&part)
        .arg(url)
        .status()
        .context("could not run curl")?;
    if !status.success() {
        bail!("download failed: {url}");
    }
    std::fs::rename(part, to)?;
    Ok(())
}

/// The start and end of each stretch of play, from either rally file layout.
pub fn play_intervals(path: &Path) -> Result<Vec<(f64, f64)>> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        segments: Vec<Span>,
        #[serde(default)]
        rallies: Vec<Span>,
    }
    #[derive(Deserialize)]
    struct Span {
        #[serde(default)]
        state: Option<String>,
        start_time_s: f64,
        end_time_s: f64,
    }
    let file: File = data::read(path)?;
    let spans: Vec<(f64, f64)> = file
        .segments
        .iter()
        .filter(|s| s.state.as_deref() != Some("no-play"))
        .chain(&file.rallies)
        .map(|s| (s.start_time_s, s.end_time_s))
        .collect();
    // A serve and the rally that follows it are one stretch.
    let mut joined: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        match joined.last_mut() {
            Some(last) if a - last.1 < 0.5 => last.1 = last.1.max(b),
            _ => joined.push((a, b)),
        }
    }
    Ok(joined)
}

pub fn sample(root: &Root, labels: u32, seed: u64, replace: bool) -> Result<()> {
    let out = root.m0("clips.json");
    if out.exists() && !replace {
        bail!("{} exists. Use --replace to choose again", out.display());
    }
    // Labels refer to frames by clip and number, so they can't outlive the clips.
    let made: data::Labels = data::read_or_default(&root.m0("labels.json"))?;
    if replace && made.values().any(|l| !l.is_empty()) {
        bail!(
            "{} holds your labels for the current clips; move it away first",
            root.m0("labels.json").display()
        );
    }
    let mut clips = Vec::new();
    for (n, v) in root
        .videos()?
        .iter()
        .enumerate()
        .filter(|(_, v)| v.runs > 0)
    {
        let info = vball_media::probe(&v.path)?;
        if info.is_hdr() {
            bail!("{} is HDR, which is not handled yet", v.path.display());
        }
        let (width, height) = info.analysis_size();
        let label_every = (info.fps / 30.0).round().max(1.0) as u32;
        let frames = labels * label_every;
        let seconds = frames as f64 / info.fps;
        let rallies = v
            .rallies
            .as_ref()
            .with_context(|| format!("video {} has no rally file", v.id))?;
        // Leave room at the end of each rally, since frame spacing varies.
        let play = play_intervals(rallies)?;
        let starts = windows(&play, v.runs as usize, seconds + 0.2, seed + n as u64);
        if starts.len() < v.runs as usize {
            println!(
                "{}: only room for {} of {} runs",
                v.id,
                starts.len(),
                v.runs
            );
        }
        for (i, start_s) in starts.into_iter().enumerate() {
            clips.push(Clip {
                id: format!("{}-{:02}", v.id, i + 1),
                video: v.id.clone(),
                path: v.path.clone(),
                hall: v.hall.clone(),
                view: v.view.clone(),
                start_s,
                frames,
                label_every,
                width,
                height,
                fps: info.fps,
            });
        }
    }
    let total: usize = clips.iter().map(|c| c.labelled_frames().count()).sum();
    println!("{} runs, {total} frames to label", clips.len());
    if replace {
        // Everything made from the old choice is now wrong, and can be made again.
        let _ = std::fs::remove_file(root.m0("predictions.json"));
        let _ = std::fs::remove_dir_all(root.m0("frames"));
        let _ = std::fs::remove_dir_all(root.m0("court-frames"));
    }
    data::write(&out, &clips)
}

fn chosen<'a>(manifest: &'a Manifest, names: &[String], role: &str) -> Result<Vec<&'a ModelSpec>> {
    for n in names {
        manifest.get(n)?;
    }
    Ok(manifest
        .model
        .iter()
        .filter(|m| m.role == role && (names.is_empty() || names.contains(&m.name)))
        .collect())
}

pub fn run(
    root: &Root,
    manifest: &Manifest,
    names: &[String],
    device: Device,
    nvidia: &Path,
) -> Result<()> {
    let clips = root.clips()?;
    let dir = root.models();
    let runtime = Runtime::new(device, nvidia)?;
    let device_name = format!("{device:?}");

    let mut balls = Vec::new();
    for spec in chosen(manifest, names, "ball")? {
        balls.push((
            spec.name.clone(),
            ball::open(spec, &dir, &runtime)?,
            0.0,
            0u32,
        ));
    }
    let mut people = Vec::new();
    for spec in chosen(manifest, names, "players")? {
        people.push((
            spec.name.clone(),
            PlayerModel::open(spec, &dir, &runtime)?,
            0.0,
            0u32,
        ));
    }
    if balls.is_empty() && people.is_empty() {
        bail!("no models chosen");
    }

    let out = root.m0("predictions.json");
    let mut preds: Predictions = data::read_or_default(&out)?;
    for (name, ..) in &balls {
        preds.ball.insert(name.clone(), Default::default());
    }
    for (name, ..) in &people {
        preds.players.insert(name.clone(), Default::default());
    }

    let (mut decode_s, mut decoded) = (0.0, 0u32);
    for (n, clip) in clips.iter().enumerate() {
        let started = Instant::now();
        let window = vball_media::decode(&clip.path, clip.span())?;
        decode_s += started.elapsed().as_secs_f64();
        decoded += window.frames.len() as u32;
        let pictures: Vec<&[u8]> = window.frames.iter().map(|f| f.rgb.as_slice()).collect();
        let (w, h) = (window.width, window.height);
        // The first call to a model pays one-off set-up costs, so it isn't timed.
        if n == 0 {
            let first = &pictures[..pictures.len().min(9)];
            for (_, model, ..) in &mut balls {
                model.detect(first, w, h)?;
            }
            for (_, model, ..) in &mut people {
                model.detect(first[0], w, h)?;
            }
        }
        for (name, model, seconds, count) in &mut balls {
            let started = Instant::now();
            let dets = model
                .detect(&pictures, w, h)
                .with_context(|| format!("{name} on {}", clip.id))?;
            *seconds += started.elapsed().as_secs_f64();
            *count += pictures.len() as u32;
            preds
                .ball
                .get_mut(name)
                .expect("inserted above")
                .clips
                .insert(clip.id.clone(), dets);
        }
        // People move slowly enough that about 12 pictures a second is plenty.
        let stride = (clip.fps / 12.0).round().max(1.0) as usize;
        for (name, model, seconds, count) in &mut people {
            let mut found = std::collections::BTreeMap::new();
            for i in (0..pictures.len()).step_by(stride) {
                let started = Instant::now();
                let boxes = model
                    .detect(pictures[i], w, h)
                    .with_context(|| format!("{name} on {}", clip.id))?;
                *seconds += started.elapsed().as_secs_f64();
                *count += 1;
                found.insert(i as u32, boxes);
            }
            preds
                .players
                .get_mut(name)
                .expect("inserted above")
                .clips
                .insert(clip.id.clone(), found);
        }
        println!("{}/{} {}", n + 1, clips.len(), clip.id);
    }

    let per_frame = |seconds: f64, count: u32| seconds * 1000.0 / count.max(1) as f64;
    for (name, _, seconds, count) in balls {
        let run = preds.ball.get_mut(&name).expect("inserted above");
        (run.device, run.ms_per_frame) = (device_name.clone(), per_frame(seconds, count));
        println!("{name}: {:.1} ms a frame", run.ms_per_frame);
    }
    for (name, _, seconds, count) in people {
        let run = preds.players.get_mut(&name).expect("inserted above");
        (run.device, run.ms_per_frame) = (device_name.clone(), per_frame(seconds, count));
        println!("{name}: {:.1} ms a frame", run.ms_per_frame);
    }
    println!(
        "decoding: {:.1} ms a frame, {decoded} frames",
        per_frame(decode_s, decoded)
    );
    data::write(&out, &preds)
}

pub fn frames(root: &Root) -> Result<()> {
    for clip in root.clips()? {
        let dir = root.m0("frames").join(&clip.id);
        let n = vball_media::export_jpegs(&clip.path, clip.span(), &dir)?;
        println!("{}: {n} pictures", clip.id);
    }
    Ok(())
}
