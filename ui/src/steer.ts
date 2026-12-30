// Moving about in a window with the keys. Only the window last clicked moves:
// it is highlighted, and a click anywhere else lets it go.

import { useEffect, useState } from "react";

/** How many times as fast everything moves with Shift held. */
export const FASTER = 3;
/** Which way the keys held are pushing, each from -1 to 1, and how many times the usual speed. */
export type Way = { ahead: number; across: number; rise: number; yaw: number; pitch: number; pace: number };
type Axis = Exclude<keyof Way, "pace">;

const KEYS: Record<string, [Axis, number]> = {
  KeyW: ["ahead", 1], KeyS: ["ahead", -1], KeyD: ["across", 1], KeyA: ["across", -1],
  Space: ["rise", 1], ControlLeft: ["rise", -1], ControlRight: ["rise", -1], KeyE: ["rise", 1], KeyQ: ["rise", -1],
  ArrowRight: ["yaw", 1], ArrowLeft: ["yaw", -1], ArrowUp: ["pitch", 1], ArrowDown: ["pitch", -1],
};

type Key = Pick<KeyboardEvent, "code" | "metaKey" | "altKey">;
/** Whether a key moves the view of a window that is highlighted. Ctrl is one, so the others still do with it held. */
export const steers = (e: Key) => e.code in KEYS && !e.metaKey && !e.altKey;

/** How far a wheel was turned: with Shift held, Windows has it as sideways. */
export const rolled = (e: Pick<WheelEvent, "deltaX" | "deltaY" | "shiftKey">) => (e.shiftKey && !e.deltaY ? e.deltaX : e.deltaY);

/** What the keys in `held` add up to, `quick` with Shift, or null when nothing is held. */
export function wayOf(held: Iterable<string>, quick: boolean): Way | null {
  const way: Way = { ahead: 0, across: 0, rise: 0, yaw: 0, pitch: 0, pace: quick ? FASTER : 1 };
  let any = false;
  for (const code of held) {
    const [axis, by] = KEYS[code];
    way[axis] = Math.max(-1, Math.min(1, way[axis] + by));
    any = true;
  }
  return any ? way : null;
}

/** Keeps which of the keys are held while its window is highlighted. */
export function steering() {
  const held = new Set<string>();
  const listeners = new AbortController();
  const on = { signal: listeners.signal, capture: true };
  let active = false, quick = false;
  window.addEventListener("keydown", e => {
    quick = e.shiftKey;
    if (!active || (e.target as HTMLElement)?.matches?.("select,input,textarea")) return;
    // Nor does a key hit by mistake while going down do what it does with Ctrl: R would start the page again.
    if (steers(e) || (e.ctrlKey && !e.altKey)) e.preventDefault();
    if (steers(e)) held.add(e.code);
  }, on);
  window.addEventListener("keyup", e => {
    quick = e.shiftKey;
    // The button last clicked isn't pressed by the space bar.
    if (held.delete(e.code)) e.preventDefault();
  }, on);
  window.addEventListener("blur", () => { held.clear(); quick = false; }, on);
  return {
    get active() { return active; },
    activate(next: boolean) {
      active = next;
      held.clear();
    },
    way: () => wayOf(held, quick),
    dispose: () => listeners.abort(),
  };
}

/** The window the keys move, by its `data-steer`: the one last clicked, until somewhere else is. */
export function useSteered() {
  const [steered, setSteered] = useState<string | null>(null);
  useEffect(() => {
    const point = (e: PointerEvent) => setSteered((e.target as Element).closest?.("[data-steer]")?.getAttribute("data-steer") ?? null);
    window.addEventListener("pointerdown", point, true);
    return () => window.removeEventListener("pointerdown", point, true);
  }, []);
  return [steered, setSteered] as const;
}
