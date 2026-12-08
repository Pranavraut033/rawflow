// SPDX-License-Identifier: GPL-3.0-or-later
import type { Item } from "../bindings/Item";
import { useApi } from "../ipc/client";
import { useApp } from "../state/app";
import { itemId } from "../state/doc";
import { Progress } from "./Progress";
import { btn } from "./ui";

/** "Export…" for one photo; the job itself runs in the app state, so this only shows it. */
export function ExportControl({ item }: { item: Item | null }) {
  const { commands } = useApi();
  const { jobs, exportState, exportPhoto } = useApp();
  const busy = exportState?.busy ?? false;
  const jobId = exportState?.jobId ?? null;
  const progress = jobId === null ? undefined : jobs[jobId];
  // The message belongs to the photo it was about; another photo starts clean.
  const msg = item && exportState?.itemId === itemId(item) ? exportState.msg : null;

  return (
    <div className="flex flex-wrap items-center gap-2">
      <button type="button" className={btn} disabled={!item || busy} onClick={() => item && exportPhoto(item)}>
        Export…
      </button>
      {busy && progress && jobId !== null && (
        <Progress
          label="Exporting…"
          progress={progress}
          onCancel={() => commands.jobCancel({ job: jobId }).catch(() => {})}
        />
      )}
      {busy && !progress && <span>Exporting…</span>}
      <p role="status">{msg && !msg.alert ? msg.text : ""}</p>
      <p role="alert">{msg?.alert ? msg.text : ""}</p>
    </div>
  );
}
