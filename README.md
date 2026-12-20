<p align="center"><img src="docs/logo.png" width="500" alt="Volleyball Analytics logo" /></p>

<h1 align="center">Volleyball Analytics</h1>

## Demo

| Ball detection (external model) | Player detection and names |
| :---: | :---: |
| ![Ball detection](docs/assets/demo-ball.gif) | ![Player detection and names](docs/assets/demo-players.gif) |

| Action detection | Rallies and score |
| :---: | :---: |
| ![Action detection](docs/assets/demo-actions.gif) | ![Rallies and score](docs/assets/demo-score.gif) |

## About

I wanted free video analysis for volleyball. This desktop app turns a match video into player and
team figures, keeps the video on your own computer and shows the footage behind every number.

NOTE: This project had the use of generative AI.

## Progress and updates

**Everything it reads from video is a guess, and some guesses are often wrong.** The ball is found
less often than it should be (F1 0.83 against a target of 0.95), and most figures built on it inherit
that. [RESULTS.md](RESULTS.md) says what has been measured and what has not. See also
[PLAN.md](PLAN.md) and [DECISIONS.md](DECISIONS.md).

## Objectives

- Easy to use: drop a video on the window and it starts.
- Useful figures for each match, each player and each team, with the footage behind them.
- Little input from you, and every guess can be corrected.
- Free to run: everything happens on your own graphics card, with no cloud.

## Architecture

