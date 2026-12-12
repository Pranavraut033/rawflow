// SPDX-License-Identifier: GPL-3.0-or-later
// Right column above the edit controls: histogram, the two clipping switches, the EXIF line and "Why this look".
import { Layers } from "lucide-react";
import type { Meta } from "../../bindings/Meta";
import { Histogram } from "./Histogram";
import type { Session } from "./session";

/** "ILCE-6100 · 35 mm · f/1.8 · 1/250 s · ISO 100": only what the file has. */
export function exifLine(m: Meta | null): string {
  if (!m) return "";
  const shutter = m.shutter_s === null ? null : m.shutter_s >= 1 ? `${m.shutter_s} s` : `1/${Math.round(1 / m.shutter_s)} s`;
  return [
    m.camera ?? m.model,
    m.lens,
    m.focal_mm === null ? null : `${m.focal_mm} mm`,
    m.aperture === null ? null : `f/${m.aperture}`,
    shutter,
    m.iso === null ? null : `ISO ${m.iso}`,
  ]
    .filter((p) => p !== null && p !== "")
    .join(" · ");
}

export function Info({ s, look, onLook }: { s: Session; /** The preset's name, when the photo has one. */ look?: string; onLook(): void }) {
  const { view } = s;
  const exif = exifLine(s.meta);
  const strength = s.api.doc.strength ?? 1;
  const toggle = "flex items-center gap-1 text-rf-muted";
  return (
    <div className="flex flex-col border-b border-rf-line">
      <div className="px-2 pt-2">
        <Histogram bins={s.api.histogram} />
      </div>
      <div className="flex items-center gap-3 px-2.5 py-1 text-xs">
        <label className={toggle}>
          <input
            type="checkbox"
            role="switch"
            aria-label="Highlight clipping"
            className="size-3.5 accent-rf-accent"
            checked={view.clipH}
            onChange={(e) => s.setView({ clipH: e.target.checked })}
          />
          Highlights
        </label>
        <label className={toggle}>
          <input
            type="checkbox"
            role="switch"
            aria-label="Shadow clipping"
            className="size-3.5 accent-rf-accent"
            checked={view.clipS}
            onChange={(e) => s.setView({ clipS: e.target.checked })}
          />
          Shadows
        </label>
        <span className="ml-auto text-rf-muted" aria-hidden="true">
          clipping
        </span>
      </div>
      <p aria-label="Camera settings" className="truncate border-t border-rf-line px-2.5 py-1.5 text-xs text-rf-muted" title={exif}>
        {exif || "\u00a0"}
      </p>
      <section aria-label="Why this look" className="flex flex-col gap-1 border-t border-rf-line px-2.5 py-2">
        <button type="button" className="flex items-center gap-2 text-left" title="Open the presets drawer" onClick={onLook}>
          <Layers size={16} strokeWidth={1.75} aria-hidden="true" className="shrink-0 text-rf-muted" />
          <b className="min-w-0 flex-1 truncate font-semibold">{look ?? "No preset"}</b>
          {look && <span className="rounded-full border border-rf-line px-2 text-xs text-rf-muted">{Math.round(strength * 100)}%</span>}
        </button>
        {s.parts.length === 0 ? (
          <p className="text-xs text-rf-muted">Not set by Auto.</p>
        ) : (
          <dl className="text-xs text-rf-muted">
            {s.parts.map(([title, lines]) => (
              <div key={title}>
                <dt className="font-semibold text-rf-text">{title}</dt>
                {lines.map((l) => (
                  <dd key={l}>{l}</dd>
                ))}
              </div>
            ))}
          </dl>
        )}
      </section>
    </div>
  );
}
