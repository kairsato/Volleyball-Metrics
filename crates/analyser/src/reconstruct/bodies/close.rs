//! One player read closely around one moment: every picture the video has, up
//! to sixty a second, so that a quick movement such as a set is seen whole. A
//! rally's bodies are read half as often, which can miss a hand's push.

use super::*;

/// One player to read closely: around `t_ms`, from `from_ms` to `to_ms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Close {
    pub t_ms: i64,
    pub person: u16,
    pub from_ms: i64,
    pub to_ms: i64,
}
/// The most pictures read a second.
const CLOSE_RATE: f64 = 60.0;

fn close_file(t_ms: i64, person: u16) -> String {
    format!("close-{t_ms}-{person}.json")
}

/// What one close reading was made from: the rally's stamp over the same
/// stretch, and whose it is.
fn close_stamp(
    library: &Library,
    id: i64,
    models: &Path,
    camera: &Camera,
    boxes: &Boxes,
    close: &Close,
) -> Result<String> {
    let rally = stamp(
        library,
        id,
        models,
        camera,
        boxes,
        close.from_ms,
        close.to_ms,
    )?;
    Ok(format!(
        "{rally} close {} {} {}",
        close.person, close.from_ms, close.to_ms
    ))
}

/// One player's body around `t_ms` as last read closely, and whether it still
/// matches the video as now marked.
pub fn load_close(
    library: &Library,
    id: i64,
    models: &Path,
    close: &Close,
) -> Result<(Option<Bodies>, bool)> {
    let saved: Option<Bodies> = library
        .reconstruction(id, &close_file(close.t_ms, close.person))?
        .and_then(|b| serde_json::from_slice(&b).ok());
    let Some(camera) = camera(library, id)? else {
        return Ok((None, false));
    };
    let boxes = Boxes::of(library, id)?;
    let current = match (
        &saved,
        close_stamp(library, id, models, &camera, &boxes, close),
    ) {
        (Some(b), Ok(s)) => b.stamp == s,
        _ => false,
    };
    Ok((saved, current))
}

/// Reads one player closely and saves their body in the library; `stage` is
/// what the progress is reported as.
pub fn build_close(
    library: &Library,
    id: i64,
    models: &Path,
    runtime: &Runtime,
    close: &Close,
    stage: &str,
    progress: &mut Progress,
) -> Result<Bodies> {
    let (t_ms, person) = (close.t_ms, close.person);
    let video = library.get(id)?.video;
    let proxy = library.proxy_path(id);
    let path = Path::new(&video.path);
    let path = if path.is_file() {
        path
    } else {
        proxy.as_path()
    };
    if !path.is_file() {
        bail!("the video is no longer at {}", video.path);
    }
    let camera = camera(library, id)?.context("mark the court first")?;
    let boxes = Boxes::of(library, id)?;
    let stamp = close_stamp(library, id, models, &camera, &boxes, close)?;
    let (first, last) = (close.from_ms, close.to_ms);
    let aspect = (camera.width / camera.height) as f32;
    let boxes = everyone(&boxes, aspect, first - MARGIN_MS, last + MARGIN_MS);
    let tall_over_wide = (camera.height / camera.width) as f32;
    let leaps = leaps(&boxes, &[person], first, last, tall_over_wide).remove(0);
    let floor = crate::reconstruct::hall::load(library, id, models)?
        .0
        .map(|h| h.floor_colour);
    let mut colours = Colours {
        floor,
        ..Colours::default()
    };

    let manifest = Manifest::read(models)?;
    let film = motion::Film {
        path,
        size: (video.width, video.height),
        start_ms: (video.start_s * 1000.0).round() as i64,
    };
    // Every picture the video has, up to the most read.
    let rate = if video.fps > 1.0 {
        video.fps.min(CLOSE_RATE) + 0.5
    } else {
        30.0
    };
    let span = (last - first).max(1);
    let mut readings = Vec::new();
    let able = motion::able(&manifest, models, runtime.device);
    let open = || MotionModel::open(&manifest, models, runtime);
    let movement = std::thread::scope(|scope| {
        let movement = able.then(|| scope.spawn(&open));
        let spec = manifest.get(POSE3D_MODEL)?;
        let mut model = Pose3dModel::open(spec, models, runtime, TOGETHER)?;
        let stretch = read::Stretch {
            film: &film,
            first,
            last,
            rate,
            boxes: &boxes,
            people: &[person],
            leaps: std::slice::from_ref(&leaps),
        };
        read::poses(&mut model, &stretch, &mut |seen| {
            if readings.len().is_multiple_of(4) {
                colours.sample(seen.picture, film.size, &seen.pose);
            }
            readings.push(Reading {
                t_ms: seen.t_ms,
                pose: seen.pose,
            });
            progress(stage, ((seen.t_ms - first) * 60 / span) as usize, 100)
        })?;
        anyhow::Ok(movement.map(|m| m.join().expect("opening the models failed")))
    })?;
    let movement = movement.map(|m| m.or_else(|_| open()));
    if readings.len() < LEAST {
        bail!("the player was hardly in the picture around this moment");
    }

    let played = touches(library, id, first, last)?;
    let times: Vec<i64> = played.iter().map(|t| t.t_ms).collect();
    let first_read = arms_read(&camera, &[person], std::slice::from_ref(&readings));
    let mut people = shape(
        &camera,
        &boxes,
        &[person],
        vec![readings],
        std::slice::from_ref(&colours),
        &times,
    );
    moved(
        &mut people,
        &camera,
        &film,
        movement,
        &played,
        &first_read,
        &mut |done| progress(stage, 60 + done * 40 / 100, 100),
    )?;
    let out = Bodies {
        stamp,
        from_ms: first,
        to_ms: last,
        people,
    };
    library.save_reconstruction(id, &close_file(t_ms, person), &serde_json::to_vec(&out)?)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_reading_takes_every_picture_of_a_sixty_a_second_video() {
        let fps: f64 = 59.94;
        let mut clock = Clock::new(0, fps.min(CLOSE_RATE) + 0.5);
        let read = (0..120)
            .map(|i| (f64::from(i) * 1000.0 / fps).round() as i64)
            .filter(|&t| clock.due(t))
            .count();
        assert_eq!(read, 120);
    }
}
