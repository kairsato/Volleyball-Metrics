import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Flight } from "./bindings/Flight";
import type { Rally } from "./bindings/Rally";
import type { Scene } from "./bindings/Scene";
import { type Camera, TEAM_COLOURS, frame, useTeamName, useTeamSide } from "./teams";

type V = [number, number, number];
/** Where the eye is: turned about the court's middle and raised, in radians. */
type View = { turn: number; rise: number };

/** The views to choose from. All are turned from where the camera stands, so that the first is the picture's own. */
const views = (camera: Camera | null): [string, View][] => {
  const { turn } = frame(camera);
  return [
    ["Camera", { turn, rise: 0.35 }],
    ["Side", { turn: turn + Math.PI / 2, rise: 0.2 }],
    ["Above", { turn, rise: 1.45 }],
  ];
};

/** Re-read the camera when detection completes or the calibration changes. */
export function useCamera(id: number, revision: string) {
  const [camera, setCamera] = useState<Camera | null>(null);
  useEffect(() => {
    let live = true;
    void api.scene(id, 0, 1).then(
      (s) => { if (live) setCamera(s.camera); },
      () => { if (live) setCamera(null); },
    );
    return () => {
      live = false;
    };
  }, [id, revision]);
  return camera;
}
const MIDDLE: V = [4.5, 9, 1.5];
const FAR = 30;

/** The ball's height and place `t` seconds into a flight, as the fit has it. */
export function along(f: Flight, t: number): V {
  const p: V = [...f.start];
  const v: V = [...f.velocity];
  const pull = (u: V): V => {
    const k = f.drag * Math.hypot(...u);
    return [f.spin[0] - k * u[0], f.spin[1] - k * u[1], f.spin[2] - 9.81 - k * u[2]];
  };
  for (let done = 0; done < t - 1e-9; ) {
    const dt = Math.min(1 / 60, t - done);
    const a = pull(v);
    const half: V = [v[0] + (a[0] * dt) / 2, v[1] + (a[1] * dt) / 2, v[2] + (a[2] * dt) / 2];
    const b = pull(half);
    for (let i = 0; i < 3; i++) {
      p[i] += half[i] * dt;
      v[i] += b[i] * dt;
    }
    done += dt;
  }
  return p;
}

function project(view: View, width: number, height: number) {
  const [sin, cos] = [Math.sin(view.turn), Math.cos(view.turn)];
  const [up, level] = [Math.sin(view.rise), Math.cos(view.rise)];
  const zoom = Math.min(width, height * 1.6) * 1.5;
  return (p: V): [number, number, number] => {
    const [x, y, z] = [p[0] - MIDDLE[0], p[1] - MIDDLE[1], p[2] - MIDDLE[2]];
    const across = x * cos - y * sin;
    const forward = x * sin + y * cos;
    const depth = forward * level - z * up + FAR;
    const above = z * level + forward * up;
    const s = zoom / Math.max(depth, 1);
    return [width / 2 + across * s, height / 2 - above * s, s];
  };
}

type Spot = Scene["spots"][number];

/** Where each person is at `ms`: moving from one spot to the next if the scene says to, else at the nearest. */
function placed(scene: Scene | null, ms: number): Spot[] {
  const before = new Map<number, Spot>();
  const after = new Map<number, Spot>();
  for (const s of scene?.spots ?? []) {
    const side = s.t_ms <= ms ? before : after;
    const had = side.get(s.person);
    if (!had || Math.abs(s.t_ms - ms) < Math.abs(had.t_ms - ms)) side.set(s.person, s);
  }
  return [...new Set([...before.keys(), ...after.keys()])].flatMap((person) => {
    const [a, b] = [before.get(person), after.get(person)];
    const near = !a ? b! : !b || ms - a.t_ms <= b.t_ms - ms ? a : b;
    // Spots come a tenth of a second apart where someone can be followed.
    if (scene!.glide && a && b && b.t_ms - a.t_ms <= 150) {
      const w = (ms - a.t_ms) / (b.t_ms - a.t_ms);
      return [{ ...near, x: a.x + (b.x - a.x) * w, y: a.y + (b.y - a.y) * w }];
    }
    return Math.abs(near.t_ms - ms) < 400 ? [near] : [];
  });
}

/** Said under the 3D view and the map when some of those shown are guesses. */
const GUESSED = "Faded: not seen, shown where they probably are.";

