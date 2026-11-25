export type JobStatus =
  | "uploaded"
  | "processing"
  | "awaiting_player_review"
  | "finalizing"
  | "complete"
  | "error"
  | "cancelled";

// One uploaded video within a job's `videos` list - see Job.videos below.
export interface VideoSegment {
  id: string;
  order: number;
  original_filename: string;
  duration_s: number | null;
  // User-provided at upload time, defaulting to the video's own recording-
  // date metadata when readable, else the upload date - see
  // Backend/API/video_metadata.py.
  date_played: string | null;
}

export interface Job {
  id: string;
  original_filename: string;
  created_at: string;
  updated_at: string;
  status: JobStatus;
  stage: string | null;
  completed_stages: string[];
  stage_durations_s: Record<string, number>;
  // When the pipeline last actually finished running - deliberately NOT
  // the same thing as updated_at, which bumps on essentially any change to
  // the job (a calibration save, a player rename), not just a completed
  // run. Null for a job that's never completed one, or one processed
  // before this field existed.
  processed_at: string | null;
  error: string | null;
  // The uploaded video's own length in seconds - null until the backend has
  // computed it (see Backend/API/routers/jobs_router.py's _ensure_duration).
  // For a multi-video job this mirrors segment 0's own duration_s - see
  // `videos` below for every segment.
  duration_s: number | null;
  // Segment 0's own date_played, mirrored here for convenience - same
  // reasoning as duration_s above.
  date_played: string | null;
  // Every video segment making up this job, in order - length 1 for an
  // ordinary single-video job.
  videos: VideoSegment[];
  // Only meaningful when videos.length > 1 - see CalibrationPanel.tsx's
  // "segmented court selections" toggle.
  segmented_calibration: boolean;
  // Video-list summary flags - always false/null for a job that isn't
  // "complete" yet, since neither player identification nor scoring exists
  // before then.
  needs_player_id: boolean;
  needs_scoring_review: boolean;
  // True only once the user has explicitly confirmed a real scoring result -
  // unlike needs_scoring_review, "nothing to review yet" is NOT confirmed.
  // The Setup tab locks Player Identification behind this.
  scoring_confirmed: boolean;
  // False both when nothing's been calibrated yet AND when a calibration
  // exists but is still an unreviewed suggestion (e.g. from the Court
  // Identification panel's "Try automatic detection") - see
  // Backend/API/schemas.JobOut.court_calibration_confirmed. The Setup tab is
  // a strict chain (Court, then Scoring, then Player Identification); this
  // locks the second link.
  court_calibration_confirmed: boolean;
  winner_team_name: string | null;
  // The other registered team's name - null unless scoring is configured
  // with two named teams and a winner has been determined. See
  // Backend/API/score.py's compute_summary.
  loser_team_name: string | null;
  // Whether a warmup period is confirmed for this video - when true,
  // warmup_start_s/warmup_end_s are the resolved absolute-video-time
  // bounds the player, thumbnails, and every rally/stat below already
  // restrict themselves to server-side (see Backend/API/warmup.py). Both
  // null when no warmup period is confirmed, meaning the whole video is in
  // play as before this feature existed.
  warmup_confirmed: boolean;
  warmup_start_s: number | null;
  warmup_end_s: number | null;
  // 1-based position in the pipeline queue while still waiting for a
  // worker to pick this job up - null once it's actually running, done,
  // or was never queued at all.
  queue_position: number | null;
}

export interface Player {
  stable_id: number;
  name: string | null;
  appearances: number;
  // Whether api.playerThumbnailUrl(jobId, stable_id) will actually return
  // an image for this player - false only for ignored detections, which
  // never get one. The photo itself never rides along in this payload
  // (decoding it is a video seek) - a tile fetches it lazily via that URL
  // instead, so only the ones actually on screen cost anything.
  has_thumbnail: boolean;
  thumbnail_frame_idx: number | null;
  thumbnail_timestamp_s: number | null;
  ignored: boolean;
}

export interface CandidateMatch {
  a: number;
  b: number;
  confidence: number;
}

