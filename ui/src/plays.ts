/** The plays Predictive insights can go through. */
import { api } from "./api";
import type { PlayItem } from "./bindings/PlayItem";

/** A play to look at, and the video it is in. */
export type PlayRef = PlayItem & { videoName: string };

/** Every play with a set in these videos, in the order they were played. */
export async function playsOf(videos: { id: number; name: string }[]): Promise<PlayRef[]> {
  const names = new Map(videos.map((v) => [v.id, v.name]));
  const place = new Map(videos.map((v, i) => [v.id, i]));
  const found = await api.plays(videos.map((v) => v.id));
  return found
    .sort((a, b) => place.get(a.video)! - place.get(b.video)! || a.t_ms - b.t_ms)
    .map((p) => ({ ...p, videoName: names.get(p.video) ?? `video ${p.video}` }));
}
