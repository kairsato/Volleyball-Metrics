/** Pieces of the Teams panel beside the video, for saying who the two sides are. */
import { useState } from "react";
import { api } from "./api";
import type { MatchInfo } from "./bindings/MatchInfo";
import type { Team } from "./bindings/Team";

export const teamCalled = (teams: Team[], name: string) => teams.find((t) => t.name.toLowerCase() === name.trim().toLowerCase());

/** The players on a team's roster in any season, each once. */
export const rosterOf = async (teams: Team[], name: string): Promise<string[]> => {
  const team = teamCalled(teams, name);
  return team ? [...new Set((await api.roster(team.id)).map((p) => p.name))] : [];
};

/** Adds a new member to a team's roster, making the team if it is new. Returns what happened. */
export async function addMember(team: string, player: string, season: string): Promise<string> {
  const number = await api.addTeam(team);
  if ((await api.roster(number)).some((p) => p.name.toLowerCase() === player.toLowerCase())) return `${player} is already on ${team}.`;
  await api.savePlayer({ id: 0, team: number, season, name: player, number: "", position: "", height_cm: null, reach_cm: null, libero: false, captain: false });
  return `${player} was added to ${team}.`;
}

/** What ignoring a side of `count` players does. */
export function Ignored({ count, team }: { count: number; team: string }) {
  return (
    <p className="text-xs text-dim">
      {count === 1 ? "Its 1 player isn’t" : `Its ${count} players aren’t`} boxed on the video, named, listed
      or shown in player figures. Scores and team figures stay.
      {team.trim() ? ` ${team.trim()} will be ignored in other matches too.` : " Give it a name to have it ignored in other matches too."}
    </p>
  );
}

/** A button that opens a box for a new member's name. */
export function AddPlayer({ side, team, info, onAdded, onError }: { side: number; team: string; info: MatchInfo | null; onAdded: () => void; onError: (e: unknown) => void }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [said, setSaid] = useState<string | null>(null);
  const add = () => {
    if (!name.trim() || !team.trim() || !info) return;
    addMember(team.trim(), name.trim(), info.season).then((what) => {
      setSaid(what);
      setName("");
      onAdded();
    }, onError);
  };
  return (
    <div className="flex flex-wrap items-center gap-2">
      <button
        type="button"
        className="button text-sm"
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
          setSaid(null);
          setName("");
        }}
      >
        + Add player
      </button>
      {open && (
        <>
          <input
            autoFocus
            className="w-56 min-w-0 flex-[0_1_auto] text-sm"
            aria-label={`New player for team ${side + 1}`}
            placeholder="New member’s name"
            value={name}
            disabled={!team.trim()}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== "Enter") return;
              e.preventDefault();
              add();
            }}
          />
          <button type="button" className="button text-sm" disabled={!name.trim() || !team.trim()} onClick={add}>Add to team</button>
          {!team.trim() && <span className="text-xs text-dim">Give the team a name first.</span>}
          {said && <span role="status" className="text-xs text-dim">{said}</span>}
        </>
      )}
    </div>
  );
}
