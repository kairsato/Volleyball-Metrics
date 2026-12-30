//! Cutting moments out of a video: pictures come out of one FFmpeg for the
//! caller to work on, and go into another that draws the captions and encodes.
//! Where the pictures need no work, one FFmpeg does it all.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::program;

/// The pictures of one stretch of a video, as RGB, at a steady rate.
pub struct Pictures {
    child: Child,
    out: ChildStdout,
    len: usize,
}

impl Pictures {
    pub fn open(
        path: &Path,
        from_s: f64,
        seconds: f64,
        fps: u32,
        width: u32,
        height: u32,
    ) -> Result<Pictures> {
        let mut child = program("ffmpeg")
            .args(["-v", "error", "-nostdin", "-ss"])
            .arg(format!("{from_s:.3}"))
            .arg("-t")
            .arg(format!("{seconds:.3}"))
            .arg("-i")
            .arg(path)
            .args(["-map", "0:v:0", "-vf"])
            .arg(format!(
                "scale={width}:{height}:flags=bilinear,fps={fps}:start_time=0"
            ))
            .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("could not run ffmpeg")?;
        let out = child.stdout.take().context("no pictures from ffmpeg")?;
        Ok(Pictures {
            child,
            out,
            len: width as usize * height as usize * 3,
        })
    }

    /// Reads the next picture into `into`; `false` when there are no more.
    pub fn read(&mut self, into: &mut Vec<u8>) -> Result<bool> {
        into.resize(self.len, 0);
        match self.out.read_exact(into) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How much of the picture's detail is kept, against the size of the file.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Small,
    #[default]
    Standard,
    High,
}

/// What a moment is written as.
pub struct Part<'a> {
    /// The folder to write in, which also holds the captions.
    pub dir: &'a Path,
    pub file: &'a str,
    /// An ASS caption file in `dir`, to draw on the pictures.
    pub captions: Option<&'a str>,
    /// The size of the pictures.
    pub width: u32,
    pub height: u32,
    /// The size of the video, with the pictures in the middle of it.
    pub frame: (u32, u32),
    pub fps: u32,
    /// Where the sound comes from.
    pub source: &'a Path,
    pub from_s: f64,
    pub seconds: f64,
    pub nvenc: bool,
    pub sound: bool,
    pub quality: Quality,
}

impl Part<'_> {
    /// What is done to pictures of the right size and rate: black at the sides if
    /// they don't fill the frame, then the captions.
    fn drawn(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.frame != (self.width, self.height) {
            let (w, h) = self.frame;
            out.push(format!("pad={w}:{h}:{}:{}", (w - self.width) / 2, (h - self.height) / 2));
        }
        out.extend(self.captions.map(|c| format!("ass={c}")));
        // Every part says the same about its colours and the shape of its dots.
        out.push("scale=out_color_matrix=bt709:out_range=tv,setsar=1".into());
        out
    }

    /// The sound and the encoding. `at` is the number of the input with the sound;
    /// the next is silence, for a source that has none, as every part needs the
    /// same tracks to be joined.
    fn encode(&self, c: &mut Command, at: u32) {
        if self.sound {
            let sound = if has_sound(self.source) { at } else { at + 1 };
            c.arg("-map").arg(format!("{sound}:a:0"));
            c.args(["-c:a", "aac", "-ar", "48000", "-ac", "2", "-shortest"]);
        }
        let level = |small, standard, high| match self.quality {
            Quality::Small => small,
            Quality::Standard => standard,
            Quality::High => high,
        };
        if self.nvenc {
            c.args(["-c:v", "h264_nvenc", "-preset", "p5", "-b:v", "0", "-cq"])
                .arg(level("30", "23", "18"));
        } else {
            c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf"])
                .arg(level("27", "21", "17"));
        }
        c.args(["-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709"])
            .args(["-color_trc", "bt709", "-video_track_timescale", "90000"])
            .arg(self.file);
    }
}

const SILENCE: [&str; 4] = ["-f", "lavfi", "-i", "anullsrc=channel_layout=stereo:sample_rate=48000"];

