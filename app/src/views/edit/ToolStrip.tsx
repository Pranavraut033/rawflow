// SPDX-License-Identifier: GPL-3.0-or-later
// The 44 px tool rail: the presets drawer, Crop, Rotate, Flip, Level (a flyout) and the white balance picker (S10 §2.7.3).
import { Crop, FlipHorizontal2, FlipVertical2, Layers, Pipette, RotateCcw, RotateCw, Ruler } from "lucide-react";
import { useRef, useState } from "react";
import { IconButton } from "../../components/IconButton";
import { floating } from "../../components/ui";
import { readGeometry, withGeometry } from "../../state/doc";
import type { Session } from "./session";

export function ToolStrip({ s, drawer, onDrawer }: { s: Session; drawer: boolean; onDrawer(): void }) {
  const off = s.api.disabled !== null;
  const { view } = s;
  const [level, setLevel] = useState(false);
  const touched = useRef(false);
  const straighten = readGeometry(s.api.doc).straighten ?? 0;
  /** Release: one commit for the whole drag (S05 §3.1). */
  const release = () => {
    if (!touched.current) return;
    touched.current = false;
    s.commit(s.api.doc, "edit");
  };
  const sep = <hr className="my-1 w-5 border-rf-line" aria-hidden="true" />;
  return (
    <div
      role="toolbar"
      aria-label="Tools"
      aria-orientation="vertical"
      className="relative flex w-11 flex-col items-center gap-1 border-r border-rf-line bg-rf-surface py-2"
    >
      <IconButton icon={Layers} label="Presets drawer" aria-pressed={drawer} onClick={onDrawer} />
      {sep}
      <IconButton
        icon={Crop}
        label="Crop"
        action="tool.crop"
        aria-pressed={view.cropping}
        disabled={off}
        onClick={() => s.setView((v) => ({ cropping: !v.cropping, picking: false }))}
      />
      <IconButton icon={RotateCcw} label="Rotate left" action="photo.rotate_left" disabled={off} onClick={() => s.rotate(-1)} />
      <IconButton icon={RotateCw} label="Rotate right" action="photo.rotate_right" disabled={off} onClick={() => s.rotate(1)} />
      <IconButton icon={FlipHorizontal2} label="Flip horizontal" disabled={off} onClick={() => s.flip("flip_h")} />
      <IconButton icon={FlipVertical2} label="Flip vertical" disabled={off} onClick={() => s.flip("flip_v")} />
      <IconButton icon={Ruler} label="Level" aria-pressed={level} disabled={off} onClick={() => setLevel(!level)} />
      {level && (
        <label className={`${floating} absolute top-[188px] left-12 z-20 flex w-56 items-center gap-2 px-2.5 py-1.5`}>
          <span className="text-rf-muted">Straighten</span>
          <input
            type="range"
            min={-45}
            max={45}
            step={0.1}
            value={straighten}
            disabled={off}
            aria-valuetext={`${straighten.toFixed(1)} degrees`}
            className="h-4 min-w-0 flex-1 accent-rf-accent"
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
          <output className="w-9 text-right tabular-nums">{straighten.toFixed(1)}°</output>
        </label>
      )}
      <IconButton
        icon={Pipette}
        label="White balance picker"
        action="tool.wb_picker"
        aria-pressed={view.picking}
        disabled={off}
        onClick={() => s.setView((v) => ({ picking: !v.picking, cropping: false }))}
      />
    </div>
  );
}
