//! Reconstruction: what showing a rally in 3D takes. The hall is made once for a
//! video from the video itself; a rally's bodies when it is first looked at;
//! the ball is worked out each time it is loaded.

pub mod ball;
pub mod bodies;
mod flight;
pub mod hall;
mod hidden;
mod limits;
pub mod setter;
mod smooth;

use std::path::Path;

use anyhow::{Context, Result, bail};
use vball_geometry::Camera;
use vball_store::Library;
use vball_vision::manifest::Manifest;
use vball_vision::runtime::{Device, Runtime};

/// The models in the manifest that this takes.
pub const POSE3D_MODEL: &str = "rtmw3d-x";
pub const SEGMENT_MODEL: &str = "upernet-convnext-tiny";

/// Told a stage ("hall", "bodies" or "setter"), and how much of it is done of
/// how much.
pub type Progress<'a> = dyn FnMut(&str, usize, usize) -> Result<()> + 'a;

/// The court as the version in use sees it.
pub fn camera(library: &Library, id: i64) -> Result<Option<Camera>> {
    crate::technique::camera(library, id)
}

/// Why the reconstruction can't be made, if it can't.
pub fn problem(models: &Path) -> Option<String> {
    let manifest = match Manifest::read(models) {
        Ok(m) => m,
        Err(e) => return Some(format!("{e:#}")),
    };
    for name in [SEGMENT_MODEL, POSE3D_MODEL] {
        let file = manifest.get(name).map(|m| m.file.clone());
        if !file.as_ref().is_ok_and(|f| models.join(f).is_file()) {
            let file = file.unwrap_or_else(|_| name.to_string());
            return Some(format!(
                "The 3D models are missing: put {file} in the models folder"
            ));
        }
    }
    None
}

/// Makes whatever of the hall and this rally's bodies is missing or out of date.
#[allow(clippy::too_many_arguments)]
pub fn build(
    library: &Library,
    id: i64,
    from_ms: i64,
    to_ms: i64,
    models: &Path,
    nvidia: &Path,
    device: Device,
    progress: &mut Progress,
) -> Result<()> {
    if let Some(problem) = problem(models) {
        bail!(problem);
    }
    let runtime = Runtime::new(device, nvidia)?;
    if !hall::load(library, id, models)?.1 {
        hall::build(library, id, models, &runtime, progress)?;
    }
    if !bodies::load(library, id, models, from_ms, to_ms)?.1 {
        bodies::build(library, id, models, &runtime, from_ms, to_ms, progress)?;
    }
    Ok(())
}

/// Reads the setter of the set at `t_ms` closely, for Predictive insights, if
/// that is missing or out of date, and the hitter and receiver; then makes the
/// video's hall and the rally's bodies, if they haven't been and the models for
/// them are here, so the play is shown where it was played with everyone on
/// court. The studio works without those, so what can't be made is only told of.
#[allow(clippy::too_many_arguments)]
pub fn build_setter(
    library: &Library,
    id: i64,
    t_ms: i64,
    person: u16,
    models: &Path,
    nvidia: &Path,
    device: Device,
    progress: &mut Progress,
) -> Result<()> {
    if let Some(problem) = setter::problem(models) {
        bail!(problem);
    }
    let started = std::cell::OnceCell::new();
    let runtime = || -> Result<&Runtime> {
        if started.get().is_none() {
            let _ = started.set(Runtime::new(device, nvidia)?);
        }
        started.get().context("no runtime")
    };
    for (i, (stage, close)) in setter::readings(library, id, t_ms, person)?.iter().enumerate() {
        if bodies::load_close(library, id, models, close)?.1 {
            continue;
        }
        match bodies::build_close(library, id, models, runtime()?, close, stage, progress) {
            Ok(_) => {}
            // The hitter and receiver are shown when they can be: the play is
            // studied without them.
            Err(e) if i > 0 => eprintln!("the {stage} couldn't be read: {e:#}"),
            Err(e) => return Err(e),
        }
    }
    if problem(models).is_some() {
        return Ok(());
    }
    // The hall first: its floor tells the players' clothes from what is behind.
    if !hall::load(library, id, models)?.1
        && let Err(e) = runtime().and_then(|r| hall::build(library, id, models, r, progress))
    {
        eprintln!("the hall couldn't be made for Predictive insights: {e:#}");
    }
    let (from_ms, to_ms) = setter::rally_of(library, id, t_ms, person)?;
    if !bodies::load(library, id, models, from_ms, to_ms)?.1
        && let Err(e) = runtime().and_then(|r| bodies::build(library, id, models, r, from_ms, to_ms, progress))
    {
        eprintln!("the rally's players couldn't be read for Predictive insights: {e:#}");
    }
    Ok(())
}