| Part | Built with |
| --- | --- |
| App | Rust, [Tauri 2](https://tauri.app) |
| Interface | React, TypeScript, Vite, three.js |
| Models | ONNX Runtime with DirectML |
| Video | FFmpeg |
| Library | SQLite and Arrow files |

### How it works

In the diagrams, **yellow** boxes are AI models and **blue** ones are what gets saved.

```mermaid
flowchart TD
    V[Video] --> A[Analyse]
    A --> L[(Your computer)]:::saved
    L --> S[Reports and replays]
    S -. your corrections .-> L
    classDef saved fill:#1f6feb,stroke:#0b3d91,color:#fff
```

### From video to figures

```mermaid
flowchart TD
    V[Video] --> B["Find the ball<br/><b>VballNet v4c, VballNet grid,<br/>RAVEL, WASB</b>"]:::model
    V --> P["Find the players<br/><b>RF-DETR</b>"]:::model
    V --> C["Find the court<br/><b>RF-DETR</b> hides people,<br/>then lines are matched"]:::model
    B --> T[(Ball and player tracks<br/>tracks/)]:::saved
    P --> T
    T --> I["Work out who is who<br/><b>small layer learned from each video</b>"]:::model
    I --> ID[(Who is who: identity/<br/>Names and teams: library.db)]:::saved
    T --> R["Find rallies and score<br/><b>rally classifier</b>"]:::model
    C --> R
    R --> F[Figures and report]
    ID --> F
    R --> Q["Technique<br/><b>RTMPose</b>"]:::model
    Q --> F
    classDef model fill:#ffd84d,stroke:#b58900,color:#111
    classDef saved fill:#1f6feb,stroke:#0b3d91,color:#fff
```

### Reconstruction mode

```mermaid
flowchart TD
    V[Video] --> H["Build the hall<br/><b>Depth Anything, UperNet</b>"]:::model
    V --> M["Read 3D bodies<br/><b>RTMW3D</b>"]:::model
    M --> K[Clean up movement<br/>and fill in hidden players]
    T[(Ball and touches)]:::saved --> FL[Fit the ball's flight]
    H --> W[(reconstruction/)]:::saved
    K --> W
    W --> R[3D replay]
    FL --> R
    classDef model fill:#ffd84d,stroke:#b58900,color:#111
    classDef saved fill:#1f6feb,stroke:#0b3d91,color:#fff
```

## Using external models

You don't have to rely on the built-in models. Another tool or AI model can analyse the same video,
and its findings can be imported as a JSON file (`vball-external-2`).

```mermaid
flowchart TD
    V[Video] --> X["<b>External model</b>"]:::model
    X -->|Import JSON| E[(external/)]:::saved
    A[(Built-in analysis)]:::saved --> P{Pick a version}
    E --> P
    P --> R[Reports and replays]
    classDef model fill:#ffd84d,stroke:#b58900,color:#111
    classDef saved fill:#1f6feb,stroke:#0b3d91,color:#fff
```

1. Open a match's *Report* and press *JSON structure* to get the format. Give it, with your video, to
   the model or tool you want to use.
2. Press *Import JSON…* and choose the file it made.
3. Pick it under *Version*. You can use it for the whole match, or choose step by step (court,
   people, ball, rallies, actions), for example the court from one and the ball from another.
   *All* puts every version together, taking the surest record where they differ.

*Export JSON…* writes what the app found in the same format. The app itself sends nothing anywhere;
if you give your video to an online model, it leaves your computer under that service's terms.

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

<details>
<summary><b>A two-minute tour</b></summary>

1. **Add a match.** Drop a video on the window. Analysis starts by itself. Hover over a preview
   to watch highlights, move along its bottom edge to skim the recording, or click to open it.
2. **Check the court if needed.** Detection starts in the background. *Court · Auto* means the
   app is using the result. *Review court* means the fit needs a check. Open either to override it.
   Choose *Near half* or *Far half* and drag the corners or net. The opposite half follows in
   perspective. *All points* lets you adjust individual landmarks. *Reset edits* restores the
   starting court. *Confirm court* applies the new one. If detection fails, use *Mark the court*
   and click both corners of one end, both ends of the centre line and one net top. Scroll to
   reach corners outside the frame. The initial net height is 2.43 m. Adjust it for your match.
3. **Settle the score.** The *Rallies* panel lists every rally. Press *Check doubtful rallies* and
   answer with `1` or `2` for who won, `X` for not a rally. The score follows.
4. **Name the players** (optional). *Teams & names* asks which teams played and who is who. For a
   team you have named before it fills in guesses from height and what each person did; accept them
   with one press. If you name just one team, the preview shows whether it won or lost once
   either side wins three sets. For shorter matches or incomplete recordings, choose *Set result*
   on the preview. Use *…* to change it or select *Auto* to follow the score again.
5. **Read the report.** *Report* opens on the story of the match and six figures, with a tab each
   for attack, receive, set, serve and defence, and players. Each has its graphs and what to
   practise. Click any number or mark to watch what it was counted from. Print it, save it as PDF,
   or export the touches as CSV, Parquet or DataVolley.
6. **Work on technique.** *Technique* on a match, or the tab of that name on a player's page, goes
   through receives, sets, attacks and digs picture by picture, with the player's joints drawn on.
   It says what to work on, shows where a joint should have been, and puts a touch to fix beside a
   good one. It is read from one camera: angles are rough, fingers and wrists aren't seen, and no
   verdict has been checked against a coach's.
7. **Keep and share moments.** `K` keeps the rally on screen; add a comment or draw on it. Save a
   playlist as a video, wide or 9:16, with names and score on it. To set two moments side by side,
   press `C` on one and again on the other.
8. **Across matches.** *Players* lists everyone you have named; each has a page with their skills
   scored out of 100 on a radar chart (a hollow point is from only one or two touches), pros and
   cons against their team, what to practise, their share of the team's work, attack, receive,
   set, serve and defence breakdowns, and each match.
   Open a team for what to work on, where its points went, a suggested serving order (choose who is
   playing and who sets), its figures over a season, its record against each opponent, trends, two
   players side by side, and a one-page game plan against it. With only a match or two, treat the
   order, the scores and the player strengths as things to try.

</details>

<details>
<summary><b>Smoothing and corrections</b></summary>

**Smoother movement.** Under *Version*, tick *Smoothing* to have players glide between the moments
they were seen, and *Predicting* to show those out of sight where they probably are, faded. Both
change only what is drawn.

**Fix what was found.** *Keyframes* on a match lets you put the ball, or a player's box, where it
belongs. Pause, click where the ball is (or drag a player's box), go to a later picture and do it
again: every picture between is filled in, for gaps of up to 10 seconds. Tick *Curved* on the top
of an arc. It does not find rallies or touches again.

Press `?` in the app for every key, and `Ctrl K` to find a match, a player, a team or a command.

</details>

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

## Detection and analysis

<details>
<summary><b>Ball detection</b></summary>

Several models run together, and a position counts when two agree: F1 0.826 with the author's
earlier detector, 0.769 without it, on 1,055 hand-checked frames. A second ball from another court
looks the same to all of them.

</details>

<details>
<summary><b>Players and who is who</b></summary>

RF-DETR finds people. No downloaded model tells them apart: a layer is learned afresh from each
video's colours, positions and movements. The player detector's accuracy is not measured.

</details>

<details>
<summary><b>Court</b></summary>

The app looks for the court by itself and asks you to check it when the fit is doubtful. You can
drag its corners or mark it by hand. See RESULTS.md for how it does on dim, tilted and blocked pictures.

</details>

<details>
<summary><b>Rallies, touches and score</b></summary>

A small classifier trained on hand-marked matches finds rallies; it is weak on side views. No
accuracy figure exists for finding touches or naming the action. Check doubtful rallies to settle the
score.

</details>

<details>
<summary><b>Technique</b></summary>

RTMPose reads the joints of whoever played the ball. From one camera angles are rough, and no
verdict has been checked against a coach's.

</details>

Model licences and figures are in [docs/models.md](docs/models.md).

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

3. Get the models. Some download as they are; the rest are converted. The app keeps them in
   `%LOCALAPPDATA%\org.vball.analytics\models`, beside the library. Make that folder and copy
   `models/manifest.toml` into it first, or they are written to the repository's `models` folder.
   *Settings* shows which have been downloaded and can check the files.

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
