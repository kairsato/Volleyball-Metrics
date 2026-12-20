//! A small local web server for the labelling and court screens.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server};
use vball_core::ball::{AGREE_PX, Det, Truth, consensus};
use vball_core::court;
use vball_geometry::entry::{describe, mark};
use vball_vision::manifest::Manifest;

use crate::data::{self, Clip, CourtEntry, Courts, Labels, Predictions, Root};

const LABEL_PAGE: &str = include_str!("../ui/label.html");
const COURT_PAGE: &str = include_str!("../../../ui/public/court.html");
const COURT_SCRIPT: &str = include_str!("../../../ui/public/court.js");

/// Detections from every ball model that pass their own thresholds.
pub fn passing(
    preds: &Predictions,
    thresholds: &BTreeMap<String, f32>,
    clip: &str,
    frame: u32,
) -> Vec<Option<Det>> {
    preds
        .ball
        .iter()
        .map(|(name, run)| {
            run.clips
                .get(clip)
                .and_then(|d| d.get(frame as usize).copied().flatten())
                .filter(|d| d.score >= thresholds.get(name).copied().unwrap_or(0.0))
        })
        .collect()
}

pub fn thresholds(root: &Root) -> Result<BTreeMap<String, f32>> {
    let manifest = Manifest::read(&root.models())?;
    Ok(manifest
        .model
        .iter()
        .map(|m| (m.name.clone(), m.threshold))
        .collect())
}

struct App {
    root: Root,
    clips: Vec<Clip>,
    state: OnceLock<Value>,
}

impl App {
    /// Clips with the models' agreed suggestion for every frame to label.
    fn clip_list(&self) -> Result<&Value> {
        if let Some(v) = self.state.get() {
            return Ok(v);
        }
        let preds: Predictions = data::read_or_default(&self.root.m0("predictions.json"))?;
        let limits = thresholds(&self.root)?;
        let clips: Vec<Value> = self
            .clips
            .iter()
            .map(|c| {
                let frames: Vec<Value> = c
                    .labelled_frames()
                    .map(|i| {
                        let s = consensus(
                            &passing(&preds, &limits, &c.id, i),
                            c.width,
                            c.height,
                            AGREE_PX,
                        );
                        // One model alone is often a lamp or a head. Offering that for a
                        // one-key accept would bias the labels, so only agreement is offered.
                        let guess = s.det.filter(|_| s.votes >= 2).map(|d| [d.x, d.y]);
                        json!({ "i": i, "guess": guess, "doubt": s.doubt })
                    })
                    .collect();
                json!({ "id": c.id, "hall": c.hall, "view": c.view, "count": c.frames,
                        "width": c.width, "height": c.height, "frames": frames })
            })
            .collect();
        Ok(self.state.get_or_init(|| Value::Array(clips)))
    }

    fn courts(&self) -> Result<Courts> {
        data::read_or_default(&self.root.m0("courts.json"))
    }

    /// One picture per video for the court screen, taken at its first run.
    fn court_frame(&self, video: &str) -> Result<Vec<u8>> {
        let clip = self
            .clips
            .iter()
            .find(|c| c.video == video)
            .context("unknown video")?;
        let dir = self.root.m0("court-frames").join(video);
        let file = dir.join("0000.jpg");
        if !file.exists() {
            vball_media::export_jpegs(
                &clip.path,
                vball_media::Span {
                    count: 1,
                    ..clip.span()
                },
                &dir,
            )?;
        }
        Ok(std::fs::read(file)?)
    }

    fn court_list(&self) -> Result<Value> {
        let courts = self.courts()?;
        let mut videos: Vec<Value> = Vec::new();
        for c in &self.clips {
            if videos.iter().any(|v| v["id"] == c.video.as_str()) {
                continue;
            }
            let entry = courts.get(&c.video).cloned().unwrap_or_else(|| CourtEntry {
                net_height: court::NET_HEIGHT_MEN,
                placed_by: "you".into(),
                ..Default::default()
            });
            let shown = describe(&entry, c.width as f64, c.height as f64);
            videos.push(
                json!({ "id": c.video, "hall": c.hall, "view": c.view, "width": c.width,
                                "height": c.height, "entry": entry, "result": shown }),
            );
        }
        let landmarks: Vec<Value> = court::LANDMARKS
            .iter()
            .map(|l| json!({ "id": l.id, "label": l.label, "x": l.x, "y": l.y, "floor": l.on_floor() }))
            .collect();
        Ok(json!({ "videos": videos, "landmarks": landmarks }))
    }

