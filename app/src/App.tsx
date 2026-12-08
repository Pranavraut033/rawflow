// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import { ExportControl } from "./components/ExportControl";
import { HelpLine } from "./components/HelpLine";
import { Progress } from "./components/Progress";
import { ShortcutOverlay } from "./components/ShortcutOverlay";
import { Toast } from "./components/Toast";
import { btn, btnPrimary } from "./components/ui";
import { useApi } from "./ipc/client";
import { BACK, useAction, useKeyRouter } from "./keys";
import { LatencyReadout } from "./perf/Readout";
import { AppProvider, useApp, type ViewName } from "./state/app";
import { HelpProvider } from "./state/help";
import { Edit } from "./views/Edit";
import { Export } from "./views/Export";
import { Library } from "./views/Library";
import { Settings, syncTheme } from "./views/Settings";
import { Start } from "./views/Start";

/** The view's default help line (S10 §2.7); the help model's lines replace it while there is one. */
const HELP: Record<ViewName, string> = {
  start: "",
  library: "Arrow keys move · Enter or E opens Edit",
  edit: "← → change photo in the filmstrip · double-click or Backspace resets the slider · G opens the grid",
  export: "Esc goes back",
  settings: "Changes apply at once · Esc goes back",
};

const LATER = { text: "Coming in a later version." };

function Shell() {
  const { commands } = useApi();
  const { view, setView, back, items, selected, jobs, notice, openLibrary, toast, showToast, settings } = useApp();
  // The stored theme (start-up and every `settings_changed`) is applied here, not only while Settings is open.
  useEffect(() => {
    if (settings.theme) syncTheme(settings.theme);
  }, [settings.theme]);
  const [overlay, setOverlay] = useState(false);
  const reading = Object.values(jobs).find((j) => j.kind === "scan" || j.kind === "hash_pending");
  const tab = (v: ViewName) => (view === v ? btnPrimary : btn);
  const live = view !== "start"; // no workspace is reachable before Start is done (S10-A2)
  const away = view === "export" || view === "settings";

  useKeyRouter();
  useAction("view.library", () => setView("library"), live);
  useAction("view.edit", () => setView("edit"), live);
  useAction("go.export", () => setView("export"), live);
  useAction("go.settings", () => setView("settings"), live);
  useAction("go.presets", () => showToast(LATER), live);
  useAction("go.sync", () => showToast(LATER), live);
  useAction("help.shortcuts", () => setOverlay(true), live);
  useAction(BACK, back, away);

  return (
    <div className="grid h-full grid-rows-[auto_1fr_auto] bg-rf-bg text-rf-text">
      <header className="flex items-center gap-4 border-b border-rf-line bg-rf-surface px-3 py-1">
        <b>rawflow</b>
        {live && (
          <nav aria-label="Workspace" className="flex gap-2">
            <button type="button" className={tab("library")} aria-current={view === "library" ? "page" : undefined} onClick={() => setView("library")}>
              Library
            </button>
            <button type="button" className={tab("edit")} aria-current={view === "edit" ? "page" : undefined} onClick={() => setView("edit")}>
              Edit
            </button>
            <button type="button" className={tab("export")} aria-current={view === "export" ? "page" : undefined} onClick={() => setView("export")}>
              Export / Sync
            </button>
          </nav>
        )}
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
          {away && (
            <button type="button" className={btn} onClick={back}>
              Back
            </button>
          )}
          {live && !away && (
            <button type="button" className={btn} onClick={() => setView("settings")}>
              Settings
            </button>
          )}
        </div>
      </header>
      <main className="min-h-0">
        {view === "start" && <Start onReady={() => void openLibrary()} />}
        {view === "library" && <Library />}
        {view === "edit" && <Edit />}
        {view === "export" && <Export />}
        {view === "settings" && <Settings />}
      </main>
      <footer className="flex flex-wrap gap-x-4 border-t border-rf-line bg-rf-surface px-3 py-1 text-sm">
        <HelpLine fallback={HELP[view]} />
        <span role="status">{notice && !notice.alert ? notice.text : ""}</span>
        <span role="alert">{notice?.alert ? `⚠ ${notice.text}` : ""}</span>
        <LatencyReadout />
      </footer>
      {toast && <Toast text={toast.text} action={toast.action} onClose={() => showToast(null)} />}
      {overlay && <ShortcutOverlay onClose={() => setOverlay(false)} />}
    </div>
  );
}

export function App() {
  return (
    <AppProvider>
      <HelpProvider>
        <Shell />
      </HelpProvider>
    </AppProvider>
  );
}
