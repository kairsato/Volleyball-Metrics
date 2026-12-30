import { useEffect, useRef, useState } from "react";

export const THEMES = [
  ["system", "As the system"],
  ["dark", "Dark"],
  ["light", "Light"],
  ["contrast", "High contrast"],
] as const;

export function readTheme() {
  try {
    const saved = localStorage.getItem("theme");
    if (saved) return saved;
  } catch {
    // The system's theme then.
  }
  return matchMedia("(prefers-contrast: more)").matches ? "contrast" : "system";
}

export function applyTheme(theme: string) {
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  try {
    localStorage.setItem("theme", theme);
  } catch {
    // Remembering it is a convenience only.
  }
}

export type Command = { name: string; run: () => void };

/** Presses a key as if the user had, for commands that are keys. On the page, as the screens ask what a key was pressed on. */
export const press = (key: string) => document.body.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));

/** Whether something is open over the match, so that keys pressed then aren't meant for it. */
export const covered = () => document.querySelector('[role="dialog"], .report') !== null;

const KEYS: [string, [string, string][]][] = [
  ["Watching", [["Space", "play or pause"], ["← →", "5 seconds"], [", .", "one picture"], ["[ ]", "speed"], ["L", "loop what is playing"], ["O", "rallies only"], ["N", "next moment in a list"], ["Esc", "close, or go back"]]],
  ["On the video", [["B", "ball"], ["T", "ball trail"], ["P", "people"], ["A", "action labels"], ["Z", "court zones"], ["S", "score"], ["D", "3D replay"], ["M", "court map"], ["K", "add this moment to a playlist"], ["C", "hold, then compare two moments"]]],
  ["Reviewing rallies", [["1 2", "which team won the point"], ["Enter", "looks right"], ["X", "not a rally"], ["R", "watch again"], ["U", "undo"]]],
  ["Reconstruction and Insights, once a view is clicked", [["W A S D", "move about"], ["Space", "up"], ["Ctrl", "down"], ["Shift", "hold to go faster"], ["← → ↑ ↓", "look around"], ["Esc", "stop moving"]]],
  ["Reconstruction", [ ["N", "names"], ["T", "ball trail"], ["V", "the video beside it"], ["P", "score"], ["B", "eyes on the ball, in first person"]]],
  ["Anywhere", [["Ctrl K", "find a match, a player, a team or a command"], ["?", "this help"]]],
];

/** What the ways of drawing things over the video mean. */
const LOOKS = [
  "The ball and its trail are drawn during rallies only. A dashed ball is filled in across a short gap.",
  "A dashed box with “?” is a guess at who it is.",
  "A dotted box is filled in between sightings, and a faded one is a guess at where someone unseen is.",
  "The score is worked out from who served next: check the rallies marked “?”.",
];

const STEPS = [
  "Add a video: drop it on the window, or press “Add videos”. Analysis starts by itself.",
  "Filmed one match in several videos? Press “Group videos” and pick them. They play as one video on one timeline, and count as one match with one score and one set of statistics. You can change their order, or ungroup them, at any time.",
  "The court is found by itself. If the lines look wrong, press “Version” at the top and “Check court” there, adjust one half and press “Confirm court”.",
  "Press the “Check … doubtful rallies” button beside the video and answer who won each. The score follows.",
  "Press “Teams” beside the video to say which teams played and who is who. Each change is saved as you make it.",
  "Press “Metrics”. Highlights has what mattered most, and Insights looks closely at each play against a better one. Click any number or mark to watch what it was counted from.",
  "Press + beside a rally or an action to put it in a playlist, or “Add all” for everything listed. “Export” makes a video of a playlist, the rallies or the whole match.",
  "Press “Players” at the side for each person's skills, pros and cons, what to practise, and how they have done match by match.",
];

