//! Tries the automatic court search on pictures made worse in the ways real footage
//! is: dim, soft, noisy, tinted, tilted, zoomed in, with a thing in the way, with
//! few people or with people who aren't players. The true court is moved to match
//! where a change moves it, so every result can be compared with the truth.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;
use vball_analyser::court::{Seen, search};
use vball_core::sample::Rng;
use vball_geometry::Camera;
use vball_geometry::entry::{CourtEntry, fit};

use crate::auto::{errors, png, read_cache};
use crate::data::{Root, read};

/// How the truth moves with a change to the picture.
#[derive(Clone, Copy)]
enum Moves {
    Nothing,
    Roll(f64),
    Zoom(f64),
}

fn gauss(rng: &mut Rng) -> f64 {
    (0..12).map(|_| rng.unit()).sum::<f64>() - 6.0
}

fn each_value(seen: &Seen, mut f: impl FnMut(usize, f64) -> f64) -> Seen {
    Seen {
        width: seen.width,
        height: seen.height,
        rgb: seen
            .rgb
            .iter()
            .enumerate()
            .map(|(i, &v)| f(i, f64::from(v)).clamp(0.0, 255.0) as u8)
            .collect(),
        people: seen.people.clone(),
    }
}

fn with_people(seen: &Seen, people: Vec<[f32; 4]>) -> Seen {
    Seen {
        width: seen.width,
        height: seen.height,
        rgb: seen.rgb.clone(),
        people,
    }
}

/// A blur over a square `2 * r + 1` wide.
fn blur(seen: &Seen, r: usize) -> Seen {
    let (w, h) = (seen.width as usize, seen.height as usize);
    let pass = |src: &[f32], horizontal: bool| {
        let mut out = vec![0f32; src.len()];
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let (mut sum, mut n) = (0.0, 0.0);
                    for d in 0..=2 * r {
                        let (xx, yy) = if horizontal {
                            ((x + d).saturating_sub(r).min(w - 1), y)
                        } else {
                            (x, (y + d).saturating_sub(r).min(h - 1))
                        };
                        sum += src[(yy * w + xx) * 3 + c];
                        n += 1.0;
                    }
                    out[(y * w + x) * 3 + c] = sum / n;
                }
            }
        }
        out
    };
    let start: Vec<f32> = seen.rgb.iter().map(|&v| f32::from(v)).collect();
    let done = pass(&pass(&start, true), false);
    Seen {
        width: seen.width,
        height: seen.height,
        rgb: done.iter().map(|&v| v.round() as u8).collect(),
        people: seen.people.clone(),
    }
}

/// The picture with each point taken from `from(x, y)`, both measured from its
/// centre, and the people's boxes moved to match by `to`.
fn remapped(
    seen: &Seen,
    from: impl Fn(f64, f64) -> (f64, f64),
    to: impl Fn(f64, f64) -> (f64, f64),
) -> Seen {
    let (w, h) = (seen.width as usize, seen.height as usize);
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let mut rgb = vec![0u8; seen.rgb.len()];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = from(x as f64 - cx, y as f64 - cy);
            let (sx, sy) = (
                (sx + cx).clamp(0.0, w as f64 - 1.001),
                (sy + cy).clamp(0.0, h as f64 - 1.001),
            );
            let (x0, y0) = (sx as usize, sy as usize);
            let (fx, fy) = (sx - x0 as f64, sy - y0 as f64);
            for c in 0..3 {
                let at = |xx: usize, yy: usize| f64::from(seen.rgb[(yy * w + xx) * 3 + c]);
                let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx;
                let bottom = at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx;
                rgb[(y * w + x) * 3 + c] = (top * (1.0 - fy) + bottom * fy).round() as u8;
            }
        }
    }
    let people = seen
        .people
        .iter()
        .map(|b| {
            let corners = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])]
                .map(|(x, y)| to(f64::from(x) - cx, f64::from(y) - cy));
            let low = corners.iter().fold((f64::MAX, f64::MAX), |a, c| (a.0.min(c.0), a.1.min(c.1)));
            let high = corners.iter().fold((f64::MIN, f64::MIN), |a, c| (a.0.max(c.0), a.1.max(c.1)));
            [
                (low.0 + cx) as f32,
                (low.1 + cy) as f32,
                (high.0 + cx) as f32,
                (high.1 + cy) as f32,
            ]
        })
        // Whoever is no longer wholly in the picture is no longer seen.
        .filter(|b| b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= w as f32 && b[3] <= h as f32)
        .collect();
    Seen {
        width: seen.width,
        height: seen.height,
        rgb,
        people,
    }
}

