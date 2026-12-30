//! The referee's whistle. It is blown as a rally may start and as it ends, so it
//! says when play is on far more sharply than the picture does. But a hall has
//! other courts with whistles of their own, and nobody says which is this one's.
//! So the whistle is found by its timing: of everything that sounds like one, the
//! pitch and loudness that keep time with the rallies seen in the picture.
//!
//! - [`listen`] keeps, of the whole sound, only held tones and how loud they are.
//! - [`rallies`] learns this match's whistle, finds each blast of it, and settles
//!   the rallies from the picture, the blasts and how long rallies and the waits
//!   between them last, all as likelihoods. What is usual in this match (how often
//!   the referee can be heard, how loud, how long after the ball lands) is learned
//!   from the match itself, over a few rounds.
//! - The same is then done with the blasts moved to other times. Unless the real
//!   times fit clearly better, the whistle is no help here and isn't used.
//! - [`without`] is for those matches, and for those with no whistle or no sound:
//!   the picture, and how long rallies and waits last in this very match.
//!
//! Three numbers were chosen on matches with marked rallies: how much the picture
//! counts with a whistle ([`PICTURE`]) and without ([`ALONE`]), and how many blasts are
//! quiet ones ([`TURNED`]). When a whistle is one ([`CLEARLY`]) was chosen by giving
//! matches each other's sound. The rest are likelihoods at their own weight.

use vball_core::sample::Rng;

use crate::rally::{STEP_MS, Span};

/// Samples a second that [`listen`] takes, one channel.
pub const RATE: usize = 24_000;
const SIZE: usize = 1024;
/// Samples between looks: a fiftieth of a second. Looks are averaged in pairs of
/// this half as long, so that short sounds aren't missed.
const HOP: usize = 240;
const LOOKS: f64 = 50.0;
/// The bins from 1500 to 6500 Hz, each 23.4 Hz wide.
const LOWEST: usize = 64;
const BINS: usize = 214;
/// Whistles are looked for between 1900 and 5300 Hz.
const WHISTLES: std::ops::RangeInclusive<usize> = 18..=162;
/// Steps a decibel is kept in.
const FINE: f32 = 4.0;

/// The held tones in a recording: at each look, which bins ring and how loud,
/// above what is usual there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// Where each look's tones end in `tones`.
    ends: Vec<u32>,
    tones: Vec<(u8, u8)>,
}

/// A Fourier transform of 1024 points, in place.
struct Fourier {
    turns: Vec<(f32, f32)>,
}

impl Fourier {
    fn new() -> Self {
        let turns = (0..SIZE / 2)
            .map(|k| {
                let a = -std::f64::consts::TAU * k as f64 / SIZE as f64;
                (a.cos() as f32, a.sin() as f32)
            })
            .collect();
        Self { turns }
    }

    fn run(&self, x: &mut [(f32, f32)]) {
        let bits = SIZE.trailing_zeros();
        for i in 0..SIZE {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                x.swap(i, j);
            }
        }
        let mut half = 1;
        while half < SIZE {
            let step = SIZE / 2 / half;
            for block in x.chunks_exact_mut(2 * half) {
                let (low, high) = block.split_at_mut(half);
                for (k, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let (c, s) = self.turns[k * step];
                    let t = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                    *b = (a.0 - t.0, a.1 - t.1);
                    *a = (a.0 + t.0, a.1 + t.1);
                }
            }
            half *= 2;
        }
    }

    /// How loud each bin is, in decibels, in two looks at once.
    fn loudness(&self, window: &[f32], sound: &[i16], at: [usize; 2], out: [&mut [f32]; 2]) {
        let of = |from: usize, i: usize| f32::from(sound.get(from + i).copied().unwrap_or(0)) / 32768.0 * window[i];
        let mut x: Vec<(f32, f32)> = (0..SIZE).map(|i| (of(at[0], i), of(at[1], i))).collect();
        self.run(&mut x);
        let [first, second] = out;
        for b in 0..BINS {
            let (p, q) = (x[LOWEST + b], x[SIZE - LOWEST - b]);
            let level = |re: f32, im: f32| 20.0 * (re.hypot(im) / 2.0 + 1e-5).log10();
            first[b] = level(p.0 + q.0, p.1 - q.1);
            second[b] = level(p.1 + q.1, p.0 - q.0);
        }
    }
}

fn middle(of: &mut [f32]) -> f32 {
    let at = of.len() / 2;
    *of.select_nth_unstable_by(at, f32::total_cmp).1
}

/// Each bin above the middle of the 41 around it.
fn above_neighbours(level: &[f32], out: &mut [f32]) {
    const SIDE: isize = 20;
    let last = level.len() as isize - 1;
    let get = |i: isize| level[i.clamp(0, last) as usize];
    let mut around: Vec<f32> = (-SIDE..=SIDE).map(get).collect();
    around.sort_by(f32::total_cmp);
    for i in 0..=last {
        out[i as usize] = get(i) - around[SIDE as usize];
        let (gone, new) = (get(i - SIDE), get(i + SIDE + 1));
        around.remove(around.partition_point(|v| v.total_cmp(&gone).is_lt()));
        around.insert(around.partition_point(|v| v.total_cmp(&new).is_lt()), new);
    }
}