// Detections the appearance model thinks are all the same person, joined
// up from the pairs above so the review UI can offer them as one "name all
// of these" unit - see API/services/players.build_candidate_groups.
export interface CandidateGroup {
  stable_ids: number[];
  // The same members split into the sub-groups that were joined on strong
  // evidence - each is very likely one person. The group is those sub-groups
  // joined further because nothing better was left, so the boundary between
  // parts is where to look if the group turns out to hold two people.
  parts: number[][];
  // The weakest link holding the group together, not the strongest.
  confidence: number;
  // Set when some member is already named, which makes that name the
  // obvious answer for the rest of the group.
  suggested_name: string | null;
}

export interface PlayersListOut {
  job_id: string;
  players: Player[];
  candidate_matches: CandidateMatch[];
  candidate_groups: CandidateGroup[];
  // True while the identities are pre-calibration placeholders - the court
  // has to be calibrated before players can be worked out or named at all.
  // See API/services/players.identification_is_provisional.
  provisional: boolean;
  // Whether the user has explicitly signed off on this video's player
  // identification - same pattern as ScoreConfig.confirmed.
  confirmed: boolean;
}

// Which detections were on each half of the court during one set - "a" is
// the half with court x below the net (the one containing the baseline the
// user marked), "b" the other half. Which side of the photo that is depends
// on the camera. See Backend/API/services/score.player_sides_per_set.
export interface SetSides {
  set_index: number;
  a: number[];
  b: number[];
}

export interface PlayerSidesOut {
  job_id: string;
  sets: SetSides[];
}

export interface NamesUpdateOut {
  job_id: string;
  names: Record<string, string>;
  ignored: number[];
}

export interface PlayerEvent {
  frame_idx: number;
  timestamp_s: number;
  action_type: string;
  // Confidence (0-1) of the trained action classifier's call on this hit -
  // null when action_type instead came from the "serve" timing rule or the
  // geometric-heuristic fallback (see ActionDetection.actionDetection's
  // NOTE ON ACCURACY / consolidate.py's CAVEATS).
  action_type_confidence: number | null;
  rally_index: number | null;
  // Ball speed immediately before/after this touch - m/s when real_units is
  // true, otherwise px/s (mirrors ball_speed.json's own real_units field).
  // null when the underlying ball_speed.json reading wasn't available.
  speed_in_m_per_s: number | null;
  speed_out_m_per_s: number | null;
  real_units: boolean;
  // Estimated ball height (metres) at this touch - only ever populated when
  // this job's calibration has a solved camera pose (see
  // CalibrationPointsOut.camera_pose_available); null otherwise.
  ball_height_m: number | null;
  // Gap since the previous touch in the same rally (seconds) - null for a
  // rally's first recorded touch.
  time_since_prev_touch_s: number | null;
  // Whether contact refinement (ActionDetection.contactRefinement) replaced
  // this touch's raw detected-frame contact point/speeds with a sub-frame,
  // ball-flight-arc estimate validated against the attributed player's own
  // tracked position - false means the fields above come from the older,
  // less accurate raw-frame method.
  contact_refined: boolean;
}

export interface PlayerStat {
  total_hits: number;
  hits_by_type: Record<string, number>;
  rallies_participated: number;
  rally_ending_touches: number;
  rally_ending_touch_rate: number | null;
  name: string | null;
  events: PlayerEvent[];
}

export interface Point {
  x: number;
  y: number;
}

// The near baseline corners + both attack lines, derived from the 4
// points below (see Backend's court.predict_court_geometry) - only
// present once calibrated, and purely a preview for drawing: never sent
// back when saving.
export interface PredictedCourtGeometry {
  near_left: Point;
  near_right: Point;
  attack_far_left: Point;
  attack_far_right: Point;
  attack_near_left: Point;
  attack_near_right: Point;
}

