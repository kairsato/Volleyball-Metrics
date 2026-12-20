//! Scoring models against hand-checked frames, and writing the table.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use vball_core::ball::{AGREE_PX, Counts, Det, Truth, consensus};
use vball_core::sample::Rng;

use crate::data::{self, Labels, Predictions, Root};
use crate::label::{passing, thresholds};

/// Replaces the text between `<!-- name:start -->` and `<!-- name:end -->`.
fn replace_section(doc: &str, name: &str, body: &str) -> String {
    let (start, end) = (
        format!("<!-- {name}:start -->"),
        format!("<!-- {name}:end -->"),
    );
    match (doc.find(&start), doc.find(&end)) {
        (Some(a), Some(b)) if a < b => format!("{}\n{body}{}", &doc[..a + start.len()], &doc[b..]),
        _ => format!("{}\n\n{start}\n{body}{end}\n", doc.trim_end()),
    }
}

fn number(v: Option<f32>) -> String {
    v.map_or("-".to_string(), |v| format!("{v:.3}"))
}

/// The old project's detector learned from footage in some of these halls, so the
/// pool is also scored without it.
const OLD_DETECTOR: &str = "previous-yolo26x";
const POOL: &str = "pool of all: two agree";
const SMALL_POOL: &str = "pool without previous-yolo26x: two agree";

/// The range holding 95% of `measure` when the runs of play are drawn again with
/// repeats. Frames within a run are near copies, so whole runs are drawn. The
/// fixed seed draws the same runs for every model, so differences are paired.
fn interval(runs: usize, measure: impl Fn(&[usize]) -> Option<f32>) -> Option<(f32, f32)> {
    let mut rng = Rng::new(1);
    let mut values: Vec<f32> = (0..1000)
        .filter_map(|_| {
            let drawn: Vec<usize> = (0..runs)
                .map(|_| ((rng.unit() * runs as f64) as usize).min(runs - 1))
                .collect();
            measure(&drawn)
        })
        .collect();
    values.sort_by(f32::total_cmp);
    let at = |p: usize| values.get(values.len() * p / 1000).copied();
    at(25).zip(at(975))
}

/// F1 over the drawn runs.
fn f1_of(runs: &[(&str, Counts)], drawn: &[usize]) -> Option<f32> {
    let mut all = Counts::default();
    drawn.iter().for_each(|&i| all.merge(runs[i].1));
    all.f1()
}

