import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Example } from "./bindings/Example";
import type { People } from "./bindings/People";
import type { Person } from "./bindings/Person";
import { clock } from "./format";
import { colour, label } from "./overlay";
import { useTeamName } from "./teams";

const SHOWN = 3;
const [WIDTH, HEIGHT] = [44, 104];

export type Job = { example: Example; canvas: HTMLCanvasElement };

/**
 * Cuts little pictures of people out of the video, one seek at a time, with a
 * second player that is never shown.
 */
export function useCutter(src: string) {
  const queue = useRef<Job[]>([]);
  const video = useRef<HTMLVideoElement | null>(null);
  const busy = useRef(false);

  const next = () => {
    const v = video.current;
    if (!v || busy.current || v.readyState < 1) return;
    const job = queue.current.shift();
    if (!job) return;
    busy.current = true;
    v.onseeked = () => {
      const [x1, y1, x2, y2] = job.example.bbox;
      const [sx, sy] = [x1 * v.videoWidth, y1 * v.videoHeight];
      const [sw, sh] = [(x2 - x1) * v.videoWidth, (y2 - y1) * v.videoHeight];
      const g = job.canvas.getContext("2d")!;
      const fit = Math.min(job.canvas.width / sw, job.canvas.height / sh);
      g.clearRect(0, 0, job.canvas.width, job.canvas.height);
      g.drawImage(v, sx, sy, sw, sh, (job.canvas.width - sw * fit) / 2, (job.canvas.height - sh * fit) / 2, sw * fit, sh * fit);
      job.canvas.dataset.drawn = "yes";
      busy.current = false;
      next();
    };
    // A little into the picture, so rounding can't land on the one before.
    v.currentTime = job.example.t_ms / 1000 + 0.004;
  };

  useEffect(() => {
    const v = document.createElement("video");
    v.preload = "auto";
    v.muted = true;
    v.onloadedmetadata = next;
    v.src = src;
    video.current = v;
    busy.current = false;
    next();
    return () => {
      v.removeAttribute("src");
      v.load();
      video.current = null;
    };
  }, [src]);

  return (job: Job) => {
    queue.current.push(job);
    next();
  };
}

export function Picture({ example, cut, name, onSeek }: { example: Example; cut: (j: Job) => void; name: string; onSeek: (s: number) => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    if (canvas.current) cut({ example, canvas: canvas.current });
  }, [example.t_ms, example.bbox.join()]);
  return (
    <button className="rounded border border-line bg-black hover:border-accent" onClick={() => onSeek(example.t_ms / 1000)} title={`Go to ${clock(example.t_ms / 1000)}`} aria-label={`Show ${name} at ${clock(example.t_ms / 1000)}`}>
      <canvas ref={canvas} width={WIDTH * 2} height={HEIGHT * 2} style={{ width: WIDTH, height: HEIGHT }} />
    </button>
  );
}

function Card({ person, cut, onSeek, say }: { person: Person; cut: (j: Job) => void; onSeek: (s: number) => void; say: (name: string | null, playing: boolean | null) => void }) {
  const [name, setName] = useState(person.name ?? "");
  useEffect(() => setName(person.name ?? ""), [person.name]);
  const commit = () => {
    if (name.trim() !== (person.name ?? "")) say(name.trim(), null);
  };
  const who = label(person);
  return (
    <li className="rounded-xl border border-line bg-panel p-2" data-person={person.id}>
      <div className="flex items-center gap-2">
        <span className="size-3 shrink-0 rounded-full" style={{ background: colour(person) }} />
        <input
          className="min-w-0 flex-1 text-sm"
          value={name}
          placeholder={`Name for #${person.id}`}
          aria-label={`Name of person ${person.id}`}
          onChange={(e) => setName(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
          }}
        />
      </div>
      <div className="mt-2 flex gap-1">
        {person.examples.slice(0, SHOWN).map((x) => <Picture key={`${x.t_ms}:${x.bbox[0]}`} example={x} cut={cut} name={who} onSeek={onSeek} />)}
      </div>
      <div className="mt-1 flex items-center justify-between text-xs text-dim">
        <span>Seen for {clock(person.seconds)}</span>
        <button className="underline hover:text-text" onClick={() => say(null, !person.player)}>
          {person.player ? "Not playing" : "Is playing"}
        </button>
      </div>
    </li>
  );
}

export function Players({ id, src, people, onChanged, onSeek, onError }: { id: number; src: string; people: People; onChanged: () => void; onSeek: (s: number) => void; onError: (e: string) => void }) {
  const cut = useCutter(src);
  const [others, setOthers] = useState(false);
  const teamName = useTeamName();
  const card = (p: Person) => (
    <Card
      key={p.id}
      person={p}
      cut={cut}
      onSeek={onSeek}
      say={(name, playing) => api.sayAbout(id, p.id, name, playing).then(onChanged, (e) => onError(String(e)))}
    />
  );
  const playing = people.people.filter((p) => p.player);
  const rest = people.people.filter((p) => !p.player);
  return (
    <aside className="flex w-[clamp(13rem,24vw,16rem)] shrink-0 flex-col gap-2 overflow-y-auto pr-1" aria-label="People in this match">
      {[1, 2].map((team) => {
        const list = playing.filter((p) => p.team === team);
        if (list.length === 0) return null;
        return (
          <section key={team}>
            <h2 className="mb-1 text-sm font-semibold">{teamName(team)} <span className="font-normal text-dim">({list.length})</span></h2>
            <ul className="flex flex-col gap-2">{list.map(card)}</ul>
          </section>
        );
      })}
      {rest.length > 0 && (
        <section>
          <button className="button w-full text-sm" onClick={() => setOthers(!others)} aria-expanded={others}>
            {others ? "Hide" : "Show"} {rest.length} not playing
          </button>
          {others && <ul className="mt-2 flex flex-col gap-2">{rest.map(card)}</ul>}
        </section>
      )}
      <p className="text-xs text-dim">
        The groups are the app's best guess. Naming is optional. Give two cards the same name to join them; clear a name to
        work everyone out again.
      </p>
    </aside>
  );
}