/// Writes a moment straight from its source. `on` is told how many pictures are
/// done and says whether to carry on.
pub fn write_straight(part: &Part, on: &mut dyn FnMut(u64) -> bool) -> Result<()> {
    let mut filters = vec![
        format!("scale={}:{}:flags=bicubic", part.width, part.height),
        format!("fps={}:start_time=0", part.fps),
    ];
    filters.extend(part.drawn());
    let log = part.dir.join(format!("{}.log", part.file));
    let mut c = program("ffmpeg");
    c.current_dir(part.dir)
        .args(["-v", "error", "-nostdin", "-y", "-progress", "pipe:1", "-ss"])
        .arg(format!("{:.3}", part.from_s))
        .arg("-t")
        .arg(format!("{:.3}", part.seconds))
        .arg("-i")
        .arg(std::path::absolute(part.source)?)
        .args(SILENCE)
        .args(["-map", "0:v:0", "-vf", &filters.join(",")]);
    part.encode(&mut c, 0);
    let mut child = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&log)?)
        .spawn()
        .context("could not run ffmpeg")?;
    let told = child.stdout.take().context("nothing from ffmpeg")?;
    for line in BufReader::new(told).lines().map_while(Result::ok) {
        let done = line.strip_prefix("frame=").and_then(|n| n.trim().parse().ok());
        if done.is_some_and(|n| !on(n)) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("stopped");
        }
    }
    if !child.wait()?.success() {
        let why = std::fs::read(&log).unwrap_or_default();
        bail!("ffmpeg could not write the video: {}", String::from_utf8_lossy(&why).trim());
    }
    Ok(())
}

/// An FFmpeg taking RGB pictures and writing one H.264 file with sound.
pub struct Writer {
    /// Until it has finished.
    child: Option<Child>,
    into: Option<ChildStdin>,
    len: usize,
}

impl Writer {
    pub fn open(part: &Part) -> Result<Writer> {
        let mut c = program("ffmpeg");
        // Run in the folder, so that the caption file's name needs no escaping.
        c.current_dir(part.dir)
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24"])
            .arg("-s")
            .arg(format!("{}x{}", part.width, part.height))
            .arg("-r")
            .arg(part.fps.to_string())
            .args(["-i", "-", "-ss"])
            .arg(format!("{:.3}", part.from_s))
            .arg("-t")
            .arg(format!("{:.3}", part.seconds))
            .arg("-i")
            .arg(std::path::absolute(part.source)?);
        c.args(SILENCE).args(["-map", "0:v:0"]);
        c.args(["-vf", &part.drawn().join(",")]);
        part.encode(&mut c, 1);
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("could not run ffmpeg")?;
        let into = child.stdin.take();
        Ok(Writer {
            child: Some(child),
            into,
            len: part.width as usize * part.height as usize * 3,
        })
    }

    pub fn write(&mut self, picture: &[u8]) -> Result<()> {
        ensure!(picture.len() == self.len, "a picture of the wrong size");
        let into = self.into.as_mut().context("already finished")?;
        into.write_all(picture)
            .context("ffmpeg stopped taking pictures")
    }

    pub fn finish(mut self) -> Result<()> {
        self.into = None;
        let child = self.child.take().context("already finished")?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            bail!(
                "ffmpeg could not write the video: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn has_sound(path: &Path) -> bool {
    program("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries"])
        .args(["stream=index", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .is_ok_and(|o| !o.stdout.trim_ascii().is_empty())
}

/// Puts parts written alike end to end into `out`.
pub fn join(dir: &Path, parts: &[String], out: &Path) -> Result<()> {
    let list: String = parts.iter().map(|p| format!("file '{p}'\n")).collect();
    std::fs::write(dir.join("parts.txt"), list)?;
    let out: PathBuf = std::path::absolute(out)?;
    let done = program("ffmpeg")
        .current_dir(dir)
        .args([
            "-v", "error", "-nostdin", "-y", "-f", "concat", "-safe", "0",
        ])
        .args(["-i", "parts.txt", "-c", "copy", "-movflags", "+faststart"])
        .arg(&out)
        .output()
        .context("could not run ffmpeg")?;
    if !done.status.success() {
        bail!(
            "ffmpeg could not put the video together: {}",
            String::from_utf8_lossy(&done.stderr).trim()
        );
    }
    Ok(())
}
