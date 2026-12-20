import type { Entry } from "./bindings/Entry";

export function clock(seconds: number, hundredths = false): string {
  const whole = Math.floor(seconds);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const two = (n: number) => String(n).padStart(2, "0");
  const main = h > 0 ? `${h}:${two(m)}:${two(whole % 60)}` : `${m}:${two(whole % 60)}`;
  return hundredths ? `${main}.${two(Math.floor((seconds - whole) * 100))}` : main;
}

export const percent = (e: Entry): number =>
  e.job.state === "done" ? 100 : Math.min(99, Math.floor((e.job.done_ms / 1000 / e.video.duration_s) * 100));

function left(e: Entry): string {
  if (!e.job.rate || e.job.done_ms === 0) return "";
  const s = (e.video.duration_s - e.job.done_ms / 1000) / e.job.rate;
  return s < 90 ? `about ${Math.max(5, Math.round(s / 5) * 5)} s left` : `about ${Math.round(s / 60)} min left`;
}

/** What a job is doing, in words. */
export function describe(e: Entry): string {
  switch (e.job.state) {
    case "queued":
      return e.job.message ?? "Waiting to be analysed";
    case "running":
      return [e.job.message ?? "Analysing", `${percent(e)}%`, left(e)].filter(Boolean).join(" · ");
    case "paused":
      return `Paused at ${percent(e)}%`;
    case "cancelled":
      return `Cancelled at ${percent(e)}%`;
    case "failed":
      return `Failed: ${e.job.message ?? "no reason given"}`;
    case "done":
      return "Analysed";
  }
}
