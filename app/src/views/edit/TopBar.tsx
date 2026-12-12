// SPDX-License-Identifier: GPL-3.0-or-later
// Undo, Redo, Before / After and the progress of a batch with Cancel (S10 §2.7.3), in the shell's top bar.
import { Columns2, Redo2, Undo2 } from "lucide-react";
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
        {batch && (
          <Progress label={LABELS[batch.kind] ?? "Working…"} progress={batch} onCancel={() => commands.jobCancel({ job: batch.job }).catch(() => {})} />
        )}
      </div>
    </InBar>
  );
}