pub fn score(root: &Root, tolerance: f32) -> Result<()> {
    let clips = root.clips()?;
    let preds: Predictions = data::read_or_default(&root.m0("predictions.json"))?;
    let labels: Labels = data::read_or_default(&root.m0("labels.json"))?;
    let limits = thresholds(root)?;
    let halls: BTreeSet<&str> = clips.iter().map(|c| c.hall.as_str()).collect();

    // Model (or pool), then one count for each run of play, with its hall.
    let mut table: BTreeMap<String, Vec<(&str, Counts)>> = BTreeMap::new();
    let mut checked: BTreeMap<&str, u32> = BTreeMap::new();
    let (mut suggested, mut accepted) = (0, 0);
    for c in &clips {
        let Some(truths) = labels.get(&c.id) else {
            continue;
        };
        let mut run: BTreeMap<&str, Counts> = BTreeMap::new();
        for (&frame, &truth) in truths {
            if truth == Truth::Unsure {
                continue;
            }
            *checked.entry(&c.hall).or_default() += 1;
            let dets = passing(&preds, &limits, &c.id, frame);
            let small: Vec<Option<Det>> = preds
                .ball
                .keys()
                .zip(&dets)
                .filter(|(name, _)| *name != OLD_DETECTOR)
                .map(|(_, d)| *d)
                .collect();
            let agreed = |dets: &[Option<Det>]| {
                let s = consensus(dets, c.width, c.height, AGREE_PX);
                s.det.filter(|_| s.votes >= 2)
            };
            let pooled = agreed(&dets);
            // The labelling screen offered this same pooled position.
            if let Some(d) = pooled {
                suggested += 1;
                if let Truth::Ball { x, y } = truth
                    && (d.x - x).abs() < 2e-4
                    && (d.y - y).abs() < 2e-4
                {
                    accepted += 1;
                }
            }
            let pools = [(POOL, pooled), (SMALL_POOL, agreed(&small))];
            for (name, det) in preds.ball.keys().map(String::as_str).zip(dets).chain(pools) {
                run.entry(name)
                    .or_default()
                    .add(truth, det, c.width, c.height, tolerance);
            }
        }
        for (name, counts) in run {
            table
                .entry(name.to_string())
                .or_default()
                .push((&c.hall, counts));
        }
    }

    let total: u32 = checked.values().sum();
    let mut out = String::new();
    if total == 0 {
        out += "No frames have been checked yet, so no model has a measured accuracy.\n";
    } else {
        out += &format!(
            "Measured on {total} hand-checked frames ({}), hit = within {tolerance:.0} px at 1920 wide.\n",
            checked
                .iter()
                .map(|(h, n)| format!("{h}: {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if total < 1000 || checked.len() < 3 {
            out += "**Too few frames or halls to choose from yet.**\n";
        }
        out += &format!(
            "\n| Model | F1 | 95% range | Precision | Recall | {} |\n",
            halls
                .iter()
                .map(|h| format!("F1 {h}"))
                .collect::<Vec<_>>()
                .join(" | ")
        );
        out += &format!("|{}\n", " --- |".repeat(5 + halls.len()));
        let sum = |runs: &[(&str, Counts)], hall: Option<&str>| {
            let mut all = Counts::default();
            runs.iter()
                .filter(|(h, _)| hall.is_none_or(|want| *h == want))
                .for_each(|(_, c)| all.merge(*c));
            all
        };
        let mut rows: Vec<(&String, &Vec<(&str, Counts)>)> = table.iter().collect();
        rows.sort_by(|a, b| {
            let f1 = |r: &[(&str, Counts)]| sum(r, None).f1().unwrap_or(0.0);
            f1(b.1).total_cmp(&f1(a.1))
        });
        for (name, runs) in &rows {
            let all = sum(runs, None);
            let range = interval(runs.len(), |drawn| f1_of(runs, drawn))
                .map_or("-".into(), |(a, b)| format!("{a:.3}–{b:.3}"));
            let per: Vec<String> = halls
                .iter()
                .map(|h| number(sum(runs, Some(h)).f1()))
                .collect();
            out += &format!(
                "| {name} | {} | {range} | {} | {} | {} |\n",
                number(all.f1()),
                number(all.precision()),
                number(all.recall()),
                per.join(" | ")
            );
        }
        let best_single = rows
            .iter()
            .find(|(n, _)| *n != POOL && *n != SMALL_POOL)
            .map(|(n, _)| n.as_str());
        let mut pairs = vec![(POOL, SMALL_POOL)];
        if let Some(best) = best_single {
            pairs.extend([(POOL, best), (SMALL_POOL, best)]);
        }
        out += "\nDifferences in F1, 95% range over the same resampled runs:\n\n";
        for (a, b) in pairs {
            let (Some(ra), Some(rb)) = (table.get(a), table.get(b)) else {
                continue;
            };
            let range = interval(ra.len(), |drawn| {
                Some(f1_of(ra, drawn)? - f1_of(rb, drawn)?)
            });
            if let Some((low, high)) = range {
                out += &format!("- {a} minus {b}: {low:+.3} to {high:+.3}\n");
            }
        }
        out += &format!(
            "\nThe labelling screen suggested a position on {suggested} of these frames, and \
             {accepted} labels are exactly that suggestion. This can favour the models that \
             made it.\n"
        );
    }
    out += "\nReproduce: `cargo run --release -p vball-cli -- score`\n";

    let mut speed =
        String::from("| Model | Job | Device | ms a frame |\n| --- | --- | --- | --- |\n");
    for (name, r) in &preds.ball {
        speed += &format!("| {name} | ball | {} | {:.1} |\n", r.device, r.ms_per_frame);
    }
    for (name, r) in &preds.players {
        speed += &format!(
            "| {name} | players | {} | {:.1} |\n",
            r.device, r.ms_per_frame
        );
    }
    speed += "\nOne frame at a time, FP32, including pre- and post-processing in Rust, excluding decoding.\n";
    speed += "\nReproduce: `cargo run --release -p vball-cli -- run` then `score`.\n";

    let path = root.join("RESULTS.md");
    let doc = std::fs::read_to_string(&path).unwrap_or_else(|_| "# Results\n".to_string());
    let doc = replace_section(&replace_section(&doc, "ball", &out), "speed", &speed);
    std::fs::write(&path, doc)?;
    println!("{out}\n{speed}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::replace_section;

    #[test]
    fn sections_are_replaced_not_repeated() {
        let once = replace_section("# Results\nkept\n", "ball", "one\n");
        let twice = replace_section(&once, "ball", "two\n");
        assert!(twice.contains("kept") && twice.contains("two") && !twice.contains("one"));
        assert_eq!(twice.matches("ball:start").count(), 1);
    }
}
