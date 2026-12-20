# Library, model and licence check

Checked 16 December 2026 against the projects' own pages. "Not verified" means the
page did not say or was not read.

## Libraries

| Item | Found |
| --- | --- |
| Tauri | 2.13.1 stable; 3.0.0-alpha.7. MIT or Apache 2.0 |
| `ort` | 2.0.0-rc.15 (ONNX Runtime 1.31), no stable 2.0. MIT or Apache 2.0 |
| `ultralytics-inference` | 0.0.70, pins `ort =2.0.0-rc.15`. AGPL-3.0 |
| `usls` | crates.io 0.2.0-alpha.3 pins `ort` rc.11; GitHub main pins rc.13. MIT |
| `mistral.rs` | README lists Gemma 4 with image and video. MIT |
| `ez-ffmpeg` | 0.20.1, FFmpeg 7.1 to 9.x. MIT, Apache 2.0 or MPL 2.0 |
| `rsmpeg` | 0.18.0, last published August 2025, FFmpeg 6 to 8. MIT |
| Tauri events | Documented as not for high throughput; channels recommended |

## Models

| Item | Terms found |
| --- | --- |
| Ultralytics YOLO26 | AGPL-3.0, including trained weights (vendor's statement). YOLO27 announced, not released |
| RF-DETR | Code, N/S/M/L detectors and keypoint preview Apache 2.0. Atto, Femto, Pico, XL, 2XL detectors PML 1.0 |
| SAM 3.1, SAM 3D Body | SAM License, gated download |
| Depth Anything 3 | Code Apache 2.0. Large and Giant weights CC BY-NC 4.0; Base, Small, Mono-Large, Metric-Large Apache 2.0 |
| V-JEPA 2.1 | Code mostly MIT; weight licence not stated |
| WASB | Code MIT; volleyball weights published; training data licence not stated |
| VballNet, RAVEL | MIT, stated to cover the ONNX files. Training data not described |
| BlurBall | MIT; table tennis weights only |
| PARSeq | Apache 2.0 |
| PP-OCRv6 | Exists (PaddleOCR 3.7.0). Code Apache 2.0; weight licence not stated |
| GTA-Link | MIT |
| Deep-EIoU | Not verified |
| STES (`spot`) | README says BSD-3; no checkpoint link; VNL data terms not stated |
| T-DEED | GPL-3.0 |
| FOOTPASS | Repository Apache 2.0; README says annotations and baselines CC BY-NC 4.0 |
| Gemma 4 | Licence not verified |

## Datasets

| Item | Terms found |
| --- | --- |
| SportsMOT | CC BY-NC 4.0, no redistribution |
| MultiSports | CC BY-NC 4.0 |
| VolliQ | CC BY-NC-SA 4.0 |
| Roboflow sets used by the earlier project | CC BY 4.0 |
| openvolley `datavolley` | Licence name not verified |

## Papers

| ID | Found |
| --- | --- |
| 2610.38358 | Volley3D. Hand-anchored ball flight from one broadcast camera. No code released |
| 2605.01234 | TT4D, table tennis. Lifts the whole 2D track to 3D, tolerates missed detections |
| 2606.28389 | SoccerNet 2026 report. Keeps events two models agree on, drops the rest |
| 2606.13033 | Selective mask propagation with SAM 3, opened on near-tied track assignments |

## Volleyball projects

- [volleyball-analysis](https://github.com/DL-Volleyball-Analysis/volleyball-analysis) (MIT): on
  gym footage, F1 at 10 px was 0.527 for published WASB, 0.859 for VballNet V4c and 0.946 for
  WASB fine-tuned on gym data. No public weights of its own.
- [fast-volleyball-tracking-inference](https://github.com/asigatchov/fast-volleyball-tracking-inference)
  (MIT): on its beach test set, F1 0.902 (V4c) and 0.867 (GridV3). Its script assumes a
  768x432 grid for GridV3 while the model file says 1024x576; read the shape from the model.

These figures are published by those projects, not measured here.

## Added for milestone 1

Licences as declared by the packages installed on 16 December 2026.

| Package | Version | Licence |
| --- | --- | --- |
| tauri, tauri-build, tauri-plugin-dialog | 2.13.1, 2.8.1, 2.9.0 | Apache-2.0 or MIT |
| rusqlite (bundles SQLite, public domain) | 0.44.0 | MIT |
| arrow-array, arrow-ipc, arrow-schema | 60.2.0 | Apache-2.0 (arrow-array: and MIT) |
| ts-rs; win32job | 12.0.1; 2.1.0 | MIT; MIT or Apache-2.0 |
| react, react-dom; Radix slider and switch | 19.3.1; 1.6.4, 1.4.4 | MIT |
| tailwindcss, vite | 4.3.5, 8.4.4 | MIT |
| typescript, playwright-core (development only) | 7.0.2, 1.66.0 | Apache-2.0 |

All can be included in an AGPL-3.0 program.