    fn save_court(&self, body: &str) -> Result<Value> {
        #[derive(Deserialize)]
        struct In {
            video: String,
            points: BTreeMap<String, [f64; 2]>,
            net_height: f64,
            confirmed: bool,
        }
        let input: In = serde_json::from_str(body)?;
        let clip = self
            .clips
            .iter()
            .find(|c| c.video == input.video)
            .context("unknown video")?;
        let (w, h) = (clip.width as f64, clip.height as f64);
        let (entry, shown) = mark(input.points, input.net_height, input.confirmed, w, h)?;
        let mut courts = self.courts()?;
        courts.insert(input.video, entry);
        data::write(&self.root.m0("courts.json"), &courts)?;
        Ok(shown)
    }

    fn save_label(&self, body: &str) -> Result<Value> {
        #[derive(Deserialize)]
        struct In {
            clip: String,
            frame: u32,
            truth: Option<Truth>,
        }
        let input: In = serde_json::from_str(body)?;
        let clip = self
            .clips
            .iter()
            .find(|c| c.id == input.clip)
            .context("unknown clip")?;
        if !clip.labelled_frames().any(|i| i == input.frame) {
            bail!("not a frame to label");
        }
        let path = self.root.m0("labels.json");
        let mut labels: Labels = data::read_or_default(&path)?;
        let of_clip = labels.entry(input.clip).or_default();
        match input.truth {
            Some(t) => of_clip.insert(input.frame, t),
            None => of_clip.remove(&input.frame),
        };
        data::write(&path, &labels)?;
        Ok(json!({ "ok": true }))
    }

    fn handle(&self, method: &Method, url: &str, body: &str) -> Result<(Vec<u8>, &'static str)> {
        let html = "text/html; charset=utf-8";
        let as_json = |v: Value| (v.to_string().into_bytes(), "application/json");
        let path = url.split('?').next().unwrap_or(url);
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        Ok(match (method, parts.as_slice()) {
            (Method::Get, [""]) => (LABEL_PAGE.into(), html),
            (Method::Get, ["court"]) => (COURT_PAGE.into(), html),
            (Method::Get, ["court.js"]) => (COURT_SCRIPT.into(), "text/javascript; charset=utf-8"),
            (Method::Get, ["favicon.ico"]) => (Vec::new(), "image/x-icon"),
            (Method::Get, ["api", "clips"]) => {
                let labels: Labels = data::read_or_default(&self.root.m0("labels.json"))?;
                as_json(json!({ "clips": self.clip_list()?, "labels": labels }))
            }
            (Method::Get, ["api", "court"]) => as_json(self.court_list()?),
            (Method::Get, ["court-frame", video]) => (self.court_frame(video)?, "image/jpeg"),
            (Method::Get, ["frame", clip, number]) => {
                // Only known clips and plain numbers, so no other file can be reached.
                let clip = self
                    .clips
                    .iter()
                    .find(|c| c.id == *clip)
                    .context("unknown clip")?;
                let n: u32 = number.parse()?;
                let file = self
                    .root
                    .m0("frames")
                    .join(&clip.id)
                    .join(format!("{n:04}.jpg"));
                (
                    std::fs::read(&file).context("no picture: run `vball frames`")?,
                    "image/jpeg",
                )
            }
            (Method::Post, ["api", "label"]) => as_json(self.save_label(body)?),
            (Method::Post, ["api", "court"]) => as_json(self.save_court(body)?),
            _ => bail!("not found"),
        })
    }
}

