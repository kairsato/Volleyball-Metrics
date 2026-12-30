/** Matches filmed in several videos: which belong together, and all of them put end to end on one timeline. */
import type { DraftPart } from "./bindings/DraftPart";
import type { Edit } from "./bindings/Edit";
import type { Entry } from "./bindings/Entry";
import type { Period } from "./bindings/Period";
import type { Person } from "./bindings/Person";
import type { Rally } from "./bindings/Rally";
import type { Shot } from "./bindings/Shot";

/** The videos of each match in playing order. A match is where the first of its videos is in the list. */
export function matchesOf(videos: Entry[]): Entry[][] {
  const groups = new Map<number, Entry[]>();
  const out: Entry[][] = [];
  for (const e of videos) {
    const together = e.group && groups.get(e.group.id);
    if (together) {
      together.push(e);
      continue;
    }
    const parts = [e];
    if (e.group) groups.set(e.group.id, parts);
    out.push(parts);
  }
  for (const parts of groups.values()) parts.sort((a, b) => a.group!.place - b.group!.place);
  return out;
}

/** The videos of the match one is in, in playing order. */
export const partsOf = (videos: Entry[], id: number | null): Entry[] => matchesOf(videos).find((parts) => parts.some((e) => e.video.id === id)) ?? [];

/** Compares videos by when they were added, and those of one match by which is played first. */
export function inOrder(videos: Entry[]) {
  const place = new Map<number, [number, number]>();
  for (const parts of matchesOf(videos)) {
    const first = Math.min(...parts.map((e) => e.video.id));
    parts.forEach((e, i) => place.set(e.video.id, [first, i]));
  }
  return (a: number, b: number) => {
    const [x, i] = place.get(a) ?? [a, 0];
    const [y, j] = place.get(b) ?? [b, 0];
    return x - y || i - j;
  };
}

/** What a match is called when it has no teams: its videos, in order. */
export const nameOf = (parts: Entry[]) => parts.map((e) => e.video.name.replace(/\.[^.]+$/, "")).join(" + ");

/** The order the videos were filmed in, or by name if any of them doesn't say when. */
export function byTime(videos: { id: number; name: string }[], filmed: (number | null)[]): { ids: number[]; timed: boolean } {
  const all = videos.map((v, i) => ({ ...v, at: filmed[i] ?? null }));
  const named = (a: { name: string }, b: { name: string }) => a.name.localeCompare(b.name, undefined, { numeric: true });
  const timed = all.length > 0 && all.every((v) => v.at !== null);
  all.sort((a, b) => (timed ? a.at! - b.at! : 0) || named(a, b));
  return { ids: all.map((v) => v.id), timed };
}

type Points = [number, number];
const over = ([a, b]: Points, target = 25) => Math.max(a, b) >= target && Math.abs(a - b) >= 2;
const possible = ([a, b]: Points) => Math.max(a, b) <= 25 || Math.abs(a - b) <= 2;

/**
 * Whether the score of each video most likely goes on from the one before: it does if the set was still
 * open, and the points of both together are a score a set can have.
 */
export function joins(parts: Pick<DraftPart, "sets">[]): boolean[] {
  let open: Points | null = null;
  return parts.map(({ sets }) => {
    const first = sets[0]?.[1];
    const both: Points | null = open && first ? [open[0] + first[0], open[1] + first[1]] : null;
    const on = !!open && !over(open) && !!both && possible(both);
    if (sets.length) open = on && sets.length === 1 ? both : sets[sets.length - 1][1];
    return on;
  });
}

/** One set, from its first rally to its last. */
export type PlayedSet = {
  set: number;
  from_ms: number;
  to_ms: number;
  score: Points;
  /** The team ahead when it ended or the recording did, or 0 if level. */
  winner: number;
  /** Whether a few points counted wrongly would leave the same winner. */
  sure: boolean;
  /** It was played to its end, and not cut short by the end of the recording. */
  over: boolean;
};

/** How likely each lead of team 1 is, as any rally may have gone the other way. */
function leads(rallies: Rally[]): Map<number, number> {
  let likely = new Map([[0, 1]]);
  for (const { won, won_sure } of rallies) {
    if (!won) continue;
    const right = won_sure >= 1 ? 1 : Math.min(won_sure, 0.9);
    const by = won === 1 ? 1 : -1;
    const then = new Map<number, number>();
    for (const [lead, p] of likely) for (const [to, q] of [[lead + by, right], [lead - by, 1 - right]]) then.set(to, (then.get(to) ?? 0) + p * q);
    likely = then;
  }
  return likely;
}

/** The sets of a match. Who won them, and how sure that is, goes by the same as `Rules::standing_over`, which says who won the match. */
export function setsOf(rallies: Rally[]): PlayedSet[] {
  const played = new Map<number, Rally[]>();
  for (const r of rallies) {
    if (r.void) continue;
    const all = played.get(r.set);
    if (all) all.push(r);
    else played.set(r.set, [r]);
  }
  const sets = [...played].map(([set, all]): PlayedSet => {
    const { score, to_ms } = all[all.length - 1];
    const winner = score[0] > score[1] ? 1 : score[1] > score[0] ? 2 : 0;
    const same = [...leads(all)].reduce((sum, [lead, p]) => sum + (Math.sign(lead) === [0, 1, -1][winner] ? p : 0), 0);
    return { set, from_ms: all[0].from_ms, to_ms, score, winner, sure: winner > 0 && same >= 0.9, over: true };
  });
  const taken: Points = [0, 0];
  /** A set was stopped before it was won, so these are played to time and the last one ends with the recording. */
  let timed = false;
  sets.forEach((s, i) => {
    const won = over(s.score, taken[0] === 2 && taken[1] === 2 ? 15 : 25);
    s.over = won || timed || i < sets.length - 1;
    timed ||= !won;
    if (s.winner) taken[s.winner - 1]++;
  });
  return sets;
}