function paint(g: CanvasRenderingContext2D, view: View, scene: Scene | null, rally: Rally, ms: number) {
  const { width, height } = g.canvas;
  const at = project(view, width, height);
  const line = (points: V[], colour: string, wide = 1, dash: number[] = []) => {
    g.beginPath();
    points.forEach((p, i) => {
      const [x, y] = at(p);
      if (i) g.lineTo(x, y);
      else g.moveTo(x, y);
    });
    g.strokeStyle = colour;
    g.lineWidth = wide;
    g.setLineDash(dash);
    g.stroke();
    g.setLineDash([]);
  };
  g.fillStyle = "#111317";
  g.fillRect(0, 0, width, height);
  const floor: V[] = [[0, 0, 0], [9, 0, 0], [9, 18, 0], [0, 18, 0], [0, 0, 0]];
  line(floor, "#cfd5de", 1.5);
  for (const y of [6, 9, 12]) line([[0, y, 0], [9, y, 0]], "#6b7280");
  const net = scene?.net_m ?? 2.43;
  line([[0, 9, net], [9, 9, net]], "#eceef1", 2);
  line([[0, 9, net - 1], [9, 9, net - 1]], "#6b7280");
  for (const x of [0, 9]) line([[x, 9, 0], [x, 9, net]], "#6b7280");

  for (const s of placed(scene, ms)) {
    const colour = s.team === 2 ? TEAM_COLOURS[1] : TEAM_COLOURS[0];
    g.globalAlpha = s.predicted ? 0.4 : 1;
    line([[s.x, s.y, 0], [s.x, s.y, 1.8]], colour, 4);
    const [x, y, size] = at([s.x, s.y, 1.95]);
    g.beginPath();
    // Team 2's heads are square, so that colour isn't the only difference.
    if (s.team === 2) g.rect(x - size * 0.14, y - size * 0.14, size * 0.28, size * 0.28);
    else g.arc(x, y, size * 0.16, 0, 7);
    // A guess is an outline, so that it isn't only its paleness that says so.
    if (s.predicted) {
      g.strokeStyle = colour;
      g.lineWidth = 2;
      g.stroke();
    } else {
      g.fillStyle = colour;
      g.fill();
    }
    g.globalAlpha = 1;
  }

  for (const t of rally.touches) {
    const f = t.flight;
    if (!f) continue;
    const points = Array.from({ length: 31 }, (_, i) => along(f, (f.duration_s * i) / 30));
    const passed = ms >= t.t_ms;
    // Dashed until the ball has been there: every path here is an estimate.
    line(points, "#ffd84d", passed ? 2 : 1, passed ? [] : [3, 4]);
    const since = (ms - t.t_ms) / 1000;
    if (since >= 0 && since <= f.duration_s) {
      const ball = along(f, since);
      line([[ball[0], ball[1], 0], ball], "#ffd84d", 1, [2, 3]);
      const [x, y, size] = at(ball);
      g.beginPath();
      g.arc(x, y, Math.max(3, size * 0.11), 0, 7);
      g.fillStyle = "#ffd84d";
      g.fill();
    }
  }
}

/** Says which team is which: a mark in the team's colour and shape, its name and where it is in the picture. */
export function TeamKey({ className = "" }: { className?: string }) {
  const name = useTeamName();
  const side = useTeamSide();
  return (
    <ul className={`flex flex-wrap gap-x-3 ${className}`} aria-label="Teams">
      {[1, 2].map((team) => (
        <li key={team} className="flex items-center gap-1 whitespace-nowrap">
          <svg viewBox="-1 -1 2 2" className="size-2.5" aria-hidden="true">
            {team === 2 ? <rect x={-0.85} y={-0.85} width={1.7} height={1.7} fill={TEAM_COLOURS[1]} /> : <circle r={0.95} fill={TEAM_COLOURS[0]} />}
          </svg>
          {name(team)}
          {side(team) && <span className="opacity-70">· {side(team)}</span>}
        </li>
      ))}
    </ul>
  );
}

