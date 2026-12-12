// SPDX-License-Identifier: GPL-3.0-or-later
import { Download } from "lucide-react";
import type { Item } from "../bindings/Item";
import { useApi } from "../ipc/client";
import { useApp } from "../state/app";
import { itemId } from "../state/doc";
import { shortcutOf } from "./IconButton";
import { Progress } from "./Progress";
import { btnPrimary } from "./ui";

/** The primary Export button for one photo; the job itself runs in the app state, so this only shows it. */
export function ExportControl({ item }: { item: Item | null }) {
  const { commands } = useApi();
  const { jobs, exportState, exportPhoto } = useApp();
  const busy = exportState?.busy ?? false;
  const jobId = exportState?.jobId ?? null;
  const progress = jobId === null ? undefined : jobs[jobId];
  // The message belongs to the photo it was about; another photo starts clean.
  const msg = item && exportState?.itemId === itemId(item) ? exportState.msg : null;

  return (
    <div className="flex items-center gap-2">
      <p role="status" className="max-w-56 truncate text-xs text-rf-muted">
        {msg && !msg.alert ? msg.text : ""}
      </p>
      <p role="alert" className="max-w-56 truncate text-xs text-rf-danger">
        {msg?.alert ? msg.text : ""}
      </p>
      {busy && progress && jobId !== null && (
        <Progress label="Exporting…" progress={progress} onCancel={() => commands.jobCancel({ job: jobId }).catch(() => {})} />
      )}
      {busy && !progress && <span className="text-xs text-rf-muted">Exporting…</span>}
      <button
        type="button"
        className={btnPrimary}
        aria-label="Export…"
        title={`Export this photo  ${shortcutOf("go.export") ?? ""}`}
        disabled={!item || busy}
        onClick={() => item && exportPhoto(item)}
      >
        <Download size={14} strokeWidth={1.75} aria-hidden="true" />
        Export
      </button>
    </div>
  );
}
