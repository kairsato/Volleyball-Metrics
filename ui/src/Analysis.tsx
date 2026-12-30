/**
 * The analysis of each kind of touch, for one player or one team, and the
 * advice drawn from it. Used by the player screens and Metrics.
 */
import type { Action } from "./bindings/Action";
import type { Clip } from "./bindings/Clip";
import type { Path } from "./bindings/Path";
import type { PlayedAt } from "./bindings/PlayedAt";
import type { PlayerReport } from "./bindings/PlayerReport";
import type { Report } from "./bindings/Report";
import type { SetChoice } from "./bindings/SetChoice";
import type { Stand } from "./bindings/Stand";
import type { TeamReport } from "./bindings/TeamReport";
import type { Tip } from "./bindings/Tip";
import { CourtMap, DefenceMap, Graph, type Names, PassBars, pct, type Play, Setting, Table } from "./charts";
import { Icon } from "./icons";
import { drawnScore, many, metric, ratingOf, signed, SKILLS, skillOf, type Subject, touchesOf, wordFor } from "./skills";
import { Bars, type BarRow, CourtSpots, Donut, every, Legend, PASSES, PassStack, Radar, type Series, type Slice, Stat } from "./viz";
import { said } from "./units";

export type Scope = {
  /** What the graphs are titled after. */
  name: string;
  subject: Subject;
  team: number;
  attacks: Path[];
  serves: Path[];
  sets: SetChoice[];
  spots: PlayedAt[];
  stands: Stand[];
};

export function playerScope(report: Report, player: PlayerReport): Scope {
  const team = report.teams.find((t) => t.team === player.team);
  const mine = <T extends { player: number }>(list: T[] | undefined) => (list ?? []).filter((x) => x.player === player.key);
  return {
    name: player.name,
    subject: player,
    team: player.team,
    attacks: mine(team?.attacks),
    serves: mine(team?.serves),
    sets: (team?.setting ?? []).filter((s) => s.setter === player.key),
    spots: mine(team?.spots),
    stands: report.defence.filter((s) => s.team === player.team && s.player === player.key),
  };
}

type Props = { scope: Scope; names: Names; play: Play };

const STRENGTH: Record<Tip["strength"], [string, string]> = {
  Clear: ["Clear", "Beyond what chance would usually give, on many touches"],
  Likely: ["Likely", "Seen on 20 touches or more"],
  Early: ["Early sign", "Too few touches to lean on: something to watch for"],
};

export function TipList({ tips, play, limit }: { tips: Tip[]; play: Play; limit?: number }) {
  const shown = limit ? tips.slice(0, limit) : tips;
  if (!shown.length) return <p className="text-sm text-dim">No advice yet. It appears when something stands out over at least four touches of a kind.</p>;
  return (
    <ul className="grid gap-3 md:grid-cols-2">
      {shown.map((t) => (
        <li key={`${t.action} ${t.title}`} className="card flex flex-col gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <span className="chip">
              <span className="size-2 rounded-full" style={{ background: skillOf(t.action)?.colour }} />
              {skillOf(t.action)?.name}
            </span>
            <span className="chip" title={STRENGTH[t.strength][1]}>{STRENGTH[t.strength][0]}</span>
          </div>
          <h3 className="heading">{t.title}</h3>
          <p className="text-sm">{said(t.why)}</p>
          <p className="text-sm text-dim">
            <span className="font-semibold text-text">Practise: </span>
            {said(t.drill)}
          </p>
          {t.clips.length > 0 && (
            <button className="button no-print mt-auto self-start" onClick={() => play(t.title, t.clips)}>
              <Icon name="play" size={14} /> Watch {t.clips.length}
            </button>
          )}
        </li>
      ))}
    </ul>
  );
}

const Tips = ({ scope, actions, play }: { scope: Scope; actions: Action[]; play: Play }) => (
  <TipList tips={scope.subject.tips.filter((t) => actions.includes(t.action))} play={play} />
);

const watch = (play: Play, title: string, clips: Clip[]) => (clips.length ? () => play(title, clips) : undefined);

