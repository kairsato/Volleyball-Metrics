import { useEffect, useMemo, useState } from "react";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Card from "@mui/material/Card";
import Chip from "@mui/material/Chip";
import FormControl from "@mui/material/FormControl";
import InputLabel from "@mui/material/InputLabel";
import MenuItem from "@mui/material/MenuItem";
import Select from "@mui/material/Select";
import Skeleton from "@mui/material/Skeleton";
import Slider from "@mui/material/Slider";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import { api } from "../../lib/api";
import type { ActionQualityCategory, ActionQualityOut, ResultsOut } from "../../lib/types";
import { CourtMap } from "./CourtMap";
import { playerInsight, type ActionCategoryKey } from "./insights";
import { ScoreRadarChart } from "./ScoreRadarChart";
import { median, recomputeCategory, redistributeWeights } from "./weights";

const GOOD_COLOR = "#22c55e";
const BAD_COLOR = "#ef4444";
// Below this gap, a player's score isn't visually flagged as above/below
// median - keeps near-identical performers from getting a noisy color.
const MEDIAN_GAP_THRESHOLD = 0.03;

function formatPercent(value: number | null): string {
  return value !== null ? `${Math.round(value * 100)}%` : "-";
}

function factorLabel(key: string): string {
  return key.replace(/_/g, " ");
}

function formatDiff(diff: number): string {
  const sign = diff > 0 ? "+" : "";
  return `${sign}${Math.round(diff * 100)}%`;
}

// Green above the category's median score, red below, neutral within
// MEDIAN_GAP_THRESHOLD of it - the color-coded "how this compares to
// everyone else" cue requested alongside the median itself.
function MedianDiff({ value, medianValue }: { value: number | null; medianValue: number | null }) {
  if (value === null || medianValue === null) return null;
  const diff = value - medianValue;
  if (Math.abs(diff) < MEDIAN_GAP_THRESHOLD) {
    return (
      <Typography variant="caption" color="text.secondary">
        at median
      </Typography>
    );
  }
  return (
    <Typography variant="caption" sx={{ color: diff > 0 ? GOOD_COLOR : BAD_COLOR, fontWeight: 600 }}>
      {formatDiff(diff)} vs median
    </Typography>
  );
}

// category-wide by default; restricted to one player's own instances when
// stableId is given - the same shape either way, so ScoreBar rows don't
// need to know which case they're in.
function averageFactor(category: ActionQualityCategory, key: string, stableId: number | null): number | null {
  const instances = stableId === null ? category.instances : category.instances.filter((i) => i.player_stable_id === stableId);
  const values = instances.map((i) => i.factors[key]).filter((v): v is number => v !== null && v !== undefined);
  return values.length > 0 ? values.reduce((a, b) => a + b, 0) / values.length : null;
}

function ScoreBar({ value }: { value: number | null }) {
  return (
    <Stack direction="row" spacing={1} sx={{ alignItems: "center", flex: 1 }}>
      <Box sx={{ flex: 1, height: 6, borderRadius: 999, bgcolor: "action.hover", overflow: "hidden" }}>
        <Box sx={{ width: `${value !== null ? value * 100 : 0}%`, height: "100%", bgcolor: "primary.main" }} />
      </Box>
      <Typography variant="caption" color="text.secondary" sx={{ width: 34, textAlign: "right", flexShrink: 0 }}>
        {formatPercent(value)}
      </Typography>
    </Stack>
  );
}

interface QualitySectionProps {
  title: string;
  categoryKey: ActionCategoryKey;
  category: ActionQualityCategory;
  weights: Record<string, number>;
  onWeightsChange: (weights: Record<string, number>) => void;
  onResetWeights: () => void;
  playerNames: Record<string, string | undefined>;
  playerFilter: number | null;
  onSeek: (timeS: number) => void;
}

