/** Where the library is, the theme, units and formats, backups, and the models in it. */
import { open as choose } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import type { Status } from "./bindings/Status";
import { Models } from "./Models";
import { applyTheme, readTheme, THEMES } from "./Shell";
import { dateLike, DATES, type Formats, LENGTHS, setFormats, SPEEDS, timeLike, TIMES, useFormats } from "./units";

/** The day and time the choices of format are shown with. */
const SAMPLE = new Date(2026, 0, 31, 18, 30);

export function Settings({ onChange }: { onChange: () => Promise<void> }) {
  const formats = useFormats();
  const [status, setStatus] = useState<Status | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  /** The backup waiting for a yes before it replaces the library. */
  const [restoring, setRestoring] = useState<string | null>(null);
  const check = useCallback(() => void api.status().then(setStatus, (e) => setSaid(String(e))), []);
  useEffect(check, [check]);

  const backUp = async () => {
    const to = await choose({ directory: true, title: "Folder to put the backup in" });
    if (typeof to === "string") api.backup(to).then((at) => setSaid(`Backed up to ${at}`), (e) => setSaid(String(e)));
  };
  const pickBackup = async () => {
    const from = await choose({ directory: true, title: "The backup folder to restore" });
    if (typeof from === "string") setRestoring(from);
  };
  const chooseNvidia = async (clear = false) => {
    const got = clear ? null : await choose({ directory: true });
    if (!clear && typeof got !== "string") return;
    try {
      await api.setNvidia(got);
      setSaid(null);
    } catch (e) {
      setSaid(String(e));
    }
    check();
  };

  return (
    <main className="page">
      <h1 className="title">Settings</h1>
      {status?.problem && (
        <p role="alert" className="rounded-xl border border-warn p-3 text-warn">Analysis can't run yet. {status.problem}.</p>
      )}
      {said && <p role="status" className="text-sm">{said}</p>}
      {restoring && (
        <div role="alertdialog" aria-label="Restore this backup?" className="flex flex-wrap items-center gap-2 rounded-xl border border-warn p-3 text-sm">
          <span className="mr-auto">Replace the library with {restoring}? The library as it is now is kept in a folder inside it.</span>
          <button className="button" autoFocus onClick={() => setRestoring(null)}>Cancel</button>
          <button
            className="button"
            onClick={() => {
              const from = restoring;
              setRestoring(null);
              api.restore(from).then(
                (kept) => {
                  setSaid(`Restored. The library as it was is in ${kept}`);
                  void onChange();
                },
                (e) => setSaid(String(e)),
              );
            }}
          >
            Yes, restore
          </button>
        </div>
      )}
      {status && (
        <>
          <section className="card flex flex-col gap-3" aria-label="Appearance">
            <h2 className="heading">Appearance</h2>
            <label className="flex flex-wrap items-center gap-3 text-sm">
              <span className="w-28 text-dim">Theme</span>
              <select className="button" aria-label="Theme" defaultValue={readTheme()} onChange={(e) => applyTheme(e.target.value)}>
                {THEMES.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
              </select>
            </label>
          </section>
          <section className="card flex flex-col gap-3" aria-label="Units and formats">
            <h2 className="heading">Units and formats</h2>
            {([
              ["Measurements", "lengths", LENGTHS],
              ["Speeds", "speeds", SPEEDS],
              ["Dates", "dates", DATES.map((d) => [d, `${d === "auto" ? "Automatic, " : ""}${dateLike(d, SAMPLE)}`])],
              ["Times", "times", TIMES.map((t) => [t, `${{ auto: "Automatic, ", 24: "24-hour, ", 12: "12-hour, " }[t]}${timeLike(t, SAMPLE)}`])],
            ] as [string, keyof Formats, readonly (readonly [string, string])[]][]).map(([name, key, choices]) => (
              <label key={key} className="flex flex-wrap items-center gap-3 text-sm">
                <span className="w-28 text-dim">{name}</span>
                <select className="button" value={formats[key]} onChange={(e) => setFormats({ [key]: e.target.value })}>
                  {choices.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
                </select>
              </label>
            ))}
            <p className="text-sm text-dim">Used everywhere in the app. Files you export stay in metres.</p>
          </section>
          <section className="card flex flex-col gap-3 text-sm" aria-label="Library">
            <h2 className="heading">Library</h2>
            <p className="break-all text-dim">{status.library}</p>
            <div className="flex flex-wrap gap-2">
              <button className="button" onClick={() => void backUp()}>Back up…</button>
              <button className="button" onClick={() => void pickBackup()}>Restore…</button>
            </div>
            <p className="text-dim">Everything stays on this computer. There is no account and no usage tracking.</p>
          </section>
          <section className="card grid grid-cols-[7rem_1fr_auto] items-center gap-x-3 gap-y-2 text-sm" aria-label="Analysis">
            <h2 className="heading col-span-3">Analysis</h2>
            <span className="text-dim">Models run on</span>
            <span className="break-all">
              {status.nvidia
                ? `CUDA, with NVIDIA's libraries in ${status.nvidia}`
                : status.device === "directml"
                  ? "DirectML (your graphics card, nothing extra to install)"
                  : "The processor"}
            </span>
            {status.nvidia ? (
              <button className="button" onClick={() => void chooseNvidia(true)}>Stop using CUDA</button>
            ) : (
              <button className="button" onClick={() => void chooseNvidia()}>Use CUDA…</button>
            )}
          </section>
          <Models folder={status.models} library={status.library} />
        </>
      )}
    </main>
  );
}
