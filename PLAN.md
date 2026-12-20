# Plan

## Milestones

| Milestone | Status |
| --- | --- |
| 0. Model test | Done. You chose the four small ball models |
| 1. Working skeleton | Done |
| 2. Court and people | **Built. Waiting for you to check names on a match** |
| 3. Rallies and score | **Built. Its test needs you: review three matches** |
| 4. Height and speed | **Partly built. Ball heights and speeds checked in simulation only** |
| 5. Performance | **Built. Figures checked on a made-up set, not on one you scored** |
| 6. Seasons and scouting | **Built. "Under 20 seconds of your time" needs a real second match** |
| 7. Tune and release | **Partly built. Speed target missed; nothing published; no new user has tried it** |

## This computer (measured 16 December 2026)

RTX 5090 (32 GB, driver 621.14), Ryzen 7 9800X3D, 61.6 GB RAM, Windows 11 Home,
615 GB free. Faster than the RTX 4070 class the speed targets assume, so meeting
them here says little about a 4070.

## Footage on this computer

There is no `./footage` folder. The footage is in a folder outside the repository
and is used in place (see `data/clips.toml`, not committed).

The hall grouping below is from looking at frames and needs confirming.

| Hall | Videos | View | Recorded |
| --- | --- | --- | --- |
| H1, black roof trusses | Games 2, 3, 4 | Behind end line, about head height | 26 Aug |
| H2, grey walls and mezzanine | Games 5, 6, 7 | Behind end line, low | 31 Aug, 2 Sep |
| H3, wood panels | Games 1, PXL_20260720_082428206 | Raised, along the net from the side | 20 Jul |
| H4, blue curtain | Games 8, PXL_20260916_082017326 | Raised, along the net from the side | 2 and 16 Sep |

Missing, against the brief:

- **The specified camera view.** No video is raised, behind the end line, with the
  whole court and net in view.
- **Rosters and final scores.** Needed from milestone 3, and for names in milestone 2.
- **Hand-checked labels.** None exist. The 1,279 ball labels in the earlier
  project were produced by its own detector (`pseudo_label_own_footage`), so
  they cannot measure accuracy.

## Three biggest risks

1. **Camera position.** End-line videos lose the near court and view play through
   players and net. Side videos give poor depth across the court. Court fit,
   tracking (milestone 2) and height (milestone 4) all suffer. Fix: record from a
   raised position behind the end line with the whole court in view. One such
   recording per hall would change what is achievable.
2. **The footage is social play.** Few shirts have readable numbers, there are no
   rosters or scores, neighbouring courts are in frame, and rotation may not
   follow the rules. The 97% name and 98% score targets assume organised matches.
3. **Ball models transfer badly and there is no ground truth.** Published weights
   were trained on broadcast, beach or other gyms. Until about 1,000 frames are
   hand-checked, no model here has a known accuracy.

## Changes I would make to the brief

| Change | Why |
| --- | --- |
| Treat published ball weights as Research pack only | WASB volleyball weights come from a broadcast dataset with no stated data licence. VballNet and RAVEL are MIT, but their training data is not described. None is "cleared for any use", so the Open pack needs a ball model trained on your own cleared footage |
| Name DA3-BASE for the lens cross-check | DA3 Large and Giant weights are CC BY-NC. Base is Apache 2.0 |
| Decode through the `ffmpeg` program in milestone 0 | `ez-ffmpeg` and `rsmpeg` need FFmpeg development libraries and libclang. Revisit in milestone 1, where seeking matters |
| Call ONNX Runtime directly for detection in milestone 0 | One code path for every model. Revisit `ultralytics-inference` in milestone 1 for pose and tracking |
| Fit the court from confirmed points first | Automatic line fitting belongs to milestone 2. Milestone 0 solves the camera from points you confirm |

## Library and licence check

Full notes: [docs/checks.md](docs/checks.md). What changed or needs care:

- `usls` on crates.io pins `ort` rc.11, not rc.15, so it cannot share a process with the rest.
- RF-DETR Atto, Femto and Pico are also under the Roboflow (PML) licence, not only XL and 2XL. Large is Apache 2.0.
- FOOTPASS shows Apache 2.0 for the repository but its README says baselines are CC BY-NC. Treat as non-commercial.
- SportsMOT and MultiSports are CC BY-NC 4.0, VolliQ is CC BY-NC-SA 4.0. Research pack only.
- arXiv 2606.28389 drops detections only one model made; it does not flag them.
- arXiv 2606.13033 uses SAM 3, not SAM 3.1.
- Volley3D is real, with no released code. It reports 0.27 m 3D error with hand-anchored flights against 1.56 m for its baseline, on multi-camera VolliQ data.
- SAM 3.1 does not document Windows support. Unverified.

