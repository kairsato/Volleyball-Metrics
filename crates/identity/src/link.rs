//! Joins sightings into pieces of track, only where there is no doubt who is
//! who. A piece that stops early costs little, because pieces are named later.
//! A piece that swaps from one person to another can't be undone.

use crate::{Scene, iou};

/// How long someone may be missed for and still be joined on.
const MAX_GAP_MS: i64 = 350;
const LINK_IOU: f32 = 0.35;
/// Another box or track this close makes a join doubtful.
const RIVAL_IOU: f32 = 0.2;
const CROWDED_IOU: f32 = 0.25;
/// Below this likeness to the last sighting, something has changed.
const MIN_LIKENESS: f32 = 0.55;

struct Live {
    piece: usize,
    t_ms: i64,
    bbox: [f32; 4],
    /// Movement of the box centre, in pixels a millisecond.
    speed: [f32; 2],
}

impl Live {
    /// Where the box should be at `t_ms` if the person keeps going.
    fn expected(&self, t_ms: i64) -> [f32; 4] {
        let dt = (t_ms - self.t_ms) as f32;
        let [dx, dy] = [self.speed[0] * dt, self.speed[1] * dt];
        let b = self.bbox;
        [b[0] + dx, b[1] + dy, b[2] + dx, b[3] + dy]
    }
}

fn centre(b: [f32; 4]) -> [f32; 2] {
    [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
}

/// Each piece is a list of sighting indices in time order.
pub(crate) fn link(scene: &Scene) -> Vec<Vec<usize>> {
    let mut pieces: Vec<Vec<usize>> = Vec::new();
    let mut live: Vec<Live> = Vec::new();
    for picture in scene.pictures() {
        let t_ms = scene.sightings[picture.start].t_ms;
        live.retain(|l| t_ms - l.t_ms <= MAX_GAP_MS);
        let expected: Vec<[f32; 4]> = live.iter().map(|l| l.expected(t_ms)).collect();
        // Which tracks could each box be, and which boxes each track.
        let near: Vec<Vec<usize>> = picture
            .clone()
            .map(|i| {
                (0..live.len())
                    .filter(|&k| iou(scene.boxes[i], expected[k]) > RIVAL_IOU)
                    .collect()
            })
            .collect();
        let mut claims = vec![0usize; live.len()];
        for n in &near {
            for &k in n {
                claims[k] += 1;
            }
        }
        let mut ended = vec![false; live.len()];
        let mut started = Vec::new();
        for (near, i) in near.iter().zip(picture.clone()) {
            let bbox = scene.boxes[i];
            let crowded = picture
                .clone()
                .any(|j| j != i && iou(bbox, scene.boxes[j]) > CROWDED_IOU);
            let joined = match near[..] {
                [k] if !crowded && claims[k] == 1 && !ended[k] => {
                    let last = pieces[live[k].piece].last().copied();
                    let height = (bbox[3] - bbox[1]) / (live[k].bbox[3] - live[k].bbox[1]);
                    (iou(bbox, expected[k]) > LINK_IOU
                        && (0.75..=1.33).contains(&height)
                        && last.is_some_and(|j| scene.likeness(i, j) >= MIN_LIKENESS))
                    .then_some(k)
                }
                _ => None,
            };
            match joined {
                Some(k) => {
                    let l = &mut live[k];
                    let dt = (t_ms - l.t_ms).max(1) as f32;
                    let (now, before) = (centre(bbox), centre(l.bbox));
                    for a in 0..2 {
                        l.speed[a] = 0.5 * l.speed[a] + 0.5 * (now[a] - before[a]) / dt;
                    }
                    (l.t_ms, l.bbox) = (t_ms, bbox);
                    pieces[l.piece].push(i);
                }
                None => {
                    // Rather than risk a swap, whatever it might have been ends here.
                    for &k in near {
                        ended[k] = true;
                    }
                    started.push(Live {
                        piece: pieces.len(),
                        t_ms,
                        bbox,
                        speed: [0.0; 2],
                    });
                    pieces.push(vec![i]);
                }
            }
        }
        let mut k = 0;
        live.retain(|l| {
            // A track that was just continued stays, whatever else was near it.
            let keep = l.t_ms == t_ms || !ended[k];
            k += 1;
            keep
        });
        live.extend(started);
    }
    pieces
}
