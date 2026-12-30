use super::*;

// The analyser already has the decoded original. Send the exact pixels
// alongside their pose, avoiding a second seek in a compressed playback copy.
#[derive(Serialize)]
struct Crop {
    rect: [usize; 4],
    offset: usize,
    // COCO-WholeBody's 68 face points, in source pixels.
    face: Vec<[f32; 3]>,
}

fn bounds(size: (u32, u32), bbox: [f32; 4]) -> [usize; 4] {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let pad = ((bbox[3] - bbox[1]) * h as f32 * 0.17).ceil() as usize;
    let x = ((bbox[0] * w as f32) as usize)
        .saturating_sub(pad)
        .min(w - 1);
    let y = ((bbox[1] * h as f32) as usize)
        .saturating_sub(pad)
        .min(h - 1);
    let right = ((bbox[2] * w as f32).ceil() as usize + pad).clamp(x + 1, w);
    let bottom = ((bbox[3] * h as f32).ceil() as usize + pad).clamp(y + 1, h);
    [x, y, right - x, bottom - y]
}

fn crop_pixels(
    rgb: &[u8],
    size: (u32, u32),
    bbox: [f32; 4],
    pose: &Pose3d,
    into: &mut Vec<u8>,
) -> Crop {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let [x, y, width, height] = bounds(size, bbox);
    let offset = into.len();
    for v in y..y + height {
        into.extend_from_slice(&rgb[3 * (v * w + x)..3 * (v * w + x + width)]);
    }
    Crop {
        rect: [x, y, width, height],
        offset,
        face: pose[23..91]
            .iter()
            .map(|p| [p[0] * w as f32, p[1] * h as f32, p[3]])
            .collect(),
    }
}

