//! `vball recognise`: measure the players of a video, or say how well each
//! match's players would be guessed from the others.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::Result;
use vball_analyser::{recognise, season};
use vball_store::Library;
use vball_vision::runtime::Device;

pub fn read(video: &str, library: &Path, models: &Path, device: Device, nvidia: &Path) -> Result<()> {
    let library = Library::open(library)?;
    let id = crate::technique::find(&library, video)?;
    let started = Instant::now();
    let views = recognise::read(&library, id, models, nvidia, device, &mut |done, total| {
        eprint!("\r{done} of {total} pictures read");
        Ok(true)
    })?;
    eprintln!("\n{views} views measured in {:.1} s", started.elapsed().as_secs_f64());
    Ok(())
}

pub fn check(library: &Path, most: usize) -> Result<()> {
    let library = Library::open(&PathBuf::from(library))?;
    let (mut right, mut named, mut sure, mut sure_right) = (0, 0, 0, 0);
    for side in season::check(&library, most)? {
        println!("{} in {}", side.team, side.video);
        for (name, guess) in side.players {
            named += 1;
            let said = match guess {
                None => "no guess".to_string(),
                Some(g) => {
                    let good = g.name.eq_ignore_ascii_case(&name);
                    right += usize::from(good);
                    sure += usize::from(g.sure);
                    sure_right += usize::from(good && g.sure);
                    format!("{}{}{}", g.name, if g.sure { ", sure" } else { "" }, if good { "" } else { "  <- wrong" })
                }
            };
            println!("  {name}: {said}");
        }
    }
    println!("{right} of {named} right; {sure_right} of the {sure} it was sure of");
    Ok(())
}
