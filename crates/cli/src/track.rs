//! Running the whole pipeline on a video, and checking what it saved.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use vball_analyser::{Options, analyse, events, find_nvidia, import, take_children_with_us};
use vball_core::ball::{Counts, Det, Truth};
use vball_core::tracks::POOLED;
use vball_store::Library;
use vball_vision::runtime::Device;

use crate::data::{self, Labels, Root};

pub fn run(
    root: &Root,
    video: &Path,
    library: &Path,
    device: Device,
    nvidia: &Path,
    proxy: bool,
) -> Result<()> {
    take_children_with_us()?;
    let mut library = Library::open(library)?;
    let id = import(&mut library, video)?;
    let options = Options {
        models: root.models(),
        nvidia: find_nvidia(&[nvidia.to_path_buf()]),
        device,
        proxy,
    };
    if device == Device::Cuda && options.nvidia.is_none() {
        bail!(
            "NVIDIA's CUDA 13 and cuDNN libraries are not under {}. Use --nvidia-dir, or --device directml",
            nvidia.display()
        );
    }
    library.request(id, None)?;
    let outcome = analyse(&mut library, id, &options, &mut |line| println!("{line}"))?;
    println!("video {id}: {outcome:?}");
    Ok(())
}

/// Scores the pooled ball positions the pipeline saved for one video against the
/// hand-checked frames of that video.
pub fn check(root: &Root, library: &Path, video: &str) -> Result<()> {
    let clips: Vec<_> = root
        .clips()?
        .into_iter()
        .filter(|c| c.video == video)
        .collect();
    let Some(first) = clips.first() else {
        bail!("no labelled runs for a video called {video}");
    };
    let labels: Labels = data::read_or_default(&root.m0("labels.json"))?;
    let library = Library::open(library)?;
    let wanted: PathBuf = std::path::absolute(&first.path)?;
    let entry = library
        .list()?
        .into_iter()
        .find(|e| Path::new(&e.video.path) == wanted)
        .with_context(|| format!("{} is not in this library", wanted.display()))?;

    // Every analysed picture's time, with the pooled ball if there is one.
    let mut saved: BTreeMap<i64, Option<Det>> = BTreeMap::new();
    for segment in library.segments(entry.video.id)? {
        let tracks = library.read_segment(entry.video.id, segment.n)?;
        for &t in &tracks.times_ms {
            saved.entry(t).or_insert(None);
        }
        for b in tracks.balls.iter().filter(|b| b.source == POOLED) {
            let t = tracks.times_ms[b.frame as usize];
            saved.insert(
                t,
                Some(Det {
                    x: b.x,
                    y: b.y,
                    score: b.score,
                }),
            );
        }
    }

    // The same pictures, with the ball the flight finder chose.
    let mut chosen: BTreeMap<i64, Det> = BTreeMap::new();
    let mut with_filled: BTreeMap<i64, Det> = BTreeMap::new();
    for p in events::ball(&library, entry.video.id)? {
        let det = Det {
            x: p.x,
            y: p.y,
            score: 1.0,
        };
        with_filled.insert(p.t_ms, det);
        if !p.estimated {
            chosen.insert(p.t_ms, det);
        }
    }

    let start_ms = (entry.video.start_s * 1000.0).round() as i64;
    let mut counts = Counts::default();
    let (mut flown, mut filled) = (Counts::default(), Counts::default());
    let mut unanalysed = 0;
    for clip in &clips {
        let Some(truths) = labels.get(&clip.id) else {
            continue;
        };
        let window = vball_media::decode(&clip.path, clip.span())?;
        for (&frame, &truth) in truths {
            if truth == Truth::Unsure {
                continue;
            }
            let time = window.frames.get(frame as usize).map(|f| f.t_ms - start_ms);
            match time.and_then(|t| saved.get(&t)) {
                Some(&det) => {
                    counts.add(truth, det, clip.width, clip.height, 10.0);
                    let at = time.unwrap_or_default();
                    let choice = chosen.get(&at).copied();
                    flown.add(truth, choice, clip.width, clip.height, 10.0);
                    let choice = with_filled.get(&at).copied();
                    filled.add(truth, choice, clip.width, clip.height, 10.0);
                }
                None => unanalysed += 1,
            }
        }
    }
    let number = |v: Option<f32>| v.map_or("-".to_string(), |v| format!("{v:.3}"));
    println!(
        "{video}: {} labelled pictures found in the library ({unanalysed} not analysed)",
        counts.frames()
    );
    for (name, c) in [
        ("two models agree, picture by picture", counts),
        ("match ball, sightings only", flown),
        ("match ball, short gaps filled", filled),
    ] {
        println!(
            "{name}: within 10 px F1 {}, precision {}, recall {}",
            number(c.f1()),
            number(c.precision()),
            number(c.recall())
        );
    }
    Ok(())
}
