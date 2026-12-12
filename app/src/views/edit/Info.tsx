// SPDX-License-Identifier: GPL-3.0-or-later
// The top of Fine-tune: histogram, the two clipping switches and the EXIF line ("Why this look" is the Auto card in LookPanel).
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
    </div>
  );
}
