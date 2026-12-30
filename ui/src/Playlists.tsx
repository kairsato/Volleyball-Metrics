import { useEffect, useState } from "react";
import { api } from "./api";
import type { Playlist } from "./bindings/Playlist";
import type { PlaylistItem } from "./bindings/PlaylistItem";
import type { Shot } from "./bindings/Shot";
import { clock } from "./format";
import { Icon } from "./icons";
import { length } from "./shots";

const counted = (n: number) => (n === 1 ? "1 moment" : `${n} moments`);

/** A box and a button for making a playlist. Returns from `make` once it is made. */
function NewPlaylist({ make, first = false }: { make: (name: string) => Promise<unknown>; first?: boolean }) {
  const [name, setName] = useState("");
  return (
    <form
      className="flex items-center gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        if (name.trim()) void make(name.trim()).then((made) => made !== false && setName(""));
      }}
    >
      <input autoFocus={first} className="min-w-0 flex-1 text-sm" aria-label="Name of the new playlist" placeholder="New playlist" value={name} onChange={(e) => setName(e.target.value)} />
      <button className="button text-sm" disabled={!name.trim()}><Icon name="plus" size={14} />Create</button>
    </form>
  );
}

type Props = {
  /** The video that is open. */
  video: number;
  lists: Playlist[];
  /** The playlist being looked at. */
  open: number | null;
  setOpen: (id: number | null) => void;
  /** The moment being watched, if it is one of a playlist's. */
  watching: { list: number; at: number } | null;
  play: (list: Playlist, at: number) => void;
  exportList: (list: Playlist) => void;
  /** Reads the playlists again. */
  onChanged: () => Promise<unknown>;
  onError: (e: unknown) => void;
};

/** Every playlist, whichever videos its moments are from. */
export function Playlists({ video, lists, open, setOpen, watching, play, exportList, onChanged, onError }: Props) {
  const list = lists.find((l) => l.id === open);
  const make = (name: string) => api.addPlaylist(name).then((id) => onChanged().then(() => setOpen(id)), (e) => (onError(e), false));
  if (list) return <One key={list.id} {...{ video, list, watching, play, exportList, onChanged, onError }} back={() => setOpen(null)} />;
  return (
    <aside className="side-body" aria-label="Playlists">
      <NewPlaylist make={make} />
      {lists.length === 0 && (
        <p className="px-3 py-6 text-center text-sm text-dim">
          No playlists yet. Create one here, then add to it with the + beside any rally or action, or press <kbd>K</kbd> for what is on screen.
        </p>
      )}
      <ul className="rows" aria-label="All playlists">
        {lists.map((l) => (
          <li key={l.id} className="row flex items-center gap-1 pr-1.5" data-playlist={l.name}>
            <button className="row-main pl-2.5" onClick={() => setOpen(l.id)}>
              <span className="block truncate" style={{ fontWeight: 500 }}>{l.name}</span>
              <span className="block text-xs text-dim">{counted(l.items.length)}{l.items.length > 0 && ` · ${clock(length(l.items))}`}</span>
            </button>
            <button className="tool small" disabled={!l.items.length} aria-label={`Play ${l.name}`} title="Play it all" onClick={() => play(l, 0)}><Icon name="play" size={15} /></button>
            <button className="tool small" disabled={!l.items.length} aria-label={`Export ${l.name}`} title="Export it as a video" onClick={() => exportList(l)}><Icon name="export" size={15} /></button>
          </li>
        ))}
      </ul>
    </aside>
  );
}

type OneProps = Pick<Props, "video" | "watching" | "play" | "exportList" | "onChanged" | "onError"> & { list: Playlist; back: () => void };

