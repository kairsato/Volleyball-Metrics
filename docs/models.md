# Model cards

The app runs ONNX files listed in [`models/manifest.toml`](../models/manifest.toml). This page says
what each is, what it was trained on as far as is known, what its licence allows, and how well it
did **here**. Every accuracy figure is measured on the 1,055 hand-checked frames described in
[RESULTS.md](../RESULTS.md) (a hit is within 10 px at 1920 wide).

**All are in the "research" pack.** None is cleared for any use: the training data is not
described, has no stated licence or is for research only, or the licence is AGPL through
Ultralytics. None of the files is part of this repository or its installer.

## Ball

| Model | F1 (95% range) | Precision | Recall | Licence | Training data |
| --- | --- | --- | --- | --- | --- |
| vballnet-v4c | 0.706 (0.609–0.789) | 0.797 | 0.634 | MIT | Not described by the author |
| ravel-vb-013 | 0.677 (0.571–0.774) | 0.818 | 0.578 | MIT as published; AGPL may apply | Not described by the author |
| vballnet-gridv3 | 0.673 (0.560–0.774) | 0.815 | 0.573 | MIT | Not described by the author |
| previous-yolo26x | 0.659 (0.532–0.782) | 0.667 | 0.652 | AGPL-3.0 | Roboflow sets (CC BY 4.0) and this author's own footage |
| wasb | 0.636 (0.516–0.734) | 0.898 | 0.492 | MIT | Broadcast volleyball; no data licence stated |

The app uses them together (a position counts when two agree): F1 0.826 (0.746–0.893) with
`previous-yolo26x`, 0.769 (0.676–0.848) without it. **The target of 0.95 is not met.**

Known limits: a second ball from another court looks the same to every one of them; the earlier
detector had seen three of the four halls in the test, so its figures there flatter it.

## People

| Model | Licence | Training data | Accuracy here |
| --- | --- | --- | --- |
| rfdetr-large (the app uses this) | Apache-2.0 | COCO and Objects365, as published; not verified | **Not measured**: no player boxes are labelled |
| yolo26l | AGPL-3.0 | COCO | Not measured |

## Pose

Used for technique only, on whoever played the ball. 26 points of the body, the feet included.

| Model | Licence | Training data | Accuracy here |
| --- | --- | --- | --- |
| rtmpose-l-halpe26 | Apache-2.0 | COCO, AI Challenger, CrowdPose, MPII, sub-JHMDB, PoseTrack and Halpe, as published by OpenMMLab; some allow research only | **Not measured**: no joints are labelled. Looked over by eye on two matches |

Known limits: the joints of a player behind another can be the other's, so those touches are not
judged; fingers and the angle of a wrist are not found.

## Reconstruction

Used only to show rallies in 3D. `vball models` downloads all three.

| Model | Used for | Licence | Training data |
| --- | --- | --- | --- |
| depth-anything-v2-small | What stands on the floor | Apache-2.0 | Synthetic and unlabelled real pictures, as described by the authors |
| upernet-convnext-tiny | Telling floor from walls and things | MIT | ADE20K, which is for research use only |
| rtmw3d-x | Each player's body in 3D | Apache-2.0 | The cocktail14 collection of 2D and 3D pose sets; several carry research-only terms |

**Not measured**: no depth, floor or 3D joints are labelled. Looked over by eye on three matches.

## The rally finder

A small classifier, trained by `vball train-rallies` on matches whose rallies were marked by hand.
It holds weights only, no footage, but it is learned from real matches, so it is **not part of this
repository**: the app reads `rally.json` from `%LOCALAPPDATA%\org.vball.analytics\models`. Without
it no rallies are found, though you can still add them by hand. To train it on your own corrected
matches:

```powershell
vball train-rallies --corrected --library <your library>
```

A match counts once you have corrected anything in it: the rallies you took out and the missed ones
you added are learned from, and the rallies you left alone are taken as right. Keep the old file, and
compare the two on a match neither learned from before keeping the new one.

## Telling people apart

No downloaded model. A layer learned afresh from each video's own colours, positions and
movements (`crates/identity`). What it saves is described under "Privacy" in the README.