## Milestone 0

Done when `RESULTS.md` ranks the models on about 1,000 hand-checked ball frames
from three venues, and you have chosen.

| Step | Status |
| --- | --- |
| Rust workspace: `core`, `media`, `vision`, `geometry`, `cli` | Done, 25 tests pass |
| Read video through FFmpeg with real timestamps | Done. HDR is refused, not converted |
| Ball models: VballNet V4c and GridV3, RAVEL-VB-013, WASB, the earlier detector | Done |
| Player models: YOLO26-L, RF-DETR Large | Done |
| Check each Rust port against the reference Python | Done, see `RESULTS.md` |
| Solve the court camera from confirmed points | Done. Game 4 confirmed; 16 Sep has unconfirmed points; three videos have none |
| Sample 1,056 frames in 32 runs, four halls, from matches the earlier detector never saw | Done. It had seen three of the halls |
| Keyboard labelling screen, pre-filled where models agree | Done, 821 of 1,056 had a suggestion |
| You correct the labels, then `vball score` | Done: 1,055 frames scored, see `RESULTS.md` |

BlurBall has table tennis weights only, so it waits for labels to train on.

Not started, and not needed for this milestone: automatic builds on every change, the Open
model pack, and the desktop app.

You chose the recommended setup.

## Milestone 1

Done when you can scrub smoothly while analysis runs, killing the analyser loses nothing, and
speed is measured. Evidence is in `RESULTS.md`.

| Step | Status |
| --- | --- |
| `core`, `media`, `vision`, `store`, `analyser`, `cli`, `app`, `ui` | Done |
| Import a video or a folder; HDR refused with a reason | Done. File pickers and drag and drop not tested by a person |
| Analysis as a separate program that saves as it goes and resumes | Done |
| Pause, resume, cancel, remove | Done |
| Playback with ball, trail and people; step, speed, keyboard | Done |
| Scrubbing while analysis runs; killing the analyser | Tested |
| Speed against the brief's targets | Measured. The two-hour target is not realistic until dead time is skipped |

Left for later: the Activity screen is the job list on the library screen; lower priority on
battery; downloading models from the app; a test of the whole pipeline against locked results;
automatic builds and macOS and Linux (they need the repository published); the high-contrast
theme.

## Milestone 2

Done when players keep the right names through a full set the models have not seen. **That is not
proven yet**: the only unseen match was checked by eye by Claude, not by you (see `RESULTS.md`).

The plan changed at your request. It no longer depends on numbered shirts, rosters or scores:
people are told apart by what they wear, where they stand and how they move, anew for each video.
You place the court; everything else is guessed, and naming people is optional.

| Step | Status |
| --- | --- |
| Court confirmation in the app, offered again for the same camera | Done |
| Five clicks place the court; the rest is predicted | Done |
| The court is looked for automatically and proposed for checking | Built; 23 to 205 px out on eight development videos, so you still confirm it (`RESULTS.md`) |
| Tracking that stops rather than guesses when people cross | Done |
| Telling people apart with a layer learned from each video, no names needed | Done |
| Never one person in two places, no jumps across the court | Done, checked on two matches |
| Spectators and neighbouring courts left out; no fixed number of players | Done |
| Teams from who shares a side of the net | Done |
| Optional names, "not playing", and joining two entries by giving one name | Done |

Left for later:

- **Names carried from one video to the next.** Clothes can change between videos, so this would be
  a suggestion for you to accept.
- **Shirt numbers and rosters**, when you have matches that use them.
- **Deleting a player**, with their appearance data. Clearing a name forgets the name only.
  Removing a video deletes everything about it.
- **People right by the camera**, cut off by the frame, who can end up in an extra entry.
- **Far-side players in matching kit**, the weakest case measured. A raised camera is the likely
  remedy; untested.
- **A score on a second match.** Needs you to name sightings, or to check the app's entries.

On 17 December you asked me to carry on through the remaining milestones without stopping for
input. Choices I would otherwise have asked about are marked **for you** in `DECISIONS.md`.

