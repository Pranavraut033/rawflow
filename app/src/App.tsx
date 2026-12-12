// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import { ExportControl } from "./components/ExportControl";
import { HelpLine } from "./components/HelpLine";
import { Progress } from "./components/Progress";
import { ShortcutOverlay } from "./components/ShortcutOverlay";
import { Toast } from "./components/Toast";
import { ArrowLeft, Layers, CardSim, Settings2, Share } from "lucide-react";
import { BarSlot } from "./components/BarSlot";
import { IconButton } from "./components/IconButton";
import { btn } from "./components/ui";
import { useApi } from "./ipc/client";
import { BACK, useAction, useKeyRouter } from "./keys";
import { LatencyReadout } from "./perf/Readout";
import { AppProvider, useApp, type ViewName } from "./state/app";
import { HelpProvider } from "./state/help";
import { Card } from "./views/Card";
import { Edit } from "./views/Edit";
import { Export } from "./views/Export";
import { Library } from "./views/Library";
import { Presets } from "./views/Presets";
import { Settings, syncTheme } from "./views/Settings";
import { Start } from "./views/Start";

/** The view's default help line (S10 §2.7); the help model's lines replace it while there is one. */
const HELP: Record<ViewName, string> = {
  start: "",
  library: "Arrow keys move · Enter or E opens Edit",
  edit: "← → change photo in the filmstrip · double-click or Backspace resets the slider · G opens the grid",
  export: "Esc goes back",
  settings: "Changes apply at once · Esc goes back",
  card: "Esc goes back · ⌘O chooses the card folder · Cull: ← → move, Space tick, P keep, X reject, U clear",
  presets: "⌘F finds a preset · Esc goes back",
};

const OFFLINE_HELP = "Reconnect the drive to see changes; its photos are shown as last known.";

const LATER ={ text: "Coming in a later version." };

function Shell() {
  const { commands } = useApi();
  const { view, setView, back, items, selected, jobs, notice, openLibrary, toast, showToast, settings, folders, currentFolder, cardRun } = useApp();
  // S10 §2.7.2 offline state: the current folder, or a shown photo's folder, is unplugged.
  const offline = folders.some((f) => f.offline && f.id === currentFolder) || items.some((i) => i.offline);
  // The stored theme (start-up and every `settings_changed`) is applied here, not only while Settings is open.
  useEffect(() => {
    if (settings.theme) syncTheme(settings.theme);
  }, [settings.theme]);
  const [overlay, setOverlay] = useState(false);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const reading = Object.values(jobs).find((j) => j.kind === "scan" || j.kind === "hash_pending");
  const live = view !== "start"; // no workspace is reachable before Start is done (S10-A2)
  const away = view === "export" || view === "settings";
  // A card job keeps running while another view is open; it shows here with its Cancel (Card has its own).
  const cardJob = view === "card" ? undefined : Object.values(jobs).find((j) => j.kind.startsWith("card_"));

  useKeyRouter();
  useAction("go.card", () => setView("card"), live);
  useAction("view.library", () => setView("library"), live);
  useAction("view.edit", () => setView("edit"), live);
  useAction("go.export", () => setView("export"), live);
  useAction("go.settings", () => setView("settings"), live);
  useAction("go.presets", () => setView("presets"), live);
  useAction("go.sync", () => showToast(LATER), live);
  useAction("help.shortcuts", () => setOverlay(true), live);
  useAction(BACK, back, away || view === "card" || view === "presets");

  return (
    <div className="grid h-full grid-cols-[minmax(0,1fr)] grid-rows-[38px_minmax(0,1fr)_22px] bg-rf-bg text-rf-text select-none">
      <header className="flex min-w-0 items-center gap-1.5 border-b border-rf-line bg-rf-surface px-2.5">
        {/* Wordmark: the accent stays a fill (HANDOVER), so the safelight is a dot beside the name. */}
        <b className="flex items-center gap-1.5 px-1 tracking-wide">
          <span className="size-2 rounded-full bg-rf-accent" aria-hidden="true" />
          rawflow
        </b>
        {live && (
          <nav aria-label="Workspace" className="flex rounded-lg bg-rf-bg p-0.5">
            {(["library", "edit"] as const).map((v) => (
              <button
                key={v}
                type="button"
                className={`rounded-md px-3 py-1 ${view === v ? "bg-rf-surface text-rf-text ring-1 ring-rf-line" : "text-rf-muted hover:text-rf-text"}`}
                aria-current={view === v ? "page" : undefined}
                onClick={() => setView(v)}
              >
                {v === "library" ? "Library" : "Edit"}
              </button>
            ))}
          </nav>
        )}
        <span className="mx-1 h-[18px] w-px bg-rf-line" aria-hidden="true" />
        <div ref={setSlot} className="flex min-w-0 items-center gap-1" />
        <div className="ml-auto flex min-w-0 items-center gap-1.5">
          {reading && (
            <Progress
              label="Reading folder…"
              progress={reading}
              onCancel={() => commands.jobCancel({ job: reading.job }).catch(() => {})}
            />
          )}
          {cardJob && (
            <Progress
              label="Card…"
              progress={cardJob}
              onCancel={() => commands.jobCancel({ job: cardJob.job }).catch(() => {})}
            />
          )}
          {live && <span className="mx-1 h-[18px] w-px bg-rf-line" aria-hidden="true" />}
          {live && view !== "card" && <IconButton icon={CardSim} label="Import from card…" action="go.card" onClick={() => setView("card")} />}
          {live && view !== "presets" && <IconButton icon={Layers} label="Presets" action="go.presets" onClick={() => setView("presets")} />}
          {live && (
            <IconButton
              icon={Share}
              label="Export / Sync"
              aria-current={view === "export" ? "page" : undefined}
              className={view === "export" ? "bg-rf-surface text-rf-text ring-1 ring-rf-line" : ""}
              onClick={() => setView("export")}
            />
          )}
          {live && !away && <IconButton icon={Settings2} label="Settings" action="go.settings" onClick={() => setView("settings")} />}
          {away && (
            <button type="button" className={btn} onClick={back}>
              <ArrowLeft size={14} aria-hidden="true" />
              Back
            </button>
          )}
          {view === "edit" && <ExportControl item={selected} />}
        </div>
      </header>
      <main className="min-h-0">
        <BarSlot.Provider value={slot}>
        {view === "start" && <Start onReady={() => void openLibrary()} />}
        {view === "library" && <Library />}
        {view === "edit" && <Edit />}
        {view === "export" && <Export />}
        {view === "settings" && <Settings />}
        {/* Once opened, Card stays mounted (hidden) so its steps, results and running jobs survive leaving it. */}
        {(view === "card" || cardRun !== null) && (
          <div hidden={view !== "card"} className="h-full">
            <Card />
          </div>
        )}
        {view === "presets" && <Presets />}
        </BarSlot.Provider>
      </main>
      <footer className="flex min-w-0 items-center gap-x-4 overflow-hidden whitespace-nowrap border-t border-rf-line bg-rf-surface px-2.5 text-xs">
        <HelpLine fallback={view === "library" && offline ? OFFLINE_HELP : HELP[view]} />
        <span role="status" className="text-rf-muted">{notice && !notice.alert ? notice.text : ""}</span>
        <span role="alert" className="text-rf-danger">{notice?.alert ? `⚠ ${notice.text}` : ""}</span>
        {view === "edit" && (
          <span className="ml-auto shrink-0 text-rf-muted">
            {selected ? `${selected.name} · ` : ""}
            {items.length} photo{items.length === 1 ? "" : "s"}
          </span>
        )}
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
