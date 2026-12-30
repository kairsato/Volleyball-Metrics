import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "./api";
import { Arrange } from "./Arrange";
import type { Clip } from "./bindings/Clip";
import type { Play } from "./charts";
import { Compare } from "./Compare";
import type { Entry } from "./bindings/Entry";
import { Frame, type Place } from "./Frame";
import { inOrder, matchesOf, partsOf } from "./group";
import { Library } from "./Library";
import { Match } from "./Match";
import { PlayerPage, PlayersPage } from "./PlayersPage";
import { Settings } from "./Settings";
import { type Command, press, Shell } from "./Shell";
import type { Player } from "./bindings/Player";
import type { Team as TeamData } from "./bindings/Team";
import { Team } from "./Team";
import { TeamsPage } from "./TeamsPage";
import { useFormats } from "./units";

/** Moments being watched one after another, from a number or a list. */
export type Reel = {
  title: string;
  clips: Clip[];
  at: number;
  /** The screen other than the video's to go back to, if it came from one. */
  back: "team" | "player" | null;
  /** The playlist they are from, if they are. */
  playlist?: number;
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
  /** Videos being put together as one match, by number. */
  const [arranging, setArranging] = useState<number[] | null>(null);
  const arranged = useCallback(() => setArranging(null), []);
  const reported = useRef(false);
  useFormats();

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
  const [players, setPlayers] = useState<Player[]>([]);
  useEffect(() => {
    void api.teams().then(setTeams, () => {});
    void api.peopleKnown().then(setPlayers, () => {});
  }, [open, place.at]);

  const current = videos?.find((v) => v.video.id === open);
  const parts = current ? partsOf(videos!, open) : [];
  const go = (to: Place) => {
    setReel(null);
    setOpen(null);
    setComparing(null);
    setPlace(to);
  };
  /** Leaves the video for the screen it was opened from. */
  const leave = () => {
    setReel(null);
    setOpen(null);
  };
  const from = place.at === "player" || place.at === "team" ? place.at : "matches";
  /** Plays moments picked on a screen with no video, and remembers to come back to it. */
  const playFrom = (back: Reel["back"]): Play => (title, clips) => {
    if (!clips.length) return;
    const order = inOrder(videos ?? []);
    const sorted = [...clips].sort((a, b) => order(a.video, b.video) || a.from_ms - b.from_ms);
    setReel({ title, clips: sorted, at: 0, back });
    setOpen(sorted[0].video);
  };
  const commands = (): Command[] => [
    ...matchesOf(videos ?? []).map((p) => ({ name: `Open match: ${p.map((v) => v.video.name).join(" + ")}`, run: () => { go({ at: "matches" }); setOpen(p[0].video.id); } })),
    ...players.map((p) => ({ name: `Open player: ${p.name} (${p.teams.map((t) => t.team.name).join(", ")})`, run: () => go({ at: "player", key: p.key, team: null }) })),
    ...teams.map((t) => ({ name: `Open team: ${t.name}`, run: () => go({ at: "team", id: t.id, tab: "Recommendations" }) })),
    ...(current || place.at !== "matches" ? [{ name: "Go to the list of matches", run: () => go({ at: "matches" }) }] : []),
    { name: "Go to the players", run: () => go({ at: "players" }) },
    { name: "Go to the teams", run: () => go({ at: "teams" }) },
    { name: "Settings", run: () => go({ at: "settings" }) },
    ...(current
      ? ([["Play or pause", " "], ["Show or hide the ball", "b"], ["Show or hide people", "p"], ["Show or hide action labels", "a"], ["Show or hide court zones", "z"], ["Show or hide the court map", "m"], ["3D replay", "d"], ["Play rallies only", "o"], ["Loop", "l"], ["Add this moment to a playlist", "k"], ["Compare this moment", "c"]] as const).map(([name, key]) => ({ name, run: () => press(key) }))
      : []),
  ];
  const screen = () => {
    switch (place.at) {
      case "players":
        return <PlayersPage onOpen={(key) => go({ at: "player", key, team: null })} />;
      case "player":
        return <PlayerPage key={place.key} playerKey={place.key} team={place.team} onTeam={(team) => setPlace({ ...place, team })} onBack={() => go({ at: "players" })} onOpenMatch={(video) => { setReel(null); setOpen(video); }} play={playFrom("player")} />;
      case "teams":
        return <TeamsPage onOpen={(id) => go({ at: "team", id, tab: "Recommendations" })} />;
      case "team":
        return <Team key={place.id} id={place.id} tab={place.tab} onTab={(tab) => setPlace({ ...place, tab })} onBack={() => go({ at: "teams" })} play={playFrom("team")} />;
      case "settings":
        return <Settings onChange={refresh} />;
      case "matches":
        return (
          <Library
            videos={videos}
            error={error}
            onOpen={setOpen}
            onChange={refresh}
            onArrange={setArranging}
          />
        );
    }
  };
  return (
    <>
      <Frame place={current ? { at: "matches" } : place} go={go}>
        {current ? (
          <Match
            // Videos of one match play on into each other, so the screen stays.
            key={current.group ? `group${current.group.id}` : current.video.id}
            entry={current}
            parts={parts}
            onArrange={() => setArranging(parts.map((e) => e.video.id))}
            covered={!!arranging}
            reel={reel}
            setReel={setReel}
            goTo={setOpen}
            onReturn={leave}
            pinned={pinned}
            compare={(now) => (now && pinned ? setComparing([pinned, now]) : setPinned(now))}
            backTo={from}
            onBack={() => (from === "matches" ? go({ at: "matches" }) : leave())}
          />
        ) : (
          screen()
        )}
      </Frame>
      {arranging && videos && (
        <Arrange
          videos={videos}
          chosen={arranging}
          onSaved={refresh}
          onClose={arranged}
        />
      )}
      {comparing && <Compare clips={comparing} videos={videos ?? []} onClose={() => setComparing(null)} />}
      <Shell commands={commands} />
    </>
  );
}