/** The clips of `all` that are in none of `taken`. */
const rest = (all: Clip[], taken: Clip[]) => {
  const out = new Set(taken.map((c) => `${c.video}:${c.from_ms}`));
  return all.filter((c) => !out.has(`${c.video}:${c.from_ms}`));
};

export function AttackPanel({ scope, names, play }: Props) {
  const a = scope.subject.attacking;
  const inPlay = rest(every(a.kills), [...a.kills.clips, ...a.errors.clips, ...a.blocked.clips]);
  const slices: Slice[] = [
    { label: "Kills", value: a.kills.count, colour: "var(--good)", clips: a.kills.clips },
    { label: "Kept in play", value: Math.max(0, a.attempts - a.kills.count - a.errors.count - a.blocked.count), colour: "var(--dim)", clips: inPlay },
    { label: "Blocked", value: a.blocked.count, colour: "var(--warning)", clips: a.blocked.clips },
    { label: "Errors", value: a.errors.count, colour: "var(--critical)", clips: a.errors.clips },
  ];
  return (
    <>
      <div className="stats">
        <Stat label="Attacks" value={a.attempts} />
        <Stat label="Kills" value={pct(a.kills.value)} sub={`${a.kills.count} of ${a.kills.of}`} onClick={watch(play, `${scope.name}: kills`, a.kills.clips)} />
        <Stat label="Errors" value={pct(a.errors.value)} sub={`${a.errors.count} of ${a.errors.of}`} onClick={watch(play, `${scope.name}: attack errors`, a.errors.clips)} />
        <Stat label="Blocked" value={pct(a.blocked.value)} sub={`${a.blocked.count} of ${a.blocked.of}`} onClick={watch(play, `${scope.name}: blocked attacks`, a.blocked.clips)} />
        <Stat label="Efficiency" value={signed(a.efficiency.value)} sub="kills less errors and blocked, per attack" />
      </div>
      <Tips scope={scope} actions={["attack"]} play={play} />
      <div className="grid gap-3 lg:grid-cols-2">
        <Graph title={`${scope.name}: how attacks ended`} events={many(a.attempts, "attack")}>
          <Donut slices={slices} centre={{ value: a.attempts, label: wordFor(a.attempts, "attack") }} label={`${scope.name}: how attacks ended`} onPick={(s) => play(`${scope.name}: ${s.label.toLowerCase()}`, s.clips!)} />
        </Graph>
        <CourtMap team={scope.team} paths={scope.attacks} serve={false} name={names} play={play} title={`${scope.name}: attacks`} />
      </div>
    </>
  );
}

export function ReceivePanel({ scope, names, play }: Props) {
  const s = scope.subject;
  const received = scope.spots.filter((p) => p.action === "reception");
  const good = (s.passes[2]?.count ?? 0) + (s.passes[3]?.count ?? 0);
  const all = s.passes.reduce((n, f) => n + f.count, 0);
  const team = "by_pass" in s ? s : null;
  return (
    <>
      <div className="stats">
        <Stat label="Passes" value={s.pass.of} onClick={watch(play, `${scope.name}: passes`, s.pass.clips)} />
        <Stat label="Pass rating" value={s.pass.of ? s.pass.value!.toFixed(2) : "–"} sub="0 is aced, 3 gives every choice" />
        <Stat label="Good or perfect" value={all ? pct(good / all) : "–"} sub={`${good} of ${all}`} onClick={watch(play, `${scope.name}: good passes`, [...(s.passes[3]?.clips ?? []), ...(s.passes[2]?.clips ?? [])])} />
        <Stat label="Aced" value={s.passes[0]?.count ?? 0} onClick={watch(play, `${scope.name}: aced`, s.passes[0]?.clips ?? [])} />
      </div>
      <Tips scope={scope} actions={["reception"]} play={play} />
      <div className="grid gap-3 lg:grid-cols-2">
        <Graph title={`${scope.name}: passes by rating`} events={many(all, "pass", "passes")}>
          <PassStack passes={s.passes} onPick={(r) => play(`${scope.name}: ${PASSES[r].toLowerCase()} passes`, s.passes[r].clips)} />
        </Graph>
        <CourtSpots
          title={`${scope.name}: where serves were received`}
          note="The net is at the top. The colour shows how good each pass was."
          spots={received}
          colourOf={(p) => (p.pass == null ? "var(--line-2)" : `var(--q${p.pass})`)}
          sayOf={(p) => (p.pass == null ? "received" : `${PASSES[p.pass].toLowerCase()} pass`)}
          keys={[3, 2, 1, 0].map((r) => ({ label: PASSES[r], colour: `var(--q${r})` }))}
          name={names}
          play={play}
        />
        {team && <PassBars report={team} play={play} />}
      </div>
    </>
  );
}

