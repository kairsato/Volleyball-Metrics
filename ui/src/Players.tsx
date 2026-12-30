import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Example } from "./bindings/Example";
import type { Guess } from "./bindings/Guess";
import type { MatchInfo } from "./bindings/MatchInfo";
import type { People } from "./bindings/People";
import type { Person } from "./bindings/Person";
import type { Reading } from "./bindings/Reading";
import type { Suggestions } from "./bindings/Suggestions";
import type { Team } from "./bindings/Team";
import { clock } from "./format";
import { Icon } from "./icons";
import { colour, label } from "./overlay";
import { AddPlayer, Ignored, rosterOf } from "./sides";
import { TEAM_COLOURS, useIgnored, useTeamName } from "./teams";

const SHOWN = 3;
const [WIDTH, HEIGHT] = [44, 104];

export type Job = { example: Example; canvas: HTMLCanvasElement };

/**
 * Cuts little pictures of people out of the video, one seek at a time, with a
 * second player that is never shown.
 */
export function useCutter(src: string) {
  const queue = useRef<Job[]>([]);
  const video = useRef<HTMLVideoElement | null>(null);
  const busy = useRef(false);

  const next = () => {
    const v = video.current;
    // Before there is a picture to show, a seek can end with nothing to draw.
    if (!v || busy.current || v.readyState < 2) return;
    const job = queue.current.shift();
    if (!job) return;
    busy.current = true;
    v.onseeked = () => {
      const [x1, y1, x2, y2] = job.example.bbox;
      const [sx, sy] = [x1 * v.videoWidth, y1 * v.videoHeight];
      const [sw, sh] = [(x2 - x1) * v.videoWidth, (y2 - y1) * v.videoHeight];
      const g = job.canvas.getContext("2d")!;
      const fit = Math.min(job.canvas.width / sw, job.canvas.height / sh);
      g.clearRect(0, 0, job.canvas.width, job.canvas.height);
      g.drawImage(v, sx, sy, sw, sh, (job.canvas.width - sw * fit) / 2, (job.canvas.height - sh * fit) / 2, sw * fit, sh * fit);
      job.canvas.dataset.drawn = "yes";
      busy.current = false;
      next();
    };
    // A little into the picture, so rounding can't land on the one before.
    v.currentTime = job.example.t_ms / 1000 + 0.004;
  };

  useEffect(() => {
    const v = document.createElement("video");
    v.preload = "auto";
    v.muted = true;
    v.onloadeddata = next;
    v.src = src;
    video.current = v;
    busy.current = false;
    next();
    return () => {
      v.removeAttribute("src");
      v.load();
      video.current = null;
    };
  }, [src]);

  return (job: Job) => {
    queue.current.push(job);
    next();
  };
}

export function Picture({ example, cut, name, onSeek }: { example: Example; cut: (j: Job) => void; name: string; onSeek: (s: number) => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    if (canvas.current) cut({ example, canvas: canvas.current });
  }, [example.t_ms, example.bbox.join()]);
  return (
    <button className="cursor-pointer overflow-hidden rounded-lg border border-line bg-black hover:border-accent" onClick={() => onSeek(example.t_ms / 1000)} title={`Go to ${clock(example.t_ms / 1000)}`} aria-label={`Show ${name} at ${clock(example.t_ms / 1000)}`}>
      <canvas ref={canvas} width={WIDTH * 2} height={HEIGHT * 2} style={{ width: WIDTH, height: HEIGHT }} />
    </button>
  );
}

const alike = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** What choosing "New player…" gives, which no name can be. */
const NEW = "\n";

type CardProps = {
  person: Person;
  cut: (j: Job) => void;
  onSeek: (s: number) => void;
  /** Their team's players nobody has been named as yet. */
  free: string[];
  /** Names given to others on their team. Choosing one says both cards are one person. */
  taken: string[];
  /** Who they may be. */
  guess?: Guess;
  /** The name being saved, if one is. */
  saving?: string;
  setName: (name: string) => void;
  /** Puts them on team 1 or 2, or with 0 says they aren't playing. */
  setTeam: (team: number) => void;
};

