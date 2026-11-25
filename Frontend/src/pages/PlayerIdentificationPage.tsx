import { useEffect, useState } from "react";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import ArrowBackIcon from "@mui/icons-material/ArrowBack";
import { Navigate, useNavigate, useSearchParams } from "react-router-dom";
import { api } from "../lib/api";
import type { Job } from "../lib/types";
import { UnidentifiedPlayersSection } from "../components/results/UnidentifiedPlayersSection";
import { ToolPageSkeleton } from "../components/Skeletons";

// Same viewport-fit approach as ResultsView.tsx/ScoringDeterminationPage.tsx
// - the page itself never scrolls, only the tiles area below the controls
// does once it's taller than what's left (see UnidentifiedPlayersSection).
const APP_BAR_HEIGHT_PX = 64;
const PAGE_PADDING_PX = 40; // matches AppContent's `p: 5` (5 * 8px) in App.tsx
const PAGE_CONTENT_HEIGHT = `calc(100vh - ${APP_BAR_HEIGHT_PX + PAGE_PADDING_PX * 2}px)`;

interface PlayerIdentificationPageProps {
  onJobUpdated: (job: Job) => void;
}

// Player Identification - the last of the Setup chain's three steps (see
// SetupTab.tsx): just a "back to results" header plus the unidentified-
// players resolve area filling the rest of the page. Unlike the old combined
// Setup page, there's no video preview here: naming/merging/ignoring
// detections doesn't need it, and dropping it leaves the whole page for the
// player grid instead of splitting it in half.
export function PlayerIdentificationPage({ onJobUpdated }: PlayerIdentificationPageProps) {
  const [searchParams] = useSearchParams();
  const navigate = useNavigate();
  const jobId = searchParams.get("job");

  const [job, setJob] = useState<Job | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  useEffect(() => {
    if (!jobId) return;
    api
      .getJob(jobId)
      .then(setJob)
      .catch((err) => setLoadError(err instanceof Error ? err.message : String(err)));
  }, [jobId]);

  useEffect(() => {
    document.title = job ? `${job.original_filename} · Player Identification` : "Player Identification";
    return () => {
      document.title = "Volleyball Metrics";
    };
  }, [job]);

  function handleJobUpdated(updated: Job) {
    setJob(updated);
    onJobUpdated(updated);
  }

  // One server-side call rather than the read-clear-unconfirm-finalize
  // sequence this used to drive from here. That sequence could only clear
  // what was already on screen, left a half-reset behind if the tab was
  // closed part-way, and - because it finished with finalize - reprocessed
  // stats and video over the OLD identities instead of working them out
  // again. See jobs_router.reset_players for what the reset now re-runs and
  // why the court is central to it. It clears the "confirmed" sign-off
  // too, which would otherwise leave the Setup tab reading "Done" with
  // nobody named.
  async function handleRedoPlayers() {
    if (!jobId) return;
    setActionError(null);
    try {
      onJobUpdated(await api.resetPlayers(jobId));
      navigate(`/game?job=${jobId}`);
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    }
  }

  if (!jobId) return <Navigate to="/games" replace />;
  if (loadError) return <Alert severity="error">{loadError}</Alert>;
  if (!job) return <ToolPageSkeleton />;

  if (job.status !== "complete") {
    return (
      <Box sx={{ maxWidth: 560 }}>
        <Alert severity="warning" sx={{ mb: 2 }}>
          This video hasn't finished processing yet, so player identification isn't available.
        </Alert>
        <Button variant="contained" onClick={() => navigate(`/game?job=${jobId}`)}>
          Back to game
        </Button>
      </Box>
    );
  }

  // The last link of the Setup chain (Court Identification -> Scoring
  // Identification -> Player Identification, see SetupTab.tsx): locked until
  // the step before it is confirmed by the user, rather than the softer
  // "here's a warning dialog, use your judgment" this used to be. Player
  // positions are calculated from the court boundary - in practice a wrong/
  // unreviewed court definition silently poisoned them, and this step
  // routinely needed redoing anyway once calibration got fixed afterward -
  // and the side/set filter below is built on the confirmed sets, so an
  // unconfirmed scoring would have it narrowing by sets that may still move.
  // The court is checked first: with neither confirmed, that's the step to
  // send someone to (scoring is locked behind it too).
  if (!job.court_calibration_confirmed) {
    return (
      <Box sx={{ maxWidth: 560 }}>
        <Alert severity="warning" sx={{ mb: 2 }}>
          Player Identification is locked until Court Identification and then Scoring Identification are
          confirmed - start with the court, since player positions are calculated from its boundary and
          reviewing that first avoids doing this work twice.
        </Alert>
        <Button variant="contained" onClick={() => navigate(`/game/setup/court-calibration?job=${jobId}`)}>
          Go to Court Identification
        </Button>
      </Box>
    );
  }

  if (!job.scoring_confirmed) {
    return (
      <Box sx={{ maxWidth: 560 }}>
        <Alert severity="warning" sx={{ mb: 2 }}>
          Player Identification is locked until Scoring Identification is confirmed - it narrows the
          players down by the sets you confirm there, so those need to be settled first.
        </Alert>
        <Button variant="contained" onClick={() => navigate(`/game/setup/scoring-determination?job=${jobId}`)}>
          Go to Scoring Identification
        </Button>
      </Box>
    );
  }

  return (
    <Box sx={{ height: PAGE_CONTENT_HEIGHT, display: "flex", flexDirection: "column", overflow: "hidden" }}>
      <Button
        size="small"
        startIcon={<ArrowBackIcon />}
        onClick={() => navigate(`/game?job=${jobId}&tab=setup`)}
        sx={{ alignSelf: "flex-start", mb: 2, flexShrink: 0 }}
      >
        Back to results
      </Button>

      {actionError && (
        <Alert severity="error" sx={{ mb: 2, flexShrink: 0 }}>
          {actionError}
        </Alert>
      )}

      {/* No scrolling here: the section keeps its controls fixed at the top and
          scrolls only its own tiles, so it needs a definite height to fill. */}
      <Box sx={{ flex: 1, minHeight: 0 }}>
        <UnidentifiedPlayersSection job={job} onJobUpdated={handleJobUpdated} onRedoPlayers={handleRedoPlayers} />
      </Box>
    </Box>
  );
}
