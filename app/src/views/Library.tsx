// SPDX-License-Identifier: GPL-3.0-or-later
// The Library workspace (S10 §2.7.2): folders and smart lists on the left, filter chips and the virtual grid in the
// middle, actions on the selection and the info card on the right.
import { CardSim, FolderPlus, type LucideIcon } from "lucide-react";
import { useId, useState } from "react";
import { Dialog } from "../components/Dialog";
import { btn, btnPrimary, card } from "../components/ui";
import { errorCode, errorText, useApi } from "../ipc/client";
import { useAction } from "../keys";
import { narrowed, useApp } from "../state/app";
import { itemId } from "../state/doc";
import { FilterBar } from "./library/FilterBar";
import { Grid } from "./library/Grid";
import { SelectionPanel } from "./library/SelectionPanel";
import { Sidebar } from "./library/Sidebar";
import { DEFAULT_SIZE } from "./library/virtual";
import { STEPS } from "./card/parts";

// The Edit filmstrip and canvas read these from here.
export { itemStates, useThumbnail } from "./library/thumb";

/** Folder problems the user must read and answer: a dialog, nothing removed (S10 §4). */
const FOLDER_DIALOG = ["E_FOLDER_MISSING", "E_FOLDER_DENIED", "E_FOLDER_NESTED", "E_LIBRARY_BUSY"];

/** A first-run choice: a card-sized button with an icon, a bold title (its name) and one muted line (its description). */
function Choice({ icon: Icon, title, line, first, onClick }: { icon: LucideIcon; title: string; line: string; first?: boolean; onClick(): void }) {
  const id = useId();
  return (
    <button
      type="button"
      className={`${card} flex w-[180px] flex-col items-start gap-1.5 p-4 text-left hover:bg-rf-line`}
      aria-describedby={id}
      autoFocus={first}
      onClick={onClick}
    >
      <Icon size={20} aria-hidden="true" />
      <b>{title}</b>
      {/* Read once, as the description: hidden from the name. */}
      <span id={id} aria-hidden="true" className="text-xs text-rf-muted">
        {line}
      </span>
    </button>
  );
}

/** First run (no folder yet): bring in a shoot from a card or a folder, and the learning-mode switch. */
function Welcome({ onCard, onFolder }: { onCard(): void; onFolder(): void }) {
  const { settings, setSetting } = useApp();
  // The value the core accepted, until the next `settings_changed` brings the stored one.
  const [accepted, setAccepted] = useState<boolean | null>(null);
  const [error, setError] = useState("");
  const learning = accepted ?? settings.learning_mode !== false;
  const toggle = async (on: boolean) => {
    setError("");
    const err = await setSetting("learning_mode", on);
    if (err) setError(errorText(err));
    else setAccepted(on);
  };
  return (
    // Text never sits straight on photo-surround (HANDOVER): the content is on a solid panel.
    <div className="flex h-full items-center justify-center bg-rf-photo-surround p-6">
      <div className="flex flex-col items-center gap-4 rounded-xl bg-rf-bg p-6">
        <h1 className="text-[18px] font-semibold">Bring in a shoot</h1>
        <div className="flex flex-wrap justify-center gap-3">
          <Choice icon={CardSim} title="From an SD card" line="Import, pick, back up, free the card" onClick={onCard} />
          {/* Focused first, as the empty library's one action was (S10-A5). */}
          <Choice icon={FolderPlus} title="From a folder" line="Photos already on this Mac" first onClick={onFolder} />
        </div>
        <label className="flex min-h-6 items-center gap-2 text-sm">
          <input type="checkbox" role="switch" className="size-4 accent-rf-accent" checked={learning} onChange={(e) => void toggle(e.target.checked)} />
          Explain things as I go (learning mode)
        </label>
        <p role="alert" className="text-sm text-rf-danger empty:hidden">
          {error ? `⚠ ${error}` : ""}
        </p>
      </div>
    </div>
  );
}

/** While a card run is open and not every step is finished: where it stands, and the way back to it. */
function CardInProgress() {
  const { cardRun, setView, endCardRun } = useApp();
  // Only once the user did something there: a Card opened and left on its first step untouched is not in progress.
  const touched = cardRun !== null && (cardRun.finished.size > 0 || cardRun.step !== "import");
  if (!cardRun || !touched || STEPS.every(([n]) => cardRun.finished.has(n))) return null;
  const at = STEPS.findIndex(([n]) => n === cardRun.step);
  return (
    <div className="flex items-center gap-2 border-b border-rf-line bg-rf-surface px-2 py-1 text-xs">
      <CardSim size={14} aria-hidden="true" className="shrink-0 text-rf-muted" />
      <span className="min-w-0 truncate">
        Card import in progress · step {at + 1} of {STEPS.length}: {STEPS[at]?.[1]}
      </span>
      <button type="button" className={`${btn} ml-auto shrink-0 whitespace-nowrap`} onClick={() => setView("card")}>
        Continue
      </button>
      <button type="button" className={`${btn} shrink-0 whitespace-nowrap`} onClick={endCardRun}>
        Dismiss
      </button>
    </div>
  );
}

