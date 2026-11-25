import { useEffect, useMemo, useState } from "react";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Card from "@mui/material/Card";
import Chip from "@mui/material/Chip";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import { api } from "../../lib/api";
import type { CalibrationPointsOut, Point } from "../../lib/types";

// "a" is the half of the court with court x below the net - the half that
// contains the baseline the user marked - and "b" the other half. The same
// geometric A/B split teams.py and score.py use everywhere else, not a named
// team. Which half of the *photo* each is depends on the camera, so the
// labels shown to the user are worked out from the geometry (see sideLabels)
// rather than assumed.
export type CourtSide = "a" | "b";

export interface SetOption {
  index: number;
  label: string;
}

// One blue for the whole control (photo areas and set chips alike), fixed
// rather than the theme's teal primary: the areas sit on top of a photo of a
// court, where a colour that reads as "this is selectable" matters more than
// matching the app chrome. Given as an rgb triplet so every state below is
// just a different alpha.
const ACCENT_RGB = "59, 130, 246";
const ACCENT_BRIGHT_RGB = "96, 165, 250";

// Keeps the part of a polygon where `inside(p) >= 0` (Sutherland-Hodgman
// against a single line), and reports where the polygon's edges crossed it.
function clipToHalfPlane(polygon: Point[], inside: (p: Point) => number): { clipped: Point[]; crossings: Point[] } {
  const clipped: Point[] = [];
  const crossings: Point[] = [];
  for (let i = 0; i < polygon.length; i++) {
    const current = polygon[i];
    const next = polygon[(i + 1) % polygon.length];
    const currentValue = inside(current);
    const nextValue = inside(next);
    if (currentValue >= 0) clipped.push(current);
    if (currentValue >= 0 !== (nextValue >= 0)) {
      const t = currentValue / (currentValue - nextValue);
      const crossing = { x: current.x + t * (next.x - current.x), y: current.y + t * (next.y - current.y) };
      clipped.push(crossing);
      crossings.push(crossing);
    }
  }
  return { clipped, crossings };
}

interface SideGeometry {
  polygons: Record<CourtSide, Point[]>;
  // Where the two halves meet, clipped to the photo - drawn so the split is
  // visible.
  seam: [Point, Point] | null;
}

// Splits the WHOLE photo in two along the net, rather than outlining the
// court: the net line (through the two net-line calibration points, extended
// to the edges of the photo) is the halfway point of the court, and each
// side of it is a big, forgiving area to point at - the court's own outline
// is a small target that shrinks with perspective and often runs off the
// photo anyway.
//
// Which half is which: the point the tool calls "far_left/far_right" is the
// baseline the user MARKED, which is court x=0 (see CourtDetection/court.py's
// NOTE) - side A's end line - so side A is whichever side of the net line
// those two points are on. Checked against real tracking data: players with
// court x < the net stand on exactly that half of the photo.
//
// Null when the net line doesn't cross the photo at all, i.e. there is no
// halfway point in view to split on.
function sideGeometry(points: CalibrationPointsOut, size: { w: number; h: number }): SideGeometry | null {
  const start = points.middle_left;
  const dx = points.middle_right.x - start.x;
  const dy = points.middle_right.y - start.y;
  if (Math.hypot(dx, dy) < 1) return null;

  // Positive on one side of the net line, negative on the other.
  const sideOfNet = (p: Point) => dx * (p.y - start.y) - dy * (p.x - start.x);
  const markedBaseline = sideOfNet(points.far_left) + sideOfNet(points.far_right);
  if (markedBaseline === 0) return null;
  const sign = markedBaseline > 0 ? 1 : -1;

  const frame: Point[] = [
    { x: 0, y: 0 },
    { x: size.w, y: 0 },
    { x: size.w, y: size.h },
    { x: 0, y: size.h },
  ];
  const a = clipToHalfPlane(frame, (p) => sign * sideOfNet(p));
  const b = clipToHalfPlane(frame, (p) => -sign * sideOfNet(p));
  if (a.clipped.length < 3 || b.clipped.length < 3) return null;

  return { polygons: { a: a.clipped, b: b.clipped }, seam: a.crossings.length >= 2 ? [a.crossings[0], a.crossings[1]] : null };
}

function polygonCenter(polygon: Point[]): Point {
  return {
    x: polygon.reduce((sum, p) => sum + p.x, 0) / polygon.length,
    y: polygon.reduce((sum, p) => sum + p.y, 0) / polygon.length,
  };
}

// "Left side"/"Right side" when the two halves sit beside each other in the
// photo (a camera on the sideline), "Near side"/"Far side" when one is in
// front of the other (a camera behind a baseline) - whichever way this
// particular video was filmed, instead of a label that's wrong half the time.
function sideLabels(polygons: Record<CourtSide, Point[]>): Record<CourtSide, string> {
  const a = polygonCenter(polygons.a);
  const b = polygonCenter(polygons.b);
  const dx = a.x - b.x;
  const dy = a.y - b.y;
  if (Math.abs(dx) >= Math.abs(dy)) {
    return dx < 0 ? { a: "Left side", b: "Right side" } : { a: "Right side", b: "Left side" };
  }
  // Larger y is lower in the photo, i.e. closer to the camera.
  return dy > 0 ? { a: "Near side", b: "Far side" } : { a: "Far side", b: "Near side" };
}

