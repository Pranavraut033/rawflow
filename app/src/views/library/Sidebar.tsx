// SPDX-License-Identifier: GPL-3.0-or-later
// Left of Library: the folders the person added and the smart lists (S10 §2.7.2).
import { Ellipsis, FolderPlus, Folder as FolderIcon, Layers, ListFilter, RefreshCw, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { Folder } from "../../bindings/Folder";
import type { MergeReport } from "../../bindings/MergeReport";
import type { Trip } from "../../bindings/Trip";
import { Dialog } from "../../components/Dialog";
import { IconButton } from "../../components/IconButton";
import { btn, btnPrimary, groupHead, listRow } from "../../components/ui";
import { errorText, useApi } from "../../ipc/client";
import { useApp, type Smart } from "../../state/app";
import { plural } from "../card/parts";
import { MergeTrip, RenameTrip, TripMenu } from "./TripActions";

const SMART: Array<[Smart, string]> = [
  ["unedited", "Not yet edited"],
  ["unexported", "Edited, not exported"],
  ["rejects", "Suggested rejects"],
];

export function Sidebar({ onAdd, onScan }: { onAdd(): void; onScan(folder: number): void }) {
  const { commands } = useApi();
  const { folders, currentFolder, chooseFolder, removeFolder, refresh, lib, setLib, showToast, renameCardShoot } = useApp();
  const [removing, setRemoving] = useState<Folder | null>(null);
  // S13 §3.7 item 3: which folders are trips, read again whenever the folder list changes.
  const [trips, setTrips] = useState<Trip[]>([]);
  const [menu, setMenu] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<Trip | null>(null);
  const [merging, setMerging] = useState<Trip | null>(null);
  const rail = useRef<HTMLElement>(null);
  /** Back to a trip's ⋯ button when its menu or dialog closes (the menu item that opened it is gone). */
  const refocus = (name: string): boolean => {
    const b = Array.from(rail.current?.querySelectorAll<HTMLElement>("[aria-haspopup=menu]") ?? []).find(
      (el) => el.getAttribute("aria-label") === `Trip actions for ${name}`,
    );
    b?.focus();
    return b !== undefined;
  };
  const folderKey = folders.map((f) => `${f.id}:${f.path}`).join("\n");
  useEffect(() => {
    let stale = false;
    commands.libraryTrips().then(
      (t) => !stale && setTrips(t),
      () => !stale && setTrips([]), // no trips (or not open yet): plain folders
    );
    return () => {
      stale = true;
    };
  }, [commands, folderKey]);
  const tripOf = (f: Folder) => trips.find((t) => t.folder === f.id);
  /** After a rename or merge the trip's library folder is a new one: follow it when it was on screen. */
  const follow = (oldFolder: number | null, newFolder: number | null) => {
    if (oldFolder !== null && currentFolder === oldFolder) chooseFolder(newFolder);
    else void refresh();
  };
  // A rename that ends puts focus back on the trip's ⋯ button, once its row is back (under the new name).
  const focusAfter = useRef<string | null>(null);
  useEffect(() => {
    if (focusAfter.current !== null && refocus(focusAfter.current)) focusAfter.current = null;
  });
  const renamed = (t: Trip, to: Trip | null) => {
    setRenaming(null);
    focusAfter.current = to?.name ?? t.name;
    if (to) {
      follow(t.folder, to.folder);
      renameCardShoot(t.name, to.name); // a card run that imported it goes on under the new name
    }
  };
  const merged = (from: Trip, r: MergeReport) => {
    setMerging(null);
    follow(from.folder, r.folder);
    renameCardShoot(r.from, r.into);
    const left = r.left_behind.length > 0 ? ` ${plural(r.left_behind.length, "file")} stayed in ${r.from}: ${r.left_behind.join(", ")}.` : "";
    showToast({ text: `Merged ${r.from} into ${r.into}: ${plural(r.moved, "file")} moved.${left}` });
  };
  const [failure, setFailure] = useState<string | null>(null);
  const close = () => {
    setRemoving(null);
    setFailure(null);
  };
  const remove = (f: Folder) =>
    removeFolder(f.id).then(close, (e) => setFailure(errorText(e))); // E_JOB_BUSY and the rest: the folder stays
  return (
    <aside ref={rail} aria-label="Folders and lists" className="flex min-h-0 flex-col gap-2 overflow-auto border-r border-rf-line bg-rf-surface p-1.5">
      <nav aria-label="Folders">
        <div className="flex items-center justify-between pr-0.5">
          <h2 className={groupHead}>Folders</h2>
          <IconButton icon={FolderPlus} label="Add folder…" action="file.add_folder" onClick={onAdd} />
        </div>
        <ul className="flex flex-col">
          <li>
            <button type="button" className={listRow} aria-pressed={currentFolder === null} onClick={() => chooseFolder(null)}>
              <Layers size={14} aria-hidden="true" className="shrink-0" />
              All folders
            </button>
          </li>
          {folders.map((f) => {
            const trip = tripOf(f);
            return (
              <li key={f.id} className="group relative flex items-center gap-0.5">
                {trip && renaming?.name === trip.name ? (
                  <RenameTrip trip={trip} onDone={(to) => renamed(trip, to)} />
                ) : (
                  <button
                    type="button"
                    className={listRow}
                    aria-pressed={currentFolder === f.id}
                    title={f.path}
                    onClick={() => chooseFolder(f.id)}
                    onContextMenu={
                      trip
                        ? (e) => {
                            e.preventDefault();
                            setMenu(trip.name);
                          }
                        : undefined
                    }
                  >
                    {f.offline ? (
                      <span aria-hidden="true" className="w-3.5 shrink-0 text-center text-rf-warning">
                        ⚠
                      </span>
                    ) : (
                      <FolderIcon size={14} aria-hidden="true" className="shrink-0" />
                    )}
                    <span className="min-w-0 flex-1 truncate">
                      {f.path}
                      {f.offline ? " (offline)" : ""}
                    </span>
                  </button>
                )}
                <span className="px-1 text-xs text-rf-muted" title={`${f.photos} photos`}>
                  {f.photos}
                </span>
                <IconButton icon={RefreshCw} label={`Scan ${f.path}`} onClick={() => onScan(f.id)} />
                <IconButton icon={X} label={`Remove ${f.path} from library…`} onClick={() => setRemoving(f)} />
                {trip && (
                  <IconButton
                    icon={Ellipsis}
                    label={`Trip actions for ${trip.name}`}
                    aria-haspopup="menu"
                    aria-expanded={menu === trip.name}
                    onClick={() => setMenu(menu === trip.name ? null : trip.name)}
                  />
                )}
                {trip && menu === trip.name && (
                  <TripMenu
                    trip={trip}
                    onClose={(back) => {
                      setMenu(null);
                      if (back) refocus(trip.name);
                    }}
                    onRename={() => {
                      setMenu(null);
                      setRenaming(trip);
                    }}
                    onMerge={() => {
                      setMenu(null);
                      setMerging(trip);
                    }}
                  />
                )}
              </li>
            );
          })}
        </ul>
      </nav>
      <nav aria-label="Smart lists">
        <h2 className={groupHead}>Smart lists</h2>
        <ul className="flex flex-col">
          {SMART.map(([id, label]) => (
            <li key={id}>
              <button type="button" className={listRow} aria-pressed={lib.smart === id} onClick={() => setLib({ smart: lib.smart === id ? null : id })}>
                <ListFilter size={14} aria-hidden="true" className="shrink-0" />
                {label}
              </button>
            </li>
          ))}
        </ul>
      </nav>
      {merging && (
        <MergeTrip
          from={merging}
          trips={trips}
          onClose={() => {
            setMerging(null);
            refocus(merging.name);
          }}
          onMerged={(r) => merged(merging, r)}
        />
      )}
      {removing && (
        <Dialog title={`Remove ${removing.path} from the library?`} role="alertdialog" initialFocus="[data-cancel]" onClose={close}>
          <p>The photos stay in the folder and their edits are kept; adding the folder again brings them back.</p>
          {failure && <p role="alert">{failure}</p>}
          <div className="flex gap-2">
            <button type="button" className={btn} data-cancel onClick={close}>
              Cancel
            </button>
            <button type="button" className={btnPrimary} onClick={() => void remove(removing)}>
              Remove
            </button>
          </div>
        </Dialog>
      )}
    </aside>
  );
}