/// Keeps the held tones of a recording.
pub fn listen(sound: &[i16]) -> Sound {
    let looks = (sound.len().saturating_sub(SIZE)) / HOP + usize::from(sound.len() >= SIZE);
    if looks < 100 {
        return Sound::default();
    }
    let fourier = Fourier::new();
    let window: Vec<f32> = (0..SIZE)
        .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (SIZE - 1) as f64).cos()) as f32)
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, usize::from).clamp(1, 4);

    // How loud it usually is at each pitch, so that a hum isn't a whistle.
    let some: Vec<usize> = (0..looks).step_by(50).collect();
    let mut levels = vec![0.0f32; some.len().next_multiple_of(2) * BINS];
    for (pair, out) in some.chunks(2).zip(levels.chunks_mut(2 * BINS)) {
        let (a, b) = out.split_at_mut(BINS);
        fourier.loudness(&window, sound, [pair[0] * HOP, pair[pair.len() - 1] * HOP], [a, b]);
    }
    let usual: Vec<f32> = (0..BINS)
        .map(|b| middle(&mut (0..some.len()).map(|k| levels[k * BINS + b]).collect::<Vec<_>>()))
        .collect();

    // In parts, each looking a little past its own edges.
    const AROUND: usize = 5;
    let part = |from: usize, to: usize| -> Vec<Vec<(u8, u8)>> {
        let (a, b) = (from.saturating_sub(AROUND), (to + AROUND).min(looks));
        let n = b - a;
        let mut up = vec![0.0f32; n.next_multiple_of(2) * BINS];
        for (k, out) in up.chunks_mut(2 * BINS).enumerate() {
            let (x, y) = out.split_at_mut(BINS);
            let at = (a + 2 * k) * HOP;
            fourier.loudness(&window, sound, [at, at + HOP], [x, y]);
        }
        let mut tone = vec![0.0f32; n * BINS];
        for (level, out) in up.chunks_mut(BINS).zip(tone.chunks_mut(BINS)) {
            above_neighbours(level, out);
            for b in 0..BINS {
                out[b] = out[b].clamp(0.0, 25.0);
                level[b] = (level[b] - usual[b]).clamp(0.0, 60.0);
            }
        }
        let held = |of: &[f32], k: usize, b: usize| {
            let (x, y) = (k.saturating_sub(AROUND), (k + AROUND + 1).min(n));
            (x..y).map(|j| of[j * BINS + b]).sum::<f32>() / (y - x) as f32
        };
        (from..to)
            .filter(|k| k % 2 == 0)
            .map(|look| {
                let k = look - a;
                let rings: Vec<f32> = (0..BINS)
                    .map(|b| {
                        let clear = ((held(&tone, k, b) - 6.0) / 6.0).clamp(0.0, 1.0);
                        if clear > 0.0 { clear * held(&up, k, b) } else { 0.0 }
                    })
                    .collect();
                (0..BINS)
                    .filter_map(|b| {
                        let most = rings[b.saturating_sub(1)..(b + 2).min(BINS)].iter().copied().fold(0.0, f32::max);
                        let kept = (most * FINE).round() as u8;
                        (kept > 0).then_some((b as u8, kept))
                    })
                    .collect()
            })
            .collect()
    };
    let cuts: Vec<usize> = (0..looks).step_by(6000).collect();
    let mut out = Sound::default();
    for some in cuts.chunks(threads) {
        let done: Vec<_> = std::thread::scope(|s| {
            let part = &part;
            let running: Vec<_> = some.iter().map(|&c| s.spawn(move || part(c, (c + 6000).min(looks)))).collect();
            running.into_iter().map(|r| r.join().expect("listening stopped")).collect()
        });
        for look in done.into_iter().flatten() {
            out.tones.extend(look);
            out.ends.push(out.tones.len() as u32);
        }
    }
    out
}

impl Sound {
    fn looks(&self) -> usize {
        self.ends.len()
    }

    fn at(&self, look: usize) -> &[(u8, u8)] {
        let from = if look == 0 { 0 } else { self.ends[look - 1] as usize };
        &self.tones[from..self.ends[look] as usize]
    }

    pub fn is_empty(&self) -> bool {
        self.tones.is_empty()
    }

    /// As it is kept in a file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = b"tones1".to_vec();
        out.extend((self.ends.len() as u32).to_le_bytes());
        for look in 0..self.looks() {
            let tones = self.at(look);
            out.push(tones.len() as u8);
            out.extend(tones.iter().flat_map(|t| [t.0, t.1]));
        }
        out
    }

    /// `None` if this isn't such a file, or part of it is missing.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(b"tones1")?;
        let (count, mut rest) = rest.split_first_chunk::<4>()?;
        let mut out = Self::default();
        for _ in 0..u32::from_le_bytes(*count) {
            let (&n, after) = rest.split_first()?;
            let (tones, after) = after.split_at_checked(2 * usize::from(n))?;
            for t in tones.as_chunks::<2>().0 {
                if usize::from(t[0]) >= BINS {
                    return None;
                }
                out.tones.push((t[0], t[1]));
            }
            out.ends.push(out.tones.len() as u32);
            rest = after;
        }
        rest.is_empty().then_some(out)
    }
}

