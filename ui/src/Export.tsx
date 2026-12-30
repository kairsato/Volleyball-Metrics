import { open as choosePath, save as chooseFile } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api } from "./api";
import type { Export as Made } from "./bindings/Export";
import type { ExportOptions } from "./bindings/ExportOptions";
import type { Shot } from "./bindings/Shot";
import { clock } from "./format";
import { Icon } from "./icons";
import { length, widened } from "./shots";

/** Something that can be exported. */
export type Choice = { key: string; name: string; shots: Shot[]; group: "This match" | "Playlists"; /** One stretch, with nothing to widen. */ whole?: boolean };

type Settings = ExportOptions & { /** Seconds added to each moment. */ before: number; after: number; /** Moments that run into each other are made one. */ join: boolean };
const DEFAULTS: Settings = {
  shape: "whole", height: 1080, fps: null, quality: "standard", sound: true, names: true, score: true, ball: true, titles: true, blur: false, separate: false,
  before: 0, after: 0, join: true,
};

function remembered(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem("export") ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

const SHAPES: [ExportOptions["shape"], string, string][] = [
  ["whole", "As filmed", "The whole picture"],
  ["square", "Square", "1:1, following the ball"],
  ["tall", "Tall", "9:16 for phones, following the ball"],
];
const DRAWN: ["score" | "names" | "ball" | "titles", string, string][] = [
  ["score", "Score", "The teams and the score, at the top"],
  ["names", "Names", "Over each player who has been named"],
  ["ball", "Ball", "A dot and its trail"],
  ["titles", "Titles", "What each moment is, as it starts"],
];

/** A name a file can have. */
const plain = (name: string) => name.replace(/[<>:"/\\|?*]+/g, " ").replace(/\s+/g, " ").trim() || "Export";

/** Chooses what to make a video of and how, and shows how it is getting on. */
export function Export({ match, choices, chosen, choose, onError }: {
  /** What the open video is called. */
  match: string;
  choices: Choice[];
  chosen: string;
  choose: (key: string) => void;
  onError: (e: unknown) => void;
}) {
  const [settings, setSettings] = useState(remembered);
  const [made, setMade] = useState<Made | null>(null);
  const set = (change: Partial<Settings>) => {
    const now = { ...settings, ...change };
    setSettings(now);
    try {
      localStorage.setItem("export", JSON.stringify(now));
    } catch {
      // Remembering them is a convenience only.
    }
  };

  // It carries on whatever else is on screen, so how it is going is asked for.
  const running = made?.running ?? false;
  useEffect(() => {
    const look = () => api.exportState().then(setMade, onError);
    void look();
    if (!running) return;
    const timer = setInterval(look, 500);
    return () => clearInterval(timer);
  }, [running]);

  const what = choices.find((c) => c.key === chosen) ?? choices[0];
  const shots = what.whole ? what.shots : widened(what.shots, settings.before * 1000, settings.after * 1000, settings.join);
  const separate = settings.separate && !what.whole;

  const start = async () => {
    const title = plain(what.group === "Playlists" ? what.name : `${match} ${what.name}`);
    const to = separate
      ? await choosePath({ title: "Choose where to put the folder of videos", directory: true })
      : await chooseFile({ title: "Save the video", defaultPath: `${title}.mp4`, filters: [{ name: "Video", extensions: ["mp4"] }] });
    if (typeof to !== "string") return;
    const { before, after, join, ...options } = settings;
    setMade(await api.startExport(title, shots, to, { ...options, separate }));
  };

  const seconds = (key: "before" | "after", label: string) => (
    <label className="flex items-center gap-1.5">
      <input
        type="number" min={0} max={10} step={0.5} className="w-16 text-sm" aria-label={`Seconds added ${key}`}
        value={settings[key]}
        onChange={(e) => set({ [key]: Math.min(10, Math.max(0, Number(e.target.value) || 0)) })}
      />
      s {label}
    </label>
  );
  const tick = (key: "score" | "names" | "ball" | "titles" | "sound" | "blur" | "separate" | "join", label: string, title: string) => (
    <label key={key} className="flex items-center gap-1.5" title={title}>
      <input type="checkbox" checked={settings[key]} onChange={(e) => set({ [key]: e.target.checked })} />
      {label}
    </label>
  );
  const picker = "picker w-full min-w-0";
  return (
    <aside className="side-body overflow-y-auto text-sm" aria-label="Export">
      <label className="flex flex-col gap-1">
        <span className="font-semibold">What</span>
        <select className={picker} aria-label="What to export" value={what.key} onChange={(e) => choose(e.target.value)}>
          {(["This match", "Playlists"] as const).map((group) => (
            <optgroup key={group} label={group}>
              {choices.filter((c) => c.group === group).map((c) => (
                <option key={c.key} value={c.key} disabled={!c.shots.length}>{c.name}{c.whole ? "" : ` (${c.shots.length})`}</option>
              ))}
            </optgroup>
          ))}
        </select>
      </label>

      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 font-semibold">Shape</legend>
        <div className="flex gap-1.5" role="group" aria-label="Shape">
          {SHAPES.map(([shape, name, title]) => (
            <button key={shape} className="filter flex-1 whitespace-nowrap px-1" title={title} aria-pressed={settings.shape === shape} onClick={() => set({ shape })}>{name}</button>
          ))}
        </div>
      </fieldset>

      <div className="grid grid-cols-3 gap-2">
        <label className="flex min-w-0 flex-col gap-1">
          <span className="font-semibold">Size</span>
          <select className={picker} aria-label="Size" title="Never made larger than it was filmed" value={settings.height ?? 0} onChange={(e) => set({ height: Number(e.target.value) || null })}>
            <option value={0}>As filmed</option>
            {[1080, 720, 480].map((h) => <option key={h} value={h}>{h}p</option>)}
          </select>
        </label>
        <label className="flex min-w-0 flex-col gap-1">
          <span className="font-semibold">Frames</span>
          <select className={picker} aria-label="Frames a second" title="Frames a second" value={settings.fps ?? 0} onChange={(e) => set({ fps: Number(e.target.value) || null })}>
            <option value={0}>As filmed</option>
            <option value={30}>30</option>
          </select>
        </label>
        <label className="flex min-w-0 flex-col gap-1">
          <span className="font-semibold">Quality</span>
          <select className={picker} aria-label="Quality" title="Higher quality makes a larger file" value={settings.quality} onChange={(e) => set({ quality: e.target.value as Settings["quality"] })}>
            <option value="high">High</option>
            <option value="standard">Standard</option>
            <option value="small">Small file</option>
          </select>
        </label>
      </div>

      <fieldset>
        <legend className="mb-1 font-semibold">Show on the video</legend>
        <div className="grid grid-cols-2 gap-1">{DRAWN.map(([key, label, title]) => tick(key, label, title))}</div>
      </fieldset>

      {!what.whole && (
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1 font-semibold">Moments</legend>
          <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
            <span className="text-dim">Add</span>
            {seconds("before", "before")}
            {seconds("after", "after")}
          </div>
          {tick("join", "Join those that overlap", "So that the same play isn’t shown twice")}
          {tick("separate", "A separate file for each", "In a new folder, instead of one video")}
        </fieldset>
      )}

      <fieldset className="flex flex-col gap-1.5">
        <legend className="mb-1 font-semibold">Also</legend>
        {tick("sound", "Sound", "The sound of the recording")}
        {tick("blur", "Blur faces", "Everyone’s. A team marked under 18 always has its faces blurred")}
      </fieldset>

      <div className="sticky -bottom-3 z-10 -mb-3 mt-auto flex flex-col gap-2 border-t border-line bg-panel py-3">
        <p className="text-xs text-dim" role="status">
          {what.whole ? "" : `${shots.length === 1 ? "1 moment" : `${shots.length} moments`} · `}{clock(length(shots))}{separate ? ", a file each" : ""}
        </p>
        <button className="button primary" disabled={running || !shots.length} onClick={() => void start().catch(onError)}>
          <Icon name="export" size={15} />{running ? "Exporting…" : "Export…"}
        </button>
        {made && (
          <div className="flex flex-col gap-1.5 rounded-xl border border-line bg-panel-2/50 p-2.5" aria-label="How the export is going" role="group">
            {running && (
              <>
                <div className="flex items-center gap-2">
                  <span className="min-w-0 flex-1 truncate">{made.title}</span>
                  <span>{Math.floor(made.done * 100)}%</span>
                  <button className="button px-2 text-xs" onClick={() => void api.stopExport().catch(onError)}>Stop</button>
                </div>
                <progress className="w-full" value={made.done} max={1} aria-label="Progress" />
                <p className="text-xs text-dim">You can carry on using the app. Closing it stops the export.</p>
              </>
            )}
            {!running && (
              <p role="status" className={`break-words ${made.error ? "text-bad" : ""}`}>
                {made.error ? `Couldn’t export ${made.title}: ${made.error}` : made.stopped ? `Stopped. ${made.title} wasn’t saved.` : `Saved to ${made.file}`}
              </p>
            )}
            {!running && made.blurred && <p className="text-xs text-dim">Faces are blurred where a person was found. Watch it before you share it: someone can be missed.</p>}
          </div>
        )}
      </div>
    </aside>
  );
}
