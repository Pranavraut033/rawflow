// SPDX-License-Identifier: GPL-3.0-or-later
// The Library workspace (S10 §2.7.2): folders and smart lists on the left, filter chips and the virtual grid in the
// middle, actions on the selection and the info card on the right.
import { useState } from "react";
import { Dialog } from "../components/Dialog";
import { btnPrimary } from "../components/ui";
import { errorCode, errorText, useApi } from "../ipc/client";
import { useAction } from "../keys";
import { narrowed, useApp } from "../state/app";
import { itemId } from "../state/doc";
import { FilterBar } from "./library/FilterBar";
import { Grid } from "./library/Grid";
import { SelectionPanel } from "./library/SelectionPanel";
import { Sidebar } from "./library/Sidebar";
import { DEFAULT_SIZE } from "./library/virtual";

// The Edit filmstrip and canvas read these from here.
export { itemStates, useThumbnail } from "./library/thumb";

/** Folder problems the user must read and answer: a dialog, nothing removed (S10 §4). */
const FOLDER_DIALOG = ["E_FOLDER_MISSING", "E_FOLDER_DENIED", "E_FOLDER_NESTED", "E_LIBRARY_BUSY"];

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
      <div className="flex h-full flex-col items-center justify-center gap-3">
        <p>Add a folder of photos to begin.</p>
        <button type="button" className={btnPrimary} autoFocus onClick={addFolder}>
          Add folder…
        </button>
        {failure}
      </div>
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
        <FilterBar size={size} onSize={setSize} />
        {items.length > 0 ? <Grid size={size} /> : <div className="flex flex-1 flex-col items-center justify-center gap-3">{empty}</div>}
      </section>
      <SelectionPanel targets={targets} focused={focused} onOpen={open} />
      {failure}
    </div>
  );
}
