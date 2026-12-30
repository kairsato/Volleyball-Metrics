//! Predictive insights' findings for the plays of one video, a line a set, to
//! check them against the footage:
//!
//! `cargo run --release -p vball-analyser --example setter_study -- LIBRARY VIDEO MODELS [T:PERSON ...] [--json FOLDER] [--saved]`
//!
//! Each set's setter is read closely first if they haven't been, or left out
//! with `--saved`. With no sets named, every set of the video is studied.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use vball_analyser::reconstruct::{self, bodies, setter};
use vball_analyser::technique;
use vball_events::touch::Action;
use vball_store::Library;
use vball_vision::runtime::Device;

fn print_layout(l: &setter::Layout) {
    println!(
        "    {} team {} at {}: {} fit {:.2}{} | {} | {}",
        l.key,
        l.team,
        l.t_ms,
        l.system.as_deref().unwrap_or("-"),
        l.fit.unwrap_or(0.0),
        if l.rough { " rough" } else { "" },
        l.found,
        l.improve.join(" / ")
    );
}

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args
        .iter()
        .position(|a| a == "--json")
        .map(|i| {
            let folder = PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
            args.drain(i..(i + 2).min(args.len()));
            folder
        });
    let saved = args.iter().position(|a| a == "--saved").map(|i| args.remove(i)).is_some();
    let [library, video, models, sets @ ..] = &args[..] else {
        anyhow::bail!("usage: LIBRARY VIDEO MODELS [T:PERSON ...] [--json FOLDER] [--saved]");
    };
    let library = Library::open(Path::new(library))?;
    let id: i64 = video.parse()?;
    let models = PathBuf::from(models);
    let sets: Vec<(i64, u16)> = if sets.is_empty() {
        technique::touches(&library, id)?
            .into_iter()
            .filter(|t| t.action == Action::Set)
            .map(|t| (t.t_ms, t.person))
            .collect()
    } else {
        sets.iter()
            .map(|s| {
                let (t, p) = s.split_once(':').context("T:PERSON")?;
                Ok((t.parse()?, p.parse()?))
            })
            .collect::<Result<_>>()?
    };
    if let Some(folder) = &json {
        std::fs::create_dir_all(folder)?;
    }
    for (t, person) in sets {
        if saved {
            let mut all = true;
            for (_, c) in &setter::readings(&library, id, t, person)? {
                all &= bodies::load_close(&library, id, &models, c)?.1;
            }
            if !all {
                continue;
            }
        }
        let started = std::time::Instant::now();
        if let Err(e) = reconstruct::build_setter(
            &library,
            id,
            t,
            person,
            &models,
            Path::new(""),
            Device::DirectMl,
            &mut |_, _, _| Ok(()),
        ) {
            println!("{t} {person}: not read: {e:#}");
            continue;
        }
        let read = started.elapsed().as_secs_f64();
        let wanted = setter::readings(&library, id, t, person)?;
        let read_as = |stage: &str| -> Result<Option<bodies::Bodies>> {
            match wanted.iter().find(|w| w.0 == stage) {
                Some((_, c)) => Ok(bodies::load_close(&library, id, &models, c)?.0),
                None => Ok(None),
            }
        };
        let close = read_as("setter")?.context("nothing saved")?;
        let hitter = read_as("hitter")?;
        let receiver = read_as("receiver")?;
        let (from_ms, to_ms) = setter::rally_of(&library, id, t, person)?;
        let whole = Some(bodies::load(&library, id, &models, from_ms, to_ms)?).filter(|w| w.1).and_then(|w| w.0);
        let play = match setter::play(&library, id, t, person, setter::Aim::Auto, &close, hitter.as_ref(), receiver.as_ref(), whole.as_ref()) {
            Ok(s) => s,
            Err(e) => {
                println!("{t} {person}: not studied: {e:#}");
                continue;
            }
        };
        let study = &play.set;
        let value = |key: &str| {
            study
                .measures
                .iter()
                .find(|m| m.key == key)
                .map_or("-".to_string(), |m| format!("{:.2}", m.value))
        };
        let verdicts: String = study
            .checks
            .iter()
            .map(|c| {
                format!(
                    "{}{}",
                    &c.key[..c.key.len().min(6)],
                    match c.verdict {
                        vball_stats::technique::Verdict::Good => "+",
                        vball_stats::technique::Verdict::Fix => "x",
                        vball_stats::technique::Verdict::Unseen => "?",
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "{t} p{person} {:?} frames {} ({read:.1}s) tempo {} peak {} off {} miss {} hands {} above {} knees {} push {} moving {} square {} | {verdicts}{}",
            study.aim,
            study.setter.frames.len(),
            value("tempo"),
            value("peak"),
            value("off"),
            value("miss"),
            value("hands_early"),
            value("above_forehead"),
            value("knees"),
            value("push"),
            value("moving"),
            value("square"),
            if study.note.is_empty() { String::new() } else { format!(" | {}", study.note) },
        );
        let sc = &study.scene;
        println!(
            "    scene {} contact {:+} ms, ready {} ms before, apex {:.2}, flight {:.2}s | hitter {}",
            sc.reach,
            sc.contact_ms - t,
            sc.contact_ms - sc.arrive_ms,
            sc.apex - study.net_m,
            sc.flight_s,
            study.hitter.as_ref().map_or("none".to_string(), |h| format!(
                "p{} read {} needed {:.2}s{} {}",
                h.person,
                h.body.is_some(),
                h.needed_s,
                if h.rushed { " rushed" } else { "" },
                if h.right_handed { "right" } else { "left" }
            )),
        );
        let stats = |list: &[setter::Stat]| {
            list.iter()
                .map(|s| format!("{}={}{}", s.key, s.value, s.score.map_or(String::new(), |v| format!(" ({:.0}%)", v * 100.0))))
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let marks = |list: &[vball_stats::technique::Check]| {
            list.iter()
                .map(|c| {
                    let v = match c.verdict {
                        vball_stats::technique::Verdict::Good => "+",
                        vball_stats::technique::Verdict::Fix => "x",
                        vball_stats::technique::Verdict::Unseen => "?",
                    };
                    format!("{}{v}", c.key)
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        if let Some(r) = &play.receive {
            println!(
                "    receive p{} {} read {} reach {} could {:.1} | {} | {}",
                r.person,
                r.struck.as_ref().map_or("no struck".to_string(), |s| format!("{:?} {:+}ms", s.action, s.t_ms - r.t_ms)),
                r.body.is_some(),
                r.reach,
                r.could,
                stats(&r.stats),
                marks(&r.checks)
            );
        }
        println!("    set | {}", stats(&play.set_stats));
        if let Some(a) = &play.attack {
            println!("    attack p{} defenders {} | {} | {}", a.person, a.defenders.len(), stats(&a.stats), marks(&a.checks));
        }
        let on = |side: i8| play.court.iter().filter(|c| c.side == side).count();
        println!(
            "    court: {} on the team, {} opposite, {} read | {}",
            on(study.side as i8),
            on(-study.side as i8),
            play.court.iter().filter(|c| c.read).count(),
            play.court.iter().map(|c| c.person.to_string()).collect::<Vec<_>>().join(" ")
        );
        println!("    summary: {}", play.summary);
        let fit = |list: &[setter::Trait]| {
            list.iter().map(|t| format!("{} {} ({})", t.key, t.value, t.from)).collect::<Vec<_>>().join(" · ")
        };
        if let Some(r) = &play.receive {
            println!("    fit receiver p{}: {}", r.person, fit(&r.fit));
        }
        println!("    fit setter p{person}: {}", fit(&study.fit));
        if let Some(h) = &study.hitter {
            println!("    fit hitter p{}: {}", h.person, fit(&h.fit));
        }
        for l in setter::layouts(&library, id, t, person)?.layouts {
            print_layout(&l);
        }
        if let Some(folder) = &json {
            let camera = reconstruct::camera(&library, id)?;
            let both = serde_json::json!({ "play": play, "camera": camera });
            std::fs::write(folder.join(format!("{id}-{t}-{person}.json")), serde_json::to_vec(&both)?)?;
        }
    }
    Ok(())
}
