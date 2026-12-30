import type { ReactNode } from "react";
import { useEscape } from "./JsonStructure";

/** Line drawings, on a 24 by 24 grid. */
const ICONS = {
  window: "M3 5h18v14H3z M3 9h18 M6 7h.01 M8.5 7h.01",
  analyser: "M7 7h10v10H7z M10 10h4v4h-4z M9 3v4 M15 3v4 M9 17v4 M15 17v4 M3 9h4 M3 15h4 M17 9h4 M17 15h4",
  library: "M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3z M4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6 M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3",
  video: "M3 6h12v12H3z M15 10l6-3v10l-6-3",
  ball: "M12 3a9 9 0 100 18 9 9 0 000-18z M12 12c-1-4 1-7 4-8 M12 12c4 1 7 0 9-2 M12 12c-3 3-4 6-3 8.5",
  save: "M5 3h11l3 3v15H5z M8 3v5h7V3 M8 21v-7h8v7",
  court: "M3 18L7 6h10l4 12z M5 12h14 M12 6v12",
  people: "M9 11a3.5 3.5 0 100-7 3.5 3.5 0 000 7z M2.5 20c0-3.6 2.9-6 6.5-6s6.5 2.4 6.5 6 M16 4.5a3.5 3.5 0 010 6.5 M18 14.5c2.2.8 3.5 2.8 3.5 5.5",
  rally: "M3 19C6 7 13 5 17 11 M17 11l-.3-4.3 M17 11l-4.2.6 M20 18a2 2 0 100-4 2 2 0 000 4z",
  body: "M12 7a2 2 0 100-4 2 2 0 000 4z M12 8v6 M6 12l6-3 6-3 M8 21l4-7 4 7",
  figures: "M4 20V11 M10 20V5 M16 20v-6 M2 20h20",
  edit: "M4 20l1-4L16 5l3 3L8 19z M14 7l3 3",
  versions: "M8 8h12v12H8z M4 16V4h12",
  lock: "M6 11h12v10H6z M8.5 11V8a3.5 3.5 0 017 0v3",
  warn: "M12 3l10 18H2z M12 10v5 M12 18h.01",
};

function Icon({ name, size = 18 }: { name: keyof typeof ICONS; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={ICONS[name]} />
    </svg>
  );
}

type Item = { icon: keyof typeof ICONS; name: string; what: string };

const PARTS: (Item & { made: string })[] = [
  { icon: "window", name: "The window", what: "The screens you use: video, rallies and metrics.", made: "React · Tauri · Rust" },
  { icon: "analyser", name: "The analyser", what: "A separate program for the heavy work. If a graphics driver crashes it, the window stays up and starts it again.", made: "Rust · ONNX Runtime" },
  { icon: "library", name: "The library", what: "A folder on this computer holding everything seen in each video.", made: "SQLite · Arrow" },
];

const STAGES: { title: string; steps: Item[] }[] = [
  {
    title: "Watch the video",
    steps: [
      { icon: "video", name: "Read the video", what: "FFmpeg reads the frames and makes the copy used for playback." },
      { icon: "ball", name: "Find the ball and people", what: "Four small ball models look for the ball, and its position is kept where at least two agree. A person detector (RF-DETR) looks 12 times a second." },
      { icon: "save", name: "Save what was seen", what: "Saved a stretch at a time, so an interrupted analysis carries on from where it stopped." },
    ],
  },
  {
    title: "Understand the match",
    steps: [
      { icon: "court", name: "Place the court", what: "The app detects the court and flags uncertain fits for review. It uses the lines to convert positions into metres." },
      { icon: "people", name: "Work out who is who", what: "People are followed, sorted into teams and matched to your names, using clothing colours and height. Names are guessed from other matches by face, body and clothes; faces of a team under 18 are never read." },
      { icon: "rally", name: "Find rallies and touches", what: "Serves, actions, score and ball flight come from what was saved, so redoing this takes seconds." },
      { icon: "body", name: "Follow technique", what: "A pose model (RTMPose) follows the joints of whoever played each ball, picture by picture. Receives, sets, attacks and digs are compared with how the skill is done." },
    ],
  },
  {
    title: "Metrics",
    steps: [{ icon: "figures", name: "Count the figures", what: "Match and season figures are counted from those touches, and each links back to its footage." }],
  },
];

