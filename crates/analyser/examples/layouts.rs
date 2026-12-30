//! Every play's layouts and both teams' habits in one video, without reading
//! any bodies, to check them against the footage:
//!
//! `cargo run --release -p vball-analyser --example layouts -- LIBRARY VIDEO [--json FILE]`

use std::path::Path;

use anyhow::Result;
use vball_analyser::reconstruct::setter;
use vball_store::Library;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [library, video, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: LIBRARY VIDEO [--json FILE]");
    };
    let library = Library::open(Path::new(library))?;
    let id: i64 = video.parse()?;
    let mut all = Vec::new();
    let mut last = None;
    for p in setter::plays(&library, id)? {
        let started = std::time::Instant::now();
        let found = setter::layouts(&library, id, p.t_ms, p.setter)?;
        println!("{} set by {} ({} ms)", p.t_ms, p.setter, started.elapsed().as_millis());
        for l in &found.layouts {
            println!(
                "  {:9} team {} {:22} fit {:.2}{} | {} | {}",
                l.key,
                l.team,
                l.system.as_deref().unwrap_or("-"),
                l.fit.unwrap_or(0.0),
                if l.rough { " rough" } else { "" },
                l.found,
                l.improve.join(" / ")
            );
        }
        all.extend(found.layouts.iter().cloned());
        last = Some(found);
    }
    for h in last.iter().flat_map(|l| &l.habits) {
        println!("team {} {:9} {} of {} | {:?} | {} | {}", h.team, h.key, h.judged, h.of,
            h.tallies.iter().map(|t| format!("{} {}", t.system, t.times)).collect::<Vec<_>>(), h.found, h.improve.as_deref().unwrap_or("-"));
    }
    if let [flag, file] = rest
        && flag == "--json"
    {
        let camera = vball_analyser::reconstruct::camera(&library, id)?;
        std::fs::write(file, serde_json::to_vec(&serde_json::json!({ "camera": camera, "layouts": all }))?)?;
    }
    Ok(())
}