function Help({ close }: { close: () => void }) {
  return (
    <div className="screen z-50 overflow-auto bg-bg p-4" role="dialog" aria-label="Help">
      <div className="flex flex-col gap-3">
        <header className="flex items-center">
          <h1 className="mr-auto text-lg font-semibold">Help</h1>
          <button className="button" autoFocus onClick={close}>Close</button>
        </header>
        <section className="card">
          <h2 className="mb-1 font-semibold">From video to metrics</h2>
          <ol className="list-decimal pl-5 text-sm">{STEPS.map((s) => <li key={s} className="py-0.5">{s}</li>)}</ol>
          <p className="mt-2 text-sm text-dim">
            Everything the app reads from video is a guess, and some guesses are often wrong. Check what matters by watching it. Nothing leaves
            this computer.
          </p>
        </section>
        <section className="card">
          <h2 className="mb-1 font-semibold">What is drawn on the video</h2>
          <ul className="list-disc pl-5 text-sm">{LOOKS.map((s) => <li key={s} className="py-0.5">{s}</li>)}</ul>
        </section>
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-5">
          {KEYS.map(([title, keys]) => (
            <section key={title} className="card text-sm">
              <h2 className="mb-1 font-semibold">{title}</h2>
              <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5">
                {keys.map(([key, what]) => (
                  <div key={key} className="contents">
                    <dt><kbd>{key}</kbd></dt>
                    <dd>{what}</dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}

/** What the palette does with a key, which `Shell` hears before any screen can. */
type Heard = React.RefObject<((e: KeyboardEvent) => void) | null>;

function Palette({ commands, close, heard }: { commands: Command[]; close: () => void; heard: Heard }) {
  const [text, setText] = useState("");
  const [at, setAt] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const found = commands.filter((c) => words.every((w) => c.name.toLowerCase().includes(w))).slice(0, 50);
  const run = (c: Command | undefined) => {
    if (!c) return;
    close();
    // After the palette is gone, so that a command which is a key reaches the screen.
    setTimeout(c.run, 0);
  };
  useEffect(() => {
    list.current?.children[at]?.scrollIntoView({ block: "nearest" });
  }, [at]);
  useEffect(() => {
    heard.current = (e) => {
      if (e.key === "Enter" && (e.target as Element).tagName !== "BUTTON") run(found[at]);
      else if (e.key === "ArrowDown") setAt(Math.max(0, Math.min(found.length - 1, at + 1)));
      else if (e.key === "ArrowUp") setAt(Math.max(0, at - 1));
      else return;
      e.preventDefault();
    };
    return () => {
      heard.current = null;
    };
  });
  return (
    <div className="fixed inset-0 z-50 flex justify-center bg-black/50 p-4 pt-16" onClick={close}>
      <div className="flex max-h-[60vh] w-full max-w-lg flex-col self-start rounded-2xl border border-line-2 bg-panel p-2 shadow-2xl" role="dialog" aria-label="Commands" onClick={(e) => e.stopPropagation()}>
        <input
          autoFocus
          className="mb-2"
          placeholder="Find a match, a player, a team or a command"
          aria-label="Find"
          role="combobox"
          aria-expanded="true"
          aria-controls="commands"
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setAt(0);
          }}
        />
        <ul id="commands" ref={list} role="listbox" className="overflow-auto">
          {found.map((c, i) => (
            // Two videos can share a name.
            <li key={`${i} ${c.name}`} role="option" aria-selected={i === at}>
              <button className={`w-full cursor-pointer rounded px-2 py-1 text-left ${i === at ? "bg-accent text-accent-text" : ""}`} onMouseMove={() => setAt(i)} onClick={() => run(c)}>
                {c.name}
              </button>
            </li>
          ))}
          {found.length === 0 && <li className="px-2 py-1 text-dim">Nothing matches.</li>}
        </ul>
      </div>
    </div>
  );
}

/** Help and the command palette, over whatever screen is showing. */
export function Shell({ commands }: { commands: () => Command[] }) {
  const [open, setOpen] = useState<"help" | "palette" | null>(null);
  const showing = useRef(open);
  showing.current = open;
  const heard: Heard = useRef(null);
  // Listening from the start and never again, so that it is always ahead of the screens' own listeners.
  useEffect(() => {
    const listen = (e: KeyboardEvent) => {
      const open = showing.current;
      const typing = ["INPUT", "TEXTAREA", "SELECT"].includes((e.target as HTMLElement).tagName);
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") setOpen((o) => (o === "palette" ? null : "palette"));
      else if (e.key === "F1" || (e.key === "?" && !typing)) setOpen("help");
      else if (e.key === "Escape" && open) setOpen(null);
      else if (open) {
        heard.current?.(e);
        // The screen behind doesn't act on keys meant for what is over it.
        e.stopImmediatePropagation();
        return;
      } else return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", listen, true);
    return () => window.removeEventListener("keydown", listen, true);
  }, []);
  // Going somewhere else from the side closes what is over the screen.
  useEffect(() => {
    const leave = (e: MouseEvent) => {
      if ((e.target as Element).closest(".sidebar")) setOpen(null);
    };
    window.addEventListener("click", leave, true);
    return () => window.removeEventListener("click", leave, true);
  }, []);
  const all = () => [
    ...commands(),
    ...THEMES.map(([id, name]) => ({ name: `Theme: ${name.toLowerCase()}`, run: () => applyTheme(id) })),
    { name: "Help and keys", run: () => setOpen("help") },
  ];
  return (
    <>
      {open === "help" && <Help close={() => setOpen(null)} />}
      {open === "palette" && <Palette commands={all()} close={() => setOpen(null)} heard={heard} />}
    </>
  );
}