export interface CalibrationPointsOut {
  job_id: string;
  middle_left: Point;
  middle_right: Point;
  far_left: Point;
  far_right: Point;
  // The net's top edge above middle_left/middle_right - together with the
  // 4 ground points, gives enough known-height reference points to solve
  // the camera's full 3D pose (see net_top_calibrated/camera_pose_available
  // below), which is what makes ball-height estimation possible at all.
  net_top_left: Point;
  net_top_right: Point;
  net_height_m: number;
  calibrated: boolean;
  confirmed: boolean;
  // Whether net_top_left/net_top_right were actually dragged onto the net
  // (vs. left at their untouched preset guess) - camera pose/ball-height
  // estimation only ever runs once this is true.
  net_top_calibrated: boolean;
  // Whether a camera pose was actually solved from the 6 points - null
  // when net_top_calibrated is false, otherwise reflects whether pose
  // solving itself succeeded.
  camera_pose_available: boolean | null;
  // Mean reprojection error (pixels) of the solved camera pose - a rough
  // confidence signal, since single-view pose recovery has no external
  // ground truth to validate against otherwise.
  camera_pose_reprojection_error_px: number | null;
  predicted: PredictedCourtGeometry | null;
}

// POST .../calibration/auto's response - same shape as CalibrationPointsOut
// plus per-point model confidence. Always comes back with confirmed: false
// (see Backend/API/routers/calibration_router.auto_detect) - a starting
// suggestion to review/adjust, never a final answer.
export interface CalibrationAutoDetectOut extends CalibrationPointsOut {
  // 0-1, keyed by middle_left/middle_right/far_left/far_right - not a
  // reliable "trust this point" signal on its own (a wrong point can still
  // score high), but still worth flagging an obviously low one.
  confidences: Record<string, number>;
}

export interface WarmupConfig {
  job_id: string;
  start_s: number;
  // null means "the end of the video" - duration_s below always resolves
  // it to a concrete value for anything that needs one (e.g. a range
  // slider's max).
  end_s: number | null;
  confirmed: boolean;
  duration_s: number | null;
}

export interface Rally {
  rally_index: number;
  start_time_s: number;
  end_time_s: number;
  duration_s: number;
}

// GameStatusDetection's own raw no-play/play/service call for one
// contiguous stretch - see Backend/API/routers/results_router.
// get_game_status. Distinct from Rally above: a rally almost always
// contains a "service" segment followed by a "play" one, which Rally's own
// single start/end can't represent.
export interface GameStatusSegment {
  state: "no-play" | "play" | "service";
  start_time_s: number;
  end_time_s: number;
}

export interface GameStatusOut {
  job_id: string;
  segments: GameStatusSegment[];
  // RAW (not warmup-rebased) rally windows - same basis the Debug review
  // page's rally editor writes back via api.overrideRallies. See
  // Backend/API/routers/results_router.get_game_status's own doc comment.
  rallies: Rally[];
}

export interface ResultsOut {
  job_id: string;
  players: Record<string, PlayerStat>;
  rallies: Rally[];
  caveats: string[];
  dashboard_available: boolean;
  video_available: boolean;
}

export interface BallTrajectoryPoint {
  // Seconds, relative to the warmup period's start (same basis as every
  // other timestamp the player deals in) - see warmup.py.
  t: number;
  // Real-world court coordinates in metres, same system as
  // ActionQualityCategory instances' ball_court - can fall outside
  // [0, court_length_m] x [0, court_width_m] (a serve from behind the
  // baseline, tracking noise). Used for the corner Minimap annotation.
  // Null when this job has no court calibration yet - the point still
  // carries px/py in that case, just nothing Minimap can plot.
  x: number | null;
  y: number | null;
  // Raw source-video pixel coordinates of the same detection, when
  // available - used for the on-video Ball tracking annotation (see
  // BallTrackingOverlay.tsx). Null for a point with no pixel reading.
  px: number | null;
  py: number | null;
  // Estimated height (metres) above the court's ground plane - only
  // populated when this job's calibration includes a solved camera pose.
  // Used by BallTrajectoryOverlay to clip its arc once the ball descends
  // back below net height.
  height_m: number | null;
}

export interface BallTrajectory {
  job_id: string;
  points: BallTrajectoryPoint[];
  court_length_m: number;
  court_width_m: number;
  net_height_m: number;
  // The ORIGINAL uploaded video's own pixel resolution - what every px/py
  // above is measured in. NOT the currently-playing quality rendition's
  // resolution (see api.ts's sourceVideoUrl/VideoPlayer's quality prop):
  // those can differ once a viewer picks a lower-bitrate quality, and an
  // overlay sized from the <video> element's own decoded videoWidth/
  // videoHeight instead of this would misplace every annotation the moment
  // that happens. Null while ball_detection hasn't completed yet.
  frame_w: number | null;
  frame_h: number | null;
}

