import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as choose } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState } from "react";
import { type Action, api } from "./api";
import type { Entry } from "./bindings/Entry";
import type { Line } from "./bindings/Line";
import type { Status } from "./bindings/Status";
import { GroupCard } from "./GroupCard";
import { matchesOf } from "./group";
import { Icon } from "./icons";
import { namedTeams, Preview } from "./Preview";
import { date } from "./units";

type Props = {
  videos: Entry[] | null;
  error: string | null;
  onOpen: (id: number) => void;
  onChange: () => Promise<void>;
  /** Opens the order of some videos, to make them one match. */
  onArrange: (ids: number[]) => void;
};

export function Library({ videos, error, onOpen, onChange, onArrange }: Props) {
  const [lines, setLines] = useState<Line[]>([]);
  const [search, setSearch] = useState("");
  const [said, setSaid] = useState<string | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [refused, setRefused] = useState<string[]>([]);
  const [dropping, setDropping] = useState(false);
  const [adding, setAdding] = useState(false);
  /** The videos picked to be one match, while they are being picked. */
  const [picked, setPicked] = useState<number[] | null>(null);

  useEffect(() => void api.status().then(setStatus), []);
  // The list is polled every half second. Only reload names when its membership or its groups change.
  const ids = videos?.map((e) => `${e.video.id}${e.group ? `/${e.group.id}.${e.group.place}${e.group.turned}` : ""}`).join(",");
  useEffect(() => {
    if (!ids) return;
    let live = true;
    void api.matchLines().then(
      (found) => live && setLines(found),
      (e) => live && setSaid(String(e)),
    );
    return () => { live = false; };
  }, [ids]);

  const add = useCallback(
    async (paths: string[]) => {
      setAdding(true);
      try {
        const results = await api.add(paths);
        setRefused(results.filter((r) => r.error).map((r) => `${r.path}: ${r.error}`));
      } catch (e) {
        setRefused([String(e)]);
      }
      setAdding(false);
      await onChange();
    },
    [onChange],
  );

  useEffect(() => {
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      setDropping(payload.type === "enter" || payload.type === "over");
      if (payload.type === "drop") void add(payload.paths);
    });
    return () => void listening.then((stop) => stop());
  }, [add]);

  const pick = async (directory: boolean) => {
    const got = await choose({
      multiple: !directory,
      directory,
      filters: directory ? undefined : [{ name: "Video", extensions: ["mp4", "mov", "mkv", "m4v", "avi", "webm"] }],
    });
    if (got) await add(Array.isArray(got) ? got : [got]);
  };

  const act = async (id: number, action: Action) => {
    try {
      await api.control(id, action);
      await onChange();
    } catch (e) {
      setSaid(String(e));
    }
  };

  const saveResult = async (id: number, winner: number | null) => {
    await api.setMatchWinner(id, winner);
    setLines((prev) => prev.map((l) => l.info.video === id ? { ...l, winner } : l));
  };

  const line = new Map(lines.map((l) => [l.info.video, l]));
  const query = search.trim().toLowerCase();
  const matches = videos && matchesOf(videos);
  const shown = matches?.filter((parts) => {
    const l = line.get(parts[0].video.id);
    const details = l ? [namedTeams(l).filter(Boolean).join(" vs "), l.info.date, date(l.info.date), l.info.season, l.info.practice ? "practice" : ""] : [];
    return [...parts.map((e) => e.video.name), ...details].join(" ").toLowerCase().includes(query);
  });
  /** Another video of the same length and size: most likely the same recording twice. */
  const twin = (e: Entry) =>
    videos?.find((o) => o.video.id < e.video.id && Math.abs(o.video.duration_s - e.video.duration_s) < 0.05 && o.video.width === e.video.width && o.video.fps === e.video.fps);

  useEffect(() => {
    if (!picked) return;
    const press = (e: KeyboardEvent) => e.key === "Escape" && setPicked(null);
    window.addEventListener("keydown", press);
    return () => window.removeEventListener("keydown", press);
  }, [!picked]);
  const pickOf = (parts: Entry[]) => {
    if (!picked) return undefined;
    const mine = parts.map((e) => e.video.id);
    const on = mine.every((id) => picked.includes(id));
    return { on, toggle: () => setPicked(on ? picked.filter((id) => !mine.includes(id)) : [...new Set([...picked, ...mine])]) };
  };
  const arrange = (chosen: number[]) => {
    setPicked(null);
    onArrange(chosen);
  };

  return (
    <main className={`page ${dropping ? "outline-2 -outline-offset-4 outline-dashed outline-accent" : ""}`}>
      <header className="flex flex-wrap items-center gap-2">
        <h1 className="title mr-auto">Matches</h1>
        {((videos?.length ?? 0) > 3 || search) && (
          <label className="relative mr-1 flex items-center text-dim">
            <span className="pointer-events-none absolute left-2.5"><Icon name="search" size={16} /></span>
            <input type="search" className="w-56 pl-8" aria-label="Search the matches" placeholder="Search matches" value={search} onChange={(e) => setSearch(e.target.value)} />
          </label>
        )}
        {(matches?.length ?? 0) > 1 && !picked && (
          <button className="button" title="Make one match of several videos: they play as one, with one score and one set of statistics" onClick={() => setPicked([])}>
            <Icon name="group" size={17} />
            Group videos
          </button>
        )}
        <button className="button primary" onClick={() => void pick(false)} disabled={adding}>
          <Icon name="plus" size={16} />
          {adding ? "Adding…" : "Add videos"}
        </button>
        <button className="button" onClick={() => void pick(true)} disabled={adding}>
          <Icon name="folder" size={16} />
          Add a folder
        </button>
      </header>

      {picked && (
        <section className="pick-bar" aria-label="Group videos">
          <span className="text-accent"><Icon name="group" size={22} /></span>
          <div className="min-w-0 flex-[1_1_16rem]">
            <p className="font-semibold">Pick the videos of one match</p>
            <p className="text-sm text-dim">They will play as one video, and be counted as one match with one score and one set of statistics.</p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span role="status" className="mr-1 text-sm text-dim">{picked.length === 1 ? "1 video picked" : `${picked.length} videos picked`}</span>
            <button className="button" onClick={() => setPicked(null)}>Cancel</button>
            <button className="button primary" disabled={picked.length < 2} onClick={() => arrange(picked)}>Put in order<Icon name="arrow" size={16} /></button>
          </div>
        </section>
      )}

      {status?.problem && (
        <p role="alert" className="rounded-xl border border-warn p-3 text-warn">
          Analysis can't run yet. {status.problem}.
        </p>
      )}
      {error && <p role="alert" className="text-bad">The library couldn't be read: {error}</p>}
      {refused.length > 0 && (
        <ul role="alert" className="text-bad">
          {refused.map((r) => <li key={r}>{r}</li>)}
        </ul>
      )}

      {videos === null && !error && <p className="text-dim">Opening the library…</p>}
      {videos?.length === 0 && (
        <div className="rounded-2xl border-2 border-dashed border-line-2 p-12 text-center">
          <p className="heading">No matches yet</p>
          <p className="text-dim">Drop a match video here, or press “Add videos”. Analysis starts by itself.</p>
        </div>
      )}

      {said && <p role="alert" className="text-bad">{said}</p>}
      {query && shown?.length === 0 && <p role="status" className="text-dim">No matches found.</p>}
      <ul className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,22.5rem),1fr))] gap-4" aria-label="Videos">
        {shown?.map((parts) => {
          const [e] = parts;
          const { id } = e.video;
          if (parts.length > 1)
            return (
              <GroupCard
                key={`group${e.group!.id}`}
                parts={parts}
                line={line.get(id)}
                onOpen={onOpen}
                onControl={(part, action) => void act(part, action)}
                onResult={(winner) => saveResult(id, winner)}
                onArrange={() => onArrange(parts.map((p) => p.video.id))}
                onUngroup={() => api.ungroup(e.group!.id).then(onChange)}
                pick={pickOf(parts)}
              />
            );
          return (
            <Preview
              key={id}
              entry={e}
              line={line.get(id)}
              duplicate={twin(e)?.video.name}
              onOpen={() => onOpen(id)}
              onControl={(action) => void act(id, action)}
              onResult={(winner) => saveResult(id, winner)}
              onGroup={matches!.length > 1 ? () => setPicked([id]) : undefined}
              pick={pickOf(parts)}
            />
          );
        })}
      </ul>
    </main>
  );
}