/// Where the whistle is looked for round a start and an end, in seconds.
const NEAR: [[f64; 2]; 2] = [[-2.5, 1.5], [-1.0, 2.5]];
/// How much the picture's likelihoods count. Its quarter seconds are far from
/// independent: this takes ten of them for one.
const PICTURE: f64 = 0.1;
/// The same without a whistle. Any less, and doubtful rallies are lost in one long wait.
const ALONE: f64 = 0.2;
/// The middle and spread of the logarithm of how many seconds a wait and a rally
/// last, over six matches.
const LASTS: [[f64; 2]; 2] = [[2.35, 0.30], [2.05, 0.61]];
/// Nothing is shorter than this, in steps: 3 s between rallies, 1.5 s of one.
const SHORTEST: [usize; 2] = [12, 6];
/// Up to a minute is told apart; anything longer is one long tail.
const LONGEST: usize = 240;
/// Share of the referee's blasts that are quieter than usual by any amount: blown
/// the other way, or under a cheer.
const TURNED: f64 = 0.2;
/// Nothing quieter than this is taken for a blast, in decibels.
const FAINTEST: f64 = 4.0;
const ROUNDS: usize = 3;
/// How many times the blasts are moved elsewhere, to see what chance does.
const MOVED: usize = 100;
/// How many of those may fit as well as the real times: one in a hundred is luck.
const LUCKY: usize = 1;
/// How much better than chance the whistle must also fit, for each rally. Over twelve
/// recordings a match's own scored 2.5 to 7.3. Of 240 whistles taken from other
/// matches, those that luck didn't already match scored at most 0.8, but for one.
const CLEARLY: f64 = 1.3;

/// One blast of what may be this match's whistle.
#[derive(Clone, Copy, Debug)]
struct Blast {
    at: f64,
    loud: f64,
}

fn bell(x: f64, middle: f64, spread: f64) -> f64 {
    (-0.5 * ((x - middle) / spread).powi(2)).exp() / (spread * 2.5066)
}

fn median(of: &[f64]) -> f64 {
    let mut of = of.to_vec();
    of.sort_by(f64::total_cmp);
    match of.len() {
        0 => 0.0,
        n if n % 2 == 1 => of[n / 2],
        n => (of[n / 2 - 1] + of[n / 2]) / 2.0,
    }
}

fn spread(of: &[f64]) -> f64 {
    let mean = of.iter().sum::<f64>() / of.len().max(1) as f64;
    (of.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / of.len().max(1) as f64).sqrt()
}

/// A spread that a few strays don't stretch.
fn width(of: &[f64]) -> f64 {
    let m = median(of);
    1.48 * median(&of.iter().map(|v| (v - m).abs()).collect::<Vec<_>>())
}

/// The looks near `at`, `near` seconds either side.
fn looks_near(sound: &Sound, at: f64, near: [f64; 2]) -> std::ops::Range<usize> {
    let look = |t: f64| ((t * LOOKS).max(0.0) as usize).min(sound.looks());
    look(at + near[0])..look(at + near[1])
}

/// The pitch that best keeps time with the rallies, against chance.
fn pitch(sound: &Sound, spans: &[[f64; 2]]) -> usize {
    let long = sound.looks() as f64 / LOOKS;
    let score = |moved: f64| {
        let mut sum = vec![0.0; BINS];
        for (k, near) in NEAR.iter().enumerate() {
            for s in spans {
                let mut most = [0u8; BINS];
                for look in looks_near(sound, (s[k] + moved) % long, *near) {
                    for &(b, loud) in sound.at(look) {
                        most[usize::from(b)] = most[usize::from(b)].max(loud);
                    }
                }
                for (sum, most) in sum.iter_mut().zip(most) {
                    *sum += f64::from(most) / f64::from(FINE) / spans.len() as f64;
                }
            }
        }
        sum
    };
    let real = score(0.0);
    let mut rng = Rng::new(7);
    let chance: Vec<Vec<f64>> = (0..60).map(|_| score(15.0 + rng.unit() * (long - 30.0).max(1.0))).collect();
    let clear = |b: usize| {
        let of: Vec<f64> = chance.iter().map(|c| c[b]).collect();
        (real[b] - of.iter().sum::<f64>() / of.len() as f64) / (spread(&of) + 0.4)
    };
    WHISTLES.max_by(|&a, &b| clear(a).total_cmp(&clear(b))).unwrap_or(*WHISTLES.start())
}