fn rolled(seen: &Seen, angle: f64) -> Seen {
    let (s, c) = angle.sin_cos();
    remapped(
        seen,
        |x, y| (x * c + y * s, -x * s + y * c),
        |x, y| (x * c - y * s, x * s + y * c),
    )
}

fn zoomed(seen: &Seen, by: f64) -> Seen {
    remapped(seen, |x, y| (x / by, y / by), |x, y| (x * by, y * by))
}

/// Grey blocks over the picture, as a banner, a bench or a tripod would leave.
fn blocked(seen: &Seen, count: usize, seed: u64) -> Seen {
    let (w, h) = (seen.width as usize, seen.height as usize);
    let mut rng = Rng::new(seed);
    let mut out = with_people(seen, seen.people.clone());
    for _ in 0..count {
        let (bw, bh) = (
            (w as f64 * (0.08 + 0.08 * rng.unit())) as usize,
            (h as f64 * (0.12 + 0.12 * rng.unit())) as usize,
        );
        let x0 = (rng.unit() * (w - bw) as f64) as usize;
        let y0 = (h as f64 * 0.3 + rng.unit() * (h as f64 * 0.7 - bh as f64)) as usize;
        let grey = (60.0 + 120.0 * rng.unit()) as u8;
        for y in y0..(y0 + bh).min(h) {
            for x in x0..x0 + bw {
                out.rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(grey);
            }
        }
    }
    out
}

/// Boxes that aren't players: spectators, a coach on the side, passers-by, mistakes.
fn crowded(seen: &Seen, share: f64, seed: u64) -> Seen {
    let (w, h) = (seen.width as f32, seen.height as f32);
    let mut rng = Rng::new(seed);
    let mut people = seen.people.clone();
    let extra = (seen.people.len() as f64 * share) as usize;
    for _ in 0..extra {
        let width = (25.0 + 90.0 * rng.unit()) as f32;
        let height = width * (1.6 + 1.2 * rng.unit()) as f32;
        let x = (rng.unit() as f32) * (w - width);
        let bottom = h * 0.35 + (rng.unit() as f32) * (h * 0.6);
        people.push([x, bottom - height, x + width, bottom]);
    }
    with_people(seen, people)
}

type Make = Box<dyn Fn(&Seen) -> (Seen, Moves)>;

struct Case {
    name: &'static str,
    make: Make,
}

