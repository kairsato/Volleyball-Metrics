import type { Scored } from "./bindings/Scored";
import type { TeamReport } from "./bindings/TeamReport";
import type { Why } from "./bindings/Why";
import type { Play } from "./charts";
import { useTeamName } from "./teams";
import { whyText } from "./why";

const GROUPS: [string, Why[]][] = [
  ["Earned by the team that scored", ["ace", "kill", "block"]],
  ["Given away by the other team", ["serve_error", "attack_error", "ball_error", "net_touch", "fault"]],
  ["Could not tell", ["unclear"]],
];

/** How each team's points came about, every count playing its rallies. */
export function HowScored({ scored, teams, play }: { scored: Scored[]; teams: TeamReport[]; play: Play }) {
  const teamName = useTeamName();
  if (!scored.length) return null;
  const total = (team: number) => scored.reduce((n, s) => n + s.clips[team - 1].length, 0);
  const guessed = scored.reduce((n, s) => (s.why === "unclear" ? n : n + s.guessed[0] + s.guessed[1]), 0);
  const most = Math.max(1, ...scored.flatMap((s) => s.clips.map((c) => c.length)));
  return (
    <section className="card overflow-x-auto" aria-label="How the points were won">
      <h2 className="mb-2 font-semibold">How the points were won</h2>
      <table className="w-full text-left text-sm">
        <thead>
          <tr>
            <th />
            {teams.map((t) => (
              <th key={t.team} scope="col" className="pb-1 pr-3 font-medium">
                <span className="mr-1 inline-block size-2 rounded-full" style={{ background: `var(--chart${t.team})` }} />
                {teamName(t.team)} <span className="font-normal text-dim">· {total(t.team)} points</span>
              </th>
            ))}
          </tr>
        </thead>
        {GROUPS.map(([title, whys]) => {
          const rows = scored.filter((s) => whys.includes(s.why));
          if (!rows.length) return null;
          return (
            <tbody key={title}>
              <tr>
                <th scope="rowgroup" colSpan={teams.length + 1} className="pt-2 text-xs font-semibold text-dim">{title}</th>
              </tr>
              {rows.map((s) => (
                <tr key={s.why} className="border-t border-line">
                  <th scope="row" className="py-1 pr-3 font-normal">{whyText(s.why)}</th>
                  {teams.map((t) => {
                    const clips = s.clips[t.team - 1];
                    return (
                      <td key={t.team} className="py-1 pr-3">
                        <button
                          className="link inline-block w-6 text-right font-semibold"
                          disabled={!clips.length}
                          aria-label={`Watch ${clips.length}: ${teamName(t.team)}, ${whyText(s.why)}`}
                          onClick={() => play(`${teamName(t.team)}: ${whyText(s.why).toLowerCase()}`, clips)}
                        >
                          {clips.length}
                        </button>
                        <span className="ml-2 inline-block h-2 rounded-sm align-middle" style={{ width: `${(clips.length / most) * 7}rem`, background: `var(--chart${t.team})` }} />
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          );
        })}
      </table>
      <p className="mt-2 text-xs text-dim">
        {guessed > 0 ? `${guessed} of these are the app's guess and not yet checked. ` : ""}
        To check or change one, open the match and press “Check why” in the rally list. Net touches and other faults are only counted once you mark them.
      </p>
    </section>
  );
}
