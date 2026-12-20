import { useEffect, useState } from "react";

/** Closes a popup on Escape, taken before the screen underneath sees it. */
export function useEscape(onClose: () => void) {
  // Taken before the screen underneath sees it, so that Escape closes only this.
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      e.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", press, true);
    return () => window.removeEventListener("keydown", press, true);
  }, [onClose]);
}

/** The structure of the JSON file the analysis uses, to read and copy. */
export function JsonStructure({ text, onClose }: { text: string; onClose: () => void }) {
  const [said, setSaid] = useState<string | null>(null);
  useEscape(onClose);
  const copy = () =>
    navigator.clipboard.writeText(text).then(
      () => setSaid("Copied"),
      () => setSaid("Could not copy. Select the text and copy it instead."),
    );
  return (
    <div className="no-print fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4" onClick={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="JSON structure"
        className="flex max-h-[85vh] w-full max-w-3xl flex-col gap-2 rounded-lg border border-line bg-panel p-3"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2">
          <h2 className="mr-auto text-base font-semibold">JSON structure used by the analysis</h2>
          <button className="button primary" autoFocus onClick={() => void copy()}>Copy</button>
          <button className="button" onClick={onClose}>Close</button>
        </div>
        <p className="text-sm text-dim">
          This is the structure the analysis uses. Exports follow it, and a file you import must too. Values shown are
          types or choices, not data.
        </p>
        {said && <p role="status" className="text-sm">{said}</p>}
        <pre className="overflow-auto whitespace-pre rounded-md border border-line p-2 text-xs">{text}</pre>
      </div>
    </div>
  );
}
