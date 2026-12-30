# Decisions

Dated 16 December 2026, and 17 December from milestone 3. Those marked **for you** change accuracy, licences or privacy.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Footage location | Used in place, listed in `data/videos.toml` | Copying into `./footage` | Over 80 GB, and one copy is one thing to keep private |
| Test footage **(for you)** | Games 1, 4, 5, 6 and the 16 September video are test-only | Choosing at random | The earlier detector learned from Games 2 and 3 and two other recordings; these five it never saw |
| What to label | 8 runs of 33 frames in each of 4 halls, during rallies, every second frame at 60 fps | Scattered single frames | Runs let you step to neighbouring frames, and cover 32 different rallies |
| Rally times for sampling | The earlier project's rally labels | Picking where models see a ball | Picking by detection would favour the models |
| Scoring | A detection in the wrong place counts against precision and recall | TrackNet's counting, where it only lowers precision | The ball was missed. Figures here may read lower than published ones |
| Thresholds | Each author's default | Tuning on the labelled frames | Those frames are the test set |
| Label suggestions | Shown only where two models agree | Any model's best guess | A single model offered a ceiling lamp on the first frame. A bias towards agreeing models remains |
| Pre-filling labels | Model agreement | SAM 3.1 | SAM 3.1 needs you to accept its licence and documents no Windows support |
| Reading video | The `ffmpeg` program | `ez-ffmpeg`, `rsmpeg` | Both need FFmpeg development libraries and libclang. Revisit in milestone 1 |
| Running models | `ort` directly | `ultralytics-inference`, `usls` | One path for every model; `usls` pins an older `ort`. Revisit for pose and tracking |
| CUDA libraries **(for you)** | NVIDIA's CUDA 13 packages, installed in the training environment (milestone 0; the app now uses DirectML) | A system CUDA install | No installer needed. The app must not depend on Python, so milestone 1 needs its own way to find or fetch them |
| Telemetry | ONNX Runtime telemetry turned off | The default, which is on | No usage tracking |
| Labelling screen | A local web page served by the command-line tool | A Tauri screen | The app starts at milestone 1 |
| Court solving | Full camera from confirmed points, many starting guesses, one lens term from 8 points | Floor homography; fixed focal length | A floor map gives no height. A fixed focal length is why the earlier calibration missed by 128 px on 4K |
| Court rejection | No confirming if the floor alone puts the net over 40 px away, the fit misses by over 15 px, or there is no net point | Warning only | The brief asks for wrong fits to be rejected. Both limits are first guesses, at 1920 wide |
| Left and right | Tried both ways round, the better fit kept | Asking which is which | From the side, "left" is easy to get backwards |
| Player detectors | YOLO26-L at 1280x736, RF-DETR Large at its native 704 | Smaller sizes | Far players are small |
| BlurBall | Not run | Running table tennis weights | No volleyball weights exist; it needs your labels to train on |
| Model packs **(for you)** | Everything is Research pack | Calling MIT weights "open" | No ball model's training data is cleared for any use. There is no Open pack yet |

## Milestone 1

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Ball models **(you chose)** | The four small ones, a position where two agree | All five (0.826 against 0.769, but twice the model time); V4c alone (0.706) | Nearly as good on the one hall new to all of them: 0.888 against 0.907 |
| Graphics **(for you)** | DirectML, with CUDA as a setting | CUDA | Same score on the labelled frames (0.769), faster here (264 s against 329 s), and nothing from NVIDIA to install. Microsoft has put DirectML into maintenance and points to Windows ML, so this needs revisiting |
| People in the app | RF-DETR Large, 12 times a second | YOLO26-L | Apache 2.0 and quicker (10 ms against 16 ms). Neither is ranked on accuracy |
| What is analysed and what is played | The original is analysed; a copy is played | Analysing the copy | The measured accuracy was on original frames. The copy has a keyframe every half second |
| Playback copy | H.264, no B-frames, NVENC quality 32 | Quality 23 | 0.83 GB against 2.7 GB for game 4 |
| Saving progress | An Arrow file for each 540 frames, holding the pooled ball, each model's ball and the people | One file a rally | There are no rallies yet. Keeping each model's answer means they can be pooled again without rerunning |
| How the app and analyser talk | Through the library database | A message channel | One place holds the truth, so either can stop at any moment |
| Analyser behaviour | One at a time, below normal priority, restarted up to three times, stopped when the app closes and carried on at next launch | Running on after the app closes | Nothing runs that the user can't see |
| What is drawn | Only what a model saw: no filled ball gaps, and people from the last detection, at most 0.1 s old | Smoothing between detections | Nothing estimated is shown as measured |
| Library location | The local app data folder | The roaming one, or the repository | Playback copies are large and stay on this computer |
| HDR video | Refused with a reason | Converting it | Not handled yet, and none of the test footage is HDR |
| Models | Found in a folder and checked against the manifest | Downloading from the app | Two of the five are converted locally and have nowhere to download from yet |
| Remove | Asks inside the row | The webview's `confirm` | It does not wait here: a test found videos removed without a question |
| Interface test | Drives the real window, through a debugging port only in a `testing` build | A mock of the app | It checks what users run |

## Milestone 2

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Telling people apart **(you asked)** | Clothing colour, position and movement, learned anew for each video | Shirt numbers | Few shirts in your footage have readable numbers |
| Appearance model | A colour summary and a small layer trained on the video itself | A downloaded re-identification model | 98.5% against 77% near side in the probe, and nothing to download or license |
| Face recognition **(for you)** | Not used. **Changed on 2026-12-24**, see the end of this page | Using faces | Faces are sensitive data, and far faces are a few pixels |
| Human input **(you asked)** | Only the court. Names optional | Asking to confirm doubtful cases | You asked for guessing |
| When unsure in tracking | End the piece and judge it again later | Following the nearest box | A wrong join puts two people under one name |
| Impossible placings | Refused: no two places at once, no faster than 7 m/s plus measurement slack | Keeping the best-looking match | You named jumps as a sign of error |
| Who is playing | Half their sightings inside the lines, and seen at least 15% as long as the most seen | A count of six a side | There may be more or fewer than twelve, and spectators |
| Number of people | As many as the evidence separates | Fixed at twelve | Substitutes, rotation and pick-up games |
| Re-running | Identity reads saved descriptions, not the video | Re-reading the video | About 10 s against several minutes |

| Marking the court **(you asked)** | Five points asked for one at a time, the rest predicted | Picking any points; automatic line finding | Five chosen points place the court about as well as sixteen (`RESULTS.md`). The hall has lines for several sports, so finding them unaided risks the wrong court |

## Milestone 3

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Finding rallies | A small network over the ball's movement and where people stand, then smoothed | A large video action model | Works from saved tracks in seconds and trains on this computer |
| What the rally finder learns from **(for you)** | Games 2, 3 and 6. Game 6 moves from test to training | Keeping game 6 test-only | Taught on one hall it scored 0.78 on game 6 and 0.77 on game 5, a second hall. Game 6 now measures nothing about rallies |
| Varying the people figures in training | Shifted at random for each example | Using them as they are | Halls differ in how many people are seen where. F1 on game 6 went from 0.70 to 0.78 and on game 5 from 0.67 to 0.77. Chosen while looking at games 4, 5 and 6 |
| Match ball | The best set of flights through a rally | The most agreed position in each picture | Passes over balls on other courts. It did worse on one side view |
| Touches and actions | Where the ball's path turns; actions from the order of touches and sides of the net | A trained model | Nothing is labelled to train one |
| Which end touched | The rally decided as a whole: who was in reach, how deep the ball flew, and the rules (the serve crosses, three touches a side) | Whoever is nearest the ball | Nearest gave far-side touches to near players in front: 74% right on game 4. Now 91% on game 6, which played no part (`RESULTS.md`) |
| Score | Whoever serves next won the last rally | Reading a scoreboard, or asking | Most footage has no scoreboard. One match (8.mp4) has a flip board in view, which is how its score was checked |
| Which end served | Five measures from each rally, weights fitted on game 2 | Server behind the line alone | 98% on game 2 (fitted), 95% on game 4, 94% on game 5 (never used) |
| Which end served, from the side of the court | Where the ball is between the two ends in the picture, trusted as far as the camera looks across the court; the how-low-in-the-picture measures fitted on game 2 are dropped then | The same weights for every camera | They were fitted from an end, where a near server is behind the camera. From the side they scored 27 of 30 on the match filmed that way; the new reading scores 29 of 30 (`RESULTS.md`) |
| Map and 3D view | Turned to look the way the camera does, with a key saying which team is which and where | Always the near end at the foot | A match filmed from the side showed a court turned a quarter round from the video, and "Team 1" meant nothing you could point at |
| What counts as the truth for serves **(for you)** | Read by Claude from the pictures | The earlier project's rally winners | Those are mostly its own model's output. A 51% figure I first gave was measured against them and means nothing |
| Corrections | A list of changes by time, apart from what was worked out | Editing results in place | They can be undone and survive working it out again |

## Milestone 4

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Heights and speeds | A physics fit with drag and spin, helped by who touched the ball and where they stood | A learned height model | Nothing has a measured height to learn from |
| The stated range | The 4th to 96th percentile of 300 fits, including error in the camera and in the moment of touch | The fit's own uncertainty | The first version's 3 cm ranges held only while the simulation shared all its assumptions |
| When the fit is poor | Nothing is shown | The best guess | A wrong speed looks as convincing as a right one |
| 3D replay | Drawn on a canvas | A 3D library | Lines and posts need no new dependency |
| Body poses **(for you)** | Not added | SAM 3D Body | It needs you to accept Meta's licence |

## Milestone 5

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Where figures come from | One record of touches, with the moments behind every number | Separate counts | A number can always be watched |
| Ranges | Wilson's, nine times in ten | None | Twenty rallies can't tell 45% from 55% |
| Grades | From what happened next; none where the rally ran on long after the last touch seen | A model | Nothing is labelled. A missed touch must not read as a kill |
| Ungraded touches in DataVolley files | `!`, with `NG` in the custom part | Leaving the touch out | The format has no "not graded" |
| Charts | Drawn in the app's own SVG | A chart library | Every mark has to open its video, and nothing new to install |
| PDF | The system's print window | A PDF writer | One layout to keep, and no new dependency |

## Milestone 6

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Tying a person in a video to a roster | By the name, within the match's team | A table of person numbers | Person numbers change when a video is worked out again; names stay anchored to places |
| Suggesting who is who in a new video | Estimated height and what each person did; team by shirt colours | Face recognition, shirt numbers | No faces saved, and you said not to rely on numbers. **Accuracy not measured**: no footage has two matches with named players. **Replaced on 2026-12-24**, see the end of this page |
| Acting on a suggestion | Filled in only when clear, and saved only when you press Save | Naming automatically | A wrong name spreads into every figure |
| Figures over matches | The team is "team 1", everyone it played is "Opponents" | One record per opponent | Scouting and trends ask about one team |
| Backups | Database, tracks, names and matches; no video or playback copies | Everything | Video is large and already a file of yours |
| Restoring | Moves the present library aside inside its folder | Overwriting it | Can be undone by hand |
| Under-18 blur | Head end of every person found, held a quarter second either side, plus a second search of each picture in overlapping tiles with a very low bar | Only the people already tracked; a face detector | The tracked people alone left faces bare in a doorway, behind a post and on a bench. The second search covers them, at the cost of blurring some things that aren't people. Still misses anyone neither search finds |
| Unnamed players over matches | Left out of the team's player lists | One entry per person per video | 30 copies of one match gave 420 "players". Who an unnamed person is can't be carried between matches |
| Season figures | Worked out per match and held while the app is open | Saving them in the library | Nothing to fall out of step with corrections. The first opening of 30 matches takes 5 s |
| Comparing two moments | Hold one, then pick the other; lined up by hand | Lining them up on the touch by itself | Works on any two moments, and a touch's time is not always right |
| Exported video | Drawn by the app, encoded by FFmpeg with captions | Screen recording | Frame-exact, and works without the window |

## Milestone 7

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Training on corrections | The rally finder learns from corrected matches, by command | Retraining the detectors | Corrections don't include ball positions or boxes, so there is nothing to train detectors on |
| Speed | Left as measured, with the reason | Skipping video to meet the target | Skipping risks losing rallies, and you asked for accuracy first |
| Installer | Windows, per user, without models or FFmpeg | Bundling them | The model licences and training data don't allow handing them on. **For you** |
| Cloud check | Not built | Building it off by default | It needs your key, sends footage out, and can't be tested without spending your money. **For you** |
| Local language model for questions | Not built | Adding one | A large download with its own licence, and the findings are written from the figures without it |

