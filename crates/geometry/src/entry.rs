//! The court as someone marked it on a picture: solving the camera from those
//! points, and saying whether the answer can be trusted.

use std::collections::BTreeMap;

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vball_core::court;

use crate::{Fit, Seen, net_check_px, solve};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct CourtEntry {
    /// Landmark id to position, as fractions of the frame.
    pub points: BTreeMap<String, [f64; 2]>,
    pub net_height: f64,
    /// Who placed the points: `claude`, `old-project` or `you`.
    pub placed_by: String,
    pub confirmed: bool,
    pub fit: Option<Fit>,
}

/// Limits, in pixels at 1920 wide, beyond which a court can't be confirmed.
const MAX_NET_CHECK_PX: f64 = 40.0;
const MAX_RMS_PX: f64 = 15.0;

/// Why a solved court must not be used, if it mustn't. A wrong fit can still
/// look consistent, so the net has to stand where the floor says it should.
fn rejection(net_check_px: Option<f64>, rms_px: f64, width: f64) -> Option<String> {
    let scale = 1920.0 / width;
    match net_check_px {
        None => Some("Add four floor points and a net top, so the net can be checked.".into()),
        Some(c) if c * scale > MAX_NET_CHECK_PX => Some(format!(
            "Rejected: the net doesn't stand over the centre line ({:.0} px off).",
            c * scale
        )),
        _ if rms_px * scale > MAX_RMS_PX => Some(format!(
            "Rejected: the points miss the fit by {:.0} px.",
            rms_px * scale
        )),
        _ => None,
    }
}

fn mirrored(id: &str) -> String {
    if let Some(a) = id.strip_suffix("_left") {
        format!("{a}_right")
    } else if let Some(a) = id.strip_suffix("_right") {
        format!("{a}_left")
    } else {
        id.to_string()
    }
}

fn seen(entry: &CourtEntry, w: f64, h: f64, mirror: bool) -> Vec<Seen> {
    entry
        .points
        .iter()
        .filter_map(|(id, p)| {
            let id = if mirror { mirrored(id) } else { id.clone() };
            let mark = court::landmark(&id)?;
            Some(Seen {
                world: mark.position(entry.net_height),
                pixel: [p[0] * w, p[1] * h],
            })
        })
        .collect()
}

/// Solves the camera, also trying left and right swapped, which is easy to get
/// wrong from the side. Returns the fit and whether it needed swapping.
pub fn fit(entry: &CourtEntry, w: f64, h: f64) -> Result<(Fit, bool)> {
    let straight = solve(&seen(entry, w, h, false), w, h);
    let swapped = solve(&seen(entry, w, h, true), w, h);
    match (straight, swapped) {
        (Ok(a), Ok(b)) if b.rms_px < 0.7 * a.rms_px => Ok((b, true)),
        (Ok(a), _) => Ok((a, false)),
        (Err(_), Ok(b)) => Ok((b, true)),
        (Err(e), Err(_)) => Err(anyhow!("{e}")),
    }
}

/// The court drawn through the solved camera, with anything that looks wrong.
pub fn describe(entry: &CourtEntry, w: f64, h: f64) -> Value {
    let (fit, swapped) = match fit(entry, w, h) {
        Ok(f) => f,
        Err(e) => return json!({ "error": e.to_string() }),
    };
    // Lines are cut into short pieces so that lens curvature shows. The wireframe
    // is the same left to right, so it needs no change when points were swapped.
    let lines: Vec<Value> = court::wireframe(entry.net_height)
        .into_iter()
        .map(|(kind, a, b)| {
            let points: Vec<Option<[f64; 2]>> = (0..=40)
                .map(|i| {
                    let t = i as f64 / 40.0;
                    let p = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
                    fit.camera.project(p).map(|q| [q[0] / w, q[1] / h])
                })
                .collect();
            json!({ "kind": kind, "points": points })
        })
        .collect();
    // Where every point should be, so that only a few have to be clicked.
    let predicted: serde_json::Map<String, Value> = court::LANDMARKS
        .iter()
        .filter_map(|l| {
            let at = if swapped {
                court::landmark(&mirrored(l.id))?
            } else {
                l
            };
            let q = fit.camera.project(at.position(entry.net_height))?;
            Some((l.id.to_string(), json!([q[0] / w, q[1] / h])))
        })
        .collect();
    let check = net_check_px(&seen(entry, w, h, swapped), w, h);
    let mut warnings = Vec::new();
    let floor = entry
        .points
        .keys()
        .filter(|k| court::landmark(k).is_some_and(|l| l.on_floor()))
        .count();
    if entry.points.len() == floor {
        warnings.push(
            "No net points, so height can't be checked. Add the net top at each sideline."
                .to_string(),
        );
    }
    if fit.rms_px > 8.0 {
        warnings.push(format!(
            "Points miss the fit by {:.0} px. One may be on the wrong line.",
            fit.rms_px
        ));
    }
    if let Some(c) = check.filter(|c| *c > 25.0) {
        warnings.push(format!(
            "The floor alone puts the net {c:.0} px from where you marked it."
        ));
    }
    let [x, y, z] = fit.position_m;
    if z > 15.0 || x.abs() > 60.0 || y.abs() > 60.0 {
        warnings.push("The camera position is implausible.".to_string());
    }
    json!({ "rms_px": fit.rms_px, "net_check_px": check, "camera_m": fit.position_m,
            "focal_px": fit.camera.focal_px, "k1": fit.camera.k1, "swapped": swapped,
            "lines": lines, "predicted": predicted, "warnings": warnings,
            "rejected": rejection(check, fit.rms_px, w) })
}

