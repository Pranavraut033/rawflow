// SPDX-License-Identifier: GPL-3.0-or-later
// Left of Library: the folders the person added and the smart lists (S10 §2.7.2).
import { FolderPlus, Folder as FolderIcon, Layers, ListFilter, RefreshCw, X } from "lucide-react";
import { useState } from "react";
import type { Folder } from "../../bindings/Folder";
import { Dialog } from "../../components/Dialog";
import { IconButton } from "../../components/IconButton";
import { btn, btnPrimary, groupHead, listRow } from "../../components/ui";
import { errorText } from "../../ipc/client";
import { useApp, type Smart } from "../../state/app";

const SMART: Array<[Smart, string]> = [
  ["unedited", "Not yet edited"],
  ["unexported", "Edited, not exported"],
  ["rejects", "Suggested rejects"],
];

export function Sidebar({ onAdd, onScan }: { onAdd(): void; onScan(folder: number): void }) {
  const { folders, currentFolder, chooseFolder, removeFolder, lib, setLib } = useApp();
  const [removing, setRemoving] = useState<Folder | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const close = () => {
    setRemoving(null);
    setFailure(null);
  };
  const remove = (f: Folder) =>
    removeFolder(f.id).then(close, (e) => setFailure(errorText(e))); // E_JOB_BUSY and the rest: the folder stays
  return (
    <aside aria-label="Folders and lists" className="flex min-h-0 flex-col gap-2 overflow-auto border-r border-rf-line bg-rf-surface p-1.5">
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
          {folders.map((f) => (
            <li key={f.id} className="group flex items-center gap-0.5">
              <button
                type="button"
                className={listRow}
                aria-pressed={currentFolder === f.id}
                title={f.path}
                onClick={() => chooseFolder(f.id)}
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
              <span className="px-1 text-xs text-rf-muted" title={`${f.photos} photos`}>
                {f.photos}
              </span>
              <IconButton icon={RefreshCw} label={`Scan ${f.path}`} onClick={() => onScan(f.id)} />
              <IconButton icon={X} label={`Remove ${f.path} from library…`} onClick={() => setRemoving(f)} />
            </li>
          ))}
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
