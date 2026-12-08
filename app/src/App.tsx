// SPDX-License-Identifier: GPL-3.0-or-later
import { ExportControl } from "./components/ExportControl";
import { Progress } from "./components/Progress";
import { btn, btnPrimary } from "./components/ui";
import { useApi } from "./ipc/client";
import { LatencyReadout } from "./perf/Readout";
import { AppProvider, useApp } from "./state/app";
import { Edit } from "./views/Edit";
import { Library } from "./views/Library";

const HELP = {
  library: "Arrow keys move · Enter or E opens Edit",
  edit: "← → change photo in the filmstrip · double-click or Backspace resets the slider · G opens the grid",
};

function Shell() {
  const { commands } = useApi();
  const { view, setView, items, selected, jobs, notice } = useApp();
  const reading = Object.values(jobs).find((j) => j.kind === "scan" || j.kind === "hash_pending");
  const tab = (v: typeof view) => (view === v ? btnPrimary : btn);
  return (
    <div className="grid h-full grid-rows-[auto_1fr_auto] bg-rf-bg text-rf-text">
      <header className="flex items-center gap-4 border-b border-rf-line bg-rf-surface px-3 py-1">
        <b>rawflow</b>
        <nav aria-label="Workspace" className="flex gap-2">
          <button type="button" className={tab("library")} aria-current={view === "library" ? "page" : undefined} onClick={() => setView("library")}>
            Library
          </button>
          <button type="button" className={tab("edit")} aria-current={view === "edit" ? "page" : undefined} onClick={() => setView("edit")}>
            Edit
          </button>
          <button type="button" className={btn} disabled>
            Export / Sync
          </button>
        </nav>
        {view === "edit" && <span>{items.length} photos</span>}
        <div className="ml-auto flex items-center gap-3">
          {reading && (
            <Progress
              label="Reading folder…"
              progress={reading}
              onCancel={() => commands.jobCancel({ job: reading.job }).catch(() => {})}
            />
          )}
          {view === "edit" && <ExportControl item={selected} />}
        </div>
      </header>
      <main className="min-h-0">{view === "library" ? <Library /> : <Edit />}</main>
      <footer className="flex flex-wrap gap-x-4 border-t border-rf-line bg-rf-surface px-3 py-1 text-sm">
        <span aria-live="polite" className="text-rf-muted">{HELP[view]}</span>
        <span role="status">{notice && !notice.alert ? notice.text : ""}</span>
        <span role="alert">{notice?.alert ? `⚠ ${notice.text}` : ""}</span>
        <LatencyReadout />
      </footer>
    </div>
  );
}

export function App() {
  return (
    <AppProvider>
      <Shell />
    </AppProvider>
  );
}
