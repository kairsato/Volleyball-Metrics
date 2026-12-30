/** A table that can be put in order by any column, and split into groups. */
import { type ReactNode, useState } from "react";
import { many } from "./skills";

export type Column<T> = {
  name: string;
  /** What it is put in order by; nothing goes last either way. */
  of: (row: T) => string | number | null;
  /** What it shows, if not that. */
  show?: (row: T) => ReactNode;
  /** What it says for a whole group. */
  total?: (rows: T[]) => ReactNode;
};
/** `each` is what one row and several are within such a group, if not what they are in the table. */
export type Grouping<T> = { name: string; of: (row: T) => string; each?: [one: string, several: string] };

type Order = { by: string; down: boolean } | null;
/** How each table was last left, so that coming back from a video finds it again. */
const left = new Map<string, { group: string; order: Order }>();

/** `rows` come in the order to show them in until a column is chosen. The first of `groups` is used to start with. */
export function SortTable<T>({ title, note, one, several, rows, columns, groups, keyOf }: {
  title: string; note?: string;
  /** What a row is, for counting them. */
  one: string; several: string;
  rows: T[]; columns: Column<T>[]; groups: Grouping<T>[]; keyOf: (row: T) => string;
}) {
  const [{ group, order }, setHow] = useState(() => left.get(title) ?? { group: groups[0]?.name ?? "", order: null as Order });
  const choose = (next: { group?: string; order?: Order }) => {
    const how = { group, order, ...next };
    left.set(title, how);
    setHow(how);
  };
  const grouping = groups.find((g) => g.name === group);
  // What the groups are of is said over them already.
  const shown = columns.filter((c) => c.name !== grouping?.name);
  const by = shown.find((c) => c.name === order?.by);
  const sorted = by ? [...rows].sort((a, b) => {
    const [x, y] = [by.of(a), by.of(b)];
    if (x == null || x === "" || y == null || y === "") return Number(x == null || x === "") - Number(y == null || y === "");
    const way = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y), undefined, { numeric: true });
    return order!.down ? -way : way;
  }) : rows;
  const names = grouping ? [...new Set(rows.map(grouping.of))].sort((a, b) => a.localeCompare(b, undefined, { numeric: true })) : [];
  const head = Math.max(1, shown.findIndex((c) => c.total));
  /** Words start from A and figures from the highest. */
  const sort = (c: Column<T>) => choose({ order: { by: c.name, down: by === c ? !order!.down : rows.some((r) => typeof c.of(r) === "number") } });
  const line = (r: T) => (
    <tr key={keyOf(r)}>{shown.map((c) => <td key={c.name}>{c.show ? c.show(r) : (c.of(r) || c.of(r) === 0 ? c.of(r) : "–")}</td>)}</tr>
  );
  return (
    <section className="card overflow-x-auto" aria-label={title}>
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <h2 className="heading mr-auto">{title}</h2>
        {groups.length > 0 && (
          <label className="no-print flex items-center gap-1.5 text-sm text-dim">
            Group by
            <select className="button" aria-label={`Group ${title.toLowerCase()} by`} value={grouping?.name ?? ""} onChange={(e) => choose({ group: e.target.value })}>
              {groups.map((g) => <option key={g.name} value={g.name}>{g.name}</option>)}
              <option value="">Nothing</option>
            </select>
          </label>
        )}
      </div>
      {note && <p className="mb-2 text-xs text-dim">{note}</p>}
      <table className="data text-sm">
        <thead>
          <tr>
            {shown.map((c) => (
              <th key={c.name} aria-sort={by === c ? (order!.down ? "descending" : "ascending") : undefined}>
                <button className="cursor-pointer uppercase" title={`Sort by ${c.name.toLowerCase()}`} onClick={() => sort(c)}>
                  {c.name}{by === c ? (order!.down ? " ▾" : " ▴") : ""}
                </button>
              </th>
            ))}
          </tr>
        </thead>
        {grouping ? names.map((name) => {
          const mine = sorted.filter((r) => grouping.of(r) === name);
          return (
            <tbody key={name}>
              <tr className="group-row">
                <th scope="rowgroup" colSpan={head}>{name} <span className="font-normal text-dim">· {many(mine.length, ...(grouping.each ?? ([one, several] as const)))}</span></th>
                {shown.slice(head).map((c) => <td key={c.name}>{c.total?.(mine)}</td>)}
              </tr>
              {mine.map(line)}
            </tbody>
          );
        }) : <tbody>{sorted.map(line)}</tbody>}
      </table>
    </section>
  );
}
