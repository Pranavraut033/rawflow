// SPDX-License-Identifier: GPL-3.0-or-later
// Undo, Redo, Before / After and the progress of a batch with Cancel (S10 §2.7.3).
import { Progress } from "../../components/Progress";
import { btn, btnPrimary } from "../../components/ui";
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
    <div role="toolbar" aria-label="Edit" className="flex items-center gap-2 border-b border-rf-line bg-rf-surface px-3 py-1">
      <button type="button" className={btn} disabled={off} onClick={() => s.step("undo")}>
        Undo
      </button>
      <button type="button" className={btn} disabled={off} onClick={() => s.step("redo")}>
        Redo
      </button>
      <button
        type="button"
        className={s.view.split ? btnPrimary : btn}
        aria-pressed={s.view.split}
        disabled={s.status === "none"}
        onClick={() => s.setView((v) => ({ split: !v.split }))}
      >
        Before / After
      </button>
      {batch && (
        <Progress label={LABELS[batch.kind] ?? "Working…"} progress={batch} onCancel={() => commands.jobCancel({ job: batch.job }).catch(() => {})} />
      )}
    </div>
  );
}
