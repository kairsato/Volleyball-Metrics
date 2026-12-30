import type { Season } from "./bindings/Season";
import { pct, type Play } from "./charts";
import { Value } from "./Team";
import { many } from "./skills";

/** Fewest events before a player is called a weak passer or a main attacker. */
const ENOUGH = 3;

/**
 * One page on how to play against a team, from the matches of theirs that have
 * been counted.
 */
export function Scout({ data, play }: { data: Season; play: Play }) {
  const theirs = data.report.teams.find((t) => t.team === 1);
  if (!theirs || data.matches.length === 0) return <p className="text-sm text-dim">No match of this team has been counted yet.</p>;
  const players = data.report.players.filter((p) => p.team === 1);
  const passers = players.filter((p) => p.pass.of >= ENOUGH).sort((a, b) => (a.pass.value ?? 0) - (b.pass.value ?? 0));
  const attackers = players.filter((p) => p.attacking.attempts >= ENOUGH).sort((a, b) => b.attacking.attempts - a.attacking.attempts);
  const servers = players.filter((p) => p.serving.total >= ENOUGH && p.serving.aces.count > 0).sort((a, b) => b.serving.aces.count - a.serving.aces.count || (b.serving.aces.value ?? 0) - (a.serving.aces.value ?? 0));
  const attempts = players.reduce((n, p) => n + p.attacking.attempts, 0);
  const name = (key: number) => data.report.members.find((m) => m.key === key)?.name ?? "nobody named";
  const weakest = [...theirs.rotations].filter((r) => r.side_out.of >= ENOUGH).sort((a, b) => (a.side_out.value ?? 1) - (b.side_out.value ?? 1)).slice(0, 2);
  const options = [1, 2, 3, 4, 5, 6].map((rotation) => {
    const sets = theirs.setting.filter((s) => s.rotation === rotation);
    const count = new Map<number, number>();
    for (const s of sets) count.set(s.attacker, (count.get(s.attacker) ?? 0) + 1);
    const top = [...count].sort((a, b) => b[1] - a[1]).slice(0, 2);
    return { rotation, sets, top };
  });
  const none = <p className="text-dim">Too little to say yet.</p>;
  return (
    <div className="report flex flex-col gap-3 text-sm">
      <header className="flex flex-wrap items-center gap-2">
        <h1 className="mr-auto text-lg font-semibold">Game plan against {data.team.name}</h1>
        <button className="button no-print" onClick={() => window.print()}>Print or PDF</button>
      </header>
      <p className="text-xs text-dim">
        From {data.matches.length} {data.matches.length === 1 ? "match" : "matches"}, {data.report.rallies} rallies. Estimated from video by software; small
        samples say little, so each line gives its count.
      </p>

      <section className="card">
        <h2 className="mb-1 font-semibold">Serve at</h2>
        {passers.length === 0 ? none : (
          <ol className="list-decimal pl-5">
            {passers.slice(0, 3).map((p) => (
              <li key={p.key}>{p.name}: passes <Value label={`${p.name}: passes`} figure={p.pass} kind="rating" play={play} /></li>
            ))}
          </ol>
        )}
      </section>

      <section className="card">
        <h2 className="mb-1 font-semibold">Block and dig</h2>
        {attackers.length === 0 ? none : (
          <ol className="list-decimal pl-5">
            {attackers.slice(0, 3).map((p) => (
              <li key={p.key}>
                {p.name}: {p.attacking.attempts} of {attempts} attacks ({pct(attempts ? p.attacking.attempts / attempts : null)}), efficiency{" "}
                <Value label={`${p.name}: attacks`} figure={p.attacking.efficiency} kind="number" play={play} />
              </li>
            ))}
          </ol>
        )}
      </section>

      <section className="card">
        <h2 className="mb-1 font-semibold">Where the sets go, by rotation</h2>
        <ul>
          {options.map((o) => (
            <li key={o.rotation}>
              <span className="text-dim">Rotation {o.rotation}:</span>{" "}
              {o.sets.length < ENOUGH ? (
                <span className="text-dim">{o.sets.length} sets, too few</span>
              ) : (
                <button className="link" onClick={() => play(`Sets in rotation ${o.rotation}`, o.sets.map((s) => s.clip))}>
                  {o.top.map(([who, n]) => `${name(who)} ${n}/${o.sets.length}`).join(", ")}
                </button>
              )}
            </li>
          ))}
        </ul>
      </section>

      <section className="card">
        <h2 className="mb-1 font-semibold">Where they struggle</h2>
        {weakest.length === 0 ? none : (
          <ul>
            {weakest.map((r) => (
              <li key={r.rotation}>Rotation {r.rotation}: sides out <Value label={`Rotation ${r.rotation}: side-out`} figure={r.side_out} play={play} /></li>
            ))}
          </ul>
        )}
      </section>

      <section className="card">
        <h2 className="mb-1 font-semibold">Their serve</h2>
        <p>
          Aces <Value label="Their aces" figure={theirs.serving.aces} play={play} />, errors{" "}
          <Value label="Their serve errors" figure={theirs.serving.errors} play={play} />.
        </p>
        {servers.length > 0 && <p>Most aces: {servers.slice(0, 2).map((p) => `${p.name} (${p.serving.aces.count} in ${many(p.serving.total, "serve")})`).join(", ")}.</p>}
      </section>
    </div>
  );
}
