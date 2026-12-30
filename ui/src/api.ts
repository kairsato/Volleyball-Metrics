import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import type { Layouts } from "./bindings/Layouts";
import type { ModelFile } from "./bindings/ModelFile";
import type { Added } from "./bindings/Added";
import type { Choices } from "./bindings/Choices";
import type { Coach } from "./bindings/Coach";
import type { CourtLines } from "./bindings/CourtLines";
import type { Export } from "./bindings/Export";
import type { ExportOptions } from "./bindings/ExportOptions";
import type { Playlist } from "./bindings/Playlist";
import type { Shot } from "./bindings/Shot";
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
import type { VersionInfo } from "./bindings/VersionInfo";
import type { Draft } from "./bindings/Draft";
import type { Line } from "./bindings/Line";
import type { MatchPreview } from "./bindings/MatchPreview";
import type { Edit } from "./bindings/Edit";
import type { Career } from "./bindings/Career";
import type { Entry } from "./bindings/Entry";
import type { Player } from "./bindings/Player";
import type { Players } from "./bindings/Players";
import type { MatchState } from "./bindings/MatchState";
import type { Part } from "./bindings/Part";
import type { People } from "./bindings/People";
import type { Playback } from "./bindings/Playback";
import type { ReportState } from "./bindings/ReportState";
import type { Scene } from "./bindings/Scene";
import type { Reconstruction } from "./bindings/Reconstruction";
import type { Building } from "./bindings/Building";
import type { Aim } from "./bindings/Aim";
import type { SetterView } from "./bindings/SetterView";
import type { PlayItem } from "./bindings/PlayItem";
import type { Segment } from "./bindings/Segment";
import type { Status } from "./bindings/Status";

