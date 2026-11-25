import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import Alert from "@mui/material/Alert";
import AlertTitle from "@mui/material/AlertTitle";
import Autocomplete from "@mui/material/Autocomplete";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Card from "@mui/material/Card";
import Chip from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogContentText from "@mui/material/DialogContentText";
import DialogTitle from "@mui/material/DialogTitle";
import IconButton from "@mui/material/IconButton";
import Skeleton from "@mui/material/Skeleton";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Tooltip from "@mui/material/Tooltip";
import Typography from "@mui/material/Typography";
import CheckIcon from "@mui/icons-material/Check";
import ZoomInIcon from "@mui/icons-material/ZoomIn";
import CloseIcon from "@mui/icons-material/Close";
import HelpOutlineIcon from "@mui/icons-material/HelpOutlined";
import PersonIcon from "@mui/icons-material/Person";
import RestartAltIcon from "@mui/icons-material/RestartAlt";
import UndoIcon from "@mui/icons-material/Undo";
import VisibilityOffIcon from "@mui/icons-material/VisibilityOff";
import { api } from "../../lib/api";
import type { CandidateGroup, Job, NamesUpdateOut, Player, PlayerSidesOut } from "../../lib/types";
import { useElementSize } from "../../lib/useElementSize";
import { LockOverlay } from "../LockOverlay";
import { CardTilesSkeleton } from "../Skeletons";
import { RedoButton } from "./RedoButton";
import { SideSetFilter, type CourtSide, type SetOption } from "./SideSetFilter";
import { formatTimestamp } from "./types";

// A thumbnail tile's proportions and largest size - matches the identified-
// player grid on the Players page, so a photo reads the same whether it's
// showing up there or here. The tile itself is no longer a fixed size: see
// pickTileWidth, which shrinks it (keeping these proportions) when there are
// more players than fit on screen at full size.
const PLAYER_TILE_WIDTH = 150;
const PLAYER_TILE_HEIGHT = 280;
const VISIBLE_THUMB_COUNT = 3;

// Widths pickTileWidth chooses between, largest first. A handful of steps
// rather than any width that fits: tiles resize as players get resolved (fewer
// left means bigger tiles), and a step of a few pixels per assignment would
// have the whole wall constantly shimmering under the reviewer's cursor.
// Nothing goes below the smallest one - past that a photo stops being
// recognisable, which defeats the point of reviewing it.
const TILE_WIDTH_STEPS = [150, 134, 120, 108, 96];
const TILE_GAP_PX = 8;
// How far a tile may grow past its step to soak up a row's leftover width -
// capped so a group of two doesn't become two enormous photos.
const TILE_GROWTH = 1.2;
// Rough vertical cost of one group card around its tiles (header, padding,
// gap) - only used to estimate whether everything fits on screen.
const GROUP_OVERHEAD_PX = 72;
// A group card never packs narrower than this - its header (title, counts,
// Select all) needs the room.
const GROUP_MIN_WIDTH_PX = 240;

// The largest tile width at which every unidentified tile fits in the
// scroller without scrolling - or the smallest step when nothing does (a
// long match with hundreds of fragments), so that's the most that ever fits
// on one screen. Estimated rather than measured: groups pack side by side in
// ways that aren't worth simulating, so this errs towards a slightly smaller
// tile rather than one that leaves the last row hanging off the bottom.
function pickTileWidth(areaWidth: number, areaHeight: number, tileCount: number, groupCount: number): number {
  if (areaWidth <= 0 || areaHeight <= 0 || tileCount === 0) return TILE_WIDTH_STEPS[0];
  for (const width of TILE_WIDTH_STEPS) {
    const columns = Math.max(1, Math.floor((areaWidth + TILE_GAP_PX) / (width + TILE_GAP_PX)));
    const rows = Math.ceil(tileCount / columns);
    const tileHeight = (width * PLAYER_TILE_HEIGHT) / PLAYER_TILE_WIDTH;
    if (rows * (tileHeight + TILE_GAP_PX) + groupCount * GROUP_OVERHEAD_PX <= areaHeight) return width;
  }
  return TILE_WIDTH_STEPS[TILE_WIDTH_STEPS.length - 1];
}

// A wrapping grid of same-size tiles that fills whatever width it's given.
//
// Columns are counted against the tile's minimum width (`1fr` has no definite
// maximum, so auto-fill falls back to the minimum) - a `minmax(min, max)`
// track would be counted against its MAX, which undercounts and drops a
// two-photo group into a single column. The growth cap is applied to the grid
// as a whole instead: no wider than its tiles could use at TILE_GROWTH.
function tileGridSx(tileWidth: number, tileCount: number) {
  return {
    display: "grid",
    gridTemplateColumns: `repeat(auto-fill, minmax(${tileWidth}px, 1fr))`,
    gap: `${TILE_GAP_PX}px`,
    maxWidth: `${tileCount * (Math.round(tileWidth * TILE_GROWTH) + TILE_GAP_PX)}px`,
  } as const;
}

// Flex sizing that lets a block claim room in proportion to how many tiles it
// holds: it wants exactly enough width for its tiles (basis), takes a
// proportionate share of any row's spare width (grow), and never stretches
// past what its tiles could use (max) - so small groups sit side by side and
// large ones take a row to themselves, instead of every group being a
// full-width strip with most of it empty.
function packedBlockSx(tileCount: number, tileWidth: number, extraPx: number) {
  const basis = Math.max(GROUP_MIN_WIDTH_PX, tileCount * (tileWidth + TILE_GAP_PX) + extraPx);
  const max = Math.max(basis, tileCount * (Math.round(tileWidth * TILE_GROWTH) + TILE_GAP_PX) + extraPx);
  return { flex: `${tileCount} 1 ${basis}px`, minWidth: 0, maxWidth: `min(100%, ${max}px)` } as const;
}

