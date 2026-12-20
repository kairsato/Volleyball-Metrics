//! Tries the automatic court search on the videos whose courts are known, and says
//! how far off it is.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::Result;
use vball_analyser::court::{Seen, look, search};
use vball_core::court;
use vball_geometry::Camera;
use vball_geometry::entry::{CourtEntry, fit};

use crate::data::{Root, read};

fn draw(rgb: &mut [u8], w: usize, h: usize, camera: &Camera, colour: [u8; 3], net: f64) {
    for (_, a, b) in court::wireframe(net) {
        let mut last: Option<[f64; 2]> = None;
        for i in 0..=300 {
            let t = i as f64 / 300.0;
            let p = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
            let q = camera.project(p);
            if let Some(q) = q
                && (1.0..w as f64 - 3.0).contains(&q[0])
                && (1.0..h as f64 - 3.0).contains(&q[1])
                && (i / 5) % 2 == 0
            {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let at = ((q[1] as usize + dy) * w + q[0] as usize + dx) * 3;
                    rgb[at..at + 3].copy_from_slice(&colour);
                }
            }
            last = q.or(last);
        }
    }
}

pub fn png(rgb: &[u8], w: usize, h: usize, file: &Path) -> Result<()> {
    let mut child = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s",
        ])
        .arg(format!("{w}x{h}"))
        .args(["-i", "-"])
        .arg(file)
        .stdin(Stdio::piped())
        .spawn()?;
    child.stdin.take().unwrap().write_all(rgb)?;
    child.wait()?;
    Ok(())
}

/// What was kept of a video by an earlier run.
pub fn read_cache(cache: &Path) -> Result<Seen> {
    let bytes = std::fs::read(cache)?;
    let (head, rest) = bytes.split_at(8);
    let people_len = u32::from_le_bytes(head[4..8].try_into()?) as usize;
    let (people, rgb) = rest.split_at(people_len);
    let width = 1920u32;
    let height = (rgb.len() / 3 / 1920) as u32;
    Ok(Seen {
        width,
        height,
        rgb: rgb.to_vec(),
        people: serde_json::from_slice(people)?,
    })
}

