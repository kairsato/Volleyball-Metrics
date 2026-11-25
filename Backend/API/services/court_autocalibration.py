"""Runs the trained court-keypoint model (Analysis/CourtDetection/
court_keypoints.pt) against a job's calibration frame to suggest a starting
calibration - see calibration_router.py's POST .../calibration/auto, the
only caller. Nothing else in this project loaded this checkpoint for
inference before this module; MachineLearning/mainTrainingModels.py only
trains it.

Measured directly against several already-confirmed jobs' real footage
before building this: the two net corners (net_left/net_right, this
pipeline's own middle_left/middle_right) were consistently accurate - under
~2.5% of the frame diagonal off the human-confirmed point. The two baseline
corners (baseline_left/baseline_right, this pipeline's far_left/far_right)
were similarly accurate whenever the true corner actually fell inside the
frame, but wildly wrong (13-77% of the diagonal off) whenever it didn't - a
keypoint model can only ever point at something visible in the image it's
given, and this pipeline's half-court scheme sometimes needs a baseline
corner beyond what a wide-angle lens captures at the near end. Confidence
alone doesn't reliably flag this either (one wrong baseline point scored
0.85). So this never produces a final calibration - only an UNCONFIRMED
suggestion (see calibration_router.auto_detect) for a human to check,
adjust if needed, and confirm through the normal panel, exactly like "Redo
Court Identification" leaves an existing one.
"""
from pathlib import Path
from typing import Optional

MODEL_PATH = Path(__file__).resolve().parent.parent.parent / "Analysis" / "CourtDetection" / "court_keypoints.pt"

# The model's own training-label order (see MachineLearning/datasetGather.py's
# CourtDatasets.KPT_NAMES) <-> this pipeline's calibration point names (see
# calibration.py's POINT_NAMES) - same mapping that module's own dataset-
# building code uses to fill in training labels from a source calibration.
KPT_ORDER = ["net_left", "net_right", "baseline_left", "baseline_right"]
CALIBRATION_NAME_FOR_KPT = {
    "net_left": "middle_left",
    "net_right": "middle_right",
    "baseline_left": "far_left",
    "baseline_right": "far_right",
}

_model = None


def _get_model():
    # Loaded lazily and cached at module level, same reasoning as
    # ActionDetection.actionDetection._load_action_detector - most requests
    # into this API never touch court auto-detection at all, so importing
    # ultralytics/torch and reading the checkpoint off disk up front on
    # every server start would be pure waste for them.
    global _model
    if _model is None:
        from ultralytics import YOLO

        _model = YOLO(str(MODEL_PATH))
    return _model


def detect_calibration_points(frame) -> Optional[dict]:
    """`frame`: a BGR image (e.g. straight from cv2.VideoCapture.read()),
    ideally the same calibration frame the manual flow shows (frame 0 - see
    CourtDetection.court.CALIBRATION_FRAME) so a saved suggestion lines up
    with what the human then sees to review it against.

    Returns {"points": {calibration_name: (x, y)}, "confidences": {calibration_name: float}}
    for the single highest-confidence court detected, or None if the model
    found no court at all in this frame."""
    model = _get_model()
    results = model.predict(frame, verbose=False)
    result = results[0]

    if result.keypoints is None or len(result.keypoints) == 0 or result.boxes is None or len(result.boxes) == 0:
        return None

    best = int(result.boxes.conf.argmax()) if len(result.boxes) > 1 else 0
    keypoints = result.keypoints.data[best].cpu().numpy()  # (4, 3): x, y, confidence

    points = {}
    confidences = {}
    for kpt_name, (x, y, confidence) in zip(KPT_ORDER, keypoints):
        calibration_name = CALIBRATION_NAME_FOR_KPT[kpt_name]
        points[calibration_name] = (float(x), float(y))
        confidences[calibration_name] = float(confidence)

    return {"points": points, "confidences": confidences}