export type Action = "pause" | "resume" | "cancel" | "reanalyse" | "remove";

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
  playlists: () => invoke<Playlist[]>("playlists"),
  addPlaylist: (name: string) => invoke<number>("add_playlist", { name }),
  renamePlaylist: (id: number, name: string) => invoke<void>("rename_playlist", { id, name }),
  removePlaylist: (id: number) => invoke<void>("remove_playlist", { id }),
  /** Says how many weren't in it already. */
  addToPlaylist: (id: number, shots: Shot[]) => invoke<number>("add_to_playlist", { id, shots }),
  removePlaylistItem: (item: number) => invoke<void>("remove_playlist_item", { item }),
  orderPlaylist: (id: number, items: number[]) => invoke<void>("order_playlist", { id, items }),
  startExport: (title: string, shots: Shot[], to: string, options: ExportOptions) => invoke<Export>("start_export", { title, shots, to, options }),
  exportState: () => invoke<Export | null>("export_state"),
  stopExport: () => invoke<void>("stop_export"),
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
  /** Unlike `matchLines`, says that a team is ignored for not being known. */
  matchLine: (id: number) => invoke<Line>("match_line", { id }),
  matchPreview: (id: number) => invoke<MatchPreview>("match_preview", { id }),
  setMatchWinner: (id: number, winner: number | null) => invoke<void>("set_match_winner", { id, winner }),
  /** When each video was filmed, in ms since 1970, where its file says. */
  filmed: (ids: number[]) => invoke<(number | null)[]>("filmed", { ids }),
  /** What some videos would come to as one match, in this order. Saves nothing. */
  draftGroup: (parts: Part[]) => invoke<Draft>("draft_group", { parts }),
  saveGroup: (parts: Part[]) => invoke<number>("save_group", { parts }),
  /** Makes the videos of a group matches of their own again. */
  ungroup: (group: number) => invoke<void>("ungroup", { group }),
  saveMatchInfo: (info: MatchInfo) => invoke<void>("save_match_info", { info }),
  suggest: (id: number, teams: (string | null)[]) => invoke<Suggestions>("suggest", { id, teams }),
  namePlayers: (info: MatchInfo, teams: string[], names: Named[]) => invoke<void>("name_players", { info, teams, names }),
  /** Everyone on a roster, each once however many teams they are on, without figures. */
  peopleKnown: () => invoke<Player[]>("people_known"),
  /** Every player with their figures over all their teams, or those of one team with their figures for it. */
  players: (team: number | null) => invoke<Players>("players", { team }),
  career: (key: number, team: number | null) => invoke<Career | null>("career", { key, team }),
  seasonReport: (team: number, season: string | null) => invoke<Season>("season_report", { team, season }),
  coach: (team: number, season: string | null, choices: Choices) => invoke<Coach>("coach", { team, season, choices }),
  backup: (to: string) => invoke<string>("backup", { to }),
  restore: (from: string) => invoke<string>("restore", { from }),
  report: (id: number, have: string) => invoke<ReportState>("report", { id, have }),
  exportExternal: (id: number, file: string) => invoke<void>("export_external", { id, file }),
  importExternal: (id: number, file: string) => invoke<string>("import_external", { id, file }),
  externalStructure: () => invoke<string>("external_structure"),
  versions: (id: number) => invoke<VersionInfo[]>("versions", { id }),
  selectVersion: (id: number, version: string) => invoke<void>("select_version", { id, version }),
  versionSteps: (id: number) => invoke<StepInfo[]>("version_steps", { id }),
  chooseStep: (id: number, step: string, version: string) => invoke<void>("choose_step", { id, step, version }),
  setInterpolation: (id: number, step: string, on: boolean) => invoke<void>("set_interpolation", { id, step, on }),
  setMoving: (id: number, what: "smooth" | "predict", on: boolean) => invoke<void>("set_moving", { id, what, on }),
  removeVersion: (id: number, version: string) => invoke<void>("remove_version", { id, version }),
  courtLines: (id: number) => invoke<CourtLines | null>("court_lines", { id }),
  scene: (id: number, fromMs: number, toMs: number) => invoke<Scene>("scene", { id, fromMs, toMs }),
  playerViews: (id: number, person: number, white?: [number, number, number]) =>
    invoke<ArrayBuffer>("player_views", { id, person, white: white ?? null }),
  reconstruction: (id: number, fromMs: number, toMs: number) =>
    invoke<Reconstruction>("reconstruction", { id, fromMs, toMs }),
  reconstructionProgress: (id: number, fromMs: number, toMs: number) =>
    invoke<Building>("reconstruction_progress", { id, fromMs, toMs }),
  reconstructionAhead: (id: number, fromMs: number, toMs: number) =>
    invoke<void>("reconstruction_ahead", { id, fromMs, toMs }),
  reconstructionRetry: (id: number, fromMs: number, toMs: number) =>
    invoke<void>("reconstruction_retry", { id, fromMs, toMs }),
  setterStudy: (id: number, tMs: number, person: number, aim: Aim) =>
    invoke<SetterView>("setter_study", { id, tMs, person, aim }),
  playLayouts: (id: number, tMs: number, person: number) => invoke<Layouts>("play_layouts", { id, tMs, person }),
  setterProgress: (id: number, tMs: number, person: number) => invoke<Building>("setter_progress", { id, tMs, person }),
  setterRetry: (id: number, tMs: number, person: number) => invoke<void>("setter_retry", { id, tMs, person }),
  plays: (ids: number[]) => invoke<PlayItem[]>("plays", { ids }),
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
  setNvidia: (path: string | null) => invoke<void>("set_nvidia", { path }),
  list: () => invoke<Entry[]>("list_videos"),
  add: (paths: string[]) => invoke<Added[]>("add_videos", { paths }),
  control: (id: number, action: Action) => invoke<void>("control", { id, action }),
  playback: (id: number) => invoke<Playback>("playback", { id }),
  segments: (id: number) => invoke<Segment[]>("segments", { id }),
  tracks: (id: number, n: number) => invoke<ArrayBuffer>("tracks", { id, n }),
  ready: () => invoke<number>("ui_ready"),
  url: (path: string) => convertFileSrc(path),
  technique: (videos: number[], keys: number[] | null) => invoke<TechniqueState>("technique", { videos, keys }),
  /** Has players measured where that is still to be done, if `begin`, and says how far it has got. */
  lookAtPlayers: (id: number, begin: boolean) => invoke<Reading>("look_at_players", { id, begin }),
  techniqueProgress: () => invoke<Reading>("technique_progress"),
  techniqueRetry: (id: number) => invoke<void>("technique_retry", { id }),
  techniqueClip: (id: number, touch: Touched) => invoke<PoseClip | null>("technique_clip", { id, touch }),
};
