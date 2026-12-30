<p align="center"><img src="docs/logo.png" width="320" alt="Volleyball Analytics logo" /></p>

<h1 align="center">Volleyball Analytics</h1>

Volleyball Analytics turns a match video into a score, a list of rallies and player and team
statistics. Click a number in Metrics to watch the plays behind it. This free Windows
desktop app analyses footage on your computer and can also read results from other tools.

[Windows setup](#getting-started) · [First match](#your-first-match) · [How it works](#how-it-works) · [Reading the graphs](#reading-metrics) · [3D replay](#reconstruction-mode) · [JSON import](#using-external-models)

## Demo

| Ball tracking | Players and names |
| :---: | :---: |
| ![The ball tracked across the court](docs/assets/demo-ball.gif) | ![Player boxes with names over the footage](docs/assets/demo-players.gif) |
| **Actions** | **Rallies and score** |
| ![Touches labelled as the rally unfolds](docs/assets/demo-actions.gif) | ![The score changing between rallies](docs/assets/demo-score.gif) |

**Work in progress.** A second ball on a neighbouring court can throw off tracking. A missed
serve can change who gets the previous point. Check the footage before drawing conclusions
about a player. See [what's been measured](RESULTS.md) and [what's still in progress](PLAN.md).

## Your first match

1. Drop a video onto **Matches** or choose **Add videos**. Analysis starts automatically.
   Use a steady shot with the whole court and net in view. Convert HDR recordings to SDR first.
2. Open the match. If **Version** is highlighted, open it and choose **Review court** or
   **Mark the court** under **Court**. Adjust the points on the visible half until the lines
   match the footage, then select **Confirm court**. **Check court · Auto** in the same place
   fixes an automatic fit.
3. In **Rallies**, use the review button to check the points marked `?`.
   Press `1` or `2` to pick the winner, or `Enter` to accept the suggestion.
4. Name the teams and players under **Teams**, beside the video. Use **Actions** to find a particular skill or
   **Metrics** to see what decided the match.

> **No rallies or Metrics button?** Check the court and **Settings → Models**. Automatic rally
> detection needs [a separately trained rally finder](#automatic-rally-detection). You can also
> [import rally times and winners](#using-external-models) for the same video.

| Check the court | Review the score | Name the players |
| :---: | :---: | :---: |
| ![Adjusting court landmarks](docs/assets/court-calibration.gif) | ![Reviewing rally winners](docs/assets/scoring.gif) | ![Assigning player names](docs/assets/player-naming.gif) |

## How it works

The slow part is finding the ball and players in the video. The app saves their positions with
timestamps as **tracks**. Once you have tracks, you can correct a rally and update the report
without running the detectors again.

```mermaid
flowchart TB
    accTitle: From match footage to a report
    accDescr: Saved tracks and court lines give the rallies, touches and score. Review the clips and correct the match to update the report.
    video([Match video]) --> tracks[("Ball and player<br/>tracks")]
    video --> court["Court lines and<br/>camera angle"]
    tracks --> game["Rallies, touches and score"]
    court --> game
    game --> report(["Report and clips"])
    report -.->|Correct a rally| game
    classDef input fill:#def4fa,stroke:#16829d,color:#103848
    classDef result fill:#07566d,stroke:#1387a3,color:#fff
    class video,tracks,court,game input
    class report result
```

- **Tracking** starts with FFmpeg decoding the video. Four models look for the ball. A position
  counts when at least two agree. RF-DETR looks for people up to 12 times a second.
- **Court calibration** turns positions in the picture into distances on the court. Movement,
  clothing colours and height help the app tell players apart and group them into teams.
- **The rally finder** separates play from breaks. It watches the players and the ball, and listens for
  this match's referee: the whistle that keeps time with the rallies, not the one on the next court. Without a
  usable whistle it goes by the picture and by how long rallies and waits last in that match, a little less
  accurately. Warm-up, long breaks and time after the match are
  left out of the score and listed in **Rallies**. If one is wrong, choose **Count them** there, or
  **Match starts here** or **Match ends here** in a rally's **Details**. To identify touches, the app looks for changes
  in the ball's path and checks who could reach it. RTMPose reads how that player moved around the
  time of contact, for the technique advice in **Metrics** and on each player's page.
- **Scoring** uses the next serve as a clue. If Team 2 receives and then serves, it probably
  won the point. Check the last rally of each set, where that clue is missing.

## Reading Metrics

**How often did we win when the other team served?** In **Metrics → Highlights**, look for **Side-out**.

In the [four-rally example](#example-rally-file) below, Team 1 received in rallies 1, 2 and 4.
It won rallies 2 and 4, so its side-out rate is **67%**. Click **67%** to replay the two wins,
or **2/3** beside it to watch all three. If the wrong team got a point, change **Won** in
**Rallies** and check the updated figure.

![Match report with team comparisons and graphs](docs/assets/report.gif)

| Graph | How to read it | What to click |
| --- | --- | --- |
| **Chance of winning the set** | The line estimates Team 1's chances after each rally, using the score and who serves next, as if the teams were equally good. Dots mark the three biggest swings. | Click a dot to replay a turning point. |
| **How the points were won** | Each team's points, by what ended the rally: earned, or given away by the other side. | Click a count to watch those points. |
| **Who stood out** | Players in order of points added: how much their touches changed their team's chance of winning each rally. | Click a name for that player's full breakdown, or a number to watch it. |

**Metrics → Insights** goes through the match play by play. It shows the receive, set and attack on the
video and in 3D, next to a better play worked out from the same ball and fitted to each
player's own height, reach, jump, speed and hitting hand. Heights and reaches on the team's roster make it surer.
Each touch starts with the one thing to work on first, then everything checked in the order it happened, beside
what the better play would have changed.

Where a graph offers **Numbers**, open it to see the underlying values.

Above the rallies on the timeline, each set is in the colour of the team that won it, with its score.
A dashed outline is a set still being played when the recording ended.

**Auto play**, in **Rallies** and **Actions**, plays everything the list is showing, one after another, and skips
the rest. It is on to start with. Going to a part of the video that isn't listed turns it off, and the video plays on
from there.

During playback, press `M` for the court map or `D` for the 3D ball path. The ball and its trail are
drawn during rallies only. A dashed ball fills a short gap between sightings. A faded player shows an
estimated position while they're out of view.

![Court map and 3D ball path over the match video](docs/assets/overlay-map-3d.gif)

Press **+** beside a rally or an action to put it in a playlist, or **Add all** for everything the
list is showing. A playlist can mix moments from different matches. The **Export** tab makes a video
of a playlist, a set, the rallies or the whole match, with a choice of shape, size, quality and what
is drawn on it.

<details>
<summary><b>Make one match of several videos</b></summary>

If the camera was stopped during a match, press **Group videos** on **Matches**, pick its videos and
choose **Put in order**. They become one match:

- **Played as one video.** Each runs on into the next, on one timeline with one clock. The rallies,
  actions, playlists and exports cover all of them.
- **Counted as one match.** There is one score and one set of statistics, and teams and players have
  it as one match in their seasons.

They start in the order they were filmed. Drag them or use the arrows to change it. Between two videos,
say whether a new set starts or the score carries on. The app matches the teams from one video to
the next by name, or by the colour of their kit. Where it isn't sure it asks, and **Swap teams** puts
the points the other way round.

The match has one card, split into a numbered picture for each video. Its Play button starts the match
from the beginning, and pressing a picture opens it at that video. **Order and sets** in its menu
opens the same screen again, and **Ungroup** makes each video a match of its own. The video files
and their analysis are never changed.

Players are named video by video, as each video numbers people for itself. The same name on
the same team is one player for the whole match.

</details>

<details>
<summary><b>Browse matches, players and teams across a season</b></summary>

Use **Matches** to reopen a recording, **Players** to follow a player's form and **Teams**
to manage rosters and compare performances across matches.

Someone on several teams under the same name is one player, with their matches for all of them
added up. Choose a team under **Playing for**, beside the tabs of their page, to see it alone. Give two
people who share a name different ones, such as "Angus B". Their **Matches** tab groups the matches by
team: press a heading to sort by it, **Group by** to group them another way, and a match's name to open it.

**Settings → Units and formats** has metric or imperial measurements, speeds in km/h, m/s or mph, and how
dates and times are written. Exported files stay in metres.

| Matches | Players | Teams |
| :---: | :---: | :---: |
| ![Match library](docs/assets/library.gif) | ![Player profiles](docs/assets/players.gif) | ![Team reports](docs/assets/teams.gif) |

</details>

## Reconstruction mode

With the court marked, open **Reconstruction** on a rally to see the play from another angle.
It is laid out like the match screen: ways of looking along the top, rallies, actions, players and
bodies at the side, and the playing controls below. Press `?` for its keys.
The demo shows the original footage on the left and the same moment in 3D on the right.

![Footage beside a 3D reconstruction of the same rally](docs/assets/recon-video.gif)

To reconstruct one player directly from the recording, open **Bodies → Build a player from
footage**, choose a tracked player and select **Inspect player up close** once the scan finishes.
The app searches their track across the whole recording, including breaks. It picks up to
160 clear frames spread over the time the player appears. Silhouettes and joint positions
give the body its shape. The video supplies the colours and clothing details.

The replay uses 2× upscaling with mild sharpening for player textures. Upscaling
leaves the recording, tracking data and court measurements unchanged.

The hall is redrawn rather than copied from the picture. Its shape, its colours and the
direction of its floorboards come from the footage. The floor carries only a volleyball
court, so other sports' lines are gone, and so are doors, windows and anything left
standing about. The roof is a plain one, as it is hardly ever in shot.

The player builder aligns frontal views using the eyes and estimates the jaw and
crown from multiple frames. With the optional GFPGAN model installed, it also
averages restored views for a more detailed face. Restoration can invent features
and expressions. Without that model the builder combines the original pixels.
Both paths work locally and need no reference photo.

The same player model follows the motion of each rally until you close the replay.
Other players keep their avatars. Unnamed players need a match identity first.
Depth, finger shapes and hidden surfaces are estimates. A distant camera may capture
too few pixels to show facial features clearly.

```mermaid
flowchart LR
    accTitle: What the 3D replay uses
    accDescr: The hall and selected player's appearance come from the full video. Poses and ball movement follow the current rally.
    hall["Build the hall<br/>Once per video"] --> replay([3D replay])
    player["Build selected player<br/>Across the full match"] --> replay
    poses["Estimate poses<br/>Once per rally"] --> replay
    path["Fit the ball path<br/>Each time it loads"] --> replay
    classDef input fill:#def4fa,stroke:#16829d,color:#103848
    classDef result fill:#07566d,stroke:#1387a3,color:#fff
    class hall,player,poses,path input
    class replay result
```

UperNet helps measure the hall from the footage. RTMW3D estimates each player's pose. The app fills gaps when players are hidden and fits the ball's flight between
touches. Check close calls against the original footage, especially around the net.

| Sideline | End line | Above |
| :---: | :---: | :---: |
| ![Sideline view](docs/assets/recon-sideline.gif) | ![End-line view](docs/assets/recon-endline.gif) | ![Overhead view](docs/assets/recon-above.gif) |

<details>
<summary><b>First person and free look</b></summary>

In **First person**, choose a player and turn on **Eyes on the ball** to follow the ball from
their viewpoint. The inset marks that player in the original footage.

![First-person replay with the selected player marked in the footage](docs/assets/recon-firstperson.gif)

In **Free look**, drag to turn. Click the view, then use `W` `A` `S` `D` to move, `Space` to go
up and `Ctrl` to go down. Hold `Shift` to go faster. Scroll to move forwards or backwards.

![Moving freely around the reconstructed court](docs/assets/recon-freelook.gif)

</details>

## Using external models

I wanted to keep analysis local, but the detectors struggled when other courts were in shot.
I added JSON import so I could try another model on the same match and keep the parts it got
right. My preference is **Astra 6.3 on Extra High**. The app makes no model API calls.

1. Give the other tool the same video and the [JSON format](crates/analyser/src/external_structure.json).
   You can copy the format from **Version → JSON structure**. Ask for `vball-external-2` JSON
   with times in milliseconds from the start of the recording.
2. In the match, open **Version → Import JSON**. Importing adds a version. Your current selection
   stays in place until you choose the file.
3. Pick the file under **Set all steps to**, or use individual columns to mix sources. For example,
   if the local tracking looks right but the score is off, change only **Rallies and score**.

```mermaid
flowchart TB
    accTitle: Using imported scores with local tracking
    accDescr: In this example, the local analysis supplies the court, people, ball and actions. The imported file supplies rallies and score. The report reads both.
    local["Local analysis"] --> keep["Court, people,<br/>ball and actions"]
    file["Imported JSON"] --> pick["Rallies<br/>and score"]
    keep --> report(["One match report"])
    pick --> report
    classDef input fill:#def4fa,stroke:#16829d,color:#103848
    classDef imported fill:#fff1cd,stroke:#b47a16,color:#573705
    classDef result fill:#07566d,stroke:#1387a3,color:#fff
    class local,keep input
    class file,pick imported
    class report result
```

- **Favour high confidence** combines versions automatically. For the ball, it keeps local
  sightings and fills gaps from imports. Changing the ball source alone won't recalculate touches.
- **Custom** keeps edits separate from the version you started with.
- **Reanalyse**, under Local optimised flow, runs the local analysis again from the start. Names,
  corrections, the court and imports are kept.
- **Version → Export JSON** saves the current selection and edits. Highlight videos still use
  the local analysis for overlays.

### Example rally file

Save these four fictional rallies as `example.vball-external-2.json`. On a test video at least
51 seconds long, import the file and select it under **Rallies and score** to reproduce the
[side-out calculation](#reading-metrics). For your own match, change the times, serving team
(`served`) and winner (`won`). Each rally includes `from_ms` and ends just before `to_ms`.

```json
{
  "format": "vball-external-2",
  "rallies": [
    { "from_ms":  2000, "to_ms":  9000, "served": 2, "won": 2 },
    { "from_ms": 15000, "to_ms": 22000, "served": 2, "won": 1 },
    { "from_ms": 28000, "to_ms": 36000, "served": 1, "won": 2 },
    { "from_ms": 43000, "to_ms": 51000, "served": 2, "won": 1 }
  ]
}
```

## Getting started

### Windows setup

Build from source with [Rust](https://rustup.rs), the Visual Studio C++ build tools,
[Node.js](https://nodejs.org) 22, Git and [FFmpeg](https://ffmpeg.org). Make sure `ffmpeg`,
`ffprobe` and `curl` are on `PATH`. You also need Python 3.12 to convert two model files.

Run the commands below in PowerShell from the repository root.

#### 1. Build the interface, app and analyser

```powershell
npm ci --prefix ui
npm run build --prefix ui
cargo build --release
```

#### 2. Prepare the local models

The Windows app uses DirectML by default. The Python script converts WASB and RF-DETR.
The `vball models` command downloads files with URLs in the [manifest](models/manifest.toml)
and checks their hashes.

```powershell
py -3.12 -m venv training\.venv
.\training\.venv\Scripts\python.exe -m pip install torch==2.11.0 torchvision==0.26.0 --index-url https://download.pytorch.org/whl/cu128
.\training\.venv\Scripts\python.exe -m pip install -r training\requirements.txt
.\training\.venv\Scripts\python.exe training\export.py wasb rfdetr
.\target\release\vball.exe models
```

The command checks the **whole** manifest. If you see `model(s) not ready`, check which
features use the missing files. You can start tracking with just the five models in the first row.

| Feature | Required files or models |
| --- | --- |
| Ball and player tracking | `vballnet-v4c`, `vballnet-gridv3`, `ravel-vb-013`, `wasb` and `rfdetr-large` |
| Automatic rally detection | [`rally.json`](#automatic-rally-detection), supplied or trained separately |
| Technique | Extract `end2end.onnx` from the archive listed under `rtmpose-l-halpe26` in the manifest. Save it as `rtmpose_l_halpe26_384x288.onnx` in the models folder. |
| Reconstruction | UperNet and RTMW3D, all downloaded by `vball models` |
| Realistic player movement (optional, needs a graphics card) | Make an environment from [`training/requirements-gem-x.txt`](training/requirements-gem-x.txt) and run `training\export.py gem-x` in it. It downloads 7 GB and makes three files, 3.7 GB in all. Without them, players move more simply. |
| Optional face restoration | Run `.\training\.venv\Scripts\python.exe training\export.py gfpgan` to create `gfpgan_v1.4.onnx`. |
| Guessing who players are (optional) | `yunet-2023mar` and `sface-2021dec`, downloaded by `vball models`, and `osnet_ain_x1_0.onnx`, made by `training\export.py osnet`. All three are needed. |
| Detector comparisons only | The app can run without `previous-yolo26x` and `yolo26l`. |

The CLI and conversion script use `models\` in the repository unless
`%LOCALAPPDATA%\org.vball.analytics\library\models` already has a `manifest.toml`. If a file you converted
has a different checksum, verify its source and conversion settings before updating its hash in
your local manifest.

#### 3. Launch the app

```powershell
.\target\release\vball-app.exe
```

Check that nothing is missing under **Settings → Models**, then [add your first match](#your-first-match).
In one [measured run](RESULTS.md#whole-video-analysis), an RTX 5090 processed 14 min 23 s of
1080p60 footage in 4 min 22 s.

### Automatic rally detection

The [rally finder](docs/models.md#the-rally-finder) reads
`%LOCALAPPDATA%\org.vball.analytics\library\models\rally.json`. This file is separate from the ONNX models
and is absent from the repository and installer. Without it, tracking still works. Use
[JSON import](#using-external-models) to supply rallies or train a finder from labelled footage.

<details>
<summary><b>Train a rally finder on your own match</b></summary>

1. Add a training video in the app, let tracking finish and confirm its court.
2. Copy [`data/videos.example.toml`](data/videos.example.toml) to `data/videos.toml`. Set `path`
   to that same video, set `runs = 0` for training and point `rallies` to your label file.
   Keep test footage separate.
3. Label each rally in **seconds** using the training format, for example
   `{"rallies":[{"start_time_s":2,"end_time_s":9},{"start_time_s":15,"end_time_s":22}]}`.
   The JSON import format above uses milliseconds.
4. Train with the video's `id` from the TOML file. The default output replaces any existing
   `rally.json`, so keep a copy first.

```powershell
$library = "$env:LOCALAPPDATA\org.vball.analytics\library"
.\target\release\vball.exe train-rallies hall1-match1 --library $library
```

Once you have reviewed matches, `train-rallies --corrected --library $library` learns from
the corrections in that library. It treats rallies you left unchanged as correct. With
`--truth <file>` it learns from hand-marked matches, corrected ones, and those whose whistle was found.

</details>

<details>
<summary><b>Build a Windows installer</b></summary>

After the release build above, run this from the repository root.

```powershell
Set-Location app
npx --prefix ../ui tauri build --bundles nsis --config tauri.bundle.conf.json
Set-Location ..
```

The unsigned installer bundles the app, analyser, DirectML and model manifest. The target
computer still needs FFmpeg, the model files and the Microsoft Visual C++ runtime. Windows
may warn about the unsigned installer.

</details>

## Privacy

- The app needs no account and collects no usage data. Local analysis keeps your video on your
  computer. If you choose an external service, you decide what to send it outside the app.
- The library lives in `%LOCALAPPDATA%\org.vball.analytics\library`. Allow about 4 GB per hour
  of 1080p60 footage for tracks and playback copies. **Settings** can back up and restore the
  library. Keep your original videos separately. The models are in the library's `models` folder.
  Backups omit videos, playback copies and models.
- To guess names in later matches, the app **measures players' faces**, bodies and clothes. It
  keeps numbers, not pictures, in the library's `faces` folder on this computer. Nothing is
  uploaded, and backups leave them out. Only teams you have named, or whose colours the app
  knows, are measured. Ignoring a team deletes its measurements.
- **Delete** on a team's **Roster** tab removes the player's name, roster entry, colour summaries
  and measurements. Removing a video deletes its analysis and measurements. Earlier backups keep
  their contents.
- Mark a team **under 18** and its players' faces are never measured, and any face measurements it had are
  deleted. It also blurs the heads of detected people in exported videos. The detector can miss
  people. **Watch each export before sharing it.**

## Architecture

The desktop window starts a separate Rust analyser. It saves each segment as it finishes, so
an interrupted job can resume from the last saved segment. The window reads the same local
library for playback, corrections and reports.

### Layout

| Code | Responsibility |
| --- | --- |
| [`app`](app) and [`ui`](ui) | Tauri 2 desktop window, React, TypeScript, Vite and three.js |
| [`crates/analyser`](crates/analyser) | Runs the pipeline, combines versions and builds [3D replays](crates/analyser/src/reconstruct) |
| [`media`](crates/media) and [`vision`](crates/vision) | FFmpeg decoding and ONNX Runtime inference |
| [`core`](crates/core) and [`geometry`](crates/geometry) | Court landmarks, detection scoring, clip sampling and camera calibration |
| [`identity`](crates/identity) and [`events`](crates/events) | Player tracking, teams, rallies, touches, score and ball flights |
| [`stats`](crates/stats) and [`store`](crates/store) | Reports and exports, SQLite library and Arrow track files |
| [`cli`](crates/cli) and [`training`](training) | Command-line tools, labelling, model conversion and checks |

<details>
<summary><b>Command-line examples</b></summary>

The CLI defaults to `data/library`. Use `--library` to choose another library.
`analyse` takes a video path. For `match` and `stats`, copy the [example video list](data/videos.example.toml)
to `data/videos.toml` and set the path to the same file. These commands take the video's ID
and need a confirmed court.

```powershell
$vball = ".\target\release\vball.exe"
& $vball --help
& $vball analyse "D:\footage\match1.mp4"
& $vball match hall1-match1
& $vball stats hall1-match1
& $vball import-json hall1-match1 example.vball-external-2.json --check
& $vball versions hall1-match1
```

The `--check` flag validates the JSON without saving it. For a match with touches, add
`--export data\reports` to `stats` to write CSV, Parquet and DataVolley files.

| Task | Commands |
| --- | --- |
| Review a match | `identify`, `match`, `stats`, `technique` |
| Check detections and rallies against labels | `check`, `rallies` |
| Compare models on labelled clips | `sample`, `run --device directml`, `frames`, `label`, `score` |
| Test court fitting | `court`, `court-auto`, `court-stress` |

`label` opens a local server at `http://127.0.0.1:8765/`. The labelling page saves each key
press. Use `/court` for court points. `score` updates [RESULTS.md](RESULTS.md).

</details>

After building the interface, run `cargo test --release`. See [Contributing](CONTRIBUTING.md)
for the window tests and [Design decisions](DECISIONS.md) for the reasoning behind the pipeline.

## Licence

[AGPL-3.0](LICENSE). Each model has its own terms in the [manifest](models/manifest.toml) and
[model cards](docs/models.md). The demos use the author's footage with stand-in names.
Generative AI was used in development.