function labelPosition(polygon: Point[], size: { w: number; h: number }): { left: string; top: string } {
  const center = polygonCenter(polygon);
  // A half that runs off the edge of the photo has its centre off-photo too,
  // so the label is kept on the visible part rather than following it.
  const clamp = (value: number) => Math.min(88, Math.max(12, value));
  return { left: `${clamp((center.x / size.w) * 100)}%`, top: `${clamp((center.y / size.h) * 100)}%` };
}

// A photo of the court with no people on it (the same median "clean plate"
// the Court Identification step uses), split in half along the net, with each
// half laid over as a blue area. Hovering brightens a half, clicking selects
// it, and clicking the selected one again clears it.
function CourtSidePicker({
  jobId,
  side,
  onSideChange,
}: {
  jobId: string;
  side: CourtSide | null;
  onSideChange: (side: CourtSide | null) => void;
}) {
  const [imageUrl, setImageUrl] = useState<string | null>(null);
  const [points, setPoints] = useState<CalibrationPointsOut | null>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const [hovered, setHovered] = useState<CourtSide | null>(null);
  const [failed, setFailed] = useState(false);
  // Needs both the calibration points and the photo's own size (the split
  // runs edge to edge), so it can only be worked out once both have arrived.
  const geometry = useMemo(() => (points && size ? sideGeometry(points, size) : null), [points, size]);

  useEffect(() => {
    let cancelled = false;
    let objectUrl: string | null = null;
    api
      .getCalibrationFrame(jobId)
      .then((url) => {
        if (cancelled) {
          URL.revokeObjectURL(url);
          return;
        }
        objectUrl = url;
        setImageUrl(url);
      })
      .catch(() => !cancelled && setFailed(true));
    api
      .getCalibrationPoints(jobId)
      .then((result) => !cancelled && setPoints(result))
      .catch(() => !cancelled && setFailed(true));
    return () => {
      cancelled = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [jobId]);

  const aspect = size ? `${size.w} / ${size.h}` : "16 / 9";
  const polygons = geometry?.polygons ?? null;
  const seam = geometry?.seam ?? null;
  const labels = polygons ? sideLabels(polygons) : null;
  // Loaded both, yet no split to show: the net isn't in the photo.
  const unsplittable = points !== null && size !== null && geometry === null;

  return (
    <Box
      sx={{
        position: "relative",
        width: "100%",
        aspectRatio: aspect,
        borderRadius: 1,
        overflow: "hidden",
        bgcolor: "action.hover",
        lineHeight: 0,
      }}
    >
      {imageUrl && (
        <Box
          component="img"
          src={imageUrl}
          alt="The court with nobody on it"
          onLoad={(event) => setSize({ w: event.currentTarget.naturalWidth, h: event.currentTarget.naturalHeight })}
          sx={{ position: "absolute", inset: 0, width: "100%", height: "100%", display: "block", objectFit: "fill" }}
        />
      )}

      {(failed || unsplittable) && (
        <Typography
          variant="caption"
          color="text.secondary"
          sx={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", p: 1, textAlign: "center", lineHeight: 1.3, bgcolor: unsplittable ? "rgba(0, 0, 0, 0.55)" : undefined }}
        >
          {failed ? "Couldn't load the court photo." : "The net isn't in this photo, so it can't be split into sides."}
        </Typography>
      )}

      {polygons && labels && size && (
        <>
          <svg
            viewBox={`0 0 ${size.w} ${size.h}`}
            preserveAspectRatio="none"
            style={{ position: "absolute", inset: 0, width: "100%", height: "100%" }}
          >
            {(["a", "b"] as CourtSide[]).map((key) => {
              const selected = side === key;
              const hover = hovered === key;
              // Each half now covers the whole photo, so the idle wash is
              // kept faint enough to leave the court readable; hover jumps
              // brighter (the invitation to click), and a selected half
              // stays lit with a solid outline so it reads as chosen even
              // after the pointer leaves.
              const fillAlpha = hover ? 0.5 : selected ? 0.38 : 0.22;
              const rgb = hover || selected ? ACCENT_BRIGHT_RGB : ACCENT_RGB;
              return (
                <polygon
                  key={key}
                  points={polygons[key].map((p) => `${p.x},${p.y}`).join(" ")}
                  role="button"
                  tabIndex={0}
                  aria-pressed={selected}
                  aria-label={`${labels[key]} of the court`}
                  onMouseEnter={() => setHovered(key)}
                  onMouseLeave={() => setHovered((current) => (current === key ? null : current))}
                  onFocus={() => setHovered(key)}
                  onBlur={() => setHovered((current) => (current === key ? null : current))}
                  onClick={() => onSideChange(selected ? null : key)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      onSideChange(selected ? null : key);
                    }
                  }}
                  vectorEffect="non-scaling-stroke"
                  style={{
                    fill: `rgba(${rgb}, ${fillAlpha})`,
                    // Only a selected half gets an outline: an idle one's
                    // would just trace the edge of the photo. It sits half
                    // outside the photo (the SVG clips it), so it is drawn
                    // twice as thick as it reads.
                    stroke: selected ? `rgb(${ACCENT_BRIGHT_RGB})` : "none",
                    strokeWidth: 6,
                    strokeLinejoin: "round",
                    cursor: "pointer",
                    outline: "none",
                    transition: "fill 0.12s ease",
                  }}
                />
              );
            })}
            {/* The halfway point itself, so it's clear where the photo splits. */}
            {seam && (
              <line
                x1={seam[0].x}
                y1={seam[0].y}
                x2={seam[1].x}
                y2={seam[1].y}
                stroke="rgba(255, 255, 255, 0.85)"
                strokeWidth={2}
                strokeDasharray="6 4"
                vectorEffect="non-scaling-stroke"
                style={{ pointerEvents: "none" }}
              />
            )}
          </svg>

          {(["a", "b"] as CourtSide[]).map((key) => (
            <Box
              key={key}
              sx={{
                position: "absolute",
                ...labelPosition(polygons[key], size),
                transform: "translate(-50%, -50%)",
                pointerEvents: "none",
                px: 0.75,
                py: 0.25,
                borderRadius: 0.5,
                bgcolor: "rgba(0, 0, 0, 0.6)",
                color: "#fff",
                fontSize: 11,
                lineHeight: 1.3,
                fontWeight: side === key ? 700 : 500,
                whiteSpace: "nowrap",
              }}
            >
              {labels[key]}
            </Box>
          ))}
        </>
      )}
    </Box>
  );
}

interface SideSetFilterProps {
  jobId: string;
  // One entry per set in the confirmed scoring, in order. Empty when there's
  // no set structure to pick from (the side picker still works, over the
  // whole video).
  setOptions: SetOption[];
  set: number | null;
  side: CourtSide | null;
  onSetChange: (set: number | null) => void;
  onSideChange: (side: CourtSide | null) => void;
  // "12 of 212 unidentified players shown" - null when nothing's filtered.
  summary: string | null;
  loading: boolean;
  error: string | null;
}

// The settings row under the Player Identification controls: pick a set and a
// side of the court and the review narrows to the detections that stood on
// that side during that set. A set says who is on which side of the net (and
// teams swap ends between sets), so this turns a wall of fragments from the
// whole match into the handful of people who could actually be on one half of
// the court at one time. Purely a view - nothing here changes any name, and
// clearing it shows everyone again.
export function SideSetFilter({ jobId, setOptions, set, side, onSetChange, onSideChange, summary, loading, error }: SideSetFilterProps) {
  const active = set !== null || side !== null;

  return (
    <Card variant="outlined" sx={{ p: 1.5, mb: 2, flexShrink: 0 }}>
      <Stack direction="row" spacing={2} sx={{ alignItems: "center" }}>
        <Box sx={{ width: "clamp(170px, 16vw, 230px)", flexShrink: 0 }}>
          <CourtSidePicker jobId={jobId} side={side} onSideChange={onSideChange} />
        </Box>

        <Stack spacing={1} sx={{ flex: 1, minWidth: 0 }}>
          <Box>
            <Typography variant="subtitle2">Set and side</Typography>
            <Typography variant="caption" color="text.secondary">
              Pick a set, then click a half of the court, to see only the players who were there.
            </Typography>
          </Box>

          {setOptions.length > 0 && (
            <Stack direction="row" spacing={0.75} sx={{ flexWrap: "wrap", rowGap: 0.75 }}>
              {[{ index: null as number | null, label: "All sets" }, ...setOptions].map((option) => {
                const selected = set === option.index;
                return (
                  <Chip
                    key={option.index ?? "all"}
                    size="small"
                    label={option.label}
                    variant={selected ? "filled" : "outlined"}
                    onClick={() => onSetChange(selected && option.index !== null ? null : option.index)}
                    sx={{
                      borderColor: `rgba(${ACCENT_RGB}, 0.7)`,
                      ...(selected && {
                        bgcolor: `rgb(${ACCENT_RGB})`,
                        color: "#fff",
                        "&:hover": { bgcolor: `rgb(${ACCENT_BRIGHT_RGB})` },
                      }),
                    }}
                  />
                );
              })}
            </Stack>
          )}

          <Stack direction="row" spacing={1} sx={{ alignItems: "center", flexWrap: "wrap" }}>
            <Typography variant="caption" color={error ? "error" : "text.secondary"}>
              {error ?? (loading ? "Working out who stood where..." : summary ?? "Showing everyone.")}
            </Typography>
            {active && (
              <Button
                size="small"
                onClick={() => {
                  onSetChange(null);
                  onSideChange(null);
                }}
              >
                Clear filter
              </Button>
            )}
          </Stack>
        </Stack>
      </Stack>
    </Card>
  );
}
