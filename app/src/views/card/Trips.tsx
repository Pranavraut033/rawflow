// SPDX-License-Identifier: GPL-3.0-or-later
// The trip plan on the Import step (S13 §3.7 item 1): one row per trip the card holds, named, skipped or merged.
import { FoldVertical } from "lucide-react";
import type { PlannedTrip } from "../../bindings/PlannedTrip";
import type { TripSel } from "../../bindings/TripSel";
import { btn, field } from "../../components/ui";
import { plural } from "./parts";

/** A planned trip as the person edits it: `include` is its checkbox. */
export type TripRow = PlannedTrip & { include: boolean };

/** "2026-12-09" for one day, "2026-12-09 to 2026-12-12" for several: names the row when its name is edited. */
export const whenOf = (r: TripRow) => (r.start === r.end ? r.start : `${r.start} to ${r.end}`);

/** "already imported" when every file is in, "adds to existing trip" when the name is a trip, else "new trip". */
export function tagOf(r: TripRow, existing: ReadonlySet<string>): string {
  const files = r.photos + r.videos;
  if (files > 0 && r.already >= files) return "already imported";
  const name = r.name.trim();
  return name === r.joins || existing.has(name) ? "adds to existing trip" : "new trip";
}

/** Row `i` and the next become one: this row's start and name, the next row's end, the counts summed. */
export function mergeNext(rows: TripRow[], i: number): TripRow[] {
  const a = rows[i];
  const b = rows[i + 1];
  if (!a || !b) return rows;
  const both: TripRow = {
    ...a,
    end: b.end,
    photos: a.photos + b.photos,
    videos: a.videos + b.videos,
    bytes: a.bytes + b.bytes,
    already: a.already + b.already,
    include: a.include || b.include,
  };
  return [...rows.slice(0, i), both, ...rows.slice(i + 2)];
}

/** Why the selection cannot be imported, or null. `alert`: an error to fix, not just nothing chosen. */
export function problemOf(rows: TripRow[]): { text: string; alert: boolean } | null {
  const names = rows.filter((r) => r.include).map((r) => r.name.trim());
  if (names.length === 0) return { text: "Tick at least one trip to import.", alert: false };
  if (names.some((n) => n === "")) return { text: "Every trip to import needs a name.", alert: true };
  const twice = names.find((n, i) => names.indexOf(n) !== i);
  if (twice === undefined) return null;
  return { text: `Two trips to import are named "${twice}". Give one another name, or merge them.`, alert: true };
}

/** What the trip-wise import gets: the ticked rows, names trimmed. */
export const selectionOf = (rows: TripRow[]): TripSel[] =>
  rows.filter((r) => r.include).map((r) => ({ name: r.name.trim(), start: r.start, end: r.end }));

const tag = "shrink-0 whitespace-nowrap rounded-full border border-rf-line bg-rf-bg px-2 text-xs text-rf-muted";

export function TripRows({ rows, existing, onChange }: { rows: TripRow[]; existing: ReadonlySet<string>; onChange(rows: TripRow[]): void }) {
  const set = (i: number, patch: Partial<TripRow>) => onChange(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  return (
    <ul aria-label="Trips on the card" className="flex flex-col divide-y divide-rf-line rounded-lg border border-rf-line">
      {rows.map((r, i) => {
        const when = whenOf(r);
        return (
          // Keyed by the start day: it never changes while the name is typed, so the field keeps focus.
          <li key={r.start} className="flex min-w-0 items-center gap-2 px-2 py-1.5">
            {/* The box is small; its label cell makes the target 24 px. */}
            <label className="grid size-6 shrink-0 place-items-center">
              <input
                type="checkbox"
                className="size-4"
                aria-label={`Import the trip of ${when}`}
                checked={r.include}
                onChange={(e) => set(i, { include: e.target.checked })}
              />
            </label>
            <input
              type="text"
              className={`${field} min-w-0 flex-1`}
              aria-label={`Name of the trip of ${when}`}
              spellCheck={false}
              value={r.name}
              onChange={(e) => set(i, { name: e.target.value })}
            />
            <span className="shrink-0 whitespace-nowrap text-xs text-rf-muted">{when}</span>
            <span className={tag}>{tagOf(r, existing)}</span>
            <span className="shrink-0 whitespace-nowrap tabular-nums">
              {plural(r.photos, "photo")}
              {r.videos > 0 && `, ${plural(r.videos, "video")}`}
            </span>
            <button
              type="button"
              className={`${btn} shrink-0 whitespace-nowrap`}
              aria-label={`Merge with next (${when})`}
              disabled={i === rows.length - 1}
              onClick={() => onChange(mergeNext(rows, i))}
            >
              <FoldVertical size={14} aria-hidden="true" />
              Merge with next
            </button>
          </li>
        );
      })}
    </ul>
  );
}
