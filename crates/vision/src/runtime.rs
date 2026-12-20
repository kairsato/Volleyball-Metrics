//! ONNX Runtime set-up. NVIDIA's libraries are loaded from the user's machine.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use anyhow::{Context, Result, anyhow, bail};
use ort::environment::Environment;
use ort::ep;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Cuda,
    DirectMl,
    Cpu,
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().is_dir())
        .find_map(|e| find(&e.path(), name))
}

/// Loads the CUDA and cuDNN libraries found anywhere under `nvidia_dir`.
fn load_nvidia_libraries(nvidia_dir: &Path) -> Result<()> {
    for name in ep::cuda::CUDA_DYLIBS.iter().chain(ep::cuda::CUDNN_DYLIBS) {
        let path = find(nvidia_dir, name)
            .with_context(|| format!("{name} not found under {}", nvidia_dir.display()))?;
        ort::util::preload_dylib(&path)
            .map_err(|e| anyhow!("could not load {}: {e}", path.display()))?;
    }
    // cuDNN loads more of itself at run time than `ort` lists, and which files
    // those are changes between releases, so load everything beside the main one.
    if let Some(folder) =
        find(nvidia_dir, ep::cuda::CUDNN_DYLIBS[0]).and_then(|p| p.parent().map(Path::to_path_buf))
    {
        for entry in std::fs::read_dir(&folder)?.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("cudnn") && name.ends_with(".dll") {
                ort::util::preload_dylib(&path)
                    .map_err(|e| anyhow!("could not load {}: {e}", path.display()))?;
            }
        }
    }
    Ok(())
}

/// Whether NVIDIA's libraries can be found under `dir`.
pub fn has_nvidia_libraries(dir: &Path) -> bool {
    ep::cuda::CUDA_DYLIBS
        .iter()
        .chain(ep::cuda::CUDNN_DYLIBS)
        .all(|name| find(dir, name).is_some())
}

/// ONNX Runtime allows one environment in the life of a process, so it is made once and
/// kept: the app loads models again for each video it makes with faces blurred.
fn environment() -> Result<Environment> {
    static MADE: OnceLock<Environment> = OnceLock::new();
    static MAKING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = MAKING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(made) = MADE.get() {
        return Ok(made.clone());
    }
    // No telemetry: nothing about the user's videos or machine leaves it.
    let new = ort::init()
        .with_name("vball")
        .with_telemetry(false)
        .build()?;
    Ok(MADE.get_or_init(|| new).clone())
}

/// ONNX Runtime, set up for one device.
pub struct Runtime {
    environment: Environment,
    pub device: Device,
}

impl Runtime {
    pub fn new(device: Device, nvidia_dir: &Path) -> Result<Runtime> {
        if device == Device::Cuda {
            load_nvidia_libraries(nvidia_dir)?;
        }
        Ok(Runtime {
            environment: environment()?,
            device,
        })
    }

    /// Opens a model. Fails, rather than falling back to the CPU, if the device can't be used,
    /// so that a speed figure is never taken on the wrong hardware.
    pub fn load(&self, model: &Path) -> Result<Session> {
        let err = |e: &dyn std::fmt::Display| anyhow!("{}: {e}", model.display());
        let mut b = Session::builder(&self.environment).map_err(|e| err(&e))?;
        b = b
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(|e| err(&e))?;
        match self.device {
            Device::Cuda => {
                b = b
                    .with_execution_providers([ep::CUDA::default().build().error_on_failure()])
                    .map_err(|e| err(&e))?;
            }
            Device::DirectMl => {
                b = b.with_memory_pattern(false).map_err(|e| err(&e))?;
                b = b
                    .with_execution_providers([ep::DirectML::default().build().error_on_failure()])
                    .map_err(|e| err(&e))?;
            }
            Device::Cpu => {}
        }
        b.commit_from_file(model).map_err(|e| err(&e))
    }
}

/// An output tensor copied out of the session.
pub struct Output {
    pub shape: Vec<usize>,
    pub data: Vec<f32>,
}

impl Output {
    /// Errors unless the shape is `[1, rest...]` with exactly these trailing sizes.
    pub fn expect(&self, shape: &[usize]) -> Result<()> {
        if self.shape != shape {
            bail!(
                "model returned shape {:?}, expected {:?}",
                self.shape,
                shape
            );
        }
        Ok(())
    }
}

/// Runs a model with one float input and returns the named outputs.
pub fn run(
    session: &mut Session,
    shape: &[usize],
    data: &[f32],
    names: &[&str],
) -> Result<Vec<Output>> {
    let input = session.inputs()[0].name().to_string();
    let shape: Vec<i64> = shape.iter().map(|&d| d as i64).collect();
    let tensor = TensorRef::from_array_view((shape, data))?;
    let out = session.run(ort::inputs![input.as_str() => tensor])?;
    names
        .iter()
        .map(|n| {
            let value = out
                .get(*n)
                .with_context(|| format!("model has no output called {n}"))?;
            let (shape, data) = value.try_extract_tensor::<f32>()?;
            Ok(Output {
                shape: shape.iter().map(|&d| d as usize).collect(),
                data: data.to_vec(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_be_set_up_again() {
        drop(Runtime::new(Device::Cpu, Path::new("")).expect("first"));
        Runtime::new(Device::Cpu, Path::new("")).expect("second");
    }
}