// `showIdentificationBox` asks the server for the spotlighted variant (a
// copy of the thumbnail with a white highlight box around the subject) -
// only actually different from the plain crop when another player's box
// crowds into it, which the server decides on its own. Pass it only for
// tiles that are still being decided (the Unidentified group, and its
// selections in ResolvePanel above); the resolved Identified/Ignored tiles
// below, and every other page that shows a player's thumbnail
// (Players/Teams/Stats), always get the plain photo.
//
// Fetched lazily from its own endpoint rather than embedded as base64 in
// the /players payload - see api.playerThumbnailUrl. That's what lets a
// job with hundreds of unidentified fragments still paint this page
// immediately: the browser only pays for a video seek on whichever tiles
// are actually near the viewport, instead of the server decoding every
// single one before this page can show anything at all.
function PlayerThumbnail({
  jobId,
  player,
  showIdentificationBox = false,
}: {
  jobId: string;
  player: Player;
  showIdentificationBox?: boolean;
}) {
  const [failed, setFailed] = useState(false);

  if (!player.has_thumbnail || failed) {
    return (
      <Box sx={{ width: "100%", height: "100%", display: "flex", alignItems: "center", justifyContent: "center" }}>
        <PersonIcon sx={{ fontSize: 48, color: "text.disabled" }} />
      </Box>
    );
  }

  return (
    <Box
      component="img"
      src={api.playerThumbnailUrl(jobId, player.stable_id, showIdentificationBox)}
      alt={`Player ${player.stable_id}`}
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      sx={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
    />
  );
}

// Shared by every tile so hovering any player thumbnail - unidentified,
// identified, or ignored - always shows the same "which detection is this"
// reference: its stable id (what candidate-match hints, undo actions, and
// the raw player_positions.json log all key on) plus when its thumbnail was
// captured.
function playerHoverLabel(player: Player): string {
  const timestamp = player.thumbnail_timestamp_s != null ? formatTimestamp(player.thumbnail_timestamp_s) : "unknown";
  return `Player #${player.stable_id} · ${timestamp}`;
}

function UnidentifiedPlayerTile({
  jobId,
  player,
  selected,
  onSelect,
  onPreview,
}: {
  jobId: string;
  player: Player;
  selected: boolean;
  onSelect: () => void;
  onPreview: () => void;
}) {
  return (
    <Tooltip title={playerHoverLabel(player)}>
      <Card
        onClick={onSelect}
        variant="outlined"
        sx={{
          // Fills its grid cell (see tileGridSx) - the size is the grid's
          // decision, not the tile's.
          width: "100%",
          overflow: "hidden",
          cursor: "pointer",
          borderColor: selected ? "primary.main" : "divider",
          borderWidth: selected ? 2 : 1,
          transition: "border-color 0.1s ease",
          // The magnifier is revealed on hover rather than always drawn, so
          // a wall of tiles stays readable as photos; it is always present
          // for keyboard/touch users, just transparent until focused.
          "&:hover .preview-button, & .preview-button:focus-visible": { opacity: 1 },
        }}
      >
        <Box
          sx={{
            position: "relative",
            width: "100%",
            aspectRatio: `${PLAYER_TILE_WIDTH} / ${PLAYER_TILE_HEIGHT}`,
            bgcolor: "action.hover",
          }}
        >
          <PlayerThumbnail jobId={jobId} player={player} showIdentificationBox />

          <Tooltip title="See the whole frame this photo came from">
            <IconButton
              className="preview-button"
              size="small"
              aria-label={`See the whole frame player #${player.stable_id} was photographed in`}
              // The tile itself toggles selection - opening the preview must
              // not also select the player the reviewer was only inspecting.
              onClick={(event) => {
                event.stopPropagation();
                onPreview();
              }}
              sx={{
                position: "absolute",
                top: 6,
                left: 6,
                opacity: 0,
                transition: "opacity 0.1s ease",
                bgcolor: "rgba(0, 0, 0, 0.55)",
                color: "#fff",
                "&:hover": { bgcolor: "rgba(0, 0, 0, 0.75)" },
              }}
            >
              <ZoomInIcon fontSize="small" />
            </IconButton>
          </Tooltip>
          {selected && (
            <Box
              sx={{
                position: "absolute",
                top: 6,
                right: 6,
                width: 22,
                height: 22,
                borderRadius: "50%",
                bgcolor: "primary.main",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <CheckIcon sx={{ fontSize: 14, color: "#fff" }} />
            </Box>
          )}
        </Box>
      </Card>
    </Tooltip>
  );
}

// A lighter tile for the Identified/Ignored groups - just a thumbnail, a
// label (the assigned name, or "Ignored"), and one small action to send
// the player back to Unidentified for correction. Not selectable/bulk-
// actionable like UnidentifiedPlayerTile - moving one player at a time
// back is enough for what's meant to be an occasional correction, not the
// primary workflow.
function ResolvedPlayerTile({
  jobId,
  player,
  label,
  undoTooltip,
  onUndo,
  onPreview,
  disabled,
}: {
  jobId: string;
  player: Player;
  label: string;
  undoTooltip: string;
  onUndo: () => void;
  onPreview: () => void;
  disabled: boolean;
}) {
  return (
    <Card
      variant="outlined"
      sx={{
        width: "100%",
        overflow: "hidden",
        "&:hover .preview-button, & .preview-button:focus-visible": { opacity: 1 },
      }}
    >
      <Tooltip title={playerHoverLabel(player)}>
        <Box
          sx={{
            position: "relative",
            width: "100%",
            aspectRatio: `${PLAYER_TILE_WIDTH} / ${PLAYER_TILE_HEIGHT * 0.6}`,
            bgcolor: "action.hover",
          }}
        >
          <PlayerThumbnail jobId={jobId} player={player} />

          {/* Ignored players deliberately arrive with no photo (see
              players.list_players), so this is the only way to see who one
              is before putting them back - and it costs a frame decode only
              for the one a reviewer actually opens. */}
          <Tooltip title="See the whole frame this player was detected in">
            <IconButton
              className="preview-button"
              size="small"
              aria-label={`See the whole frame player #${player.stable_id} was detected in`}
              onClick={(event) => {
                event.stopPropagation();
                onPreview();
              }}
              sx={{
                position: "absolute",
                top: 4,
                left: 4,
                opacity: player.has_thumbnail ? 0 : 1,
                transition: "opacity 0.1s ease",
                bgcolor: "rgba(0, 0, 0, 0.55)",
                color: "#fff",
                "&:hover": { bgcolor: "rgba(0, 0, 0, 0.75)" },
              }}
            >
              <ZoomInIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        </Box>
      </Tooltip>
      <Stack direction="row" sx={{ alignItems: "center", justifyContent: "space-between", px: 1, py: 0.5 }}>
        <Typography variant="caption" noWrap title={label} sx={{ flex: 1, minWidth: 0 }}>
          {label}
        </Typography>
        <Tooltip title={undoTooltip}>
          <span>
            <IconButton size="small" onClick={onUndo} disabled={disabled}>
              <UndoIcon fontSize="inherit" />
            </IconButton>
          </span>
        </Tooltip>
      </Stack>
    </Card>
  );
}

// One "these are probably all the same person" suggestion - see
// API/services/players.build_candidate_groups for how the grouping is
// built and why it is deliberately generous.
//
// Rendered above the flat Unidentified grid because acting on a group is
// the thing that actually removes work: one name for a dozen tiles instead
// of a dozen separate decisions on photos of the same player. Membership
// stays fully editable - every thumbnail is the same toggle it is in the
// grid below, so dropping the one tile that doesn't belong costs a click -
// since a group is a suggestion the backend has committed nothing to. The
// naming itself still goes through the ResolvePanel above, so there is
// exactly one code path that writes names, and its simultaneous-name guard
// applies to a group assign just as it does to a hand-picked selection.
function SuggestedGroupCard({
  jobId,
  group,
  parts,
  tileWidth,
  selectedIds,
  onToggle,
  onPreview,
  onSelect,
  disabled,
}: {
  jobId: string;
  group: CandidateGroup;
  // The group's members, already split into the sub-groups that were joined
  // on strong evidence and narrowed to the tiles still unidentified.
  parts: Player[][];
  tileWidth: number;
  selectedIds: Set<number>;
  onToggle: (stableId: number) => void;
  onPreview: (player: Player) => void;
  // Adds these tiles to the selection - the whole group, or one part of it.
  onSelect: (players: Player[]) => void;
  disabled: boolean;
}) {
  const members = parts.flat();
  const allSelected = members.every((p) => selectedIds.has(p.stable_id));

  // Most parts are a single photo that only joined because nothing better was
  // left, and a box apiece for those would bury the parts that mean something.
  // They share one row instead, after the real sub-groups.
  const strongParts = parts.filter((part) => part.length > 1);
  const weakerPhotos = parts.filter((part) => part.length === 1).flat();
  const rows = [
    ...strongParts.map((players, index) => ({ label: `Part ${index + 1}`, players })),
    ...(weakerPhotos.length > 0 ? [{ label: "Joined on weaker evidence", players: weakerPhotos }] : []),
  ];

  // The card is sized by how many photos it holds (see packedBlockSx), so the
  // parent can lay cards out side by side and fill the row rather than giving
  // each group a full-width strip.
  return (
    <Card variant="outlined" sx={{ p: 1.5, ...packedBlockSx(members.length, tileWidth, 28) }}>
      <Stack direction="row" spacing={1} sx={{ alignItems: "center", mb: 1, flexWrap: "wrap", rowGap: 0.5 }}>
        <Typography variant="subtitle2">
          {group.suggested_name ? `Probably ${group.suggested_name}` : "Probably the same person"}
        </Typography>
        <Chip size="small" label={`${members.length} photos`} />
        <Tooltip title="How alike the two least-similar sets of photos looked when they were joined into this group - the whole group is only as good as its weakest link">
          <Chip size="small" variant="outlined" label={`${Math.round(group.confidence * 100)}%`} />
        </Tooltip>
        <Button size="small" onClick={() => onSelect(members)} disabled={disabled || allSelected} sx={{ ml: "auto" }}>
          {allSelected ? "All selected" : "Select all"}
        </Button>
      </Stack>

      {/* A group is sub-groups joined on strong evidence, then joined to each
          other because nothing better was left. Showing them apart is what
          lets a reviewer take the ones that look right and leave the rest,
          instead of hunting for a stranger among dozens of tiles. */}
      <Box sx={{ display: "flex", flexWrap: "wrap", gap: 1 }}>
        {rows.map(({ label, players }) => {
          const rowSelected = players.every((p) => selectedIds.has(p.stable_id));
          return (
            <Box
              key={players[0].stable_id}
              sx={{
                ...packedBlockSx(players.length, tileWidth, rows.length > 1 ? 20 : 0),
                ...(rows.length > 1 && { p: 1, border: 1, borderColor: "divider", borderRadius: 1 }),
              }}
            >
              {rows.length > 1 && (
                <Stack direction="row" spacing={1} sx={{ alignItems: "center", mb: 0.5, flexWrap: "wrap" }}>
                  <Typography variant="caption" color="text.secondary">
                    {label} · {players.length} {players.length === 1 ? "photo" : "photos"}
                  </Typography>
                  <Button size="small" onClick={() => onSelect(players)} disabled={disabled || rowSelected}>
                    {rowSelected ? "Selected" : "Select these"}
                  </Button>
                </Stack>
              )}
              <Box sx={tileGridSx(tileWidth, players.length)}>
                {players.map((player) => (
                  <UnidentifiedPlayerTile
                    key={player.stable_id}
                    jobId={jobId}
                    player={player}
                    selected={selectedIds.has(player.stable_id)}
                    onSelect={() => !disabled && onToggle(player.stable_id)}
                    onPreview={() => onPreview(player)}
                  />
                ))}
              </Box>
            </Box>
          );
        })}
      </Box>
    </Card>
  );
}

// The whole frame a tile's photo was cut from, with the same white box on
// the subject - opened from a tile's magnifier. A 220px crop shows what
// someone looks like but throws away everything a reviewer uses to place
// them: who they were next to, where on the court, what was happening. The
// image is fetched by the browser only when this opens (see
// api.playerFrameUrl), never as part of the players payload.
function PlayerFramePreview({
  jobId,
  player,
  onClose,
}: {
  jobId: string;
  player: Player | null;
  onClose: () => void;
}) {
  return (
    <Dialog open={player !== null} onClose={onClose} maxWidth="lg" fullWidth>
      {player && (
        <>
          <DialogTitle sx={{ display: "flex", alignItems: "center", gap: 1 }}>
            <span>Player #{player.stable_id}</span>
            <Typography variant="body2" color="text.secondary">
              {player.thumbnail_timestamp_s != null ? formatTimestamp(player.thumbnail_timestamp_s) : "unknown time"}
            </Typography>
            <IconButton size="small" onClick={onClose} sx={{ ml: "auto" }} aria-label="Close">
              <CloseIcon fontSize="small" />
            </IconButton>
          </DialogTitle>
          <DialogContent>
            <Box
              component="img"
              src={api.playerFrameUrl(jobId, player.stable_id)}
              alt={`Whole frame containing player #${player.stable_id}`}
              sx={{ width: "100%", height: "auto", display: "block", borderRadius: 1 }}
            />
          </DialogContent>
        </>
      )}
    </Dialog>
  );
}

function GroupSection({
  title,
  count,
  emptyHint,
  tileWidth,
  children,
}: {
  title: string;
  count: number;
  emptyHint: string;
  tileWidth: number;
  children: React.ReactNode;
}) {
  return (
    <Box>
      <Stack direction="row" spacing={1} sx={{ alignItems: "center", mb: 1 }}>
        <Typography variant="subtitle2">{title}</Typography>
        <Chip size="small" label={count} />
      </Stack>
      {count === 0 ? (
        <Typography variant="body2" color="text.secondary">
          {emptyHint}
        </Typography>
      ) : (
        <Box sx={tileGridSx(tileWidth, count)}>{children}</Box>
      )}
    </Box>
  );
}

// Always rendered (not just once something's selected) so the controls
// don't jump around - it just sits disabled/empty until 1+ tiles below are
// selected. `completion` is the confirm/redo/reset-all cluster, floated to
// the card's right edge so it shares this one box with Assign/Ignore instead
// of taking a column of its own - that column is what used to keep the tiles
// from using the full width of the page.
function ResolvePanel({
  jobId,
  selectedPlayers,
  roster,
  suggestedName,
  onAssign,
  onIgnore,
  onClearSelection,
  saving,
  disabled,
  error,
  completion,
}: {
  jobId: string;
  selectedPlayers: Player[];
  roster: string[];
  // Pre-filled when the current selection is exactly one suggested group
  // that already has a named member - see SuggestedGroupCard.
  suggestedName: string | null;
  onAssign: (name: string) => void;
  onIgnore: () => void;
  onClearSelection: () => void;
  saving: boolean;
  disabled: boolean;
  error: string | null;
  completion: React.ReactNode;
}) {
  const [name, setName] = useState("");
  const hasSelection = selectedPlayers.length > 0;
  const visiblePlayers = selectedPlayers.slice(0, VISIBLE_THUMB_COUNT);
  const overflowCount = selectedPlayers.length - visiblePlayers.length;

  // Seeding from the suggestion rather than making the reviewer retype a
  // name the group already knows. Only re-runs when the selection empties
  // or the suggestion itself changes (i.e. a different group was picked),
  // so overriding it by hand and then adding/dropping a tile keeps the
  // typed name.
  useEffect(() => {
    if (!hasSelection) setName("");
    else if (suggestedName) setName(suggestedName);
  }, [hasSelection, suggestedName]);

  return (
    <Card variant="outlined" sx={{ p: 2, mb: 2, flexShrink: 0 }}>
      {/* useFlexGap: plain Stack spacing is margins between siblings, which
          would beat the completion cluster's own `ml: auto` below and leave
          it hugging the previous control instead of the card's right edge. */}
      <Stack direction="row" spacing={2} useFlexGap sx={{ alignItems: "center", flexWrap: "wrap" }}>
        {hasSelection ? (
          <Stack direction="row" spacing={0.5} sx={{ alignItems: "center" }}>
            {visiblePlayers.map((p) => (
              <Tooltip key={p.stable_id} title={playerHoverLabel(p)}>
                <Box sx={{ width: 40, height: 40, borderRadius: 1, overflow: "hidden", bgcolor: "action.hover", flexShrink: 0 }}>
                  <PlayerThumbnail jobId={jobId} player={p} showIdentificationBox />
                </Box>
              </Tooltip>
            ))}
            {overflowCount > 0 && (
              <Tooltip title={selectedPlayers.slice(VISIBLE_THUMB_COUNT).map((p) => `#${p.stable_id}`).join(", ")}>
                <Box
                  sx={{
                    width: 40,
                    height: 40,
                    borderRadius: 1,
                    bgcolor: "action.hover",
                    flexShrink: 0,
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                  }}
                >
                  <Typography variant="caption" color="text.secondary">
                    +{overflowCount}
                  </Typography>
                </Box>
              </Tooltip>
            )}
          </Stack>
        ) : null}

        <Typography variant="body2" color="text.secondary" sx={{ minWidth: 76 }}>
          {selectedPlayers.length} selected
        </Typography>

        <Autocomplete
          size="small"
          options={roster}
          value={name || null}
          onChange={(_, value) => setName(value ?? "")}
          disabled={disabled || saving || !hasSelection}
          renderInput={(params) => <TextField {...params} placeholder="Pick a name" />}
          sx={{ width: 220 }}
        />

        <Button variant="contained" disabled={disabled || saving || !hasSelection || !name} onClick={() => onAssign(name)}>
          Assign
        </Button>
        <Button
          variant="outlined"
          color="inherit"
          startIcon={<VisibilityOffIcon />}
          disabled={disabled || saving || !hasSelection}
          onClick={onIgnore}
        >
          Ignore
        </Button>

        {hasSelection && (
          <IconButton size="small" onClick={onClearSelection} disabled={disabled || saving} aria-label="Clear selection">
            <CloseIcon fontSize="small" />
          </IconButton>
        )}

        <Box sx={{ ml: "auto" }}>{completion}</Box>
      </Stack>

      {saving && (
        <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 1 }}>
          Saving...
        </Typography>
      )}
      {error && (
        <Typography variant="caption" color="error" sx={{ display: "block", mt: 1 }}>
          {error}
        </Typography>
      )}
    </Card>
  );
}

interface UnidentifiedPlayersSectionProps {
  job: Job;
  onJobUpdated: (job: Job) => void;
  onRedoPlayers: () => Promise<void>;
}

// The single-video player-naming screen, reached from the Setup tab's
// Player Identification card (the last link of the Court -> Scoring ->
// Player chain, so the court and the sets are already confirmed by the time
// anyone is here). Detected players are always in exactly one
// of three groups - Unidentified, Identified, Ignored - and every
// assign/ignore/undo action persists to the backend immediately (see
// resolve() below), so nothing is lost if this page is left mid-review.
//
// Top to bottom: the controls card (naming, plus Confirm/Reset all floated
// to its right), the set/side filter, then the only part that scrolls - the
// tiles, sized to fit as many as possible in the space left (see
// pickTileWidth/packedBlockSx).
//
// "Confirm Player Identification" - disabled until nothing's left
// Unidentified - is what actually triggers the expensive reprocessing
// (consolidating stats, rebuilding the dashboard, re-rendering the
// annotated video) and persists a "confirmed" flag (players.py's
// player_config.json), the same state-management pattern ScoreSection
// uses for scoring: once confirmed, the whole section locks (see
// LockOverlay) and the button turns into "Redo Player Identification",
// which only unlocks editing again - distinct from "Reset all players"
// below, which actually clears every name/ignored flag and starts over.
export function UnidentifiedPlayersSection({ job, onJobUpdated, onRedoPlayers }: UnidentifiedPlayersSectionProps) {
  const [players, setPlayers] = useState<Player[] | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [roster, setRoster] = useState<string[]>([]);
  const [selectedIds, setSelectedIds] = useState<Set<number>>(new Set());
  const [candidateGroups, setCandidateGroups] = useState<CandidateGroup[]>([]);
  const [previewPlayer, setPreviewPlayer] = useState<Player | null>(null);
  const [provisional, setProvisional] = useState(false);
  const navigate = useNavigate();
  const [resolving, setResolving] = useState(false);
  const [resolveError, setResolveError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [redoDialogOpen, setRedoDialogOpen] = useState(false);
  const [redoing, setRedoing] = useState(false);

  // Side/set filter (see SideSetFilter). Null means "don't narrow by this".
  const [setOptions, setSetOptions] = useState<SetOption[]>([]);
  const [filterSet, setFilterSet] = useState<number | null>(null);
  const [filterSide, setFilterSide] = useState<CourtSide | null>(null);
  const [sides, setSides] = useState<PlayerSidesOut | null>(null);
  const [sidesError, setSidesError] = useState<string | null>(null);
  const filterActive = filterSet !== null || filterSide !== null;
  // Derived rather than its own flag: a filter that's on, with nothing back
  // yet and no error, is by definition still loading - and can't get stuck
  // "loading" if the filter is cleared mid-request.
  const sidesLoading = filterActive && sides === null && sidesError === null;

  // The tiles' scroller, held in state (not a ref) so the size observer picks
  // it up once it mounts - it only exists after the players have loaded.
  const [scrollEl, setScrollEl] = useState<HTMLDivElement | null>(null);
  const scrollSize = useElementSize(scrollEl);

  const refresh = () =>
    api.getPlayers(job.id).then((res) => {
      setPlayers(res.players);
      setCandidateGroups(res.candidate_groups);
      setProvisional(res.provisional);
      setConfirmed(res.confirmed);
    });

  useEffect(() => {
    let cancelled = false;
    setPlayers(null);
    refresh().catch(() => !cancelled && undefined);
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [job.id]);

  useEffect(() => {
    api
      .getRoster()
      .then((res) => setRoster(res.players))
      .catch(() => undefined);
  }, []);

  // The sets to pick from - just the set list out of the (already confirmed)
  // scoring result, which is a couple of small JSON files. Best-effort: with
  // none, the filter still offers the sides, over the whole video.
  useEffect(() => {
    let cancelled = false;
    setSetOptions([]);
    setFilterSet(null);
    setFilterSide(null);
    setSides(null);
    api
      .getScore(job.id)
      .then((res) => {
        if (cancelled) return;
        setSetOptions((res.result?.sets ?? []).map((s) => ({ index: s.set_index, label: `Set ${s.set_index + 1}` })));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [job.id]);

  // Who stood on which side is only worked out once a reviewer actually picks
  // a set or side - the server walks every tracked frame to answer it, which
  // is wasted on a review that never filters. Fetched once, then reused for
  // every later change of set/side (they're all just lookups into it).
  useEffect(() => {
    if (!filterActive || sides !== null) return;
    let cancelled = false;
    setSidesError(null);
    api
      .getPlayerSides(job.id)
      .then((res) => !cancelled && setSides(res))
      .catch((err) => !cancelled && setSidesError(err instanceof Error ? err.message : String(err)));
    return () => {
      cancelled = true;
    };
    // sides is deliberately not a dependency: it flips null -> data as a
    // result of this very effect, and re-running then would only cancel it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filterActive, job.id]);

  if (players === null) {
    return (
      <Box>
        <Skeleton variant="rounded" height={72} sx={{ mb: 2 }} />
        <Skeleton variant="rounded" height={132} sx={{ mb: 2 }} />
        <Stack spacing={3}>
          {["Unidentified players", "Identified players", "Ignored players"].map((label) => (
            <Box key={label}>
              <Skeleton variant="text" width={160} sx={{ mb: 1 }} />
              <CardTilesSkeleton width={PLAYER_TILE_WIDTH} height={PLAYER_TILE_HEIGHT} count={4} />
            </Box>
          ))}
        </Stack>
      </Box>
    );
  }

  // Tracking deliberately keeps every detection and defers working out who
  // is who until a court exists, since every signal that decides identity is
  // court-derived (see API/services/players.identification_is_provisional).
  // Showing the raw tracklets here would be thousands of tiles of the crowd.
  if (provisional) {
    return (
      <Stack spacing={2} sx={{ maxWidth: 560 }}>
        <Alert severity="info">
          <AlertTitle>Calibrate the court first</AlertTitle>
          Everyone on camera has been tracked, but who is who can&apos;t be worked out until the
          court is marked - it&apos;s what separates the players from everyone else in the room, and
          what tells one player&apos;s fragments from another&apos;s. Mark the court, then recalibrate
          this video and the players will be here.
        </Alert>
        <Button variant="contained" onClick={() => navigate(`/game/setup/court-calibration?job=${job.id}`)}>
          Go to Court Identification
        </Button>
      </Stack>
    );
  }

  if (players.length === 0) {
    return <Typography color="text.secondary">No players were detected in this video.</Typography>;
  }

  // Everyone, whatever the side/set filter says - what confirming gates on and
  // what every save sends back (ignoredIds in particular has to stay the
  // full list, or saving one name while filtered would un-ignore the rest).
  const unidentified = players.filter((p) => !p.ignored && !p.name?.trim());
  const identified = players.filter((p) => !p.ignored && p.name?.trim());
  const ignoredPlayers = players.filter((p) => p.ignored);
  const ignoredIds = ignoredPlayers.map((p) => p.stable_id);
  const confirmDisabled = unidentified.length > 0;

  // The side/set filter only narrows what's on screen. It's null (show
  // everyone) both when no filter is set and while the server is still
  // working out who stood where, so picking a set never blanks the page.
  let allowedIds: Set<number> | null = null;
  if (filterActive && sides) {
    const allowed = new Set<number>();
    for (const setSides of sides.sets) {
      if (filterSet !== null && setSides.set_index !== filterSet) continue;
      if (filterSide !== "b") setSides.a.forEach((id) => allowed.add(id));
      if (filterSide !== "a") setSides.b.forEach((id) => allowed.add(id));
    }
    allowedIds = allowed;
  }
  const inFilter = (p: Player) => allowedIds === null || allowedIds.has(p.stable_id);
  const shownUnidentified = unidentified.filter(inFilter);
  const shownIdentified = identified.filter(inFilter);
  const shownIgnored = ignoredPlayers.filter(inFilter);
  const filtered = allowedIds !== null;
  // Selection is cleared whenever the filter changes (see changeFilterSet/
  // Side), and read from what's shown, so a name can never be assigned to a
  // tile the reviewer can't see.
  const selectedPlayers = shownUnidentified.filter((p) => selectedIds.has(p.stable_id));

  // Groups are resolved against the CURRENT unidentified tiles rather than
  // the stable_ids the backend grouped, so naming or ignoring part of a
  // group shrinks it here immediately (applyNamesUpdate never refetches)
  // and a group whose members have all been dealt with disappears on its
  // own. A group with only one tile left is no longer a grouping. The same
  // narrowing is what makes a set/side filter cut a group down to the
  // members that were on that side.
  const byStableId = new Map(shownUnidentified.map((p) => [p.stable_id, p]));
  const suggestedGroups = candidateGroups
    .map((group) => {
      const parts = (group.parts?.length ? group.parts : [group.stable_ids])
        .map((ids) => ids.map((id) => byStableId.get(id)).filter((p): p is Player => p !== undefined))
        .filter((part) => part.length > 0);
      return { group, parts, members: parts.flat() };
    })
    .filter(({ members }) => members.length > 1);
  const groupedIds = new Set(suggestedGroups.flatMap(({ members }) => members.map((p) => p.stable_id)));
  // Only offer a group's name once its whole group is selected - a partial
  // selection is the reviewer disagreeing with the grouping, which is
  // exactly when guessing a name for them would be wrong.
  const selectedSuggestedName =
    suggestedGroups.find(
      ({ group, members }) =>
        group.suggested_name && members.every((p) => selectedIds.has(p.stable_id)),
    )?.group.suggested_name ?? null;
  const ungrouped = shownUnidentified.filter((p) => !groupedIds.has(p.stable_id));

  // As large as the tiles can be while everything unidentified still fits on
  // one screen, shrinking (down to a floor) as there get to be more of them.
  const tileWidth = pickTileWidth(scrollSize.width, scrollSize.height, shownUnidentified.length, suggestedGroups.length);

  function changeFilterSet(value: number | null) {
    setFilterSet(value);
    setSelectedIds(new Set());
  }

  function changeFilterSide(value: CourtSide | null) {
    setFilterSide(value);
    setSelectedIds(new Set());
  }

  // Applies a /players/names response locally instead of re-fetching the
  // whole list (see resolve() below) - save_names/save_ignored on the
  // backend both return the FULL current names/ignored state (not just
  // what this request changed), so this is enough to bring every player's
  // name/ignored flag fully up to date without touching thumbnail data at
  // all (which never changes here, and is what makes a full refetch slow -
  // GET /players re-reads this job's whole player_positions.json, which for
  // a long match is hundreds of MB, just to re-derive images that already
  // haven't changed).
  function applyNamesUpdate(result: NamesUpdateOut) {
    setPlayers((prev) =>
      prev === null
        ? prev
        : prev.map((p) => {
            const ignored = result.ignored.includes(p.stable_id);
            return {
              ...p,
              name: result.names[String(p.stable_id)] ?? null,
              ignored,
              // Mirrors players.list_players' own has_thumbnail rule
              // (not ignored) rather than refetching to find out - an
              // Ignore/undo would otherwise leave this pointing at a
              // thumbnail URL the server has just started 404ing (or
              // vice versa) until the next full page load.
              has_thumbnail: !ignored,
            };
          }),
    );
  }

  async function resolve(action: () => Promise<NamesUpdateOut>) {
    setResolving(true);
    setResolveError(null);
    try {
      applyNamesUpdate(await action());
      setSelectedIds(new Set());
    } catch (err) {
      setResolveError(err instanceof Error ? err.message : String(err));
    } finally {
      setResolving(false);
    }
  }

  function handleAssign(name: string) {
    if (selectedPlayers.length === 0) return;
    void resolve(() => {
      const names = Object.fromEntries(selectedPlayers.map((p) => [String(p.stable_id), name]));
      return api.updateNames(job.id, names, ignoredIds);
    });
  }

  function handleIgnore() {
    if (selectedPlayers.length === 0) return;
    void resolve(() => {
      const ignored = [...ignoredIds, ...selectedPlayers.map((p) => p.stable_id)];
      return api.updateNames(job.id, {}, ignored);
    });
  }

  function handleUnName(stableId: number) {
    void resolve(() => api.updateNames(job.id, { [String(stableId)]: "" }, ignoredIds));
  }

  function handleUnIgnore(stableId: number) {
    void resolve(() => api.updateNames(job.id, {}, ignoredIds.filter((id) => id !== stableId)));
  }

  function toggleSelected(stableId: number) {
    setResolveError(null);
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(stableId)) next.delete(stableId);
      else next.add(stableId);
      return next;
    });
  }

  async function handleConfirm() {
    setConfirming(true);
    setResolveError(null);
    try {
      onJobUpdated(await api.finalizeJob(job.id));
      const res = await api.setPlayersConfirmed(job.id, true);
      setConfirmed(res.confirmed);
    } catch (err) {
      setResolveError(err instanceof Error ? err.message : String(err));
    } finally {
      setConfirming(false);
    }
  }

  async function handleConfirmRedo() {
    setRedoing(true);
    try {
      const res = await api.setPlayersConfirmed(job.id, false);
      setConfirmed(res.confirmed);
      setRedoDialogOpen(false);
    } finally {
      setRedoing(false);
    }
  }

  const locked = confirmed || resolving || confirming;

  // Confirm/Redo and the destructive full reset, floated to the right of the
  // same card Assign and Ignore live in (see ResolvePanel) - the "act on the
  // whole review" set ScoreSection keeps together in its own card, kept here
  // with the other controls so the players below get the full page width.
  // Not covered by the lock overlay (that only sits over the tiles), so
  // Redo stays clickable once confirmed.
  const completion = (
    <Stack direction="row" spacing={1.5} useFlexGap sx={{ alignItems: "center", flexWrap: "wrap", justifyContent: "flex-end" }}>
      {!confirmed && confirmDisabled && (
        <Typography variant="caption" color="warning.main" sx={{ display: "flex", alignItems: "center", gap: 0.5 }}>
          <HelpOutlineIcon fontSize="inherit" /> {unidentified.length} still unidentified
        </Typography>
      )}

      {confirmed ? (
        <Button variant="contained" color="warning" startIcon={<RestartAltIcon />} onClick={() => setRedoDialogOpen(true)}>
          Redo Player Identification
        </Button>
      ) : (
        <Tooltip title={confirmDisabled ? "Every player needs a name or Ignore before confirming" : ""}>
          <span>
            <Button variant="contained" disabled={confirmDisabled || confirming} onClick={() => void handleConfirm()}>
              {confirming ? "Confirming..." : "Confirm Player Identification"}
            </Button>
          </span>
        </Tooltip>
      )}

      <RedoButton
        label="Reset all players"
        confirmTitle="Reset all players?"
        confirmText={`This clears every player name and ignored flag set for "${job.original_filename}" and works out who the players are again from scratch, using the saved court to decide who was actually on it. The court calibration itself is kept. Stats, dashboard and video are reprocessed afterwards. This can't be undone.`}
        onConfirm={onRedoPlayers}
        disabled={locked}
      />
    </Stack>
  );

  return (
    <Box sx={{ height: "100%", minHeight: 0, display: "flex", flexDirection: "column" }}>
      <PlayerFramePreview jobId={job.id} player={previewPlayer} onClose={() => setPreviewPlayer(null)} />

      <ResolvePanel
        jobId={job.id}
        selectedPlayers={selectedPlayers}
        roster={roster}
        suggestedName={selectedSuggestedName}
        onAssign={handleAssign}
        onIgnore={handleIgnore}
        onClearSelection={() => {
          setResolveError(null);
          setSelectedIds(new Set());
        }}
        saving={resolving}
        disabled={locked}
        error={resolveError}
        completion={completion}
      />

      <SideSetFilter
        jobId={job.id}
        setOptions={setOptions}
        set={filterSet}
        side={filterSide}
        onSetChange={changeFilterSet}
        onSideChange={changeFilterSide}
        summary={
          filtered ? `${shownUnidentified.length} of ${unidentified.length} unidentified players shown` : null
        }
        loading={sidesLoading}
        error={filterActive ? sidesError : null}
      />

      {/* The one part of the page that scrolls - the controls above stay put.
          Its measured size is what pickTileWidth fits the tiles to. The
          overlay lives inside it (over the scrolled content, not over the
          viewport) so a confirmed, locked review still scrolls. */}
      <Box ref={setScrollEl} sx={{ flex: 1, minHeight: 0, overflowY: "auto" }}>
        <Box sx={{ position: "relative" }}>
          <LockOverlay
            active={confirmed}
            label="Redo Player Identification to make changes"
            onClick={() => setRedoDialogOpen(true)}
          />

          <Stack spacing={3}>
            {suggestedGroups.length > 0 && (
              <Box>
                <Stack direction="row" spacing={1} sx={{ alignItems: "center", mb: 1 }}>
                  <Typography variant="subtitle2">Suggested groups</Typography>
                  <Chip size="small" label={suggestedGroups.length} />
                  <Typography variant="caption" color="text.secondary">
                    Photos that look like the same player - check them, then name the whole group at once
                  </Typography>
                </Stack>
                {/* Cards size themselves to their photo count and wrap, so
                    the row fills with as many groups as fit. */}
                <Box sx={{ display: "flex", flexWrap: "wrap", alignItems: "flex-start", gap: 1.5 }}>
                  {suggestedGroups.map(({ group, parts }) => (
                    <SuggestedGroupCard
                      key={group.stable_ids.join("-")}
                      jobId={job.id}
                      group={group}
                      parts={parts}
                      tileWidth={tileWidth}
                      selectedIds={selectedIds}
                      onToggle={toggleSelected}
                      onPreview={setPreviewPlayer}
                      onSelect={(players) =>
                        setSelectedIds((prev) => {
                          const next = new Set(prev);
                          players.forEach((p) => next.add(p.stable_id));
                          return next;
                        })
                      }
                      disabled={locked}
                    />
                  ))}
                </Box>
              </Box>
            )}

            <GroupSection
              title={suggestedGroups.length > 0 ? "Other unidentified players" : "Unidentified players"}
              count={ungrouped.length}
              emptyHint={filtered ? "Nobody left to name on this side in this set." : "Nothing waiting to be named."}
              tileWidth={tileWidth}
            >
              {ungrouped.map((player) => (
                <UnidentifiedPlayerTile
                  key={player.stable_id}
                  jobId={job.id}
                  player={player}
                  selected={selectedIds.has(player.stable_id)}
                  onSelect={() => !locked && toggleSelected(player.stable_id)}
                  onPreview={() => setPreviewPlayer(player)}
                />
              ))}
            </GroupSection>

            <GroupSection
              title="Identified players"
              count={shownIdentified.length}
              emptyHint={filtered ? "Nobody named on this side in this set." : "Nobody's been named yet."}
              tileWidth={tileWidth}
            >
              {shownIdentified.map((player) => (
                <ResolvedPlayerTile
                  key={player.stable_id}
                  jobId={job.id}
                  player={player}
                  label={player.name ?? ""}
                  undoTooltip="Send back to Unidentified"
                  onUndo={() => handleUnName(player.stable_id)}
                  onPreview={() => setPreviewPlayer(player)}
                  disabled={locked}
                />
              ))}
            </GroupSection>

            <GroupSection
              title="Ignored players"
              count={shownIgnored.length}
              emptyHint={filtered ? "Nobody ignored on this side in this set." : "Nobody's been ignored."}
              tileWidth={tileWidth}
            >
              {shownIgnored.map((player) => (
                <ResolvedPlayerTile
                  key={player.stable_id}
                  jobId={job.id}
                  player={player}
                  label="Ignored"
                  undoTooltip="Send back to Unidentified"
                  onUndo={() => handleUnIgnore(player.stable_id)}
                  onPreview={() => setPreviewPlayer(player)}
                  disabled={locked}
                />
              ))}
            </GroupSection>
          </Stack>
        </Box>
      </Box>

      <Dialog open={redoDialogOpen} onClose={() => (redoing ? undefined : setRedoDialogOpen(false))}>
        <DialogTitle>Redo player identification?</DialogTitle>
        <DialogContent>
          <DialogContentText>
            This won't change any names or ignored flags - it just unlocks player identification for
            editing again until you confirm it once more.
          </DialogContentText>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setRedoDialogOpen(false)} disabled={redoing}>
            Cancel
          </Button>
          <Button color="warning" variant="contained" onClick={() => void handleConfirmRedo()} disabled={redoing}>
            {redoing ? "Working..." : "Confirm"}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
}
