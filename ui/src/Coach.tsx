import { useEffect, useState } from "react";
import { api } from "./api";
import type { Advice } from "./bindings/Advice";
import type { Candidate } from "./bindings/Candidate";
import type { Choices } from "./bindings/Choices";
import type { Coach as Data } from "./bindings/Coach";
import type { Ending } from "./bindings/Ending";
import type { Lineup } from "./bindings/Lineup";
import type { Skill } from "./bindings/Skill";
import type { Strength } from "./bindings/Strength";
import { pct, type Play } from "./charts";
import { Value } from "./Team";

const SURE: Record<Strength, { word: string; help: string; colour: string }> = {
  Clear: { word: "Clear", help: "Beyond what chance would usually give, on many events", colour: "border-bad text-bad" },
  Likely: { word: "Likely", help: "Beyond what chance would usually give, on few events", colour: "border-warn text-warn" },
  Early: { word: "Early sign", help: "Too few events to lean on: something to watch for", colour: "border-line text-dim" },
};

const SKILLS = [
  ["Serve", (p: Candidate) => p.serve],
  ["Pass", (p: Candidate) => p.receive],
  ["Set", (p: Candidate) => p.set],
  ["Attack", (p: Candidate) => p.attack],
  ["Block", (p: Candidate) => p.block],
  ["Dig", (p: Candidate) => p.dig],
] as const;

/** Fewer matches than this, or touches a player, and the order is only something to try. */
const MATCHES = 3;
const TOUCHES = 30;
/** A gain in the chance of a set smaller than this is not worth changing for. */
const WORTH = 0.03;

const NOTHING: Choices = { available: null, setters: null };

const saved = (key: string): Choices => {
  try {
    return { ...NOTHING, ...(JSON.parse(localStorage.getItem(key) ?? "{}") as Partial<Choices>) };
  } catch {
    return NOTHING;
  }
};

export function Coach({ team, season, play }: { team: number; season: string | null; play: Play }) {
  const key = `coach-${team}`;
  const [choices, setChoices] = useState<Choices>(() => saved(key));
  const [data, setData] = useState<Data | null>(null);
  const [busy, setBusy] = useState(true);
  const [trouble, setTrouble] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setBusy(true);
    api.coach(team, season, choices).then(
      (d) => live && (setData(d), setBusy(false), setTrouble(null)),
      (e) => live && (setTrouble(String(e)), setBusy(false)),
    );
    return () => {
      live = false;
    };
  }, [team, season, choices]);

  const choose = (next: Choices) => {
    setChoices(next);
    try {
      localStorage.setItem(key, JSON.stringify(next));
    } catch {
      // Remembering the choice is a convenience only.
    }
  };

  if (trouble) return <p role="alert" className="text-bad">{trouble}</p>;
  if (!data) return <p className="text-dim" role="status">Working out what to suggest…</p>;
  if (data.matches === 0) return <p className="text-sm text-dim">No match of this team has been counted yet.</p>;

  return (
    <div className="report flex flex-col gap-3 text-sm">
      <header className="flex flex-wrap items-center gap-2">
        <h1 className="mr-auto text-lg font-semibold">Recommendations</h1>
        <button className="button no-print" onClick={() => window.print()}>Print or PDF</button>
      </header>
      <p className="text-xs text-dim">
        From {data.matches} {data.matches === 1 ? "match" : "matches"}, {data.rallies} rallies, read from video by software. Watch the clips before acting on a line.
      </p>
      <WorkOn advice={data.advice} play={play} />
      <Endings endings={data.endings} play={play} />
      <Rotation data={data} busy={busy} choices={choices} choose={choose} play={play} />
      <Players players={data.players} />
    </div>
  );
}

