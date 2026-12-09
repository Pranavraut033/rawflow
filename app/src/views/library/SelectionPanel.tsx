// SPDX-License-Identifier: GPL-3.0-or-later
// Right of Library: actions on the selection, then the info card of the focused photo (S10 §2.7.2).
import { useEffect, useState } from "react";
import type { BatchReport } from "../../bindings/BatchReport";
import type { Group } from "../../bindings/Group";
import type { Item } from "../../bindings/Item";
import type { ItemKey } from "../../bindings/ItemKey";
import type { PresetEntry } from "../../bindings/PresetEntry";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
import { errorCode, errorText, useApi } from "../../ipc/client";
import { useApp } from "../../state/app";
import { DEFAULT_GROUPS, PastePicker } from "../edit/PastePicker";
import { clipboard } from "../edit/session";
import { InfoCard } from "./InfoCard";

/** S10 §4: why a photo was skipped in a batch. */
const REASON: Record<string, string> = {
  E_DOC_NEWER: "its edit is from a newer version",
  E_DOC_PARSE: "its edit cannot be read",
  E_BATCH_STALE: "Changed since; not undone.",
  E_FILE_UNREADABLE: "the file cannot be read",
};

/** A batch refused as a whole: no photo changed, no Undo. */
const REFUSED = ["E_ARG", "E_PRESET_MISSING", "E_DOC_INVALID", "E_DOC_RANGE"];

interface Note {
  text: string;
  /** The (hash, seq) pairs the batch wrote, which Undo hands back; empty once undone. */
  changed: Array<[string, number]>;
  skipped: Array<[string, string]>;
}

const photos = (n: number) => `${n} photo${n === 1 ? "" : "s"}`;

