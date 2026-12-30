//! The first reading: everyone's pose in each picture of a stretch of video.
//! The pictures are read and people cut from them on one thread while the
//! graphics card reads those before, many at once.

use std::sync::Arc;
use std::sync::mpsc::sync_channel;

use vball_media::Frame;
use vball_vision::pose::Crop;

use super::*;

/// What to read of a video, and of whom.
pub(super) struct Stretch<'a> {
    pub film: &'a motion::Film<'a>,
    pub first: i64,
    pub last: i64,
    /// Pictures a second.
    pub rate: f64,
    pub boxes: &'a Boxes,
    pub people: &'a [u16],
    /// When each of them isn't to be read (see `leaps`).
    pub leaps: &'a [Vec<(i64, i64)>],
}

/// One person in one picture.
pub(super) struct Seen<'a> {
    /// Which of the people.
    pub slot: usize,
    pub t_ms: i64,
    pub picture: &'a [u8],
    /// How many pictures were read before this one.
    pub nth: usize,
    pub pose: Pose3d,
}

/// People cut out, waiting to be read together.
#[derive(Default)]
struct Waiting {
    input: Vec<f32>,
    crops: Vec<Crop>,
    /// Which of the people, how many pictures were before, and the picture.
    of: Vec<(usize, usize, Arc<Frame>)>,
}

/// Reads everyone through the stretch, telling `take` of each in turn.
pub(super) fn poses(
    model: &mut Pose3dModel,
    stretch: &Stretch,
    take: &mut dyn FnMut(Seen) -> Result<()>,
) -> Result<()> {
    let (cutter, together) = (model.cutter(), model.together());
    let film = stretch.film;
    std::thread::scope(|scope| {
        let (send, waiting) = sync_channel::<Waiting>(2);
        let reader = scope.spawn(move || -> Result<()> {
            let from = (stretch.first as f64 / 1000.0 - 0.1).max(0.0);
            let mut source =
                vball_media::stream(film.path, Some(from), film.size.0, film.size.1)?;
            let mut clock = Clock::new(stretch.first, stretch.rate);
            let mut next = Waiting::default();
            let mut nth = 0;
            while let Some(picture) = source.read()? {
                let t = picture.t_ms - film.start_ms;
                if t > stretch.last {
                    break;
                }
                if t < stretch.first || !clock.due(t) {
                    continue;
                }
                let picture = Arc::new(picture);
                for (slot, &person) in stretch.people.iter().enumerate() {
                    if stretch.leaps[slot].iter().any(|&(a, b)| a < t && t < b) {
                        continue;
                    }
                    let Some(bbox) = stretch.boxes.at(person, t) else {
                        continue;
                    };
                    let crop = cutter.crop(bbox, film.size);
                    cutter.prepare(&picture.rgb, film.size, crop, &mut next.input);
                    next.crops.push(crop);
                    next.of.push((slot, nth, picture.clone()));
                    // Nobody is listening any more once reading them has failed.
                    if next.crops.len() == together && send.send(std::mem::take(&mut next)).is_err()
                    {
                        return Ok(());
                    }
                }
                nth += 1;
            }
            let _ = send.send(next);
            Ok(())
        });
        for mut some in waiting {
            let poses = model.estimate(&some.crops, &mut some.input, film.size)?;
            for ((slot, nth, picture), pose) in some.of.into_iter().zip(poses) {
                take(Seen {
                    slot,
                    t_ms: picture.t_ms - film.start_ms,
                    picture: &picture.rgb,
                    nth,
                    pose,
                })?;
            }
        }
        reader.join().expect("reading the video failed")
    })
}