## Milestone 3

Done when, after your review, set scores are right for three unseen matches, and that review takes
under 15 minutes a match. **Neither can be checked without you**, and no final scores are recorded
for any of the footage.

| Step | Status |
| --- | --- |
| Rallies found, warm-up and breaks left out | Done. Good in the halls it learned from, weak on side views (`RESULTS.md`) |
| One match ball chosen among several | Done. Better on four of five videos, worse on the 16 September one |
| Touches, who made them, and actions | Built. Right end of the court on 42 of 46 touches of a match never used; nothing else about them is measured |
| Serve, score, sets and rotation from who served next | Built. Serving end right on 34 of 36 rallies of the match never used |
| Review screen, by keyboard, with undo | Done |
| Corrections kept through working it out again | Done |

Left for later: quality grades for touches; libero, substitutions and time-outs; the rotation of
named players.

## Milestone 4

Done when nine in ten true heights fall inside the stated range. **Shown on simulated flights
only**: nothing in the footage has a measured height.

| Step | Status |
| --- | --- |
| Ball flights fitted to one camera, with likely ranges | Done. About 6 touches in 10 get one; the rest show nothing |
| Speed, contact height and height over the net beside each touch | Done |
| 3D replay of a rally | Done. Players are posts, not poses |
| 3D body poses (SAM 3D Body) | **Not done.** Needs you to accept Meta's licence |
| Two-camera check | **Not done.** Needs a recording from you |

## Milestone 5

Done when every figure matches a set scored by hand and every mark opens its clips. A six-rally
set written out by hand matches the team figures; **no full set from your footage has been scored
by hand**, and only you can do that.

| Step | Status |
| --- | --- |
| Figures for teams and players, each with its moments | Done |
| Report: story of the match, graphs, report cards, written findings | Done. Every mark opens its clips |
| Jumps counted | Done. 16 of 18 looked at were jumps; heights unchecked |
| CSV, Parquet, DataVolley and PDF | Done. The R `datavolley` check has not been run |
| Playback layers: names, ball, trail, zones, actions, score, court map, 3D | Done. 3D shows the ball and posts, not bodies |

## Milestone 6

Done when a known team's next match needs under 20 seconds of your time. **Not checked**: no
footage has two matches of one team with players you have named.

| Step | Status |
| --- | --- |
| Teams and rosters, typed, pasted or imported | Done |
| Names suggested in a new video | Built. Accuracy not measured |
| Figures over matches, trends, comparing players, one-page game plan | Done |
| Kept moments, playlists, comments, drawings | Done |
| Highlight videos, wide or tall, with names, score and ball | Done |
| Under-18 teams: faces blurred in exported video | Done, checked by eye on one clip. Watch before sharing |
| Delete a player, back up and restore the library | Done |
| Two moments side by side | Done |

## Milestone 7

Done when speed targets are met or explained, and a new user installs it and analyses a match
without help.

| Step | Status |
| --- | --- |
| Training on your corrections | Rally finder only, by command. No corrections exist yet, so no effect measured |
| Speed | Measured and explained (`RESULTS.md`). The two-hour target is missed |
| Installer | Windows only, unsigned. Without models, FFmpeg or the Visual C++ runtime, so **a new user can't yet analyse a match without help** |
| Help, shortcuts, command palette, themes | Done |
| Model cards, contributor guide | Done |
| Automatic checks on three systems | Written, never run: that needs the repository published |

## Not built, of what the brief asks

| Missing | Why, or what it needs |
| --- | --- |
| Blocks split into solo, shared and slowed | Needs blockers told apart at the net, which the touches don't do |
| Set height and time to attack | The flights are there; not turned into figures |
| Technique from a 3D body model | Meta's licence, for you to accept |
| A player's rolling form against their position's average | Needs positions on the roster and several named matches |
| Joining the parts of one match into one | Parts stay separate videos, added up by team and season |
| An Activity screen of its own | The library list shows the jobs |
| Downloading models from the app | Somewhere to host the two converted ones |
| Plug-in interface beyond the model manifest | Nothing has needed it yet |
| Cloud check, local language model | For you to decide (`DECISIONS.md`) |
| macOS and Linux | Untried. Need those machines, or the automatic builds |
| Accessibility audit to WCAG 2.2 AA | Not done |