function Card({ person, cut, onSeek, free, taken, guess, saving, setName, setTeam }: CardProps) {
  const teamName = useTeamName();
  /** What was picked here, until it is saved. */
  const [picked, setPicked] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [typing, setTyping] = useState(false);
  const name = person.name ?? "";
  useEffect(() => {
    setPicked(null);
    setTyping(false);
    setText("");
  }, [name]);
  const listed = [...new Set([...(name ? [name] : []), ...(guess && !name ? [guess.name] : []), ...free])].sort((a, b) => a.localeCompare(b));
  // Someone picked here and then added on another card is no longer to be had.
  const still = picked !== null && (picked === "" || listed.includes(picked) || taken.includes(picked));
  const chosen = saving ?? (still ? picked : name || guess?.name || "");
  // With nobody to choose from there is only a new name to give.
  const write = typing || (!listed.length && !taken.length);
  const say = write ? text.trim() : chosen;
  const who = label(person);
  const guessed = !write && !name && !!guess && chosen === guess.name;
  const add = () => {
    if (say && say !== name) setName(say);
  };
  return (
    <li className="rounded-xl border border-line bg-panel-2/50 p-2.5" data-person={person.id}>
      <div className="flex items-center gap-2">
        <span className="size-3 shrink-0 rounded-full" style={{ background: colour(person) }} />
        {write ? (
          <span className="field">
            <input
              autoFocus={typing}
              className="w-full text-sm"
              value={text}
              placeholder={`Name for #${person.id}`}
              aria-label={`Name of person ${person.id}`}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") add();
                else if (e.key === "Escape") setTyping(false);
              }}
            />
            {typing && <button type="button" className="field-clear" aria-label="Back to the list" title="Back to the list" onClick={() => setTyping(false)}><Icon name="close" size={14} /></button>}
          </span>
        ) : (
          <select
            className={`picker min-w-0 flex-1 ${name ? "font-semibold" : ""}`}
            aria-label={`Name of person ${person.id}`}
            value={chosen}
            disabled={saving !== undefined}
            onChange={(e) => {
              if (e.target.value === NEW) setTyping(true);
              else setPicked(e.target.value);
            }}
          >
            {!name && <option value="">Who is #{person.id}?</option>}
            {listed.map((n) => <option key={n} value={n}>{n}</option>)}
            {taken.length > 0 && (
              <optgroup label="Already added: same person">
                {taken.map((n) => <option key={n} value={n}>{n}</option>)}
              </optgroup>
            )}
            <option value={NEW}>New player…</option>
          </select>
        )}
        {name && (say === name || !say) ? (
          <button className="tool icon-only" aria-label={`Take the name ${name} off`} title={`Not ${name}? Take the name off`} disabled={saving !== undefined} onClick={() => setName("")}>
            <Icon name="close" size={16} />
          </button>
        ) : (
          <button className={`button text-sm ${say && saving === undefined ? "primary" : ""}`} aria-label={say ? `Add ${say}` : `Add person ${person.id}`} disabled={!say || saving !== undefined} onClick={add}>
            {name ? "Change" : "Add"}
          </button>
        )}
      </div>
      <div className="mt-2 flex gap-1">
        {person.examples.slice(0, SHOWN).map((x) => <Picture key={`${x.t_ms}:${x.bbox[0]}`} example={x} cut={cut} name={who} onSeek={onSeek} />)}
      </div>
      <div className="mt-1.5 flex items-center justify-between gap-2 text-xs text-dim">
        <span className="whitespace-nowrap">{saving !== undefined ? "Saving…" : guessed ? (guess.sure ? `Looks like ${guess.name}` : `Maybe ${guess.name}, not sure`) : `Seen for ${clock(person.seconds)}`}</span>
        <select className="picker min-w-0" style={{ minHeight: 26, paddingBlock: 1, fontSize: 12 }} aria-label={`Team of ${who}`} value={person.player ? person.team : 0} onChange={(e) => setTeam(Number(e.target.value))}>
          <option value={1}>{teamName(1)}</option>
          <option value={2}>{teamName(2)}</option>
          <option value={0}>Not playing</option>
        </select>
      </div>
    </li>
  );
}

type NameOfTeamProps = { side: number; name: string; guess: string; ignored: boolean; busy: boolean; save: (name: string) => void; ignore: (ignored: boolean) => void };

