import { createContext, useContext } from "react";

/** What teams 1 and 2 of what is on screen are called. */
export const TeamNames = createContext<string[]>(["Team 1", "Team 2"]);

export function useTeamName() {
  const names = useContext(TeamNames);
  return (team: number) => names[team - 1] ?? `Team ${team}`;
}

/** Whether teams 1 and 2 of what is on screen are ignored: their players aren't boxed, named or listed. */
export type Ignoring = [boolean, boolean];
export const TeamsIgnored = createContext<Ignoring>([false, false]);

export function useIgnored() {
  const ignored = useContext(TeamsIgnored);
  return {
    /** Whether a team (1 or 2; 0 if not known) is ignored. */
    ignored: (team: number) => ignored[team - 1] ?? false,
    only: onlyTeam(ignored),
  };
}

/** The team that counts when the other is ignored, or 0. */
export const onlyTeam = ([one, two]: Ignoring) => (one === two ? 0 : one ? 2 : 1);

/** Where teams 1 and 2 are in the picture just now ("left side", "near end"), or "" if not known. */
export const TeamSides = createContext<string[]>(["", ""]);

export function useTeamSide() {
  const sides = useContext(TeamSides);
  return (team: number) => sides[team - 1] ?? "";
}

/** The colours the picture uses for teams 1 and 2. */
export const TEAM_COLOURS = ["#38e1ff", "#ff8fd0"];

/** Where the camera stands, in metres across and along the court. */
export type Camera = [number, number];

/**
 * How the court looks from the camera, seen from above: which way is away from
 * the camera ("up" in the picture) and which is to the right. Without a camera
 * the court is taken to be filmed from its near end.
 */
export function frame(camera: Camera | null) {
  const [dx, dy] = camera ? [4.5 - camera[0], 9 - camera[1]] : [0, 1];
  const size = Math.hypot(dx, dy) || 1;
  const up: [number, number] = [dx / size, dy / size];
  const right: [number, number] = [up[1], -up[0]];
  return {
    up,
    right,
    /** The 3D view's turn that looks the way the camera does. */
    turn: Math.atan2(up[0], up[1]),
    /** A point on the court, as metres right of and above the court's middle in the picture. */
    at: (x: number, y: number): [number, number] => {
      const [u, v] = [x - 4.5, y - 9];
      return [u * right[0] + v * right[1], u * up[0] + v * up[1]];
    },
  };
}

/** In the picture's own words, where one half of the court is: left, right, near or far. */
export function sideWords(camera: Camera | null, nearHalf: boolean): string {
  const [across, away] = frame(camera).at(4.5, nearHalf ? 4.5 : 13.5);
  if (Math.abs(across) > Math.abs(away)) return across < 0 ? "left side" : "right side";
  return away < 0 ? "near end" : "far end";
}

/** Where each team is, given which team plays at the near end (1 or 2; 0 if not known). */
export function teamSides(camera: Camera | null, nearTeam: number): string[] {
  if (nearTeam !== 1 && nearTeam !== 2) return ["", ""];
  const near = sideWords(camera, true);
  const far = sideWords(camera, false);
  return nearTeam === 1 ? [near, far] : [far, near];
}