/** Six colours for six people, and grey for the rest. */
const PEOPLE = ["var(--s1)", "var(--s2)", "var(--s3)", "var(--s4)", "var(--s6)", "var(--s5)"];

export function SetPanel({ scope, names, play }: Props) {
  const sets = scope.sets;
  const made = touchesOf(scope.subject, "set");
  const attackers = [...new Set(sets.map((s) => s.attacker))].sort((a, b) => a - b);
  const to = (who: number) => sets.filter((s) => s.attacker === who);
  const ended = (list: SetChoice[], grade: "#" | "=" | "/") => list.filter((s) => s.result === grade).length;
  const kills = ended(sets, "#");
  const efficiency = sets.length ? (kills - ended(sets, "=") - ended(sets, "/")) / sets.length : null;
  const ranked = [...attackers].sort((a, b) => to(b).length - to(a).length);
  const slices: Slice[] = attackers.map((who, i) => ({ label: names(who), value: to(who).length, colour: PEOPLE[i] ?? "var(--dim)", clips: to(who).map((s) => s.clip) }));
  return (
    <>
      <div className="stats">
        <Stat label="Sets" value={made} onClick={watch(play, `${scope.name}: sets`, scope.subject.doing.find((d) => d.action === "set")?.touches.clips ?? [])} />
        <Stat label="Attacked" value={sets.length} sub="sets an attack followed" />
        <Stat label="Killed after" value={sets.length ? pct(kills / sets.length) : "–"} sub={`${kills} of ${sets.length}`} onClick={watch(play, `${scope.name}: sets that were killed`, sets.filter((s) => s.result === "#").map((s) => s.clip))} />
        <Stat label="Efficiency after" value={signed(efficiency)} sub="of the attack that followed" />
      </div>
      <Tips scope={scope} actions={["set"]} play={play} />
      <div className="grid gap-3 lg:grid-cols-2">
        <Graph title={`${scope.name}: who was set`} events={many(sets.length, "set")}>
          <Donut slices={slices} centre={{ value: sets.length, label: wordFor(sets.length, "set") }} label={`${scope.name}: who was set`} onPick={(s) => play(`Sets to ${s.label}`, s.clips!)} />
        </Graph>
        <Graph
          title={`${scope.name}: kills from each target`}
          events={many(ranked.length, "attacker")}
          note="Of the sets to each player, the share that were killed."
        >
          {ranked.length === 0 ? (
            <p className="text-sm text-dim">No set followed by an attack.</p>
          ) : (
            <Bars
              rows={ranked.map((who) => ({
                label: names(who),
                colour: PEOPLE[attackers.indexOf(who)] ?? "var(--dim)",
                value: ended(to(who), "#") / to(who).length,
                note: `${ended(to(who), "#")} of ${to(who).length}`,
                onPick: () => play(`Sets to ${names(who)}`, to(who).map((s) => s.clip)),
              }))}
            />
          )}
        </Graph>
        <Setting team={scope.team} sets={sets} name={names} play={play} title={`${scope.name}: setting`} />
      </div>
    </>
  );
}

