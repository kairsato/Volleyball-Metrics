# Results

Each figure says whether it was measured here, published by others, simulated or estimated.
Computer: RTX 5090, Ryzen 7 9800X3D, Windows 11.

## Ball models: accuracy (measured)

<!-- ball:start -->
Measured on 1055 hand-checked frames (H1: 263, H2: 264, H3: 264, H4: 264), hit = within 10 px at 1920 wide.

| Model | F1 | 95% range | Precision | Recall | F1 H1 | F1 H2 | F1 H3 | F1 H4 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| pool of all: two agree | 0.826 | 0.746–0.893 | 0.909 | 0.757 | 0.875 | 0.720 | 0.808 | 0.907 |
| pool without previous-yolo26x: two agree | 0.769 | 0.676–0.848 | 0.909 | 0.667 | 0.715 | 0.698 | 0.778 | 0.888 |
| vballnet-v4c | 0.706 | 0.609–0.789 | 0.797 | 0.634 | 0.713 | 0.672 | 0.633 | 0.808 |
| ravel-vb-013 | 0.677 | 0.571–0.774 | 0.818 | 0.578 | 0.627 | 0.674 | 0.596 | 0.807 |
| vballnet-gridv3 | 0.673 | 0.560–0.774 | 0.815 | 0.573 | 0.530 | 0.653 | 0.638 | 0.849 |
| previous-yolo26x | 0.659 | 0.532–0.782 | 0.667 | 0.652 | 0.946 | 0.459 | 0.480 | 0.733 |
| wasb | 0.636 | 0.516–0.734 | 0.898 | 0.492 | 0.512 | 0.464 | 0.732 | 0.814 |

Differences in F1, 95% range over the same resampled runs:

- pool of all: two agree minus pool without previous-yolo26x: two agree: +0.024 to +0.097
- pool of all: two agree minus vballnet-v4c: +0.063 to +0.188
- pool without previous-yolo26x: two agree minus vballnet-v4c: +0.014 to +0.116

The labelling screen suggested a position on 821 of these frames, and 667 labels are exactly that suggestion. This can favour the models that made it.

Reproduce: `cargo run --release -p vball-cli -- score`
<!-- ball:end -->

Reading these:

- **Target.** The brief asks for F1 0.95. Nothing here reaches it.
- **The earlier detector knows these halls.** It learned from other footage in H1, H2 and H3, so
  H4 is the only hall new to every model. Its 0.946 in H1 is not what to expect in a new venue.
- **Label suggestions** probably moved these figures little. On the labels not copied from a
  suggestion, 447 detections were within 10 px, 404 over 50 px away and 15 in between, so a
  few pixels of click position rarely decides a hit. 32 random accepted suggestions were all on
  the ball (checked by eye). No labelling without suggestions has been done to confirm this.
- **Second balls.** On 32 frames three or more models picked a different ball from the label. Both
  were real balls, so tracking will need to reject balls from other courts.
- **Frames within a run are near copies**, so the ranges above resample the 32 runs, not frames.

## Speed (measured)

<!-- speed:start -->
| Model | Job | Device | ms a frame |
| --- | --- | --- | --- |
| previous-yolo26x | ball | Cuda | 13.6 |
| ravel-vb-013 | ball | Cuda | 4.0 |
| vballnet-gridv3 | ball | Cuda | 3.0 |
| vballnet-v4c | ball | Cuda | 1.7 |
| wasb | ball | Cuda | 3.8 |
| rfdetr-large | players | Cuda | 10.1 |
| yolo26l | players | Cuda | 16.4 |

One frame at a time, FP32, including pre- and post-processing in Rust, excluding decoding.

Reproduce: `cargo run --release -p vball-cli -- run` then `score`.
<!-- speed:end -->

Treat these as rough. Two runs of the same build differed by up to 30% (V4c 2.4 then 1.7 ms).
The first call to each model is not timed. Decoding was 8.7 ms a frame, including starting
FFmpeg and seeking for each of 32 short runs, so it is not a throughput figure.

The table times each model on its own with CUDA. The app runs them side by side, on DirectML
by default; see the next section for whole-video times.

## Milestone 1: the app (measured)

Game 4 unless said: 863 s of 1080p60 HEVC, RTX 5090, four ball models and RF-DETR Large on the
people (every 5th frame).

### Whole-video analysis

| Graphics | Run from | Playback copy made alongside | Time | Times real time |
| --- | --- | --- | --- | --- |
| DirectML | the app | yes | 262 s | 3.3 |
| DirectML | command line | no | 264 s | 3.3 |
| CUDA | command line | no | 329 s | 2.6 |
| CUDA | command line | yes | 348 s | 2.5 |

- The first 9 s of video were ready 4.7 s after starting (DirectML, command line).
- The playback copy took 102 to 111 s and 0.83 GB. On a 30 s cut at its setting the picture
  scored SSIM 0.975 against the original.
- Peak memory of the analyser was 1.75 GB and stayed level (CUDA run; not measured on DirectML).
- A 60 s cut of 4K30 took 14.4 s on DirectML and 16.9 s on CUDA, without a playback copy.

### Does the pipeline give the measured accuracy?

The ball positions the pipeline saved for game 4 score F1 0.714 (precision 1.000, recall
0.555) on its 263 labelled frames, on both DirectML and CUDA. Milestone 0 gave 0.715 for the
same four models on the same frames. Over all 1,055 labelled frames the four models on
DirectML score 0.769, the same as on CUDA.

Reproduce: `vball analyse <game 4>`, then `vball check g4`.

### Stopping part way

The analyser was killed after 4, 33 and 61 s and then left to finish. All 96 saved segments
were byte for byte those of an uninterrupted run, with no FFmpeg process or half-written file
left. Tested on DirectML and on CUDA. In the app, killing the analyser starts it again.

### Speed targets

| Moment | Target | Measured here | Verdict |
| --- | --- | --- | --- |
| First part ready to watch | 2 min | about 5 s | Met. It is the first 9 s of video, not yet a rally |
| Two-hour 1080p60 match, RTX 4070 class | 30 min | about 36 min on the 5090 (calculated) | **Not realistic yet** |
| App ready after launch | 2 s | 0.30 to 0.44 s, empty library | Met. Large libraries untried |
| Response to a click | 100 ms | 3 ms (one switch) | Met |
| Seek | 200 ms | 95th percentile 22 ms on the playback copy, 83 ms on the original, while analysing | Met |
| Overlay on the same frame | exact | exact when paused or seeking; 7 of 4,500 frames one out during playback | Nearly |
| Apple M-series; no GPU; filtering a season | | not measured | |

