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
  star: "M12 3.500l2.600 5.400 5.900.800-4.300 4.100 1.100 5.900-5.300-2.900-5.300 2.900 1.100-5.900-4.300-4.100 5.900-.800z",
  arrow: "M5 12h14 M13 6l6 6-6 6",
  back: "M15 5l-7 7 7 7",
  pause: "M8 5v14 M16 5v14",
  previous: "M17 6l-8 6 8 6z M6 6v12",
  next: "M7 6l8 6-8 6z M18 6v12",
  loop: "M17 3l3 3-3 3 M20 6H8a4 4 0 0 0-4 4v1 M7 21l-3-3 3-3 M4 18h12a4 4 0 0 0 4-4v-1",
  skip: "M4 6v12 M20 6v12 M8 12h8 M13 9l3 3-3 3",
  compare: "M4 5h7v14H4z M13 5h7v14h-7z",
  court: "M3 6h18v12H3z M12 6v12 M8 6v12 M16 6v12",
  layers: "M12 3l9 5-9 5-9-5z M3 12.5l9 5 9-5 M3 17l9 5 9-5",
  cube: "M12 3l8 4.500v9L12 21l-8-4.500v-9z M4 7.500l8 4.500 8-4.500 M12 12v9",
  report: "M4 20V4 M4 20h16 M8 16v-4 M12.500 16V8 M17 16v-6",
  panel: "M3 5h18v14H3z M15 5v14",
  trail: "M4 19c2-9 7-13 13-13 M17 8.500a2.500 2.500 0 1 0 0-5 2.500 2.500 0 0 0 0 5z",
  tag: "M4 4h7l9 9-7 7-9-9z M8 8h.01",
  zones: "M4 4h16v16H4z M4 12h16 M12 4v16",
  score: "M3 6h18v12H3z M12 6v12 M7 10v4 M17 10v4",
  map: "M9 4L3 6.500V20l6-2.500 6 2.500 6-2.500V4l-6 2.500z M9 4v13.500 M15 6.500V20",
  undo: "M9 7L4 12l5 5 M4 12h10a6 6 0 0 1 6 6v1",
  down: "M6 9l6 6 6-6",
  playlist: "M4 6h16 M4 12h9 M4 18h9 M16.500 13v7l5-3.500z",
  // Three strips of film end to end, held together.
  group: "M3 8h5v8H3z M9.500 8h5v8h-5z M16 8h5v8h-5z M5.500 5V4h13v1 M5.500 19v1h13v-1",
  export: "M12 15V4 M8 8l4-4 4 4 M5 13v6h14v-6",
  camera: "M4 7h3l2-2.500h6L17 7h3v12H4z M12 16.500a3.500 3.500 0 1 0 0-7 3.500 3.500 0 0 0 0 7z",
  move: "M12 3v18 M3 12h18 M9.500 5.500L12 3l2.500 2.500 M9.500 18.500L12 21l2.500-2.500 M5.500 9.500L3 12l2.500 2.500 M18.500 9.500L21 12l-2.500 2.500",
  orbit: "M12 14a2 2 0 1 0 0-4 2 2 0 0 0 0 4z M13 17.500c-5.500.3-10-2.200-10-5.500s4-5.500 9-5.500 9 2.200 9 5.500c0 1.700-1.200 3.200-3.200 4.200 M18.500 12.800l-.8 3.400 3.300 1",
  eye: "M2.500 12S6 5.500 12 5.500 21.500 12 21.500 12 18 18.500 12 18.500 2.500 12 2.500 12z M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
  hidden: "M4 4l16 16 M9.900 5.700A9.500 9.500 0 0 1 12 5.500C18 5.500 21.500 12 21.500 12a17 17 0 0 1-3 3.700 M6.300 7.600C3.900 9.300 2.500 12 2.500 12S6 18.500 12 18.500a9 9 0 0 0 4.300-1.100 M10 10a3 3 0 0 0 4.100 4.100",
  sideline: "M2.500 19l3-6h13l3 6z M12 19V5",
  endline: "M4 20V6 M20 20V6 M4 7h16 M4 12h16 M9.300 7v5 M14.700 7v5",
  frame: "M4 9V4h5 M15 4h5v5 M20 15v5h-5 M9 20H4v-5",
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