const AFTER: Item[] = [
  { icon: "edit", name: "Your corrections", what: "Stored separately, and applied again each time the match is worked out." },
  { icon: "versions", name: "Other versions", what: "Import another tool's JSON file and choose which version each step comes from: court, people, ball, rallies and actions. Saved clips still come from this app's own analysis." },
];

function Badge({ children }: { children: ReactNode }) {
  return <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-accent/15 text-accent">{children}</span>;
}

function Heading({ children }: { children: ReactNode }) {
  return <h3 className="mb-2 text-xs font-semibold uppercase tracking-widest text-dim">{children}</h3>;
}

/** How the app is put together and how a video becomes metrics. */
export function Architecture({ onClose }: { onClose: () => void }) {
  useEscape(onClose);
  let number = 0;
  return (
    <div className="no-print fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm" onClick={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="How the app works"
        className="flex max-h-[90vh] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border border-line bg-panel shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="flex items-start gap-3 border-b border-line bg-linear-to-r from-accent/20 to-transparent px-5 py-4">
          <div className="mr-auto">
            <h2 className="text-xl font-semibold">How the app works</h2>
            <p className="text-sm text-dim">From match video to figures you can check against the footage.</p>
            <p className="mt-2 inline-flex items-center gap-1.5 rounded-full border border-accent/50 px-2.5 py-0.5 text-xs text-accent">
              <Icon name="lock" size={13} /> Analysed on this computer, never uploaded
            </p>
          </div>
          <button className="button" autoFocus onClick={onClose}>Close</button>
        </header>

        <div className="flex flex-col gap-6 overflow-auto px-5 py-4 text-sm">
          <section>
            <Heading>Three parts</Heading>
            <ul className="grid gap-3 sm:grid-cols-3">
              {PARTS.map((p) => (
                <li key={p.name} className="flex flex-col gap-2 rounded-xl border border-line bg-bg p-3">
                  <Badge><Icon name={p.icon} /></Badge>
                  <h4 className="font-semibold">{p.name}</h4>
                  <p className="text-dim">{p.what}</p>
                  <p className="mt-auto text-xs text-accent">{p.made}</p>
                </li>
              ))}
            </ul>
          </section>

          <section>
            <Heading>From video to metrics</Heading>
            {STAGES.map((stage) => (
              <div key={stage.title} className="mb-2">
                <h4 className="mb-2 font-semibold text-accent">{stage.title}</h4>
                <ol start={number + 1}>
                  {stage.steps.map((s) => (
                    <li key={s.name} className="group flex gap-3">
                      {/* The line runs on to the next step of the same stage. */}
                      <div className="flex flex-col items-center">
                        <Badge><Icon name={s.icon} /></Badge>
                        <span className="my-1 w-px grow bg-line group-last:hidden" />
                      </div>
                      <div className="pb-3">
                        <p className="font-semibold">
                          <span className="mr-2 text-dim">{++number}</span>
                          {s.name}
                        </p>
                        <p className="text-dim">{s.what}</p>
                      </div>
                    </li>
                  ))}
                </ol>
              </div>
            ))}
          </section>

          <section>
            <Heading>Afterwards</Heading>
            <ul className="grid gap-3 sm:grid-cols-2">
              {AFTER.map((a) => (
                <li key={a.name} className="flex gap-3 rounded-xl border border-line bg-bg p-3">
                  <Badge><Icon name={a.icon} /></Badge>
                  <div>
                    <h4 className="font-semibold">{a.name}</h4>
                    <p className="text-dim">{a.what}</p>
                  </div>
                </li>
              ))}
            </ul>
          </section>

          <p className="flex gap-3 rounded-xl border border-warn/50 bg-warn/10 p-3">
            <span className="text-warn"><Icon name="warn" /></span>
            Everything read from video is a guess, and some guesses are often wrong. Click a figure to watch what it was
            counted from.
          </p>
        </div>
      </div>
    </div>
  );
}