The two-hour figure needs the dead time skipped. By the earlier project's rally labels, play
is 40 to 47% of games 1, 4, 5 and 6, so analysing only rallies might about halve it. That is an
estimate: there is no rally finder yet, and it will cost some time itself. Half precision and
batching are also untried. A two-hour match would also take about 15 minutes and 7 GB for its
playback copy (calculated).

The overlay checks use a generated video that spells each frame's number in its pixels, at a
steady and at an uneven frame rate. They show that the right data is chosen for the frame on
screen. During playback the webview's frame callback sometimes runs one frame late. They cannot
see whether the video and the overlay reach the screen in the same refresh.

### Interface

Dragging the position bar showed 33 new pictures a second while analysis ran. Nothing was cut
off sideways at 768, 1366 and 2560 px, light or dark. Not tested: the file and folder pickers
and drag and drop, which need a person; any platform but Windows; and what the Windows
webview itself sends over the network.

Reproduce: `npm run build` in `ui`, `cargo build --release --features vball-app/testing`,
then `npm run check-app -- --video <game 4>` in `ui`.

## Do the Rust ports match their references? (measured)

Same frames through the Rust code and through each author's own Python steps. This checks the
port, **not accuracy**: both sides can be wrong together. 1,584 frames for ball models, one
frame from each of 32 runs for players.

| Ball model | Both found | Neither | Only one side | Median apart | 95th percentile |
| --- | --- | --- | --- | --- | --- |
| vballnet-v4c | 1137 | 427 | 20 | 0.33 px | 1.38 px |
| vballnet-gridv3 | 961 | 604 | 19 | 0.13 px | 0.51 px |
| ravel-vb-013 | 1100 | 466 | 18 | 0.11 px | 0.33 px |
| wasb | 730 | 835 | 19 | 0.03 px | 1.68 px |
| previous-yolo26x | 1479 | 101 | 4 | 0.18 px | 0.35 px |

| Player model | Reference boxes | Rust boxes | Matched at IoU 0.8 |
| --- | --- | --- | --- |
| yolo26l | 658 | 667 | 649 |
| rfdetr-large | 479 | 484 | 478 |

Pixels are at 1920 wide. Reproduce: `training/.venv/Scripts/python training/parity.py`

WASB first differed on 130 frames, because it samples without the half-pixel offset of an
ordinary resize. Matching that brought it to 19.

## Player detectors

No accuracy: no player boxes are labelled. On the two frames inspected, both found the
players on court. YOLO26-L also boxed more small people on neighbouring courts, which
accounts for much of its higher count.

## Court fit (measured; how well points agree, not accuracy)

| Video | Points | From | Fit | Net predicted from floor alone | Camera (across, along, up) | State |
| --- | --- | --- | --- | --- | --- | --- |
| Game 4, end line | 16 | You | 4.9 px | 4 px off | 4.9, -3.4, 1.7 m | Confirmed |
| 16 Sep, side view | 8 | Earlier project | 13.1 px | 31 px off | -6.5, 8.9, 4.6 m | **Not confirmed** |

On the 16 September video the projected floor lines lie on the painted lines, but one net point
looks low and should be moved. The other three videos have no points yet.

Reproduce: `cargo run --release -p vball-cli -- court`

On **simulated** cameras with 1.5 px of click noise, the solver passes tests that require the
camera position within 0.3 m (end line) and 0.4 m (side), and within 0.8 m from half a court.
These are the limits the tests enforce, not measured errors.

Reproduce: `cargo test --release -p vball-geometry`

### Finding the court with no clicks (measured on development footage, 2026-12-17)

`vball court-auto` takes pictures from across a video, keeps each pixel's middle value so that people
drop out, and searches for the camera whose court best explains it: its net on white tape, its floor
lines on paint of one colour, the people seen standing on its court at a person's height, and a
camera that is a tripod's height with a wide lens. Reading the video takes about 5 s, the search
about 2 s.

How far the court it found is from the hand-placed one, over the lines and the net in the picture,
at 1920 wide (middle, and nine in ten). Only game 4 was placed by you; **the other seven were placed by
Claude and are themselves 20 to 40 px uncertain**, and one (16 Sep) was never confirmed. A court seen from
the other side counts as right, since a court looks the same from either end.

| g2 | g3 | g7 | g5 | 16 Sep | g1 | g4 (yours) | g6 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 26 / 109 | 23 / 117 | 31 / 355 | 60 / 209 | 75 / 489 | 87 / 213 | 142 / 154 | 205 / 292 |

So it lands on the court in all eight, mostly within about 25 to 60 px in the middle, but **it is
not accurate enough to trust**: on your own game 4 it is 142 px out, and on g6 it picked a camera
205 px out that scored higher than the hand-placed one (nine in ten of its points are 290 px out).
Hand-placed courts score about as well as the best found, so the score can't tell them apart: the
limits are that the floor lines of a hall with several sports painted on it are ambiguous, and that on
a low camera the far lines are under a pixel wide, so only the net and the people say how far away
the court is. The hand-set weights were tuned on these same eight videos, so even these figures are
**optimistic for footage it has not seen**.

In the app test on game 4 the court it found by itself had its six corner and net points 133 to 165 px
from the ones you placed, and was not confirmed until the test clicked Confirm. The test passed all 66 checks.

What would fix it: a second angle, a few seconds of the net's posts, or a model trained to find court
points. Until one of those is measured better, the app only proposes the court. **Nothing it finds is
confirmed or used until you have looked at it and pressed Confirm**, and the five clicks remain.

### Finding the court with no clicks, second version (measured, 2026-12-17)