/// Takes points someone marked, as fractions of the picture, solves them and
/// says what to show. It stays unconfirmed if the answer can't be trusted.
pub fn mark(
    points: BTreeMap<String, [f64; 2]>,
    net_height: f64,
    confirmed: bool,
    w: f64,
    h: f64,
) -> Result<(CourtEntry, Value)> {
    if !(2.0..=2.6).contains(&net_height) || points.keys().any(|k| court::landmark(k).is_none()) {
        bail!("bad court input");
    }
    let mut entry = CourtEntry {
        points,
        net_height,
        placed_by: "you".into(),
        confirmed,
        fit: None,
    };
    entry.fit = fit(&entry, w, h).ok().map(|f| f.0);
    let shown = describe(&entry, w, h);
    entry.confirmed &= entry.fit.is_some() && shown["rejected"].is_null();
    Ok((entry, shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_net_in_the_wrong_place_is_rejected() {
        assert!(rejection(Some(5.0), 3.0, 1920.0).is_none());
        assert!(
            rejection(Some(60.0), 3.0, 1920.0)
                .unwrap()
                .contains("centre line")
        );
        assert!(rejection(Some(5.0), 20.0, 1920.0).is_some());
        assert!(rejection(None, 1.0, 1920.0).is_some());
    }

    #[test]
    fn five_points_predict_the_rest() {
        let camera = crate::Camera {
            rotation: [std::f64::consts::FRAC_PI_2, 0.0, 0.0],
            translation: [-4.5, 1.7, 4.0],
            focal_px: 800.0,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let at = |id: &str| {
            let world = court::landmark(id).unwrap().position(2.43);
            let q = camera.project(world).unwrap();
            [q[0] / 1920.0, q[1] / 1080.0]
        };
        let points = [
            "far_left",
            "far_right",
            "near3_left",
            "near3_right",
            "net_left",
        ]
        .into_iter()
        .map(|id| (id.to_string(), at(id)))
        .collect();
        let (entry, shown) = mark(points, 2.43, true, 1920.0, 1080.0).unwrap();
        assert!(entry.confirmed, "{}", shown["rejected"]);
        for id in ["mid_left", "far3_right", "net_right", "ant_left"] {
            let there = &shown["predicted"][id];
            for (k, want) in at(id).into_iter().enumerate() {
                let got = there[k].as_f64().unwrap();
                assert!((got - want).abs() < 0.003, "{id}: {got} for {want}");
            }
        }
    }

    /// One half of the court, with its near corners outside the picture, is enough:
    /// the other half is predicted, including its far corners.
    #[test]
    fn one_half_predicts_the_other() {
        let camera = crate::Camera {
            rotation: [std::f64::consts::FRAC_PI_2 - 0.1, 0.0, 0.0],
            translation: [-4.5, 1.6, 3.0],
            focal_px: 750.0,
            k1: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let at = |id: &str| {
            let world = court::landmark(id).unwrap().position(2.43);
            let q = camera.project(world).unwrap();
            [q[0] / 1920.0, q[1] / 1080.0]
        };
        let half = ["near_left", "near_right", "mid_left", "mid_right", "net_left"];
        assert!(
            half.iter().any(|id| at(id).iter().any(|v| !(0.0..=1.0).contains(v))),
            "the test camera should have a point outside the picture"
        );
        let points = half.into_iter().map(|id| (id.to_string(), at(id))).collect();
        let (entry, shown) = mark(points, 2.43, true, 1920.0, 1080.0).unwrap();
        assert!(entry.confirmed, "{}", shown["rejected"]);
        for id in ["far_left", "far_right", "far3_left", "far3_right", "net_right"] {
            for (k, want) in at(id).into_iter().enumerate() {
                let got = shown["predicted"][id][k].as_f64().unwrap();
                assert!((got - want).abs() < 0.004, "{id}: {got} for {want}");
            }
        }
    }

    #[test]
    fn left_and_right_swap() {
        assert_eq!(mirrored("net_left"), "net_right");
        assert_eq!(mirrored("near3_right"), "near3_left");
    }
}
