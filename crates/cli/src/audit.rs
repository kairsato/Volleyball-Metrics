//! Writes what the pipeline decided about a video (rallies, serves, touches and
//! the box of whoever it said made each touch) so a checker can be tried on it
//! away from the app.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::json;
use vball_analyser::events::{material, work_out};
use vball_core::rules::Rules;
use vball_events::game::assemble;
use vball_events::rally::Span;

use crate::data::Root;
use crate::matches;

#[derive(serde::Deserialize)]
struct Seen {
    from_ms: i64,
    to_ms: i64,
}

pub fn dump(
    root: &Root,
    video: &str,
    library: &Path,
    courts: Option<PathBuf>,
    serves: Option<PathBuf>,
    out: &Path,
) -> Result<()> {
    let (library, id) = matches::find(root, video, library, courts)?;
    let listed = root
        .videos()?
        .into_iter()
        .find(|v| v.id == video)
        .with_context(|| format!("no video called {video}"))?;
    let Some(game) = work_out(&library, id)? else {
        bail!("{video} has no confirmed court, or nothing analysed");
    };
    let found = material(&library, id)?.context("nothing analysed")?;

    let rallies: Vec<_> = game
        .rallies
        .iter()
        .enumerate()
        .map(|(n, r)| {
            let touches: Vec<_> = r
                .touches
                .iter()
                .map(|t| {
                    // The box of the person it named, at the nearest moment seen.
                    let who = found
                        .players
                        .iter()
                        .filter(|p| p.person == t.person && (p.t_ms - t.t_ms).abs() <= 250)
                        .min_by_key(|p| (p.t_ms - t.t_ms).abs());
                    json!({
                        "t_ms": t.t_ms,
                        "ball": [t.x, t.y],
                        "person": t.person,
                        "side": t.side,
                        "action": t.action,
                        "sure": t.sure,
                        "serving": t.serving,
                        "box": who.map(|p| p.bbox),
                    })
                })
                .collect();
            json!({
                "n": n + 1,
                "from_ms": r.from_ms,
                "to_ms": r.to_ms,
                "sure": r.sure,
                "served": r.served,
                "won": r.won,
                "near_team": r.near_team,
                "near_serve": r.near_serve,
                "touches": touches,
            })
        })
        .collect();
    // The pipeline's serving end on rallies as marked by hand, the way `match` scores it.
    let on_marked: Vec<_> = match serves {
        Some(file) => {
            let all: std::collections::BTreeMap<String, Vec<Seen>> = crate::data::read(&file)?;
            let seen = all.get(video).map(Vec::as_slice).unwrap_or(&[]);
            let spans: Vec<Span> = seen
                .iter()
                .map(|s| Span { from_ms: s.from_ms, to_ms: s.to_ms, sure: 1.0 })
                .collect();
            let judged = assemble(&found.facts(&spans), &[], &Rules::default());
            judged
                .rallies
                .iter()
                .map(|r| json!({"from_ms": r.from_ms, "to_ms": r.to_ms, "near_serve": r.near_serve}))
                .collect()
        }
        None => Vec::new(),
    };
    let file = json!({
        "video": listed.path,
        "id": video,
        "rallies": rallies,
        "on_marked": on_marked,
    });
    std::fs::write(out, serde_json::to_string_pretty(&file)?)?;
    println!("{} rallies written to {}", game.rallies.len(), out.display());
    Ok(())
}