function One({ video, list, watching, play, exportList, onChanged, onError, back }: OneProps) {
  const [name, setName] = useState(list.name);
  const [removing, setRemoving] = useState(false);
  useEffect(() => setName(list.name), [list.name]);
  const then = (done: Promise<unknown>) => void done.then(onChanged, (e) => {
    setName(list.name);
    onError(e);
  });
  const rename = () => {
    if (!name.trim()) setName(list.name);
    else if (name.trim() !== list.name) then(api.renamePlaylist(list.id, name.trim()));
  };
  const move = (at: number, by: number) => {
    const ids = list.items.map((i) => i.id);
    [ids[at], ids[at + by]] = [ids[at + by], ids[at]];
    then(api.orderPlaylist(list.id, ids));
  };
  const what = (i: PlaylistItem) => i.title || i.note || "Moment";
  return (
    <aside className="side-body" aria-label="Playlist">
      <div className="flex items-center gap-1.5">
        <button className="tool small" aria-label="All playlists" title="All playlists" onClick={back}><Icon name="back" size={15} /></button>
        <input
          className="min-w-0 flex-1 text-sm font-semibold"
          aria-label="Name of the playlist"
          value={name}
          onChange={(e) => setName(e.target.value)}
          onBlur={rename}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        />
        <button className="tool small" aria-label="Delete this playlist" title="Delete this playlist" onClick={() => setRemoving(true)}><Icon name="trash" size={15} /></button>
      </div>
      {removing && (
        <div className="notice flex flex-wrap items-center gap-2" role="alertdialog" aria-label="Delete the playlist?">
          <span className="mr-auto">Delete “{list.name}”? The videos stay.</span>
          <button className="button text-sm" onClick={() => setRemoving(false)}>Keep</button>
          <button className="button text-sm" autoFocus onClick={() => api.removePlaylist(list.id).then(() => (back(), onChanged()), onError)}>Delete</button>
        </div>
      )}
      <div className="flex items-center gap-2 text-sm">
        <button className="button primary flex-1" disabled={!list.items.length} onClick={() => play(list, 0)}><Icon name="play" size={14} />Play all</button>
        <button className="button flex-1" disabled={!list.items.length} onClick={() => exportList(list)}><Icon name="export" size={14} />Export</button>
      </div>
      <p className="text-xs text-dim" role="status">{counted(list.items.length)}{list.items.length > 0 && ` · ${clock(length(list.items))}`}</p>
      {list.items.length === 0 && <p className="px-3 py-4 text-center text-sm text-dim">Nothing in it yet. Press + beside a rally or action to add it.</p>}
      <ol className="rows" aria-label="Moments in this playlist">
        {list.items.map((i, at) => (
          <li key={i.id} className="row flex items-center pr-1" data-item={i.id} aria-current={watching?.list === list.id && watching.at === at}>
            <button className="row-main pl-2.5" onClick={() => play(list, at)} aria-label={`Play ${what(i)} at ${clock(i.from_ms / 1000)}`}>
              <span className="block truncate" style={{ fontWeight: 500 }}>{what(i)}</span>
              <span className="block truncate text-xs text-dim">
                {clock(i.from_ms / 1000)} · {Math.round((i.to_ms - i.from_ms) / 1000)} s{i.video !== video && ` · ${i.video_name}`}
              </span>
              {i.note && i.title && <span className="block text-xs text-dim">{i.note}</span>}
            </button>
            <button className="tool small px-1" disabled={at === 0} aria-label={`Move ${what(i)} up`} title="Move up" onClick={() => move(at, -1)}><span className="rotate-180"><Icon name="down" size={14} /></span></button>
            <button className="tool small px-1" disabled={at === list.items.length - 1} aria-label={`Move ${what(i)} down`} title="Move down" onClick={() => move(at, 1)}><Icon name="down" size={14} /></button>
            <button className="tool small px-1" aria-label={`Take ${what(i)} out`} title="Take it out of the playlist" onClick={() => then(api.removePlaylistItem(i.id))}><Icon name="close" size={14} /></button>
          </li>
        ))}
      </ol>
    </aside>
  );
}

/** Moments on their way to a playlist, and the button they were sent from. */
export type Adding = { what: string; shots: Shot[]; from?: DOMRect };

const [WIDE, HIGH] = [288, 340];

/** Asks which playlist to put moments in, beside the button that was pressed. */
export function AddToPlaylist({ adding, lists, onAdded, onClose, onError }: {
  adding: Adding;
  lists: Playlist[];
  onAdded: (said: string) => void;
  onClose: () => void;
  onError: (e: unknown) => void;
}) {
  const { shots, from } = adding;
  const add = (id: number, name: string) =>
    api.addToPlaylist(id, shots).then((n) => {
      onAdded(n === shots.length ? `Added to “${name}”` : n === 0 ? `Already in “${name}”` : `Added ${n} to “${name}”. ${shots.length - n} ${shots.length - n === 1 ? "was" : "were"} in it already.`);
    }, onError);
  const make = (name: string) => api.addPlaylist(name).then((id) => add(id, name), (e) => (onError(e), false));
  const place = from
    ? { left: Math.max(8, Math.min(from.right, window.innerWidth - 8) - WIDE), top: Math.max(8, Math.min(from.bottom + 4, window.innerHeight - HIGH - 8)) }
    : { left: (window.innerWidth - WIDE) / 2, top: (window.innerHeight - HIGH) / 2 };
  return (
    <div className="fixed inset-0 z-40" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="absolute flex flex-col gap-2 rounded-2xl border border-line-2 bg-panel p-3 shadow-2xl" style={{ width: WIDE, maxHeight: HIGH, ...place }} role="dialog" aria-label="Add to a playlist">
        <div className="flex items-start gap-2">
          <p className="min-w-0 flex-1 text-sm">Add <strong>{adding.what}</strong> to</p>
          <button className="tool small" aria-label="Close" onClick={onClose}><Icon name="close" size={14} /></button>
        </div>
        {lists.length > 0 && (
          <ul className="flex min-h-0 flex-col overflow-y-auto" aria-label="Playlists to add to">
            {lists.map((l) => (
              <li key={l.id} className="row">
                <button className="flex w-full cursor-pointer items-center gap-2 px-2 py-1.5 text-left" onClick={() => void add(l.id, l.name)}>
                  <Icon name="playlist" size={15} />
                  <span className="min-w-0 flex-1 truncate font-medium">{l.name}</span>
                  <span className="text-xs text-dim">{l.items.length}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
        <NewPlaylist make={make} first />
      </div>
    </div>
  );
}