// Imported tracks can already describe the head in every detection.
// Preserve the best frontal views even when they lose the full-body
// ranking in their time interval. A later pose check confirms the view.
fn frontal_times(library: &Library, id: i64, person: u16) -> Result<BTreeSet<i64>> {
    let Some(video) = crate::versions::active(library, id)? else {
        return Ok(BTreeSet::new());
    };
    if !video.skeleton.is_empty()
        && !video
            .skeleton
            .iter()
            .take(3)
            .map(String::as_str)
            .eq(["nose", "left_eye", "right_eye"])
    {
        return Ok(BTreeSet::new());
    }
    let mut ranked = Vec::new();
    for row in video
        .players
        .iter()
        .filter(|r| r.id == Some(u32::from(person)))
    {
        let Some([nose, left, right, ..]) = row.keypoints.as_deref() else {
            continue;
        };
        let span = left[0] - right[0];
        let confidence = nose[2].min(left[2]).min(right[2]);
        if span <= 0.0 || confidence < 0.55 {
            continue;
        }
        let turn = ((left[0] + right[0]) * 0.5 - nose[0]).abs() / span;
        if turn < 0.45 {
            ranked.push((span * confidence / (1. + turn), row.t_ms));
        }
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut times = BTreeSet::new();
    for (_, t) in ranked {
        if times.range(t - 800..=t + 800).next().is_none() {
            times.insert(t);
        }
        if times.len() >= 32 {
            break;
        }
    }
    Ok(times)
}

/// Inspect the entire identity track, retaining one large, unobstructed
/// detection per time interval. A rally-local anonymous ID cannot be reused.
fn sightings(boxes: &Boxes, person: u16, frontal: &BTreeSet<i64>) -> Vec<(i64, [f32; 4])> {
    let mut candidates = Vec::new();
    for (time, all) in boxes.frames(0, i64::MAX) {
        let mut matches = all.iter().filter(|p| p.0 == person);
        let Some(&(_, bbox @ [x, y, r, b])) = matches.next() else {
            continue;
        };
        if matches.next().is_some()
            || x <= 0.002
            || y <= 0.002
            || r >= 0.998
            || b >= 0.998
            || r <= x
            || b <= y
        {
            continue;
        }
        let overlap = all
            .iter()
            .filter(|p| p.0 != person)
            .map(|&(_, [l, t, u, v])| {
                (r.min(u) - x.max(l)).max(0.0) * (b.min(v) - y.max(t)).max(0.0)
            })
            .sum::<f32>()
            / ((r - x) * (b - y));
        if overlap < 0.45 {
            candidates.push((time, bbox, (b - y) * (1.0 - overlap)));
        }
    }
    let Some(&(first, _, _)) = candidates.first() else {
        return vec![];
    };
    let step = ((candidates.last().unwrap().0 - first) / 160 + 1).max(200);
    let mut chosen: BTreeMap<_, _> = candidates
        .chunk_by(|a, b| (a.0 - first) / step == (b.0 - first) / step)
        .map(|group| {
            let &(time, bbox, _) = group.iter().max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
            (time, bbox)
        })
        .collect();
    for (t, bbox, _) in candidates {
        if frontal.contains(&t) {
            chosen.insert(t, bbox);
        }
    }
    chosen.into_iter().collect()
}

/// Independent observations, never interpolated across breaks in play.
pub fn player_views(
    library: &Library,
    id: i64,
    person: u16,
    white: Option<[u8; 3]>,
    models: &Path,
    runtime: &Runtime,
) -> Result<Vec<u8>> {
    if person == 0 || person >= UNNAMED {
        bail!("Choose a player with a match identity");
    }
    let camera = camera(library, id)?.context("Mark the court first")?;
    let video = library.get(id)?.video;
    let mut path = std::path::PathBuf::from(&video.path);
    if !path.is_file() {
        path = library.proxy_path(id);
    }
    let size = (video.width, video.height);
    let start = if path == library.proxy_path(id) {
        0
    } else {
        (video.start_s * 1000.).round() as i64
    };
    let manifest = Manifest::read(models)?;
    let mut model = Pose3dModel::open(manifest.get(POSE3D_MODEL)?, models, runtime, 1)?;
    let cutter = model.cutter();
    let mut input = Vec::new();
    let mut readings = Vec::new();
    let mut places = Vec::new();
    let frontal = frontal_times(library, id, person)?;
    let mut selected = sightings(&Boxes::of(library, id)?, person, &frontal);
    // For unusually large close-ups reduce the number of samples uniformly
    // across time instead of downsampling faces or dropping the match's end.
    while selected.len() > 1
        && selected
            .iter()
            .map(|&(_, b)| {
                let [_, _, w, h] = bounds(size, b);
                w * h * 3
            })
            .sum::<usize>()
            > 96 * 1024 * 1024
    {
        selected = selected.into_iter().step_by(2).collect();
    }
    let mut crops = Vec::new();
    let mut pixels = Vec::new();
    let read = |time: i64| {
        vball_media::stream(
            &path,
            Some((time - 5).max(0) as f64 / 1000.),
            size.0,
            size.1,
        )?
        .read()
    };
    for group in selected.chunks(3) {
        let frames = std::thread::scope(|scope| {
            let handles: Vec<_> = group
                .iter()
                .map(|&(t, _)| scope.spawn(move || read(t)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("a reader panicked"))
                .collect::<Result<Vec<_>>>()
        })?;
        for (&(time, bbox), frame) in group.iter().zip(frames) {
            let Some(frame) = frame else { continue };
            let t_ms = frame.t_ms - start;
            if (t_ms - time).abs() > 80 {
                continue;
            }
            let crop = cutter.crop(bbox, size);
            input.clear();
            cutter.prepare(&frame.rgb, size, crop, &mut input);
            let pose = model.estimate(&[crop], &mut input, size)?.remove(0);
            if [LS, RS, LH, RH, LA, RA].iter().any(|&j| pose[j][3] < 0.42) {
                continue;
            }
            if let Some(s) = stance(&camera, &pose, None) {
                crops.push(crop_pixels(&frame.rgb, size, bbox, &pose, &mut pixels));
                readings.push(Reading { t_ms, pose });
                places.push((s.at, 0.0));
            }
        }
    }
    let height = height_of(&camera, &readings, &places);
    let frames = readings
        .iter()
        .zip(places)
        .map(|(r, (at, lift))| {
            // Preserve image registration for texture sampling. Intersect each
            // measured sight line with the joint's estimated depth plane.
            let lifted = Lifted::new(&camera, &r.pose, at, lift, height);
            let eye = camera.position();
            let hips = [at[0], at[1], height * 0.52];
            let points = KEPT.map(|j| {
                let p = r.pose[j];
                let (_, ray) = camera.sight([
                    f64::from(p[0]) * camera.width,
                    f64::from(p[1]) * camera.height,
                ]);
                let depth = dot(sub(hips, eye), lifted.view.ahead)
                    + f64::from(p[2] - (r.pose[LH][2] + r.pose[RH][2]) * 0.5);
                combine(&[
                    (1., eye),
                    (depth / dot(ray, lifted.view.ahead).max(0.1), ray),
                ])
            });
            let centre = combine(&[(0.5, points[LH]), (0.5, points[RH])]);
            let floor = FEET
                .iter()
                .map(|&(i, h)| points[i][2] - h)
                .fold(f64::INFINITY, f64::min);
            PoseFrame {
                t_ms: r.t_ms,
                at: [centre[0] as f32, centre[1] as f32],
                lift: floor as f32,
                joints: points
                    .into_iter()
                    .flat_map(|p| sub(p, centre))
                    .map(|v| (v * 1000.).round() as i16)
                    .collect(),
                sure: r.pose[..17].iter().map(|p| p[3]).sum::<f32>() / 17.,
                turns: None,
            }
        })
        .collect();
    let body = Body {
        person,
        height: height as f32,
        frames,
        shirt: None,
        shorts: None,
        hair: None,
    };
    let portrait = restored_face(&crops, &pixels, white, &manifest, models, runtime);
    let mut meta = serde_json::json!({"body":body,"size":size,"crops":crops});
    if let Some(face) = portrait {
        meta["portrait"] = serde_json::json!({"offset": pixels.len(), "size": portrait::SIZE});
        pixels.extend(face);
    }
    // Little-endian header length, UTF-8 metadata, then packed RGB crops and
    // the restored face, if any.
    let header = serde_json::to_vec(&meta)?;
    let mut packet = Vec::with_capacity(4 + header.len() + pixels.len());
    packet.extend_from_slice(&(header.len() as u32).to_le_bytes());
    packet.extend(header);
    packet.extend(pixels);
    Ok(packet)
}

/// The face restored from the clearest frontal crops. Optional: without the
/// model, or if it fails on this device, the player keeps the fused face.
fn restored_face(
    crops: &[Crop],
    pixels: &[u8],
    white: Option<[u8; 3]>,
    manifest: &Manifest,
    models: &Path,
    runtime: &Runtime,
) -> Option<Vec<u8>> {
    let file = models.join(&manifest.get(portrait::FACE_MODEL).ok()?.file);
    if !file.is_file() {
        return None;
    }
    let seen: Vec<_> = crops
        .iter()
        .map(|c| {
            let [x, y, w, h] = c.rect;
            portrait::Seen {
                rgb: &pixels[c.offset..c.offset + w * h * 3],
                width: w,
                height: h,
                face: c.face.iter().map(|p| [p[0] - x as f32, p[1] - y as f32, p[2]]).collect(),
            }
        })
        .collect();
    match portrait::restore(&seen, white, runtime, &file) {
        Ok(face) => face,
        Err(e) => {
            eprintln!("No restored face: {e:#}");
            None
        }
    }
}

#[test]
fn spreads_views_across_the_track_and_skips_conflicts() {
    let a = (1, [0.1, 0.2, 0.3, 0.6]);
    let b = (1, [0.1, 0.2, 0.3, 0.8]);
    let boxes = Boxes::new(BTreeMap::from([
        (1, vec![a]),
        (100, vec![b]),
        (5000, vec![a, b]),
        (7000, vec![a, (2, a.1)]),
        (600000, vec![a]),
    ]));
    assert_eq!(
        sightings(&boxes, 1, &BTreeSet::new()),
        vec![(100, b.1), (600000, a.1)]
    );
    assert_eq!(
        sightings(&boxes, 1, &BTreeSet::from([1, 5000, 7000])),
        vec![(1, a.1), (100, b.1), (600000, a.1)]
    );
}