What changed, each from looking at the pictures: the halls tape the volleyball court in **green or
blue** over the permanent black, white and yellow lines of other sports, and the first version let
whichever colour was commonest stand for the court, so it often locked onto basketball or badminton
lines. Tape now counts in full and any other colour half. Wrong courts also nearly all needed a
longer lens (0.44 to 0.54 of the picture's width) than the true ones (0.37 to 0.41), so a lens far
from 0.39 now costs score. All 400 people seen are used, not 120.

Same measure as above (middle, and nine in ten, in pixels at 1920 wide, against the hand-placed courts):

| | g4 (yours) | g5 | g6 | g7 | g2 | g3 | g1 | 16 Sep |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Before | 142 / 154 | 60 / 209 | 205 / 292 | 31 / 355 | 26 / 109 | 23 / 117 | 87 / 213 | 75 / 489 |
| Now | 21 / 57 | 19 / 39 | 8 / 25 | 48 / 97 | 15 / 106 | 26 / 49 | 82 / 184 | 153 / 614 |

On the six end-line videos the middle error (the median of the six) went from about 45 px to 20 px, and nine in ten
from about 210 px to about 55 px. **Not fixed:** the two videos filmed from high up at the side (g1, 16 Sep),
which are still 80 to 150 px out. **Read these with care:**

- The weights and the 0.39 lens were chosen by trying values on these same eight videos, so the
  figures are optimistic for a new hall, and a camera with a long lens will be pulled towards the
  wrong court.
- Changing a weight moves single videos by 30 px or more in either direction (the search is
  random and the best-scoring court is often not the truest), so differences under about 30 px
  between two runs mean nothing.
- The hand-placed courts are themselves uncertain. On game 4, yours, the net's left end sits 65 px
  left of the left post while the right end sits 50 px inside the right post, so the marked court
  may be about 60 px sideways of the real one near the net. Only the error figure was built on them.

It is still only a proposal. Nothing it finds is used until you confirm it.

### Finding the court on bad footage (measured, 2026-12-17)

`vball court-stress` takes the empty-hall picture and the people seen from each of the eight
videos and makes them worse in 14 ways, moving the hand-marked court to match where a change moves
it. A guess counts as found if it is within 40 px (middle of the court's lines, 1920 wide). The six
end-line videos, first guess, before and after (same code otherwise):

| Case | Before | After |
| --- | --- | --- |
| Dim, noisy, soft, flat, few or no people, extra false people (8 cases, 48 runs) | 75% found, mean error 34 px | 64% found, mean error 51 px |
| Picture tinted warm | 16% found, 33% within 80 px | 50% found, 83% within 80 px |
| Three grey blocks over the picture | 0% found (larger blocks, a harder test than the one after) | 50% found, 66% within 80 px |
| Tilted 3 and 7 degrees | 41% found | 58% found, middle error 87 px down to 34 px |
| Zoomed in 1.3x and 1.7x | 16% found | 33% found; 41% if the lens is known from earlier confirmed courts |

What to make of it:

- **The clean cases did not improve, and may be slightly worse.** The 75% to 64% change is within
  the run-to-run noise (it is mostly one video, game 6, flipping between a right and a wrong answer),
  but it is not an improvement. Do not read the table as "better everywhere".
- **The search is unstable.** On pictures that differ by a little noise the same video can come out
  5 px off in one run and 380 px off in the next. The scores of a right court and a court 1 to 2 m
  to one side differ by about one point, which a small change flips. This is why a single guess
  can't be trusted and the app now says how sure it is.
- **Side views (game 1, 16 Sep) are not found in any case** (80 to 150 px at best).
- The labels fit the same eight videos the weights were tuned on, so every number here is optimistic
  for a new hall. The hand-marked courts are themselves uncertain by tens of pixels.

How far to trust a guess (all runs, first guess, 112 runs): **Good** (score 22 or more and the
near-best courts within 35 px of it) was within 40 px 26 times in 29; **Unsure** 22 in 64 (and 35
within 80 px); **Poor** (score under 19) 2 in 19. When the first guess was not Good, one of the five
guesses was within 40 px 48 times in 83, so stepping through them is worth doing before marking by
hand. The cut-offs were chosen on these same runs (on an earlier build, where Good was 23 in 25), so
expect them to be a little less reliable on a new hall.

**Straight lines (2026-12-17, you asked).** Every court the search offers now has straight lines. It
still uses a lens bend while searching, then refits a straight camera to the same court points in
and a little around the picture. Forcing no bend during the search was tried and was much worse:
courts found within 40 px on the clean cases fell from 64% to 25%, zoomed from 33% to 0%, so the
search keeps the bend as a tool and only the answer is straightened. On the same 112 runs after
straightening, found-within-40-px was unchanged in every group (clean 64%, tinted 50%, blocked 50%,
tilt 58%, zoom 33%), because inside the picture the bend moves the lines by only a few pixels. The
straight court scores about 0.4 lower on median, so the Good and Poor cut-offs moved down by 0.5
(21.5 and 18.5); counted that way Good was within 40 px 24 times in 27, Unsure 23 in 52, Poor 3 in 33.
Courts you marked by hand are solved from their points each time, so they come out straight too
(without a fitted bend, hand-marked courts of 8 or more points fit a little less tightly).

Research that shaped this: current sports-camera calibration (PnLCalib, TVCalib, the SoccerNet
calibration winners) detects keypoints and lines with a trained network, fits many subsets of them
with RANSAC (using line crossings outside the picture) and refines the camera against lines. None
of that was run here: it needs marked courts in the thousands, and the open volleyball keypoint
sets found are small community datasets with no clear licence. Their finding that the lens
distortion term is fragile for narrow views matches what was seen here.

### Automatic placement and one-half editing, 2026-12-20

For each of Games 1–8, the previous detector and the updated detector used the same 31-frame
median image and person detections. The reference is the camera fitted to the reviewed external
analysis landmarks, with a 2.43 m net. The numbers are distances between corresponding projected
court and net points at 1920 pixels wide, allowing the two ends to swap. Each column uses the
first suggestion. In this run the detector had no prior lens estimate from other matches.

| Game | Previous median px | New median px | New 90th percentile px | Search rating |
| --- | ---: | ---: | ---: | --- |
| 1 | 74 | 8 | 28 | Good |
| 2 | 28 | 7 | 61 | Good |
| 3 | 24 | 6 | 12 | Good |
| 4 | 86 | 13 | 27 | Unsure |
| 5 | 17 | 12 | 19 | Good |
| 6 | 27 | 5 | 11 | Good |
| 7 | 12 | 5 | 13 | Good |
| 8 | 159 | 14 | 41 | Good |

The median of these rounded per-game medians fell from 27.5 to 7.5 px. The reference markings
have their own uncertainty. These games informed development, so the numbers measure agreement
on familiar footage. They cannot establish accuracy in a new hall. The 90th percentile shows
how a good central fit can still leave a substantial error elsewhere.

The new pass optimises the projected straight segments against image evidence. It checks for faint
green tape against the neighbouring floor, rewards agreement in both directions and reduces
the weight of an edge-on net. It checks plausible player heights and retries weak solutions
from standard sideline and end-line camera positions. The segment-fitting approach draws on
[TVCalib](https://arxiv.org/abs/2207.11709) and the use of camera constraints in
[BroadTrack](https://openaccess.thecvf.com/content/WACV2025/papers/Magera_BroadTrack_Broadcast_Camera_Tracking_for_Soccer_WACV_2025_paper.pdf).
The implementation uses the existing local person detector and a geometric search.

In `court-stress` on Games 1, 3, 4, 6 and 8, the first suggestion came within 40 px on
16 of 20 altered inputs. This included 4/5 dim, 4/5 blurred, 5/5 tilted by three degrees
and 3/5 zoomed by 1.3×. The largest miss was 113 px on zoomed Game 4. These are simulated
changes to cached pictures and boxes. Model detection on degraded video was not retested.

### One half of the court is enough (measured, 2026-12-17)

The screen now asks for one half only: the near end line's two corners, the two ends of the
centre line and one net top. Using just those five points from each hand-marked court, the whole
court it predicts (lines and net in the picture) is, against the full hand-marked court, within
3 px in the middle on game 2, 4, 5, 6 and 3 to 6 px on game 3 (nine in ten: 4 to 18 px), and 10 px on the 16 Sep
side view. The near corners were outside the picture in most of these. The attack line's two ends
(3 m from the net) in place of the end line are **not** enough: nine in ten were 28 to 56 px out, which is why the
old order of clicks, far corners and the near attack line, was dropped.

This compares a solve from five of the points against a solve from all of them, so it says the
geometry holds up when half is missing, not that any one click was in the right place.

### People are not worked out the same way twice (measured, 2026-12-17)

Working everyone out again on game 4 with the same court gave 19, 19, 20 and 18 people on four
successive runs. So the count of people, and therefore which cards are joined, can change when a
court is confirmed again. Cause not found. The app test no longer expects the same count after
working out again, only that clearing a name takes the join back.

### How few points (measured and simulated, 2026-12-17)

The screen asked for the two far corners, the two ends of the near attack line, and one net top
(replaced on 2026-12-17 by one half of the court: see "One half of the court is enough").

On game 4, against the court from all 16 points you placed, the court from those five is within
6.9 px nine times in ten, along the lines and net. **Which points matters more than how many**: the
middle one of all sets of four was 65 px off.

On simulated cameras with clicks up to 3 px out each way, nine tries in ten were within:

| End, low | End, high | End, off centre | Side | Side, low | Corner |
| --- | --- | --- | --- | --- | --- |
| 10 px | 13 px | 8 px | 4 px | 4 px | 14 px |

In the app test on game 4, clicking the five where you placed them, the unclicked points inside
the picture were predicted within about 10 px of your own marks. The two near corners, outside the
picture, were 13 and 32 px off. The court was ready about 0.2 s after the fifth click. This says
nothing about how precisely you will click on a picture shown smaller than it is.

Still simulated, 100 tries at each of the six cameras: no good set of clicks was refused; a net
click on the wrong spot was always refused; a floor click 70 px off was refused 64 to 85 times in
100. The rest gave courts 30 to 80 px off (middle value), which only your eye on the drawn lines
catches.

## Player identity: feasibility probe (measured, 2026-12-16)

One video (game 4, 863 s, one hall, 12 players). The question: can pieces of track be named from
appearance, with no shirt numbers? People found with yolo26l at 10 frames a second, joined only where
there was no doubt, then scored on randomly chosen pieces that had at least 4 clean crops.

The true names were given by Claude by eye from small crops, not by the user, and are least reliable
for the far team (matching black kit, seen through the net). The scripts are not in the repository.
Treat this as a test of the idea, not as the app's accuracy.

Share of pieces given the right name, with "one look per moment" applied, mean of 20 random choices of
which pieces the user names:

| Method | Names per person | Near half (191) | Far half (68) |
|---|---|---|---|
| Colour histogram | 1 | 87% | 51% |
| Person re-identification model (yolo26l-reid) | 1 | 77% | 38% |
| Colour, then a small layer trained on this video without names | 1 | 98.5% | 76% |
| Same | 3 | 99.6% | 86% |
| Same | 5 | 99.8% | 91% |

What the scored pieces cover: near half 68% of sightings (strict crops); far half 48% even when small
and partly hidden crops are allowed, 7% with strict ones. Naming the short and hidden pieces from
position and time is not built or measured. Also not measured: a second video (different clothes),
and how often a joined piece holds two people.

Seen in this video: one player pulled a long-sleeved top on about 13 minutes in (same shorts and shoes).

## Milestone 2: who is who (measured, 2026-12-16)

### Game 4, against names given by eye

15,472 sightings of 12 players, named by Claude by eye, **not checked by you**, and least reliable
for the far team (matching black kit behind the net). The bar for joining groups and the other
limits were chosen while looking at this match, so these figures flatter the method. The app was
given no names.

| Measure | Value | Range over 5 random starts |
| --- | --- | --- |
| Sightings under the number that stands for that player | 94.6% | 93.8 to 95.1% |
| Sightings under a number that belong to its main player | 97.9% | 97.3 to 98.0% |
| Named sightings the detector found | 98.5% | |
| People reported as playing, for at least 12 in the match | 14 | 13 to 15 |

"Stands for" assumes you give each of the app's entries the right name. Per player: the seven
near-side players 96 to 100%; far side from 96 to 99% for three, down to about 55% and 33% for the
other two, who are probably mixed up with each other or with an unnamed sixth.

| Change, in order | Right | Pure |
| --- | --- | --- |
| First version | 84.3% | 97.4% |
| Duplicate boxes and hidden feet no longer count as proof of two people | 86.3% | 97.6% |
| A little contrary evidence no longer keeps two groups apart | 94.8% | 97.6% |
| Never two places at once, no jumps | 94.6% | 97.9% |

### Game 7, another hall and day

The court was placed by Claude (points fit to 3 px). The app reported 15 people: 13 playing, in
teams of 7 and 6, and two others. Judged **by eye by Claude**, not scored: each of the 13 showed one
distinct person, and about 148 of 156 randomly sampled boxes (about 95%) showed the right one. The
sample was drawn before the two-places and jump rules were added.

### Faults

A jump is a move between two clear sightings, at most 1.5 s apart, that is longer than 7 m/s and the
measurement slack allow.

| Match | One person in two places (pictures) | Jumps |
| --- | --- | --- |
| Game 4, before the rule | 350 | 83 |
| Game 4, now | 0 | 0 |
| Game 7, before the rule | 430 | 66 |
| Game 7, now | 0 | 0 |

No faults means the answers are possible, not that they are right.

### Time

Analysing game 4, people described along the way, took 278 s (262 to 264 s before). Working out who
is who takes about 9 s for game 4 and 13 s for game 7, without reading the video again.

### People close to the camera

The app's four "not playing" entries for game 4 cover 187 s, against about 7,000 s for its 14
players. Looked at by eye, they are not all bystanders: they hold some footage of players, mostly
of people right by the camera whose feet the frame cuts off. Those boxes are not drawn on the video.
The likely cause, not tested, is that the clothing description is made in height bands, which a cut
off body shifts.

### In the app

`npm run check-app` with game 4 and its court passed all 33 checks: marking the court, people
appearing 10 s after it was confirmed (14 playing and 4 others, teams of 7 and 7), thumbnails,
naming, joining two entries by name, the name surviving a re-run, and undoing it. The whole video
took 279 to 291 s to analyse from the app.

Not measured: a match with names checked by you, how often spectators are counted as players,
footage with a warm-up or another game close behind, and names across videos.

Reproduce: `vball analyse <game 4>`, confirm the court, then
`vball identify g4 --truth data/m2/truth-g4.json`. The truth file holds names and stays on this
computer.


## Milestone 3: rallies and score (measured, 2026-12-17)

### Finding rallies

Against rallies marked by hand in the earlier project. A rally counts as found when a found stretch
and a marked one share at least half of the two together. The last column is the same test with a
rally finder taught on games 2 and 3 only, one hall.

| Video | Hall, view | Part in building it | Marked | F1 | Precision | Recall | Games 2 and 3 only, F1 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Game 2 | H1, end | taught from | 40 | 0.988 | 0.976 | 1.000 | 0.988 |
| Game 3 | H1, end | taught from | 42 | 1.000 | 1.000 | 1.000 | 1.000 |
| Game 6 | H2, end | taught from | 44 | 0.966 | 0.956 | 0.977 | 0.780 |
| Game 4 | H1, end | hall learned; looked at while choosing | 38 | 0.909 | 0.897 | 0.921 | 0.933 |
| Game 5 | H2, end | hall learned; looked at while choosing | 36 | 0.845 | 0.857 | 0.833 | 0.765 |
| Game 1 | H3, side | never used | 115 | 0.730 | 0.690 | 0.774 | 0.606 |
| 16 September* | H4, side | never used | 178 | 0.613 | 0.676 | 0.562 | 0.638 |

\* **Corrected 2026-12-23:** the 178 rallies of the 16 September video were not marked by hand. An older
model made them, and they include the warm-up and breaks, so its row says little about accuracy.

**In a hall it has not learned, expect roughly 0.6 to 0.8.** The one clean figure is 0.730, from a
side-on camera. A marked rally can begin up to about 3 s before the serve.

Reproduce: `vball rallies <id> --courts <courts file>`.

### Which end served

The score rests on this: whoever serves next won the last rally. The true end was read from the
pictures by Claude, **not checked by you**.

| Video | Right | Part in building it |
| --- | --- | --- |
| Game 2 | 39 of 40 (98%) | weights fitted on it |
| Game 4 | 36 of 38 (95%) | looked at while choosing what to measure |
| Game 5 | 34 of 36 (94%) | never used, another hall |

Before the weights were fitted it was 89% on game 4 and 85% on game 2. The app's own confidence does
not catch every mistake: on games 4 and 5 one wrong serve each is given with over 0.75 confidence.

Reproduce: `vball match <id> --courts <courts file> --serves data/m2/serves.json`.

**The score itself has no figure.** No final scores are recorded for this footage. A wrong serving
end gives the wrong winner for the rally before, and a missed rally loses a point.

### The match ball

Within 10 px at 1920 wide, on the hand-checked frames of each video. All these frames are from
rallies.

| Video | Two models agree, F1 | Match ball seen, F1 | With short gaps filled, F1 |
| --- | --- | --- | --- |
| Game 4 | 0.714 | 0.845 | 0.841 |
| Game 5 | 0.741 | 0.782 | 0.789 |
| Game 6 | 0.664 | 0.769 | 0.795 |
| Game 1 | 0.748 | 0.880 | 0.885 |
| 16 September | **0.887** | **0.833** | 0.831 |

Choosing the match ball by its flight helps on four videos and hurts on the 16 September one. Why
has not been looked into.

Reproduce: `vball check <id>`.

### Which end touched the ball

Who made a touch can only be right if the end is. Read from full-size pictures by Claude, **not
checked by you**. Touches whose end couldn't be told are left out, and those are the hard ones, so
the true figure is probably lower.

| Video | Right | Near end | Far end | Could not tell | Part in building it |
| --- | --- | --- | --- | --- | --- |
| Game 4 | 28 of 30 (93%) | 13 of 15 | 15 of 15 | 2 | used to build it |
| Game 5 | 16 of 17 (94%) | 8 of 8 | 8 of 9 | 0 | used to pick one limit |
| Game 6 | **42 of 46 (91%)** | 33 of 37 | 9 of 9 | 11 | never used |

The first version gave each touch to whoever was nearest the ball in the picture, and was right on
23 of 31 (74%) on game 4: near players stand in front of far ones. All four misses on game 6 are
players just in front of the net called far. A player at the net was read as far when the net's
lower tape passed in front of them; small pictures were misleading here.

### Touches and actions

**No accuracy figure for finding touches or naming the action: nothing is labelled.** 19 touches in
three rallies of game 4 were checked by eye by Claude. Most were real contacts. Faults seen: a toss
and the serve counted as two (since fixed), balls held by bystanders or on other courts, ceiling
lights taken for the ball, and some wrong actions. On game 6, 5 of 62 touches looked at (serves
aside) were not touches at all.

### Not tested

The brief's test for this milestone, right set scores for three unseen matches after your review in
under 15 minutes a match, needs you.

## Milestone 4: ball heights and speeds (2026-12-17)

### Simulated

Share of 90% ranges that held the true value, on made-up flights seen by a made-up camera.

| Camera | Contact height | Top height | Speed | Flights fitted | Typical top-height range |
| --- | --- | --- | --- | --- | --- |
| Behind the end line | 93.7% | 95.2% | 97.7% | 99.5% | 0.54 m |
| Side | 96.5% | 94.9% | 98.5% | 99.0% | 0.54 m |

The simulation assumes errors of its own: spin, a camera a little off (0.23°, 0.12 m, 1.5% in
focal length), touch times 25 ms out, 3.5 px of noise, a quarter of sightings missing, 2% wild,
and players placed 0.55 m out. **These are guesses about real errors. No height or speed here has
been checked against a measurement.**

Reproduce: `cargo test --release -p vball-events nine_in_ten -- --nocapture`.

### On the footage

| Video | Touches with a fitted flight | Serves measured | Middle serve speed | Middle contact height | Over the net |
| --- | --- | --- | --- | --- | --- |
| Game 2 | 100 of 171 | 14 of 41 | 53 km/h | 2.31 m | 3.38 m |
| Game 4 | 139 of 210 | 18 of 39 | 51 km/h | 2.53 m | 3.29 m |
| Game 5 | 103 of 170 | 16 of 35 | 39 km/h | 2.10 m | 3.39 m |

Stated ranges are typically 0.68 to 0.70 m wide in height and 9 to 10 km/h in speed. These are estimates
with no truth to compare against; they say only that the values are believable for social play.
Putting game 4's rallies, touches and flights together takes 1.3 s from saved tracks.

## Milestone 5: statistics and reports (2026-12-17)

### Figures

A six-rally set scored by hand matches every team figure (`cargo test -p vball-stats`). That tests
the arithmetic, **not** the touches it is given: on footage a figure is only as good as the
rallies, sides and actions under it.

### Jumps

18 of the 69 jumps found on game 4 (every fourth) looked at by Claude, not by you: **16 were
jumps**, two were a kneeling dig and a low step. How many jumps are missed is not measured, and no
jump height has been checked against anything.

### DataVolley files

The file written for game 4 opens in openvolley's Python reader (`pydatavolley` 2.3, which needs
NumPy below 2). Serves, attacks, kills, attack errors, aces and serve errors for both teams equal
the app's own. The brief names openvolley's R package, `datavolley`; R isn't installed here, so
**that check has not been run**.

## Milestone 6: seasons (2026-12-17)

### Filtering a season

30 copies of game 4 in one library (1,170 rallies), from the command line.

| Moment | Target | Measured |
| --- | --- | --- |
| Opening the team the first time | 200 ms | **5.2 to 5.4 s** (not met) |
| Opening it again while the app is open | 200 ms | 52 ms |

About 1.6 MB goes to the screen. The time the screen takes to draw it is not measured. These are
copies of one match, not 30 matches.

### Your time for a known team

**Not measured.** It needs a second match of a team whose players you have named. Naming three
players and two teams took the app 2.5 s to apply in a test, which says nothing about your time.

**How often the suggested names are right is not measured either.**

### Exported video

An 8 s video of two moments from game 4, with faces blurred, took 9 s to make wide (1920x1080) and
8 s tall (606x1080), loading the person detector included. Without blurring it took about 3 s wide
and 2 s tall.

### Blurring faces

Looked at by eye by Claude on six moments of one 6 s cut of game 4: no face was left uncovered.
The first version, which blurred only the people already tracked, left several bare. **This is one
clip in one hall**, so the app still asks you to watch an export before sharing it.

## Milestone 7: speed targets together

| Moment | Target | Measured | Verdict |
| --- | --- | --- | --- |
| First part ready to watch | 2 min | about 5 s | Met for video. The rally list appears when the analysis ends |
| Two-hour 1080p60 match on an RTX 4070 | 30 min | about 36 min on a 5090 (calculated) | **Not met** |
| App ready | 2 s | 0.3 to 0.4 s, empty library | Met |
| Click | 100 ms | 3 ms | Met |
| Seek | 200 ms | 23 ms (95th percentile) | Met |
| Overlay on the same frame | exact | exact paused; 7 of 4,500 one frame late while playing | Nearly |
| Filtering a 30-match season | 200 ms | 5 s first time, 52 ms after | Met only after the first time |

What limits the two-hour figure: every frame is analysed, including the time between rallies,
which is over half of a match. Skipping it might roughly halve the time (an estimate) and would
lose any rally the finder misses. Half precision and batching are untried.

## Milestone 7: installer and app test

The Windows installer (26 MB) was installed into an empty folder on this computer, the installed app
started and made its library, and uninstalling removed the folder and its entry in the list of
programs. **It has not been tried on a computer without the development tools**, and no video was
analysed from the installed copy.

`npm run check-app` with game 4 and its court passed every check: it analyses the video, then
drives marking the court, naming, review, reports and exports, playback, comparing two moments,
kept moments, videos of an under-18 team with faces blurred, the team screens, backup and restore,
deleting a player, and layouts at three widths. 73 unit tests pass.

## Which team served and won, from a camera at the side (measured, 2026-12-17)

Match 8.mp4 is filmed from beside the court, the net in the middle of the picture. Its flip
scoreboard is in view all the time, so its score is known: **22–13**. Serving team and winner of
each rally were read from the video and that board, for the 30 rallies up to 539 s (the last ones
include a rally that is really two, so are left out).

The match was worked out again with none of the corrections made by hand, and each rally's
serving team judged from the picture alone:

| | Serving end right | Winner right |
| --- | --- | --- |
| Before (weights fitted on game 2, an end-on view) | 27 of 30 | 25 of 29 |
| After (the ball's place along the court counts when the camera looks across it) | 29 of 30 | 26 of 29 |

- **One match, and read by one pair of eyes.** The rally at 162 s is still wrong; 150 s is wrong
  with it, as a winner is the next serve. Nothing here says how it does from another hall.
- **The rest of the winners are wrong because of the rallies, not the serves.** A rally the finder
  missed (368 s, 4 s long) and a stretch that isn't a rally (268 s) each turn the winner before them
  around. Both were fixed by hand in the library. Two rallies run together at 576 s.
- **End-on cameras are unchanged:** from an end the new reading is given no weight, so game 4's
  figures stand.
- **The map and 3D view** are now turned to look the way the camera does, and a key beside each says
  which team is which and where. Checked by eye on this match and on game 4.

Reproduce: not scripted. The checks were run through the app's own commands with a copy of the library.

## Why each point was won (measured, 2026-12-19)

The reason is read from who won the rally and the last touches seen. On match 8.mp4, the analysis
done here (34 rallies): 9 were over within two touches and are marked sure, 23 are marked as guesses
and 2 as not clear.

Claude looked at the ends of 11 of the rallies (four stills each, with the ball's path), **not
checked by you**. 3 couldn't be judged from stills. Of the other 8, 6 matched: all four serve
rallies and two longer ones. The two misses were a block whose touch wasn't found, and the ball's
bounce on the floor taken for a touch. Both read as "out or into the net", so that row is likely
over-counted. **One match, far too few rallies for an accuracy figure.**

- **Net touches are never guessed.** No method for seeing one from a single camera was found in the
  papers read, or tried here. They are counted once the user marks them.
- **In or out is not judged.** One camera gives no reliable landing point.
- **Sound doesn't help on this match.** Only 2 of 34 rally ends had a whistle-like tone near them.
- **Not tried:** reading the signals of the person at the net post who points to the winning side.

## Warm-up, breaks and after the match (measured, 2026-12-23, again with the whistle 2026-12-24)

`vball periods` on 15 recordings, against what Claude saw by watching them, **not checked by you**.

| What | Without the whistle | With it |
| --- | --- | --- |
| Real rallies left out by mistake | 0 of 982 | 0 of 1,011 |
| False rallies outside play, still counted | 13 of 94 | 11 of 65 |

- **The 11 left**: 1 in 1.mp4 (a practice toss at 19:36), 2 after the end of 5.mp4 in the test library's court
  for it, and 8 around time-outs in two professional sets.
- **Not used to build it at the time**: the professional sets. (Since later on 24 December the rally finder
  learns from them, so they are no longer a clean test.) No marked rally was lost, and all 7 long stoppages were
  found. The other recordings were looked at while building it, so their figures flatter it.
- **Made harder on purpose**, before the last rule and the whistle were added: no real rally lost with people
  missing, servers hidden, an end hidden or no ball seen. Cutting videos into 3-minute clips lost 2 of about
  1,261, and 6 or 12-minute clips none. **Adding made-up stray balls lost 23 of 633**, so a busy court next door
  is the weak spot.
- **Still wrong**: set numbers and scores don't use the breaks yet. On the two professional sets the rally
  finder also counts about 35 ball throws between rallies in each, which this doesn't touch.

Reproduce: `vball periods --library <library> --truth data/m2/periods.json`. It saves no match.

## Finding rallies by the referee's whistle as well (measured, 2026-12-24)

The app now listens for the referee. It learns each match's own whistle from what keeps time with the rallies
seen in the picture, so whistles from other courts don't count, and settles the rallies from both.

**Against rallies marked by hand.** A rally counts as found when it and a marked one share at least half of
the two together.

| Video | Marked | Before: found, false, F1 | With the whistle |
| --- | --- | --- | --- |
| Game 1 | 115 | 78, 29, 0.703 | 110, 6, **0.952** |
| Game 2 | 40 | 40, 1, 0.988 | 40, 1, 0.988 |
| Game 3 | 42 | 42, 0, 1.000 | 41, 1, 0.976 |
| Game 4 | 38 | 36, 3, 0.935 | 38, 0, 1.000 |
| Game 5 | 36 | 31, 5, 0.861 | 36, 2, 0.973 |
| Game 6 | 44 | 43, 2, 0.966 | 44, 2, 0.978 |
| All | 315 | 270, 40, 0.864 | 309, 12, **0.972** |

These matches were used to build it. The checks below say how much that flatters it.

- **Each match left out in turn** (in the prototype): mean F1 0.914 before, 0.977 with the whistle. Game 1, whose
  hall the picture's finder never learned, went from 0.703 to 0.934. The whistle alone gave 0.39: it helps only
  together with the picture.
- **Matches it was never tuned on**: 7.mp4, 8.mp4 and the videos of 20 July (morning) and 16 September. The two
  versions differ in 39 places. Claude judged each from the pictures without knowing which version said what:
  21 better, 11 worse, 7 the same. One number, how many blasts are quiet ones, was chosen after seeing one of
  these mistakes.
- **A match nobody had looked at** (two sets of the second video of 20 July): 19 places differ, judged the same
  way: 17 better, 1 worse, 1 the same. Three were hard to see; without them 14, 1 and 1.
- **Against a scoreboard**: 8.mp4 ended 22–13, so 35 rallies. The app finds 36: those 35 and the stretch at 268 s
  that isn't one. The rally at 368 s, missed until now, is found.
- **Not every referee can be used.** No usable whistle was found in the video of 13 July or in two professional
  sets, and four more have no sound. Those go by the picture alone: see the next section.
- **Made harder on purpose** (mean F1, 0.914 without a whistle): half of the whistles taken out 0.945, three
  quarters 0.931; sound a second late 0.981; 3 and 6-minute clips 0.958. **A second referee just as loud** all but
  cancels the gain, 0.917 to 0.926, and once cost Game 2 0.127.
- **The score is not used to find rallies.** It drifts by up to three rallies a set, and every break between
  sets is found without it. Better rallies do help the score: in the 16 September video set 1 now ends 25–20,
  21 seconds before the real break, where it used to end two minutes after it.
- **Time**: about 5 s a match, once.

Reproduce: `vball periods --library <library> --truth data/m2/periods.json --list`. The left-out, harder and
blind tests were scratch scripts and are not kept.

## Matches without a whistle (measured, 2026-12-24)

Some games have no whistle, no sound, or a referee who can't be heard. Three things changed for them:

- The finder that reads the picture was trained again, on four professional sets too and on matches where the
  whistle had shown where the rallies are. Four training runs are now asked together instead of one.
- Without a whistle, how long rallies and waits last is learned from the match itself.
- Another court's whistle is refused more strictly when a match has none of its own.

**Halls it has never seen.** Trained afresh each time with every match of one hall left out, and the sound taken
away. This is the fair guide to a new video. Mean F1:

| Matches | Trained the old way | Now |
| --- | --- | --- |
| Marked club matches (six) | 0.826 | **0.929** |
| of those, Game 1 | 0.668 | 0.884 |
| Professional sets (four) | 0.497 | 0.885 |
| With the whistle, club matches | | 0.968 |

- **13 July**, a hard video with no usable whistle: Claude marked 16 rallies in five minutes of it. In that test
  14 are found (11 before), F1 0.686 (0.562). Some false ones remain.
- **A match not trained on**, though its hall was, with the sound taken away: judged blind, 17 places. 3 right,
  6 false and 8 missed, against 1, 10 and 10 before sound was used. With its whistle: 8, 3 and 3.
- **With a whistle the new finder gains little**: over 58 places judged blind, 15 mistakes against 17. Its gain
  is for matches without. The picture now counts for more beside the whistle (0.1, was 0.07): on halls left out,
  that gave 0.968 against 0.953, and 0.933 against 0.918 with another match's whistles mixed in.
- **The six marked matches with their whistles**, now that the finder has learned from them: 313 of 315 found,
  8 false, F1 0.984.
- **Whistles of other matches.** Each of 15 matches was given the sound of 16 others: 240 false whistles.
  All but one were refused, and with another set of moved times all of them. The 12 usable whistles that belong
  to their match were kept both times.
- **Nothing real left out as warm-up or a break**: 0 of 1,082 with sound, 0 of 1,075 with all sound taken away.
  2 of 15 and 3 of 46 rallies outside play are still counted. The finder has learned from most of these matches,
  so this flatters it.
- **Your corrected match**, 8.mp4, would have gained a false rally at 562 s, 23–13. Matches you have corrected now
  keep the rallies they had, and it stays 22–13 with all 12 corrections.
- **Tried and dropped**: looking again for unsure rallies in long gaps. It added as many false ones as real.

The professional sets, 7.mp4, 8.mp4, 16 September and the morning of 20 July now train the finder. Only the second
video of 20 July is still a clean test.

## Guessing who players are (measured, 2026-12-24)

Six matches of two teams that you had named, 39 players in all. Each match was guessed as if it had no names,
from the other matches of the same team.

| Named matches to go by | Right | Marked sure, and right |
| --- | --- | --- |
| 1 | 34 of 39 | 33 of 33 |
| Up to 2 | 39 of 39 | 34 of 34 |
| All others (1 for Group Chat, 3 for Sky Breakers) | 39 of 39 | 37 of 37 |

- **Before**: height and playing habits got 8 to 13% for Sky Breakers, where chance is about 14%, and 57% for
  Group Chat.
- **The 5 misses with one match**: two players swapped, and three who weren't in that match.
- **2.mp4, which had no names**: all 7 guesses agreed with what Claude had worked out by looking at the pictures.
  **You haven't confirmed them.**
- **Few pictures of a face** (tried by leaving pictures out, in a prototype): 85% right with no faces, 89% with 1,
  93% with 2, 98% with 5, all with more.
- **Someone new**: 2% of players whose own name was left out were wrongly marked sure, and no opponents were. They
  are still given a guess, marked "not sure".
- **Weak spots**: only two teams were tested, and the limits were set on the same matches, so expect somewhat
  worse elsewhere. In different clothes and with no face to be seen, body and clothes say little.
- **Speed**: about 10 to 17 s a match, 56 pictures each.

Reproduce: `vball recognise <video> --library <library>` for each match, then `vball recognise --library <library>
--most 1`.

## Who won (checked, 2026-12-24)

Auto now names whoever is ahead when the recording ends. The nine matches in the library, two of them held against
the scoreboard in the picture:

| Match | On the card | Scoreboard |
| --- | --- | --- |
| 8.mp4 | Lost 13–22 | 13–22 |
| 1.mp4, from the file brought in | Level 22–25, 25–21, 11–11 | One set each, 10–11 in the third shortly before the end |
| 16 September | Won 25–20, 26–24, 14–5 | Not checked |
| 5.mp4 | Probably won 20–17 | Not checked |
| 6.mp4 | Lost 8–25, 5–8 | Not checked |
| 4.mp4 | Probably lost 18–20 | Not checked |
| 7.mp4 | Lost 18–25, 1–1 | Not checked |
| 2.mp4 | Lost 6–25, 5–5 | Not checked |
| 3.mp4 | Nothing, as no team is named | Not checked |

- **The app's own count of 1.mp4** ends 14–12 in the third set, where the board says 10–11: a few points off, which
  is why close matches say "Probably".
- **Weak spots**: 8.mp4 has 11 rallies checked by hand, so it is an easy one. The 90% was measured on that match
  alone.

## Several videos as one match (measured, 2026-12-24)

### Telling the teams apart by kit colour

Every pair of the nine videos in the library, 36 in all. The side that is yours is taken as the same team in each,
though it plays as two teams, Sky Breakers and Group Chat, and may have changed kit between evenings. The measure is how
much better the colours fit one way round than the other.

| Difference | Pairs | Right |
| --- | --- | --- |
| 0.03 or more | 12 | 12 |
| Less than 0.03 | 24 | 19 |

The largest wrong answer was 0.017, so the app decides by itself from 0.03 and asks below that. Pairs filmed on the
same evening, which are the ones likely to be grouped:

| Pair | Difference | Answer |
| --- | --- | --- |
| 2.mp4 and 4.mp4 | 0.156 | Right |
| 2.mp4 and 3.mp4 | 0.119 | Right |
| 3.mp4 and 4.mp4 | 0.110 | Right |
| 5.mp4 and 6.mp4 | 0.050 | Right |
| 7.mp4 and 8.mp4 | 0.001 | Right, but too close, so it asks unless the teams are named |

- **Weak spots**: the limit was chosen on these same pairs. All 12 that pass it have the teams the same way round in
  both videos; the 14 where they are swapped never got above 0.012, so those will be asked about.

### Playing and counting them as one

Tried in the app on a copy of the library, with 2.mp4, 3.mp4 and 4.mp4 as one match, 7.mp4 with 8.mp4, and 5.mp4 with
6.mp4:

- **Playing on** from one video to the next left a gap of 32 ms, about one picture, with the boxes still drawn.
- **Counting**: 41, 42 and 38 rallies became one match of 121, in four sets: 6–25, 6–4, 18–24 and 19–19. The video
  with the fourth set stops at 19–19, and the second set has only 10 points on film.
- **Score carried on**: 7.mp4 stops at 1–1 in the second set and 8.mp4 goes on from there to 14–23, with its teams
  turned round to match.
- **Season**: grouping 7.mp4 and 8.mp4 took the team from 4 matches to 3, with the same 312 rallies. Ungrouping gave
  8.mp4 its own score back, 22–13.
- **Exporting** the seconds around both joins gave one file of 48 seconds with sound, and the score drawn on it went on
  to sets 3 and 4. The whole 44 minutes were not exported.
- **Not tried**: groups of more than three videos, videos from different cameras, and a video stopped in the middle of
  a rally.
