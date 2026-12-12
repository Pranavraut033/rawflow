// SPDX-License-Identifier: GPL-3.0-or-later
// The floating bar over the photo: Auto, Copy, Paste, Apply to N selected, Reset to original, 1:1, and the result line of the last batch.
import { ClipboardPaste, Copy, ListRestart, Maximize, Wand2 } from "lucide-react";
import { IconButton } from "../../components/IconButton";
import { btn, floating } from "../../components/ui";
import type { Session } from "./session";

/** What the last batch did (S05 §2.10): the line to show and what Undo needs. */
export interface BatchNote {
  text: string;
  /** The (hash, seq) pairs the batch wrote, which Undo hands back; empty once undone. */
  changed: Array<[string, number]>;
  skipped: Array<[string, string]>;
}

const small = `${btn} min-h-6 px-2 text-xs`;

export function ActionBar({
  s,
  selected,
  batch,
  onPicker,
  onAutoSelected,
  onUndoBatch,
  onDetails,
}: {
  s: Session;
  /** Photos selected in the filmstrip, the active one included. */
  selected: number;
  batch: BatchNote | null;
  onPicker(mode: "paste" | "apply"): void;
  onAutoSelected(): void;
  onUndoBatch(): void;
  onDetails(): void;
}) {
  const off = s.api.disabled !== null;
  const many = selected > 1;
  const DETAILS = " — show details.";
  const details = batch?.text.endsWith(DETAILS) ?? false;
  const head = batch && details ? batch.text.slice(0, -DETAILS.length) : (batch?.text ?? "");
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-3 z-10 flex flex-col items-center gap-2">
      <p role="status" className={batch ? `${floating} pointer-events-auto flex items-center gap-2 px-2.5 py-1 text-xs` : "sr-only"}>
        {details ? (
          <>
            <span>{head} — </span>
            <button type="button" className="text-rf-info underline" onClick={onDetails}>
              show details
            </button>
            <span>.</span>
          </>
        ) : (
          head
        )}
        {batch && batch.changed.length > 0 && (
          <button type="button" className={small} onClick={onUndoBatch}>
            Undo
          </button>
        )}
      </p>
      <div role="toolbar" aria-label="Photo actions" className={`${floating} pointer-events-auto flex items-center gap-0.5 p-[3px]`}>
        <IconButton icon={Wand2} label="Auto" action="edit.auto" disabled={off} onClick={s.auto} />
        <IconButton icon={Copy} label="Copy edits" action="edit.copy" disabled={s.api.hash === null} onClick={s.copy} />
        <IconButton icon={ClipboardPaste} label="Paste edits…" action="edit.paste_picker" disabled={off} onClick={() => onPicker("paste")} />
        {many && (
          <button type="button" className={small} disabled={off} onClick={() => onPicker("apply")}>
            Apply to {selected} selected
          </button>
        )}
        {many && (
          <button type="button" className={small} disabled={off} onClick={onAutoSelected}>
            Auto on {selected} selected
          </button>
        )}
        {/* Labelled, not icon-only (owner 2026-12-12): the one way back to the untouched photo; undoable with ⌘Z. */}
        <button
          type="button"
          className={small}
          title="Reset to original (⌥⌘R)"
          disabled={!(s.api.disabled === null || s.status === "unreadable")}
          onClick={s.reset}
        >
          <ListRestart size={14} aria-hidden="true" />
          Reset to original
        </button>
        <span className="mx-1 h-[18px] w-px bg-rf-line" aria-hidden="true" />
        <IconButton icon={Maximize} label="1:1" action="view.zoom_toggle" aria-pressed={s.view.zoom !== "fit"} disabled={s.status === "none"} onClick={s.zoomToggle} />
      </div>
    </div>
  );
}
