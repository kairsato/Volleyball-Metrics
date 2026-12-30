//! What of each video is the match, and how that compares with stretches noted
//! by watching it. Nothing is saved.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;
use vball_analyser::events::{hear, material};
use vball_core::rules::Rules;
use vball_events::game::assemble;
use vball_events::period::Kind;
use vball_events::rally::score as compare;
use vball_store::{Library, State};

use crate::data;

/// What was seen in one video, in seconds.
#[derive(Deserialize)]
pub struct Noted {
    /// The end of the video's path.
    pub video: String,
    /// When sets were being played.
    play: Vec<[f64; 2]>,
    /// Its rallies, if somebody marked them.
    #[serde(default)]
    pub rallies: Vec<[f64; 2]>,
}

/// What something found turned out to be.
#[derive(Clone, Copy, PartialEq)]
enum Was {
    Rally,
    /// Between two rallies of a set, where nobody marked one: the rally finder's
    /// mistake, or theirs, and nothing to do with warm-ups and breaks.
    Between,
    /// In the warm-up, a break or after the match.
    Outside,
}

impl Noted {
    fn was(&self, from: f64, to: f64) -> Was {
        let shared = |of: &[f64; 2]| to.min(of[1]) - from.max(of[0]);
        let marked = self.rallies.iter().any(|r| shared(r) > 0.0);
        match self.play.iter().any(|p| shared(p) > 0.5 * (to - from)) {
            _ if marked => Was::Rally,
            true if self.rallies.is_empty() => Was::Rally,
            true => Was::Between,
            false => Was::Outside,
        }
    }
}

pub fn run(library: &Path, videos: &[i64], truth: Option<PathBuf>, list: bool) -> Result<()> {
    let noted: Vec<Noted> = truth.map(|file| data::read(&file)).transpose()?.unwrap_or_default();
    let entries: Vec<_> = Library::open(library)?
        .list()?
        .into_iter()
        .filter(|e| e.job.state == State::Done && (videos.is_empty() || videos.contains(&e.video.id)))
        .collect();
    let read = |id: i64, path: &str| -> Result<Option<(String, [usize; 4])>> {
        hear(&Library::open(library)?, id)?;
        let Some(found) = material(&Library::open(library)?, id)? else {
            return Ok(None);
        };
        let game = assemble(&found.facts(&found.spans), &[], &Rules::default());
        let path = path.replace('\\', "/");
        let clock = |ms: i64| format!("{}:{:02}", ms / 60_000, ms % 60_000 / 1000);
        let mut said = format!("{id} {path}: {} rallies", game.rallies.len());
        said += if found.whistle { "\n    by picture and whistle" } else { "\n    by the picture alone" };
        for p in game.periods.iter().flatten() {
            let kind = match p.kind {
                Kind::Before => "before",
                Kind::Break => "break",
                Kind::After => "after",
            };
            said += &format!("\n    {kind} {}-{}, {} left out", clock(p.from_ms), clock(p.to_ms), p.left_out);
        }
        let mut score = [0; 4];
        if let Some(noted) = noted.iter().find(|n| path.ends_with(&n.video)) {
            let mut wrong = [Vec::new(), Vec::new()];
            for (spans, counted) in [(&found.spans, true), (&found.outside, false)] {
                for s in spans {
                    let was = noted.was(s.from_ms as f64 / 1000.0, s.to_ms as f64 / 1000.0);
                    if was == Was::Between {
                        continue;
                    }
                    let real = was == Was::Rally;
                    score[usize::from(!real)] += 1;
                    if real != counted {
                        score[2 + usize::from(!real)] += 1;
                        wrong[usize::from(!real)].push(clock(s.from_ms));
                    }
                }
            }
            if !noted.rallies.is_empty() {
                let marked: Vec<(i64, i64)> = noted.rallies.iter().map(|r| ((r[0] * 1000.0) as i64, (r[1] * 1000.0) as i64)).collect();
                let s = compare(&found.spans, &marked, found.end_ms);
                said += &format!("\n    of {} marked rallies {} found, {} extra, F1 {:.3}", s.marked, s.matched, s.found - s.matched, s.f1);
            }
            said += &format!(
                "\n    of {} real rallies {} lost {:?}; of {} outside the match {} counted {:?}",
                score[0], score[2], wrong[0], score[1], score[3], wrong[1]
            );
        }
        if list {
            for pair in game.rallies.windows(2).filter(|r| r[0].set != r[1].set) {
                said += &format!("\nset {} ends {:.2} {:?}", pair[0].set, pair[0].to_ms as f64 / 1000.0, pair[0].score);
            }
            for (spans, what) in [(&found.spans, "rally"), (&found.outside, "outside")] {
                for s in spans {
                    said += &format!("\n{what} {:.2} {:.2}", s.from_ms as f64 / 1000.0, s.to_ms as f64 / 1000.0);
                }
            }
        }
        Ok(Some((said, score)))
    };
    let mut total = [0; 4];
    // A few at a time: each holds a whole match in memory.
    for some in entries.chunks(4) {
        let done: Vec<_> = std::thread::scope(|s| {
            let running: Vec<_> = some.iter().map(|e| s.spawn(|| read(e.video.id, &e.video.path))).collect();
            running.into_iter().map(|r| r.join().expect("a video couldn't be read")).collect()
        });
        for (e, result) in some.iter().zip(done) {
            let Some((said, score)) = result.with_context(|| e.video.path.clone())? else {
                println!("{} {}: no court", e.video.id, e.video.path);
                continue;
            };
            println!("{said}");
            total = std::array::from_fn(|i| total[i] + score[i]);
        }
    }
    if !noted.is_empty() {
        println!("in all: of {} real rallies {} lost; of {} outside the match {} counted", total[0], total[2], total[1], total[3]);
    }
    Ok(())
}
