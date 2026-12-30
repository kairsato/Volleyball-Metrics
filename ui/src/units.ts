/** How measurements, speeds, dates and times are written, as chosen in Settings.
 *  Everything is kept in metres and ISO dates; only what is shown changes. */
import { useSyncExternalStore } from "react";

export const LENGTHS = [
  ["metric", "Metric (metres, centimetres)"],
  ["imperial", "Imperial (feet, inches)"],
] as const;
export const SPEEDS = [
  ["km/h", "Kilometres an hour (km/h)"],
  ["m/s", "Metres a second (m/s)"],
  ["mph", "Miles an hour (mph)"],
] as const;
export const DATES = ["auto", "d mon y", "mon d y", "d/m/y", "m/d/y", "y-m-d"] as const;
export const TIMES = ["auto", "24", "12"] as const;

export type Formats = {
  lengths: (typeof LENGTHS)[number][0];
  speeds: (typeof SPEEDS)[number][0];
  dates: (typeof DATES)[number];
  times: (typeof TIMES)[number];
};

const USUAL: Formats = { lengths: "metric", speeds: "km/h", dates: "auto", times: "auto" };

function read(): Formats {
  const out = { ...USUAL };
  try {
    const saved = JSON.parse(localStorage.getItem("formats") ?? "{}");
    const known = { lengths: LENGTHS.map((l) => l[0]), speeds: SPEEDS.map((s) => s[0]), dates: DATES, times: TIMES };
    for (const key of Object.keys(known) as (keyof Formats)[]) {
      if ((known[key] as readonly string[]).includes(saved[key])) Object.assign(out, { [key]: saved[key] });
    }
  } catch {
    // The usual ones then.
  }
  return out;
}

let chosen = read();
const heard = new Set<() => void>();

export function setFormats(change: Partial<Formats>) {
  // The speed goes with the lengths, and can then be changed by itself.
  const speeds = change.lengths && change.lengths !== chosen.lengths ? { speeds: change.lengths === "imperial" ? "mph" : "km/h" } as const : {};
  chosen = { ...chosen, ...speeds, ...change };
  try {
    localStorage.setItem("formats", JSON.stringify(chosen));
  } catch {
    // Remembering them is a convenience only.
  }
  heard.forEach((tell) => tell());
}

const listen = (tell: () => void) => {
  heard.add(tell);
  return () => void heard.delete(tell);
};
export const formats = () => chosen;
/** What is chosen. `App` uses this, so everything under it is written again when it changes. */
export const useFormats = () => useSyncExternalStore(listen, () => chosen);

const FOOT = 0.3048;
const INCH = 0.0254;
const imperial = () => chosen.lengths === "imperial";
/** With a tenth only where it tells something. */
const short = (v: number) => (Math.abs(v) < 10 ? v.toFixed(1).replace(/\.0$/, "") : v.toFixed(0));

/** Feet and whole inches, with marks: "2 ft 6 in in from the left" reads badly. */
function feet(m: number) {
  const all = Math.round(Math.abs(m) / INCH);
  const [f, i] = [Math.floor(all / 12), all % 12];
  return `${m < 0 && all ? "-" : ""}${f === 0 ? `${i}″` : i === 0 ? `${f} ft` : `${f}′ ${i}″`}`;
}

/** A distance in metres, to `digits` places: 2 for a height, 1 for a place on court. */
export function distance(m: number, digits = 1) {
  if (!imperial()) return `${m.toFixed(digits)} m`;
  if (digits >= 2 || Math.abs(m) < FOOT) return feet(m);
  return `${(m / FOOT).toFixed(digits)} ft`;
}

export function distances(low: number, high: number, digits = 1, between = "–") {
  const [by, unit] = imperial() ? [FOOT, "ft"] : [1, "m"];
  // A tenth of a foot is as fine as feet are worth giving.
  const places = imperial() ? Math.min(1, digits) : digits;
  return `${(low / by).toFixed(places)}${between}${(high / by).toFixed(places)} ${unit}`;
}

/** Someone's height or reach, kept in centimetres. */
export const tall = (cm: number) => (imperial() ? feet(cm / 100) : `${cm} cm`);

const paced = (mps: number) => mps * (chosen.speeds === "m/s" ? 1 : chosen.speeds === "km/h" ? 3.6 : 3600 / 1609.344);
const quick = (v: number) => v.toFixed(chosen.speeds === "m/s" || Math.abs(v) < 10 ? 1 : 0);

/** A speed in metres a second. */
export const pace = (mps: number) => `${quick(paced(mps))} ${chosen.speeds}`;
export const paces = (low: number, high: number, between = "–") => `${quick(paced(low))}${between}${quick(paced(high))} ${chosen.speeds}`;

/** How hard someone speeds up, in metres a second each second. */
export const push = (v: number) => (imperial() ? `${(v / FOOT).toFixed(0)} ft/s²` : `${v.toFixed(1)} m/s²`);