// One card per action type (serve/receive/set/spike) - overall weighted
// score up top (recomputed live from the adjustable weights below, not the
// server's fixed defaults), the sub-factor breakdown, whoever recorded it
// (or just the one selected player), and - for Set - a court map of where
// it was actually hit from.
function QualitySection({
  title,
  categoryKey,
  category,
  weights,
  onWeightsChange,
  onResetWeights,
  playerNames,
  playerFilter,
  onSeek,
}: QualitySectionProps) {
  const recomputed = useMemo(() => recomputeCategory(category, weights), [category, weights]);

  if (category.count === 0) {
    return (
      <Card variant="outlined" sx={{ p: 2.5, mb: 3 }}>
        <Typography variant="subtitle2" sx={{ mb: 0.5 }}>
          {title}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          No {title.toLowerCase()} actions detected.
        </Typography>
      </Card>
    );
  }

  const displayScore = playerFilter === null ? recomputed.averageScore : (recomputed.players[playerFilter]?.averageScore ?? null);

  const rankedPlayers = Object.entries(recomputed.players)
    .map(([stableId, stats]) => ({ stableId: Number(stableId), ...stats }))
    .sort((a, b) => (b.averageScore ?? -1) - (a.averageScore ?? -1));

  const shownPlayers = playerFilter === null ? rankedPlayers.slice(0, 6) : rankedPlayers.filter((p) => p.stableId === playerFilter);

  // Median across every player who recorded this action - shown players are
  // color-coded against this, not just against each other's raw score.
  const medianScore = median(rankedPlayers.map((p) => p.averageScore).filter((v): v is number => v !== null));

  return (
    <Card variant="outlined" sx={{ p: 2.5, mb: 3 }}>
      <Stack direction="row" sx={{ alignItems: "baseline", justifyContent: "space-between", mb: 1.5 }}>
        <Typography variant="subtitle2">{title}</Typography>
        <Stack sx={{ alignItems: "flex-end" }}>
          <Typography variant="h5" sx={{ fontWeight: 700, lineHeight: 1.2 }}>
            {formatPercent(displayScore)}
          </Typography>
          {medianScore !== null && (
            <Typography variant="caption" color="text.secondary">
              median {formatPercent(medianScore)}
            </Typography>
          )}
        </Stack>
      </Stack>

      <Stack direction="row" sx={{ alignItems: "center", justifyContent: "space-between", mb: 0.5 }}>
        <Typography variant="caption" color="text.secondary">
          Weights (drag one - the rest rebalance to keep the total at 100%)
        </Typography>
        <Button size="small" onClick={onResetWeights}>
          Reset
        </Button>
      </Stack>
      <Stack spacing={1} sx={{ mb: 2 }}>
        {Object.keys(category.weights).map((key) => (
          <Stack key={key} direction="row" spacing={1.5} sx={{ alignItems: "center" }}>
            <Typography
              variant="caption"
              color="text.secondary"
              sx={{ width: 130, flexShrink: 0, textTransform: "capitalize" }}
            >
              {factorLabel(key)}
            </Typography>
            <Slider
              size="small"
              min={0}
              max={100}
              step={1}
              value={Math.round((weights[key] ?? 0) * 100)}
              onChange={(_, value) => onWeightsChange(redistributeWeights(weights, key, (value as number) / 100))}
              sx={{ flex: 1 }}
            />
            <Typography variant="caption" sx={{ width: 34, textAlign: "right", flexShrink: 0 }}>
              {Math.round((weights[key] ?? 0) * 100)}%
            </Typography>
            <ScoreBar value={averageFactor(category, key, playerFilter)} />
          </Stack>
        ))}
      </Stack>

      {categoryKey === "set" && <CourtMap category={category} playerNames={playerNames} onSeek={onSeek} />}

      <Stack spacing={1}>
        {shownPlayers.map((player) => {
          const firstInstance = category.instances.find((i) => i.player_stable_id === player.stableId);
          const insight = playerInsight(category, categoryKey, player.stableId);
          return (
            <Box key={player.stableId}>
              <Stack direction="row" sx={{ alignItems: "center", justifyContent: "space-between" }}>
                <Typography variant="body2">{playerNames[String(player.stableId)] ?? `Player ${player.stableId}`}</Typography>
                <Stack direction="row" spacing={1} sx={{ alignItems: "center" }}>
                  <Typography variant="caption" color="text.secondary">
                    {formatPercent(player.averageScore)} · {player.count}
                  </Typography>
                  <MedianDiff value={player.averageScore} medianValue={medianScore} />
                  {firstInstance && (
                    <Button size="small" onClick={() => onSeek(firstInstance.timestamp_s)}>
                      Jump in
                    </Button>
                  )}
                </Stack>
              </Stack>
              {insight && (
                <Typography variant="caption" color="text.secondary" sx={{ display: "block", fontStyle: "italic" }}>
                  {insight}
                </Typography>
              )}
            </Box>
          );
        })}
        {shownPlayers.length === 0 && (
          <Typography variant="caption" color="text.secondary">
            No recorded touches for this player.
          </Typography>
        )}
      </Stack>
    </Card>
  );
}

interface AnalyticsTabProps {
  results: ResultsOut;
  onSeek: (timeS: number) => void;
}

const CATEGORY_KEYS: ActionCategoryKey[] = ["serve", "receive", "set", "spike", "block"];

