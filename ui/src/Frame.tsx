/** The list of places down the side, around every screen. */
import type { ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { press } from "./Shell";
import type { Tab } from "./Team";

export type Place =
  | { at: "matches" }
  | { at: "players" }
  /** A player over all their teams, or for one of them. */
  | { at: "player"; key: number; team: number | null }
  | { at: "teams" }
  | { at: "team"; id: number; tab: Tab }
  | { at: "settings" };

export function Frame({ place, go, children }: { place: Place; go: (to: Place) => void; children: ReactNode }) {
  const at = place.at === "player" ? "players" : place.at === "team" ? "teams" : place.at;
  const item = (id: "matches" | "players" | "teams" | "settings", name: string) => (
    <button className="nav-item" aria-current={at === id ? "page" : undefined} title={name} onClick={() => go({ at: id })}>
      <Icon name={id} />
      <span className="nav-label">{name}</span>
    </button>
  );
  const plain = (icon: IconName, name: string, run: () => void) => (
    <button className="nav-item" title={name} onClick={run}>
      <Icon name={icon} />
      <span className="nav-label">{name}</span>
    </button>
  );
  return (
    <div className="frame flex h-full">
      <nav className="sidebar no-print" aria-label="Main">
        <p className="mb-3 flex flex-col items-center gap-1.5 px-1 font-semibold leading-tight">
          <img className="logo" src="/logo.png" alt="" width={480} height={291} />
          <img className="logo-small" src="/favicon.png" alt="" width={32} height={32} />
          <span className="nav-label">Volleyball Analytics</span>
        </p>
        {item("matches", "Matches")}
        {item("players", "Players")}
        {item("teams", "Teams")}
        <div className="mt-auto flex flex-col gap-1">
          {plain("help", "Help", () => press("?"))}
          {item("settings", "Settings")}
        </div>
      </nav>
      <div className="frame-content relative min-w-0 flex-1 overflow-auto">{children}</div>
    </div>
  );
}
