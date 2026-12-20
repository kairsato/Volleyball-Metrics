import { useEffect, useState } from "react";
import { api } from "./api";
import type { MatchInfo } from "./bindings/MatchInfo";
import type { Person } from "./bindings/Person";
import type { Suggestions } from "./bindings/Suggestions";
import type { Team } from "./bindings/Team";
import { Picture, useCutter } from "./Players";

type Props = {
  id: number;
  name: string;
  src: string;
  people: Person[];
  onClose: () => void;
  onSaved: () => void;
};

const field = "min-w-0 text-sm";

/**
 * Which teams played and who is who, with guesses filled in, so that a team
 * seen before takes a look and one press to name.
 */
export function Naming({ id, name, src, people, onClose, onSaved }: Props) {
  const cut = useCutter(src);
  const [info, setInfo] = useState<MatchInfo | null>(null);
  const [known, setKnown] = useState<Team[]>([]);
  const [teams, setTeams] = useState(["", ""]);
  const [found, setFound] = useState<Suggestions | null>(null);
  const [rosters, setRosters] = useState<string[][]>([[], []]);
  /** What the user has typed, by person; the rest comes from what is saved or guessed. */
  const [typed, setTyped] = useState<Record<number, string>>({});
  /** The user's own word on ignoring each side; otherwise what is remembered. */
  const [ticked, setTicked] = useState<(boolean | null)[]>([null, null]);
  /** The side a player is being added to. */
  const [adding, setAdding] = useState<number | null>(null);
  const [fresh, setFresh] = useState("");
  const [said, setSaid] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [trouble, setTrouble] = useState<string | null>(null);
  const fail = (e: unknown) => setTrouble(String(e));

  const guess = (chosen: (string | null)[]) =>
    api.suggest(id, chosen).then((now) => {
      setFound(now);
      // Only the first look fills a box. A name the user has emptied stays empty.
      setTeams((had) => had.map((t, i) => (chosen[i] === null ? t || now.teams[i] : t)));
    }, fail);

  useEffect(() => {
    void api.matchLines().then((lines) => {
      const line = lines.find((l) => l.info.video === id);
      if (line) setInfo(line.info);
    }, fail);
    void api.teams().then(setKnown, fail);
    void guess([null, null]);
  }, [id]);

  const teamCalled = (name: string) => known.find((k) => k.name.toLowerCase() === name.trim().toLowerCase());

  useEffect(() => {
    void Promise.all(
      teams.map(async (t) => {
        const team = teamCalled(t);
        return team ? [...new Set((await api.roster(team.id)).map((p) => p.name))] : [];
      }),
    ).then(setRosters, fail);
  }, [teams.join("\n"), known]);

  const sure = new Map(found?.guesses.filter((g) => g.sure).map((g) => [g.person, g.name]));
  const maybe = new Map(found?.guesses.filter((g) => !g.sure).map((g) => [g.person, g.name]));
  const value = (p: Person) => typed[p.id] ?? p.name ?? sure.get(p.id) ?? "";
  const playing = people.filter((p) => p.player && p.team !== 0);
  const ignored: [boolean, boolean] = [0, 1].map((side) => ticked[side] ?? found?.ignored[side] ?? info?.ignored[side] ?? false) as [boolean, boolean];
  const sideName = (side: number) => teams[side].trim() || `Team ${side + 1}`;

  const clearTeam = (side: number) => {
    const now = teams.map((t, i) => (i === side ? "" : t));
    setTeams(now);
    setAdding(null);
    void guess(now.map((t) => t.trim()));
  };

  const save = () => {
    if (!info) return;
    setSaving(true);
    // Nobody on an ignored side is named.
    const named = playing.filter((p) => !ignored[p.team - 1]).map((p) => ({ person: p.id, name: value(p) }));
    api.namePlayers({ ...info, ignored }, teams, named).then(onSaved, (e) => {
      setSaving(false);
      fail(e);
    });
  };

  /** Adds a new member to a team's roster. */
  const addName = async (side: number) => {
    const player = fresh.trim();
    const team = teams[side].trim();
    if (!player || !team || !info) return;
    setTrouble(null);
    try {
      const number = teamCalled(team)?.id ?? (await api.addTeam(team));
      const had = (await api.roster(number)).some((p) => p.name.toLowerCase() === player.toLowerCase());
      if (!had) {
        await api.savePlayer({ id: 0, team: number, season: info.season, name: player, number: "", position: "", height_cm: null, reach_cm: null, libero: false, captain: false });
      }
      setKnown(await api.teams());
      setSaid(had ? `${player} is already on ${team}.` : `${player} was added to ${team}.`);
      setFresh("");
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="absolute inset-0 z-20 overflow-auto bg-bg p-3" role="dialog" aria-label="Teams and players">
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <header className="flex flex-wrap items-center gap-2">
          <h1 className="mr-auto text-lg font-semibold">Teams and players · {name}</h1>
          <button type="button" className="button" onClick={onClose}>Cancel</button>
          <button type="submit" className="button primary" disabled={saving || !info || !playing.length} autoFocus>
            {saving ? "Saving…" : "Save"}
          </button>
        </header>
        {trouble && <p role="alert" className="text-bad">{trouble}</p>}
        <p className="text-sm text-dim">
          Filled-in names with a dashed border are guesses from height and what each person did: change any that are wrong.
          Leaving a name empty is fine.
        </p>
        {info && (
          <div className="card flex flex-wrap items-center gap-3 text-sm">
            <label className="flex items-center gap-1">Date <input type="date" className={field} value={info.date} onChange={(e) => setInfo({ ...info, date: e.target.value })} /></label>
            <label className="flex items-center gap-1">Season <input className={`${field} w-28`} value={info.season} placeholder="2026–27" onChange={(e) => setInfo({ ...info, season: e.target.value })} /></label>
            <label className="flex items-center gap-1.5">
              <input type="checkbox" checked={info.practice} onChange={(e) => setInfo({ ...info, practice: e.target.checked })} />
              Practice (no score)
            </label>
          </div>
        )}
        <datalist id="teams">{known.map((t) => <option key={t.id} value={t.name} />)}</datalist>
        <div className="grid gap-3 md:grid-cols-2">
          {[0, 1].map((side) => {
            const mine = playing.filter((p) => p.team === side + 1);
            // Members of the team that nobody in the video has been named as.
            const spare = (rosters[side] ?? []).filter((n) => !mine.some((p) => value(p).trim().toLowerCase() === n.toLowerCase()));
            return (
              <section key={side} className="card flex flex-col gap-2" aria-label={`Side ${side + 1}`}>
                <div className="flex items-center gap-2">
                  <label className="flex min-w-0 flex-1 items-center gap-2 text-sm font-semibold">
                    <span className="size-2 rounded-full" style={{ background: `var(--chart${side + 1})` }} />
                    Team {side + 1}
                    <input
                      className={`${field} flex-1`}
                      list="teams"
                      aria-label={`Name of team ${side + 1}`}
                      placeholder="Team name"
                      value={teams[side]}
                      onChange={(e) => setTeams(teams.map((t, i) => (i === side ? e.target.value : t)))}
                      onBlur={() => void guess(teams.map((t) => t.trim()))}
                    />
                  </label>
                  {teams[side] && (
                    <button
                      type="button"
                      className="button icon-button"
                      aria-label={`Clear the name of team ${side + 1}`}
                      title="Clear the team name"
                      // The box keeps the focus, so it doesn't act on the old name as it loses it.
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => clearTeam(side)}
                    >
                      ×
                    </button>
                  )}
                </div>
                <label className="flex items-center gap-1.5 text-sm">
                  <input
                    type="checkbox"
                    checked={ignored[side]}
                    aria-label={`Ignore team ${side + 1}`}
                    onChange={(e) => setTicked(ticked.map((t, i) => (i === side ? e.target.checked : t)))}
                  />
                  Ignore this team
                </label>
                {ignored[side] ? (
                  <p className="text-xs text-dim">
                    {mine.length === 1 ? "Its 1 player isn’t" : `Its ${mine.length} players aren’t`} named, added to a roster or shown
                    in player figures. Scores and team figures stay.
                    {teams[side].trim() ? ` ${sideName(side)} will be ignored in other matches too.` : " Give it a name to have it ignored in other matches too."}
                  </p>
                ) : (
                  <>
                    <datalist id={`roster${side}`}>{rosters[side]?.map((n) => <option key={n} value={n} />)}</datalist>
                    <ul className="grid gap-2 grid-cols-[repeat(auto-fill,minmax(min(100%,24rem),1fr))]">
                      {mine.map((p) => {
                        const guessed = typed[p.id] === undefined && !p.name && sure.has(p.id);
                        return (
                          <li key={p.id} className="flex items-center gap-2" data-person={p.id}>
                            {p.examples.slice(0, 2).map((x) => <Picture key={`${x.t_ms}:${x.bbox[0]}`} example={x} cut={cut} name={`#${p.id}`} onSeek={() => {}} />)}
                            <input
                              className={`${field} flex-1 ${guessed ? "border-dashed border-accent" : ""}`}
                              list={`roster${side}`}
                              aria-label={`Name of person ${p.id}`}
                              placeholder={`#${p.id}`}
                              value={value(p)}
                              onChange={(e) => setTyped({ ...typed, [p.id]: e.target.value })}
                            />
                            {maybe.has(p.id) && !value(p) && (
                              <button type="button" className="button text-xs" onClick={() => setTyped({ ...typed, [p.id]: maybe.get(p.id)! })}>
                                {maybe.get(p.id)}?
                              </button>
                            )}
                          </li>
                        );
                      })}
                    </ul>
                    {spare.length > 0 && (
                      <p className="flex flex-wrap items-center gap-1.5 text-sm" aria-label={`Also on team ${side + 1}`}>
                        <span className="text-dim">Also on the team:</span>
                        {spare.map((n) => <span key={n} className="chip">{n}</span>)}
                      </p>
                    )}
                    <div className="flex flex-wrap items-center gap-2">
                      <button
                        type="button"
                        className="button text-sm"
                        aria-expanded={adding === side}
                        onClick={() => {
                          setAdding(adding === side ? null : side);
                          setSaid(null);
                          setFresh("");
                        }}
                      >
                        + Add player
                      </button>
                      {adding === side && (
                        <>
                          <input
                            autoFocus
                            className={`${field} w-56`}
                            aria-label={`New player for team ${side + 1}`}
                            placeholder="New member’s name"
                            value={fresh}
                            disabled={!teams[side].trim()}
                            onChange={(e) => setFresh(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key !== "Enter") return;
                              e.preventDefault();
                              void addName(side);
                            }}
                          />
                          <button type="button" className="button text-sm" disabled={!fresh.trim() || !teams[side].trim()} onClick={() => void addName(side)}>
                            Add to team
                          </button>
                          {!teams[side].trim() && <span className="text-xs text-dim">Give the team a name first.</span>}
                          {said && <span role="status" className="text-xs text-dim">{said}</span>}
                        </>
                      )}
                    </div>
                  </>
                )}
              </section>
            );
          })}
        </div>
      </form>
    </div>
  );
}
