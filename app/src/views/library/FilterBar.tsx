// SPDX-License-Identifier: GPL-3.0-or-later
// Above the grid: filter chips (toggle buttons, no counts), the result count, sort and the thumbnail size (S10 §2.7.2).
import { CircleCheck, CircleX, Pencil, Star, Upload, type LucideIcon } from "lucide-react";
import { useState } from "react";
import type { Sort } from "../../bindings/Sort";
import { chipBtn, field } from "../../components/ui";
import { useApp, type LibView } from "../../state/app";

const control = `${field} h-6 text-xs`;

type Chip = "kept" | "rejected" | "edited" | "exported";
const CHIPS: Array<[Chip, LucideIcon, string]> = [
  ["kept", CircleCheck, "Kept"],
  ["rejected", CircleX, "Rejected"],
  ["edited", Pencil, "Edited"],
  ["exported", Upload, "Exported"],
];

export function FilterBar({ size, onSize }: { size: number; onSize(n: number): void }) {
  const { items, lib, setLib } = useApp();
  /** The rating the "★ ≥ n" chip switches on; the menu beside it changes it. */
  const [stars, setStars] = useState(3);
  // A smart list sets these terms itself; the chip would say one thing and the query another.
  const taken: Partial<Record<Chip, boolean>> = {
    edited: lib.smart === "unedited" || lib.smart === "unexported",
    exported: lib.smart === "unexported",
  };
  const n = items.length;
  return (
    <div className="flex items-center gap-1.5 overflow-x-auto border-b border-rf-line bg-rf-surface px-2 py-1.5 [&>*]:shrink-0">
      {CHIPS.map(([id, Icon, label]) => (
        <button
          key={id}
          type="button"
          className={chipBtn}
          aria-pressed={lib[id]}
          disabled={taken[id]}
          onClick={() => setLib({ [id]: !lib[id] } as Partial<LibView>)}
        >
          <Icon size={12} aria-hidden="true" />
          {label}
        </button>
      ))}
      <button
        type="button"
        className={chipBtn}
        aria-label={`Rating ≥ ${lib.minRating > 0 ? lib.minRating : stars}`}
        aria-pressed={lib.minRating > 0}
        onClick={() => setLib({ minRating: lib.minRating > 0 ? 0 : stars })}>
        <Star size={12} aria-hidden="true" />≥ {lib.minRating > 0 ? lib.minRating : stars}
      </button>
      <select
        aria-label="Minimum rating"
        className={control}
        value={lib.minRating}
        onChange={(e) => {
          const r = Number(e.target.value);
          if (r > 0) setStars(r);
          setLib({ minRating: r });
        }}
      >
        <option value={0}>★ any rating</option>
        {[1, 2, 3, 4, 5].map((r) => (
          <option key={r} value={r}>
            ★ ≥ {r}
          </option>
        ))}
      </select>
      <b className="ml-1 whitespace-nowrap text-xs font-semibold text-rf-muted">
        {n} photo{n === 1 ? "" : "s"}
      </b>
      <span className="ml-auto flex shrink-0 items-center gap-2">
        <select aria-label="Sort by" className={control} value={lib.sort} onChange={(e) => setLib({ sort: e.target.value as Sort })}>
          <option value="capture_time">Capture time</option>
          <option value="name">Name</option>
          <option value="rating">Rating</option>
        </select>
        <select aria-label="Sort order" className={control} value={lib.descending ? "down" : "up"} onChange={(e) => setLib({ descending: e.target.value === "down" })}>
          <option value="up">Ascending</option>
          <option value="down">Descending</option>
        </select>
        <label className="flex items-center gap-1 whitespace-nowrap text-xs text-rf-muted">
          Size
          <input type="range" min={96} max={320} step={8} value={size} className="h-4 w-20 accent-rf-muted" onChange={(e) => onSize(Number(e.target.value))} />
        </label>
      </span>
    </div>
  );
}
