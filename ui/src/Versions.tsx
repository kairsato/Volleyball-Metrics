import { type ReactNode, useEffect, useState } from "react";
import { Architecture } from "./Architecture";
import type { StepInfo } from "./bindings/StepInfo";
import type { VersionInfo } from "./bindings/VersionInfo";
import { JsonStructure } from "./JsonStructure";
import { moment } from "./units";

type Props = {
  /** Which video, if the match is in several. */
  of?: string;
  versions: VersionInfo[];
  steps: StepInfo[];
  /** Chooses the version one step is read from, or without a step all of them. */
  choose: (id: string, step?: string) => Promise<unknown>;
  remove: (id: string) => Promise<unknown>;
  /** Turns filling in between sightings on or off for a step. */
  interpolate: (step: string, on: boolean) => Promise<unknown>;
  /** Turns smoothing or predicting of where players are on or off. */
  move: (what: "smooth" | "predict", on: boolean) => Promise<unknown>;
  /** Picks a file and brings it in; says what it found, or nothing if none was picked. */
  importFile: () => Promise<string | null>;
  /** Saves the match as read now to a file; says where, or nothing if none was picked. */
  exportFile: () => Promise<string | null>;
  /** The structure those files follow. */
  structure: () => Promise<string>;
  /** Where the court stands, whether it needs the user, and the screen to check or mark it. */
  court: { says: string; wanted: boolean; open: () => void };
  /** Where the analysis stands, whether it is waiting or running, and how long it last took. */
  analysis: { says: string; busy: boolean; took: string | null };
  /** Analyses the video again from its start. */
  reanalyse: () => Promise<unknown>;
  onClose: () => void;
};

const short = (label: string) => label.replace(".vball-external-2", "");
/** The model that made a file, without the detectors it lists after it. */
const maker = (tool: string | null) => tool?.split("(")[0].trim() || "maker not named";

/** A version in a few words: a file by what made it. */
export const modelName = (v: VersionInfo | undefined) => (!v ? "a deleted version" : v.source === "imported" && v.tool ? maker(v.tool) : short(v.label));
const counted = (n: number) => (n === 1 ? "1 change" : `${n} changes`);

type CustomProps = {
  /** The versions it can be derived from. */
  under: VersionInfo[];
  /** The one it is derived from, or would be. */
  from: string;
  on: boolean;
  /** What choosing it sends. */
  start: string;
  note: string;
};

type ChoicesProps = {
  /** Custom, offered where something can be changed. */
  custom?: CustomProps;
  label: string;
  offered: VersionInfo[];
  chosen: string;
  disabled: boolean;
  /** What a version has to offer here, or nothing if it has none. */
  about: (v: VersionInfo) => string | null;
  pick: (id: string) => void;
  /** Said under one that can't be picked. */
  none?: string;
  /** One under another, in rows shared with the columns beside it. */
  stacked?: boolean;
  /** Shown under the version with this id. */
  under?: Record<string, ReactNode>;
};

/** Every version as a button, the one in use marked. */
function Choices({ label, offered, chosen, disabled, about, pick, stacked, custom, none, under }: ChoicesProps) {
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className={stacked ? "grid grid-rows-subgrid gap-y-1" : "grid min-w-0 flex-1 basis-60 grid-cols-[repeat(auto-fit,minmax(min(13rem,100%),1fr))] gap-1"}
      // A row for each version and one for Custom, filled or not.
      style={stacked ? { gridRow: `span ${offered.length + 1}` } : undefined}
    >
      {offered.map((v) => {
        const on = chosen === v.id;
        const note = about(v);
        const choice = (
          <button
            key={v.id}
            role="radio"
            aria-checked={on}
            disabled={disabled || note === null}
            className={`button min-w-0 flex-col items-start justify-start whitespace-normal text-left ${under?.[v.id] ? "flex-1" : ""} ${on ? "primary" : ""}`}
            onClick={() => !on && pick(v.id)}
          >
            <span className="font-medium [overflow-wrap:anywhere]">
              {on ? "● " : "○ "}
              {short(v.label)}
            </span>
            <span className="text-xs font-normal opacity-80 [overflow-wrap:anywhere]">{note ?? (v.source === "analysed" && none ? none : "has none")}</span>
          </button>
        );
        return under?.[v.id] ? <div key={v.id} className="flex min-w-0 flex-col gap-1">{choice}{under[v.id]}</div> : choice;
      })}
      {custom && (
        <div className="flex min-w-0 flex-col gap-1">
          <button
            role="radio"
            aria-checked={custom.on}
            disabled={disabled}
            className={`button min-w-0 flex-1 flex-col items-start justify-start whitespace-normal text-left ${custom.on ? "primary" : ""}`}
            onClick={() => !custom.on && pick(custom.start)}
          >
            <span className="font-medium">{custom.on ? "● " : "○ "}Custom</span>
            <span className="text-xs font-normal opacity-80 [overflow-wrap:anywhere]">{custom.note}</span>
          </button>
          {custom.on && (
            <label className="flex min-w-0 flex-wrap items-center gap-1 text-xs">
              Derived from
              <select
                className="button min-w-0 flex-1 basis-48"
                aria-label={`${label}: derived from`}
                disabled={disabled}
                value={custom.from}
                onChange={(e) => pick(`manual:${e.target.value}`)}
              >
                {custom.under.map((v) => <option key={v.id} value={v.id}>{modelName(v)}</option>)}
              </select>
            </label>
          )}
        </div>
      )}
    </div>
  );
}

