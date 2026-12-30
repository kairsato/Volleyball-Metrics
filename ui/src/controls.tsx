/** What the match screen and Reconstruction are both worked with. */
import * as Switch from "@radix-ui/react-switch";
import { useEffect, useState } from "react";
import { Icon, type IconName } from "./icons";
import { TEAM_COLOURS, useTeamName, useTeamSide } from "./teams";

/** A button in the bar at the top: its words give way to the icon alone where there is no room. */
export function Tool({ icon, children, className = "", ...rest }: { icon: IconName } & React.ComponentProps<"button">) {
  return (
    <button className={`tool ${className}`} {...rest}>
      <Icon name={icon} size={17} />
      <span className="tool-label">{children}</span>
    </button>
  );
}

/** Something that is on or off, with the key that does the same. */
export function Toggle({ icon, label, shortcut, on, set, disabled }: { icon: IconName; label: string; shortcut: string; on: boolean; set: (on: boolean) => void; disabled?: boolean }) {
  return (
    <Switch.Root className="toggle" checked={on} onCheckedChange={set} disabled={disabled} title={`${label} (${shortcut})`}>
      <Icon name={icon} size={16} />
      <span className="tool-label">{label}</span>
    </Switch.Root>
  );
}

/** Whether what is listed plays one after another. */
export function AutoPlay({ on, set }: { on: boolean; set: (on: boolean) => void }) {
  // A click leaves the keys with the video, so that Space still plays and pauses.
  return (
    <label className="flex items-center gap-1 whitespace-nowrap" title="Plays everything listed, one after another. It turns off when you go to a part of the video that isn't listed." onMouseDown={(e) => e.preventDefault()}>
      <input type="checkbox" checked={on} onChange={(e) => set(e.target.checked)} />Auto play
    </label>
  );
}

/** A slider with a few named stops, for one choice of a few. */
export function Choice<T extends string>({ name, stops, value, choose }: { name: string; stops: [T, string, string][]; value: T; choose: (to: T) => void }) {
  return (
    <div role="radiogroup" aria-label={name} className="slide"
      style={{ "--stops": stops.length, "--stop": stops.findIndex(s => s[0] === value) } as React.CSSProperties}>
      {stops.map(([key, label, about]) => (
        <label key={key} title={about}>
          <input type="radio" name={name} className="sr-only" checked={value === key} onChange={() => choose(key)} />{label}
        </label>
      ))}
    </div>
  );
}

/** How to move about, said over a window for a few seconds once it is highlighted. `low` keeps it clear of a score at the top. */
export function MoveHint({ low, children }: { low?: boolean; children: React.ReactNode }) {
  const [said, setSaid] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => setSaid(true), 7000);
    return () => window.clearTimeout(timer);
  }, []);
  return said ? null : <p className={`glass pointer-events-none absolute z-10 w-fit rounded-lg px-3 py-1.5 text-center text-xs ${low ? "right-3 bottom-3 max-w-[60%]" : "inset-x-3 top-3 mx-auto"}`} role="status">{children}</p>;
}

/** The score, over the picture. */
export function Score({ at }: { at: { set: number; score: number[]; serving: number } }) {
  const teamName = useTeamName();
  const side = useTeamSide();
  return (
    <div className="scorebug" aria-label="Score" data-testid="score">
      <span className="scorebug-set">Set {at.set}</span>
      {[0, 1].map((i) => (
        <span key={i} className="scorebug-team" style={{ "--team": TEAM_COLOURS[i] } as React.CSSProperties}>
          <span className={`size-2 flex-none ${i ? "" : "rounded-full"}`} style={{ background: TEAM_COLOURS[i] }} />
          <span className="font-semibold">{teamName(i + 1)}</span>
          {side(i + 1) && <span className="scorebug-side">{side(i + 1)}</span>}
          {at.serving === i + 1 && <span className="flex" role="img" aria-label="serving"><Icon name="ball" size={14} /></span>}
          <strong className="scorebug-points">{at.score[i]}</strong>
        </span>
      ))}
    </div>
  );
}