/** What is known of one video. */
export type Part = { video: number; /** In ms. */ length: number; rallies: Rally[]; periods: Period[]; people: Person[] };

/** Everything in a match on one timeline, in ms, with the videos one after another. */
export type Whole = {
  rallies: Rally[];
  periods: Period[];
  people: Person[];
  /** Where each video starts, and how long they are together. */
  begins: number[];
  length: number;
  videos: number[];
  /** Everyone in the video a moment is in, as a touch there can only be by one of them. */
  near: (ms: number) => Person[];
  /** A correction made on this timeline, as the video it is for has it. */
  edit: (change: Edit) => { video: number; change: Edit };
  /** Moments picked on this timeline, as places in their videos. */
  shots: (shots: Shot[]) => Shot[];
};

/** Which video a moment is in. */
export function partAt(begins: number[], ms: number): number {
  let n = 0;
  while (n + 1 < begins.length && begins[n + 1] <= ms) n++;
  return n;
}

/** A little before a moment, without going back into the video before. */
export const before = (begins: number[], ms: number, by: number) => Math.max(begins[partAt(begins, ms)], ms - by);

/** Numbers of people in later videos start this much higher each, as every video counts them from 1. */
const APART = 100_000;

/** Puts the videos of a match end to end. One alone is left just as it is. */
export function whole(parts: Part[]): Whole {
  const videos = parts.map((p) => p.video);
  if (parts.length === 1) {
    const [{ rallies, periods, people, length, video }] = parts;
    return { rallies, periods, people, begins: [0], length, videos, near: () => people, edit: (change) => ({ video, change }), shots: (shots) => shots };
  }
  const begins: number[] = [];
  let length = 0;
  for (const p of parts) {
    begins.push(length);
    length += Math.round(p.length);
  }

  // Someone named is one person throughout. Someone who isn't may be anybody in the next video.
  const everyone = new Map<number, Person>();
  const called = new Map<string, number>();
  /** Their number here, by the number they have in each video. */
  const numbers = parts.map((p, n) => {
    const here = new Map<number, number>();
    for (const who of p.people) {
      const key = who.name && `${who.team} ${who.name.trim().toLowerCase()}`;
      const id = (key && called.get(key)) || n * APART + who.id;
      here.set(who.id, id);
      if (key) called.set(key, id);
      const had = everyone.get(id);
      if (had) everyone.set(id, { ...had, seconds: had.seconds + who.seconds, player: had.player || who.player });
      else everyone.set(id, { ...who, id, name: who.name ?? `#${who.id} · video ${n + 1}` });
    }
    return here;
  });
  /** And back. */
  const local = numbers.map((here) => {
    const back = new Map<number, number>();
    for (const [there, id] of here) if (!back.has(id)) back.set(id, there);
    return back;
  });
  const people = [...everyone.values()];
  const among = local.map((back) => people.filter((p) => back.has(p.id)));

  const rallies = parts.flatMap((p, n) => p.rallies.map((r): Rally => ({
    ...r,
    from_ms: r.from_ms + begins[n],
    to_ms: r.to_ms + begins[n],
    server: numbers[n].get(r.server) ?? (r.server && n * APART + r.server),
    touches: r.touches.map((t) => ({ ...t, t_ms: t.t_ms + begins[n], person: numbers[n].get(t.person) ?? (t.person && n * APART + t.person) })),
  })));
  const periods = parts.flatMap((p, n) => p.periods.map((s): Period => ({ ...s, from_ms: s.from_ms + begins[n], to_ms: s.to_ms + begins[n] })));

  const inside = (n: number, ms: number) => Math.min(Math.round(parts[n].length), Math.max(0, ms - begins[n]));
  const person = (n: number, id: number) => local[n].get(id) ?? (id > n * APART && id < (n + 1) * APART ? id - n * APART : 0);
  const edit = (change: Edit): { video: number; change: Edit } => {
    const n = partAt(begins, "at_ms" in change ? change.at_ms : "t_ms" in change ? change.t_ms : change.from_ms);
    const on = (): Edit => {
      switch (change.kind) {
        case "rally":
          return { ...change, at_ms: inside(n, change.at_ms) };
        case "touch":
          return { ...change, at_ms: inside(n, change.at_ms), person: change.person === null ? null : person(n, change.person) };
        case "new_touch":
          return { ...change, t_ms: inside(n, change.t_ms), person: person(n, change.person) };
        case "span":
        case "period":
          return { ...change, from_ms: inside(n, change.from_ms), to_ms: inside(n, change.to_ms) };
      }
    };
    return { video: videos[n], change: on() };
  };
  const shots = (list: Shot[]) =>
    list.map((s) => {
      // A lead-in can start in the video before: the middle says which it is about.
      const n = partAt(begins, (s.from_ms + s.to_ms) / 2);
      return { ...s, video: videos[n], from_ms: inside(n, s.from_ms), to_ms: inside(n, s.to_ms) };
    });
  return { rallies, periods, people, begins, length, videos, near: (ms) => among[partAt(begins, ms)], edit, shots };
}