export function ServePanel({ scope, names, play }: Props) {
  const s = scope.subject.serving;
  const inPlay = rest(every(s.aces), [...s.aces.clips, ...s.errors.clips]);
  const slices: Slice[] = [
    { label: "Aces", value: s.aces.count, colour: "var(--good)", clips: s.aces.clips },
    { label: "In play", value: Math.max(0, s.total - s.aces.count - s.errors.count), colour: "var(--dim)", clips: inPlay },
    { label: "Errors", value: s.errors.count, colour: "var(--critical)", clips: s.errors.clips },
  ];
  return (
    <>
      <div className="stats">
        <Stat label="Serves" value={s.total} />
        <Stat label="Aces" value={pct(s.aces.value)} sub={`${s.aces.count} of ${s.aces.of}`} onClick={watch(play, `${scope.name}: aces`, s.aces.clips)} />
        <Stat label="Errors" value={pct(s.errors.value)} sub={`${s.errors.count} of ${s.errors.of}`} onClick={watch(play, `${scope.name}: serve errors`, s.errors.clips)} />
        <Stat label="Pass forced" value={s.forced.of ? s.forced.value!.toFixed(2) : "–"} sub="how it was passed, lower is better" />
      </div>
      <Tips scope={scope} actions={["serve"]} play={play} />
      <div className="grid gap-3 lg:grid-cols-2">
        <Graph title={`${scope.name}: how serves ended`} events={many(s.total, "serve")}>
          <Donut slices={slices} centre={{ value: s.total, label: wordFor(s.total, "serve") }} label={`${scope.name}: how serves ended`} onPick={(x) => play(`${scope.name}: ${x.label.toLowerCase()}`, x.clips!)} />
        </Graph>
        <CourtMap team={scope.team} paths={scope.serves} serve name={names} play={play} title={`${scope.name}: serves`} />
      </div>
    </>
  );
}

export function DefencePanel({ scope, names, play }: Props) {
  const digs = scope.subject.digs;
  const points = scope.subject.block_points;
  const blocks = touchesOf(scope.subject, "block");
  const dug = scope.spots.filter((p) => p.action === "dig");
  return (
    <>
      <div className="stats">
        <Stat label="Digs" value={digs.of} />
        <Stat label="Kept in play" value={pct(digs.value)} sub={`${digs.count} of ${digs.of}`} onClick={watch(play, `${scope.name}: digs kept in play`, digs.clips)} />
        <Stat label="Block touches" value={blocks} onClick={watch(play, `${scope.name}: blocks`, scope.subject.doing.find((d) => d.action === "block")?.touches.clips ?? [])} />
        <Stat label="Block points" value={points.count} onClick={watch(play, `${scope.name}: block points`, points.clips)} />
      </div>
      <Tips scope={scope} actions={["block", "dig"]} play={play} />
      <div className="grid gap-3 lg:grid-cols-2">
        <CourtSpots
          title={`${scope.name}: where balls were dug`}
          note="The net is at the top."
          spots={dug}
          colourOf={(p) => (p.grade === "=" ? "var(--critical)" : "var(--s5)")}
          sayOf={(p) => (p.grade === "=" ? "dig that failed" : "ball kept in play")}
          keys={[{ label: "Kept in play", colour: "var(--s5)" }, { label: "Failed", colour: "var(--critical)" }]}
          name={names}
          play={play}
        />
        <DefenceMap team={scope.team} stands={scope.stands} name={names} play={play} title={`${scope.name}: defence`} />
      </div>
    </>
  );
}

/** Of the rallies with each kind of touch, how many were won. */
export function WinByAction({ subject, against, markName, name, play }: { subject: Subject; against?: TeamReport; markName?: string; name: string; play: Play }) {
  const rows: BarRow[] = SKILLS.flatMap((s) => {
    const d = subject.doing.find((x) => x.action === s.action);
    if (!d || !d.won.of) return [];
    return [{
      label: s.name,
      colour: s.colour,
      value: d.won.value,
      note: `${d.won.count} of ${d.won.of}`,
      mark: against?.doing.find((x) => x.action === s.action)?.won.value,
      onPick: () => play(`${name}: rallies won with a ${s.name.toLowerCase()}`, d.won.clips),
    }];
  });
  return rows.length ? <Bars rows={rows} markName={markName} /> : <p className="text-sm text-dim">No rally with a winner yet.</p>;
}

