import type {
  ActionQualityOut,
  AuthStatus,
  BallTrajectory,
  CalibrationAutoDetectOut,
  CalibrationPointsOut,
  Captcha,
  GameStatusOut,
  HeuristicsRegistry,
  HeuristicsState,
  HeuristicValues,
  HeuristicProfile,
  Job,
  MatchupOut,
  NamesUpdateOut,
  Point,
  PlayerProfile,
  PlayerProfilesOut,
  PlayerSidesOut,
  PlayersListOut,
  PlayerTrajectory,
  QualitiesOut,
  ResultsOut,
  RosterOut,
  ScoreConfig,
  ScoreMethod,
  ScoreOut,
  ScoreResult,
  ShareStatus,
  SuggestedPassword,
  TeamRosterOut,
  TeamStatsOut,
  WarmupConfig,
} from "./types";

// Derived from wherever this page was itself loaded from, rather than a
// hardcoded "http://127.0.0.1:8000" - a device on the LAN loading the
// frontend via the host machine's own IP (e.g. http://192.168.1.27:5173,
// see vite.config.ts's server.host) would otherwise have its browser call
// 127.0.0.1:8000, which resolves to THAT device's own loopback, not the
// host serving the app. VITE_API_BASE still overrides this when the API
// genuinely lives somewhere else (a separate host/port from the frontend).
//
// Port 5173 specifically means "loaded straight from the Vite dev server"
// (its own default port, see vite.config.ts) - there's no proxy in front of
// it, so the backend has to be reached directly, cross-port, same as
// before. Anything else - notably 443/no port at all - means this was
// loaded through the Caddy reverse proxy (see ../../Caddyfile), which
// already forwards /api/* to the backend from the SAME origin the page
// came from. A relative base (same origin) is required there, not a
// cross-port URL: the backend's own 8000 isn't even reachable from outside
// the LAN once Share is on, since only 80/443 get forwarded to it (see
// Backend/API/share.py's SHARE_PORTS) - and even on the LAN, a hardcoded
// "http://" call from an https:// page would get blocked as mixed content.
const API_BASE =
  import.meta.env.VITE_API_BASE ??
  (window.location.port === "5173" ? `${window.location.protocol}//${window.location.hostname}:8000` : "");

// Only ever meaningful once login has actually been turned on (see
// auth.py's module docstring) - reading/writing this is always safe even
// then, since AuthMiddleware just ignores a missing/stale token when
// login is off.
const AUTH_TOKEN_KEY = "vva_auth_token";

function getAuthToken(): string | null {
  try {
    return localStorage.getItem(AUTH_TOKEN_KEY);
  } catch {
    return null;
  }
}

function setAuthToken(token: string | null) {
  try {
    if (token) localStorage.setItem(AUTH_TOKEN_KEY, token);
    else localStorage.removeItem(AUTH_TOKEN_KEY);
  } catch {
    // localStorage unavailable (private browsing, etc.) - login just won't
    // persist across a reload, but the current session still works.
  }
}

function authHeaders(): Record<string, string> {
  const token = getAuthToken();
  return token ? { Authorization: `Bearer ${token}` } : {};
}

// For the handful of endpoints loaded as a plain <img>/<video> src rather
// than through fetch() - those can't carry a custom Authorization header,
// so the same token travels as a query param instead (AuthMiddleware
// accepts either - see main.py).
function withAuthQuery(url: string): string {
  const token = getAuthToken();
  if (!token) return url;
  const separator = url.includes("?") ? "&" : "?";
  return `${url}${separator}token=${encodeURIComponent(token)}`;
}

async function handleErrorResponse(res: Response): Promise<never> {
  if (res.status === 401) {
    // The stored token is gone or expired - drop it and let whoever's
    // listening (LoginGate) fall back to the login screen, rather than
    // every call site having to check for this individually.
    setAuthToken(null);
    window.dispatchEvent(new Event("auth:unauthorized"));
  }

  let detail = res.statusText;
  try {
    const body = await res.json();
    detail = body.detail ?? detail;
  } catch {
    // response wasn't JSON - fall back to the status text
  }
  throw new Error(detail);
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers: { ...authHeaders(), ...(init?.headers ?? {}) },
  });

  if (!res.ok) return handleErrorResponse(res);

  return res.json() as Promise<T>;
}

