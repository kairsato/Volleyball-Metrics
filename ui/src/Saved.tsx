import { useState } from "react";
import type { Clip } from "./bindings/Clip";
import type { Mark } from "./bindings/Mark";
import { clock } from "./format";

type Props = {
  marks: Mark[];
  /** The mark being drawn on, if any. */
  drawing: number | null;
  show: (ms: number, until?: number) => void;
  change: (mark: number, change: Partial<Mark>) => void;
  remove: (id: number) => void;
  draw: (m: Mark | null) => void;
  save: (title: string, clips: Clip[]) => void;
};

const field = "w-full min-w-0 text-sm";

/** The moments kept from this match: comments, playlists, drawings. */
export function Saved({ marks, drawing, show, change, remove, draw, save }: Props) {
  const [list, setList] = useState<string | null>(null);
  const lists = [...new Set(marks.map((m) => m.playlist).filter(Boolean))].sort();
  const shown = marks.filter((m) => list === null || m.playlist === list);
  return (
    <aside className="flex w-[clamp(15rem,28vw,20rem)] shrink-0 flex-col gap-2 overflow-y-auto pr-1" aria-label="Kept moments">
      <div className="flex items-center gap-2 text-sm">
        <select className="button min-w-0 flex-1" aria-label="Playlist" value={list ?? "*"} onChange={(e) => setList(e.target.value === "*" ? null : e.target.value)}>
          <option value="*">everything kept ({marks.length})</option>
          {lists.map((l) => <option key={l} value={l}>{l}</option>)}
        </select>
        <button className="button" disabled={!shown.length} onClick={() => save(list ?? "highlights", shown.map((m) => ({ video: m.video, from_ms: m.from_ms, to_ms: m.to_ms })))}>
          Save video…
        </button>
      </div>
      {marks.length === 0 && <p className="text-sm text-dim">Nothing kept yet. Press K to keep the rally or moment on screen.</p>}
      <ul className="flex flex-col gap-2">
        {shown.map((m) => (
          <li key={m.id} className="card text-sm" data-mark={m.id}>
            <div className="mb-1 flex items-center gap-2">
              <button className="link mr-auto" onClick={() => show(m.from_ms, m.to_ms)}>
                {clock(m.from_ms / 1000)} to {clock(m.to_ms / 1000)}
              </button>
              <button className="button" aria-pressed={m.star} aria-label={m.star ? "Unstar" : "Star"} onClick={() => change(m.id, { star: !m.star })}>
                {m.star ? "★" : "☆"}
              </button>
              <button className="button" aria-label="Forget this moment" onClick={() => remove(m.id)}>×</button>
            </div>
            <textarea className={field} rows={2} aria-label="Comment" placeholder="Comment" defaultValue={m.comment} onBlur={(e) => e.target.value !== m.comment && change(m.id, { comment: e.target.value })} />
            <div className="mt-1 flex gap-1">
              <input className={field} aria-label="Playlist name" placeholder="Playlist" list="playlists" defaultValue={m.playlist} onBlur={(e) => e.target.value !== m.playlist && change(m.id, { playlist: e.target.value })} />
              <button
                className={`button ${drawing === m.id ? "primary" : ""}`}
                aria-pressed={drawing === m.id}
                onClick={() => {
                  if (drawing !== m.id) show(m.from_ms);
                  draw(drawing === m.id ? null : m);
                }}
              >
                Draw
              </button>
              {m.drawing && <button className="button" onClick={() => change(m.id, { drawing: "" })}>Erase</button>}
            </div>
          </li>
        ))}
      </ul>
      <datalist id="playlists">{lists.map((l) => <option key={l} value={l} />)}</datalist>
    </aside>
  );
}

export const keep = (video: number, from_ms: number, to_ms: number): Mark => ({
  id: 0, video, from_ms: Math.max(0, Math.round(from_ms)), to_ms: Math.round(to_ms), playlist: "", comment: "", star: true, drawing: "",
});
