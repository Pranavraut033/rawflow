// SPDX-License-Identifier: GPL-3.0-or-later
// Left of Library: the folders the person added and the smart lists (S10 §2.7.2).
import { useState } from "react";
import type { Folder } from "../../bindings/Folder";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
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
    <aside aria-label="Folders and lists" className="flex min-h-0 flex-col gap-3 overflow-auto border-r border-rf-line bg-rf-surface p-2">
      <nav aria-label="Folders">
        <h2 className="mb-1 font-bold">Folders</h2>
        <ul className="flex flex-col gap-1">
          <li>
            <button type="button" className={currentFolder === null ? btnPrimary : btn} aria-pressed={currentFolder === null} onClick={() => chooseFolder(null)}>
              All folders
            </button>
          </li>
          {folders.map((f) => (
            <li key={f.id} className="flex flex-wrap items-center gap-1">
              <button type="button" className={currentFolder === f.id ? btnPrimary : btn} aria-pressed={currentFolder === f.id} onClick={() => chooseFolder(f.id)}>
                {f.path}
                {f.offline ? " (offline)" : ""}
              </button>
              {f.offline && <span aria-hidden>⚠</span>}
              <span title={`${f.photos} photos`}>{f.photos}</span>
              <button type="button" className={btn} aria-label={`Scan ${f.path}`} onClick={() => onScan(f.id)}>
                Scan
              </button>
              <button type="button" className={btn} aria-label={`Remove ${f.path} from library…`} onClick={() => setRemoving(f)}>
                <span aria-hidden>✕ </span>Remove from library…
              </button>
            </li>
          ))}
        </ul>
        <button type="button" className={`${btn} mt-1`} onClick={onAdd}>
          Add folder…
        </button>
      </nav>
      <nav aria-label="Smart lists">
        <h2 className="mb-1 font-bold">Smart lists</h2>
        <ul className="flex flex-col gap-1">
          {SMART.map(([id, label]) => (
            <li key={id}>
              <button type="button" className={lib.smart === id ? btnPrimary : btn} aria-pressed={lib.smart === id} onClick={() => setLib({ smart: lib.smart === id ? null : id })}>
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