export const api = {
  // One atomic request creates the whole job with every segment it will
  // ever have - files[0] becomes segment 0 (the job's own
  // original_filename/date_played), files[1:] become segments 1..N. See
  // Backend/API/routers/jobs_router.py's upload_video for why there's no
  // separate "add another video later" call.
  uploadVideos(files: File[]): Promise<Job> {
    const form = new FormData();
    for (const file of files) form.append("files", file);
    return request<Job>("/api/jobs", { method: "POST", body: form });
  },

  setVideoDatePlayed(jobId: string, segmentId: string, datePlayed: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}/videos/${segmentId}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ date_played: datePlayed }),
    });
  },

  listJobs(): Promise<Job[]> {
    return request<Job[]>("/api/jobs");
  },

  getJob(jobId: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}`);
  },

  processJob(jobId: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}/process`, { method: "POST" });
  },

  finalizeJob(jobId: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}/finalize`, { method: "POST" });
  },

  redoJob(jobId: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}/redo`, { method: "POST" });
  },

  // Cheap path for a calibration change on an already-complete job - see
  // jobs_router.recalibrate_job. Re-picks the ball from its saved raw
  // candidates and re-derives player court coordinates/auto-ignores instead
  // of re-running tracking/detection from scratch (falls back to a full
  // reprocess server-side for a job old enough not to have that raw data).
  recalibrateJob(jobId: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}/recalibrate`, { method: "POST" });
  },

  // jobs_router.reset_players. Clears every name and ignored flag AND works
  // the identities out again from scratch - the court gate, the zone/side
  // weighting and the off-court auto-ignore all live in consolidation, so a
  // reset that only cleared the files would hand back every raw detection
  // with nothing ignored. Returns the job, now reprocessing.
  resetPlayers(jobId: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}/players/reset`, { method: "POST" });
  },

  cancelJob(jobId: string): Promise<Job> {
    return request<Job>(`/api/jobs/${jobId}/cancel`, { method: "POST" });
  },

  async deleteJob(jobId: string): Promise<void> {
    const res = await fetch(`${API_BASE}/api/jobs/${jobId}`, { method: "DELETE", headers: authHeaders() });
    if (!res.ok) await handleErrorResponse(res);
  },

  async getCalibrationFrame(jobId: string): Promise<string> {
    const res = await fetch(`${API_BASE}/api/jobs/${jobId}/calibration/frame`, { headers: authHeaders() });
    if (!res.ok) await handleErrorResponse(res);
    const blob = await res.blob();
    return URL.createObjectURL(blob);
  },

  getCalibrationPoints(jobId: string): Promise<CalibrationPointsOut> {
    return request<CalibrationPointsOut>(`/api/jobs/${jobId}/calibration`);
  },

  setCalibrationPoints(
    jobId: string,
    middleLeft: Point,
    middleRight: Point,
    farLeft: Point,
    farRight: Point,
    netTopLeft: Point,
    netTopRight: Point,
    netHeightM: number,
  ): Promise<CalibrationPointsOut> {
    return request<CalibrationPointsOut>(`/api/jobs/${jobId}/calibration`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        middle_left: middleLeft,
        middle_right: middleRight,
        far_left: farLeft,
        far_right: farRight,
        net_top_left: netTopLeft,
        net_top_right: netTopRight,
        net_height_m: netHeightM,
      }),
    });
  },

  setCalibrationConfirmed(jobId: string, confirmed: boolean): Promise<CalibrationPointsOut> {
    return request<CalibrationPointsOut>(`/api/jobs/${jobId}/calibration/confirm`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ confirmed }),
    });
  },

  // Runs the trained court-keypoint model against this job's calibration
  // frame and saves whatever it finds as an unconfirmed starting
  // suggestion - see calibration_router.auto_detect. Throws (via
  // handleErrorResponse) with a plain-language message when the model
  // finds no court at all in the frame.
  autoDetectCalibration(jobId: string): Promise<CalibrationAutoDetectOut> {
    return request<CalibrationAutoDetectOut>(`/api/jobs/${jobId}/calibration/auto`, { method: "POST" });
  },

  // The whole frame one player's thumbnail was cut from, boxed - an <img>
  // src rather than a fetch, so the browser only pays the server's video
  // seek for the player a reviewer actually opens, and caches it after.
  // Needs API_BASE/withAuthQuery same as every other <img>/<video> src
  // getter here (dashboardUrl, videoUrl, sourceVideoUrl) - a bare relative
  // path resolves against whatever origin the page itself loaded from,
  // which is the Vite dev server (5173) rather than the API (8000) in the
  // standard local dev setup, and carries no auth token once Share/login
  // is on - either way the image 404s/401s and just shows broken.
  playerFrameUrl(jobId: string, stableId: number): string {
    return withAuthQuery(`${API_BASE}/api/jobs/${jobId}/players/${stableId}/frame`);
  },

  // A single player's photo - an <img loading="lazy"> src rather than a
  // fetch, same reasoning as playerFrameUrl above: GET /players only ever
  // returns metadata now (see players.list_players), so this is what
  // actually costs the video seek, and only for whichever tiles the
  // browser decides are worth loading. identification=true asks for the
  // spotlighted variant used on the still-unidentified tiles; the server
  // transparently falls back to the plain crop when there's nothing to
  // spotlight, so callers never need to know in advance which one exists.
  playerThumbnailUrl(jobId: string, stableId: number, identification = false): string {
    const suffix = identification ? "?identification=true" : "";
    return withAuthQuery(`${API_BASE}/api/jobs/${jobId}/players/${stableId}/thumbnail${suffix}`);
  },

  getPlayers(jobId: string): Promise<PlayersListOut> {
    return request<PlayersListOut>(`/api/jobs/${jobId}/players`);
  },

  // Which half of the court every detection was on, set by set - fetched only
  // once a reviewer picks a set/side to filter by, since the server has to
  // walk every tracked frame to answer it (see players_router.get_sides).
  getPlayerSides(jobId: string): Promise<PlayerSidesOut> {
    return request<PlayerSidesOut>(`/api/jobs/${jobId}/players/sides`);
  },

  updateNames(jobId: string, names: Record<string, string>, ignored: number[] = []): Promise<NamesUpdateOut> {
    return request<NamesUpdateOut>(`/api/jobs/${jobId}/players/names`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ names, ignored }),
    });
  },

  setPlayersConfirmed(jobId: string, confirmed: boolean): Promise<PlayersListOut> {
    return request<PlayersListOut>(`/api/jobs/${jobId}/players/confirm`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ confirmed }),
    });
  },

  getResults(jobId: string): Promise<ResultsOut> {
    return request<ResultsOut>(`/api/jobs/${jobId}/results`);
  },

  getBallTrajectory(jobId: string): Promise<BallTrajectory> {
    return request<BallTrajectory>(`/api/jobs/${jobId}/ball-trajectory`);
  },

  getGameStatus(jobId: string): Promise<GameStatusOut> {
    return request<GameStatusOut>(`/api/jobs/${jobId}/game-status`);
  },

  // Raw (not warmup-rebased) rally windows - see results_router.
  // override_rallies. `rallies` only needs start_time_s/end_time_s; the
  // server recomputes rally_index/start_frame/end_frame/duration_s and
  // returns the full corrected GameStatusOut.
  overrideRallies(jobId: string, rallies: { start_time_s: number; end_time_s: number }[]): Promise<GameStatusOut> {
    return request<GameStatusOut>(`/api/jobs/${jobId}/game-status/rallies`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ rallies }),
    });
  },

  getPlayerTrajectory(jobId: string): Promise<PlayerTrajectory> {
    return request<PlayerTrajectory>(`/api/jobs/${jobId}/player-trajectory`);
  },

  getMatchup(jobId: string): Promise<MatchupOut> {
    return request<MatchupOut>(`/api/jobs/${jobId}/matchup`);
  },

  getActionQuality(jobId: string): Promise<ActionQualityOut> {
    return request<ActionQualityOut>(`/api/jobs/${jobId}/action-quality`);
  },

  getRoster(): Promise<RosterOut> {
    return request<RosterOut>("/api/roster");
  },

  addToRoster(name: string): Promise<RosterOut> {
    return request<RosterOut>("/api/roster", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name }),
    });
  },

  removeFromRoster(name: string): Promise<RosterOut> {
    return request<RosterOut>(`/api/roster/${encodeURIComponent(name)}`, { method: "DELETE" });
  },

  getTeams(): Promise<TeamRosterOut> {
    return request<TeamRosterOut>("/api/teams");
  },

  createTeam(name: string, players: string[]): Promise<TeamRosterOut> {
    return request<TeamRosterOut>("/api/teams", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, players }),
    });
  },

  updateTeam(teamId: string, name: string, players: string[]): Promise<TeamRosterOut> {
    return request<TeamRosterOut>(`/api/teams/${teamId}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, players }),
    });
  },

  deleteTeam(teamId: string): Promise<TeamRosterOut> {
    return request<TeamRosterOut>(`/api/teams/${teamId}`, { method: "DELETE" });
  },

  getTeamStats(teamId: string): Promise<TeamStatsOut> {
    return request<TeamStatsOut>(`/api/teams/${teamId}/stats`);
  },

  getPlayerProfiles(): Promise<PlayerProfilesOut> {
    return request<PlayerProfilesOut>("/api/players/profiles");
  },

  getPlayerProfile(name: string): Promise<PlayerProfile> {
    return request<PlayerProfile>(`/api/players/${encodeURIComponent(name)}/profile`);
  },

  getScore(jobId: string): Promise<ScoreOut> {
    return request<ScoreOut>(`/api/jobs/${jobId}/score`);
  },

  saveScoreConfig(
    jobId: string,
    method: ScoreMethod,
    teamXId: string | null,
    teamYId: string | null,
    invertSide: boolean,
    matchAlternatingSides: boolean,
  ): Promise<ScoreConfig> {
    return request<ScoreConfig>(`/api/jobs/${jobId}/score/config`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        method,
        team_x_id: teamXId,
        team_y_id: teamYId,
        invert_side: invertSide,
        match_alternating_sides: matchAlternatingSides,
      }),
    });
  },

  setScoreConfirmed(jobId: string, confirmed: boolean): Promise<ScoreConfig> {
    return request<ScoreConfig>(`/api/jobs/${jobId}/score/confirm`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ confirmed }),
    });
  },

  computeScore(
    jobId: string,
    rangeType: "match" | "sets" | "rallies" = "match",
    rangeStart?: number,
    rangeEnd?: number,
  ): Promise<ScoreConfig> {
    return request<ScoreConfig>(`/api/jobs/${jobId}/score/compute`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ range_type: rangeType, range_start: rangeStart ?? null, range_end: rangeEnd ?? null }),
    });
  },

  updateSetBoundary(jobId: string, rallyIndex: number, split: boolean): Promise<ScoreResult> {
    return request<ScoreResult>(`/api/jobs/${jobId}/score/sets/${rallyIndex}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ split }),
    });
  },

  setRallyWinner(jobId: string, rallyIndex: number, winner: "x" | "y" | null): Promise<ScoreResult> {
    return request<ScoreResult>(`/api/jobs/${jobId}/score/rallies/${rallyIndex}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ winner }),
    });
  },

  resetScores(jobId: string): Promise<ScoreResult> {
    return request<ScoreResult>(`/api/jobs/${jobId}/score/reset`, { method: "POST" });
  },

  getWarmup(jobId: string): Promise<WarmupConfig> {
    return request<WarmupConfig>(`/api/jobs/${jobId}/warmup`);
  },

  async getWarmupFrame(jobId: string, timestampS?: number): Promise<string> {
    const query = timestampS !== undefined ? `?t=${timestampS}` : "";
    const res = await fetch(`${API_BASE}/api/jobs/${jobId}/warmup/frame${query}`, { headers: authHeaders() });
    if (!res.ok) await handleErrorResponse(res);
    const blob = await res.blob();
    return URL.createObjectURL(blob);
  },

  saveWarmup(jobId: string, startS: number, endS: number | null): Promise<WarmupConfig> {
    return request<WarmupConfig>(`/api/jobs/${jobId}/warmup`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ start_s: startS, end_s: endS }),
    });
  },

  setWarmupConfirmed(jobId: string, confirmed: boolean): Promise<WarmupConfig> {
    return request<WarmupConfig>(`/api/jobs/${jobId}/warmup/confirm`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ confirmed }),
    });
  },

  dashboardUrl(jobId: string): string {
    return withAuthQuery(`${API_BASE}/api/jobs/${jobId}/dashboard`);
  },

  videoUrl(jobId: string): string {
    return withAuthQuery(`${API_BASE}/api/jobs/${jobId}/video`);
  },

  // `quality` is one of QualitiesOut.qualities ("original" or a generated
  // tier like "720p") - omitted or unrecognized falls back to the original
  // file server-side, so this is safe to call exactly as before too.
  sourceVideoUrl(jobId: string, quality?: string): string {
    const query = quality && quality !== "original" ? `?quality=${encodeURIComponent(quality)}` : "";
    return withAuthQuery(`${API_BASE}/api/jobs/${jobId}/source${query}`);
  },

  getQualities(jobId: string): Promise<QualitiesOut> {
    return request<QualitiesOut>(`/api/jobs/${jobId}/qualities`);
  },

  thumbnailUrl(jobId: string): string {
    return withAuthQuery(`${API_BASE}/api/jobs/${jobId}/thumbnail`);
  },

  // --- Auth ---

  authStatus(): Promise<AuthStatus> {
    return request<AuthStatus>("/api/auth/status");
  },

  authGetCaptcha(): Promise<Captcha> {
    return request<Captcha>("/api/auth/captcha");
  },

  async authLogin(password: string, captchaId: string, captchaAnswer: string): Promise<void> {
    const { token } = await request<{ token: string }>("/api/auth/login", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ password, captcha_id: captchaId, captcha_answer: captchaAnswer }),
    });
    setAuthToken(token);
  },

  async authLogout(): Promise<void> {
    await request("/api/auth/logout", { method: "POST" }).catch(() => undefined);
    setAuthToken(null);
    // Distinct from "auth:unauthorized" (fired only on a real 401, which can
    // only happen while login is actually enabled) - this fires on every
    // logout click regardless, so the listener has to re-check status
    // itself rather than assuming a login screen is warranted.
    window.dispatchEvent(new Event("auth:logout"));
  },

  authSetPassword(password: string): Promise<AuthStatus> {
    return request<AuthStatus>("/api/auth/set-password", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ password }),
    });
  },

  // durationDays: how many days until Share auto-disables itself - null for
  // "Forever" (never auto-expires). Ignored by the backend when disabling.
  authSetEnabled(enabled: boolean, durationDays: number | null = 7): Promise<AuthStatus> {
    return request<AuthStatus>("/api/auth/enable", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ enabled, duration_days: durationDays }),
    });
  },

  // Pure preview - generates a fresh strong password without saving
  // anything; authSetPassword is what actually commits it.
  authSuggestPassword(): Promise<SuggestedPassword> {
    return request<SuggestedPassword>("/api/auth/generate-password");
  },

  // --- Share ---

  shareStatus(): Promise<ShareStatus> {
    return request<ShareStatus>("/api/share/status");
  },

  enableUpnp(): Promise<ShareStatus> {
    return request<ShareStatus>("/api/share/upnp/enable", { method: "POST" });
  },

  disableUpnp(): Promise<ShareStatus> {
    return request<ShareStatus>("/api/share/upnp/disable", { method: "POST" });
  },

  setHostname(hostname: string | null): Promise<ShareStatus> {
    return request<ShareStatus>("/api/share/hostname", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ hostname }),
    });
  },

  // --- Configuration ---

  getHeuristicsRegistry(): Promise<HeuristicsRegistry> {
    return request<HeuristicsRegistry>("/api/configuration/registry");
  },

  getHeuristicsState(): Promise<HeuristicsState> {
    return request<HeuristicsState>("/api/configuration/profiles");
  },

  createHeuristicProfile(name: string, baseProfileId?: string): Promise<HeuristicProfile> {
    return request<HeuristicProfile>("/api/configuration/profiles", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, base_profile_id: baseProfileId ?? null }),
    });
  },

  // `values` only needs to include the stages/params actually changing -
  // everything else on the profile is left as-is (see ProfileUpdateIn).
  updateHeuristicProfile(
    profileId: string,
    patch: { name?: string; values?: HeuristicValues },
  ): Promise<HeuristicProfile> {
    return request<HeuristicProfile>(`/api/configuration/profiles/${profileId}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(patch),
    });
  },

  deleteHeuristicProfile(profileId: string): Promise<HeuristicsState> {
    return request<HeuristicsState>(`/api/configuration/profiles/${profileId}`, { method: "DELETE" });
  },

  activateHeuristicProfile(profileId: string): Promise<HeuristicsState> {
    return request<HeuristicsState>(`/api/configuration/profiles/${profileId}/activate`, { method: "POST" });
  },
};