/// Every blast that sounds like the whistle that keeps time with the rallies.
fn blasts(sound: &Sound, spans: &[[f64; 2]]) -> Vec<Blast> {
    let looks = sound.looks();
    let mut usual = vec![0.0; BINS];
    for &(b, loud) in &sound.tones {
        usual[usize::from(b)] += f64::from(loud) / f64::from(FINE) / looks as f64;
    }
    let first = pitch(sound, spans);
    // How much each bin counts, at a start and at an end: many referees blow the
    // two differently.
    let mut like = [vec![0.0; BINS], vec![0.0; BINS]];
    for l in &mut like {
        l[first] = 1.0;
    }
    let heard = |like: &[f64]| -> Vec<f64> {
        (0..looks)
            .map(|k| sound.at(k).iter().map(|&(b, loud)| like[usize::from(b)] * f64::from(loud) / f64::from(FINE)).sum())
            .collect()
    };
    let mut loud = [heard(&like[0]), heard(&like[1])];
    for _ in 0..4 {
        for k in 0..2 {
            let mut best: Vec<(f64, usize)> = spans
                .iter()
                .filter_map(|s| {
                    looks_near(sound, s[k], NEAR[k]).map(|i| (loud[k][i], i)).max_by(|a, b| a.0.total_cmp(&b.0))
                })
                .collect();
            best.sort_by(|a, b| b.0.total_cmp(&a.0));
            best.truncate((best.len() / 2).max(4));
            let mut sum = vec![0.0; BINS];
            let mut count = 0.0;
            for &(_, i) in &best {
                for look in i.saturating_sub(2)..(i + 3).min(looks) {
                    count += 1.0;
                    for &(b, loud) in sound.at(look) {
                        sum[usize::from(b)] += f64::from(loud) / f64::from(FINE);
                    }
                }
            }
            for (b, v) in sum.iter_mut().enumerate() {
                *v = if WHISTLES.contains(&b) { *v / f64::max(count, 1.0) - usual[b] } else { 0.0 };
            }
            let most = sum.iter().copied().fold(0.0, f64::max);
            for v in &mut sum {
                *v = (*v - 0.35 * most).max(0.0);
            }
            let all = sum.iter().sum::<f64>();
            if all > 0.0 {
                like[k] = sum.iter().map(|v| v / all).collect();
            }
            loud[k] = heard(&like[k]);
        }
    }
    // The loudest look of each blast, a third of a second from the next at least.
    let both: Vec<f64> = loud[0].iter().zip(&loud[1]).map(|(a, b)| a.max(*b)).collect();
    let mut out: Vec<(usize, f64)> = Vec::new();
    for (k, &v) in both.iter().enumerate() {
        let peak = v > FAINTEST && both[k.saturating_sub(15)..(k + 16).min(looks)].iter().all(|&o| o <= v);
        if peak && out.last().is_none_or(|l| k - l.0 > 15) {
            out.push((k, v));
        }
    }
    out.into_iter().map(|(k, loud)| Blast { at: k as f64 / LOOKS, loud }).collect()
}

/// What is usual in this match.
#[derive(Clone, Debug)]
struct Usual {
    /// How loud this referee is, and the other sounds, and how much each varies.
    ours: [f64; 2],
    others: [f64; 2],
    /// How often a start and an end have a blast, and how long after them it comes.
    blown: [f64; 2],
    late: [f64; 2],
    varies: [f64; 2],
    /// This referee's other blasts a second, while waiting and in a rally, and
    /// everyone else's.
    extra: [f64; 2],
    stray: f64,
}

impl Usual {
    fn first(blasts: &[Blast], spans: &[[f64; 2]]) -> Self {
        let mut beside: Vec<f64> = (0..2)
            .flat_map(|k| {
                spans.iter().map(move |s| {
                    let near = |b: &&Blast| b.at > s[k] + NEAR[k][0] && b.at < s[k] + NEAR[k][1];
                    blasts.iter().filter(near).map(|b| b.loud).fold(FAINTEST, f64::max)
                })
            })
            .collect();
        beside.sort_by(f64::total_cmp);
        let beside = &beside[beside.len() / 3..];
        let all: Vec<f64> = blasts.iter().map(|b| b.loud).collect();
        Self {
            ours: [median(beside), spread(beside).max(3.0)],
            others: [median(&all), (spread(&all) * 0.7).max(3.0)],
            blown: [0.8; 2],
            late: [0.0, 0.4],
            varies: [0.7; 2],
            extra: [0.03, 0.01],
            stray: blasts.len() as f64 / blasts.last().map_or(1.0, |b| b.at.max(1.0)),
        }
    }

    /// How likely a blast this loud is from this referee, and from anyone else.
    fn whose(&self, loud: f64) -> [f64; 2] {
        let ([m1, s1], [m0, s0]) = (self.ours, self.others);
        let mut ours = (1.0 - TURNED) * bell(loud, m1, s1);
        if loud < m1 {
            ours += TURNED / (m1 - FAINTEST).max(1.0);
        } else {
            ours = ours.max(bell(m1, m1, s1) * (-(loud - m1) / 20.0).exp());
        }
        let mut others = bell(loud, m0, s0) + 1e-6;
        if loud > m0 {
            others = others.max(0.03 * (-(loud - m0) / 6.0).exp());
        }
        [ours + 1e-6, others]
    }

    /// How likely a blast `after` seconds after a start (0) or an end (1) is.
    fn timed(&self, k: usize, after: f64) -> f64 {
        0.93 * bell(after, self.late[k], self.varies[k]) + if after.abs() < 2.0 { 0.07 / 4.0 } else { 0.0 }
    }