### Automatic court and manual override, 2026-12-20

The desktop app queues detection on import and when an existing match has no calibration.
The best fit goes into use if the camera solves, the search rates it Good, player heights are
plausible and the picture supports both floor directions plus the net or several strong floor lines.
Otherwise the editor offers a review or manual placement. The source remains visible on the
match screen. Only user-confirmed courts contribute to the shared lens estimate.

The half selector controls which landmarks constrain the solve. Holding predicted points on the
opposite half fixed made corrections fight the old estimate. Both halves now use the same camera
throughout a drag. An existing calibration remains in use until the replacement passes validation.
The search checks for intervening edits and version changes before saving. It runs locally and
assumes a fixed camera. See `RESULTS.md` for development measurements and limits.

### Court from one half, and a better automatic search, 2026-12-17

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Marking the court **(you asked)** | One half: the near end line's corners, the centre line's ends, one net top; the other half predicted | Far corners and near attack line, spread over both halves | Within 3 px of the full court on four videos. The attack line is too short to fix distance. Corners may lie outside the picture |
| Which colour is the court | Green and blue tape count in full; the commonest other colour half | The commonest colour alone | Halls tape the court over other sports' lines; the commonest colour was often a basketball or badminton line |
| Lens in the automatic search **(for you)** | Costs score away from 0.39 of the picture's width | No view on the lens | Wrong courts needed a longer lens than the real ones. This assumes footage from a phone's wide lens; a long-lens camera will be pulled towards a wrong court. Tuned on the development footage |

### Court search made to cope with bad footage, 2026-12-17

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Model for finding the court **(you asked)** | Still no trained model and nothing sent off the machine: geometry search, then your check | A cloud vision model (Claude or another) looking at your frames; a trained keypoint network | A language model places points 30 to 60 px out, no better than the search, and would send frames of your matches to a service on every court check. A keypoint network (the research state of the art: HRNet keypoints, then RANSAC and line refinement) needs thousands of marked courts; there are eight. Revisit if you can supply marked courts from many halls |
| Trust label on every guess | Good / Unsure / Poor from score and how widely the near-best courts disagree | Showing the best guess with no label | The best guess is often wrong and looked just as sure. Thresholds were set on the development footage made worse in 14 ways |
| Several guesses | Five kept; "Next guess" steps through them | Only the best | When the first is not "good", another of the five is within 40 px in about half the cases |
| Lens from your confirmed courts **(for you)** | If two or more confirmed courts on other videos agree on the lens within 10%, the search expects that lens; else a phone's wide lens | Always assuming a phone's wide lens | Zoomed or different cameras were pulled to a wrong court. Computed on this machine from your own library; nothing leaves it |
| Colour tint | A picture far from the usual tint is brought to it before colours are classed | Classing colours as they come | A warm or cool cast moved green tape out of its hue range. Pictures near the usual tint are left alone, because correcting those made one hall worse |
| Straight lines **(you asked)** | Every court shown or saved has straight lines: no lens bend. The search may use a bend to find the court, then the court is refitted without one | Offering the bent court the search found; forcing no bend during the search | Court lines are straight and a bent drawing looks wrong. Forcing no bend inside the search cut courts found within 40 px from 64% to 25% on the clean cases, so the search keeps it as a tool. After straightening, the same 112 runs found the court just as often (see RESULTS.md) |
| Lean | A camera may lean up to 14 degrees, at a small cost in score | Up to 5 degrees | A handheld phone leans; at 7 degrees the old limit found the court in none of six videos |

### All versions together, 2026-12-18

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| What wins **(you asked)** | Made by hand, then the higher confidence, then no confidence at all. A tie goes to the analysis, then the newest file | Reading a missing confidence as certain | A file that states no confidence would win everything. Confidences from different tools are not on one scale: a tool that always says 0.99 will win |
| Your corrections | Deleted rallies and touches, and people marked not playing, never come back from another file | A plain union | A union brings back exactly what you removed |
| Overlapping rallies | One version's account of a stretch is taken whole; it must cover at least half as much as the fullest | Picking rally by rally | One version's long rally and another's two halves would count as three points |
| Touches **(for you)** | Same action within 400 ms, or different actions within 150 ms, are one touch. An attack and a block never are | One window for everything | A block follows its attack by about 100 ms |
| People | Matched by name, else by overlapping boxes; team numbers turned round if the file counts the other way | Trusting IDs and team numbers | Each tool numbers its own |
| People only another file saw **(for you)** | Listed if named, credited with a touch, or seen in 10 different seconds | Listing everyone | On 8.mp4 a file with 187 IDs added 16 scraps of tracking |
| Court not confirmed | The saved match and boxes are still used | Leaving the analysis out | It would drop your corrections without saying so |

### A version for each step, 2026-12-18

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Steps **(you asked)** | Court, people and teams, ball, rallies and score, actions: each from the local flow, a file, or favouring high confidence; a top row takes everything from one | One version for the whole match | A tool can be good at one step and poor at another |
| What a choice does | Takes what that version found for the step. Later steps are not run again on it | Re-running the local rally and action finders on a file's ball or people | A file has no looks or raw detections for them to work from, and a choice would no longer be instant |
| People across versions | Rallies and actions are moved into the chosen people's numbering by matching boxes; an action whose player can't be told keeps its label and has no player | Trusting IDs | Each tool numbers its own |
| Video drawing | Ball, boxes and court lines follow the choice | Always drawing the local ones | They were labelled with the file's numbers, so names could land on the wrong player |
| Sparse files | A box stays up for the file's usual sampling gap; the ball is filled in up to 200 ms, dashed where the gap is unusual | Showing only the sampled pictures | A file at 5 pictures a second showed boxes almost never |

### Custom versions, 2026-12-19

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| A "Custom" choice **(you asked)** | Each step has "Custom", with "Derived from" naming the version your changes sit on | A label that only appears after a change | You can pick it, and pick what it starts from |
| Changing something **(you asked)** | The step turns to Custom, derived from whatever was selected | Refusing changes until every step is on the local flow | You can fix whatever you are looking at |
| "Local optimised flow" | Now means the result without your names and fixes, worked out again when chosen. Changes made before today show as Custom, derived from it | Local always carrying your changes | Otherwise Custom and Local would be the same thing |
| Local before the court is confirmed | Greyed out for people and rallies if you have made changes there | Showing your changes under that name | Working it out again needs a confirmed court |
| Marking the court | Does not count as a change to the local flow. On a file it is kept as that file's Custom | Turning Court to Custom each time | The local flow needs your court to run at all |
| The file itself | Never edited; the changes are laid over it each time it is read | Writing the changes into a copy | You can go back to what the model said, compare, or discard the changes alone |
| Changes to different versions | Kept apart: changes made on one file do not show on another | One list laid over whatever is selected | A rally or person number in one version need not mean the same in another |
| Undo | Takes back the newest rally or touch change. Names and the court are taken back under Teams & names or discarded from the Versions screen | One undo for everything | Matches what Undo did before |
| Name guesses | Offered only when people are your own local ones | Guessing for any version | The guesses use the local flow's numbering of people; on a file they put a name on the wrong person |
| Ball | Changed by setting keyframes (below) | A separate ball editor | Keyframes over the video are the editor |

### Interpolation, 2026-12-19

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| A checkbox **(you asked)** | "Interpolation" under Ball and under People and teams, off until ticked, per match, on top of whatever version is chosen | Another version to choose | It fills in a version rather than replacing it |
| When **(you asked)** | Ball only inside rallies; players at any time; both need a sighting before and after | Carrying on past the last sighting | A fill with one end is a guess about where something went |
| Longest hole | Ball 0.5 s, players 2 s | Longer | On hidden stretches of two matches: ball within 40 px 94% of the time at 0.3 s, 81% at 0.5 s, 42% at 0.75 s; players within 0.55 m nine times in ten at 2 s |
| Farthest apart | Refused if the ball or person couldn't have covered it in the time | Filling any two sightings | A jump that far is two different things; under 1 in 100 real movements are refused |
| Shape of the fill | A straight line | A curve | A curve fitted to the sightings around the hole was no better |
| What it reaches | The video, and for players the 3D replay and distance figures | Also finding rallies and touches again, or exports | Those stay on what was actually seen; exports keep estimates out |

### Keyframes, 2026-12-19

The editor for these was removed on 2026-12-23 (see "The Version panel"). Keyframes set before then still apply.

Interpolation (above) wasn't what you meant: you meant placing things yourself, as in a video editor.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| What can be keyframed **(you asked)** | The ball and a player's box, set by clicking or dragging on the picture | Only filling between what was found | You say where it is; the app fills the pictures between |
| The tick box | "Interpolation" stays as it was, for short gaps | Replacing it | It costs you nothing and keyframes don't overlap it |
| Between two keyframes | What was found there is replaced | Mixing the two | You placed it because what was found was wrong or missing |
| How far apart | Up to 10 s is one movement; farther apart nothing is filled | Joining any two | Two fixes a minute apart would otherwise drag the ball across the match |
| One keyframe alone | Moves only its own picture | Holding it until the next | Holding would leave the ball hanging in the air |
| Shape | A straight line; "Curved" rounds the path through that keyframe | Always curving | A ball's arc needs it, a dig's corner must not have it |
| Where they are kept | With the version they were set on, as your other changes are; the step turns to Custom | A separate layer over everything | Switching to another version or Local shows it untouched |
| Players | Remembered by where they were seen as well as by number | By number alone | Running identification again renumbers people |
| What it reaches | The video, replay and map, distances, exports, highlight videos and technique | Also finding rallies and touches again | Running the finders again on hand-placed points is a different feature |

### The Version panel, 2026-12-23

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Keyframes **(you asked)** | The button and editor are gone; keyframes already set still apply | Deleting saved ones too | They are your changes. Discard them in the panel, or pick a version other than Custom for that step |
| Court **(you asked)** | Opened from the Court column of the Version panel; Done goes back to the panel | A button of its own at the top | It is one of the steps the panel is about |
| A court that needs you | The Version button is highlighted and the notice says where to go | Leaving it to be found | Without a court nobody can be told apart |
| Export JSON, JSON structure, How it works **(you asked)** | In the Version panel as well as in Metrics | Only one of the two | Importing is already in both |

### Smoothing and predicting, 2026-12-19

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Two tick boxes **(you asked)** | "Smoothing" and "Predicting" under People and teams, off until ticked, per match | Folding them into Interpolation | Interpolation also counts in distances; these two only change what is drawn |
| Glide between sightings | A curve through them, with jitter under a twentieth of a second taken out | Stronger smoothing | Players turn sharply: averaging over 0.2 s about doubled the miss. The curve was as close as a straight line |
| Ball | No smoothing | Smoothing it too | It rounded off the hits, up to three times further from where the ball was |
| Unseen, seen again within 10 s | A straight line between the two | Following the team, or their usual spot | Best at every length on two matches and an imported file: median 0.2 m over 2 s, 0.85 m over 8 s |
| Unseen with one side only, up to 8 s | Carry on briefly, then drift towards where they usually are | Standing still | As good up to 4 s and better at 8 s, a median of 1.1 m |
| Where guesses show | Video: only between two sightings. 3D and map: both kinds | Guessed boxes on the video with nothing after | A box on the picture claims to see someone who may have walked out of it |
| How many | A team never goes over six with guesses | Guessing everyone identified | Substitutes would stand on court as ghosts |
| What it reaches | The video, 3D view and map | Figures, exports and finding touches | Those stay on what was seen |

### Teams you don't care about, and adding players, 2026-12-19

| Question | Chosen | Instead of | Why |
|---|---|---|---|
| Ignore this team **(you asked)** | A tick box per team on Teams & names | Removing the team | The match still needs two sides for the score |
| How long it lasts | A named team is ignored in every match; an unnamed side only in that match | Asking again each match | A named opponent stays one you don't care about |
| What goes | Its players: not asked to be named, not added to a roster, no player figures, defence or advice | Removing the whole side | Scores, team figures and kit colours are needed to work out your own |
| The video **(you asked, 2026-12-23)** | No boxes on an ignored side | Drawing them, as at first | You don't want them pointed out |
| Add player **(you asked)** | "+ Add player": move someone from the other team or from not playing, or add a new name to the roster | Only naming who is already listed | People are sometimes put on the wrong side or left out |
| When a move is kept | At once, without Save | Waiting for Save | The match is worked out again around it |

