import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import type { ModelFile } from "./bindings/ModelFile";
import type { Added } from "./bindings/Added";
import type { Choices } from "./bindings/Choices";
import type { Clip } from "./bindings/Clip";
import type { Coach } from "./bindings/Coach";
import type { CourtLines } from "./bindings/CourtLines";
import type { Mark } from "./bindings/Mark";
import type { MatchInfo } from "./bindings/MatchInfo";
import type { Named } from "./bindings/Named";
import type { RosterEntry } from "./bindings/RosterEntry";
import type { Season } from "./bindings/Season";
import type { Suggestions } from "./bindings/Suggestions";
import type { Team } from "./bindings/Team";
import type { Reading } from "./bindings/Reading";
import type { TechniqueState } from "./bindings/TechniqueState";
import type { Touched } from "./bindings/Touched";
import type { PoseClip } from "./bindings/PoseClip";
import type { StepInfo } from "./bindings/StepInfo";
import type { Key } from "./bindings/Key";
import type { Keyframes } from "./bindings/Keyframes";
import type { VersionInfo } from "./bindings/VersionInfo";
import type { Line } from "./bindings/Line";
import type { MatchPreview } from "./bindings/MatchPreview";
import type { Edit } from "./bindings/Edit";
import type { Entry } from "./bindings/Entry";
import type { MatchState } from "./bindings/MatchState";
import type { People } from "./bindings/People";
import type { Playback } from "./bindings/Playback";
import type { ReportState } from "./bindings/ReportState";
import type { Scene } from "./bindings/Scene";
import type { Reconstruction } from "./bindings/Reconstruction";
import type { Building } from "./bindings/Building";
import type { Segment } from "./bindings/Segment";
import type { Status } from "./bindings/Status";

export type Action = "pause" | "resume" | "cancel" | "remove";

/** What the court screen asks of the page around it. See `public/court.js`. */
export type CourtHost = {
  load: () => Promise<unknown>;
  save: (body: unknown) => Promise<unknown>;
  picture: () => Promise<string>;
  /** Looks through the video for the court. Only the app can. */
  find?: (netHeight: number) => Promise<unknown>;
};
declare global {
  interface Window {
    courtHost?: CourtHost;
  }
}

