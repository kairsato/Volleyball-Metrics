//! Finding the court from the video alone: an averaged picture of the empty hall,
//! and where people were seen, handed to the search in `vball_geometry::auto`.

use std::path::Path;

use anyhow::{Result, bail};
use vball_core::ball::PLAYER_MODEL;
use vball_geometry::auto::{Candidate, Scene, Sureness, find};
use vball_media::{Span, decode, probe};
use vball_vision::manifest::Manifest;
use vball_vision::players::PlayerModel;
use vball_vision::runtime::{Device, Runtime};

/// Pictures taken from across the video.
const PICTURES: usize = 31;

/// What was seen in the video.
pub struct Seen {
    pub width: u32,
    pub height: u32,
    /// Each pixel's middle value over the pictures, so that people drop out.
    pub rgb: Vec<u8>,
    /// Boxes around everyone seen, in pixels.
    pub people: Vec<[f32; 4]>,
}

/// The picture size the search works at: 1920 wide.
fn size(width: u32, height: u32) -> (u32, u32) {
    (
        1920,
        ((1920.0 * f64::from(height) / f64::from(width)) as u32) & !1,
    )
}

pub fn look(video: &Path, models: &Path) -> Result<Seen> {
    let info = probe(video)?;
    let (width, height) = size(info.width, info.height);
    let times: Vec<f64> = (0..PICTURES)
        .map(|i| info.start_s + info.duration_s * (0.08 + 0.84 * i as f64 / (PICTURES - 1) as f64))
        .collect();
    // Each picture is a seek of its own, so several go at once.
    let threads = 6;
    let pictures: Vec<Vec<u8>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|k| {
                let times = &times;
                scope.spawn(move || {
                    (k..times.len())
                        .step_by(threads)
                        .filter_map(|i| {
                            let span = Span {
                                start_s: times[i],
                                count: 1,
                                width,
                                height,
                            };
                            let mut window = decode(video, span).ok()?;
                            Some((i, window.frames.pop()?.rgb))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut all: Vec<(usize, Vec<u8>)> = handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect();
        all.sort_by_key(|a| a.0);
        all.into_iter().map(|a| a.1).collect()
    });
    if pictures.len() < PICTURES / 2 {
        bail!("could only read {} of {PICTURES} pictures", pictures.len());
    }

    let mut rgb = vec![0u8; width as usize * height as usize * 3];
    let mut column = vec![0u8; pictures.len()];
    for (i, out) in rgb.iter_mut().enumerate() {
        for (c, p) in column.iter_mut().zip(&pictures) {
            *c = p[i];
        }
        let middle = column.len() / 2;
        *out = *column.select_nth_unstable(middle).1;
    }

    let spec = Manifest::read(models)?.get(PLAYER_MODEL)?.clone();
    let device = if cfg!(windows) {
        Device::DirectMl
    } else {
        Device::Cpu
    };
    let mut detector = PlayerModel::open(&spec, models, &Runtime::new(device, Path::new(""))?)?;
    let mut people = Vec::new();
    for picture in &pictures {
        for f in detector.detect(picture, width, height)? {
            people.push([
                f.x1 * width as f32,
                f.y1 * height as f32,
                f.x2 * width as f32,
                f.y2 * height as f32,
            ]);
        }
    }
    Ok(Seen {
        width,
        height,
        rgb,
        people,
    })
}

/// The cameras that could explain the picture, the likeliest first.
pub fn search(seen: &Seen, net_height: f64, lens: Option<f64>) -> Vec<Candidate> {
    find(&Scene {
        rgb: &seen.rgb,
        width: seen.width as usize,
        height: seen.height as usize,
        people: &seen.people,
        net_height,
        lens,
    })
}

/// One court the automatic search offers, ready for the court screen.
pub struct Guess {
    pub usable: bool,
    pub points: std::collections::BTreeMap<String, [f64; 2]>,
    pub score: f64,
    /// How far, in pixels, the courts that scored about as well differ from this one.
    pub spread: f64,
    pub sure: Sureness,
}

/// Courts in preference order. Only use the first automatically when the
/// picture supports both directions of the floor and the camera fits people.
pub struct Proposal {
    pub guesses: Vec<Guess>,
}

/// Looks through the video for the court. `lens` is the lens known from courts
/// already confirmed on footage like this, as a share of the picture's width.
pub fn propose(
    video: &Path,
    models: &Path,
    net_height: f64,
    lens: Option<f64>,
) -> Result<Proposal> {
    let seen = look(video, models)?;
    let found = search(&seen, net_height, lens);
    if found.is_empty() {
        bail!("no court found");
    }
    Ok(Proposal {
        guesses: found
            .iter()
            .map(|c| Guess {
                usable: c.sureness() == Sureness::Good
                    && seen.people.len() >= 30
                    && c.people > 0.2
                    && c.lines[..5].iter().any(|s| *s > 0.45)
                    && c.lines[5..].iter().sum::<f64>() > 0.2
                    && ((c.net[0] > 0.6 && c.net[1] > 0.3)
                        || c.lines.iter().filter(|s| **s > 0.6).count() >= 3),
                points: vball_geometry::auto::points(&c.camera, net_height),
                score: c.score,
                spread: c.spread,
                sure: c.sureness(),
            })
            .collect(),
    })
}