/** The order versions are offered in. */
const ORDER = ["combined", "analysed", "imported"];
const CUSTOM = "manual:";
const baseOf = (choice: string) => choice.replace(CUSTOM, "");
/** What is being asked about while it is analysing again. */
const AGAIN = "reanalyse";

/** What filling in does, for each step that offers it. */
const FILLS: Record<string, string> = {
  ball: "During rallies, fills where the ball is missed, if it was seen before and after within half a second. Drawn dashed.",
  people: "Fills where someone is missed, if they were seen before and after within 2 seconds. Drawn dotted; counts in the replay and distances.",
};

/** How players are shown, beyond where they were seen. Neither changes figures or exports. */
const MOVES = [
  ["smooth", "Smoothing", "Players glide between sightings instead of jumping, in the video, 3D view and map."],
  ["predict", "Predicting", "Shows unseen players where they probably are, faded. A guess: about 0.2 m out after 2 seconds, 1 m after 8."],
] as const;

/** Where each part of a match is read from. */
export function Versions({ of, versions, steps, choose, remove, interpolate, move, importFile, exportFile, structure, court, analysis, reanalyse, onClose }: Props) {
  const [asking, setAsking] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [explaining, setExplaining] = useState(false);
  const [shape, setShape] = useState<string | null>(null);
  /** Whether a popup is open over this one, which Escape closes first. */
  const covered = explaining || shape !== null;
  // Taken before the screen underneath sees them.
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      e.stopPropagation();
      if (e.key === "Escape" && !covered) {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", press, true);
    return () => window.removeEventListener("keydown", press, true);
  }, [onClose, covered]);
  /** Runs something that picks a file, and says how it went. */
  const tell = (work: () => Promise<string | null>) => void work().then((text) => text && setSaid(text), (e) => setSaid(String(e)));
  const pick = (version: string, step?: string) => {
    setReading(true);
    void choose(version, step).finally(() => setReading(false));
  };
  const fill = (step: string, on: boolean) => {
    setReading(true);
    void interpolate(step, on).finally(() => setReading(false));
  };

  const imported = versions.filter((v) => v.source === "imported");
  // Favouring high confidence comes first, then the local flow, then the files.
  const offered = [...versions].sort((a, b) => ORDER.indexOf(a.source) - ORDER.indexOf(b.source));
  const all = versions.find((v) => v.active)?.id ?? "mixed";
  const named = (id: string) => modelName(versions.find((v) => v.id === id));
  // Changes made to the local flow can only be left out if it can be run again.
  const stuck = (s: StepInfo) => !s.plain && !!s.custom.analysed;
  const why = analysis.busy
    ? "can’t be shown without your changes until the analysis is done"
    : "can’t be shown without your changes until the court is confirmed (open it under Court, then Confirm)";
  const again = asking === AGAIN && !analysis.busy;
  // Every step custom on the same version.
  const allCustom = steps.length > 0 && steps.every((s) => s.choice === steps[0].choice && s.choice.startsWith(CUSTOM));
  const allFrom = allCustom ? baseOf(steps[0].choice) : "analysed";
  /** Each version that has changes on it, with how many in each step. */
  const changed = offered
    .map((v) => ({ v, in: steps.flatMap((s) => (s.custom[v.id] ? [`${s.name}: ${counted(s.custom[v.id]!)}`] : [])) }))
    .filter((c) => c.in.length > 0);

  return (
    <>
      <div className="no-print fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-2 sm:p-4" onClick={onClose}>
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Versions"
          className="flex max-h-full w-full max-w-7xl flex-col gap-2 rounded-lg border border-line bg-panel p-3"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="mr-auto text-base font-semibold">Versions of {of ?? "this match"}</h2>
            {reading && <span role="status" className="text-sm text-dim">Reading…</span>}
            <button className="button" onClick={() => tell(importFile)}>Import JSON…</button>
            <button className="button" onClick={() => tell(exportFile)}>Export JSON…</button>
            <button className="button" onClick={() => void structure().then(setShape, (e) => setSaid(String(e)))}>JSON structure</button>
            <button className="button" onClick={() => setExplaining(true)}>How it works</button>
            <button className="button" onClick={onClose}>Close</button>
          </div>

          {said && <pre role="status" className="max-h-40 shrink-0 overflow-auto whitespace-pre-wrap rounded-md border border-line p-2 text-xs">{said}</pre>}

          <div className="flex min-h-0 flex-col gap-2 overflow-y-auto">
            <p className="text-sm text-dim">
              Each column is a step: pick where it is read from, or set every step at once with the top row. When you
              change a rally, a touch, a name or the court, that step turns to Custom, derived from the version it was
              read from. The version itself is left as it was.
            </p>
            <section className="flex shrink-0 flex-wrap items-center gap-2 rounded-md border border-accent p-2">
              <h3 className="font-semibold">Set all steps to</h3>
              <Choices
                label="All steps"
                offered={offered}
                chosen={all}
                disabled={reading}
                about={(v) => {
                  if (v.source === "combined") return "every step by confidence";
                  if (v.source === "imported") return `everything from ${maker(v.tool)}`;
                  return steps.some(stuck) ? null : "every step as worked out here";
                }}
                none={why}
                pick={(version) => pick(version)}
                custom={{ under: offered, from: allFrom, on: allCustom, start: "manual", note: "your changes, on top of what each step reads now" }}
                under={{
                  analysed: analysis.busy ? (
                    <p role="status" className="text-xs">{analysis.says}</p>
                  ) : (
                    <button className="button" aria-expanded={again} onClick={() => setAsking(again ? null : AGAIN)}>Reanalyse</button>
                  ),
                }}
              />
              {again && (
                <div role="group" aria-label="Reanalyse" className="flex basis-full flex-wrap items-center gap-2 border-t border-line pt-2">
                  <p className="min-w-0 flex-1 basis-80 text-sm">
                    Goes through the whole video again and replaces what the local flow found.
                    {analysis.took && ` Finding the players and ball took ${analysis.took} last time.`} Your names,
                    corrections, court and imported files are kept.
                  </p>
                  <button className="button primary" onClick={() => void reanalyse().then(() => setAsking(null), (e) => setSaid(String(e)))}>Really reanalyse</button>
                  <button className="button" onClick={() => setAsking(null)}>Don’t</button>
                </div>
              )}
            </section>

            {/* A column for each step and a row for each version; the columns wrap when there isn't room. */}
            <ul aria-label="Pipeline steps" className="grid shrink-0 grid-cols-[repeat(auto-fit,minmax(min(13rem,100%),1fr))] gap-x-2 gap-y-1">
              {steps.map((s) => (
                <li
                  key={s.id}
                  className="mb-1 grid grid-rows-subgrid gap-y-1 rounded-md border border-line p-2"
                  style={{ gridRow: `span ${offered.length + 3}` }}
                >
                  <h3 className="font-medium">{s.name}</h3>
                  <Choices
                    stacked
                    label={s.name}
                    offered={offered}
                    chosen={s.choice}
                    disabled={reading}
                    about={(v) => {
                      if (v.source === "combined") return s.surest;
                      if (v.source === "analysed") return stuck(s) ? null : s.custom.analysed ? `without your changes. ${s.local}` : s.local;
                      return v.has[s.id] ? `${v.has[s.id]} · ${maker(v.tool)}` : null;
                    }}
                    none={stuck(s) ? why : undefined}
                    pick={(version) => pick(version, s.id)}
                    custom={(() => {
                      const on = s.choice.startsWith(CUSTOM);
                      const from = baseOf(s.choice);
                      const kept = Object.entries(s.custom).map(([under, n]) => `${counted(n!)} on ${named(under)}`);
                      return {
                        under: offered.filter((v) => v.source !== "imported" || v.has[s.id]),
                        from,
                        on,
                        start: `${CUSTOM}${from}`,
                        note: on
                          ? s.custom[from]
                            ? `your ${counted(s.custom[from]!)}`
                            : "no changes yet"
                          : kept.length
                            ? `holds ${kept.join(", ")}`
                            : "your changes, on top of a version",
                      };
                    })()}
                  />
                  {s.id === "court" && (
                    <div className="mt-1 border-t border-line pt-1">
                      <button className={`button w-full ${court.wanted ? "primary" : ""}`} title="Check or override court detection" aria-describedby="court-about" onClick={court.open}>
                        {court.says}
                      </button>
                      <p id="court-about" className="mt-1 text-xs text-dim">Opens the court lines over the video, to check, adjust or mark them.</p>
                    </div>
                  )}
                  {s.interpolate !== null && (
                    <div className="mt-1 border-t border-line pt-1">
                      <label className="flex items-center gap-2 text-sm font-medium">
                        <input type="checkbox" checked={s.interpolate} disabled={reading} onChange={(e) => fill(s.id, e.target.checked)} aria-describedby={`fill-${s.id}`} />
                        Interpolation
                      </label>
                      <p id={`fill-${s.id}`} className="text-xs text-dim">{FILLS[s.id]}</p>
                      {MOVES.map(([what, name, about]) => {
                        const on = s[what];
                        return (
                          on !== null && (
                            <div key={what} className="mt-1">
                              <label className="flex items-center gap-2 text-sm font-medium">
                                <input
                                  type="checkbox"
                                  checked={on}
                                  disabled={reading}
                                  onChange={(e) => {
                                    setReading(true);
                                    void move(what, e.target.checked).finally(() => setReading(false));
                                  }}
                                  aria-describedby={`move-${what}`}
                                />
                                {name}
                              </label>
                              <p id={`move-${what}`} className="text-xs text-dim">{about}</p>
                            </div>
                          )
                        );
                      })}
                    </div>
                  )}
                </li>
              ))}
            </ul>
            <p className="text-xs text-dim">
              Choosing a version for one step takes what it found there; later steps aren’t run again. Actions outside
              the chosen rallies aren’t shown.
            </p>

            {changed.length > 0 && (
              <>
                <h3 className="text-sm font-semibold">Your changes</h3>
                <ul className="flex flex-col gap-1">
                  {changed.map(({ v, in: steps }) => (
                    <li key={v.id} className="flex flex-wrap items-start gap-2 rounded-md border border-line p-2">
                      <div className="min-w-0 flex-1 basis-60">
                        <p className="font-medium [overflow-wrap:anywhere]">On {modelName(v)}</p>
                        <p className="text-xs text-dim">{steps.join(" · ")}</p>
                        {v.source === "analysed" && (
                          <p className="text-xs text-dim">Kept with the local analysis. Take one back with Undo or under Teams beside the video.</p>
                        )}
                      </div>
                      {v.source !== "analysed" &&
                        (asking === `${CUSTOM}${v.id}` ? (
                          <button className="button" onClick={() => void remove(`${CUSTOM}${v.id}`).then(() => setAsking(null), (e) => setSaid(String(e)))}>
                            Really discard
                          </button>
                        ) : (
                          <button className="button" aria-label={`Discard your changes on ${modelName(v)}`} onClick={() => setAsking(`${CUSTOM}${v.id}`)}>
                            Discard
                          </button>
                        ))}
                    </li>
                  ))}
                </ul>
              </>
            )}

            {imported.length > 0 && (
              <>
                <h3 className="text-sm font-semibold">Imported files</h3>
                <ul className="flex flex-col gap-1">
                  {imported.map((v) => (
                    <li key={v.id} className="flex flex-wrap items-start gap-2 rounded-md border border-line p-2">
                      <div className="min-w-0 flex-1 basis-60">
                        <p className="font-medium [overflow-wrap:anywhere]">
                          {v.label}
                          <span className="ml-2 text-xs font-normal text-dim">imported {moment(v.added_ms)}</span>
                        </p>
                        {v.tool && <p className="text-xs [overflow-wrap:anywhere]">Made with {v.tool}</p>}
                        <p className="text-xs text-dim">{v.summary}</p>
                      </div>
                      {asking === v.id ? (
                        <button
                          className="button"
                          onClick={() => void remove(v.id).then(() => setAsking(null), (e) => setSaid(String(e)))}
                        >
                          Really delete
                        </button>
                      ) : (
                        <button className="button" aria-label={`Delete ${v.label}`} onClick={() => setAsking(v.id)}>Delete</button>
                      )}
                    </li>
                  ))}
                </ul>
              </>
            )}
          </div>
        </div>
      </div>
      {explaining && <Architecture onClose={() => setExplaining(false)} />}
      {shape !== null && <JsonStructure text={shape} onClose={() => setShape(null)} />}
    </>
  );
}
