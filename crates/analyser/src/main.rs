//! The analyser as its own program, so that a crash in a GPU driver can't take
//! the app with it. The app starts it for one video and watches the library.

use std::io::{Read, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use vball_analyser::{Options, analyse, recognise, reconstruct, take_children_with_us, technique};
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
    /// Only measure the players of a video already analysed, to know them again
    /// in other matches, saying on standard output how far it has got.
    #[arg(long)]
    recognise: bool,
    /// Only make what showing the rally from `FROM:TO` milliseconds in 3D
    /// needs, saying on standard output how far it has got.
    #[arg(long, value_name = "FROM:TO")]
    reconstruct: Option<String>,
    /// Return independent poses from throughout this player's match.
    #[arg(long)]
    player_views: Option<u16>,
    /// With --player-views: the colour a white shirt takes on in the hall, as
    /// R,G,B. Taken out before the player's face is restored.
    #[arg(long, value_name = "R,G,B")]
    player_light: Option<String>,
    /// Only read the setter of the set at `T` milliseconds closely, for the
    /// setter studio, saying on standard output how far it has got.
    #[arg(long, value_name = "T:PERSON")]
    setter: Option<String>,
}

#[derive(Clone, Copy, ValueEnum)]
enum DeviceArg {
    Cuda,
    Directml,
    Cpu,
}

/// Has the graphics card draw the screen before it does any of this work. Without it
/// everything drawn, the app's own 3D views most of all, freezes for as long as each
/// batch takes, many times a second. The class above the lowest wasn't enough. Where
/// it can't be set, the work is only less polite.
fn behind_the_screen() {
    #[cfg(windows)]
    {
        #[link(name = "gdi32")]
        unsafe extern "system" {
            fn D3DKMTSetProcessSchedulingPriorityClass(
                process: *mut std::ffi::c_void,
                class: i32,
            ) -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
        }
        const IDLE: i32 = 0;
        // SAFETY: both take and give plain values, and this process's handle is always good.
        unsafe {
            D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), IDLE);
        }
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    take_children_with_us()?;
    behind_the_screen();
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
    if let Some(person) = args.player_views {
        let runtime = vball_vision::runtime::Runtime::new(
            options.device, &options.nvidia.unwrap_or_default(),
        )?;
        let white = match &args.player_light {
            Some(text) => {
                let v: Vec<u8> = text.split(',').map(|v| v.trim().parse()).collect::<Result<_, _>>()
                    .context("--player-light takes R,G,B")?;
                Some(<[u8; 3]>::try_from(v).ok().context("--player-light takes R,G,B")?)
            }
            None => None,
        };
        let packet = reconstruct::bodies::player_views(
            &library, args.video, person, white, &options.models, &runtime,
        )?;
        std::io::stdout().write_all(&packet)?;
        return Ok(());
    }
    if let Some(set) = &args.setter {
        let (t, person) = set.split_once(':').context("--setter takes T:PERSON")?;
        let nvidia = options.nvidia.clone().unwrap_or_default();
        reconstruct::build_setter(
            &library,
            args.video,
            t.parse()?,
            person.parse()?,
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
    if args.recognise {
        let nvidia = options.nvidia.clone().unwrap_or_default();
        recognise::read(&library, args.video, &options.models, &nvidia, options.device, &mut |done, total| {
            println!("faces {done} {total}");
            Ok(true)
        })?;
        return Ok(());
    }
    analyse(&mut library, args.video, &options, &mut |line| {
        eprintln!("{line}")
    })?;
    Ok(())
}