export function AnalyticsTab({ results, onSeek }: AnalyticsTabProps) {
  const [quality, setQuality] = useState<ActionQualityOut | null>(null);
  const [qualityLoading, setQualityLoading] = useState(true);
  const [weights, setWeights] = useState<Record<ActionCategoryKey, Record<string, number>> | null>(null);
  const [playerFilter, setPlayerFilter] = useState<number | null>(null);
  // Which action categories are shown - lets a coach focused on, say, just
  // serving and blocking hide the rest instead of scrolling past them.
  const [visibleCategories, setVisibleCategories] = useState<Set<ActionCategoryKey>>(new Set(CATEGORY_KEYS));

  useEffect(() => {
    let cancelled = false;
    api
      .getActionQuality(results.job_id)
      .then((res) => {
        if (cancelled) return;
        setQuality(res);
        setWeights({
          serve: { ...res.serve.weights },
          receive: { ...res.receive.weights },
          set: { ...res.set.weights },
          spike: { ...res.spike.weights },
          block: { ...res.block.weights },
        });
      })
      .catch(() => undefined)
      .finally(() => !cancelled && setQualityLoading(false));
    return () => {
      cancelled = true;
    };
  }, [results.job_id]);

  function toggleCategory(key: ActionCategoryKey) {
    setVisibleCategories((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }

  const playerEntries = Object.entries(results.players);
  const playerNames = Object.fromEntries(playerEntries.map(([id, stat]) => [id, stat.name ?? undefined]));

  if (qualityLoading) {
    return (
      <Box>
        <Skeleton variant="rounded" width={200} height={40} sx={{ mb: 2 }} />
        {CATEGORY_KEYS.map((key) => (
          <Card key={key} variant="outlined" sx={{ p: 2.5, mb: 3 }}>
            <Stack direction="row" sx={{ alignItems: "baseline", justifyContent: "space-between", mb: 1.5 }}>
              <Skeleton variant="text" width={80} />
              <Skeleton variant="text" width={50} height={32} />
            </Stack>
            <Stack spacing={1.5} sx={{ mb: 2 }}>
              {Array.from({ length: 3 }).map((_, i) => (
                <Skeleton key={i} variant="rounded" height={20} />
              ))}
            </Stack>
            <Stack spacing={1}>
              {Array.from({ length: 3 }).map((_, i) => (
                <Skeleton key={i} variant="text" />
              ))}
            </Stack>
          </Card>
        ))}
      </Box>
    );
  }

  if (!quality || !weights) {
    return <Alert severity="info">Action quality data isn't available for this video.</Alert>;
  }

  const radarPoints = CATEGORY_KEYS.map((key) => {
    const category = quality[key];
    const recomputed = recomputeCategory(category, weights[key]);
    const value = playerFilter === null ? recomputed.averageScore : (recomputed.players[playerFilter]?.averageScore ?? null);
    return { key, label: key.charAt(0).toUpperCase() + key.slice(1), value };
  });
  const hasAnyRadarData = radarPoints.some((p) => p.value !== null);

  return (
    <Box>
      <Stack direction="row" spacing={2} sx={{ mb: 2, flexWrap: "wrap", alignItems: "center" }}>
        <FormControl size="small" sx={{ minWidth: 200 }}>
          <InputLabel id="analytics-player-filter-label">Show</InputLabel>
          <Select
            labelId="analytics-player-filter-label"
            label="Show"
            value={playerFilter === null ? "everyone" : String(playerFilter)}
            onChange={(event) => setPlayerFilter(event.target.value === "everyone" ? null : Number(event.target.value))}
          >
            <MenuItem value="everyone">Everyone</MenuItem>
            {playerEntries.map(([id, stat]) => (
              <MenuItem key={id} value={id}>
                {stat.name ?? `Player ${id}`}
              </MenuItem>
            ))}
          </Select>
        </FormControl>

        <Stack direction="row" spacing={1} sx={{ flexWrap: "wrap" }}>
          {CATEGORY_KEYS.map((key) => (
            <Chip
              key={key}
              label={key.charAt(0).toUpperCase() + key.slice(1)}
              size="small"
              color={visibleCategories.has(key) ? "primary" : "default"}
              variant={visibleCategories.has(key) ? "filled" : "outlined"}
              onClick={() => toggleCategory(key)}
            />
          ))}
        </Stack>
      </Stack>

      {(!quality.teams_available || !quality.height_available) && (
        <Alert severity="info" sx={{ mb: 2 }}>
          {!quality.teams_available &&
            "Team splitting isn't available for this video, so placement/blocker factors below are skipped. "}
          {!quality.height_available &&
            "Trajectory-height factors aren't available - mark the net-top points in Court Identification to enable them."}
        </Alert>
      )}

      {hasAnyRadarData && (
        <Card variant="outlined" sx={{ p: 2.5, mb: 3 }}>
          <Typography variant="subtitle2" sx={{ mb: 0.5 }}>
            Quality profile
          </Typography>
          <Typography variant="caption" color="text.secondary" sx={{ display: "block", mb: 1 }}>
            {playerFilter === null
              ? "Composite score across every action category for the whole video."
              : `Composite score across every action category for ${playerNames[String(playerFilter)] ?? "this player"}.`}
          </Typography>
          <ScoreRadarChart points={radarPoints} />
        </Card>
      )}

      {CATEGORY_KEYS.filter((key) => visibleCategories.has(key)).map((key) => (
        <QualitySection
          key={key}
          title={key.charAt(0).toUpperCase() + key.slice(1)}
          categoryKey={key}
          category={quality[key]}
          weights={weights[key]}
          onWeightsChange={(newWeights) => setWeights((prev) => (prev ? { ...prev, [key]: newWeights } : prev))}
          onResetWeights={() => setWeights((prev) => (prev ? { ...prev, [key]: { ...quality[key].weights } } : prev))}
          playerNames={playerNames}
          playerFilter={playerFilter}
          onSeek={onSeek}
        />
      ))}
    </Box>
  );
}