export interface PlayerBox {
  stable_id: number;
  // null for a still-unnamed detection - falls back to "#<stable_id>".
  name: string | null;
  // [x1, y1, x2, y2] in the source video's own pixel space.
  box: [number, number, number, number];
  // Real-world court metres under this player's feet, same coordinate
  // system as BallTrajectoryPoint.x/y - used by BallMinimap to place them
  // on the court diagram. Null for a job with no court calibration.
  court_x: number | null;
  court_y: number | null;
}

export interface PlayerTrajectoryFrame {
  // Same relative-to-warmup-start basis as BallTrajectoryPoint.t.
  t: number;
  players: PlayerBox[];
}

export interface PlayerTrajectory {
  job_id: string;
  frames: PlayerTrajectoryFrame[];
  // Same meaning as BallTrajectory.frame_w/frame_h - see there.
  frame_w: number | null;
  frame_h: number | null;
}

export interface TeamPlayer {
  stable_id: number;
  name: string | null;
  avg_court_x: number;
}

export interface RallyOutcome {
  rally_index: number;
  start_time_s: number;
  end_time_s: number;
  winning_team: "A" | "B" | null;
}

export interface RadarPoint {
  action_type: string;
  team_a_win_rate: number | null;
  team_b_win_rate: number | null;
  sample_size_a: number;
  sample_size_b: number;
}

export interface RosterOut {
  players: string[];
}

// A user-authored named group of roster players - distinct from
// MatchupOut's TeamPlayer below, which is a per-video geometric Team A/B
// split inferred from tracked court position, not a persistent named group.
export interface TeamEntry {
  id: string;
  name: string;
  players: string[];
}

export interface TeamRosterOut {
  teams: TeamEntry[];
}

export interface MatchupOut {
  job_id: string;
  available: boolean;
  reason: string | null;
  team_a: TeamPlayer[];
  team_b: TeamPlayer[];
  rallies: RallyOutcome[];
  wins_a: number;
  wins_b: number;
  radar: RadarPoint[];
  caveats: string[];
}

export type ScoreMethod = "none" | "manual" | "automatic";

export interface ScoreConfig {
  method: ScoreMethod;
  team_x_id: string | null;
  team_y_id: string | null;
  // Only meaningful for method "automatic" - flips which geometric side
  // (court x < 9m vs >= 9m) the ball-tracking serving-side heuristic treats
  // as "A" vs "B".
  invert_side: boolean;
  // Also "automatic"-only, on by default: fills in any set whose own
  // tracked-player data couldn't resolve which named team is on which
  // side, by assuming sides simply alternate each set from the nearest set
  // that did resolve.
  match_alternating_sides: boolean;
  compute_status: "idle" | "computing" | "done" | "error";
  compute_error: string | null;
  // Whether the user has explicitly signed off on the scoring shown in
  // the track editor - persisted so it survives a reload, and drives the
  // Setup tab's "Done"/"Needs attention" chip for Scoring Identification.
  confirmed: boolean;
}

export interface Set {
  set_index: number;
  start_rally_index: number;
  end_rally_index: number;
}

// "x"/"y" refer to the two roster teams identified in ScoreConfig
// (team_x_id/team_y_id) - unrelated to MatchupOut's anonymous, geometric
// "A"/"B" split above.
export interface RallyWinner {
  rally_index: number;
  set_index: number;
  winner: "x" | "y" | null;
  confidence: "auto" | "manual" | "uncertain";
}

export interface ScoreResult {
  sets: Set[];
  rallies: RallyWinner[];
  // True when the last automatic run had no named players to tell which team
  // is on which side, so it assumed team 1 started on the first side and the
  // teams swap each set. The winners are then only as good as that guess -
  // "Invert side" flips it. See Backend/API/services/score.compute_automatic.
  sides_assumed: boolean;
}

export interface ScoreOut {
  job_id: string;
  config: ScoreConfig;
  result: ScoreResult | null;
}