    /// The same again from what was settled.
    fn learn(&mut self, blasts: &[Blast], spans: &[[f64; 2]], long: f64) {
        let whose: Vec<[f64; 2]> = blasts.iter().map(|b| self.whose(b.loud)).collect();
        let mut used = vec![false; blasts.len()];
        let (mut loud, mut late, mut heard) = (Vec::new(), [Vec::new(), Vec::new()], [0.0; 2]);
        for k in 0..2 {
            for s in spans {
                let fits = |j: usize| {
                    let after = blasts[j].at - s[k];
                    let timed = 0.93 * bell(after, self.late[k], 0.7) + 0.07 / 4.0;
                    (whose[j][0] / whose[j][1]).ln() + timed.ln()
                };
                let near = (0..blasts.len()).filter(|&j| (blasts[j].at - s[k]).abs() < 1.6);
                let Some(j) = near.max_by(|&a, &b| fits(a).total_cmp(&fits(b))) else {
                    continue;
                };
                let sure = whose[j][0] / (whose[j][0] + whose[j][1] * self.stray.max(0.01) * 4.0);
                heard[k] += sure;
                used[j] = true;
                if sure > 0.5 {
                    loud.push(blasts[j].loud);
                    late[k].push(blasts[j].at - s[k]);
                }
            }
        }
        let n = spans.len() as f64;
        self.blown = heard.map(|h| ((h + 2.0) / (n + 4.0)).clamp(0.05, 0.97));
        if loud.len() >= 8 {
            self.ours = [median(&loud), spread(&loud).clamp(3.0, 9.0)];
        }
        for k in 0..2 {
            let enough = late[k].len() > 7;
            self.late[k] = if enough { median(&late[k]).clamp(-1.0, 1.0) } else { [0.0, 0.4][k] };
            self.varies[k] = if enough { width(&late[k]).clamp(0.3, 0.9) } else { 0.7 };
        }
        let rest: Vec<Blast> = blasts.iter().zip(&used).filter(|(_, used)| !**used).map(|(b, _)| *b).collect();
        if rest.is_empty() {
            return;
        }
        let volumes: Vec<f64> = rest.iter().map(|b| b.loud).collect();
        self.others = [median(&volumes), width(&volumes).clamp(3.0, 9.0)];
        let playing: f64 = spans.iter().map(|s| s[1] - s[0]).sum();
        let (mut during, mut between, mut strays) = (0.0, 0.0, 0.0);
        for b in &rest {
            let [ours, others] = self.whose(b.loud);
            let sure = ours / (ours + 2.0 * others);
            strays += 1.0 - sure;
            if spans.iter().any(|s| b.at > s[0] && b.at < s[1]) {
                during += sure;
            } else {
                between += sure;
            }
        }
        self.extra = [
            ((between + 2.0) / (long - playing + 100.0)).clamp(0.002, 0.3),
            ((during + 1.0) / (playing + 100.0)).clamp(0.001, 0.3),
        ];
        self.stray = strays / long + 0.005;
    }
}

/// How likely each length is, for a wait and for a rally, as a logarithm against
/// the likeliest one, and the same for anything longer than a minute.
fn lengths(lasts: [[f64; 2]; 2]) -> [(Vec<f64>, f64); 2] {
    [0, 1].map(|s| {
        let [m, sd] = lasts[s];
        let of = |k: usize| {
            let long = k as f64 * STEP_MS as f64 / 1000.0;
            (0.95 * bell(long.ln(), m, sd) / long + 0.05 / 200.0 + 1e-9).ln()
        };
        let all: Vec<f64> = (1..=LONGEST).map(of).collect();
        let most = all.iter().copied().fold(f64::MIN, f64::max);
        let tail = [(0.05f64 / 200.0).ln(), 1e-5f64.ln()][s] - most;
        let all = all.iter().enumerate();
        (all.map(|(k, v)| if k + 1 < SHORTEST[s] { -1e9 } else { v - most }).collect(), tail)
    })
}

