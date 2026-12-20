//! What someone looks like, as colour counts over five bands of their box: head,
//! top, shorts, legs and shoes. The whole body, because shirts alone are not
//! enough: players often wear the same colour, and add or remove a layer.

use vball_core::tracks::{LOOK, Look};

/// Where each band starts and ends, as fractions of the box height.
const BANDS: [(f32, f32); 5] = [
    (0.0, 0.15),
    (0.15, 0.45),
    (0.45, 0.68),
    (0.68, 0.86),
    (0.86, 1.0),
];
const HUES: usize = 12;
const SATURATIONS: usize = 4;
const VALUES: usize = 8;
const PER_BAND: usize = HUES * SATURATIONS + VALUES;
const _: () = assert!(PER_BAND * BANDS.len() == LOOK);
/// Points sampled across the middle of the box, and down each band.
const ACROSS: usize = 20;
const DOWN: usize = 20;

fn bin(x: f32, bins: usize) -> usize {
    ((x * bins as f32) as usize).min(bins - 1)
}

/// Hue, saturation and value, each from 0 to 1.
fn hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let span = high - low;
    if span <= 0.0 {
        return (0.0, 0.0, high);
    }
    let sector = if high == r {
        (g - b) / span
    } else if high == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    ((sector / 6.0).rem_euclid(1.0), span / high, high)
}

/// Describes the person in `bbox` (x1, y1, x2, y2 as fractions of the picture).
pub fn describe(rgb: &[u8], width: u32, height: u32, bbox: [f32; 4]) -> Look {
    let (w, h) = (width as usize, height as usize);
    let mut out = [0u8; LOOK];
    if rgb.len() < w * h * 3 || w == 0 || h == 0 {
        return out;
    }
    let [x1, y1, x2, y2] = bbox;
    // The middle of the box holds less of the background.
    let (left, right) = (x1 + (x2 - x1) * 0.2, x2 - (x2 - x1) * 0.2);
    let at = |f: f32, size: usize| ((f * size as f32).max(0.0) as usize).min(size - 1);
    for (band, &(top, bottom)) in BANDS.iter().enumerate() {
        let mut colour = [0u32; HUES * SATURATIONS];
        let mut value = [0u32; VALUES];
        for j in 0..DOWN {
            let t = top + (bottom - top) * (j as f32 + 0.5) / DOWN as f32;
            let y = at(y1 + (y2 - y1) * t, h);
            for i in 0..ACROSS {
                let x = at(left + (right - left) * (i as f32 + 0.5) / ACROSS as f32, w);
                let p = &rgb[(y * w + x) * 3..][..3];
                let (hue, saturation, v) = hsv(p[0], p[1], p[2]);
                colour[bin(hue, HUES) * SATURATIONS + bin(saturation, SATURATIONS)] += 1;
                value[bin(v, VALUES)] += 1;
            }
        }
        let n = (ACROSS * DOWN) as f32;
        // Square roots, so that a small patch of colour still counts.
        let store = |c: u32| ((c as f32 / n).sqrt() * 255.0).round() as u8;
        let cells = &mut out[band * PER_BAND..][..PER_BAND];
        for (cell, &c) in cells.iter_mut().zip(colour.iter().chain(value.iter())) {
            *cell = store(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose top half is red and bottom half blue.
    fn picture() -> Vec<u8> {
        let mut rgb = Vec::new();
        for y in 0..100 {
            for _ in 0..100 {
                rgb.extend(if y < 50 { [200, 0, 0] } else { [0, 0, 200] });
            }
        }
        rgb
    }

    #[test]
    fn colours_land_in_the_band_they_are_in() {
        let look = describe(&picture(), 100, 100, [0.0, 0.0, 1.0, 1.0]);
        let strongest = |band: usize| {
            let colours = &look[band * PER_BAND..][..HUES * SATURATIONS];
            (0..colours.len()).max_by_key(|&i| colours[i]).unwrap() / SATURATIONS
        };
        assert_eq!(strongest(1), 0, "the top is red");
        assert_eq!(strongest(4), bin(2.0 / 3.0, HUES), "the shoes are blue");
    }

    #[test]
    fn a_box_off_the_edge_is_still_described() {
        let look = describe(&picture(), 100, 100, [-0.5, -0.5, 1.5, 1.5]);
        assert!(look.iter().any(|&v| v > 0));
    }
}