pub fn court_report(root: &Root, file: Option<PathBuf>) -> Result<()> {
    let file = file.unwrap_or_else(|| root.m0("courts.json"));
    let courts: Courts = data::read_or_default(&file)?;
    let videos = root.videos()?;
    if courts.is_empty() {
        println!("No court points yet. Run `vball label` and open the court screen.");
    }
    for (video, entry) in &courts {
        let Some(v) = videos.iter().find(|v| &v.id == video) else {
            continue;
        };
        let (width, height) = vball_media::probe(&v.path)?.analysis_size();
        let r = describe(entry, f64::from(width), f64::from(height));
        let state = if entry.confirmed {
            "confirmed"
        } else {
            "not confirmed"
        };
        match r.get("error") {
            Some(e) => println!("{video} ({state}): {e}"),
            None => println!(
                "{video} ({state}, placed by {}): {} points, rms {:.1} px, net check {}, camera {} m, focal {:.0} px",
                entry.placed_by,
                entry.points.len(),
                r["rms_px"].as_f64().unwrap_or(f64::NAN),
                r["net_check_px"]
                    .as_f64()
                    .map_or("n/a".into(), |v| format!("{v:.0} px")),
                r["camera_m"],
                r["focal_px"].as_f64().unwrap_or(f64::NAN),
            ),
        }
        if r.get("error").is_none() {
            // How far the lens term bends a floor line that is straight on the court.
            let (w, h) = (f64::from(width), f64::from(height));
            let mut worst = 0.0_f64;
            for line in r["lines"].as_array().into_iter().flatten() {
                if line["kind"] != "line" {
                    continue;
                }
                let pts: Vec<[f64; 2]> = line["points"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| Some([p[0].as_f64()? * w, p[1].as_f64()? * h]))
                    .collect();
                let (Some(a), Some(b)) = (pts.first(), pts.last()) else {
                    continue;
                };
                let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1.0);
                for p in &pts {
                    let off = ((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])).abs() / len;
                    worst = worst.max(off);
                }
            }
            println!(
                "    lens {:+.3}; the most any court line bows from straight: {worst:.0} px",
                r["k1"].as_f64().unwrap_or(f64::NAN)
            );
        }
        for w in r["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(r.get("rejected"))
        {
            if let Some(w) = w.as_str() {
                println!("    {w}");
            }
        }
    }
    Ok(())
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("plain ASCII header")
}

fn respond(app: &App, port: u16, mut request: Request) {
    let field = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str().to_string())
    };
    // Refuse other host names (DNS rebinding) and form posts from other sites.
    let host_ok = field("Host")
        .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"));
    let post_ok = *request.method() != Method::Post
        || field("Content-Type").is_some_and(|t| t.starts_with("application/json"));
    let mut body = String::new();
    let read = std::io::Read::read_to_string(
        &mut std::io::Read::take(request.as_reader(), 1 << 20),
        &mut body,
    );
    let result = if !host_ok || !post_ok || read.is_err() {
        Err(anyhow!("refused"))
    } else {
        app.handle(request.method(), request.url(), &body)
    };
    let response = match result {
        Ok((bytes, kind)) => Response::from_data(bytes)
            .with_header(header("Content-Type", kind))
            .with_header(header("Cache-Control", "no-store")),
        Err(e) => {
            eprintln!("{} {}: {e:#}", request.method(), request.url());
            Response::from_data(e.to_string().into_bytes()).with_status_code(400)
        }
    };
    let _ = request.respond(response);
}

pub fn serve(root: Root, port: u16) -> Result<()> {
    let clips = root.clips()?;
    let app = App {
        root,
        clips,
        state: OnceLock::new(),
    };
    let server = Server::http(("127.0.0.1", port)).map_err(|e| anyhow!("port {port}: {e}"))?;
    println!("Labelling: http://127.0.0.1:{port}/");
    println!("Court:     http://127.0.0.1:{port}/court");
    println!("Press Ctrl+C to stop. Every change is saved as you make it.");
    for request in server.incoming_requests() {
        respond(&app, port, request);
    }
    Ok(())
}
