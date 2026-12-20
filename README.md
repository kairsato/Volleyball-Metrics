<p align="center"><img src="docs/logo.png" width="500" alt="Volleyball Analytics logo" /></p>

<h1 align="center">Volleyball Analytics</h1>

## Demo

| Ball detection | Player detection and names |
| :---: | :---: |
| ![Ball detection](docs/assets/demo-ball.gif) | ![Player detection and names](docs/assets/demo-players.gif) |

| Action detection | Rallies and score |
| :---: | :---: |
| ![Action detection](docs/assets/demo-actions.gif) | ![Rallies and score](docs/assets/demo-score.gif) |

## About

I wanted free video analysis for volleyball. This desktop app turns a match video into player and
team figures, keeps the video on your own computer and shows the footage behind every number.

NOTE: This project had the use of generative AI.

## Overall Updates

So originally i went with approach to use existing labled footage and used that to train on but ran in significant bottlenecks when came to sheer accuracy of what i was trying to achieve. In that pursuit that didn't think too much about processing efficiency. I also didn't want to rely on cloud and want main option to be local.
The recent release of "Astra 6.3" with it specically highlighed video analysis beyound any specific single dedicated model. So i designed everything around using rust using that model get accuracy numbers of directly. Generally I am not entirely sure that i would still recommend this to anyone but this does indeed significantly better than all my previous attempts. The reports and actual feedback it gives will probably need some changes and this is more quality of life changes around the place i intend to do but this is start.

## Objectives

- Easy to use: drop a video on the window and it starts.
- Useful figures for each match, each player and each team, with the footage behind them.
- Able to make correct if needed
- Free to run: everything happens on your own graphics card, with no cloud. With optional to run on cloud (via prompts etc)
- make the pipeline streamlined so local processing and cloud processing can be easily seperate and even combined to make superset of accuracy.

- Make the analysis resilent to noisy data like not have idea camera position, actual noise, other volleyballs, other games etc.


## Frontend

| Matches | Players | Teams |
| :---: | :---: | :---: |
| ![Matches](docs/assets/library.gif) | ![Players](docs/assets/players.gif) | ![Teams](docs/assets/teams.gif) |

### Setting up a match

| Scoring | Court calibration | Player identification |
| :---: | :---: | :---: |
| ![Scoring](docs/assets/scoring.gif) | ![Court calibration](docs/assets/court-calibration.gif) | ![Player identification](docs/assets/player-naming.gif) |

### Reading a match

![Match report](docs/assets/report.gif)

![Court map and 3D ball path over the video](docs/assets/overlay-map-3d.gif)



## Reconstruction mode

*Reconstruction* on a match replays a rally in 3D, in the hall you filmed. The floor and walls are
made from your video with everyone taken out, and the players are 3D people in the colours they wore.

### Beside the real footage

Real footage on the left, the reconstruction of the same moments on the right.

![The real footage beside the reconstruction](docs/assets/recon-video.gif)

### Any angle

| Sideline | End line | Above |
| :---: | :---: | :---: |
| ![Sideline](docs/assets/recon-sideline.gif) | ![End line](docs/assets/recon-endline.gif) | ![Above](docs/assets/recon-above.gif) |

### First person

See the rally through a player's eyes. With *Eyes on the ball* ticked, their head follows it. The
circle shows the same player in the real footage, marked with an arrow, at the same moment.

