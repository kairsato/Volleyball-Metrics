//! Person detectors.

use anyhow::{Result, bail};
use ort::session::Session;
use serde::{Deserialize, Serialize};

use crate::image::{Filter, letterbox, planar, resize};
use crate::manifest::ModelSpec;
use crate::runtime::{Runtime, run};

/// A box in fractions of the frame.
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Found {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub score: f32,
    pub class: u32,
}

/// Runs an Ultralytics detector exported without a separate NMS step
/// (output rows of `x1, y1, x2, y2, score, class`) or with raw candidates.
pub fn yolo(
    session: &mut Session,
    rgb: &[u8],
    w: u32,
    h: u32,
    tw: u32,
    th: u32,
    threshold: f32,
) -> Result<Vec<Found>> {
    let (boxed, lb) = letterbox(rgb, w, h, tw, th)?;
    let mut input = Vec::with_capacity(boxed.len());
    planar(&boxed, [0.0; 3], [1.0; 3], &mut input);
    let name = session.outputs()[0].name().to_string();
    let out = run(session, &[1, 3, th as usize, tw as usize], &input, &[&name])?.remove(0);
    let make = |x1: f32, y1: f32, x2: f32, y2: f32, score: f32, class: u32| {
        let (ax, ay) = lb.to_source(x1, y1);
        let (bx, by) = lb.to_source(x2, y2);
        Found {
            x1: ax,
            y1: ay,
            x2: bx,
            y2: by,
            score,
            class,
        }
    };
    let found = match out.shape[..] {
        [1, _, 6] => out
            .data
            .as_chunks::<6>()
            .0
            .iter()
            .filter(|r| r[4] >= threshold)
            .map(|r| make(r[0], r[1], r[2], r[3], r[4], r[5] as u32))
            .collect(),
        // [1, 4 + classes, candidates] with centre-size boxes.
        [1, rows, n] if rows > 4 => {
            let d = &out.data;
            let all: Vec<Found> = (0..n)
                .filter_map(|i| {
                    let (class, score) = (4..rows)
                        .map(|r| (r - 4, d[r * n + i]))
                        .max_by(|a, b| a.1.total_cmp(&b.1))?;
                    (score >= threshold).then(|| {
                        let (cx, cy, bw, bh) = (d[i], d[n + i], d[2 * n + i], d[3 * n + i]);
                        make(
                            cx - bw / 2.0,
                            cy - bh / 2.0,
                            cx + bw / 2.0,
                            cy + bh / 2.0,
                            score,
                            class as u32,
                        )
                    })
                })
                .collect();
            suppress(all, 0.7)
        }
        _ => bail!("unexpected detector output shape {:?}", out.shape),
    };
    Ok(found)
}

fn overlap(a: &Found, b: &Found) -> f32 {
    let inter =
        (a.x2.min(b.x2) - a.x1.max(b.x1)).max(0.0) * (a.y2.min(b.y2) - a.y1.max(b.y1)).max(0.0);
    let union = (a.x2 - a.x1) * (a.y2 - a.y1) + (b.x2 - b.x1) * (b.y2 - b.y1) - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

/// Keeps the strongest of each group of overlapping boxes of the same class.
fn suppress(mut found: Vec<Found>, limit: f32) -> Vec<Found> {
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Found> = Vec::new();
    for f in found {
        if !kept
            .iter()
            .any(|k| k.class == f.class && overlap(k, &f) > limit)
        {
            kept.push(f);
        }
    }
    kept
}

pub enum PlayerModel {
    Yolo {
        session: Session,
        width: u32,
        height: u32,
        threshold: f32,
    },
    RfDetr {
        session: Session,
        size: u32,
        threshold: f32,
    },
}

impl PlayerModel {
    pub fn open(
        spec: &ModelSpec,
        models_dir: &std::path::Path,
        runtime: &Runtime,
    ) -> Result<PlayerModel> {
        let session = runtime.load(&spec.verified_path(models_dir)?)?;
        let threshold = spec.threshold;
        Ok(match spec.kind.as_str() {
            "yolo-person" => {
                let [width, height] = spec.input.unwrap_or([1280, 736]);
                PlayerModel::Yolo {
                    session,
                    width,
                    height,
                    threshold,
                }
            }
            "rfdetr-person" => {
                let [size, _] = spec.input.unwrap_or([704, 704]);
                PlayerModel::RfDetr {
                    session,
                    size,
                    threshold,
                }
            }
            other => bail!("don't know how to run a player model of kind {other}"),
        })
    }

    /// People in one picture.
    pub fn detect(&mut self, rgb: &[u8], w: u32, h: u32) -> Result<Vec<Found>> {
        match self {
            PlayerModel::Yolo {
                session,
                width,
                height,
                threshold,
            } => {
                let mut found = yolo(session, rgb, w, h, *width, *height, *threshold)?;
                found.retain(|f| f.class == 0);
                Ok(found)
            }
            PlayerModel::RfDetr {
                session,
                size,
                threshold,
            } => {
                let s = *size;
                let small = resize(rgb, w, h, s, s, 3, Filter::Linear)?;
                let mut input = Vec::with_capacity(small.len());
                planar(
                    &small,
                    [0.485, 0.456, 0.406],
                    [0.229, 0.224, 0.225],
                    &mut input,
                );
                let out = run(
                    session,
                    &[1, 3, s as usize, s as usize],
                    &input,
                    &["dets", "labels"],
                )?;
                let (boxes, logits) = (&out[0], &out[1]);
                let classes = *logits.shape.last().unwrap_or(&0);
                if classes < 2 || boxes.data.len() / 4 != logits.data.len() / classes {
                    bail!(
                        "unexpected RF-DETR outputs {:?} and {:?}",
                        boxes.shape,
                        logits.shape
                    );
                }
                // RF-DETR keeps COCO's numbering, where 1 is "person".
                Ok(boxes
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(logits.data.chunks_exact(classes))
                    .filter_map(|(b, l)| {
                        let score = 1.0 / (1.0 + (-l[1]).exp());
                        (score >= *threshold).then(|| Found {
                            x1: b[0] - b[2] / 2.0,
                            y1: b[1] - b[3] / 2.0,
                            x2: b[0] + b[2] / 2.0,
                            y2: b[1] + b[3] / 2.0,
                            score,
                            class: 0,
                        })
                    })
                    .collect())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_boxes_are_merged() {
        let f = |x: f32, score| Found {
            x1: x,
            y1: 0.0,
            x2: x + 0.2,
            y2: 0.4,
            score,
            class: 0,
        };
        let kept = suppress(vec![f(0.10, 0.6), f(0.11, 0.9), f(0.60, 0.5)], 0.7);
        assert_eq!(
            kept.iter().map(|k| k.score).collect::<Vec<_>>(),
            vec![0.9, 0.5]
        );
    }
}