export function Library() {
  const { commands, pickFolder } = useApi();
  const app = useApp();
  const { items, folderCount, loadFailed, jobs, cursorId, selectedItems, lib, setLib, suggestedRejects, chooseFolder, openEdit, setNotice } = app;
  const [problem, setProblem] = useState<string | null>(null);
  const [size, setSize] = useState(DEFAULT_SIZE);
  const reading = Object.values(jobs).some((j) => j.kind === "scan" || j.kind === "hash_pending");
  const focused = items.find((i) => itemId(i) === cursorId) ?? null;
  // Keys and buttons act on the selection; with none, on the focused photo.
  const targets = selectedItems.length > 0 ? selectedItems : focused ? [focused] : [];

  function report(e: unknown) {
    if (FOLDER_DIALOG.includes(errorCode(e) ?? "")) setProblem(errorText(e));
    else setNotice({ text: errorText(e), alert: true });
  }

  async function addFolder() {
    try {
      const path = await pickFolder();
      if (!path) return;
      const folder = await commands.libraryAddFolder({ path });
      await commands.localSet({ key: "last_folder", value: folder }); // at once, before the scan
      chooseFolder(folder);
      await commands.libraryScan({ folder, show_paired_jpegs: false });
    } catch (e) {
      report(e);
    }
  }

  function scan(folder: number) {
    commands.libraryScan({ folder, show_paired_jpegs: false }).catch(report);
  }

  function open() {
    const id = cursorId ?? (items[0] ? itemId(items[0]) : null);
    if (id !== null) openEdit(id);
  }

  useAction("file.add_folder", () => void addFolder());
  useAction("photo.open", open);
  useAction("select.all", app.selectAll);
  useAction("select.none", app.selectNone);
  useAction("photo.rate", (k) => k !== null && void app.ratePhotos(targets, Number(k)));
  useAction("photo.pick", () => void app.setFlagPhotos(targets, "pick"));
  useAction("photo.reject", () => void app.setFlagPhotos(targets, "reject"));
  useAction("photo.unflag", () => void app.setFlagPhotos(targets, "none"));

  const failure = problem && (
    <Dialog title="Cannot use this folder" role="alertdialog" onClose={() => setProblem(null)}>
      <p>{problem}</p>
      <div>
        <button type="button" className={btnPrimary} onClick={() => setProblem(null)}>
          OK
        </button>
      </div>
    </Dialog>
  );

  if (items.length === 0 && !reading && loadFailed) {
    return <p className="p-4">The library could not be read. The reason is in the message below.</p>;
  }
  if (items.length === 0 && !reading && folderCount === 0 && !narrowed(lib)) {
    return (
      <>
        <Welcome onCard={() => app.setView("card")} onFolder={() => void addFolder()} />
        {failure}
      </>
    );
  }

  const empty =
    lib.smart === "rejects" && suggestedRejects.length === 0 ? (
      <p>Run Cull on a card import to get suggestions.</p>
    ) : narrowed(lib) ? (
      <>
        <p>No photo matches</p>
        <button
          type="button"
          className={btnPrimary}
          onClick={() => setLib({ kept: false, rejected: false, edited: false, exported: false, minRating: 0, smart: null })}
        >
          Show all
        </button>
      </>
    ) : reading ? (
      <p>Looking for photos…</p>
    ) : (
      <p>No photos here. Choose another folder.</p>
    );

  return (
    <div className="grid h-full grid-cols-[220px_minmax(0,1fr)_260px] grid-rows-[minmax(0,1fr)]">
      <Sidebar onAdd={() => void addFolder()} onScan={scan} />
      <section aria-label="Photo grid" className="flex min-h-0 flex-col">
        <CardInProgress />
        <FilterBar size={size} onSize={setSize} />
        {items.length > 0 ? <Grid size={size} /> : <div className="flex flex-1 flex-col items-center justify-center gap-3">{empty}</div>}
      </section>
      <SelectionPanel targets={targets} focused={focused} onOpen={open} />
      {failure}
    </div>
  );
}
