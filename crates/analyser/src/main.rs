//! The analyser as its own program, so that a crash in a GPU driver can't take
//! the app with it. The app starts it for one video and watches the library.

use std::io::Read;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use vball_analyser::{Options, analyse, reconstruct, take_children_with_us, technique};
use vball_store::Library;
use vball_vision::runtime::Device;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    library: PathBuf,
    #[arg(long)]
    video: i64,
    #[arg(long)]
    models: PathBuf,
    #[arg(long)]
    nvidia: Option<PathBuf>,
    #[arg(long, value_enum, default_value_t = DeviceArg::Directml)]
    device: DeviceArg,
    /// Stop when standard input closes, which is when the app that started this goes away.
    #[arg(long)]
    die_with_stdin: bool,
    /// Only read the pose around each touch of a video already analysed, saying
    /// on standard output how far it has got.
    #[arg(long)]
    technique: bool,
    /// Only make what showing the rally from `FROM:TO` milliseconds in 3D
    /// needs, saying on standard output how far it has got.
    #[arg(long, value_name = "FROM:TO")]
    reconstruct: Option<String>,
}

#[derive(Clone, Copy, ValueEnum)]
enum DeviceArg {
    Cuda,
    Directml,
    Cpu,
}

fn main() -> Result<()> {
    let args = Args::parse();
    take_children_with_us()?;
    if args.die_with_stdin {
        std::thread::spawn(|| {
            let mut sink = [0u8; 64];
            while std::io::stdin().read(&mut sink).is_ok_and(|n| n > 0) {}
            std::process::exit(3);
        });
    }
    let options = Options {
        models: args.models,
        nvidia: args.nvidia,
        device: match args.device {
            DeviceArg::Cuda => Device::Cuda,
            DeviceArg::Directml => Device::DirectMl,
            DeviceArg::Cpu => Device::Cpu,
        },
        proxy: true,
    };
    let mut library = Library::open(&args.library)?;
    if let Some(span) = &args.reconstruct {
        let (from, to) = span.split_once(':').context("--reconstruct takes FROM:TO in milliseconds")?;
        let nvidia = options.nvidia.clone().unwrap_or_default();
        reconstruct::build(
            &library,
            args.video,
            from.parse()?,
            to.parse()?,
            &options.models,
            &nvidia,
            options.device,
            &mut |stage, done, total| {
                println!("reconstruct {stage} {done} {total}");
                Ok(())
            },
        )?;
        return Ok(());
    }
    if args.technique {
        let nvidia = options.nvidia.clone().unwrap_or_default();
        technique::extract(&library, args.video, &options.models, &nvidia, options.device, &mut |done, total| {
            println!("technique {done} {total}");
            Ok(true)
        })?;
        return Ok(());
    }
    analyse(&mut library, args.video, &options, &mut |line| {
        eprintln!("{line}")
    })?;
    Ok(())
}
