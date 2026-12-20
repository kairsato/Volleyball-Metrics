//! Cutting moments out of a video: pictures come out of one FFmpeg for the
//! caller to work on, and go into another that draws the captions and encodes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use anyhow::{Context, Result, bail, ensure};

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

/// What a moment is written as.
pub struct Part<'a> {
    /// The folder to write in, which also holds the captions.
    pub dir: &'a Path,
    pub file: &'a str,
    /// An ASS caption file in `dir`, to draw on the pictures.
    pub captions: Option<&'a str>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Where the sound comes from.
    pub source: &'a Path,
    pub from_s: f64,
    pub seconds: f64,
    pub nvenc: bool,
}

/// An FFmpeg taking RGB pictures and writing one H.264 file with sound.
pub struct Writer {
    child: Child,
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
        // Every part has sound, silent if the source has none, so that the
        // parts can be joined.
        c.args([
            "-f",
            "lavfi",
            "-i",
            "anullsrc=channel_layout=stereo:sample_rate=48000",
        ]);
        let sound = has_sound(part.source);
        c.args(["-map", "0:v:0", "-map"])
            .arg(if sound { "1:a:0" } else { "2:a:0" });
        if let Some(captions) = part.captions {
            c.args(["-vf", &format!("ass={captions}")]);
        }
        if part.nvenc {
            c.args([
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p5",
                "-cq",
                "23",
                "-b:v",
                "0",
            ]);
        } else {
            c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "21"]);
        }
        c.args([
            "-pix_fmt", "yuv420p", "-c:a", "aac", "-ar", "48000", "-ac", "2",
        ])
        .args(["-shortest", "-video_track_timescale", "90000"])
        .arg(part.file)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
        let mut child = c.spawn().context("could not run ffmpeg")?;
        let into = child.stdin.take();
        Ok(Writer {
            child,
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
        let out = self.child.wait_with_output()?;
        if !out.status.success() {
            bail!(
                "ffmpeg could not write the video: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(())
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