/// The likeliest rallies, and how likely. `picture` is how much it counts.
fn settle(picture: f64, likely: &[f32], blasts: &[Blast], usual: &Usual, lengths: &[(Vec<f64>, f64); 2]) -> (Vec<[f64; 2]>, f64) {
    let n = likely.len();
    let step = STEP_MS as f64 / 1000.0;
    // What each quarter second says for waiting and for a rally.
    let mut says: Vec<[f64; 2]> = likely
        .iter()
        .map(|&p| {
            let p = f64::from(p).clamp(1e-4, 1.0 - 1e-4);
            let quiet = (usual.extra[0] - usual.extra[1]) * step;
            [picture * (1.0 - p).ln(), picture * p.ln() + quiet]
        })
        .collect();
    // What it says for a start and for an end there.
    let mut turns = vec![[(1.0 - usual.blown[0]).ln(), (1.0 - usual.blown[1]).ln()]; n];
    let mut all = -usual.extra[0] * n as f64 * step;
    for b in blasts {
        let [ours, others] = usual.whose(b.loud);
        let alone = usual.extra.map(|e| (usual.stray * others + e * ours).ln());
        all += alone[0];
        let at = ((b.at / step) as usize).min(n - 1);
        says[at][1] += alone[1] - alone[0];
        let from = ((b.at - 2.0) / step).max(0.0) as usize;
        let to = (((b.at + 2.0) / step) as usize + 2).min(n);
        for (i, turn) in turns.iter_mut().enumerate().take(to).skip(from) {
            let after = b.at - i as f64 * step;
            for k in 0..2 {
                // Until the change it belongs to what goes before, then to what follows.
                let was = alone[if after < 0.0 { k } else { 1 - k }];
                turn[k] = turn[k].max((usual.blown[k] * usual.timed(k, after) * ours + 1e-12).ln() - was);
            }
        }
    }
    let mut sums = vec![[0.0; 2]; n + 1];
    for i in 0..n {
        for s in 0..2 {
            sums[i + 1][s] = sums[i][s] + says[i][s];
        }
    }
    // `entered[k][s]`: the best way to have begun waiting (0) or a rally (1) at k.
    let mut entered = vec![[f64::MIN / 4.0; 2]; n + 1];
    entered[0] = [0.0; 2];
    let mut from = vec![[0usize; 2]; n + 1];
    let mut best = [0.0; 2];
    let mut long_ago = [(f64::MIN / 4.0, 0usize); 2];
    for k in 1..=n {
        let since = k.saturating_sub(LONGEST);
        for s in 0..2 {
            let (last, tail) = &lengths[s];
            let mut found = (f64::MIN, since);
            for o in since..k {
                // The video may begin in the middle of something, and end so.
                let long = if o == 0 || k == n { 0.0 } else { last[k - o - 1] };
                let v = entered[o][s] + long;
                if v > found.0 {
                    found = (v, o);
                }
            }
            if since > 0 {
                if entered[since - 1][s] > long_ago[s].0 {
                    long_ago[s] = (entered[since - 1][s], since - 1);
                }
                let v = long_ago[s].0 + if k == n { 0.0 } else { *tail };
                if v > found.0 {
                    found = (v, long_ago[s].1);
                }
                if entered[0][s] > found.0 {
                    found = (entered[0][s], 0);
                }
            }
            best[s] = found.0 + sums[k][s];
            from[k][s] = found.1;
        }
        let turn = turns[k.min(n - 1)];
        entered[k] = [best[1] + turn[1] - sums[k][0], best[0] + turn[0] - sums[k][1]];
    }
    let mut state = usize::from(best[1] > best[0]);
    let (mut k, mut out) = (n, Vec::new());
    while k > 0 {
        let began = from[k][state];
        if state == 1 {
            out.push([began as f64 * step, k as f64 * step]);
        }
        k = began;
        state = 1 - state;
    }
    out.reverse();
    (out, best[0].max(best[1]) + all)
}

/// Settles, learns what is usual, and settles again.
fn rounds(likely: &[f32], blasts: &[Blast], seen: &[[f64; 2]], lengths: &[(Vec<f64>, f64); 2]) -> (Vec<[f64; 2]>, f64) {
    let long = likely.len() as f64 * STEP_MS as f64 / 1000.0;
    let mut usual = Usual::first(blasts, seen);
    usual.learn(blasts, seen, long);
    // The picture alone runs rallies together, so what it says of these is too little.
    usual.blown = usual.blown.map(|b| b.max(0.8));
    usual.extra[1] = usual.extra[1].min(0.01);
    let mut found = (Vec::new(), f64::MIN);
    for _ in 0..ROUNDS {
        found = settle(PICTURE, likely, blasts, &usual, lengths);
        usual.learn(blasts, &found.0, long);
    }
    found
}

/// The rallies from picture and whistle together. `likely` is how likely play is
/// at each step and `seen` the rallies that gives by itself. `None` if no whistle
/// keeps time with them.
pub fn rallies(likely: &[f32], seen: &[Span], sound: &Sound) -> Option<Vec<Span>> {
    let spans: Vec<[f64; 2]> = seen.iter().map(|s| [s.from_ms as f64 / 1000.0, s.to_ms as f64 / 1000.0]).collect();
    let long = likely.len() as f64 * STEP_MS as f64 / 1000.0;
    if spans.len() < 4 || long < 60.0 || sound.is_empty() {
        return None;
    }
    let mut blasts = blasts(sound, &spans);
    blasts.retain(|b| b.at < long);
    if blasts.len() < 8 {
        return None;
    }
    let lengths = lengths(LASTS);
    let (found, real) = rounds(likely, &blasts, &spans, &lengths);
    let mut rng = Rng::new(11);
    let by: Vec<f64> = (0..MOVED).map(|_| (0.08 + 0.84 * rng.unit()) * long).collect();
    let moved_by = |by: f64| {
        let mut moved: Vec<Blast> = blasts.iter().map(|b| Blast { at: (b.at + by) % long, ..*b }).collect();
        moved.sort_by(|a, b| a.at.total_cmp(&b.at));
        rounds(likely, &moved, &spans, &lengths).1
    };
    let moved_by = &moved_by;
    let chance: Vec<f64> = std::thread::scope(|s| {
        let running: Vec<_> = by
            .chunks(MOVED / 4)
            .map(|some| s.spawn(move || some.iter().map(|&b| moved_by(b)).collect::<Vec<_>>()))
            .collect();
        running.into_iter().flat_map(|r| r.join().expect("a try stopped")).collect()
    });
    let mean = chance.iter().sum::<f64>() / chance.len() as f64;
    if chance.iter().filter(|&&c| c >= real).count() > LUCKY || (real - mean) / spans.len() as f64 <= CLEARLY {
        return None;
    }
    Some(found.into_iter().map(|s| span(likely, s)).collect())
}

