// SPDX-License-Identifier: GPL-3.0-or-later
// Right column above the edit controls: histogram, the two clipping switches, the EXIF line and "Why this look".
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

export function Info({ s }: { s: Session }) {
  const { view } = s;
  const exif = exifLine(s.meta);
  return (
    <div className="flex flex-col gap-2">
      <Histogram bins={s.api.histogram} />
      <label className="flex items-center gap-2">
        <input type="checkbox" role="switch" checked={view.clipH} onChange={(e) => s.setView({ clipH: e.target.checked })} />
        Highlight clipping
      </label>
      <label className="flex items-center gap-2">
        <input type="checkbox" role="switch" checked={view.clipS} onChange={(e) => s.setView({ clipS: e.target.checked })} />
        Shadow clipping
      </label>
      <p aria-label="Camera settings" className="text-sm text-rf-muted">
        {exif}
      </p>
      <section aria-label="Why this look" className="flex flex-col gap-1">
        <b>Why this look</b>
        {s.parts.length === 0 ? (
          <p className="text-sm text-rf-muted">Not set by Auto.</p>
        ) : (
          <dl className="text-sm">
            {s.parts.map(([title, lines]) => (
              <div key={title}>
                <dt className="font-bold">{title}</dt>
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