export const api = {
  highlights: (clips: Clip[], file: string, vertical: boolean, overlays: boolean) => invoke<boolean>("highlights", { clips, file, vertical, overlays }),
  teams: () => invoke<Team[]>("teams"),
  addTeam: (name: string) => invoke<number>("add_team", { name }),
  saveTeam: (team: Team) => invoke<void>("save_team", { team }),
  removeTeam: (id: number) => invoke<void>("remove_team", { id }),
  roster: (team: number) => invoke<RosterEntry[]>("roster", { team }),
  savePlayer: (player: RosterEntry) => invoke<number>("save_player", { player }),
  importRoster: (team: number, season: string, text: string) => invoke<number>("import_roster", { team, season, text }),
  readTable: (file: string) => invoke<string>("read_table", { file }),
  forgetPlayer: (id: number) => invoke<void>("forget_player", { id }),
  matchLines: () => invoke<Line[]>("match_lines"),
  matchPreview: (id: number) => invoke<MatchPreview>("match_preview", { id }),
  setMatchWinner: (id: number, winner: number | null) => invoke<void>("set_match_winner", { id, winner }),
  saveMatchInfo: (info: MatchInfo) => invoke<void>("save_match_info", { info }),
  suggest: (id: number, teams: (string | null)[]) => invoke<Suggestions>("suggest", { id, teams }),
  namePlayers: (info: MatchInfo, teams: string[], names: Named[]) => invoke<void>("name_players", { info, teams, names }),
  seasonReport: (team: number, season: string | null) => invoke<Season>("season_report", { team, season }),
  coach: (team: number, season: string | null, choices: Choices) => invoke<Coach>("coach", { team, season, choices }),
  exportSeason: (team: number, season: string | null, file: string) => invoke<void>("export_season", { team, season, file }),
  marks: (video: number | null) => invoke<Mark[]>("marks", { video }),
  saveMark: (mark: Mark) => invoke<number>("save_mark", { mark }),
  removeMark: (id: number) => invoke<void>("remove_mark", { id }),
  backup: (to: string) => invoke<string>("backup", { to }),
  restore: (from: string) => invoke<string>("restore", { from }),
  report: (id: number, have: string) => invoke<ReportState>("report", { id, have }),
  exportStats: (id: number, file: string) => invoke<void>("export_stats", { id, file }),
  exportExternal: (id: number, file: string) => invoke<void>("export_external", { id, file }),
  importExternal: (id: number, file: string) => invoke<string>("import_external", { id, file }),
  externalStructure: () => invoke<string>("external_structure"),
  versions: (id: number) => invoke<VersionInfo[]>("versions", { id }),
  selectVersion: (id: number, version: string) => invoke<void>("select_version", { id, version }),
  versionSteps: (id: number) => invoke<StepInfo[]>("version_steps", { id }),
  chooseStep: (id: number, step: string, version: string) => invoke<void>("choose_step", { id, step, version }),
  setInterpolation: (id: number, step: string, on: boolean) => invoke<void>("set_interpolation", { id, step, on }),
  setMoving: (id: number, what: "smooth" | "predict", on: boolean) => invoke<void>("set_moving", { id, what, on }),
  keyframes: (id: number) => invoke<Keyframes>("keyframes", { id }),
  setKeyframe: (id: number, person: number | null, key: Key) => invoke<void>("set_keyframe", { id, person, key }),
  removeKeyframe: (id: number, person: number | null, tMs: number | null) => invoke<void>("remove_keyframe", { id, person, tMs }),
  removeVersion: (id: number, version: string) => invoke<void>("remove_version", { id, version }),
  courtLines: (id: number) => invoke<CourtLines | null>("court_lines", { id }),
  scene: (id: number, fromMs: number, toMs: number) => invoke<Scene>("scene", { id, fromMs, toMs }),
  reconstruction: (id: number, fromMs: number, toMs: number) =>
    invoke<Reconstruction>("reconstruction", { id, fromMs, toMs }),
  reconstructionProgress: (id: number, fromMs: number, toMs: number) =>
    invoke<Building>("reconstruction_progress", { id, fromMs, toMs }),
  reconstructionRetry: (id: number, fromMs: number, toMs: number) =>
    invoke<void>("reconstruction_retry", { id, fromMs, toMs }),
  /** A picture of the hall, as PNG bytes. */
  reconstructionFile: (id: number, name: string) => invoke<ArrayBuffer>("reconstruction_file", { id, name }),
  setLook: (id: number, person: number | null, look: string | null) => invoke<void>("set_look", { id, person, look }),
  game: (id: number, have: number) => invoke<MatchState>("game", { id, have }),
  gameEdit: (id: number, change: Edit) => invoke<MatchState>("game_edit", { id, change }),
  gameUndo: (id: number) => invoke<MatchState>("game_undo", { id }),
  people: (id: number) => invoke<People>("people", { id }),
  sayAbout: (id: number, person: number, name: string | null, playing: boolean | null, team: number | null = null) =>
    invoke<void>("say_about", { id, person, name, playing, team }),
  courtGet: (id: number) => invoke<unknown>("court_get", { id }),
  courtSave: (id: number, input: unknown) => invoke<unknown>("court_save", { id, input }),
  courtFind: (id: number, netHeight: number) => invoke<unknown>("court_find", { id, netHeight }),
  courtPicture: (id: number, at: number) => invoke<ArrayBuffer>("court_picture", { id, at }),
  status: () => invoke<Status>("status"),
  modelFiles: () => invoke<ModelFile[]>("model_files"),
  checkModels: () => invoke<string[]>("check_models"),
  setFolder: (kind: "models" | "nvidia", path: string | null) => invoke<void>("set_folder", { kind, path }),
  list: () => invoke<Entry[]>("list_videos"),
  add: (paths: string[]) => invoke<Added[]>("add_videos", { paths }),
  control: (id: number, action: Action) => invoke<void>("control", { id, action }),
  playback: (id: number) => invoke<Playback>("playback", { id }),
  segments: (id: number) => invoke<Segment[]>("segments", { id }),
  tracks: (id: number, n: number) => invoke<ArrayBuffer>("tracks", { id, n }),
  ready: () => invoke<number>("ui_ready"),
  url: (path: string) => convertFileSrc(path),
  technique: (videos: number[], key: number | null) => invoke<TechniqueState>("technique", { videos, key }),
  techniqueProgress: () => invoke<Reading>("technique_progress"),
  techniqueRetry: (id: number) => invoke<void>("technique_retry", { id }),
  techniqueClip: (id: number, touch: Touched) => invoke<PoseClip | null>("technique_clip", { id, touch }),
};