fn span(likely: &[f32], [from, to]: [f64; 2]) -> Span {
    let step = STEP_MS as f64 / 1000.0;
    let of = &likely[(from / step) as usize..((to / step) as usize).min(likely.len())];
    Span {
        from_ms: (from * 1000.0) as i64,
        to_ms: (to * 1000.0) as i64,
        sure: of.iter().sum::<f32>() / of.len().max(1) as f32,
    }
}

/// The rallies of a match with no whistle to go by. How long rallies and waits
/// last is learned from the match: professionals wait twice as long as a club.
pub fn without(likely: &[f32], seen: &[Span]) -> Vec<Span> {
    // As much as this many rallies say what is usual before the match has its say.
    const KNOWN: f64 = 10.0;
    const FEWEST: usize = 8;
    if seen.len() < 4 {
        return seen.to_vec();
    }
    let usual = Usual {
        ours: [0.0, 1.0],
        others: [0.0, 1.0],
        blown: [0.0; 2],
        late: [0.0; 2],
        varies: [1.0; 2],
        extra: [0.0; 2],
        stray: 0.0,
    };
    let mut found: Vec<[f64; 2]> = seen.iter().map(|s| [s.from_ms as f64 / 1000.0, s.to_ms as f64 / 1000.0]).collect();
    for _ in 0..2 {
        // A wait of a minute is a break.
        let waits = found.windows(2).map(|w| (w[1][0] - w[0][1]).max(0.5)).filter(|w| *w < 60.0);
        let of = [waits.map(f64::ln).collect::<Vec<_>>(), found.iter().map(|s| (s[1] - s[0]).ln()).collect()];
        let mut lasts = LASTS;
        for (lasts, of) in lasts.iter_mut().zip(&of) {
            let n = of.len() as f64;
            if of.len() >= FEWEST {
                let [m, sd] = *lasts;
                *lasts = [(n * median(of) + KNOWN * m) / (n + KNOWN), ((n * width(of) + KNOWN * sd) / (n + KNOWN)).max(sd)];
            }
        }
        found = settle(ALONE, likely, &[], &usual, &lengths(lasts)).0;
    }
    found.into_iter().map(|s| span(likely, s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: u8 = 80;
    const THEIRS: u8 = 60;

    /// A made-up match of twenty-four rallies. The picture shows them unsurely, and
    /// every fourth one as if it ran on into the next. In halls the finder hadn't
    /// seen, it did that to 1 wait of 343, and was 78% sure of play in it.
    struct Match {
        likely: Vec<f32>,
        seen: Vec<Span>,
        real: Vec<[f64; 2]>,
        long: f64,
    }

    fn a_match() -> Match {
        let mut rng = Rng::new(3);
        let mut real = Vec::new();
        let mut at = 20.0;
        for _ in 0..24 {
            let to = at + 4.0 + 8.0 * rng.unit();
            real.push([at, to]);
            at = to + 7.0 + 6.0 * rng.unit();
        }
        let mut runs: Vec<[f64; 2]> = Vec::new();
        for (k, r) in real.iter().enumerate() {
            match runs.last_mut() {
                Some(last) if k % 4 == 1 => last[1] = r[1],
                _ => runs.push(*r),
            }
        }
        let step = STEP_MS as f64 / 1000.0;
        let likely = (0..(at / step) as usize)
            .map(|k| {
                let within = |of: &[[f64; 2]]| of.iter().any(|r| (r[0]..r[1]).contains(&(k as f64 * step)));
                if within(&real) { 0.85 } else if within(&runs) { 0.78 } else { 0.15 }
            })
            .collect();
        let span = |r: &[f64; 2]| Span { from_ms: (r[0] * 1000.0) as i64, to_ms: (r[1] * 1000.0) as i64, sure: 0.85 };
        Match { likely, seen: runs.iter().map(span).collect(), real, long: at }
    }

    /// A hall in which these blasts are heard: when, at which pitch and how loud.
    fn hall(long: f64, blasts: &[(f64, u8, f64)]) -> Sound {
        let mut looks = vec![Vec::new(); (long * LOOKS) as usize];
        for &(at, pitch, loud) in blasts {
            let from = (at * LOOKS) as usize;
            for look in looks.iter_mut().skip(from).take(20) {
                look.push((pitch, (loud * f64::from(FINE)) as u8));
            }
        }
        let mut out = Sound::default();
        for look in looks {
            out.tones.extend(look);
            out.ends.push(out.tones.len() as u32);
        }
        out
    }

    fn blown(of: &[[f64; 2]], pitch: u8) -> Vec<(f64, u8, f64)> {
        of.iter().flat_map(|r| [(r[0] - 0.2, pitch, 25.0), (r[1] + 0.4, pitch, 27.0)]).collect()
    }

    /// Whistles of the court next door, at any time and louder than ours.
    fn next_door(long: f64) -> Vec<(f64, u8, f64)> {
        let mut rng = Rng::new(5);
        (0..70).map(|_| (rng.unit() * (long - 2.0), THEIRS, 30.0)).collect()
    }

    fn found(m: &Match, blasts: &[(f64, u8, f64)]) -> Option<Vec<Span>> {
        rallies(&m.likely, &m.seen, &hall(m.long, blasts))
    }

    fn right(m: &Match, found: &[Span]) -> usize {
        let near = |a: i64, b: f64| (a as f64 / 1000.0 - b).abs() < 1.0;
        m.real.iter().filter(|r| found.iter().any(|f| near(f.from_ms, r[0]) && near(f.to_ms, r[1]))).count()
    }

    #[test]
    fn whistles_part_rallies_the_picture_runs_together() {
        let m = a_match();
        assert!(right(&m, &m.seen) < 15);
        let mut blasts = blown(&m.real, OURS);
        blasts.extend(next_door(m.long));
        let found = found(&m, &blasts).expect("the whistle keeps time");
        assert_eq!((right(&m, &found), found.len()), (24, 24));
    }

    #[test]
    fn a_rally_without_its_whistles_stays() {
        let m = a_match();
        // Those the picture shows apart, so that it alone can tell.
        let kept: Vec<[f64; 2]> = m.real.iter().enumerate().filter(|(k, _)| k % 8 != 3).map(|(_, r)| *r).collect();
        let found = found(&m, &blown(&kept, OURS)).expect("the whistle keeps time");
        let there = |r: &[f64; 2]| {
            found.iter().any(|f| (f.from_ms as f64 / 1000.0) < r[1] && (f.to_ms as f64 / 1000.0) > r[0])
        };
        assert!(m.real.iter().all(there));
    }

    #[test]
    fn without_a_whistle_flickers_go_and_rallies_stay() {
        let m = a_match();
        // Every rally shown apart, but the picture flickers in one and in a wait.
        let step = STEP_MS as f64 / 1000.0;
        let mut likely: Vec<f32> = (0..m.likely.len())
            .map(|k| if m.real.iter().any(|r| k as f64 * step >= r[0] && (k as f64 * step) < r[1]) { 0.85 } else { 0.15 })
            .collect();
        let at = |t: f64| (t / step) as usize;
        likely[at(m.real[4][0] + 2.0)..][..2].fill(0.1);
        likely[at(m.real[8][1] + 3.0)..][..3].fill(0.9);
        let seen: Vec<Span> = m.real.iter().map(|&r| span(&likely, r)).collect();
        let found = without(&likely, &seen);
        assert_eq!((right(&m, &found), found.len()), (24, 24));
        // Too little to go by.
        assert_eq!(without(&likely[..80], &seen[..1]), seen[..1]);
        assert!(without(&[], &[]).is_empty());
    }

    #[test]
    fn whistles_of_other_courts_alone_change_nothing() {
        let m = a_match();
        assert_eq!(found(&m, &next_door(m.long)), None);
        assert_eq!(found(&m, &[]), None);
        assert_eq!(rallies(&m.likely, &m.seen, &Sound::default()), None);
    }

    #[test]
    fn only_held_tones_are_heard() {
        // Twelve seconds of hiss and a steady hum, with a whistle at 6 s and a
        // click at 9 s.
        let mut rng = Rng::new(9);
        let sound: Vec<i16> = (0..12 * RATE)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                let tone = |hz: f64, loud: f64| loud * (std::f64::consts::TAU * hz * t).sin();
                let mut v = 60.0 * (rng.unit() - 0.5) + tone(2500.0, 800.0);
                if (6.0..6.5).contains(&t) {
                    v += tone(3400.0, 3000.0);
                }
                if (9.0..9.005).contains(&t) {
                    v += 9000.0 * (rng.unit() - 0.5);
                }
                v as i16
            })
            .collect();
        let heard = listen(&sound);
        let bin = (3400.0 / (RATE as f64 / SIZE as f64)).round() as usize - LOWEST;
        for k in 0..heard.looks() {
            let t = k as f64 / LOOKS;
            let whistle = heard.at(k).iter().any(|&(b, loud)| usize::from(b).abs_diff(bin) < 2 && loud > 60);
            if (6.1..6.4).contains(&t) {
                assert!(whistle, "nothing at {t}");
            }
            if !(5.8..6.7).contains(&t) {
                assert!(heard.at(k).iter().all(|&(_, loud)| loud < 40), "something at {t}");
            }
        }
    }

    #[test]
    fn a_kept_sound_is_read_back() {
        let sound = hall(30.0, &blown(&[[5.0, 12.0], [20.0, 25.0]], OURS));
        let bytes = sound.to_bytes();
        assert_eq!(Sound::from_bytes(&bytes), Some(sound));
        assert_eq!(Sound::from_bytes(&bytes[..bytes.len() - 1]), None);
        assert_eq!(Sound::from_bytes(b"something else"), None);
        assert!(listen(&[]).is_empty());
        let nothing = Sound::default();
        assert_eq!(Sound::from_bytes(&nothing.to_bytes()), Some(nothing));
    }
}