export interface ActionQualityInstance {
  frame_idx: number;
  timestamp_s: number;
  rally_index: number | null;
  player_stable_id: number | null;
  // "A"/"B" (MatchupOut's anonymous geometric split) - null whenever team
  // splitting is unavailable for this job, or couldn't be determined for
  // this specific player.
  team: "A" | "B" | null;
  // Named 0-1 sub-scores - which keys exist depends on the action type
  // (e.g. serve has speed/placement/trajectory_height). A factor is null
  // when it couldn't be computed for this instance.
  factors: Record<string, number | null>;
  // Weighted average of `factors` - null only when every factor was
  // unavailable.
  overall_score: number | null;
  // Raw values a couple of the factors above are derived from - (x, y)
  // metres, net at x=9.0. Null under the same conditions the corresponding
  // factor is null.
  ball_court: [number, number] | null;
  time_since_prev_touch_s: number | null;
  ball_height_m: number | null;
}

export interface ActionQualityPlayer {
  stable_id: number;
  average_score: number | null;
  count: number;
}

export interface ActionQualityCategory {
  // Fixed weights this category's overall_score values were computed with -
  // surfaced so the UI can label which factors contributed and how much.
  weights: Record<string, number>;
  // Fixed "ideal" values a UI can compare a raw instance value against
  // (e.g. Set's height_ideal_m/time_reference_s) - empty for a category
  // with no single meaningful "ideal" to show.
  reference: Record<string, number>;
  count: number;
  average_score: number | null;
  players: ActionQualityPlayer[];
  instances: ActionQualityInstance[];
}

export interface ActionQualityOut {
  job_id: string;
  // Whether team splitting found two well-tracked sides for this job -
  // when false, every team-relative factor (placement, blockers) is null
  // throughout, same "available" pattern as MatchupOut.
  teams_available: boolean;
  // Whether this job's calibration has a solved camera pose (net-top
  // points marked) - when false, every trajectory-height factor is null.
  height_available: boolean;
  serve: ActionQualityCategory;
  receive: ActionQualityCategory;
  set: ActionQualityCategory;
  spike: ActionQualityCategory;
  block: ActionQualityCategory;
  caveats: string[];
}

export interface PlayerQualityMatch {
  job_id: string;
  original_filename: string;
  average_score: number;
  count: number;
}

export interface PlayerQualityCategory {
  average_score: number | null;
  // Median of this player's own per-match average_score in this category -
  // the baseline each match entry is colored against.
  median_score: number | null;
  count: number;
  matches: PlayerQualityMatch[];
}

export interface QualitiesOut {
  // "original" (the untouched uploaded file) is always first, followed by
  // whichever of "1080p"/"720p"/"480p" actually got generated for this job
  // (highest to lowest).
  qualities: string[];
  // Display label for the "original" entry, e.g. "Original (1920x1080, 42 Mbps)".
  original_label: string;
}

export interface TeamPlayerSummary {
  name: string;
  total_hits: number;
  hits_by_type: Record<string, number>;
}

export interface TeamGameSummary {
  job_id: string;
  original_filename: string;
  set_wins: number;
  set_losses: number;
}

export interface TeamStatsOut {
  team_id: string;
  team_name: string;
  // Every complete game with a roster member named in it contributes to
  // total_hits/hits_by_type/players below, scored or not.
  games_total: number;
  // Only games where Scoring was configured with this team as team_x/
  // team_y contribute to the win/loss records and radar below - see
  // TeamStatsPage's own caveat text for why.
  games_with_scoring: number;
  match_wins: number;
  match_losses: number;
  set_wins: number;
  set_losses: number;
  radar: RadarPoint[];
  total_hits: number;
  hits_by_type: Record<string, number>;
  players: TeamPlayerSummary[];
  games: TeamGameSummary[];
}

// One game's contribution to a player's cross-game profile - see
// PlayerProfileOut below. team_id/team_name/result are null when this
// player isn't resolvable onto either of this game's two configured teams,
// or the game has no determinable winner yet.
export interface PlayerGame {
  job_id: string;
  original_filename: string;
  date_played: string | null;
  total_hits: number;
  rallies_participated: number;
  rally_ending_touches: number;
  hits_by_type: Record<string, number>;
  team_id: string | null;
  team_name: string | null;
  result: "win" | "loss" | null;
}