export function SelectionPanel({ targets, focused, onOpen }: { targets: Item[]; focused: Item | null; onOpen(): void }) {
  const { commands } = useApi();
  const { items, selectedItems, watch, settings, setSetting, setNotice, showToast, setView, ratePhotos, setFlagPhotos } = useApp();
  const [presets, setPresets] = useState<PresetEntry[]>([]);
  const [note, setNote] = useState<Note | null>(null);
  const [picker, setPicker] = useState(false);
  const [details, setDetails] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const n = selectedItems.length;

  useEffect(() => {
    let off = false;
    commands
      .presetList()
      .then((p) => !off && setPresets(p.filter((x) => x.state === "Ok")))
      .catch(() => {});
    return () => {
      off = true;
    };
  }, [commands]);

  const nameOf = (k: ItemKey) =>
    items.find((i) => ("Hash" in k ? "Hash" in i.key && i.key.Hash === k.Hash : i.path === k.Pending))?.name ?? ("Hash" in k ? k.Hash : k.Pending);
  const summary = (lead: string, rep: BatchReport): Note => ({
    text: `${lead}. ${rep.skipped.length} skipped`,
    changed: rep.changed,
    skipped: rep.skipped.map(([k, code]) => [nameOf(k), code]),
  });

  /** A batch is a job: its report is the line under the buttons (S05 §2.10). */
  async function batch(lead: string, start: (keys: ItemKey[]) => Promise<number>) {
    if (targets.length === 0) return;
    try {
      const { result } = await watch.wait(await start(targets.map((i) => i.key)));
      if (result.kind !== "paste_batch" && result.kind !== "apply_preset_batch" && result.kind !== "auto_batch") return;
      const rep = result.value;
      if (rep.cancelled) return setNote({ text: "Cancelled. No photo was changed.", changed: [], skipped: [] });
      setNote(summary(`${lead} ${photos(rep.changed.length + rep.unchanged.length)}`, rep));
    } catch (e) {
      if (REFUSED.includes(errorCode(e) ?? "")) setProblem(errorText(e));
      else setNotice({ text: errorText(e), alert: true });
    }
  }

  async function undo() {
    if (!note) return;
    try {
      const rep = await commands.libraryUndoBatch({ done: note.changed });
      setNote({ ...summary(`Undid ${photos(rep.changed.length)}`, rep), changed: [] }); // once: the action goes (S05 §2.11)
    } catch (e) {
      setNotice({ text: errorText(e), alert: true });
    }
  }

  function paste(groups: Group[]) {
    const doc = clipboard.doc;
    if (doc === null) return;
    void setSetting("paste_groups", groups);
    void batch("Pasted to", (keys) => commands.workflowPasteBatch({ doc_json: JSON.stringify(doc), groups, targets: keys }));
  }

  const none = targets.length === 0;
  return (
    <aside aria-label="Selection" className="flex min-h-0 flex-col gap-3 overflow-auto border-l border-rf-line bg-rf-surface p-2">
      <b>{n === 0 ? "No photo selected" : `${n} selected`}</b>
      <div className="flex flex-wrap items-center gap-1" role="group" aria-label="Rate">
        {[1, 2, 3, 4, 5].map((r) => (
          <button key={r} type="button" className={btn} disabled={none} aria-label={`Rate ${r}`} onClick={() => void ratePhotos(targets, r)}>
            ★ {r}
          </button>
        ))}
        <button type="button" className={btn} disabled={none} aria-label="Rate 0" onClick={() => void ratePhotos(targets, 0)}>
          No stars
        </button>
      </div>
      <div className="flex flex-wrap gap-1">
        <button type="button" className={btn} disabled={none} onClick={() => void setFlagPhotos(targets, "pick")}>
          ✓ Keep (P)
        </button>
        <button type="button" className={btn} disabled={none} onClick={() => void setFlagPhotos(targets, "reject")}>
          ✗ Reject (X)
        </button>
        <button type="button" className={btn} disabled={none} onClick={() => void setFlagPhotos(targets, "none")}>
          Unflag (U)
        </button>
      </div>
      <div className="flex flex-wrap items-center gap-1">
        <select
          aria-label="Apply preset"
          className="min-h-6 rounded border border-rf-line bg-rf-bg px-2 py-1 text-rf-text"
          disabled={none || presets.length === 0}
          value=""
          onChange={(e) => {
            const id = e.target.value;
            void batch("Applied to", (keys) => commands.workflowApplyPresetBatch({ preset_id: id, targets: keys }));
          }}
        >
          <option value="" disabled>
            Apply preset ▾
          </option>
          {presets.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
        <button
          type="button"
          className={btn}
          disabled={none}
          onClick={() => (clipboard.doc === null ? showToast({ text: "Nothing copied yet. Copy edits in Edit first." }) : setPicker(true))}
        >
          Paste edits…
        </button>
        <button type="button" className={btn} disabled={none} onClick={() => void batch("Auto applied to", (keys) => commands.workflowAutoBatch({ targets: keys }))}>
          Auto look
        </button>
      </div>
      <p role="status" className="flex flex-wrap items-center gap-2">
        {note && (
          <>
            <span>{note.text}</span>
            {note.skipped.length > 0 && (
              <button type="button" className="underline" onClick={() => setDetails(true)}>
                show details
              </button>
            )}
            {note.changed.length > 0 && (
              <button type="button" className={btn} onClick={() => void undo()}>
                Undo
              </button>
            )}
          </>
        )}
      </p>
      <div className="flex flex-wrap gap-1">
        <button type="button" className={btnPrimary} disabled={focused === null} onClick={onOpen}>
          Open in Edit (Enter)
        </button>
        <button type="button" className={btn} disabled={items.length === 0} onClick={() => setView("export")}>
          Export…
        </button>
      </div>
      <InfoCard item={focused} />
      {picker && (
        <PastePicker
          initial={settings.paste_groups ?? DEFAULT_GROUPS}
          action={`Apply to ${photos(targets.length)}`}
          onConfirm={(g) => {
            setPicker(false);
            paste(g);
          }}
          onClose={() => setPicker(false)}
        />
      )}
      {details && note && (
        <Dialog title="Skipped photos" onClose={() => setDetails(false)}>
          <ul>
            {note.skipped.map(([name, code]) => (
              <li key={name}>
                {name}: {REASON[code] ?? code}
              </li>
            ))}
          </ul>
          <button type="button" className={btn} onClick={() => setDetails(false)}>
            Close
          </button>
        </Dialog>
      )}
      {problem && (
        <Dialog title="Could not apply" role="alertdialog" onClose={() => setProblem(null)}>
          <p>{problem}</p>
          <button type="button" className={btnPrimary} onClick={() => setProblem(null)}>
            OK
          </button>
        </Dialog>
      )}
    </aside>
  );
}
