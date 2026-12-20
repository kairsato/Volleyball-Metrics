//! Reconstruction: what showing a rally in 3D takes. The hall is made once for a
//! video from the video itself; a rally's bodies when it is first looked at;
//! the ball is worked out each time it is loaded.

pub mod ball;
pub mod bodies;
mod flight;
pub mod hall;
mod hidden;
mod limits;
mod smooth;

use std::path::Path;

use anyhow::{Result, bail};
use vball_geometry::Camera;
use vball_store::Library;
use vball_vision::manifest::Manifest;
use vball_vision::runtime::{Device, Runtime};

/// The models in the manifest that this takes.
pub const DEPTH_MODEL: &str = "depth-anything-v2-small";
pub const POSE3D_MODEL: &str = "rtmw3d-x";
pub const SEGMENT_MODEL: &str = "upernet-convnext-tiny";

/// Told a stage ("hall" or "bodies"), and how much of it is done of how much.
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
    for name in [DEPTH_MODEL, SEGMENT_MODEL, POSE3D_MODEL] {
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