![A whole rally through one player's eyes, with that player marked in the real footage in a circle](docs/assets/recon-firstperson.gif)

### Free look

Drag to turn; `W` `A` `S` `D`, `Q`, `E` and scroll to move.

![Flying around the court](docs/assets/recon-freelook.gif)

## Backend

```
crates/
  core/       court, scoring of detections, clip sampling
  media/      video reading through FFmpeg
  vision/     ONNX Runtime and each model's pre- and post-processing
  geometry/   camera solving
  identity/   tracking, telling people apart, teams
  events/     rallies, touches, actions, score and ball flights
  stats/      figures, findings, CSV, Parquet and DataVolley files
  store/      the library
  analyser/   the pipeline
    reconstruct/  hall, bodies, joint limits, hidden players, ball flight
  cli/        command-line tool and labelling page
app/, ui/     Tauri shell and React interface
training/     weight conversion and checks of the Rust ports
```

`cargo test` runs the checks (build `ui` first). `npm run check-app` in `ui` drives the real app
window.

## Architecture

| Part | Built with |
| --- | --- |
| App | Rust, [Tauri 2](https://tauri.app) |
| Interface | React, TypeScript, Vite, three.js |
| Models | ONNX Runtime with DirectML |
| Video | FFmpeg |
| Library | SQLite and Arrow files |

### How it works

```mermaid
flowchart LR
    V[Match video] --> A[Analyser<br/>separate program]
    A --> L[(Library on your computer<br/>SQLite and Arrow files)]
    L --> APP[App<br/>Rust and Tauri]
    APP --> UI[Interface<br/>React and three.js]
    UI -->|your corrections| APP
    APP --> OUT[Reports, clips,<br/>CSV, Parquet, DataVolley]
```

### From video to figures

```mermaid
flowchart TD
    V[Video] --> D[Decode with FFmpeg]
    D --> B[Ball models<br/>a position counts when two agree]
    D --> P[Player detector<br/>RF-DETR]
    D --> C[Court search<br/>you can correct it]
    B --> T[(Saved tracks)]
    P --> T
    T --> I[Who is who and teams]
    T --> R[Rallies, touches, actions, score]
    C --> R
    I --> R
    R --> S[Player and team figures]
    S --> F[Report, with the footage<br/>behind each number]
    R --> Q[Technique<br/>RTMPose on whoever played the ball]
    Q --> F
```

### Reconstruction mode

```mermaid
flowchart TD
    V[Video and marked court] --> H[Hall, once per video<br/>Depth Anything and UperNet]
    V --> M[3D bodies, once per rally<br/>RTMW3D]
    M --> J[Joint limits and smoothing]
    J --> K[Fill in hidden players]
    T[(Ball sightings and touches)] --> FL[Fit each ball flight]
    H --> W[3D viewer]
    K --> W
    FL --> W
```

## Using external models

You don't have to rely on the built-in models. And currently there are no lines of code that call api of models. The analysis itself can be done via enter the video and tell it to conform to json structure which the app can import and use directly for analysis allow of interoperability of models.

Recommend using "Astra 6.3 on Extra High"

```mermaid
flowchart LR
    V[Your video] --> X[External model<br/>or tool]
    X --> J[vball-external-2 JSON]
    J -->|Import JSON| VS{Version picker}
    A[Built-in analysis] --> VS
    VS --> O[Match, players and figures]
    O -->|Export JSON| E[Your findings as JSON]
```
<details>
<summary><b>Pipeline JSON structure</b></summary>
{
  "_notes": [
    "Times are milliseconds from the start of the video. An interval includes from_ms and excludes to_ms.",
    "Places in the picture, and boxes, are fractions of its width and height from the top left (0 to 1), never pixels.",
    "Court places are metres: the origin is near_left, x runs across to near_right (0 to 9), y runs along to the far end (0 to 18), z is up. They stay fixed when teams change ends.",
    "Pose: one entry per joint in the order of skeleton (the 17 COCO joints if left out). A joint that wasn't found is null.",
    "Only format, t_ms, from_ms, to_ms, action and id are required. Leave out anything you don't have. A confidence is 0 to 1; if it isn't known, leave it out, never 0.",
    "People: one id is one human for the whole video. Someone who leaves the picture, is hidden, or is lost by your tracker and found again keeps their id. Before making a new id, match them to one you have by kit, shirt number, hair, height and build. A match has about 12 to 20 people playing; far more ids than that means one person has been split, so merge them. One id is never two people, and never appears twice at the same t_ms. If you can't tell who a row is, leave its id out rather than guess.",
    "Teams: team is who a person plays for, not the end of the court they are seen at. Decide it once for each person, from their kit and team-mates. It does not change when teams change ends or a player crosses the centre line. No team has more than 6 on court at once. Check that each team's members are on the same side of the net in every rally.",
    "Only list people who are playing. Leave out referees, coaches, the bench, onlookers and people on other courts.",
    "tool: the AI model that did the analysis and its exact version first, then any detectors in brackets, such as \"ChatGPT Astra 6.3 (YOLO11s, RTMPose)\". Name the file after the model too: .vball-external-2.json, such as 8.chatgpt-astra-6.3.vball-external-2.json. format stays exactly \"vball-external-2\"."
  ],

  "format": "vball-external-2",
  "video": "string",
  "tool": "AI model and version (detectors used)",
  "picture": { "width": "int", "height": "int", "fps": "number" },

  "court": {
    "net_height_m": "number",
    "points": {
      "near_left": ["x", "y"],
      "near_right": ["x", "y"],
      "near3_left": ["x", "y"],
      "near3_right": ["x", "y"],
      "mid_left": ["x", "y"],
      "mid_right": ["x", "y"],
      "far3_left": ["x", "y"],
      "far3_right": ["x", "y"],
      "far_left": ["x", "y"],
      "far_right": ["x", "y"],
      "net_left": ["x", "y"],
      "net_right": ["x", "y"],
      "netb_left": ["x", "y"],
      "netb_right": ["x", "y"],
      "ant_left": ["x", "y"],
      "ant_right": ["x", "y"]
    },
    "camera": { "rotation": ["rx", "ry", "rz"], "translation": ["tx", "ty", "tz"], "focal_px": "number" }
  },

  "skeleton": ["joint name, in order"],

  "people": [
    {
      "id": "int",
      "name": "string",
      "team": "1 | 2",
      "confidence": "0-1",
      "source": "manual | model | estimated | imported"
    }
  ],

  "players": [
    {
      "t_ms": "int",
      "id": "int, from people",
      "box": ["x1", "y1", "x2", "y2"],
      "at_m": ["across", "along"],
      "keypoints": [["x", "y", "confidence 0-1"]],
      "keypoints_m": [["x", "y", "z", "confidence 0-1, optional"]]
    }
  ],

  "ball": [
    { "t_ms": "int", "x": "0-1", "y": "0-1", "pos_m": ["x", "y", "z"] }
  ],

  "rallies": [
    {
      "from_ms": "int",
      "to_ms": "int",
      "served": "1 | 2",
      "won": "1 | 2",
      "confidence": "0-1",
      "source": "manual | model | estimated | imported",
      "why": "ace | kill | block | serve_error | attack_error | ball_error | net_touch | fault (only if someone has said)"
    }
  ],

  "actions": [
    {
      "t_ms": "int",
      "action": "serve | receive | set | attack | block | dig",
      "player": "int, from people",
      "confidence": "0-1",
      "source": "manual | model | estimated | imported"
    }
  ]
}

</details>


## Getting started

### Set-up (Windows)

The app runs the models with DirectML, so any recent graphics card should work; speeds have
only been measured on an RTX 5090. The model tools in milestone 0 use CUDA unless given
`--device directml`.

1. Install [Rust](https://rustup.rs), the Visual Studio C++ build tools, [Node.js](https://nodejs.org) and
   [FFmpeg](https://ffmpeg.org) with `ffmpeg` and `ffprobe` on `PATH`.
2. Make the Python environment, used to convert two of the models (and for CUDA's libraries):

   ```powershell
   py -3.12 -m venv training\.venv
   training\.venv\Scripts\python -m pip install torch==2.11.0 torchvision==0.26.0 --index-url https://download.pytorch.org/whl/cu128
   training\.venv\Scripts\python -m pip install -r training\requirements.txt
   ```

3. Get the models. Some download as they are; the rest are converted:

   ```powershell
   cargo run --release -p vball-cli -- models
   training\.venv\Scripts\python training\export.py wasb rfdetr yolo
   ```

   A converted file may not match byte for byte on another machine. If `models` reports a
   different checksum for one you converted yourself, update it in `models/manifest.toml`.

   The `previous-yolo26x` entry is the author's earlier detector. Without it, remove that entry
   from `models/manifest.toml`.

   The pose model, `rtmpose-l-halpe26`, comes inside a zip: download the address in its entry of
   `models/manifest.toml` and save the `end2end.onnx` inside as
   `models/rtmpose_l_halpe26_384x288.onnx`. Without it everything works except technique.

4. Copy `data/videos.example.toml` to `data/videos.toml` and point it at your footage.

### Run the app

```powershell
cd ui; npm install; npm run build; cd ..
cargo build --release
.\target\release\vball-app.exe
```

The library, with tracks and playback copies, is in `%LOCALAPPDATA%\org.vball.analytics\library`.
Allow about 4 GB for each hour of 1080p60 video. *Settings*, at the side, backs the library up and
restores it (without the videos and playback copies).

### Make an installer

```powershell
cd ui; npm install; npm run build; cd ..
cargo build --release
cd app; npx --prefix ../ui tauri build --bundles nsis --config tauri.bundle.conf.json
```

The installer holds the app, its analyser and the model list, but **no model files** (their
licences don't allow it; see [docs/models.md](docs/models.md)), no FFmpeg and no Visual C++
runtime. A user still has to install FFmpeg and get the models, which today means steps 1 to 3
above, and needs Microsoft's Visual C++ runtime if the computer doesn't have it. The installer is
not signed, so Windows will warn about it.

<details>
<summary><b>Command line</b></summary>

```powershell
cargo run --release -p vball-cli -- analyse <video>   # the same pipeline, into data/library
cargo run --release -p vball-cli -- check g4          # score what it saved against your labels
cargo run --release -p vball-cli -- identify g4       # work out who is who again
cargo run --release -p vball-cli -- match g4          # rallies, serves and score of an analysed video
cargo run --release -p vball-cli -- rallies g4        # score the rally finder against marked rallies
cargo run --release -p vball-cli -- stats g4          # figures and findings, and --export to files
cargo run --release -p vball-cli -- technique 1       # pose around each touch of video 1, judged
cargo run --release -p vball-cli -- train-rallies --corrected --library <app library> --out rally.json
cargo run --release -p vball-cli -- sample            # choose runs of play to label
cargo run --release -p vball-cli -- run               # run every model on them
cargo run --release -p vball-cli -- frames            # write the pictures to label
cargo run --release -p vball-cli -- label             # http://127.0.0.1:8765/ and /court
cargo run --release -p vball-cli -- score             # rank the models, update RESULTS.md
cargo run --release -p vball-cli -- court             # report each court fit
cargo run --release -p vball-cli -- court-auto g4     # try the automatic court search against a known court
cargo run --release -p vball-cli -- court-stress --kept <folder court-auto wrote>   # the same on dim, tilted, zoomed, tinted, blocked pictures
```

The labelling screen saves every key press. Court points are placed on the second page.

</details>

## Privacy

- No account, no usage tracking, no cloud. The app makes no network requests of its own; the model
  files are downloaded by the command you run.
- The library holds, for each sighting of a person, a summary of the colours they wore, and for
  each named player their estimated height and what they tended to do, to suggest names next
  time. No faces are stored or recognised. It all stays on your computer.
- *Delete* on a team's *Roster* tab removes a player's name, roster entry, height and colour
  summaries from the library. Removing a video deletes everything made from it. Backups made
  earlier still hold what they held.
- Mark a team **under 18** and faces are blurred in any video exported from its matches: the head
  end of every person the detector found. A detector can miss someone, so **watch an export before
  you share it**.

## Licence

[AGPL-3.0](LICENSE). Each model keeps its own terms, listed in `models/manifest.toml` and
[docs/models.md](docs/models.md). How to contribute: [CONTRIBUTING.md](CONTRIBUTING.md).
The GIFs in `docs/assets` are recorded from the author's footage, with stand-in names.