/** Where everyone is at `ms`, seen from above and turned to match the picture: the net is where it is in the video. */
export function LiveMap({ id, rally, ms, stamp }: { id: number; rally: Rally | undefined; ms: number; stamp: number }) {
  const scene = useScene(id, rally, stamp);
  const camera = scene?.camera ?? null;
  const at = frame(camera).at;
  const shown = placed(scene, ms);
  // The picture's "up" is away from the camera, so down the screen is minus that.
  const point = (x: number, y: number): [number, number] => {
    const [across, away] = at(x, y);
    return [across, -away];
  };
  const corners = [point(0, 0), point(9, 0), point(9, 18), point(0, 18)];
  const xs = corners.map((c) => c[0]);
  const ys = corners.map((c) => c[1]);
  const [left, right, top, bottom] = [Math.min(...xs) - 1.7, Math.max(...xs) + 1.7, Math.min(...ys) - 1.7, Math.max(...ys) + 3];
  const width = right - left;
  const line = (a: [number, number], b: [number, number], more = {}) => <line x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} {...more} />;
  return (
    <section
      className="pointer-events-none absolute bottom-2 left-2 rounded bg-black/75 p-1 text-white"
      style={{ width: width > 14 ? "min(15rem, 45%)" : "min(9rem, 30%)" }}
      aria-label="Court map"
      data-testid="map"
    >
      <svg viewBox={`${left} ${top} ${width} ${bottom - top}`} className="w-full">
        <g fill="none" stroke="#cfd5de" strokeWidth={0.1}>
          <polygon points={corners.map((c) => c.join(",")).join(" ")} />
          {line(point(0, 9), point(9, 9), { strokeWidth: 0.25 })}
          {line(point(0, 6), point(9, 6), { opacity: 0.5 })}
          {line(point(0, 12), point(9, 12), { opacity: 0.5 })}
        </g>
        {/* Which way the camera looks from. */}
        <text x={(left + right) / 2} y={bottom - 0.6} fontSize={1.1} textAnchor="middle" fill="#cfd5de" opacity={0.8}>▲ camera</text>
        {shown.map((s) => {
          const [x, y] = point(Math.min(10.2, Math.max(-1.2, s.x)), Math.min(19.7, Math.max(-1.7, s.y)));
          // Team 2 is square, so that colour isn't the only difference.
          const colour = TEAM_COLOURS[s.team === 2 ? 1 : 0];
          const look = s.predicted ? { fill: "none", stroke: colour, strokeWidth: 0.18, opacity: 0.6 } : { fill: colour };
          return s.team === 2 ? (
            <rect key={s.person} x={x - 0.4} y={y - 0.4} width={0.8} height={0.8} {...look} />
          ) : (
            <circle key={s.person} cx={x} cy={y} r={0.45} {...look} />
          );
        })}
      </svg>
      <TeamKey className="px-1 text-[10px] leading-tight" />
      {shown.some((s) => s.predicted) && <p className="px-1 text-[10px] leading-tight opacity-70">{GUESSED}</p>}
      {!rally && <p className="text-center text-xs">Shown during rallies</p>}
    </section>
  );
}

/** Where the players were through a rally, read once. */
function useScene(id: number, rally: Rally | undefined, stamp: number) {
  const [scene, setScene] = useState<Scene | null>(null);
  // Another rally starts empty; the same one read again keeps what it shows meanwhile.
  useEffect(() => setScene(null), [id, rally?.from_ms, rally?.to_ms]);
  useEffect(() => {
    let live = true;
    if (rally) void api.scene(id, rally.from_ms - 1000, rally.to_ms + 1000).then((s) => live && setScene(s));
    return () => {
      live = false;
    };
  }, [id, rally?.from_ms, rally?.to_ms, stamp]);
  return scene;
}

/** The rally at `ms` redrawn in metres, from any side. */
export function Replay({ id, rally, ms, stamp }: { id: number; rally: Rally | undefined; ms: number; stamp: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const scene = useScene(id, rally, stamp);
  const camera = scene?.camera ?? null;
  const choices = views(camera);
  /** What the user turned it to; until then it looks the way the camera does. */
  const [turned, setView] = useState<View | null>(null);
  const view = turned ?? choices[0][1];
  const drag = useRef<[number, number] | null>(null);

  useEffect(() => {
    const c = canvas.current;
    if (c && rally) paint(c.getContext("2d")!, view, scene, rally, ms);
  });

  const measured = rally?.touches.filter((t) => t.flight).length ?? 0;
  const turn = (by: number, rise: number) =>
    setView({ turn: view.turn + by, rise: Math.min(1.5, Math.max(0.02, view.rise + rise)) });
  return (
    <section className="absolute bottom-2 right-2 w-[min(28rem,60%)] rounded-xl border border-line bg-panel p-1" aria-label="3D replay">
      {!rally ? (
        <p className="p-2 text-xs text-dim">Play or choose a rally to see it in 3D.</p>
      ) : (
        <>
          <canvas
            ref={canvas}
            width={640}
            height={400}
            className="w-full cursor-grab touch-none"
            tabIndex={0}
            aria-label="The rally in 3D. Drag, or use the arrow keys, to turn it."
            onPointerDown={(e) => {
              drag.current = [e.clientX, e.clientY];
              e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerUp={() => (drag.current = null)}
            onPointerMove={(e) => {
              if (!drag.current) return;
              turn((e.clientX - drag.current[0]) * 0.01, (e.clientY - drag.current[1]) * 0.008);
              drag.current = [e.clientX, e.clientY];
            }}
            onKeyDown={(e) => {
              const by = { ArrowLeft: [-0.1, 0], ArrowRight: [0.1, 0], ArrowUp: [0, 0.08], ArrowDown: [0, -0.08] }[e.key];
              if (!by) return;
              turn(by[0], by[1]);
              e.preventDefault();
              e.stopPropagation();
            }}
          />
          <div className="flex items-center gap-1 text-xs">
            {choices.map(([name, v]) => (
              <button key={name} className="button" onClick={() => setView(v)}>{name}</button>
            ))}
            <span className="ml-auto text-dim">
              {measured === 0 ? "No ball path could be worked out." : `${measured} of ${rally.touches.length} paths, estimated`}
            </span>
          </div>
          <TeamKey className="px-1 pt-1 text-xs" />
          {placed(scene, ms).some((s) => s.predicted) && <p className="px-1 text-xs text-dim">{GUESSED}</p>}
        </>
      )}
    </section>
  );
}
