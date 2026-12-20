import { useEffect, useState } from "react";
import { api } from "./api";

/** Where in the video to take the picture from, tried in turn. */
const MOMENTS = [0.3, 0.55, 0.8, 0.1];

/**
 * The court screen, which is a page of its own so that `vball label` can serve
 * the same one. It asks this window for what it needs through `courtHost`.
 */
export function Court({ id, onClose }: { id: number; onClose: () => void }) {
  const [moment, setMoment] = useState(0);
  const [ready, setReady] = useState(false);

  useEffect(() => {
    let picture = "";
    window.courtHost = {
      load: () => api.courtGet(id),
      save: (body) => api.courtSave(id, body),
      find: (height) => api.courtFind(id, height),
      picture: async () => {
        const bytes = await api.courtPicture(id, MOMENTS[moment]);
        if (picture) URL.revokeObjectURL(picture);
        picture = URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" }));
        return picture;
      },
    };
    setReady(true);
    return () => {
      delete window.courtHost;
      if (picture) URL.revokeObjectURL(picture);
    };
  }, [id, moment]);

  return (
    <div className="screen z-10 flex flex-col gap-2 bg-[var(--bg)] p-3" role="dialog" aria-label="Court">
      <header className="flex flex-wrap items-center gap-3">
        <button className="button primary" onClick={onClose}>Done</button>
        <p className="mr-auto text-sm text-dim">
          Adjust the visible half and check the projected lines. Confirm court applies your override.
        </p>
        <button className="button" onClick={() => setMoment((m) => (m + 1) % MOMENTS.length)}>Another picture</button>
      </header>
      {ready && <iframe key={moment} title="Court screen" src="court.html" className="min-h-0 flex-1 rounded-xl border border-line" />}
    </div>
  );
}
