// SPDX-License-Identifier: GPL-3.0-or-later
// Undo, Redo, Before / After, the zoom controls (magnifier −, zoom %, +) and the progress of a batch with Cancel (S10 §2.7.3), in the shell's top bar.
import { Columns2, Redo2, Undo2, ZoomIn, ZoomOut } from "lucide-react";
import { InBar } from "../../components/BarSlot";
import { IconButton } from "../../components/IconButton";
import { Progress } from "../../components/Progress";
import { useApi } from "../../ipc/client";
import { useApp } from "../../state/app";
import type { Session } from "./session";

const LABELS: Record<string, string> = { paste_batch: "Pasting…", apply_preset_batch: "Applying…", auto_batch: "Auto…" };

export function TopBar({ s }: { s: Session }) {
  const { commands } = useApi();
  const { jobs } = useApp();
  const off = s.api.disabled !== null;
  const batch = Object.values(jobs).find((j) => j.kind in LABELS);
  return (
    <InBar>
      <div role="toolbar" aria-label="Edit" className="flex items-center gap-1">
        <IconButton icon={Undo2} label="Undo" action="edit.undo" disabled={off} onClick={() => s.step("undo")} />
        <IconButton icon={Redo2} label="Redo" action="edit.redo" disabled={off} onClick={() => s.step("redo")} />
        <IconButton
          icon={Columns2}
          label="Before / After"
          action="view.split"
          aria-pressed={s.view.split}
          disabled={s.status === "none"}
          onClick={() => s.setView((v) => ({ split: !v.split }))}
        />
        <span className="mx-1 h-[18px] w-px bg-rf-line" aria-hidden="true" />
        <IconButton icon={ZoomOut} label="Zoom out" action="view.zoom_out" disabled={s.status === "none" || s.view.zoom === "fit"} onClick={s.zoomOut} />
        <button
          type="button"
          className="min-h-7 min-w-12 rounded-md px-1.5 text-center tabular-nums text-rf-text hover:bg-rf-line disabled:opacity-50"
          aria-label={`Zoom ${s.view.zoom === "fit" ? "to fit" : `${Math.round(s.view.zoom * 100)} %`}, switch fit and 100 %`}
          title="Fit ↔ 100 % (Z) · ⌘-scroll or pinch to zoom, scroll to pan"
          disabled={s.status === "none"}
          onClick={s.zoomToggle}
        >
          {s.view.zoom === "fit" ? "Fit" : `${Math.round(s.view.zoom * 100)}%`}
        </button>
        <IconButton icon={ZoomIn} label="Zoom in" action="view.zoom_in" disabled={s.status === "none"} onClick={s.zoomIn} />
        {batch && (
          <Progress label={LABELS[batch.kind] ?? "Working…"} progress={batch} onCancel={() => commands.jobCancel({ job: batch.job }).catch(() => {})} />
        )}
      </div>
    </InBar>
  );
}
