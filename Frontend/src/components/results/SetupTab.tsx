import { useState, type ComponentType, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Card from "@mui/material/Card";
import Chip from "@mui/material/Chip";
import type { ChipProps } from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogContentText from "@mui/material/DialogContentText";
import DialogTitle from "@mui/material/DialogTitle";
import Divider from "@mui/material/Divider";
import Stack from "@mui/material/Stack";
import type { SxProps, Theme } from "@mui/material/styles";
import Tooltip from "@mui/material/Tooltip";
import Typography from "@mui/material/Typography";
import AccessTimeIcon from "@mui/icons-material/AccessTime";
import AutoAwesomeIcon from "@mui/icons-material/AutoAwesome";
import EditIcon from "@mui/icons-material/Edit";
import GridOnIcon from "@mui/icons-material/GridOn";
import LockIcon from "@mui/icons-material/Lock";
import PeopleAltIcon from "@mui/icons-material/PeopleAlt";
import RestartAltIcon from "@mui/icons-material/RestartAlt";
import ScoreboardIcon from "@mui/icons-material/Scoreboard";
import TimerIcon from "@mui/icons-material/Timer";
import { api } from "../../lib/api";
import { formatDuration, formatProcessedAt, PHASE_ONE_STAGES, PHASE_TWO_STAGES, STAGE_LABELS } from "../../lib/stages";
import type { Job } from "../../lib/types";

interface SetupCardProps {
  icon: ComponentType<{ sx?: SxProps<Theme> }>;
  title: string;
  description: string;
  chipLabel: string;
  chipColor: ChipProps["color"];
  chipIcon?: ReactElement;
  buttonLabel: string;
  // True while the step before this one in the chain isn't confirmed yet -
  // greys the whole card out and disables its button rather than letting it
  // navigate anywhere, with `lockedReason` explaining why on hover. Distinct
  // from the "Not set"/"Automatically determined"/"User modified" chip
  // states below, which are all about THIS step's own progress rather than
  // whether it's reachable at all.
  locked?: boolean;
  lockedReason?: string;
  onClick: () => void;
}

// Icon and title sit in their own centered row so they line up on their own
// baseline regardless of icon size - the description (and, before, this
// same icon at alignItems: "flex-start" against a two-line title) used to
// throw that off since a longer description made the row taller without
// the icon and title actually sharing a center line.
function SetupCard({ icon: Icon, title, description, chipLabel, chipColor, chipIcon, buttonLabel, locked, lockedReason, onClick }: SetupCardProps) {
  const card = (
    <Card variant="outlined" sx={{ opacity: locked ? 0.55 : 1 }}>
      <Box sx={{ p: 2.5, pb: 1.5 }}>
        <Stack direction="row" spacing={1.5} sx={{ alignItems: "center", mb: 0.5 }}>
          <Icon sx={{ color: locked ? "text.disabled" : "primary.main", fontSize: 28, flexShrink: 0 }} />
          <Typography variant="subtitle1" sx={{ fontWeight: 600, flex: 1 }}>
            {title}
          </Typography>
          <Chip size="small" color={chipColor} variant="outlined" icon={chipIcon} label={chipLabel} />
        </Stack>
        <Typography variant="body2" color="text.secondary">
          {description}
        </Typography>
      </Box>
      <Stack direction="row" sx={{ justifyContent: "flex-end", px: 2.5, pb: 2, pt: 0.5 }}>
        <Button size="small" variant="outlined" disabled={locked} onClick={onClick}>
          {buttonLabel}
        </Button>
      </Stack>
    </Card>
  );

  if (!locked || !lockedReason) return card;
  // Wrapped in a plain Box rather than putting the Tooltip directly on
  // Card - a disabled Button inside would otherwise swallow hover/focus
  // events before they reach the Tooltip (MUI's own documented gotcha),
  // and hovering anywhere else on a greyed-out card is exactly where a
  // user would look to ask "why can't I click this" anyway.
  return (
    <Tooltip title={lockedReason}>
      <Box>{card}</Box>
    </Tooltip>
  );
}

// Every stage the pipeline can report a duration for, in the order they
// actually run - player/ball tracking through action detection (phase one),
// then stats/dashboard/video (phase two). "recalibrate" is deliberately
// left out: it only ever exists on a job that's been recalibrated at least
// once, and reprocessing here always redoes the full phase one/two set
// instead, so showing it would just be a stray extra row most jobs never
// have.
const PROCESSING_STAGES = [...PHASE_ONE_STAGES, ...PHASE_TWO_STAGES];

// Shows how long each stage took (job.stage_durations_s, the same data
// StageProgress shows live while a job is actually running - see
// lib/stages.ts) plus a way to redo the whole thing from scratch. There's
// no per-stage reprocess: the backend doesn't support re-running just one
// stage in isolation (most stages downstream of ball/player tracking depend
// on that data), and a plain calibration change already has its own cheap
// path (CalibrationPanel's recalibrate flow) that doesn't need a full redo.
function ProcessingSection({ job }: { job: Job }) {
  const navigate = useNavigate();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [reprocessing, setReprocessing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const totalSeconds = PROCESSING_STAGES.reduce((sum, stage) => sum + (job.stage_durations_s[stage] ?? 0), 0);

  async function handleReprocessConfirm() {
    setReprocessing(true);
    setError(null);
    try {
      await api.redoJob(job.id);
      await api.processJob(job.id);
      // NOT navigate(`/game?job=${job.id}`) - that's the route this
      // component is already mounted on, so React Router wouldn't remount
      // anything: JobWorkspace's own job state (already fetched once as
      // "complete", which stopped its polling loop for good) never learns
      // about the fresh "processing" status, this dialog never closes, and
      // the Setup tab just sits there looking unchanged forever. /games is
      // a genuinely different route - it force-remounts, and its own
      // JobStatusChip is what actually shows live progress from here (same
      // pattern JobWorkspace.handleStartProcessing already uses to kick off
      // a fresh job's processing).
      navigate("/games");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setReprocessing(false);
    }
  }

  return (
    <Card variant="outlined" sx={{ p: 2.5 }}>
      <Stack direction="row" spacing={1.5} sx={{ alignItems: "center", mb: 0.5 }}>
        <AccessTimeIcon sx={{ color: "primary.main", fontSize: 28, flexShrink: 0 }} />
        <Typography variant="subtitle1" sx={{ fontWeight: 600, flex: 1 }}>
          Processing time
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Total: {formatDuration(totalSeconds)}
        </Typography>
      </Stack>

      {/* Always rendered (even with nothing to show yet, for a job
          processed before this field existed) so this reserves the same
          line height either way - conditionally rendering the whole
          element would collapse the gap before the stage list below. */}
      <Typography variant="caption" color="text.secondary" sx={{ display: "block", mb: 2 }}>
        {job.processed_at ? `Last ran ${formatProcessedAt(job.processed_at)}` : " "}
      </Typography>

      <Stack spacing={0.75} sx={{ mb: 2 }}>
        {PROCESSING_STAGES.map((stage) => {
          const duration = job.stage_durations_s[stage];
          return (
            <Stack key={stage} direction="row" sx={{ justifyContent: "space-between" }}>
              <Typography variant="body2" color="text.secondary">
                {STAGE_LABELS[stage] ?? stage}
              </Typography>
              <Typography variant="body2" color={duration === undefined ? "text.disabled" : "text.primary"}>
                {duration === undefined ? "Not run" : formatDuration(duration)}
              </Typography>
            </Stack>
          );
        })}
      </Stack>

      <Divider sx={{ mb: 2 }} />

      {error && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {error}
        </Alert>
      )}

      {/* Processing has no randomness in it - same video, same calibration
          in, same tracking/stats out, always - so it's not a "try again,
          maybe it tracks better this time" button. But unlike a plain
          recalibrate, reprocessing also clears the existing calibration
          itself (see jobs_router._reset_for_full_reprocess) rather than
          reapplying it, so "nothing changed" essentially never applies to a
          reprocess the way it does to, say, re-finalizing - there's always
          at least a fresh (uncalibrated) tracking pass to redo court setup
          against afterward. Steering the "just want to fix calibration"
          case toward the cheap path here, rather than after they've already
          opened the reprocess dialog, is what keeps that dialog itself
          focused on the one-way stuff (fresh player IDs) instead of
          re-explaining this distinction too. */}
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
        Processing is deterministic: given the same video and calibration, reprocessing always produces
        the same results. Reprocessing clears the current court calibration along with everything else, so
        if court calibration is the only thing that needs fixing, using the Court Identification step above
        is faster and leaves player names, groupings, and score corrections in place.
      </Typography>

      <Button color="warning" variant="outlined" startIcon={<RestartAltIcon />} onClick={() => setDialogOpen(true)}>
        Reprocess video
      </Button>

      <Dialog open={dialogOpen} onClose={() => (!reprocessing ? setDialogOpen(false) : undefined)}>
        <DialogTitle>Reprocess this video?</DialogTitle>
        <DialogContent>
          <DialogContentText>
            This re-runs every stage from scratch - player tracking, ball detection, stats, dashboard,
            and the annotated video - replacing the current results. It can take a while depending on
            video length; you'll be taken to a progress screen and can head back to the dashboard from
            there while it runs.
          </DialogContentText>
          <DialogContentText sx={{ mt: 1.5 }}>
            Court calibration, player names/groupings, and any score corrections are all cleared, not
            carried forward - tracking assigns fresh player IDs each run, so old names would otherwise end
            up attached to the wrong people, and calibration marked against the previous run has no
            guaranteed relationship to this one. All three will need to be redone from the Setup tab
            afterward - if calibration is the only thing you need to fix, recalibrating from the Court
            Identification step instead is much cheaper and keeps everything else.
          </DialogContentText>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)} disabled={reprocessing}>
            Cancel
          </Button>
          <Button color="warning" variant="contained" disabled={reprocessing} onClick={() => void handleReprocessConfirm()}>
            {reprocessing ? "Starting..." : "Reprocess"}
          </Button>
        </DialogActions>
      </Dialog>
    </Card>
  );
}