/** What a graph's axis is in: what a value kept in metres and seconds is multiplied by, and the unit. */
export const axisOf = (of: "speed" | "push" | "height"): [number, string] =>
  of === "speed" ? [paced(1), chosen.speeds]
    : of === "push" ? (imperial() ? [1 / FOOT, "ft/s²"] : [1, "m/s²"])
    : imperial() ? [1 / INCH, "in"] : [100, "cm"];

/** Rough distances written as words. The longer come first, as some hold others. */
const WORDS: [RegExp, string][] = [
  [/\bhalf a metre to a metre\b/g, "two to three feet"],
  [/\ba third of a metre\b/g, "a foot"],
  [/\bhalf a metre\b/g, "a foot and a half"],
  [/\btwo metres\b/g, "six feet"],
  [/\bsix metres\b/g, "twenty feet"],
  [/\ba metre\b/g, "three feet"],
  [/\bmetres out\b/g, "several feet out"],
  [/\ba few centimetres\b/g, "an inch or two"],
];

const MEASURED = /(?<![\w.])(\d+(?:\.\d+)?)(?:( to |[-–])(\d+(?:\.\d+)?))? (m\/s²|m\/s|cm|m)(?![\w/])/g;

/** Words from the analyser, which writes in metres, with the measures in them as chosen. */
export function said(text: string) {
  const out = text.replace(MEASURED, (whole, a: string, between: string | undefined, b: string | undefined, unit: string) => {
    const [low, high] = [Number(a), Number(b)];
    if (unit === "m/s²") return !imperial() ? whole : b ? `${(low / FOOT).toFixed(0)}${between}${push(high)}` : push(low);
    if (unit === "m/s") return chosen.speeds === "m/s" ? whole : b ? paces(low, high, between) : pace(low);
    if (!imperial()) return whole;
    if (unit === "cm") return `${short((low / 100) / INCH)}${b ? `${between}${short((high / 100) / INCH)}` : ""}″`;
    const digits = (b ?? a).split(".")[1]?.length ?? 0;
    return b ? distances(low, high, digits, between) : distance(low, digits);
  });
  return imperial() ? WORDS.reduce((t, [from, to]) => t.replace(from, to), out) : out;
}

/** A height as someone would type it: 178, 1.78 m, 5'10", 5 ft 10 in or 70 in. In centimetres, or nothing if it can't be one. */
export function centimetres(text: string): number | null {
  const t = text.trim().toLowerCase().replace(",", ".");
  const parts = t.match(/^(\d)\s*(?:'|′|’|ft\.?|feet|-|\s)\s*(\d{1,2}(?:\.\d+)?)?\s*(?:"|″|”|''|in\.?|inches)?$/);
  const plain = t.match(/^(\d+(?:\.\d+)?)\s*("|″|”|in\.?|inches|cm|m)?$/);
  let cm = NaN;
  if (parts && Number(parts[2] ?? 0) < 12) cm = (Number(parts[1]) * 12 + Number(parts[2] ?? 0)) * 2.54;
  else if (plain) {
    const n = Number(plain[1]);
    const unit = plain[2] ?? (n < 4 ? "m" : imperial() && n < 100 ? "in" : "cm");
    cm = unit === "m" ? n * 100 : unit === "cm" ? n : n * 2.54;
  }
  return cm >= 80 && cm <= 380 ? Math.round(cm) : null;
}

const two = (n: number) => String(n).padStart(2, "0");
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

function dated(at: Date, how = chosen.dates) {
  const [y, m, d] = [at.getFullYear(), at.getMonth() + 1, at.getDate()];
  switch (how) {
    case "auto": return at.toLocaleDateString(undefined, { dateStyle: "medium" });
    case "d mon y": return `${d} ${MONTHS[m - 1]} ${y}`;
    case "mon d y": return `${MONTHS[m - 1]} ${d}, ${y}`;
    case "d/m/y": return `${two(d)}/${two(m)}/${y}`;
    case "m/d/y": return `${two(m)}/${two(d)}/${y}`;
    case "y-m-d": return `${y}-${two(m)}-${two(d)}`;
  }
}

function timed(at: Date, how = chosen.times) {
  if (how === "auto") return at.toLocaleTimeString(undefined, { timeStyle: "short" });
  const [h, m] = [at.getHours(), two(at.getMinutes())];
  return how === "24" ? `${two(h)}:${m}` : `${h % 12 || 12}:${m} ${h < 12 ? "AM" : "PM"}`;
}

/** A match's date, saved as YYYY-MM-DD. Anything else is shown as it was written. */
export function date(written: string) {
  const [, y, m, d] = written.trim().match(/^(\d{4})-(\d{2})-(\d{2})$/) ?? [];
  if (!y) return written;
  const at = new Date(Number(y), Number(m) - 1, Number(d));
  return at.getMonth() === Number(m) - 1 ? dated(at) : written;
}

/** A day and time, from ms since 1970. */
export const moment = (ms: number) => `${dated(new Date(ms))}, ${timed(new Date(ms))}`;

/** What each choice looks like, for Settings. */
export const dateLike = (how: Formats["dates"], at: Date) => dated(at, how);
export const timeLike = (how: Formats["times"], at: Date) => timed(at, how);