fn cases() -> Vec<Case> {
    let case = |name, make: Make| Case { name, make };
    vec![
        case("as-is", Box::new(|s| (with_people(s, s.people.clone()), Moves::Nothing))),
        case(
            "dim",
            Box::new(|s| {
                let mut rng = Rng::new(7);
                (each_value(s, |_, v| v * 0.45 + 4.0 * gauss(&mut rng)), Moves::Nothing)
            }),
        ),
        case(
            "noisy",
            Box::new(|s| {
                let mut rng = Rng::new(8);
                (each_value(s, |_, v| v + 12.0 * gauss(&mut rng)), Moves::Nothing)
            }),
        ),
        case("soft", Box::new(|s| (blur(s, 3), Moves::Nothing))),
        case(
            "flat",
            Box::new(|s| (each_value(s, |_, v| 128.0 + (v - 128.0) * 0.55), Moves::Nothing)),
        ),
        case(
            "tinted",
            Box::new(|s| {
                (
                    each_value(s, |i, v| v * [1.18, 1.0, 0.78][i % 3]),
                    Moves::Nothing,
                )
            }),
        ),
        case("no-people", Box::new(|s| (with_people(s, Vec::new()), Moves::Nothing))),
        case(
            "few-people",
            Box::new(|s| {
                let few = s.people.iter().step_by(12).copied().collect();
                (with_people(s, few), Moves::Nothing)
            }),
        ),
        case("crowd", Box::new(|s| (crowded(s, 1.0, 11), Moves::Nothing))),
        case("blocked", Box::new(|s| (blocked(s, 3, 13 + s.people.len() as u64), Moves::Nothing))),
        case("tilt-3", Box::new(|s| (rolled(s, 0.052), Moves::Roll(0.052)))),
        case("tilt-7", Box::new(|s| (rolled(s, -0.122), Moves::Roll(-0.122)))),
        case("zoom-1.3", Box::new(|s| (zoomed(s, 1.3), Moves::Zoom(1.3)))),
        case("zoom-1.7", Box::new(|s| (zoomed(s, 1.7), Moves::Zoom(1.7)))),
    ]
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    root: &Root,
    ids: Vec<String>,
    scenarios: Vec<String>,
    truth: Option<PathBuf>,
    cache: PathBuf,
    csv: Option<PathBuf>,
    pictures: Option<PathBuf>,
    told: bool,
) -> Result<()> {
    let truth: BTreeMap<String, CourtEntry> =
        read(&truth.unwrap_or_else(|| root.join("data/m2/courts-all.json")))?;
    let mut table = String::from(
        "video,view,scenario,rank,score,lines,net_top,net_tape,people,focal,height,x,y,middle_px,ninth_px,spread,sure\n",
    );
    // For each scenario: how the first guess did on each video, and the best of five.
    let mut summary: BTreeMap<&'static str, Vec<(String, f64, f64)>> = BTreeMap::new();
    let cases = cases();
    for video in root.videos()? {
        if !ids.is_empty() && !ids.contains(&video.id) {
            continue;
        }
        let file = cache.join(format!("{}.seen", video.id));
        if !file.exists() {
            println!("{}: no kept picture at {}", video.id, file.display());
            continue;
        }
        let seen = read_cache(&file)?;
        let (w, h) = (f64::from(seen.width), f64::from(seen.height));
        let Some(real) = truth
            .get(&video.id)
            .and_then(|e| fit(e, w, h).ok())
            .map(|f| f.0.camera)
        else {
            continue;
        };
        for case in &cases {
            if !scenarios.is_empty() && !scenarios.iter().any(|s| s == case.name) {
                continue;
            }
            let (worse, moves) = (case.make)(&seen);
            let want: Camera = match moves {
                Moves::Nothing => real,
                Moves::Roll(a) => real.rolled(a),
                Moves::Zoom(z) => real.zoomed(z),
            };
            if let Some(dir) = &pictures {
                std::fs::create_dir_all(dir)?;
                png(
                    &worse.rgb,
                    worse.width as usize,
                    worse.height as usize,
                    &dir.join(format!("{}-{}.png", video.id, case.name)),
                )?;
            }
            let found = search(&worse, 2.43, told.then(|| want.focal_px / w * 1.04));
            let mut middles = Vec::new();
            for (n, c) in found.iter().enumerate() {
                let off = errors(&c.camera, &want, w, h, 2.43);
                let middle = off.get(off.len() / 2).copied().unwrap_or(f64::NAN);
                let ninth = off.get(off.len() * 9 / 10).copied().unwrap_or(f64::NAN);
                middles.push(middle);
                let at = c.camera.position();
                table += &format!(
                    "{},{},{},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.0},{:.2},{:.2},{:.2},{:.1},{:.1},{:.1},{:?}\n",
                    video.id,
                    video.view,
                    case.name,
                    n + 1,
                    c.score,
                    c.lines.iter().sum::<f64>(),
                    c.net[0],
                    c.net[1],
                    c.people,
                    c.camera.focal_px,
                    at[2],
                    at[0],
                    at[1],
                    middle,
                    ninth,
                    c.spread,
                    c.sureness()
                );
            }
            let first = middles.first().copied().unwrap_or(f64::NAN);
            let best = middles.iter().copied().fold(f64::NAN, f64::min);
            println!(
                "{:6} {:11} first {:6.0} px   best of {} {:6.0} px",
                video.id,
                case.name,
                first,
                middles.len(),
                best
            );
            summary
                .entry(case.name)
                .or_default()
                .push((video.view.clone(), first, best));
            std::io::stdout().flush().ok();
        }
    }
    if let Some(csv) = csv {
        std::fs::write(csv, table)?;
    }
    println!("\nWithin 40 px counts as found. End-line views, then side views:");
    println!(
        "{:11} {:>22} {:>22}",
        "", "end-line first/best", "side first/best"
    );
    for case in &cases {
        let Some(rows) = summary.get(case.name) else {
            continue;
        };
        let part = |view: &str| {
            let of: Vec<_> = rows.iter().filter(|r| (r.0 == "side") == (view == "side")).collect();
            let hit = |f: fn(&&(String, f64, f64)) -> f64| of.iter().filter(|r| f(r) < 40.0).count();
            let mut firsts: Vec<f64> = of.iter().map(|r| r.1).collect();
            firsts.sort_by(f64::total_cmp);
            format!(
                "{}/{} {}/{}  med {:.0}",
                hit(|r| r.1),
                of.len(),
                hit(|r| r.2),
                of.len(),
                firsts.get(firsts.len() / 2).copied().unwrap_or(f64::NAN)
            )
        };
        println!("{:11} {:>22} {:>22}", case.name, part("end-line"), part("side"));
    }
    Ok(())
}