interface SetupTabProps {
  job: Job;
}

// The Setup tab's landing view: one card per setup step, each just a title,
// description, and a chip showing whether it's still the algorithm's
// unreviewed guess ("Automatically determined") or something a human has
// confirmed/edited ("User modified") - the actual work for all four happens
// on its own full page (Court Identification, Scoring Identification, Player
// Identification, Warmup Period), reached via the same
// /game/setup/<step>?job=<id> URL pattern.
//
// The first three are a strict chain, in this order, each locked until the
// one before it is confirmed by the user:
//   Court Identification -> Scoring Identification -> Player Identification.
// Scoring and player positions both derive from the court boundary, so that
// goes first to avoid doing the work twice against a boundary that's about
// to change. Player Identification comes last because it uses the confirmed
// sets: a set says which team is on which side of the net, which is what
// lets its side/set filter narrow a wall of detections down to the handful
// of people who can actually be on one side of the court at once.
export function SetupTab({ job }: SetupTabProps) {
  const navigate = useNavigate();
  const courtCalibrated = job.completed_stages.includes("court_calibration");
  const courtConfirmed = job.court_calibration_confirmed;
  const scoringConfirmed = job.scoring_confirmed;

  return (
    <Stack spacing={2}>
      <Alert severity="info">
        Every stat on this page is computed from the values below. They come from tracking and
        heuristics - not a human - so they <strong>can be wrong</strong>. It's OK to override any of
        them if something looks off; just expect stats to shift once you do. Work through the first
        three steps in order - each unlocks once the one before it is confirmed.
      </Alert>
      <SetupCard
        icon={GridOnIcon}
        title="Court Identification"
        description="Mark the court boundary and net position so tracking can work out where players and the ball are."
        chipLabel={!courtCalibrated ? "Automatically determined" : courtConfirmed ? "User modified" : "Requires confirmation"}
        chipColor={!courtCalibrated || !courtConfirmed ? "warning" : "primary"}
        chipIcon={!courtCalibrated || !courtConfirmed ? <AutoAwesomeIcon /> : <EditIcon />}
        buttonLabel={courtCalibrated && !courtConfirmed ? "View Detection" : "Manually override"}
        onClick={() => navigate(`/game/setup/court-calibration?job=${job.id}`)}
      />
      <SetupCard
        icon={ScoreboardIcon}
        title="Scoring Identification"
        description="Determine or correct the match score - who won each rally and how rallies group into sets."
        chipLabel={!courtConfirmed ? "Locked" : scoringConfirmed ? "User modified" : "Requires confirmation"}
        chipColor={!courtConfirmed ? "default" : scoringConfirmed ? "primary" : "warning"}
        chipIcon={!courtConfirmed ? <LockIcon /> : scoringConfirmed ? <EditIcon /> : <AutoAwesomeIcon />}
        buttonLabel={courtConfirmed && !scoringConfirmed ? "Review scoring" : "Manually override"}
        locked={!courtConfirmed}
        lockedReason="Requires confirmation of Court Identification"
        onClick={() => navigate(`/game/setup/scoring-determination?job=${job.id}`)}
      />
      <SetupCard
        icon={PeopleAltIcon}
        title="Player Identification"
        description="Assign names to detected players, merge duplicates, or ignore false detections - one set and side of the court at a time."
        chipLabel={!scoringConfirmed ? "Locked" : job.needs_player_id ? "Automatically determined" : "User modified"}
        chipColor={!scoringConfirmed ? "default" : job.needs_player_id ? "warning" : "primary"}
        chipIcon={!scoringConfirmed ? <LockIcon /> : job.needs_player_id ? <AutoAwesomeIcon /> : <EditIcon />}
        buttonLabel="Manually override"
        locked={!scoringConfirmed}
        lockedReason={
          courtConfirmed
            ? "Requires confirmation of Scoring Identification"
            : "Requires confirmation of Court Identification, then Scoring Identification"
        }
        onClick={() => navigate(`/game/setup/player-identification?job=${job.id}`)}
      />
      <SetupCard
        icon={TimerIcon}
        title="Warmup Period"
        description="Trim off pre-game warmup (or anything after the match) - footage, the video player, thumbnails, and every rally/stat outside that window are excluded everywhere."
        chipLabel={!job.warmup_confirmed ? "Not set" : "User modified"}
        chipColor={!job.warmup_confirmed ? "default" : "primary"}
        chipIcon={!job.warmup_confirmed ? undefined : <EditIcon />}
        buttonLabel="Set"
        onClick={() => navigate(`/game/setup/warmup-period?job=${job.id}`)}
      />
      <ProcessingSection job={job} />
    </Stack>
  );
}
