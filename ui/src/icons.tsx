/** Line icons, drawn here so that nothing is fetched. */
const PATHS = {
  matches: "M4 5h16v14H4z M10 9l5 3-5 3z",
  players: "M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z M2.5 21c0-3.6 2.9-6 6.5-6s6.5 2.4 6.5 6 M16 3.2a4 4 0 0 1 0 7.6 M17.5 15.3c2.4.6 4 2.7 4 5.7",
  teams: "M12 3l8 3v5c0 5-3.4 8.4-8 10-4.6-1.6-8-5-8-10V6z",
  settings: "M4 6h10 M18 6h2 M4 12h2 M10 12h10 M4 18h9 M17 18h3 M16 4v4 M8 10v4 M15 16v4",
  help: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.3-1 .9-1 1.7 M12 17h.01",
  plus: "M12 5v14 M5 12h14",
  folder: "M3 6.5A1.5 1.5 0 0 1 4.5 5h4l2 2.5h9A1.5 1.5 0 0 1 21 9v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18z",
  search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14z M20 20l-4-4",
  trash: "M4 7h16 M10 11v6 M14 11v6 M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12 M9 7V4h6v3",
  play: "M8 5l11 7-11 7z",
  more: "M5 12h.01 M12 12h.01 M19 12h.01",
  close: "M6 6l12 12 M18 6 6 18",
  check: "M5 12l4 4L19 6",
  arrow: "M5 12h14 M13 6l6 6-6 6",
  ball: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z M12 3c3 3 3.5 7.5 1.5 11 M3.3 14.5c3.8-2 8.2-2 11-.5 3 1.6 4.3 3.3 4.5 4.5 M4.5 7c2.8.4 6.300 2 7.500 5",
} as const;

export type IconName = keyof typeof PATHS;

export function Icon({ name, size = 18 }: { name: IconName; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={name === "more" ? 4 : 1.8} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" className="flex-none">
      <path d={PATHS[name]} />
    </svg>
  );
}
