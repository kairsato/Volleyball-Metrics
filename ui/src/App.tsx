import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Clip } from "./bindings/Clip";
import type { Play } from "./charts";
import { Compare } from "./Compare";
import type { Entry } from "./bindings/Entry";
import { Frame, type Place } from "./Frame";
import { Library } from "./Library";
import { Match } from "./Match";
import { PlayerPage, PlayersPage } from "./PlayersPage";
import { Settings } from "./Settings";
import { type Command, press, Shell } from "./Shell";
import { onRoster } from "./squads";
import type { Team as TeamData } from "./bindings/Team";
import { Team } from "./Team";
import { TeamsPage } from "./TeamsPage";

/** Moments being watched one after another, from a number or a list. */
export type Reel = {
  title: string;
  clips: Clip[];
  at: number;
  /** The screen other than the video's to go back to, if it came from one. */
  back: "team" | "player" | null;
};

export function App() {
  const [videos, setVideos] = useState<Entry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  /** The screen showing when no video is open. */
  const [place, setPlace] = useState<Place>({ at: "matches" });
  const [reel, setReel] = useState<Reel | null>(null);
  /** The moment held to be compared with others, and the two being compared. */
  const [pinned, setPinned] = useState<Clip | null>(null);
  const [comparing, setComparing] = useState<[Clip, Clip] | null>(null);
  const reported = useRef(false);

  const refresh = useCallback(async () => {
    try {
      setVideos(await api.list());
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  // Jobs run in another process, so the library is asked how they are going.
  useEffect(() => {
    void refresh();
    const timer = setInterval(refresh, 500);
    return () => clearInterval(timer);
  }, [refresh]);

  useEffect(() => {
    if (videos && !reported.current) {
      reported.current = true;
      requestAnimationFrame(() => void api.ready());
    }
  }, [videos]);

  // Who can be jumped to from the command palette.
  const [teams, setTeams] = useState<TeamData[]>([]);
  const [players, setPlayers] = useState<{ team: TeamData; key: number; name: string }[]>([]);
  useEffect(() => {
    void api.teams().then(async (found) => {
      setTeams(found);
      const lists = await Promise.all(found.map(async (team) => onRoster(await api.roster(team.id)).map((p) => ({ team, key: p.key, name: p.name }))));
      setPlayers(lists.flat());
    }, () => {});
  }, [open, place.at]);

  const current = videos?.find((v) => v.video.id === open);
  const go = (to: Place) => {
    setReel(null);
    setOpen(null);
    setComparing(null);
    setPlace(to);
  };
  /** Plays moments picked on a screen with no video, and remembers to come back to it. */
  const playFrom = (back: Reel["back"]): Play => (title, clips) => {
    if (!clips.length) return;
    const sorted = [...clips].sort((a, b) => a.video - b.video || a.from_ms - b.from_ms);
    setReel({ title, clips: sorted, at: 0, back });
    setOpen(sorted[0].video);
  };
  const commands = (): Command[] => [
    ...(videos ?? []).map((v) => ({ name: `Open match: ${v.video.name}`, run: () => { go({ at: "matches" }); setOpen(v.video.id); } })),
    ...players.map((p) => ({ name: `Open player: ${p.name} (${p.team.name})`, run: () => go({ at: "player", team: p.team.id, key: p.key }) })),
    ...teams.map((t) => ({ name: `Open team: ${t.name}`, run: () => go({ at: "team", id: t.id, tab: "Recommendations" }) })),
    ...(current || place.at !== "matches" ? [{ name: "Go to the list of matches", run: () => go({ at: "matches" }) }] : []),
    { name: "Go to the players", run: () => go({ at: "players" }) },
    { name: "Go to the teams", run: () => go({ at: "teams" }) },
    { name: "Settings", run: () => go({ at: "settings" }) },
    ...(current
      ? ([["Play or pause", " "], ["Show or hide the ball", "b"], ["Show or hide people", "p"], ["Show or hide action labels", "a"], ["Show or hide court zones", "z"], ["Show or hide the court map", "m"], ["3D replay", "d"], ["Play rallies only", "o"], ["Loop", "l"], ["Keep this moment", "k"], ["Compare this moment", "c"]] as const).map(([name, key]) => ({ name, run: () => press(key) }))
      : []),
  ];
  const screen = () => {
    switch (place.at) {
      case "players":
        return <PlayersPage onOpen={(team, key) => go({ at: "player", team, key })} />;
      case "player":
        return <PlayerPage key={`${place.team}-${place.key}`} team={place.team} playerKey={place.key} onBack={() => go({ at: "players" })} play={playFrom("player")} />;
      case "teams":
        return <TeamsPage onOpen={(id) => go({ at: "team", id, tab: "Recommendations" })} />;
      case "team":
        return <Team key={place.id} id={place.id} tab={place.tab} onTab={(tab) => setPlace({ ...place, tab })} onBack={() => go({ at: "matches" })} play={playFrom("team")} />;
      case "settings":
        return <Settings onChange={refresh} />;
      case "matches":
        return (
          <Library
            videos={videos}
            error={error}
            onOpen={setOpen}
            onChange={refresh}
          />
        );
    }
  };
  return (
    <>
      <Frame place={current ? { at: "matches" } : place} go={go}>
        {current ? (
          <Match
            key={current.video.id}
            entry={current}
            reel={reel}
            setReel={setReel}
            goTo={setOpen}
            onReturn={() => {
              setReel(null);
              setOpen(null);
            }}
            pinned={pinned}
            compare={(now) => (now && pinned ? setComparing([pinned, now]) : setPinned(now))}
            onBack={() => go({ at: "matches" })}
          />
        ) : (
          screen()
        )}
      </Frame>
      {comparing && <Compare clips={comparing} videos={videos ?? []} onClose={() => setComparing(null)} />}
      <Shell commands={commands} />
    </>
  );
}