function WorkOn({ advice, play }: { advice: Advice[]; play: Play }) {
  return (
    <section className="card" aria-label="What to work on">
      <h2 className="mb-2 font-semibold">What to work on</h2>
      {advice.length === 0 ? (
        <p className="text-dim">Nothing stands out far enough to say yet. More matches will tell.</p>
      ) : (
        <ol className="flex flex-col gap-2">
          {advice.map((a) => (
            <li key={a.title} className="border-t border-line pt-2 first:border-0 first:pt-0">
              <div className="flex flex-wrap items-baseline gap-2">
                <span className={`rounded border px-1.5 text-xs ${SURE[a.strength].colour}`} title={SURE[a.strength].help}>{SURE[a.strength].word}</span>
                <h3 className="font-semibold">{a.title}</h3>
                <span className="text-xs text-dim">{a.area}</span>
              </div>
              <p>
                {a.why}{" "}
                {a.clips.length > 0 && <button className="link no-print" onClick={() => play(a.title, a.clips)}>Watch {a.clips.length}</button>}
              </p>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

function Endings({ endings, play }: { endings: Ending[]; play: Play }) {
  if (!endings.length) return null;
  const most = Math.max(1, ...endings.map((e) => Math.max(e.ours.length, e.theirs)));
  const bar = (n: number, colour: string) => <span className="mr-1 inline-block h-2 rounded-sm align-middle" style={{ width: `${(n / most) * 6}rem`, background: colour }} />;
  return (
    <section className="card overflow-x-auto" aria-label="Where the points went">
      <h2 className="mb-1 font-semibold">Where the points went</h2>
      <p className="mb-2 text-xs text-dim">How each lost rally ended, going by the last touch seen. A touch the video missed puts a rally in the wrong row.</p>
      <table className="w-full text-left">
        <thead>
          <tr>{["", "You lost", "Opponents lost"].map((h) => <th key={h} className="pr-3 font-medium text-dim">{h}</th>)}</tr>
        </thead>
        <tbody>
          {endings.map((e) => (
            <tr key={e.how} className="border-t border-line">
              <th scope="row" className="pr-3 font-normal">{e.how}</th>
              <td className="pr-3">
                {bar(e.ours.length, "var(--chart1)")}
                <button className="link font-semibold" disabled={!e.ours.length} aria-label={`Watch ${e.ours.length}: ${e.how}`} onClick={() => play(e.how, e.ours)}>{e.ours.length}</button>
              </td>
              <td className="pr-3 text-dim">{bar(e.theirs, "var(--chart2)")}{e.theirs}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

type RotationProps = { data: Data; busy: boolean; choices: Choices; choose: (c: Choices) => void; play: Play };

function Rotation({ data, busy, choices, choose, play }: RotationProps) {
  const [shown, setShown] = useState<"suggested" | "played">("suggested");
  const [turn, setTurn] = useState(0);
  const name = (key: number) => data.players.find((p) => p.key === key)?.name ?? "?";
  const playing = data.players.filter((p) => p.playing).map((p) => p.key);
  const setters = data.players.filter((p) => p.setter).map((p) => p.key);
  const toggle = (list: number[], key: number) => (list.includes(key) ? list.filter((k) => k !== key) : [...list, key]);
  // The order used is shown only when asked for, so it is never taken for the suggestion.
  const lineup: Lineup | null = shown === "played" && data.played ? data.played : data.suggested;
  const now = lineup ? lineup.turns[turn % lineup.turns.length] : null;

  const touches = data.players.filter((p) => p.playing).map((p) => SKILLS.reduce((n, [, of]) => n + of(p).n, 0)).sort((a, b) => a - b);
  const usual = touches[Math.floor(touches.length / 2)] ?? 0;
  const thin = data.matches < MATCHES || usual < TOUCHES;
  const gain = data.suggested && data.played ? data.suggested.win - data.played.win : null;

  return (
    <section className="card flex flex-col gap-3" aria-label="Ideal rotation">
      <header className="flex flex-wrap items-center gap-2">
        <h2 className="mr-auto font-semibold">Ideal rotation</h2>
        {busy && <span role="status" className="text-xs text-dim">Comparing orders…</span>}
        {(choices.available || choices.setters) && <button className="button no-print" onClick={() => choose(NOTHING)}>Reset choices</button>}
      </header>

      <div className="no-print flex flex-col gap-1">
        <div role="group" aria-label="Who is playing" className="flex flex-wrap items-center gap-1">
          <span className="w-20 text-dim">Playing</span>
          {data.players.filter((p) => !p.libero).map((p) => (
            <button key={p.key} className={`button ${p.playing ? "primary" : ""}`} aria-pressed={p.playing} onClick={() => choose({ available: toggle(playing, p.key), setters })}>{p.name}</button>
          ))}
        </div>
        <div role="group" aria-label="Who sets" className="flex flex-wrap items-center gap-1">
          <span className="w-20 text-dim">Setters</span>
          {data.players.filter((p) => p.playing).map((p) => (
            <button key={p.key} className={`button ${p.setter ? "primary" : ""}`} aria-pressed={p.setter} onClick={() => choose({ available: playing, setters: toggle(setters, p.key) })}>{p.name}</button>
          ))}
          <span className="text-xs text-dim">{setters.length === 0 ? "None chosen: whoever is at the middle of the net sets." : setters.length === 2 ? "Two setters are kept opposite each other." : ""}</span>
        </div>
      </div>

      {data.players.some((p) => p.libero) && <p>Libero, for the back row: {data.players.filter((p) => p.libero).map((p) => p.name).join(", ")}.</p>}
      {data.note && <p className="text-warn">{data.note}</p>}
      {thin && lineup && (
        <p role="note" className="rounded border border-warn p-2">
          <strong>Something to try, not a finding.</strong> A typical player here has {usual} counted touches over {data.matches} {data.matches === 1 ? "match" : "matches"}. This little
          can point to quite a different order when the same video is read another way.
        </p>
      )}

      {data.played && (
        <div role="group" aria-label="Which order" className="no-print flex flex-wrap gap-1">
          <button className={`button ${shown === "suggested" ? "primary" : ""}`} aria-pressed={shown === "suggested"} onClick={() => setShown("suggested")}>Suggested</button>
          <button className={`button ${shown === "played" ? "primary" : ""}`} aria-pressed={shown === "played"} onClick={() => setShown("played")}>As you played it</button>
        </div>
      )}

      {lineup && now && (
        <>
          <p>
            <strong>Serving order:</strong> {lineup.order.map((k, i) => `${i + 1}. ${name(k)}`).join("  →  ")}
          </p>
          <p>
            Serving first, {name(lineup.order[0])} serves. Receiving first, start with {name(lineup.order[lineup.receiving])} at back right, and{" "}
            {name(lineup.order[(lineup.receiving + 1) % lineup.order.length])} serves first.
          </p>
          {gain != null && (
            <p>
              {Math.abs(gain) < WORTH
                ? `By the model the suggested order is worth ${(gain * 100).toFixed(1)} points of set-win chance over yours: too little to matter.`
                : `By the model the suggested order wins a set ${pct(data.suggested!.win)} of the time, yours ${pct(data.played!.win)}.`}
              {Math.abs(gain) >= WORTH && data.holds != null && ` It stays ahead in ${pct(data.holds)} of redraws of the same touches.`}
            </p>
          )}

          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <div className="no-print mb-1 flex max-w-sm items-center gap-2">
                <button className="button" aria-label="Previous rotation" onClick={() => setTurn((turn + lineup.order.length - 1) % lineup.order.length)}>◀</button>
                <span className="mr-auto" role="status">Rotation {(turn % lineup.order.length) + 1} of {lineup.order.length}</span>
                <button className="button" aria-label="Next rotation" onClick={() => setTurn((turn + 1) % lineup.order.length)}>▶</button>
              </div>
              <Court positions={now.positions} name={name} setters={setters} />
              {now.off.length > 0 && <p className="mt-1 text-dim">Off: {now.off.map(name).join(", ")}. Comes on to serve.</p>}
              <p className="mt-1 text-xs text-dim">Position 1 serves. Everyone moves on one place each time you win the serve back.</p>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full text-left">
                <caption className="sr-only">The model's chance of winning a rally in each rotation</caption>
                <thead>
                  <tr>{["At back right", "Win receiving", "Win serving"].map((h) => <th key={h} className="pr-3 font-medium text-dim">{h}</th>)}</tr>
                </thead>
                <tbody>
                  {lineup.turns.map((t, i) => (
                    <tr key={i} className={`border-t border-line ${i === turn % lineup.order.length ? "font-semibold" : ""}`}>
                      <th scope="row" className="pr-3 font-normal"><button className="link" onClick={() => setTurn(i)}>{name(t.positions[0])}</button></th>
                      <td className="pr-3">{pct(t.side_out)}</td>
                      <td className="pr-3">{pct(t.break_point)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </>
      )}

      <div>
        <h3 className="font-semibold">What happened in your matches</h3>
        {data.watched ? (
          <p>
            You served in this order: {data.watched.order.map(name).join(" → ")}{" "}
            <span className="text-xs text-dim">({data.watched.fits} of {data.watched.of} changes of server fit it)</span>
          </p>
        ) : (
          <p className="text-dim">A fixed serving order couldn't be read: too few serves have a name, or the names don't keep to one order.</p>
        )}
        {data.by_server.length > 0 && (
          <table className="mt-1 text-left">
            <thead>
              <tr>{["At back right", "Won receiving", "Won serving"].map((h) => <th key={h} className="pr-4 font-medium text-dim">{h}</th>)}</tr>
            </thead>
            <tbody>
              {data.by_server.map((s) => (
                <tr key={s.key} className="border-t border-line">
                  <th scope="row" className="pr-4 font-normal">{name(s.key)}</th>
                  <td className="pr-4"><Value label={`${name(s.key)} at back right: receiving`} figure={s.side_out} play={play} /></td>
                  <td className="pr-4"><Value label={`${name(s.key)} at back right: serving`} figure={s.break_point} play={play} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <details>
        <summary className="cursor-pointer text-dim">How the order is chosen</summary>
        <p className="mt-1 text-xs text-dim">
          Every serving order of the players chosen is tried. Each rotation's chance of winning a rally comes from your own rates, moved by who is where: passing and
          the best hitter at the net when receiving, the server and the block when serving, and who sets. How much each of these counts is judgement, not measured
          from matches. The order with the best chance of winning a set wins. Someone with few touches is treated as close to the team's average. With more than six,
          whoever is off comes on to serve.
        </p>
      </details>
    </section>
  );
}

/** Half a court from above, the net at the top. */
function Court({ positions, name, setters }: { positions: number[]; name: (k: number) => string; setters: number[] }) {
  // Where positions 1 to 6 are: column, row.
  const at = [[2, 1], [2, 0], [1, 0], [0, 0], [0, 1], [1, 1]];
  return (
    <svg viewBox="0 0 300 220" className="w-full max-w-sm" role="img" aria-label={positions.map((k, i) => `Position ${i + 1}: ${name(k)}`).join(", ")}>
      <rect x={1} y={14} width={298} height={204} fill="none" className="grid" />
      <line x1={0} x2={300} y1={14} y2={14} stroke="var(--text)" strokeWidth={4} />
      <text x={150} y={10} textAnchor="middle" className="tick">net</text>
      <line x1={1} x2={299} y1={82} y2={82} className="ref" />
      {positions.map((key, i) => {
        const [column, row] = at[i];
        const x = 50 + column * 100;
        const y = row === 0 ? 48 : 150;
        return (
          <g key={i}>
            <rect x={x - 46} y={y - 24} width={92} height={48} rx={6} fill="var(--panel)" stroke={i === 0 ? "var(--accent)" : "var(--line)"} strokeWidth={i === 0 ? 2.5 : 1} />
            <text x={x} y={y - 1} textAnchor="middle" fill="var(--text)" fontSize={14} fontWeight={600}>{name(key)}</text>
            <text x={x} y={y + 16} textAnchor="middle" className="tick">{i + 1}{setters.includes(key) ? " · setter" : i === 0 ? " · serves" : ""}</text>
          </g>
        );
      })}
    </svg>
  );
}

/** Fewer touches than this say nothing either way. */
const FEW = 3;
const lean = (s: Skill) => (s.n === 0 ? "–" : s.n < FEW ? "?" : s.value > 0.06 ? "▲▲" : s.value > 0.02 ? "▲" : s.value < -0.06 ? "▼▼" : s.value < -0.02 ? "▼" : "•");

function Players({ players }: { players: Candidate[] }) {
  return (
    <section className="card overflow-x-auto" aria-label="Player strengths">
      <h2 className="mb-1 font-semibold">Player strengths</h2>
      <p className="mb-2 text-xs text-dim">Against the team's average: ▲ above, ▼ below, • about the same, ? fewer than three touches. The small number is how many touches it rests on.</p>
      <table className="w-full text-left">
        <thead>
          <tr>{["Player", ...SKILLS.map(([label]) => label), "Best at"].map((h) => <th key={h} className="pr-3 font-medium text-dim">{h}</th>)}</tr>
        </thead>
        <tbody>
          {players.map((p) => (
            <tr key={p.key} className="border-t border-line">
              <th scope="row" className="pr-3 font-medium">{p.name}</th>
              {SKILLS.map(([label, of]) => {
                const s = of(p);
                return (
                  <td key={label} className="whitespace-nowrap pr-3">
                    {lean(s)} {s.n > 0 && <span className="text-xs text-dim">{s.n}</span>}
                  </td>
                );
              })}
              <td className="pr-3">{p.best_at}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