/** A side's name, saved when the box is left, and whether the side is ignored. */
function NameOfTeam({ side, name, guess, ignored, busy, save, ignore }: NameOfTeamProps) {
  const [text, setText] = useState(name);
  // Back to what is saved if it couldn’t be changed.
  useEffect(() => {
    if (!busy) setText(name);
  }, [name, busy]);
  return (
    <div className="flex items-center gap-1.5">
      <span className={`size-2.5 flex-none ${side ? "" : "rounded-full"}`} style={{ background: TEAM_COLOURS[side] }} aria-hidden="true" />
      <span className="field">
        <input
          className="w-full text-sm font-semibold"
          list="side-teams"
          aria-label={`Name of team ${side + 1}`}
          placeholder={guess ? `${guess}?` : `Name of team ${side + 1}`}
          value={text}
          disabled={busy}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => text.trim() !== name && save(text.trim())}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            else if (e.key === "Escape") setText(name);
          }}
        />
        {text && (
          <button
            type="button"
            className="field-clear"
            aria-label={`Clear the name of team ${side + 1}`}
            title="Clear the team name"
            disabled={busy}
            // The box keeps the focus, so it doesn't save what is in it as it loses it.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => {
              setText("");
              if (name) save("");
            }}
          >
            <Icon name="close" size={14} />
          </button>
        )}
      </span>
      {!text && guess && <button className="button primary text-sm" aria-label={`Name team ${side + 1} ${guess}`} disabled={busy} onClick={() => save(guess)}>Add</button>}
      <button
        className="tool icon-only"
        aria-pressed={ignored}
        aria-label={`Ignore team ${side + 1}`}
        title={ignored ? "This team is ignored. Click to bring it back" : "Ignore this team"}
        disabled={busy}
        onClick={() => ignore(!ignored)}
      >
        <Icon name={ignored ? "hidden" : "eye"} />
      </button>
    </div>
  );
}

/** Whether the match counts. */
function Details({ info, save }: { info: MatchInfo; save: (to: Pick<MatchInfo, "practice">) => void }) {
  const [practice, setPractice] = useState(info.practice);
  useEffect(() => setPractice(info.practice), [info.practice]);
  return (
    <section className="flex flex-col gap-2 border-b border-line pb-3" aria-label="Match details">
      <label className="flex items-center gap-1.5 text-sm">
        <input
          type="checkbox"
          checked={practice}
          onChange={(e) => {
            setPractice(e.target.checked);
            save({ practice: e.target.checked });
          }}
        />
        Practice (no score)
      </label>
    </section>
  );
}

/** How far measuring the players has got, while guesses may still change. */
function Looking({ id, at }: { id: number; at: Reading | null }) {
  if (!at) return null;
  const left = at.waiting.length + (at.video === null ? 0 : 1);
  if (left) {
    const share = at.total ? ` ${Math.round((100 * at.done) / at.total)}%` : "";
    return (
      <p className="text-xs text-dim" role="status">
        {at.held ? "Guesses will come once the analysis under way is done." : `Looking at players${at.video === id ? "" : " in other matches"} to guess who is who…${share}${left > 1 ? ` (${left - 1} more to look at)` : ""}`}
      </p>
    );
  }
  const why = at.failed.find(([video]) => video === id)?.[1];
  return why ? <p className="text-xs text-warn">Players can’t be guessed. {why}.</p> : null;
}

type Props = {
  id: number;
  src: string;
  people: People;
  /** Someone's name or team changed. */
  onChanged: () => void;
  /** What the teams are called, or which are ignored, changed too. */
  onTeams: () => Promise<unknown>;
  onSeek: (s: number) => void;
  onError: (e: string) => void;
};