// Everything PlayerStatsPage needs for one player, rolled up across every
// complete game - served pre-computed from Backend/API/player_profiles.py's
// persisted store (see that module's docstring), not aggregated client-side.
export interface PlayerProfile {
  name: string;
  thumbnail_base64: string | null;
  total_hits: number;
  rallies_participated: number;
  rally_ending_touches: number;
  hits_by_type: Record<string, number>;
  games: PlayerGame[];
  radar: RadarPoint[];
  games_with_radar_data: number;
  quality_categories: Record<string, PlayerQualityCategory>;
}

// The lightweight slice PlayersPage's grid needs - no per-game breakdown,
// radar, or quality. The photo isn't inlined: the job/stable_id pair names
// the per-job thumbnail endpoint (api.playerThumbnailUrl) for a lazy <img>,
// both null when no game with a source video still on disk has this player.
export interface PlayerProfileSummary {
  name: string;
  thumbnail_job_id: string | null;
  thumbnail_stable_id: number | null;
  total_hits: number;
  rallies_participated: number;
  game_count: number;
}

export interface PlayerProfilesOut {
  players: PlayerProfileSummary[];
}

export interface AuthStatus {
  // Whether login is turned on globally - drives the Share dialog's own UI
  // (the switch, password form, etc.), NOT whether this specific browser
  // needs to authenticate - see login_required below for that.
  enabled: boolean;
  password_set: boolean;
  // ISO timestamp of when login will auto-disable itself - null while
  // login is off, or for a pre-existing config saved before this existed.
  expires_at: string | null;
  // Whether THIS browser specifically needs to log in - false for a LAN
  // visitor even while `enabled` is true for remote ones. LoginGate reads
  // this, not `enabled`, to decide whether to show the login screen.
  login_required: boolean;
  // Whether THIS browser is on the LAN - independent of whether login is
  // even on (unlike login_required above). SettingsMenu reads this to hide
  // the Share menu item entirely for a remote visitor, since every
  // /api/share/* call it could make is already blocked server-side anyway.
  is_lan: boolean;
}

export interface Captcha {
  captcha_id: string;
  image_base64: string;
}

// A fresh strong password to preview - purely a suggestion, nothing is
// saved server-side until it's actually submitted via authSetPassword.
export interface SuggestedPassword {
  password: string;
}

export interface PortStatus {
  port: number;
  status: "open" | "error" | "not_forwarded";
}

export interface ShareStatus {
  upnp_enabled: boolean;
  external_ip: string | null;
  local_ip: string;
  hostname: string | null;
  ports: PortStatus[];
  share_url: string;
  last_error: string | null;
}

// --- Configuration page (gear menu -> Configuration) -----------------
// Backend/API/services/heuristics.py is the source of truth for all of
// this - the registry below is static metadata describing every stage's
// tunable heuristics, while profiles carry the actual (editable) values.

export type HeuristicParamType = "float" | "int" | "enum";

export interface HeuristicParam {
  // "DICT_NAME.subkey" for a param overriding one entry of a module-level
  // dict constant, a plain module attribute name otherwise - opaque to the
  // frontend either way, just the identifier round-tripped back on save.
  key: string;
  label: string;
  description: string;
  type: HeuristicParamType;
  default: number | string;
  min: number | null;
  max: number | null;
  step: number | null;
  options: string[] | null;
  // Sub-heading to cluster related params under within a stage - null when
  // a stage's params don't need sub-grouping.
  group: string | null;
}

export interface HeuristicStage {
  // Matches Frontend/src/lib/stages.ts's STAGE_LABELS keys exactly (see
  // PHASE_ONE_STAGES/PHASE_TWO_STAGES) - the Configuration page's flowchart
  // reuses those same stage keys/labels so it lines up with a job's own
  // progress view.
  key: string;
  label: string;
  phase: "preprocessing" | "postprocessing";
  summary: string;
  params: HeuristicParam[];
}

export interface HeuristicsRegistry {
  stages: HeuristicStage[];
}

export type HeuristicValues = Record<string, Record<string, number | string>>;

export interface HeuristicProfile {
  id: string;
  name: string;
  is_default: boolean;
  values: HeuristicValues;
}

export interface HeuristicsState {
  active_profile_id: string;
  profiles: HeuristicProfile[];
}