/// How far the drawn court is from the true one, in pixels, over the painted lines
/// and the net wherever the true court is in the picture.
pub fn errors(found: &Camera, truth: &Camera, w: f64, h: f64, net: f64) -> Vec<f64> {
    // A court looks the same from either side, so the found camera may be the
    // twin of the true one: turned half way round the court's centre.
    let sides = [false, true].map(|turned| {
        let mut out = Vec::new();
        for (_, a, b) in court::wireframe(net) {
            for i in 0..=40 {
                let p = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * i as f64 / 40.0);
                let twin = if turned { [9.0 - p[0], 18.0 - p[1], p[2]] } else { p };
                let (Some(q), Some(r)) = (truth.project(p), found.project(twin)) else {
                    continue;
                };
                if (0.0..w).contains(&q[0]) && (0.0..h).contains(&q[1]) {
                    out.push((q[0] - r[0]).hypot(q[1] - r[1]));
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out
    });
    let middle = |v: &Vec<f64>| v.get(v.len() / 2).copied().unwrap_or(f64::MAX);
    let [a, b] = sides;
    if middle(&a) <= middle(&b) { a } else { b }
}

pub fn run(
    root: &Root,
    ids: Vec<String>,
    truth: Option<PathBuf>,
    out: PathBuf,
    again: bool,
) -> Result<()> {
    std::fs::create_dir_all(&out)?;
    // What was found for each video, for drawing against the truth elsewhere.
    let mut kept: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    let truth: BTreeMap<String, CourtEntry> =
        read(&truth.unwrap_or_else(|| root.join("data/m2/courts-all.json")))?;
    for video in root.videos()? {
        if !ids.is_empty() && !ids.contains(&video.id) {
            continue;
        }
        let cache = out.join(format!("{}.seen", video.id));
        let seen = if !again && cache.exists() {
            read_cache(&cache)?
        } else {
            let began = Instant::now();
            let seen = look(&video.path, &root.models())?;
            println!(
                "{}: pictures and people took {:.1} s",
                video.id,
                began.elapsed().as_secs_f64()
            );
            let people = serde_json::to_vec(&seen.people)?;
            let mut bytes = b"seen".to_vec();
            bytes.extend((people.len() as u32).to_le_bytes());
            bytes.extend(people);
            bytes.extend(&seen.rgb);
            std::fs::write(&cache, bytes)?;
            seen
        };
        let began = Instant::now();
        let found = search(&seen, 2.43, None);
        let (w, h) = (f64::from(seen.width), f64::from(seen.height));
        println!(
            "{}: {} people seen, search took {:.1} s",
            video.id,
            seen.people.len(),
            began.elapsed().as_secs_f64()
        );
        let want = truth
            .get(&video.id)
            .and_then(|e| fit(e, w, h).ok())
            .map(|f| f.0.camera);
        for (n, c) in found.iter().enumerate() {
            let lines: Vec<String> = c.lines.iter().map(|l| format!("{l:.2}")).collect();
            let off = want
                .as_ref()
                .map(|t| errors(&c.camera, t, w, h, 2.43))
                .unwrap_or_default();
            let at = c.camera.position();
            println!(
                "  #{} score {:5.2}  lines [{}]  net {:.2} {:.2}  people {:.2}  camera ({:.1}, {:.1}, {:.1}) f {:.0}  vs truth: middle {:.0} px, 9 in 10 {:.0} px",
                n + 1,
                c.score,
                lines.join(" "),
                c.net[0],
                c.net[1],
                c.people,
                at[0],
                at[1],
                at[2],
                c.camera.focal_px,
                off.get(off.len() / 2).unwrap_or(&f64::NAN),
                off.get(off.len() * 9 / 10).unwrap_or(&f64::NAN),
            );
        }
        if let Some(t) = &want {
            let at = t.position();
            let s = vball_geometry::auto::rate(
                &vball_geometry::auto::Scene {
                    rgb: &seen.rgb,
                    width: seen.width as usize,
                    height: seen.height as usize,
                    people: &seen.people,
                    net_height: 2.43,
                    lens: None,
                },
                t,
            );
            let lines: Vec<String> = s.lines.iter().map(|l| format!("{l:.2}")).collect();
            let p = vball_geometry::auto::polish(
                &vball_geometry::auto::Scene {
                    rgb: &seen.rgb,
                    width: seen.width as usize,
                    height: seen.height as usize,
                    people: &seen.people,
                    net_height: 2.43,
                    lens: None,
                },
                t,
            );
            let moved = errors(&p.camera, t, w, h, 2.43);
            println!(
                "  TRUTH POLISHED score {:5.2}  moved {:.0} px (9 in 10 {:.0})  camera ({:.1}, {:.1}, {:.1}) f {:.0}",
                p.score,
                moved.get(moved.len() / 2).unwrap_or(&f64::NAN),
                moved.get(moved.len() * 9 / 10).unwrap_or(&f64::NAN),
                p.camera.position()[0],
                p.camera.position()[1],
                p.camera.position()[2],
                p.camera.focal_px
            );
            println!(
                "  TRUTH score {:5.2}  lines [{}]  net {:.2} {:.2}  people {:.2}  camera ({:.1}, {:.1}, {:.1}) f {:.0}",
                s.score,
                lines.join(" "),
                s.net[0],
                s.net[1],
                s.people,
                at[0],
                at[1],
                at[2],
                t.focal_px
            );
        }
        if let Some(c) = found.first() {
            kept.insert(
                video.id.clone(),
                serde_json::json!({
                    "camera": c.camera,
                    "score": c.score,
                    "spread": c.spread,
                    "sure": format!("{:?}", c.sureness()),
                }),
            );
        }
        let mut shown = seen.rgb.clone();
        let (iw, ih) = (seen.width as usize, seen.height as usize);
        if let Some(t) = &want {
            draw(&mut shown, iw, ih, t, [255, 40, 40], 2.43);
        }
        if let Some(c) = found.first() {
            draw(&mut shown, iw, ih, &c.camera, [0, 230, 255], 2.43);
        }
        png(&shown, iw, ih, &out.join(format!("{}.png", video.id)))?;
    }
    std::fs::write(out.join("found.json"), serde_json::to_string_pretty(&kept)?)?;
    Ok(())
}

/// Solves each court in a file, with the camera, and writes it out again.
pub fn solve_file(input: &Path, output: &Path, only: Option<String>) -> Result<()> {
    let mut all: BTreeMap<String, CourtEntry> = read(input)?;
    let keep: Option<Vec<String>> =
        only.map(|o| o.split(',').map(|s| s.trim().to_string()).collect());
    for (id, entry) in &mut all {
        if let Some(keep) = &keep {
            entry.points.retain(|k, _| keep.contains(k));
        }
        match fit(entry, 1920.0, 1080.0) {
            Ok((f, swapped)) => {
                println!(
                    "{id}: rms {:.1} px, camera ({:.1}, {:.1}, {:.1}) f {:.0} k1 {:.3}{}",
                    f.rms_px,
                    f.position_m[0],
                    f.position_m[1],
                    f.position_m[2],
                    f.camera.focal_px,
                    f.camera.k1,
                    if swapped { " (swapped)" } else { "" }
                );
                entry.fit = Some(f);
            }
            Err(e) => {
                println!("{id}: {e}");
                entry.fit = None;
            }
        }
    }
    crate::data::write(output, &all)
}
