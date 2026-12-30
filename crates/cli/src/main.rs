//! The analysis pipeline with no interface.

mod audit;
mod auto;
mod data;
mod external;
mod figures;
mod identify;
mod label;
mod matches;
mod periods;
mod rallies;
mod run;
mod score;
mod stress;
mod recognise;
mod technique;
mod track;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use vball_analyser::highlight::{ExportOptions, Shape, make};
use vball_vision::manifest::Manifest;
use vball_vision::runtime::Device;

#[derive(Parser)]
#[command(name = "vball", about = "Volleyball video analysis")]
struct Cli {
    /// The repository folder, holding `models/` and `data/`.
    #[arg(long, default_value = ".", global = true)]
    root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check model files against the manifest, downloading any that have a link.
    Models,
    /// Choose short runs of play to label, from `data/videos.toml`.
    Sample {
        /// Frames to label in each run.
        #[arg(long, default_value_t = 33)]
        labels: u32,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Replace an existing choice. Labels already made would no longer match.
        #[arg(long)]
        replace: bool,
    },
    /// Run the ball and player models on the chosen runs.
    Run {
        /// Model names from the manifest; all of them if none are given.
        #[arg(long, value_delimiter = ',')]
        models: Vec<String>,
        #[arg(long, value_enum, default_value_t = DeviceArg::Cuda)]
        device: DeviceArg,
        /// Folder holding NVIDIA's CUDA and cuDNN libraries.
        #[arg(long, default_value = "training/.venv/Lib/site-packages/nvidia")]
        nvidia_dir: PathBuf,
    },
    /// Run the whole pipeline on a video, as the app does, into a library folder.
    Analyse {
        video: PathBuf,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long, value_enum, default_value_t = DeviceArg::Directml)]
        device: DeviceArg,
        /// Folder holding NVIDIA's CUDA and cuDNN libraries, for `--device cuda`.
        #[arg(long, default_value = "training/.venv/Lib/site-packages/nvidia")]
        nvidia_dir: PathBuf,
        /// Don't make the copy used for playback.
        #[arg(long)]
        no_proxy: bool,
    },
    /// Score the ball positions `analyse` saved against the hand-checked frames.
    Check {
        /// The video's name in `data/videos.toml`.
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
    },
    /// Train the rally finder on videos whose rallies were marked by hand.
    TrainRallies {
        /// Names from `data/videos.toml`. Never use a video it is scored on.
        #[arg(required_unless_present_any = ["corrected", "truth"])]
        videos: Vec<String>,
        /// Learn from every match you have corrected in the library too. Point
        /// `--library` at the app's library for those.
        #[arg(long)]
        corrected: bool,
        /// Learn from every match in the library with rallies marked in this file, such
        /// as `data/m2/periods.json`, and from those where the referee's whistle was heard.
        #[arg(long)]
        truth: Option<PathBuf>,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
        #[arg(long, default_value_os_t = vball_analyser::events::rally_model_path())]
        out: PathBuf,
    },
    /// Find the rallies in analysed videos and score them against marked ones.
    Rallies {
        #[arg(required = true)]
        videos: Vec<String>,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
        #[arg(long, default_value_os_t = vball_analyser::events::rally_model_path())]
        model: PathBuf,
    },
    /// The rallies, warm-up, breaks and time after the match in analysed videos. Saves
    /// nothing but what it hears in the video's sound, which is kept for next time.
    Periods {
        /// Numbers in the library; every analysed video if none are given.
        videos: Vec<i64>,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        /// What was seen by watching, to score against, such as `data/m2/periods.json`.
        #[arg(long)]
        truth: Option<PathBuf>,
        /// Every rally's start and end as well, in seconds.
        #[arg(long)]
        list: bool,
    },
    /// Rallies, serves and score of an analysed video.
    Match {
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
        /// The earlier project's output folder for this video, holding rally
        /// winners to compare with.
        #[arg(long)]
        winners: Option<PathBuf>,
        /// Serving ends noted by watching the video, to score against.
        #[arg(long)]
        serves: Option<PathBuf>,
    },
    /// List the versions of a video's findings: the analysis, and files brought in.
    Versions {
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
    },
    /// Choose the version everything is read from: `analysed`, one brought in, or
    /// `all` of them together.
    UseVersion {
        video: String,
        version: String,
        /// Choose it for one step only: court, people, ball, rallies or actions.
        #[arg(long)]
        step: Option<String>,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
    },
    /// Delete a version that was brought in.
    DropVersion {
        video: String,
        version: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
    },
    /// Print the structure of the shared JSON file.
    JsonStructure,
    /// Write a video's findings (court, people, ball, rallies, actions) as the shared JSON file.
    ExportJson {
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Bring another tool's findings for a video in, from a shared JSON file, and compare them with ours.
    ImportJson {
        video: String,
        file: PathBuf,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
        /// Only check the file and compare; keep nothing.
        #[arg(long)]
        check: bool,
        /// Write each place the two differ to this file.
        #[arg(long)]
        differences: Option<PathBuf>,
    },
    /// Write a video's rallies and touches to a file, for trying a checker on them.
    AuditDump {
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
        /// Serving ends noted by watching: also give the serving end the pipeline
        /// reads on those rallies.
        #[arg(long)]
        serves: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Team figures and findings of an analysed video, and its exports.
    Stats {
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long)]
        courts: Option<PathBuf>,
        /// Folder to write the touches as CSV, Parquet and DataVolley into.
        #[arg(long)]
        export: Option<PathBuf>,
    },
    /// Save a stretch of an analysed video, with names, ball and score drawn on.
    Cut {
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        /// Seconds into the video.
        #[arg(long)]
        from: f64,
        #[arg(long)]
        to: f64,
        #[arg(long)]
        out: PathBuf,
        /// Cut to 9:16, following the ball.
        #[arg(long)]
        vertical: bool,
        /// Blur faces, whoever is playing.
        #[arg(long)]
        blur: bool,
    },
    /// A team's figures over its matches, and how long they took to add up.
    Season {
        team: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
    },
    /// What a team should work on, and the order it should serve in.
    Coach {
        team: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
    },
    /// Figures from a DataVolley file.
    Dvw { file: PathBuf },
    /// Read the pose around each touch of an analysed video and say what it shows.
    Technique {
        /// The video's number in the library, or the end of its file name.
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long, value_enum, default_value_t = DeviceArg::Directml)]
        device: DeviceArg,
        /// Folder holding NVIDIA's CUDA and cuDNN libraries, for `--device cuda`.
        #[arg(long, default_value = "training/.venv/Lib/site-packages/nvidia")]
        nvidia_dir: PathBuf,
        /// Also print what was measured.
        #[arg(long)]
        details: bool,
        /// Also write everything found to this file, for looking into it.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Measure the players of a video to know them again, or, with no video, say
    /// how well each match's named players are guessed from the other matches.
    Recognise {
        /// The video's number in the library, or the end of its file name.
        video: Option<String>,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        #[arg(long, value_enum, default_value_t = DeviceArg::Directml)]
        device: DeviceArg,
        /// Folder holding NVIDIA's CUDA and cuDNN libraries, for `--device cuda`.
        #[arg(long, default_value = "training/.venv/Lib/site-packages/nvidia")]
        nvidia_dir: PathBuf,
        /// Guess from at most this many other matches.
        #[arg(long, default_value_t = 1000)]
        most: usize,
    },
    /// Work out who is who in an analysed video, and score it if asked.
    Identify {
        /// The video's name in `data/videos.toml`.
        video: String,
        #[arg(long, default_value = "data/library")]
        library: PathBuf,
        /// Courts marked with `vball label`.
        #[arg(long, default_value = "data/m0/courts.json")]
        courts: PathBuf,
        /// Sightings named by eye, to score against.
        #[arg(long)]
        truth: Option<PathBuf>,
        /// Try other values of the merging bar, without saving anything.
        #[arg(long, value_delimiter = ',')]
        strictness: Vec<f32>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
    },
    /// Write the pictures of each run for the labelling screen.
    Frames,
    /// Open the labelling and court screens in a local web server.
    Label {
        #[arg(long, default_value_t = 8765)]
        port: u16,
    },
    /// Solve the camera for every video that has court points.
    Court {
        /// Report the courts in this file instead of `data/m0/courts.json`.
        #[arg(long)]
        courts: Option<PathBuf>,
    },
    /// Try the automatic court search on videos whose courts are known.
    CourtAuto {
        /// Names from `data/videos.toml`; all of them if none are given.
        videos: Vec<String>,
        /// Courts to compare with; `data/m2/courts-all.json` if not given.
        #[arg(long)]
        truth: Option<PathBuf>,
        /// Where to leave the pictures and what was read from each video.
        #[arg(long)]
        out: PathBuf,
        /// Read the videos again rather than using what was kept.
        #[arg(long)]
        again: bool,
    },
    /// Try the automatic court search on worse pictures: dim, tilted, zoomed in, and so on.
    CourtStress {
        /// Names from `data/videos.toml`; all of them if none are given.
        videos: Vec<String>,
        /// Only these cases, comma separated (all if not given).
        #[arg(long, value_delimiter = ',')]
        cases: Vec<String>,
        /// Courts to compare with; `data/m2/courts-all.json` if not given.
        #[arg(long)]
        truth: Option<PathBuf>,
        /// Where `court-auto --out` left what it read from each video.
        #[arg(long)]
        kept: PathBuf,
        /// Also write every guess, with how it was scored, to this file.
        #[arg(long)]
        csv: Option<PathBuf>,
        /// Also leave each worsened picture in this folder.
        #[arg(long)]
        pictures: Option<PathBuf>,
        /// Tell the search the lens, to within 4%, as if from courts confirmed before.
        #[arg(long)]
        told_lens: bool,
    },
    /// Solve every court in a file of marked points, and write the cameras beside them.
    CourtSolve {
        input: PathBuf,
        output: PathBuf,
        /// Only these points, comma separated (for trying fewer points).
        #[arg(long)]
        only: Option<String>,
    },
    /// Score the models against your labels and update RESULTS.md.
    Score {
        /// Distance that counts as a hit, in pixels on a 1920-wide frame.
        #[arg(long, default_value_t = 10.0)]
        tolerance: f32,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum DeviceArg {
    Cuda,
    Directml,
    Cpu,
}

impl From<DeviceArg> for Device {
    fn from(d: DeviceArg) -> Device {
        match d {
            DeviceArg::Cuda => Device::Cuda,
            DeviceArg::Directml => Device::DirectMl,
            DeviceArg::Cpu => Device::Cpu,
        }
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = data::Root::new(cli.root);
    match cli.command {
        Command::Models => run::models(&root),
        Command::Sample {
            labels,
            seed,
            replace,
        } => run::sample(&root, labels, seed, replace),
        Command::Run {
            models,
            device,
            nvidia_dir,
        } => {
            let manifest = Manifest::read(&root.models())?;
            let nvidia = root.join(nvidia_dir);
            run::run(&root, &manifest, &models, device.into(), &nvidia)
        }
        Command::Analyse {
            video,
            library,
            device,
            nvidia_dir,
            no_proxy,
        } => track::run(
            &root,
            &video,
            &library,
            device.into(),
            &root.join(nvidia_dir),
            !no_proxy,
        ),
        Command::Check { video, library } => track::check(&root, &library, &video),
        Command::Identify {
            video,
            library,
            courts,
            truth,
            strictness,
            seed,
        } => identify::run(
            &root,
            &video,
            &library,
            &root.join(courts),
            truth.map(|t| root.join(t)),
            &strictness,
            seed,
        ),
        Command::Frames => run::frames(&root),
        Command::Label { port } => label::serve(root, port),
        Command::Season { team, library } => figures::season(&library, &team),
        Command::Technique { video, library, device, nvidia_dir, details, out } => technique::run(
            &video,
            &library,
            &root.models(),
            device.into(),
            root.join(nvidia_dir),
            details,
            out,
        ),
        Command::Recognise { video: Some(video), library, device, nvidia_dir, .. } => {
            recognise::read(&video, &library, &root.models(), device.into(), &root.join(nvidia_dir))
        }
        Command::Recognise { video: None, library, most, .. } => recognise::check(&library, most),
        Command::Coach { team, library } => figures::coach(&library, &team),
        Command::Cut {
            video,
            library,
            from,
            to,
            out,
            vertical,
            blur,
        } => {
            let (library, id) = matches::find(&root, &video, &library, None)?;
            let shot = vball_store::Shot {
                video: id,
                from_ms: (from * 1000.0) as i64,
                to_ms: (to * 1000.0) as i64,
                title: String::new(),
            };
            let options = ExportOptions {
                shape: if vertical { Shape::Tall } else { Shape::Whole },
                blur,
                ..ExportOptions::default()
            };
            make(&library, &[shot], &out, &options, &root.models(), &mut |_| true)?;
            println!("written to {}", out.display());
            Ok(())
        }
        Command::TrainRallies {
            videos,
            corrected,
            truth,
            library,
            courts,
            out,
        } => rallies::train(&root, &library, courts, &videos, corrected, truth, &out),
        Command::Rallies {
            videos,
            library,
            courts,
            model,
        } => rallies::evaluate(&root, &library, courts, &videos, &model),
        Command::Periods { videos, library, truth, list } => periods::run(&library, &videos, truth, list),
        Command::Match {
            video,
            library,
            courts,
            winners,
            serves,
        } => matches::run(&root, &video, &library, courts, winners, serves),
        Command::Versions { video, library, courts } => {
            external::versions(&root, &video, &library, courts, external::Change::List)
        }
        Command::UseVersion { video, version, step, library, courts } => {
            external::versions(&root, &video, &library, courts, external::Change::Use(version, step))
        }
        Command::DropVersion { video, version, library, courts } => {
            external::versions(&root, &video, &library, courts, external::Change::Drop(version))
        }
        Command::JsonStructure => {
            println!("{}", vball_analyser::external::structure());
            Ok(())
        }
        Command::ExportJson {
            video,
            library,
            courts,
            out,
        } => external::export(&root, &video, &library, courts, &out),
        Command::ImportJson {
            video,
            file,
            library,
            courts,
            check,
            differences,
        } => external::import(&root, &video, &file, &library, courts, check, differences),
        Command::AuditDump {
            video,
            library,
            courts,
            serves,
            out,
        } => audit::dump(&root, &video, &library, courts, serves, &out),
        Command::Stats {
            video,
            library,
            courts,
            export,
        } => figures::video(&root, &video, &library, courts, export),
        Command::Dvw { file } => figures::file(&file),
        Command::Court { courts } => label::court_report(&root, courts),
        Command::CourtAuto {
            videos,
            truth,
            out,
            again,
        } => auto::run(&root, videos, truth, out, again),
        Command::CourtStress {
            videos,
            cases,
            truth,
            kept,
            csv,
            pictures,
            told_lens,
        } => stress::run(&root, videos, cases, truth, kept, csv, pictures, told_lens),
        Command::CourtSolve {
            input,
            output,
            only,
        } => auto::solve_file(&input, &output, only),
        Command::Score { tolerance } => score::score(&root, tolerance),
    }
}
