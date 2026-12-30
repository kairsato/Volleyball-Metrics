//! Reading video through the `ffmpeg` and `ffprobe` programs.
//! Frames are identified by their timestamps, never by counting.

pub mod cut;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VideoInfo {
    /// Size as displayed, after any rotation flag.
    pub width: u32,
    pub height: u32,
    pub duration_s: f64,
    /// Average frames a second. Phone video varies, so use it only to choose strides.
    pub fps: f64,
    pub codec: String,
    pub color_transfer: String,
    pub rotation: i32,
    /// Timestamp of the first picture, which is not always zero.
    pub start_s: f64,
}

impl VideoInfo {
    /// HDR pictures would reach the models with the wrong brightness.
    pub fn is_hdr(&self) -> bool {
        matches!(self.color_transfer.as_str(), "arib-std-b67" | "smpte2084")
    }

    /// The size pictures are analysed at: at most 1920 across, both sides even.
    pub fn analysis_size(&self) -> (u32, u32) {
        let width = self.width.min(1920) & !1;
        let height =
            (width as f64 * self.height as f64 / self.width as f64 / 2.0).round() as u32 * 2;
        (width, height)
    }
}

/// A program that never opens a console window of its own.
fn program(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(name);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

#[derive(Deserialize)]
struct ProbeOut {
    streams: Vec<ProbeStream>,
    format: ProbeFormat,
}

#[derive(Deserialize)]
struct ProbeStream {
    width: u32,
    height: u32,
    codec_name: String,
    #[serde(default)]
    color_transfer: String,
    #[serde(default)]
    avg_frame_rate: String,
    #[serde(default)]
    start_time: String,
    #[serde(default)]
    side_data_list: Vec<SideData>,
}

#[derive(Deserialize)]
struct SideData {
    #[serde(default)]
    rotation: Option<i32>,
}

#[derive(Deserialize)]
struct ProbeFormat {
    duration: String,
}

pub fn probe(path: &Path) -> Result<VideoInfo> {
    let out = program("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .arg("stream=width,height,codec_name,color_transfer,avg_frame_rate,start_time:stream_side_data=rotation:format=duration")
        .args(["-of", "json"])
        .arg(path)
        .output()
        .context("could not run ffprobe; is FFmpeg installed and on PATH?")?;
    if !out.status.success() {
        bail!(
            "ffprobe failed on {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    parse_probe(&out.stdout).with_context(|| format!("reading {}", path.display()))
}

#[derive(Deserialize)]
struct Tagged {
    #[serde(default)]
    format: Tags,
}

#[derive(Deserialize, Default)]
struct Tags {
    #[serde(default)]
    tags: std::collections::HashMap<String, String>,
}

/// When a video was filmed, in ms since 1970, if its file says. Some cameras write
/// down when they started and others when they stopped, so it is only for telling
/// which of several videos came first.
pub fn filmed(path: &Path) -> Result<Option<i64>> {
    let out = program("ffprobe")
        .args(["-v", "error", "-show_entries", "format_tags=creation_time", "-of", "json"])
        .arg(path)
        .output()
        .context("could not run ffprobe; is FFmpeg installed and on PATH?")?;
    if !out.status.success() {
        bail!("ffprobe failed on {}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    let read: Tagged = serde_json::from_slice(&out.stdout)?;
    Ok(read.format.tags.get("creation_time").and_then(|t| moment(t)))
}

/// Reads `2026-08-26T09:12:33.000000Z`. Nothing for the dates a camera with no
/// clock writes: the start of 1904 or 1970.
fn moment(text: &str) -> Option<i64> {
    let (day, time) = text.trim_end_matches('Z').split_once('T')?;
    let mut day = day.splitn(3, '-').map(|n| n.parse::<i64>());
    let (y, m, d) = (day.next()?.ok()?, day.next()?.ok()?, day.next()?.ok()?);
    let mut time = time.splitn(3, ':').map(|n| n.parse::<f64>());
    let (hours, minutes, seconds) = (time.next()?.ok()?, time.next()?.ok()?, time.next()?.ok()?);
    if y <= 1970 || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days since 1970, with years that start in March so that a leap day ends one.
    let (year, month) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + d - 1 - 719_468;
    Some(days * 86_400_000 + ((hours * 3600.0 + minutes * 60.0 + seconds) * 1000.0).round() as i64)
}

fn parse_probe(json: &[u8]) -> Result<VideoInfo> {
    let p: ProbeOut = serde_json::from_slice(json)?;
    let s = p.streams.into_iter().next().context("no video stream")?;
    let rotation = s
        .side_data_list
        .iter()
        .find_map(|d| d.rotation)
        .unwrap_or(0);
    let turned = rotation.rem_euclid(180) == 90;
    Ok(VideoInfo {
        width: if turned { s.height } else { s.width },
        height: if turned { s.width } else { s.height },
        duration_s: p.format.duration.parse().context("no duration")?,
        fps: rate(&s.avg_frame_rate).context("no frame rate")?,
        codec: s.codec_name,
        color_transfer: s.color_transfer,
        rotation,
        start_s: s.start_time.parse().unwrap_or(0.0),
    })
}

/// Reads FFmpeg's `30000/1001` form.
fn rate(text: &str) -> Option<f64> {
    let (n, d) = text.split_once('/')?;
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (n > 0.0 && d > 0.0).then(|| n / d)
}

/// One decoded picture, RGB, three bytes a pixel.
pub struct Frame {
    pub t_ms: i64,
    pub rgb: Vec<u8>,
}

pub struct Window {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Frame>,
}

/// Where a window of video starts, how long it is and what size to deliver it.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub start_s: f64,
    pub count: u32,
    pub width: u32,
    pub height: u32,
}

fn ffmpeg(
    path: &Path,
    start_s: Option<f64>,
    count: Option<u32>,
    width: u32,
    height: u32,
) -> Command {
    let mut c = program("ffmpeg");
    c.args([
        "-v",
        "info",
        "-nostdin",
        "-nostats",
        "-hide_banner",
        "-hwaccel",
        "auto",
    ]);
    if let Some(s) = start_s {
        c.arg("-ss").arg(format!("{s:.4}"));
    }
    // Keep the file's own timestamps through the seek.
    c.arg("-copyts")
        .arg("-i")
        .arg(path)
        .args(["-map", "0:v:0", "-an", "-fps_mode", "passthrough"]);
    if let Some(n) = count {
        c.arg("-frames:v").arg(n.to_string());
    }
    c.arg("-vf")
        .arg(format!("scale={width}:{height}:flags=bilinear,showinfo"));
    c
}

/// The timestamp in one line the `showinfo` filter writes for a picture.
fn parse_time(line: &str) -> Option<i64> {
    if !line.contains("Parsed_showinfo") || !line.contains(" n:") {
        return None;
    }
    let value = line.split("pts_time:").nth(1)?.split_whitespace().next()?;
    value
        .parse::<f64>()
        .ok()
        .map(|s| (s * 1000.0).round() as i64)
}

fn parse_times(log: &str) -> Vec<i64> {
    log.lines().filter_map(parse_time).collect()
}

/// Pictures arriving one at a time from a running FFmpeg.
pub struct Frames {
    child: Child,
    out: ChildStdout,
    times: Receiver<i64>,
    errors: Arc<Mutex<VecDeque<String>>>,
    size: usize,
}

/// Starts reading `path` from `start_s` (the file's own time), scaled to the size given.
pub fn stream(path: &Path, start_s: Option<f64>, width: u32, height: u32) -> Result<Frames> {
    frames(
        ffmpeg(path, start_s, None, width, height),
        width as usize * height as usize * 3,
    )
}

fn frames(mut command: Command, size: usize) -> Result<Frames> {
    let mut child = command
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run ffmpeg; is FFmpeg installed and on PATH?")?;
    let err = child.stderr.take().context("no stderr")?;
    let out = child.stdout.take().context("no stdout")?;
    let (send, times) = channel();
    let errors = Arc::new(Mutex::new(VecDeque::new()));
    let tail = errors.clone();
    // Ends by itself when FFmpeg closes the pipe.
    std::thread::spawn(move || {
        for line in BufReader::new(err).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line).into_owned();
            if let Some(t) = parse_time(&line) {
                if send.send(t).is_err() {
                    break;
                }
            } else if !line.contains("Parsed_showinfo")
                && let Ok(mut tail) = tail.lock()
            {
                tail.push_back(line);
                if tail.len() > 6 {
                    tail.pop_front();
                }
            }
        }
    });
    Ok(Frames {
        child,
        out,
        times,
        errors,
        size,
    })
}

impl Frames {
    /// The next picture, or `None` at the end of the video.
    pub fn read(&mut self) -> Result<Option<Frame>> {
        let mut rgb = vec![0u8; self.size];
        match self.out.read_exact(&mut rgb) {
            Ok(()) => {
                let t_ms = self
                    .times
                    .recv()
                    .context("ffmpeg gave a picture without a timestamp")?;
                Ok(Some(Frame { t_ms, rgb }))
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                if !self.child.wait()?.success() {
                    let tail = self.errors.lock().map(|t| t.clone()).unwrap_or_default();
                    bail!("ffmpeg could not decode: {}", Vec::from(tail).join(" | "));
                }
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The whole sound of a video as one channel, `rate` samples a second, keeping
/// time with the picture. Empty if it has none.
pub fn sound(path: &Path, rate: usize) -> Result<Vec<i16>> {
    let mut child = program("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-map", "0:a:0?", "-vn", "-ac", "1", "-ar", &rate.to_string()])
        // A gap in the sound stays a gap.
        .args(["-af", "aresample=async=1:first_pts=0", "-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run ffmpeg; is FFmpeg installed and on PATH?")?;
    let mut err = child.stderr.take().context("no stderr")?;
    let said = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = err.read_to_end(&mut text);
        String::from_utf8_lossy(&text).trim().to_string()
    });
    let mut bytes = Vec::new();
    child.stdout.take().context("no stdout")?.read_to_end(&mut bytes)?;
    let done = child.wait()?;
    let said = said.join().unwrap_or_default();
    if !done.success() {
        // A video without sound is an ordinary one.
        if said.contains("does not contain any stream") || said.contains("matches no streams") {
            return Ok(Vec::new());
        }
        bail!("ffmpeg could not read the sound: {said}");
    }
    Ok(bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect())
}

pub fn decode(path: &Path, span: Span) -> Result<Window> {
    let mut source = frames(
        ffmpeg(
            path,
            Some(span.start_s),
            Some(span.count),
            span.width,
            span.height,
        ),
        span.width as usize * span.height as usize * 3,
    )?;
    let mut pictures = Vec::with_capacity(span.count as usize);
    while let Some(frame) = source.read()? {
        pictures.push(frame);
    }
    if pictures.is_empty() {
        bail!("no pictures in {} at {} s", path.display(), span.start_s);
    }
    Ok(Window {
        width: span.width,
        height: span.height,
        frames: pictures,
    })
}

/// Whether this computer's FFmpeg can encode H.264 on an NVIDIA GPU.
pub fn has_nvenc() -> bool {
    program("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "nullsrc=size=256x256"])
        .args(["-frames:v", "1", "-c:v", "h264_nvenc", "-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Starts making the copy that is played back: H.264 with a keyframe every half
/// second so that seeking is quick, and picture times that start at zero and
/// otherwise match the original's.
pub fn spawn_proxy(path: &Path, out: &Path, info: &VideoInfo, nvenc: bool) -> Result<Child> {
    let (width, height) = info.analysis_size();
    let keyframes = (info.fps / 2.0).round().max(1.0).to_string();
    let mut c = program("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-y", "-hwaccel", "auto", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-vf"])
        .arg(format!(
            "scale={width}:{height}:flags=bilinear,setpts=PTS-STARTPTS"
        ))
        .args(["-af", "aresample=async=1:first_pts=0"])
        .args([
            "-fps_mode",
            "passthrough",
            // Without this the encoder counts in whole pictures and rounds
            // each time to the nearest one, up to half a picture out.
            "-enc_time_base",
            "1/90000",
            "-video_track_timescale",
            "90000",
        ]);
    if nvenc {
        c.args([
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p4",
            "-cq",
            "32",
            "-b:v",
            "0",
        ]);
    } else {
        c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "26"]);
    }
    // No B-frames, so pictures are stored in the order they are shown.
    c.args(["-g", &keyframes, "-bf", "0", "-pix_fmt", "yuv420p"])
        .args([
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("could not run ffmpeg")
}

/// Writes the same pictures `decode` returns as `0000.jpg`, `0001.jpg`, and so on.
pub fn export_jpegs(path: &Path, span: Span, dir: &Path) -> Result<usize> {
    std::fs::create_dir_all(dir)?;
    let out = ffmpeg(
        path,
        Some(span.start_s),
        Some(span.count),
        span.width,
        span.height,
    )
    .args(["-q:v", "3", "-start_number", "0", "-y"])
    .arg(dir.join("%04d.jpg"))
    .output()
    .context("could not run ffmpeg")?;
    if !out.status.success() {
        bail!("ffmpeg could not export frames from {}", path.display());
    }
    // showinfo can see one frame past the limit; that one is not written.
    Ok(parse_times(&String::from_utf8_lossy(&out.stderr))
        .len()
        .min(span.count as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_swaps_the_size() {
        let json = br#"{"streams":[{"width":1920,"height":1080,"codec_name":"hevc","avg_frame_rate":"30000/1001",
            "side_data_list":[{"rotation":-90}]}],"format":{"duration":"12.5"}}"#;
        let v = parse_probe(json).unwrap();
        assert_eq!((v.width, v.height, v.rotation), (1080, 1920, -90));
    }

    #[test]
    fn when_it_was_filmed_is_read_and_a_missing_clock_is_not() {
        assert_eq!(moment("1970-01-01T00:00:00.000000Z"), None);
        assert_eq!(moment("1904-01-01T00:00:00Z"), None);
        assert_eq!(moment("yesterday"), None);
        assert_eq!(moment("2000-02-29T00:00:00Z"), Some(951_782_400_000));
        assert_eq!(moment("2026-08-26T09:12:33.500000Z"), Some(1_787_735_553_500));
    }

    #[test]
    fn timestamps_come_from_showinfo() {
        let log = "[Parsed_showinfo_1 @ 0x1] config in time_base: 1/90000\n\
                   [Parsed_showinfo_1 @ 0x1] n:   0 pts: 900000 pts_time:10      duration: 3000\n\
                   [Parsed_showinfo_1 @ 0x1] n:   1 pts: 903003 pts_time:10.0334 duration: 3000\n";
        assert_eq!(parse_times(log), vec![10_000, 10_033]);
    }

    #[test]
    fn a_video_gives_its_sound_or_nothing() {
        let made = |name: &str, sound: &[&str]| {
            let file = std::env::temp_dir().join(format!("vball-media-{name}-{}.mp4", std::process::id()));
            let done = Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=64x36:rate=25:duration=2"])
                .args(sound)
                .arg(&file)
                .status()
                .unwrap();
            assert!(done.success());
            let heard = super::sound(&file, 24_000).unwrap();
            std::fs::remove_file(&file).ok();
            heard
        };
        assert!(made("silent", &[]).is_empty());
        let heard = made("tone", &["-f", "lavfi", "-i", "sine=frequency=3000:duration=2", "-ac", "2"]);
        assert!(heard.len().abs_diff(48_000) < 2400, "{} samples", heard.len());
        // Once up and once down each turn, over half a second in the middle.
        let turns = heard[18_000..30_000].windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        assert!(turns.abs_diff(3000) < 30, "{turns} crossings");
    }

    /// Decodes a real generated file, so a change in FFmpeg's log format is caught.
    #[test]
    fn decodes_a_generated_clip() {
        let file =
            std::env::temp_dir().join(format!("vball-media-test-{}.mp4", std::process::id()));
        let made = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x36:rate=25:duration=2",
            ])
            .arg(&file)
            .status()
            .unwrap();
        assert!(made.success());
        let span = Span {
            start_s: 1.0,
            count: 5,
            width: 32,
            height: 18,
        };
        let w = decode(&file, span).unwrap();
        std::fs::remove_file(&file).ok();
        assert_eq!(w.frames.len(), 5);
        assert_eq!(w.frames[0].rgb.len(), 32 * 18 * 3);
        assert_eq!(
            w.frames.iter().map(|f| f.t_ms).collect::<Vec<_>>(),
            vec![1000, 1040, 1080, 1120, 1160]
        );
    }
}
