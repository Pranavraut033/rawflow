// SPDX-License-Identifier: GPL-3.0-or-later
// The 44 px tool rail: Crop, Rotate, Flip, Level (a flyout) and the white balance picker (S10 §2.7.3).
import { Crop, FlipHorizontal2, FlipVertical2, Pipette, RotateCcw, RotateCw, Ruler } from "lucide-react";
import { IconButton } from "../../components/IconButton";
import { floating } from "../../components/ui";
import { Slider } from "./panel/Slider";
import type { Session } from "./session";

export function ToolStrip({ s }: { s: Session }) {
  const off = s.api.disabled !== null;
  const { view } = s;
  const level = view.levelling;
  const setLevel = (on: boolean) => s.setView({ levelling: on });
  return (
    <div
      role="toolbar"
      aria-label="Tools"
      aria-orientation="vertical"
      className="relative flex w-11 flex-col items-center gap-1 border-r border-rf-line bg-rf-surface py-2"
    >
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
        <div className={`${floating} absolute top-[152px] left-12 z-20 w-[26rem] px-2.5 py-1.5`}>
          {/* The panel's slider: typed value, 0.1° per arrow, ⇧ for 1°, one commit per gesture (S05 §3.1). */}
          <Slider spec={{ id: "geometry.straighten", usageId: "geometry.straighten", label: "Straighten", range: [-45, 45], step: 0.1 }} disabled={off} />
        </div>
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