/** The mix of what was done, as parts of a whole. */
export function ActionMix({ subject, name, play }: { subject: Subject; name: string; play: Play }) {
  const slices: Slice[] = SKILLS.map((s) => {
    const d = subject.doing.find((x) => x.action === s.action);
    return { label: s.many, value: d?.touches.count ?? 0, colour: s.colour, clips: d?.touches.clips };
  });
  // Not a skill with a score, but a touch all the same: without them the parts don't add up to the touches said elsewhere.
  const free = subject.doing.find((x) => x.action === "free_ball")?.touches;
  if (free?.count) slices.push({ label: "Free balls", value: free.count, colour: "var(--dim)", clips: free.clips });
  const total = slices.reduce((n, s) => n + s.value, 0);
  return <Donut slices={slices} centre={{ value: total, label: wordFor(total, "touch", "touches") }} label={`${name}: what they did`} onPick={(s) => play(`${name}: ${s.label.toLowerCase()}`, s.clips!)} />;
}

const HOW = [
  ["Serve", "Each serve counts for +1 (ace), +0.5 (came straight back), +0.3 (hard to pass), 0, −0.3 (easy to pass) or −1 (error). An average of −0.5 scores 0 and +0.5 scores 100."],
  ["Receive", "The average pass rating out of 3."],
  ["Set", "Judged by the attack that followed. A share of kills about 70% scores 100."],
  ["Attack", "Efficiency: kills less errors and blocked. −0.2 scores 0 and +0.6 scores 100."],
  ["Block", "Points won less errors, per touch at the net. −0.5 scores 0 and +0.5 scores 100."],
  ["Dig", "The share of balls kept in play. 40% scores 0 and all of them 100."],
];

export function HowScores() {
  return (
    <details className="text-xs text-dim">
      <summary className="cursor-pointer">How the scores work</summary>
      <dl className="mt-1 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
        {HOW.map(([skill, how]) => (
          <div key={skill} className="contents">
            <dt className="font-semibold">{skill}</dt>
            <dd>{how}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-1">The scales are fixed, so anyone can be set beside anyone. Where 50 falls is judgement, not measured from real matches. A skill with only one or two touches is drawn hollow, with its number in grey: a single touch can swing it, so it is left out of the shape and of pros and cons.</p>
    </details>
  );
}

/** Skill scores for one or more sets of touches, as a radar. */
export function SkillRadar({ who, play }: { who: { name: string; subject: Subject; colour: string; dashed?: boolean }[]; play: Play }) {
  const first = who[0];
  const series: Series[] = who.map((w) => {
    const drawn = SKILLS.map((s) => drawnScore(w.subject, s.action));
    return { name: w.name, colour: w.colour, dashed: w.dashed, values: drawn.map((d) => d?.score ?? null), thin: drawn.map((d) => !!d?.thin) };
  });
  // The figure written beside it says how many touches a score rests on.
  const say = (subject: Subject, action: Action) => {
    const d = drawnScore(subject, action);
    return d ? String(Math.round(d.score)) : "–";
  };
  return (
    <div className="flex flex-col gap-2">
      <Radar
        axes={SKILLS.map((s) => ({ label: s.name, colour: s.colour }))}
        series={series}
        says={(i) => (
          <>
            <p className="font-semibold">{SKILLS[i].name}</p>
            {who.map((w) => (
              <p key={w.name}>
                {w.name}: {say(w.subject, SKILLS[i].action)} · {metric(w.subject, SKILLS[i].action)}
              </p>
            ))}
          </>
        )}
        onPick={(i) => {
          const clips = ratingOf(first.subject, SKILLS[i].action)?.clips ?? [];
          if (clips.length) play(`${first.name}: ${SKILLS[i].many.toLowerCase()}`, clips);
        }}
      />
      <Legend items={who.map((w) => ({ label: w.name, colour: w.colour, dashed: w.dashed }))} />
      {series.some((s) => s.thin?.some(Boolean)) && <p className="text-center text-xs text-dim">Hollow points and grey numbers come from only one or two touches.</p>}
      <details className="no-print text-xs">
        <summary className="cursor-pointer text-dim">Numbers</summary>
        <div className="mt-1 overflow-auto">
          <Table head={["Skill", ...who.map((w) => w.name)]} rows={SKILLS.map((s) => [s.name, ...who.map((w) => `${say(w.subject, s.action)} (${metric(w.subject, s.action)})`)])} />
        </div>
      </details>
    </div>
  );
}