## Why each point was won

| Question | Chosen | Instead of | Why |
|---|---|---|---|
| Reason for a point | Guessed from the winner and the last touches, sure only within two touches, fixed by the user in one click | Judging where the ball landed, or training a model | One camera gives no reliable landing point, and nothing is labelled to train on. The user's fixes become labels |
| Net touches and other faults | Marked by the user | Guessing | Nothing found can see them |

## Choices waiting for you

1. **Open pack.** Do weights pretrained on COCO or Objects365 count as "cleared for any
   use"? If not, the Open pack needs person and ball detectors trained from scratch.
2. **Recording.** Can you record from a raised position behind the end line, with the whole
   court in view?
3. **Organised matches.** Can you get matches with rosters and final scores? Needed for scores
   in milestone 3; names no longer depend on them.
4. **Handing the app to others.** Where may converted model files be hosted, if anywhere? Without
   that a new user needs Python to get two of them.
5. **Cloud check.** Do you want it at all?

### Recommendations and an ideal rotation, 2026-12-19

The team screen opens on what to work on, where the points went, and a serving order.
`vball coach <team>` prints the same.

| Choice | What was done | Why |
|---|---|---|
| Comparisons | Only with the team's own figures and the opponents' in the same matches | No outside benchmark for this level was found, and none is made up |
| Strength of a line | "Early sign" unless the rate's 90% range excludes what it is compared with; "Clear" needs 30 events too | One match is about 35 rallies |
| Serving order | Read from who served; accepted if at least 60% of changes of server fit one cycle | The app's rotation numbers restart each set and are tied to no player |
| More than six | Whoever is off comes on to serve | The team in the reviewed match serves seven in turn |
| Ideal order | Every cyclic order tried (swaps above eight), scored by the chance of winning a set | The weights are judgement, not fitted: receiving 0.35 passing, 0.2 best hitters at the net, 0.1 setting; serving 0.25 server, 0.08 block, 0.07 dig, 0.05 attack |
| Few touches | Each player is pulled towards the team's average; a warning shows under 3 matches or 30 touches a player | See below |
| Coaching sources | [Gold Medal Squared](https://goldmedalsquared.com/post/volleyball-rotations/), [The Art of Coaching](https://www.theartofcoachingvolleyball.com/russ-rose-game-planning-start-with-your-best-servers/), [coachingvb](https://coachingvb.com/should-you-start-with-your-strongest-servers/) | They disagree on who should serve first, so the model decides it from the figures; none covers seven rotating |

Tried on the one reviewed match, read two ways (the local analysis and an imported file):
the team figures and the leading advice agreed. The serving order could be read only from the
imported file (7 of 7 changes fit), and the suggested orders differed completely. The
suggestion was worth under 1 point of set-win chance over the order used. **Line-ups and
player strengths are not to be relied on until there are more matches.**

### Skill scores, advice and the player pages, 2026-12-19

Each player and team has a score out of 100 for serve, receive, set, attack, block and dig, shown
as a radar chart, and advice on what to practise.

| Choice | What was done | Why |
|---|---|---|
| Scales | Fixed for each skill (written out under the radar in the app), not relative to the team | So that any two players or teams can be compared. Where 50 falls is judgement, not measured from real matches |
| When a score counts | Drawn from 1 touch; with only 1 or 2 it is a hollow point with a grey number, left out of the shape and of pros and cons. Advice from 4; "Likely" from 20 | Hiding them left most radars empty after one match, and drawing them like the rest would pass one touch off as a skill |
| Advice | Fixed rules on the counted figures, each with a common drill and the clips behind it | The drills are general coaching advice, not anything measured here |
| Pros and cons | Against the player's own team: 10 points of score or more, plus single figures that stand out | No outside benchmark for this level was found |
| Set scores | The last score seen in each set; who won a set is not claimed | A video can stop before the set ends |

The kinds of screen were chosen after looking at what commercial tools show:
[Data Volley 4](https://www.dataproject.com/Products/EN/en/Volleyball/DataVolley4) (skill, player and
rotation analysis, direction, setter distribution, rally search),
[Hudl Balltime](https://www.hudl.com/products/balltime) (tagged touches, highlights by player),
[VolleyStation](https://volleystation.freshdesk.com/support/solutions/articles/103000257532-setter-distribution)
(setter distribution), [AVolley](https://sofarssd.com/) (per-skill trends and where to focus
training), [Vollyze](https://vollyze.com/en/guides/volleyball-statistics-explained/) (side-out,
hitting and pass averages) and [SoloStats](https://www.solostatslive.com/product/webreports)
(web reports and trends).

### Technique, picture by picture, 2026-12-19

Whoever played the ball is followed joint by joint around each touch, and receives, sets, attacks
and digs are compared with how the skill is done. Each can be stepped through, beside a good one.

| Choice | What was done | Why |
|---|---|---|
| Pose model | RTMPose-l, 26 points, 384×288 (Apache-2.0) | The Ultralytics pose models are AGPL. Only one player a touch is read, so a large size costs little; smaller ones weren't compared |
| What is read **(you asked)** | From 1 s before the touch (1.9 s before a spike or serve) to 0.8 s after, up to 60 pictures a second | The run-up and the plant come before the ball |
| When **(you asked)** | The last step of analysis, and again when a court is confirmed afterwards. Matches analysed earlier, or with changed touches, are read when their technique is first opened, never while another video is being analysed | Nothing to press, and old matches work |
| The picture under the skeleton | The playback copy keeps each picture's own time (`-enc_time_base 1/90000`). Copies made before this aren't remade | FFmpeg was rounding each time to a whole picture, so the viewer showed a neighbouring one in 0.8% of pictures on 1.mp4 and 1.4% on 8.mp4 |
| What is kept | The joints, a file a touch, judged each time they are shown | The rules can change, and follow the court as now marked, without reading the video again |
| Upright | The way a true vertical runs in the picture where the player stands, from the marked court | Upright people lean up to 42° in the picture on 8.mp4, 23° on 1.mp4 |
| Glitches | Each joint is taken as the middle of where it is in three pictures, for what is drawn and what is judged | The model now and then puts a limb somewhere else for one picture, in 97 of 589 clips on 1.mp4 |
| Moment of contact | A bent hitting arm or a low hand is faulted only if the ball was right at the hand, or it stayed so from just before contact to 0.1 s after | At 30 pictures a second a swinging elbow can open 50° between two pictures, and the picture taken as contact is not always it |
| One camera | "Not bent enough" is judged only side on; "too bent" from any side | A joint that looks straight may be bent towards the camera |
| Strictness | Only clear faults: a passing elbow is flagged under 150°, about 170° being the aim | Angles read from one camera are rough |
| Left unjudged | What depends on the moment of contact when the ball wasn't seen at the hands; covered or hidden players; dives; balls sent over with two hands or the forearms; serves and blocks | A confident wrong tip is worse than none |
| Not built | Fingers and wrist snap; hip and shoulder turn; angles in three dimensions | Too small to see, or needs a second camera |

On the two reviewed matches at least one check got a verdict on 262 of 499 receives, sets, attacks
and digs (1.mp4) and on 70 of 95 (8.mp4). On 1.mp4 the spike checks were skipped on 130 of 226
touches called attacks, 82 of them two-handed volleys over the net, **which the attack figures in
the reports still count as attacks**. 589 touches took 4 minutes with CUDA; DirectML, at about 0.6 s
a touch, placed 99 joints in 100 within half a pixel of CUDA's. **No verdict has been compared with
a coach's judgement.**

## Reconstruction, 2026-12-19

A rally in 3D, in the hall it was filmed in (`crates/analyser/src/reconstruct/`,
`app/src/reconstruction.rs`, `ui/src/reconstruction/`). The first version stood mannequins on a bare
floor with no ball, and was replaced.

- **The hall** is made once a video, from 48 pictures across it with people left out. The floor's
  edge (its colour, and what UperNet calls floor) gives four walls; a side with none in sight gets one
  past the camera. Depth Anything V2, scaled to the floor, finds what stands on it, and the picture is
  laid on floor and walls through the court's camera.
- Floor never seen is mirrored from the other side of the court, shaded to match; walls never seen
  repeat the plainest seen stretch, with the bags taken off its foot. Things 2.5 m or more from the
  court stand as flat cut-outs, so the court itself holds only the players and the ball.
- **Bodies**: RTMW3D-x reads every player's box, 30 times a second. The court's camera puts their
  feet on the floor; a body that seems to move away and up is jumping. How far to trust the model's
  depth is fitted so that standing players stand upright, and height comes from where their eyes are
  seen. An unnamed box goes to the named player whose gap it fills, else gets a number. A number
  that leaps across the picture is followed as two people, and no pose is read in between.
  MotionBERT, which reads neighbouring frames together, isn't published as ONNX and wasn't used.
- **Movement** (`smooth.rs`): read one picture at a time, the points sit well on the picture but
  their depth jumps, so bodies twitched, stretched, slid and turned about. Each player's rally is
  therefore fitted all at once: to the points in the pictures, limbs that keep their length,
  movement no quicker than a body makes (arms freer around a touch), feet that stay where planted,
  jumps that follow gravity and a trunk that stands about upright, which a camera looking down
  can't tell. Before that, left and right swapped for a moment are swapped back, and which side is
  nearer goes by the way the feet and face point, as the model often has it backwards from the side.
- Before and after the fit, on four rallies of 8.mp4: limb length spread 16% to 1%, 95th
  percentile joint acceleration 52 to 26 m/s², planted foot speed 0.36 to 0.02 m/s (median), sudden
  turns of the whole body 120 to none, and median distance from the model's own picture points 9 to
  1 px. One rally each of 1.mp4 (side-on) and 5.mp4 (low, behind the end line) went the same way.
  These measure steadiness and fit to the picture, not how true the 3D is.
- People are Microsoft Rocketbox models (MIT) dressed in the colours seen. No body is chosen from
  how anyone looks: everyone starts with the same one, and it can be changed.
- **Ball**: the version's touches and flights, an imported version borrowing the app's own flights.
  Before the serve, whoever stands where it starts holds it.
- Checked by eye against the video from the camera's own view (8.mp4, 1.mp4, 5.mp4). No accuracy
  of poses or depth has been measured: that needs labelled 3D joints.

## Reconstruction: bodies, hidden players and the ball, 2026-12-20

- **Joints only bend as joints do** (`limits.rs`). After the fit, each reading is brought within what
  a body can do by turning limbs about their joints, so their lengths are kept: knees one way, feet
  near where the body faces, legs not through each other, arms not through the chest, the trunk
  and head twisting only so far, and turning held to 9 radians a second. The changes are
  smoothed over time. On five rallies of 8.mp4: knees bent backwards 3-5% of readings to none, feet
  turned right round 9-15% to under 2%, arms through the chest 3-9% to under 1%, legs through each
  other up to 7% to none. Ideas as in LiveCap, PhysCap and pose-estimation angle limits.
- **Six a side stay on court** (`hidden.rs`). Tracks are split where one number would have had to jump
  or cross the net, parts of one player are joined, and unseen stretches filled in: a path found by
  trial moves that bends little, moves with the rest of the side, keeps clear of others and leans to
  places the camera couldn't see (behind someone, out of the picture); posed stepping with planted
  feet, facing the ball, and playing it at their touches. Filled frames have sureness 0: their names
  are faded in the viewer and the ball takes no contact from their hands. A learned imputer
  (Graph Imputer, DBHP) would predict better, but none is trained on volleyball.
- **The ball** (`flight.rs`, `ball.rs`) is fitted to its sightings as a flight with drag and spin
  through both contacts, never through the net; split at deflections; dead after 6 s without a
  touch. The roof, never filmed, is raised over any ball seen higher than the pictured walls.

## Setter studio, 2026-12-21

From Technique (the Set card, or a set in the touch viewer): every set, one at a time. The video,
close up, with the setter's skeleton and a gold "better set" over it. The setter alone in 3D in the
video's own hall, or a plain court if the hall can't be made. The real and the better ball flight in
both. Each check with what to change and a drill.

- **What makes the 3D**: `vball-analyser reconstruct --setter T:PERSON` (`reconstruct/setter.rs`)
  reads the setter closely round the touch. Then it makes the hall if there is none and the 3D models
  are present. A failed hall is only logged: the studio falls back to a plain court.
- **The better set** (`setter/better.rs`) is the setter's own skeleton moved to where the ball
  could be met early, facing the target. Its knees dip to about 126° 0.2 s before contact, are at
  140° at contact and 158° as the ball leaves 0.07 s later, then nearly straight. The ball is met
  about 0.27 m above and a little in front of the forehead, and the arms finish straight along the
  set. It meets the ball at the body's own best height, not where the real ball was. Its flight,
  with the same drag as the real ball's, runs from that contact to the aim's target and peak.
- **Aims** (`setter/aim.rs`): outside, a quick in the middle, a high ball in the middle, the
  opposite, or the back row. Each is read from where the set went and its time in the air, and can
  be chosen by hand. A middle set up for 0.9 s or more is a high ball, not a quick. Targets: about
  1 m off the net, just inside the antenna, peaking 1–2 m over the net for a high outside set.
  Sources: Ridgway & Wilkerson; Ridgway, Hay & Gench 1985; coaching texts on target zones.
- **Thresholds** were set from the sources, then checked against the video, set by set, on 24 sets
  of 8.mp4 (side-on) and 21 of 7.mp4 (end line):
  - Knees straighten 15° or more from their lowest in the 0.25 s before the touch to 0.12 s after it.
    Each reading is averaged over ±50 ms. A jump set passes. Straight-legged sets measured 14° and
    under, real leg drives 16° and over.
  - Hands carry 0.15 m or more along the set after contact, or 0.05 m at full reach (0.92 of arm
    length).
  - Hips still: under 1 m/s at contact.
  - Square: shoulders within 40° of the line of the set. Video showed 50° was clearly open.
  - Contact 0.12–0.42 m above the forehead. Both wrists more than 0.12 m below the shoulders is a
    bump, not a set.
  Angles are judged by how much they change, not by their size, because one camera gets depth wrong
  more than it gets change wrong.
- **Not judged, and said so**:
  - The setter's body, when their hands weren't at the ball as it was played: the projected hands
    are more than 0.7 of a torso length from the tracked ball, with no wrist above the shoulders.
    Correct setters measured 0–0.42, the wrong player 1.48.
  - Where the set went and how high, when the hitter was placed more than 5.5 m off the net. From
    the end line, hitters nearer the camera were sometimes named instead.
  - Which way the setter faced (left front by convention), since back sets are legitimate.
- **End-line camera** (7.mp4): depth along the line of sight is weakest. One ball was 1.3 m off
  there. Some attacks 3.6–5.5 m off the net are still judged as back-row hits, and may be wrong.

## Setter studio: the whole play, 2026-12-22

The advice was the same for every set, so the better set is now worked out from the play itself. It
starts at the pass, includes the setter's run, and covers the hitter who takes the ball.

- **The setter's run** (`setter/plan.rs`):
  - The setter starts where they stood as the pass was played and sets off 0.25 s after it.
  - They run with 7 m/s² acceleration, 8 m/s² braking and 5 m/s top speed, which covers 5 m in
    about 1.1–1.2 s.
  - The model scans the passed ball as it falls, using the tracked flight up to just before the touch
    and the drag-flown flight after it. It calls a set:
    - **in time** if they could stop 0.25 s early with the ball at their best height;
    - **just in time** if they could get there, but with no time to settle;
    - **lower** if they could only get there once the ball had dropped 0.45 m below that;
    - **late** otherwise.
  - The better set is met where and when this finds, not at the real contact. The gold setter runs
    from the pass position: steps every 0.28 s, or a shuffle under 2 m, then hands up.
- **The hitter** (`setter/hitter.rs`):
  - The hitter is the player who attacks next, read closely from 1.8 s before the attack to 1 s after
    it. A hitter read that fails is only logged.
  - **Approach**: if they are already at least half a run-up behind their take-off, they come in from
    where they stand. A full run-up is 3 m, or 2 m for a quick. Otherwise they back off first, at
    3 m/s² and up to 3 m/s.
  - Their run-up, its speed, their jump and hitting hand are since 2026-12-23 their own: see "The
    better play fits the player".
  - The better set's peak is raised, within the aim's range, until the ball takes as long as the
    hitter needs.
  - If no hitter was seen, one stands where that aim's hitter usually waits, and the steps say so.
- **New check, "Time for the hitter"**:
  - Compares how long the set took to reach the hitter with how long they needed from where they
    stood. Within 0.15 s passes.
  - For a quick, the advice is to set it only when the middle is already coming in.
  - Sources: Wagner et al. 2009 on the spike approach and jump, plus coaching texts.
- **Advice from this set's numbers**:
  - how early the setter could have been ready;
  - when they set off after the pass;
  - how far to turn;
  - the peak height the hitter needed;
  - where to aim, in metres off the net and from the sideline.
  "The better set, step by step" lists Pass, Go, Ready, Set, Hitter off, Approach and Hit, each with a
  time to jump to.
- **Video**: starts 0.3 s before the pass, which was the last touch, and runs until 0.5 s after the hit.
  The setter is read from 0.4 s before the pass (at most 3.5 s before the set) to 1.2 s after the set.
- **Views**:
  - Behind, Side and Front.
  - **Flight**: side-on to the set.
  - **Above**: the net across the screen, framed on the set and the attack.
  - **Setter's eyes**: first person, locked on the ball.
  - **Blocker**: the opposing middle blocker at the centre of the net, locked on the ball.
  - **Free**: drag to look; click it, then W A S D, Space and Ctrl to move, faster with Shift (see "Click a window to move about in it").
  - **As filmed**.
- **Player choice**: a "Setter" list narrows the sets to one player.
- **Checked** on 24 sets of 8.mp4 and 21 of 7.mp4:
  - The setter was in time on 14 of 24 sets in 8.mp4, just in time on 3, lower on 2 and late on 5.
  - Most hitters needed 1.0–1.6 s.
  - Four hitters 1.6–2.2 m off the net showed as needing about 3.2–3.4 s. Their back-off and approach
    is probably too long, so the "Time for the hitter" check is cautious there.
  - From the end line (7.mp4), depth is still the weakest part, for the hitter's spot as much as for
    the ball.

## Predictive insights: receive, set and attack, 2026-12-22

The Setter studio became **Predictive insights**. It covers the whole play: the ball sent over, the
receive, the set and the attack. Each touch is held against a better one, worked out from the touch
before it as it really was.

- **Tabs**:
  - **Overview**: the view from above on the left, the video in the middle and your own view on the right.
    The video zooms with the scroll wheel and moves by dragging, until the play or tab is changed.
    The better play and the skeletons start turned off.
  - **Receive**, **Set** and **Attack**: each with its numbers, its checks, the better touch step by
    step, and a 3D view.
- **Opening it**: the Reception, Dig, Set and Attack cards in Technique, and those touches in the
  viewer, open it on their own part of the play.
- **The receiver** is read closely as a third stage, after the setter and the hitter. The reading
  runs from 0.4 s before the ball was struck over (at most 3.5 s before the receive) to 0.9 s after
  it. A failed read is only logged.
- **The better receive** (`setter/passer.rs`, `setter/play.rs`):
  - **Movement**: the receiver starts where they stood when the ball was struck and sets off 0.25 s
    later. They move at their own pace (see "The better play fits the player"), as the team below does.
  - **The spot**: the earliest point, on the ball's real flight in, where they can be still 0.25 s
    before the ball reaches their best contact height:
    - the best height is about 0.61 of standing height, a little above the waist;
    - the lowest a ball is played as a pass is 0.5 m.
  - **The platform**: the better passer faces between the ball and the target, with the hands joined
    and the platform out. They meet the ball about 7 cm up the forearm from the wrist and send it at
    about 64°, as skilled passers do (Ridgway & Hamilton).
  - **The target** is 1 m off the net and 6 m in from the left, between zones 2 and 3, which is the
    usual coaching target.
- **Receive numbers**:
  - **Speed coming in**.
  - **Time the ball gave them**.
  - **Received at**: scored for height (0.4–0.65 of standing height) times how far to the side of the
    body it was met (whole within 0.15 m, none by 0.75 m).
  - **Height played**.
  - **Pass went to**: whole within 0.5 m of the target, none by 4.5 m.
  - **Pass rating**: 3 within 1 m, 2 within 2.5 m, 1 otherwise, and 0 if the pass went over the net.
    This is the usual 0–3 scale.
  - **How far they could get**: the distance run in the time left at their pace, plus 0.9 m of reach at 1.80 m tall.
  - **The team's court covered**.
- **Receive checks**:
  - **In time**: the hips moving under 1 m/s.
  - **Hands together**: wrists within 0.2 m. Elbow straightness is not judged. One camera read arms
    as 78° bent when the video showed them nearly straight, and one reading had slipped onto another
    player.
  - **Height**.
  - **To the target**: within 1.5 m.
- **Guards against misreadings**, all found on 7.mp4:
  - **A serve read inside the court**: a serve is struck from behind the end line. One read under
    8.5 m from the net is put back 0.5 m behind their end line, keeping its position across, and a
    note says so.
    - The first try relabelled such serves as attacks. On 7.mp4 that mislabelled 3 of the 4 serves,
      which the events had right.
    - So the position was misread, not the label: the far end's depth, filmed from the end line.
  - **No touch over 2.5 s earlier**: a "struck" touch more than 2.5 s before the receive is dropped as
    missed. Without it, how long the ball gave them, and how far they could get, are not stated;
    nothing is filled in.
  - **Ball and hands apart**: if they were read more than 1 m apart as the ball was played, where and
    how high it was played are not scored, and a note says why.
  - **A flight that climbs back**: if the ball's flight in rises more than 0.4 m again after its top
    without a touch, the far end's depth was misread. The ball is then taken on a plain arc from where
    it was struck to where it was played.
  - **Going out**: "Left alone, it would have landed out" is said only when the ball was more than
    0.5 m out and the receive itself was read consistently.
- **The team and the other side** (`setter/court.rs`):
  - **Who was on court**: the six players nearest the middle of each half, placed from the box
    detections at that time:
    - the team as the ball was struck;
    - the other side as the attack was hit.
    Players within 1.2 m of the net count as blockers.
  - **Cover map**, on 0.5 m cells:
    - **Ball's time to a cell**: the measured flight time, scaled by distance.
    - **Player's time to a cell**: 0.25 s to react, then the run at their own pace, less their reach.
    - **Green** where the nearest player gets there first, **red** where the ball does.
  - **Open-court map**: the same in reverse. Green is where the defenders can't get in time. The
    shadow of a block 0.45 m above the net and ±0.45 m wide is the darkest red.
  - **Ideal attack spot**: the better set's hit point, with its own open-court share shown beside it.
    No club-level spike speed data was found, so open court uses each attack's own measured speed.
- **Attack numbers**:
  - where it was hit from, against the better spot;
  - speed off the hand;
  - where it was played next: open court, behind the block, or at a defender;
  - open court from where it was hit, and from the better spot;
  - the other side's players;
  - jump height.
- **Attack checks**:
  - **Open court**, with the most open direction as advice;
  - **Hit from a good spot**: within 1 m;
  - **Met high**: within 0.25 m of the better hit's height.
- **Gold bodies** (`setter/rig.rs`):
  - Each better body takes over from the player's own reading. It starts at the player's real place
    and pose, then blends to the made movement over 0.35 s (0.4 s for the hitter).
  - Each is smoothed with a Gaussian (35 ms, or 25 ms for the hitter), keeping bone lengths.
  - In the 3D view and the video, each fades in and out over 0.2 s, shown only while its touch is
    being looked at:
    - receiver: from the strike to 0.7 s after the receive;
    - setter: from the pass to 0.9 s after the set;
    - hitter: from the set to 0.8 s after the hit.
- **Three cameras** in every tab (`ui/src/setter/scene.ts`), drawn by one renderer:
  - **The video**.
  - **The directed view** is always from above: the whole court as the ball is received, only the team's
    half from 0.45 s before the set, the whole court again from 0.5 s before the hit. A quick set keeps
    the team's half for half its flight. The lens is long (24 degrees), so a high ball stays near the
    floor it is over. (It used to go side-on for the set and into the hitter's head for the attack.)
    - Shown as **Map**, with a slider: **Follow play** (the default, as above), **Full court** or **Your side**.
      The last two hold that view through every touch. "Your side" is the side of the team making the play.
  - **Your view** can be changed. It starts side-on, and always parallel to the flight the ball is in:
    over the net, the pass, the set, then the attack, in every tab. The peak is in the middle,
    with a player either side. A long flight in a picture that isn't wide leaves height over, which from
    near the floor was nearly all bare boards. The camera then goes higher and looks down, by up to
    24 degrees, until the play fills the picture from the peak to the near edge of the court (`framed`).
    Short, high flights are still seen almost level. A ball that only falls, as most attacks do, is centred between its ends.
    Without the floor to step back, the lens widens to 50 degrees, then the camera goes out through the
    wall, which can't be seen from behind. Barriers and the like in the way aren't drawn.
  - Both move in 0.65 s of the viewer's own time as the play moves on, with no jolt at either end. A
    move changed on the way carries on from the speed it had, so a paused picture is never
    left between two views.
- **Flight lines** show only while the ball is in that flight, over the video too: white with the real
  ball, gold with the better one (`flights` in `ui/src/setter/moments.ts`).
- **On the ball**: its speed, over up to 0.1 s of its flight and never across a touch. All three views
  take it at the play's own time: by the video's clock, up to a frame behind, the video said 5.8 m/s
  at a hit where the 3D views said 18.5. Side-on views
  also give its height, how high the touch was made, and the real and better peaks.
- **One touch at a time on the floor**: spots, paths and flights show only during their own touch. The
  team's and the other side's discs show only from overhead.
- **Better play** switches everything gold: the best spot for each touch and the pass, set and attack
  from it. **Real flight** switches the white.
- **The better attack** (`court::shot`):
  - It starts at the better spot, at this attack's own pace, or as the player hits their better ones if this was softer (25 m/s at most).
  - It flies with the ball's own drag, at least 0.1 m over the tape and past the block.
  - It goes where the defenders have least chance, up to 0.5 s to spare and then safer inside the
    lines. It is slowed, to 9 m/s at the least, only as far as getting over the net needs.
  - If nothing gets past them all, none is shown and a note says so.
- **Everyone on court** (`setter/cast.rs`): both teams, in every tab, from the first moment of the play to
  the last. Before 2026-12-22 the other side came in only from the set, and three teammates never did.
  - Bodies are the rally's, the same file Reconstruction uses. If it hasn't been made, Predictive insights
    makes it, after the three close readings and the hall.
  - The receiver, setter and hitter use their close reading while it lasts, eased in and out of the
    rally's over 0.3 s.
  - Until the rally has been read, a grey-shirted figure in a made-up ready stance follows where each
    player's box went, and the key says so.
  - Someone not seen at a moment stands where they were last seen, rather than vanishing.
  - **Six a side at most, and no doubles**: the tracker can give one player two numbers. Two numbers on
    one side are made one when each was only guessed at while the other was seen, within 0.8 m, or 1.5 m
    if they'd make a seventh. A side can be fewer than six: in 1.mp4 one team plays with five.
  - Checked on 12 plays from three videos: 12 on court in nine, 11 in the three with that team of five;
    no doubles, no one missing at any moment.
  - With bodies turned off, everyone's skeleton shows in 3D. Over the video, only those of the touch do.
- **What a touch's page says, and in what order** (`ui/src/setter/insight.ts`, `Judged.tsx`, 2026-12-25). It
  used to give the same numbers three times (In numbers, the checks, Measured), with every check as large as
  the next and nothing to say where to start.
  - **Work on this first**: one check, with what to change and a drill. Then the names of the rest, in order.
  - **Order**: getting there, at the ball, then where it went, as each depends on the one before. Within each,
    the furthest past its limit comes first; equally far out, in the order they happen (feet before hands).
  - **How far out**: `Check::miss`, from 0 at the limit to 1 at as far as matters:
    - set: hands 0.2 s, forehead 0.15 m, knees 15°, follow-through 0.15 m, hip speed 1 m/s, shoulders 50°,
      height, distance off the net and place along it 1 m, time for the hitter 0.5 s;
    - receive: hip speed 1 m/s, wrists 0.2 m, height 0.3 m, from the target 3 m;
    - attack: a defender there 0.5 s sooner, 1.5 m from the better spot, 0.4 m lower.
    These are judgements, not taken from research. They set the order only, never whether a check passes.
  - **Nearly**: past the limit by less than a quarter of that. Shoulders turned 44° against a limit of 40° used
    to look as bad as hands that never came up. These come last, whichever part they are in.
  - **Against the better touch**: what they did, then what it led to, each as it was and as the better play has
    it. For a set this shows when they set off and stopped, which was measured before but not put side by side.
    Where they set off, stopped or had their hands up as soon as the better set or sooner, it says so rather than
    offering a later time as better.
  - **What it would have been worth**: the share of the court open to the hitter, or the sets a pass leaves.
    Said only for the whole touch going the better way and only where it gains 3 points or more. What one
    fix alone would gain isn't known, so it isn't said.
  - **Late hands, late start**: if the hands were late but the feet had stopped, and the setter set off 0.2 s
    or more later than the better set, that is said beside the hands.
  - **Every number** is there once, folded away.
- **Player choice**: one list covers receivers, setters and hitters. Choosing a player goes through
  their plays, on the part they played.
- **Limits**:
  - From the end line, depth is unreliable for the receive as well: some receives read 3 m behind the
    end line.
  - A player in the air is placed further off than they were, because only their feet are used.
  - Tips and hard hits are not told apart.
  - What each player can do is judged from the one match (see the next section).

### The better play fits the player, 2026-12-23

Until now every gold body had the player's height but the same running speed, run-up, angles and, mostly,
jump. Now each is fitted to what that player was seen to do, and shown beside it as **Fitted to (name)**,
with where each figure is from. `setter/athlete.rs` works it out, once per match and again when anything
it rests on changes.

- **Height**: the roster's, else the middle of the bodies read. A body read at the reader's lowest height
  says nothing.
- **Standing reach**: the roster's, else 1.28 of height (1.27 to 1.30 in three groups measured). The palm
  meets a ball 10 cm below the fingertips. The old hitter reached about 15 cm too low, and so was made to jump more.
- **Jump**: the middle of the best third of their jumps.
  - One camera reads how high the feet are and how long they are up separately. A jump counts only when the
    two agree within half as much again.
  - Jumps seen only from the box say just who jumps higher than the others, by half of what they show and at
    most 12 cm. Taken as they were, 1.mp4 (from the end line) gave a 1.70 m player 83 cm; now 45 cm.
  - Drawn towards what is usual in the match, worth four jumps, and that towards 45 cm.
- **Pace**: running and braking, from the jump, as higher jumpers sprint faster (r = −0.68 with 10 m time).
  Raised to what they were seen to run, if faster. Runs seen are nearly all slower than a full effort,
  so they never lower it. A jump of 54 cm is the old speed; 42 cm is 0.87 of it.
- **Hitting hand**: a vote over every attack and serve. Left needs two and a majority.
- **Hit speed**: the middle of the best third of their attacks, drawn towards the match's.
- **Used by**: the setter, receiver and hitter, and by every player when court is judged as covered or open.

Technique, from research (all of it on trained players, mostly college and national teams):

- **Pass** (Ridgway & Hamilton, 7 NCAA Division I women against 7 junior players; read in full): start, contact and end.
  Knees 135, 147, 159°; trunk 29, 20, 20° forward; upper arms 9, 51, 86° from hanging. The gold receiver used
  to be deepest, at 114°, as the ball was met; skilled passers are already straightening then.
- **A low ball** is met by bending lower, the trunk and arms following. This is geometry, not from a study.
- **Spike**:
  - Fuchs et al. 2019, 15 women, read in full: a long step of 1.18 m at 1.79 m tall; arms back to 111°; knees
    opening 65°, more for a higher jump (r = 0.82).
  - From abstracts and search extracts only: approach speed about 2.9 m/s in women and 3.75 in men (Fuchs), and
    knees 93° in men (Wagner 2009). The columns weren't labelled; the slower was taken as the women's.
  - Between those two groups, run-up speed and knee bend go by the player's own jump. The run-up is 1.62 of height
    (1.1 for a quick), 3.0 m for 1.85 m as before. The plant takes 0.3 s.
  - The hitter meets the ball at their own reach plus jump, not where this ball happened to be hit.
  - If no set gives the time for a full approach, they take a shorter one, down to half.
- **Set**: angles as before (Ridgway & Wilkerson). A quick set finishes with the elbows bent (one pilot study of one
  player). When the ball can only be reached lower, the setter now meets it there from bent knees; before, the gold
  setter was drawn at full height whatever the ball did. A jump set is met that much higher.

Checked on plays from 8.mp4, 7.mp4 and 1.mp4, with the gold bodies drawn side-on frame by frame.

Limits:

- It is one match: a player who never went flat out is taken as slower than they are.
- Few rallies have bodies read, so a player's figures get surer as more plays are opened.
- No player has a height or reach on the roster yet. Filling them in is the surest improvement.

### When each part starts and ends

- **Receive**: from the ball being struck over the net to the set.
- **Set**: from the pass to the attack.
- **Attack**: from the set to where the ball was next played or came down.
- **Overview**: from the ball being struck to the end of the attack.
- Nothing is added before or after (`spans` in `ui/src/setter/moments.ts`). Where the hit before or
  after wasn't seen, it shows 1.5 s before or 1 s after instead.

### Layouts

The Overview says how each team was laid out in the play, and usually is in the match
(`setter/layout.rs`, `ui/src/setter/Layouts.tsx`). It uses where everyone's feet were, so it needs no
bodies read.

- **Offence**, for the team with the ball:
  - **Serve receive**, as the serve is struck: how many stood 3.5 m or more off the net to pass,
    leaving out the setter. Five is a W, four a U, then three and two.
  - **Attackers**, as the ball is set: who was within 5 m of the net, and in which thirds of it.
  - **Cover**, as the ball is hit: how many were within 3.2 m of the hitter. The usual ways are three
    close and two deep, or two and three. A hit from over 4 m off the net isn't judged.
- **Defence**, for the other team, and for the team with the ball if it had just dug an attack: the
  block, and which system the three behind it are nearest.
  - **Perimeter**: wings 6.1 m off the net by the lines, middle back at 8.5 m.
  - **Middle-up** or **rotation**: one up at 3 m behind the block, two deep. It is a rotation when the
    one up came from the hitter's line, judged from where they stood as the ball was set.
- **In place**: whole within 1 m of a system's place, none by 3.5 m. Under half on average, it is "no
  clear system", with the nearest one named.
- **Through the match**: how often each was used, with the average pass for the receive, and for the
  defence how many attacks were kept up and how many were played within 4 m of the net. Under four
  judged, nothing is said. Who sets: 65% or more by one player is a 5-1, 70% or more by two a 6-2 or
  4-2, else no regular setter.
- **From coaching sources**: the systems, what each is good for, that the near line of cover should
  not be empty, and three distances (wings 20 ft off the net, the one up about 3 m, deep wings 1.5 m in
  from the line). **This app's own**: every other place and limit above.
- **Checked** by drawing the places over the video for over 30 layouts from 8.mp4, 1.mp4 and 7.mp4. That
  found, and fixed:
  - A hitter or blocker in the air looks further off than they are. Blockers are placed from 0.4 s
    before, and hitters along their line of sight, never outside the antennas. Attacks in
    8.mp4 with nobody in the block are now 2 of 30.
  - From the end line, opponents at the net were counted on the wrong side. Known teams now decide.
- **Limits**:
  - Nobody's row is known, so a 6-2 and a 4-2 can't be told apart, nor can a wrong order be seen.
  - Where a hundredth of the picture's height moves people over 0.8 m, as at the far end of 7.mp4, the
    layout is marked rough and nobody is told where to move.
  - It is only as right as the touches: a pass marked as an attack is judged as one.

Sources: [Coaches Insider](https://coachesinsider.com/volleyball/defensive-systems-article/),
[The Art of Coaching Volleyball](https://www.theartofcoachingvolleyball.com/breaking-down-rotation-defense/),
Human Kinetics on [the W](https://us.humankinetics.com/blogs/excerpt/creating-the-w-formation) and
[defensive places](https://us.humankinetics.com/blogs/excerpt/correct-positioning-key-to-volleyball-defense),
[hitter coverage](https://coachingvb.com/hitter-coverage-strategy),
[Hileno and others, 2018](https://pmc.ncbi.nlm.nih.gov/articles/PMC6006527) (abstract only) and
[offensive systems](https://en.wikipedia.org/wiki/Volleyball_offensive_systems).

## How the players move, 2026-12-22

- **The problem**: each body was fitted to 27 points a picture at a time. That gives where joints are,
  not how limbs turn, so forearms, hands, feet and the trunk were guessed, and the bodies looked stiff.
- **NVIDIA's GEM-X** now reads each player's whole stretch of video at once (`bodies/motion.rs`,
  `crates/vision/src/motion.rs`). It gives every joint's own turn, fingers included, and which feet are
  still. The code is Apache-2.0. The weights are under the NVIDIA Open Model License, their DINOv3
  part under Meta's (see docs/models.md).
- **Not chosen**: GVHMR and WHAM (research only, and need the SMPL body), SAM 3D Body (behind a sign-up,
  one picture at a time, so it jitters), InstantHMR (weights not for commercial use).
- **What is kept from before**: the first reading still finds each player, their size and their place.
  Then only the place and one size are solved for, against the picture, the floor, the balls played and
  gravity while in the air.
  - Turns are smoothed by how fast the joint moves: 45 ms at rest, 12 ms at full speed.
  - Still feet are held in place by bending the leg.
  - Hands meet on a forearm pass, and open on an overhead touch. The two are told apart by how high
    the hands are just before contact, not by the touch's name, as a set is often bumped.
- **Steady from every side**: one camera hardly sees distance, so small errors in the legs, with the
  feet held still, made players lurch towards and away from it. It didn't show as filmed, only when
  flying round. Now a planted foot counts for less, and a sudden change of speed for more, along the
  line of sight than across the picture. Short changes of speed along it, before and after:
  - 8.mp4, first rally: 0.128 to 0.055 m/s, and for player 2 0.15 to 0.05. Across the picture, 0.07.
  - 7.mp4: 0.123 to 0.036 m/s.
  - 1.mp4: 0.412 to 0.334 m/s. Nearly everyone fell to 0.03–0.09; one player behind the end line
    stayed at 1.44, probably two people sharing one number.
  - As filmed, players moved 0.16% of their height (0.67% at worst, 5% of the time). Planted feet slide
    a little more: 26 to 29 mm/s in 8.mp4.
- **When it isn't used**: the first reading is kept if the files are missing, without a graphics card,
  or for a stretch that lands over 9% of the player's height off the picture or 1.5 m from their place.
- **In the viewer** (`turns.ts`) the turns go straight to the avatar's bones, with a smooth curve between
  readings. The forearm takes half of the hand's twist, so wrists don't pinch.
- **Measured**, before and after, the middle player of each rally:

  | | 8.mp4, side-on | 1.mp4 |
  | --- | --- | --- |
  | Joints off the picture, of height | 1.85% to 1.60% | 1.95% to 1.90% |
  | Wrists off the picture | 1.23% to 1.16% | 1.58% to 1.45% |
  | Jerk, worst 5% of moments | 1078 to 730 | 916 to 669 |
  | Slide of a planted foot, typical | 20 to 29 mm/s | 27 to 29 mm/s |
  | Slide of a planted foot, worst 5% | 355 to 397 mm/s | 420 to 337 mm/s |

  "Off the picture" is against the 2D joints GEM-X itself found, which favours the new reading. No 3D
  joints are labelled, so how true the depth is hasn't been measured. 7.mp4, filmed from the end line,
  had no earlier reading to compare; its slide is higher (43 and 453 mm/s).
- **How much of a rally has it**: 92% of the readings in 8.mp4, 75% in 1.mp4, 80% in 7.mp4. Nearly all the
  rest are players out of the camera's view, whose movement is still made up and simpler.
- **Cost**: a 9 s rally takes 68 s to make instead of 29 s, once. The files take 3.7 GB.
- **Limits**: the gold "better" bodies in Predictive insights still move in the simpler way.
- Rallies and close readings made before this are made again when next opened.

### Feet, hands and mix-ups, 2026-12-22

- **The drawn body is what is judged now.** The foot figures above are of the saved points, which are
  rounded to a millimetre: at 30 pictures a second that alone reads as up to 30 mm/s. What shows is the
  avatar, which isn't built like the player, so by turns alone its feet and hands came out centimetres
  off.
- **Feet and hands go where the player's were** (`reach` in `avatars.ts`): the avatar's legs and arms are
  bent to get there, keeping which way the knees and elbows point.
- **A foot put down stays put** until it is lifted (`rooted` in `turns.ts`): slower than 0.16 m/s, near the
  floor, for 90 ms or more, within 5 cm of one spot. A foot slid further is let slide.
- **Hands stay clasped after a pass** for as long as they are seen together, instead of for a set time.
- **Mix-ups where players overlap** (`mended` in `bodies/motion.rs`): a body or arm that snaps away and back
  within 0.6 s, faster than anyone moves, was read off someone else, and is bridged. A player's own
  swings within 0.4 s of their touches are never treated so.
  - Not used: trusting the first reading where the two disagree. Of the eight longest disagreements looked
    at, the new reading was right in all eight.
- **Players out of view** had their shoes tipped by the wrong part of the foot; put right.
- **Measured on the drawn figures**, all players seen, typical and worst 5%:

  | | 8.mp4 | 1.mp4 | 7.mp4 |
  | --- | --- | --- | --- |
  | Slide of a planted foot, mm/s, before | 25, 109 | 19, 105 | 33, 130 |
  | after | 0, 38 | 0, 19 | 0, 61 |
  | Wrist from the player's, mm, before | 45, 77 | 37, 72 | 50, 87 |
  | after | 0, 16 | 0, 28 | 0, 17 |

  In the three rallies the mix-ups put right were a body spun round, an arm and a pair of arms.
- **Limits**: a mix-up longer than 0.6 s, or one that comes on slowly, isn't noticed.

### A clean hall, 2026-12-22

**You asked** for a floor with only volleyball lines on it, the same all over, nothing floating about,
walls and roof done likewise, and none of it blurred. This replaces the filmed hall of 2026-12-19.

- **Measured, then drawn.** The filmed pixels were the trouble: laid flat they brought the other
  sports' lines, smears behind whatever stood in the way, and blur wherever the camera was far off.
  Now `hall.rs` keeps only measurements, and `ui/src/reconstruction/surfaces.ts` draws from them, as
  sharp close up as far away.
- **What is measured**: where the walls are (as before), the floor's colour, which way its boards run, and
  each wall's one or two colours and the height they change at. At each height the commonest colour
  counts, so windows and shutters don't tint the wall. Walls painted alike share one height and the
  lightest colour seen; a curtain plainly different keeps its own.
- **Drawn**: strips of wood 7 cm wide in the floor's colour, a white court to the rule book's
  measurements, timber panels or paint, ribbed roof with beams and lamps, and a varnish that reflects the
  hall and players. Colours are shown 14% lighter than filmed, chosen by eye.
- **Lost on purpose**: doors, windows, scoreboards, barriers and bags. The roof is made up.
- **Depth Anything is no longer used**, as it only found things to cut out.
- Halls made before this are made again when next opened.
- Checked by eye on 8.mp4, 1.mp4 and 7.mp4. In 7.mp4 the left wall stands where the barriers are,
  nearer than the real one, as before.

### Hands on a pass, 2026-12-22

**You saw** hands crossing over as people dug, and wondered if the ball was hiding the arms.

- **Mostly it was ours**: around a pass both wrists were brought to nearly one point, but the hands kept the
  way each forearm pointed, so the arms made an X with the fingers through each other.
- **Now a pass has a real platform** (`clasped` and `clasp` in `bodies/motion.rs`): wrists side by side 7 cm
  apart, each on its own side, palms up and in, the left's fingers round the right's. That shape is made up,
  as fingers are too small to read; where the arms are is still from the video.
- **When an arm is hidden** by the ball, the body or somebody else, hands seen together both before and after the
  ball is played stay together between, where the better seen arm is. If both are plainly seen apart, they
  come apart, so one-armed saves stay one-armed.
- **At any other time** hands that are close can't go through each other (`part_hands`).
- **Measured** on 15 moments from 8.mp4, 1.mp4 and 7.mp4, everyone on court, 15,273 poses as drawn:

  | | Before | After |
  | --- | --- | --- |
  | Hands crossed | 72 | 0 |
  | One hand inside the other | 80 | 0 |
  | Forearms through each other | 65 | 0 |
  | Wrists off the picture while together, of height | 1.9% | 2.5% |

  The last is the price: about 1 cm, as two wrists can't be in one place. Other moments didn't change.
- **Limits**: it goes by the touches. A pass given to the wrong player, or not marked, isn't clasped, only kept
  from crossing. An arm hidden from before the pass until after it is still a guess.
- Rallies and close readings made before this are made again when next opened.

### Quicker reconstruction, 2026-12-22

**You asked** for less waiting when a reconstruction loads. Timed on this computer (RTX 5090), hall and
one rally from nothing:

| | Before | After |
| --- | --- | --- |
| 8.mp4, 9.4 s rally | 83 s | 36 s |
| 1.mp4 (4K), 6 s rally | 50 s | 26 s |
| 7.mp4, 3 s rally | 34 s | 17 s |
| Going on to the next rally, once it was prepared | as above, less the hall | 0.7 s |

- **The next rally is made while you watch this one**, one ahead and no more. It gives way to any rally you
  open and to an analysis. The 3D view kept over 270 pictures a second meanwhile; a slower card may
  notice it.
- **The hall is shown as soon as it is made**, while the players are still being read.
- **The first model reads 16 people at once** instead of one. Its file is saved for one, so the size is
  changed in memory as it is opened (`widen` in `pose3d.rs`); the file on disk is untouched.
- **The movement models are opened at the size they run at**, run side by side, and load during the first
  reading. If a small card has no room for that, they load after it, as before.
- **Cutting people out of the video** happens while the graphics card works on those before.
- **The hall's 48 pictures** are read up to 12 at a time instead of 4.
- **Results**: halls are identical. Bodies differ by rounding: joints by 1 mm in the middle case and 8 to
  16 mm at the 99th percentile; the most any player's place moved was 76 mm, in one picture. This alone has no rally
  made again.
- **What is left** is nearly all the movement models, which now keep the graphics card at 99%. Less than
  that would take reading fewer pictures or smaller models, at a cost in accuracy.

### Elbows, 2026-12-22

**You noticed** elbows weren't always where they should be, which matters most when looking at a receive.
There were four causes, all put right:

- **The drawn figure bent straight arms.** Its hands went where the player's were, but its shoulders didn't:
  most of the figures are broader and longer in the body than the players read, so their shoulders were 7 cm
  off, and an arm had to bend to reach. The figure now takes the player's trunk length, and each shoulder is
  put where theirs was (`grow` and `shoulder` in `avatars.ts`).
- **Nothing put elbows where they are seen.** GEM-X gives each joint's turn, and small errors add up from the
  hips to the hands. Both arms are now fitted through the whole stretch at once (`bodies/arms.rs`) to two
  separate readings of the picture, GEM-X's and RTMW3D's, with bones keeping their length. How far off a
  joint is, which one camera hardly shows, still comes mostly from GEM-X.
- **Joining the hands on a pass bent the arms.** It moved the wrists alone; #3 of the receives measured went from
  176 to 141 degrees. It is now part of the same fit, so the whole arm gives a little instead. Hands count as
  joined up to 14 cm apart and not at all from 24, and never when both readings plainly have them apart.
- **Reading a neighbour's arms.** Where the two readings part and later meet again, the one that strays from the
  straight way between, when the other doesn't, is left out (`one_player`). It is not a blanket trust in
  either: in the receives measured it was sometimes one that strayed, sometimes the other.

**Measured** within 150 ms of contact, by a third detector (RTMPose) that the fit never sees, on 24 receives and
digs from 8.mp4, 1.mp4 and 7.mp4 that weren't used in making it. Share of the player's height, typical and
worst tenth:

| | Before | After |
| --- | --- | --- |
| Elbow from where it is seen | 2.44%, 4.97% | 1.37%, 4.09% |
| Sideways off the arm | 1.22%, 3.16% | 0.50%, 1.57% |
| Wrist from where it is seen | 2.15%, 4.56% | 1.27%, 3.06% |

And the drawn figure, the usual one, against the player's saved body on the same 24, typical and worst 5%:

| | Before | After |
| --- | --- | --- |
| Shoulder off | 66, 116 mm | 0, 11 mm |
| Elbow off | 46, 117 mm | 6, 20 mm |
| A straight arm drawn too bent by | 21, 49 degrees | 0, 8 degrees |

- **Sets and attacks**, whose arms are fitted the same way, 8 and 16 of them: elbows from 1.74% to 1.10%, 3.90% to
  2.64% in the worst tenth. Of the 24, 21 got better, two stayed the same and one went from 0.5% to 1.3%.
- **A whole rally** of 8.mp4: arms move as fast as before and no more jerkily. One player's arms had been drawn
  up to 37 cm off, towards somebody behind, for 0.7 s; they now stay on them.
- **In depth** nothing real is labelled. On made-up receives with known arms, and errors like the real ones, the
  elbow went from 4.9 to 2.7 cm off, and its angle from 4.0 to 3.3 degrees (10.1 to 8.5 in the worst tenth).
- **The flat check in Technique** ("Arms straight at contact") was looked at and left: three detectors agree on that
  angle to about 3 degrees, 10 in the worst tenth, and it only complains below 150.
- **Limits**: an arm hidden behind the body or somebody else is still a guess. Where the tracking itself changes
  from one player to another, the arms go with it.
- Rallies and close readings made before this are made again when next opened.

## Metrics: Report and Technique together, 2026-12-23

**You asked** for the report and the analytics to become one screen called **Metrics**, with highlights and
insights, without the tabs for each skill. "Analytics" was taken to be **Technique**, the only other
button like Report on a match and the one Predictive insights opened from.

- **Highlights**: set scores and the five findings with most at stake, the six key numbers, who stood
  out (by points added), how the points were won, the chance of winning each set, two things to work on for
  each team, and the technique faults that came up most.
- **A short match** has too few rallies for those findings: 8.mp4, at 35, had none. Up to three of the biggest
  differences in how the two sides' points were won take their place. They are counts, not claims about chance.
- **Insights**: Predictive insights as part of the page (`Insights.tsx` without `onClose`), starting on the first
  play. From a touch in the technique viewer it opens on that play.
- **Left out** of a match and a team: the Attack, Receive, Set, and Serve and defence tabs with their court maps,
  rotation tables, the second table of figures, rallies by length, the skills radar and the players' side by side
  charts. `PlayerCharts.tsx` went with them.
- **Kept one click away**: a player's name in **Who stood out** opens their full page, with their attack, receive,
  set, serve, defence and technique. The Players screen is unchanged.
- **A team's Metrics** has no technique faults: asking would start reading poses in every match not yet read.
- **Printing** is of the highlights.

### Playlists and exporting video, 2026-12-23

**You asked** for the team tools beside the video, for Kept to go, and for playlists and an Export tab in its place.

- **The People tab is now Teams.** It names or clears a team, ignores it and adds players to it, saving each change
  as it is made. It runs the same code as Teams & names (`sides.tsx`, `name_players`), so the two can't disagree. Each
  person can also be moved to the other team or taken out of play. Date, season and practice stay in Teams & names.
- **Playlists belong to the library, not to a match**, so one can mix matches. A moment is a stretch of a video with
  the title it had when added; it doesn't change if the rally is corrected later. The same stretch isn't added twice.
- **"Add all" adds what the list shows**, so filters choose the section: a set, an action, a player or a team.
- **Kept moments** became playlists of the same name (`playlist.rs`), with their comments as notes. Their rows stay in
  the `marks` table, unused, so nothing is lost. Stars and drawing on the picture went with Kept.
- **Export** runs in the background and one at a time, with its progress shown and a way to stop it. A file is written
  under another name until it is whole, and your own match videos are never written over.
- **Pictures that need no work go straight through one FFmpeg**: only blurring and cutting to a shape need each picture
  here. A minute of 1080p at 60 a second took 14 s, names, score and ball included.
- **Moments that overlap are joined** unless you say otherwise: a pass, set and attack are seconds apart, and would each
  show the same play again.
- **Sizes never go above what was filmed.** "As filmed" reads the original, so a 4K recording exports in 4K though it
  is analysed at 1080p. The limit of 20 minutes is now 4 hours, so that a whole match fits.
- **An export draws the version in use**, imported or edited, so its score and names match the screen. Saved videos
  used to draw the app's own analysis whatever was chosen. Blurring still goes by the analysis, which found the people.
- **Videos of different shapes** in one playlist are fitted whole into the first one's frame; before, they were stretched.

### One location, and a plain top to Metrics, 2026-12-23

**You asked** for one location, the library, with the models in a folder called `models` in it, and for only Close at
the top of Metrics.

- **Models live in `library\models`.** Settings shows the library's folder alone; choosing another folder for the models
  is gone. The app moves models it finds in the old place, beside the library, when it starts. It is a rename, so nothing
  is copied or downloaded again, and models already in the library are never replaced.
- **A library opened from somewhere else** (tests, `VBALL_LIBRARY`) without models of its own uses the usual library's.
  `VBALL_MODELS` still points at others, for development.
- **Backups leave the models out**: they are 5 GB and can be downloaded or converted again.
- **Metrics lost** Print or PDF, the export of touches (CSV, Parquet, DataVolley), the three JSON buttons and How it works.
  The JSON buttons and How it works are still in the Version panel. Printing and the touches have no button now; the
  commands behind the export are still in the app.

### Reconstruction laid out like the match screen, 2026-12-23

**You asked** for Reconstruction's screen to match the main video page. It now has the same bar on top, rounded
picture with the score on it, side panel and deck, and runs the same buttons and score (`controls.tsx`).

- **The side panel** has Rallies, Actions (this rally's touches), Players and Bodies. Players and Actions are new
  there; Bodies used to open over the picture.
- **The marks above the slider** are the rally's touches in their team's colour, as rallies are on the match screen.
- **The score leaves out which side each team is on**, as that depends on where you are looking from.
- **Keys differ where they must**: W A S D, Space, Shift and the arrows move the view once it is clicked, so the score is P, not S, and arrows
  don't skip 5 seconds.
- **How to move about** is said for 7 seconds when the view changes, then only in Help. It was a line that never left.
- **Esc** closed the match as well as Reconstruction in a check against a stand-in for the app. It closes only
  Reconstruction now.

### Teams & names inside the panel, 2026-12-23

**You asked** for the teams to be handled in the panel, not on another page.

- **The Teams & names page is gone** (`Naming.tsx`). Its button shows the Teams panel beside the video, which now also
  has the date, season and practice. Nothing needs Save or Cancel: each change is saved as it is made.
- **"Use the surest guesses"** takes every name the app is sure of on a team in one press, as Save on the page did. Names
  it is less sure of are still offered one by one on each card.
- **Team guesses are kept while the panel is open.** Nothing is guessed once anything about a match has been saved, so
  setting the date first would have lost them.
- **The Teams & names button is gone too (you asked).** The Teams tab beside the video is the one way in; where this file
  says Teams & names, it means that tab.

### An ignored team is left out everywhere, 2026-12-23

**You asked** for an ignored team to go from the filters, boxes, Reconstruction and Metrics, and for a team that isn't
detected to be ignored to begin with.

- **A side is ignored by default** when it has no name and its colours match no team, while the other side is known
  (`season::ignored`). With neither known both count, or a first match would show no players at all. Unticking it is
  remembered (`kept_sides`), and the default itself is never stored, so it follows as teams are named.
- **The one filter left is named after your team.** It lists that team's touches only. The team picker in Actions goes.
- **Reconstruction still draws the ignored team**, as a rally with one side missing isn't what happened, but doesn't
  name, list or let you pick them. The map keeps their marks for the same reason.
- **Metrics keeps their team figures**, which yours are read against. Their players, plays, technique and advice go.
- **Date and season are gone from Teams (you asked).** What was saved before is kept. Practice stays.

### Insights looks like the rest of the app, 2026-12-23

**You asked** for the Insights section to match the rest of the program.

- **It uses the match screen's own parts**: its rounded picture frames, the bar with the slider, round Play button and
  icon switches, and the same tabs and drop-down lists (`Insights.tsx`, shared classes in `styles.css`). Nothing it works out changed.
- **The switches are named where there is room** and are icons below that, as on the match screen; pointing says what each shows.
- **Space plays after a click**, as on the match screen; a button reached with Tab is still pressed by it.

### Click a window to move about in it, 2026-12-23

**You asked** for each window's options beneath it, no legend, Whole / Team / Manual for the video, and keys that move
only the window you clicked, in Insights and in Reconstruction.

- **A click highlights a window and gives it the keys** (`steer.ts`): W A S D, Space up, Ctrl down, the arrows to look.
  A click anywhere else, or Esc, lets go, and Space plays again. The wheel is the same: it scrolls the page past a
  window that isn't highlighted.
- **Shift goes three times as fast** (changed 2026-12-24, see "Shift faster, Ctrl down").
- **Team** closes in on everyone on the side making the play. **Manual** is wherever you moved it: dragging, zooming or
  a key switches to it by itself.
- **The 3D view flies off from where it is** at the first movement key, whichever view was chosen.
- **The map is not one of them**: it is always from straight above.
- **In a player's eyes** in Reconstruction only the head turns, so Space still plays there.
- **With no legend**, the switch for each layer says what its colours mean when pointed at.

### Reanalyse, 2026-12-23

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Where **(you asked)** | Under "Local optimised flow" in "Set all steps to" | On the match's card | It is what makes the local flow |
| What it redoes | Every step, from the video. The playback copy and the poses of touches that come out the same are kept | Offering one step at a time | Each step is worked out from the ones before it |
| What is kept | Names, corrections, keyframes, the court and imported files | A clean start | They are yours, and are found again by where people stood, not by their number |
| Before it runs | Asks first and says how long it took last time. Refused if the video or the models are missing | Starting at one press | The old result is replaced, so it shouldn't go for nothing |
| While it runs | The old result goes once the models are loaded, and nothing is worked out from half the tracks | Keeping the old result beside the new until it is done | It is how a change of models already works; working out from half would be repeated with every part |

### Warm-up, breaks and the end of a match, 2026-12-23

**You asked** for these to be found, and for no rallies to be counted in them. Figures are in `RESULTS.md`.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| How they are told apart | Two balls in the air over this court, how full the court is, where people stand at the serve and how hard the ball is hit, each against what is usual in the same video | Fixed limits | Fixed limits lost 16 real rallies in a hall where the server was never in view |
| What is decided | Whole stretches of the video, never the middle of a rally | Each rally alone | One odd rally in a match is still a rally |
| When unsure | Count it | Leave it out | Losing a real rally is worse than keeping a false one |
| Rallies left out | Listed in Rallies as one row, with "Count them" | Hiding them | A mistake has to be seen to be put right |
| Putting it right | "Match starts here" and "Match ends here" in a rally's Details. Your word beats the app's | Striking rallies out one by one | A warm-up can hold dozens |
| Matches already analysed | Worked out again when the app starts, corrections kept | Waiting for Reanalyse | Only the last step changes, so it takes seconds |
| Files after a crash | Written through to the disk. Results blanked by a crash are worked out again from the tracks | Failing to open the match | A computer crash blanked 4.mp4's results on 23 December |

### The referee's whistle, 2026-12-24

**You asked** for the whistle to be learned in each match, held against the rallies found, and balanced with the
other signs, with the score as a weak one. Figures are in `RESULTS.md`.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Which whistle is ours | The pitch and loudness that keep time with the rallies in the picture | The loudest, or a fixed pitch | Other courts can be louder, and pitch differs from 2,770 to 3,680 Hz between referees |
| How the signs are joined | As likelihoods, over the whole match at once: picture, blasts, and how long rallies and waits last | Rules such as "a whistle starts a rally" | A missed or foreign whistle then can't make or break a rally by itself |
| When it isn't used | Unless it fits clearly better than the same blasts moved to 100 other times | Always | A wrong whistle is worse than none |
| What is learned in advance | How much the picture counts, how many blasts are quiet ones, and how long rallies last | A trained model | Six marked matches are too few to train on without fitting to them |
| The score | Only a check | A sign | It drifts by a few rallies a set, and no break needed it |
| What is kept | Only the tones, in the library and its backups | The sound | A few megabytes, and nobody's voice can be heard in it |
| Matches already analysed | Listened to when the app starts, and put together again | Waiting for Reanalyse | Takes seconds; a video that has been moved stays as it was |
| Corrections | Who won or served follows the nearest rally within 5 s. "Not a rally" doesn't | Dropping those past the new edges | The rallies' edges moved, and one of yours in 8.mp4 fell just outside |

### Matches without a whistle, 2026-12-24

**You said** some games may have no whistle. Figures are in `RESULTS.md`.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| How the picture alone got better | Train its finder on more matches, with the whistle showing it the rallies | Marking many more by hand | The whistle is right about 97% of the time, and halls differ more than marks do |
| How many finders | Four training runs, asked together | One | A single run lost about 17 real rallies in one stretch of 13 July |
| How long rallies last | Learned from the match, once 8 rallies are seen | One length for all | Professionals wait twice as long between rallies as a club does |
| When a whistle counts | At most 1 of 100 moved timings may fit as well, and the lead must be clear | Beating 24 moved timings | With 24, 3 of 240 whistles from other matches were taken for the match's own |
| Matches already analysed | Put together again when the app starts | Waiting for Reanalyse | Takes seconds |
| Matches you have corrected | Keep the rallies they had, until Reanalyse or a new court | The newer finder everywhere | You have looked at those; an update shouldn't add or take away any |

### Guessing who players are, and the Teams panel, 2026-12-24

**You said** the guesses were very bad and should get better with each person identified, and chose faces plus
body and clothes when asked. Figures are in `RESULTS.md`.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| What people are known by **(you chose)** | Face, body and clothes | Height and what they did | The old way was right about as often as chance. Heights shift by up to 9 cm between cameras |
| What is kept | Numbers for each view, on this computer, in no backup | Pictures | Nothing to look at if it leaks, and it can be read from the video again |
| Who is measured | Only players of a team that is named or known by its colours, and not ignored | Everyone in the video | Opponents didn't ask to be remembered |
| Under 18 | Faces never read; marking a team deletes those it had | Asking each time | It has to hold without anyone remembering it |
| Deleting a player | Deletes what was measured of them in every match of their team | Keeping it without a name | That is what deleting means |
| How it learns | Guesses are worked out afresh from every named match each time | Training a model on your players | A name given or put right counts at once, and a mistake leaves nothing behind |
| Pairing names with people | The best fit over the whole team, each name once | Closest first | Adding someone moves the others to their next best guess |
| "Looks like" or "not sure" | Sure only when alike enough that strangers seldom are, and well clear of the next name | Always sure | "Add all" uses only the sure ones |
| Someone known from another team | Offered only when the face is all but certain | Never, or always | Clothes say nothing there, and a wrong name from another team is confusing |
| A name already given | Listed under "Already added: same person", never guessed | Hiding it | It is still how two cards of one person are joined |
| When it is read | At the end of analysis, and when Teams is opened for matches that haven't been | Only on Reanalyse | About 10 s a match |
| Panel **(you asked)** | Ignore icon right of the team's box, the cross inside it, the guess chosen in a list with Add beside it | A tick box, a text box and a "Eugene?" button | |
| "Also on the team" chips | Gone | Keeping them | The list on each card shows the same names |

### Who won, on the match's card, 2026-12-24

**You said** 8.mp4 was on Auto but showed no winner, that the card's design wasn't great, and that a finished match
needn't say "Analysed". Figures are in `RESULTS.md`.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Who won, on Auto | Whoever is ahead when the recording ends: in sets, then in points of the last set | Three complete sets won | Games here are played to time, so no match had three, and Auto never named a winner |
| When it could be wrong | "Probably won" or "Probably lost", unless the same team wins with 90% certainty once each rally's own doubt is counted | Always saying it outright | The count can be a few points off, which turns a close game round |
| How far each rally is trusted | 90% at most, unless you said who won it | What the rally says of itself | 26 of 29 were right in 8.mp4, whatever they said |
| Level at the end | "Level", with the points | Guessing | Nothing says who won |
| On the card | The result and the points of each set, your team's first. Pressing it opens Auto, Won and Lost | A "Set result" button | There is something to read, not something to do |
| What you say | Beats the score. If they disagree, the points aren't shown | Showing both | "Won 13–22" makes no sense |
| Status **(you asked)** | Only while a match is waiting, being analysed, paused or failed | "Analysed" on every card | |
| Which score | The one from the version in use, as everywhere else | Always the app's own | 1.mp4 uses the file you brought in |

### Checking the whole app, 2026-12-24

**You asked** for the app to be tried out and anything broken or odd put right. Most were plain faults; these were choices.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Chance of winning the set, at 0-0 | Near even (55% in 8.mp4): both teams side out at the rate of the two together | Each at its own rate for the match | That used the result to guess the result: 8.mp4 started at 90% |
| An opponent with no name | Left out of "Against each opponent", and last in lists | All of them together as "Team 2" | They are different teams |
| Restoring a backup that fails part way | Everything goes back as it was | Stopping where it failed | Half of each library is neither |
| Restoring while a court is being looked for | Refused, with the reason | Waiting for it | The search would save its court over the restored one |
| Keys while Help, Metrics or the commands are open | Do nothing to the match behind | As if it were in front | Pressing Enter to close Help could change who won a rally |
| Free balls beside another version's findings | Kept as free balls in the app, still an attack in a shared file | An attack in both | The format has no word for one, and 5.mp4 went from 42 attacks to 69 |

### Looking around in Reconstruction, 2026-12-24

**You said** free look felt laggy. The view froze for 25 to 30 ms many times a second while the next rally was being
made on the graphics card. Measured on 3.mp4 and 8.mp4 with an RTX 5090.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| The analyser's place on the graphics card | Lowest: anything on the screen is drawn first | Just below normal; not making the next rally ahead | Just below normal still froze for up to 126 ms. A rally takes as long to make as before, 13.5 s, and comes out the same |
| Turning the view while nothing moves | Players and shadows are left as they are | Working them out again for each picture | The same picture for less work |
| Players' movements when a rally is opened | Worked out one player at a time | All at once | Changing rally froze the view for up to 0.35 s; now 0.06 s |

### Shift faster, Ctrl down, 2026-12-24

**You asked** for Shift to speed up moving about, and Ctrl to go down. It is the same in Reconstruction and in both
windows of Insights.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Speed without Shift | Steady | Speeding up by itself after a second, as before | Shift now says when to go faster. It is the same top speed, three times the usual, at once |
| Scrolling with Shift | Three times as far where it moves you; zooming is unchanged | No difference | Windows sends it as sideways scrolling, which did nothing |
| Ctrl with a letter while a view is highlighted | Does nothing but move, except Ctrl K | Left to the browser | Ctrl R, beside W A S D, would start the page again |

### A player on several teams, 2026-12-24

**You said** a player's page didn't account for being on more than one team. Kai, Angus, Brayden and Zane were each two
players with part of their matches.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Who is the same person | The same name on any team | Saying so by hand for each | Guesses at names already work so. Two people of one name need different names, such as "Angus B" |
| One name on both sides of a match | Two people | One | Nobody plays against themselves |
| Figures | All their teams together, with "Playing for" to see one | One page a team | The page is about the person |
| "The team" they are held against | Everyone in the matches of those teams | One of the teams | It covers the same matches as their own figures |
| Players with a team chosen | Their figures for that team | Their figures over all teams | The list is then about that team |
| A team's own page | Only its own matches, as before | | It is about the team |

### Units, formats and a player's matches, 2026-12-25

**You asked** for a metric option in Settings that measurements follow, the same for dates and anything else with a
format, and for a player's matches to be clickable, sortable and grouped by team, with every other tab over all teams
unless limited to one.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| Where units change | Only as something is shown | In the analyser | Everything saved stays in metres, and nothing is read again when the choice changes. The analyser's sentences have their measures rewritten on screen |
| Speeds | One choice, km/h to start with | Insights in m/s and the match in km/h, as before | The same ball had two different figures |
| Feet and inches | 6′ 2″, and tenths of a foot for places on court | 6 ft 2 in | "2 ft 6 in in from the left" |
| Heights on a roster | Typed or pasted either way, whatever is chosen | Only in the chosen units | 5'10" can't be taken for anything else |
| Exported files | Metres | The chosen units | Whatever reads them expects one unit |
| Opening a player from a list limited to a team | All their teams | That team | You asked for everything overall by default |
| The team limit | Beside the tabs, for all of them | At the top of the page | It is by what it changes |
| Back from a match opened on a player's or team's page | That page | The matches | It is where you were |
| A group's figures | Passes and attacks count each by itself | The average of the matches | A match with two passes would count as much as one with twenty |

### Several videos, one match, 2026-12-24

**You asked** for a way to group videos, so that their statistics are one match and the videos run together, with one
card split between them and an order that is easy to see and change.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| What a group is | A link between videos, with their order | A new video file joined from them | Nothing is copied or analysed again, and Ungroup puts everything back. A joined file can still be made under Export |
| Playing on | The next video is loaded while the last 30 seconds play | Loading it when the first ends | The picture goes over with a gap of about 0.03 s |
| Order to start with | By when they were filmed | The order they were picked in | It is nearly always right, and one press puts it back |
| Whether a set goes on | Judged by the score: it goes on if the set was unfinished and the points together make a set that can happen | By the time between the videos | The camera was off for 24 to 53 seconds whether a set had ended or not |
| Which team is which | By the teams' names, then by the colour of their kit | Always asking | Where the colours don't tell them apart clearly, it asks |
| Team 1 and team 2 | As the first video has them, for the whole match | As each video has them | One score needs one way round. The videos' own records aren't touched |
| Players | One player if the name and team are the same; anyone unnamed is "#4 · video 2" | Matching unnamed people by looks | Each video numbers people from 1, so the same number is not the same person |
| Seasons, teams and players | The group is one match | One match a video | That is what grouping is for. The rallies counted are the same |
| Corrections | Kept with the video they are in | Kept with the group | They stay right when the group is changed or undone |
| A card's picture | Side by side with numbers along a line; two rows from six videos | One picture with a badge | The order can be read without opening it |
| A card's Play button | One, beside the title, for the whole match | One on whichever video is pointed at, as before | You asked for only one (2026-12-25): it is one match. Pressing a picture still opens it at that video |

A player's Technique tab for a single match looked players up by a different number than the rest of Metrics did. Both
now use the same one, which a player in several videos needs.

### Auto play, and the ball during rallies only, 2026-12-25

**You asked** for an auto play option in Rallies and Actions, on by default, that turns off if you go somewhere that
isn't covered, and for the ball and its trail not to be drawn outside a rally.

| Decision | Chosen | Over | Why |
| --- | --- | --- | --- |
| What it plays | What the open list is showing, filters included, on through every video of the match | Every rally, whatever is listed | With "Attack" picked, it is the attacks you want one after another |
| What counts as covered | Exactly what it would play: a rally from 1 s before to 2 s after, an action from 2 s before to 2.5 s after | The whole rally an action is in | Anywhere else it would jump away from where you just went |
| When a move is judged | 0.4 s after the last one, or as the slider is let go | At once | Dragging, or pressing an arrow key a few times, passes over the waits on the way to another rally |
| Once it is off | It stays off, for both lists, until you turn it on. The next match opened starts with it on | On again when a rally is pressed | You asked for it to turn off, and a rally then plays by itself and stops, as before |
| Play before the first rally or between two | Goes to the next one listed | Plays the wait | Nobody moved there: that is where the video opened or was left |
| Play after the last | Begins again with the first | Does nothing | As any list that has been played through |
| With the side panel hidden | It goes on with the list last open | It stops | Hiding the panel makes the picture bigger, not the match longer |
| Under Teams, Playlists and Export | It rests | It goes on | Neither list is open there. A playlist, moments from Metrics, Loop and checking a rally keep their own order too |
| The ball | Drawn from a rally's start to its end, its trail only from where the rally began | A second or so either side | You asked for none outside. The other balls in the hall are found between rallies |
| Rallies marked "Not a rally" | No ball | As a rally | They aren't one |
| A video with no rallies found yet | The ball is drawn throughout | Never drawn | There is no telling where a rally is, and while it is analysed the ball shows how that is going |
| Exported videos | The same rule | Drawn throughout, as before | They show what the screen does. The 9:16 shape still follows the ball between rallies |

The boxes round players are still drawn between rallies: that is how people are named under Teams.

"Next" in Actions gave the same action again if the video was paused just before it. It now goes to the one after.