/** The match, its two teams and everyone seen in it, each change saved as it is made. */
export function Players({ id, src, people, onChanged, onTeams, onSeek, onError }: Props) {
  const cut = useCutter(src);
  const { ignored: isIgnored } = useIgnored();
  const [others, setOthers] = useState(false);
  const [info, setInfo] = useState<MatchInfo | null>(null);
  const [known, setKnown] = useState<Team[]>([]);
  const [rosters, setRosters] = useState<string[][]>([[], []]);
  const [found, setFound] = useState<Suggestions | null>(null);
  /** The guess at each side's team. Kept, as nothing is guessed once anything about the match has been saved. */
  const hints = useRef(["", ""]);
  /** How far measuring players, which guesses come from, has got. */
  const [looking, setLooking] = useState<Reading | null>(null);
  /** Names being saved, by person. */
  const [saving, setSaving] = useState<Record<number, string>>({});
  /** How many changes to each side are being saved. */
  const [busy, setBusy] = useState([0, 0]);
  const fail = (e: unknown) => onError(String(e));

  const namesIn = (info: MatchInfo, teams: Team[]) => [info.team1, info.team2].map((t) => teams.find((x) => x.id === t)?.name ?? "");
  /** What is saved now. */
  const saved = async () => {
    const [line, teams] = await Promise.all([api.matchLine(id), api.teams()]);
    return { info: line.info, teams, names: namesIn(line.info, teams) };
  };
  const read = async () => {
    const now = await saved();
    setInfo(now.info);
    setKnown(now.teams);
    setRosters(await Promise.all(now.names.map((n) => rosterOf(now.teams, n))));
    const guessed = await api.suggest(id, now.names.map((n, side) => n || hints.current[side] || null));
    hints.current = guessed.teams.map((t, side) => (now.names[side] ? "" : t));
    setFound(guessed);
  };
  // Read again when names change, here or by taking a change back.
  const said = people.people.map((p) => `${p.id}${p.name ?? ""}${p.team}`).join();
  useEffect(() => void read().catch(fail), [id, said]);

  // Guesses get better with each match measured, so they are made again after it.
  const sides = info ? [info.team1, info.team2, ...info.ignored].join() : null;
  useEffect(() => {
    if (sides === null) return;
    let [left, timer]: [number, number | undefined] = [0, undefined];
    let gone = false;
    const look = async (begin: boolean) => {
      const now = await api.lookAtPlayers(id, begin);
      if (gone) return;
      setLooking(now);
      const waiting = now.waiting.length + (now.video === null ? 0 : 1);
      if (waiting < left) await read();
      left = waiting;
      if (waiting && !gone) timer = window.setTimeout(() => void look(false).catch(fail), 700);
    };
    void look(true).catch(fail);
    return () => {
      gone = true;
      window.clearTimeout(timer);
    };
  }, [id, sides]);

  /** One change at a time, each on top of what the one before it left. */
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const change = (what: () => Promise<unknown>, after: () => unknown) => {
    queue.current = queue.current.then(what).then(after, fail);
    return queue.current;
  };
  const setSide = (side: number, to: { name?: string; ignored?: boolean }) => {
    const saving = (by: number) => setBusy((had) => had.map((n, i) => (i === side ? n + by : n)));
    saving(1);
    void change(async () => {
      const { info, names } = await saved();
      let ignored = info.ignored;
      if (to.name !== undefined) {
        names[side] = to.name;
        hints.current[side] = "";
        // A team ignored in other matches is ignored here too.
        ignored = (await api.suggest(id, names)).ignored;
      }
      if (to.ignored !== undefined) ignored = ignored.map((had, i) => (i === side ? to.ignored! : had)) as [boolean, boolean];
      await api.namePlayers({ ...info, ignored }, names, []);
    }, onTeams).then(read).catch(fail).then(() => saving(-1));
  };
  const setDetails = (to: Partial<MatchInfo>) =>
    void change(async () => api.saveMatchInfo({ ...(await saved()).info, ...to }), onTeams).then(read).catch(fail);
  /** Takes the team's name and every name the app is sure of on one side. */
  const takeGuesses = (side: number, named: { person: number; name: string }[]) => {
    const saving = (by: number) => setBusy((had) => had.map((n, i) => (i === side ? n + by : n)));
    saving(1);
    void change(async () => {
      const { info, names } = await saved();
      names[side] ||= hints.current[side];
      await api.namePlayers(info, names, named);
    }, onTeams).then(read).catch(fail).then(() => saving(-1));
  };
  const setName = (p: Person, name: string) => {
    setSaving((had) => ({ ...had, [p.id]: name }));
    void change(async () => {
      const { info, names } = await saved();
      // Someone on a team with a name joins its roster too.
      if (p.player && names[p.team - 1]) await api.namePlayers(info, names, [{ person: p.id, name }]);
      else await api.sayAbout(id, p.id, name, null);
    }, onChanged).then(() => setSaving(({ [p.id]: _, ...rest }) => rest));
  };
  const setTeam = (p: Person, team: number) => void change(() => api.sayAbout(id, p.id, null, team !== 0, team || null), onChanged);

  const names = info ? namesIn(info, known) : ["", ""];
  /** Names given, or being given, to anyone else in the match. */
  const usedBy = (others: Person[]) => others.map((p) => saving[p.id] ?? p.name ?? "").filter(Boolean);
  const guesses = new Map(found?.guesses.map((g) => [g.person, g]));
  const card = (p: Person) => {
    const others = people.people.filter((o) => o.id !== p.id);
    const used = usedBy(others);
    const isUsed = (n: string) => used.some((u) => alike(u, n));
    const guess = guesses.get(p.id);
    return (
      <Card
        key={p.id}
        person={p}
        cut={cut}
        onSeek={onSeek}
        free={(rosters[p.team - 1] ?? []).filter((n) => !isUsed(n))}
        taken={[...new Set(usedBy(others.filter((o) => o.team === p.team)))].sort((a, b) => a.localeCompare(b))}
        guess={guess && !isUsed(guess.name) ? guess : undefined}
        saving={saving[p.id]}
        setName={(name) => setName(p, name)}
        setTeam={(team) => setTeam(p, team)}
      />
    );
  };
  const playing = people.people.filter((p) => p.player);
  const rest = people.people.filter((p) => !p.player);
  return (
    <aside className="side-body overflow-y-auto" aria-label="Teams in this match">
      <datalist id="side-teams">{known.map((t) => <option key={t.id} value={t.name} />)}</datalist>
      {info && <Details info={info} save={setDetails} />}
      {[0, 1].map((side) => {
        const list = playing.filter((p) => p.team === side + 1);
        const ignored = info?.ignored[side] ?? isIgnored(side + 1);
        const sure = (found?.guesses ?? []).filter((g) => g.sure && list.some((p) => p.id === g.person && !p.name));
        const toName = list.filter((p) => !p.name).length;
        return (
          <section key={side} className="flex flex-col gap-2 border-b border-line pb-3" aria-label={`Team ${side + 1}`}>
            <NameOfTeam
              side={side}
              name={names[side]}
              guess={names[side] ? "" : (found?.teams[side] ?? "")}
              ignored={ignored}
              busy={!info || busy[side] > 0}
              save={(name) => setSide(side, { name })}
              ignore={(ignored) => setSide(side, { ignored })}
            />
            <div className="flex min-h-7 items-center justify-between gap-2">
              <span className="text-xs text-dim" role="status">
                {busy[side] > 0 ? "Saving…" : `${list.length === 1 ? "1 player" : `${list.length} players`}${ignored ? ", ignored" : toName ? `, ${toName} to name` : ""}`}
              </span>
              {!ignored && sure.length > 1 && (
                <button className="button px-2 text-xs" disabled={busy[side] > 0} title={sure.map((g) => g.name).join(", ")} onClick={() => takeGuesses(side, sure.map(({ person, name }) => ({ person, name })))}>
                  Add all {sure.length} it’s sure of
                </button>
              )}
            </div>
            {ignored ? (
              <Ignored count={list.length} team={names[side]} />
            ) : (
              <>
                {names[side] && <Looking id={id} at={looking} />}
                <ul className="flex flex-col gap-2">{list.map(card)}</ul>
                <AddPlayer side={side} team={names[side]} info={info} onAdded={() => void read().catch(fail)} onError={fail} />
              </>
            )}
          </section>
        );
      })}
      {rest.length > 0 && (
        <section>
          <button className="button w-full text-sm" onClick={() => setOthers(!others)} aria-expanded={others}>
            {others ? "Hide" : "Show"} {rest.length} not playing
          </button>
          {others && <ul className="mt-2 flex flex-col gap-2">{rest.map(card)}</ul>}
        </section>
      )}
      <p className="text-xs text-dim">
        The groups are the app's best guess, and naming is optional. Each match you name makes the next one's guesses
        better. If two cards are one person, choose the same name for both. Taking a name off works everyone out again.
      </p>
    </aside>
  );
}
