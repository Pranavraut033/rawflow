// SPDX-License-Identifier: GPL-3.0-or-later
// The tool strip: Crop, Rotate, Flip, the white balance picker and 1:1 (S10 §2.7.3).
import { useRef, useState } from "react";
import { btn, btnPrimary } from "../../components/ui";
import { readGeometry, withGeometry } from "../../state/doc";
import type { Session } from "./session";

export function ToolStrip({ s }: { s: Session }) {
  const off = s.api.disabled !== null;
  const { view } = s;
  const tool = (on: boolean) => (on ? btnPrimary : btn);
  const [level, setLevel] = useState(false);
  const touched = useRef(false);
  const straighten = readGeometry(s.api.doc).straighten ?? 0;
  /** Release: one commit for the whole drag (S05 §3.1). */
  const release = () => {
    if (!touched.current) return;
    touched.current = false;
    s.commit(s.api.doc, "edit");
  };
  return (
    <div role="toolbar" aria-label="Tools" aria-orientation="vertical" className="flex flex-col gap-2 border-r border-rf-line bg-rf-surface p-2">
      <button type="button" className={tool(view.cropping)} aria-pressed={view.cropping} disabled={off} onClick={() => s.setView((v) => ({ cropping: !v.cropping, picking: false }))}>
        Crop
      </button>
      <button type="button" className={btn} disabled={off} onClick={() => s.rotate(-1)}>
        Rotate left
      </button>
      <button type="button" className={btn} disabled={off} onClick={() => s.rotate(1)}>
        Rotate right
      </button>
      <button type="button" className={btn} disabled={off} onClick={() => s.flip("flip_h")}>
        Flip horizontal
      </button>
      <button type="button" className={tool(level)} aria-pressed={level} disabled={off} onClick={() => setLevel(!level)}>
        Level
      </button>
      {level && (
        <label className="flex flex-col text-sm">
          Straighten
          <input
            type="range"
            min={-45}
            max={45}
            step={0.1}
            value={straighten}
            disabled={off}
            aria-valuetext={`${straighten.toFixed(1)} degrees`}
            className="h-6 w-full accent-rf-accent"
            onChange={(e) => {
              touched.current = true;
              const v = Number(e.target.value);
              s.api.preview(withGeometry(s.api.doc, { straighten: v === 0 ? undefined : v }));
            }}
            onPointerUp={release}
            onPointerCancel={release}
            onKeyUp={release}
            onBlur={release}
          />
        </label>
      )}
      <button type="button" className={btn} disabled={off} onClick={() => s.flip("flip_v")}>
        Flip vertical
      </button>
      <button type="button" className={tool(view.picking)} aria-pressed={view.picking} disabled={off} onClick={() => s.setView((v) => ({ picking: !v.picking, cropping: false }))}>
        White balance picker
      </button>
      <button type="button" className={tool(view.zoom !== "fit")} aria-pressed={view.zoom !== "fit"} disabled={s.status === "none"} onClick={s.zoomToggle}>
        1:1
      </button>
    </div>
  );
}
