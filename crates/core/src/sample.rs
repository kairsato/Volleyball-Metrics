//! Repeatable choice of short runs of video to label.

/// Small deterministic generator (SplitMix64), so a seed always gives the same clips.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Picks `count` start times for windows of `length` seconds inside the play
/// intervals, spread across the match. Returns fewer if there isn't room.
pub fn windows(play: &[(f64, f64)], count: usize, length: f64, seed: u64) -> Vec<f64> {
    let usable: Vec<(f64, f64)> = play
        .iter()
        .copied()
        .filter(|(a, b)| b - a >= length)
        .collect();
    if usable.is_empty() || count == 0 {
        return Vec::new();
    }
    let mut rng = Rng::new(seed);
    let n = count.min(usable.len());
    (0..n)
        .map(|i| {
            // One interval from each of `n` equal slices of the list.
            let lo = i * usable.len() / n;
            let hi = (i + 1) * usable.len() / n;
            let (a, b) = usable[lo + (rng.unit() * (hi - lo) as f64) as usize];
            a + rng.unit() * (b - a - length)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_repeatable_and_inside_play() {
        let play: Vec<(f64, f64)> = (0..30)
            .map(|i| (i as f64 * 20.0, i as f64 * 20.0 + 8.0))
            .collect();
        let a = windows(&play, 8, 2.0, 7);
        assert_eq!(a, windows(&play, 8, 2.0, 7));
        assert_eq!(a.len(), 8);
        for s in &a {
            assert!(play.iter().any(|(lo, hi)| *s >= *lo && s + 2.0 <= *hi));
        }
        assert!(a.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn short_intervals_are_skipped() {
        assert!(windows(&[(0.0, 1.0)], 3, 2.0, 1).is_empty());
    }
}
