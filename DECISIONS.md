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
| Face recognition **(for you)** | Not used | Using faces | Faces are sensitive data, and far faces are a few pixels |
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
| Suggesting who is who in a new video | Estimated height and what each person did; team by shirt colours | Face recognition, shirt numbers | No faces saved, and you said not to rely on numbers. **Accuracy not measured**: no footage has two matches with named players |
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
| The video | Boxes are still drawn on an ignored side | Hiding them | You still need to see who is where |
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
