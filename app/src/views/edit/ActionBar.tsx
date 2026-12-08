// SPDX-License-Identifier: GPL-3.0-or-later
// Under the photo: Auto, Copy, Paste, Apply to N selected, Reset, and the result line of the last batch.
import { btn, btnPrimary } from "../../components/ui";
import type { Session } from "./session";

/** What the last batch did (S05 §2.10): the line to show and what Undo needs. */
export interface BatchNote {
  text: string;
  /** The (hash, seq) pairs the batch wrote, which Undo hands back; empty once undone. */
  changed: Array<[string, number]>;
  skipped: Array<[string, string]>;
}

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
    <div className="flex flex-wrap items-center gap-2 border-t border-rf-line bg-rf-surface px-3 py-1">
      <button type="button" className={btnPrimary} disabled={off} onClick={s.auto}>
        Auto
      </button>
      <button type="button" className={btn} disabled={s.api.hash === null} onClick={s.copy}>
        Copy edits
      </button>
      <button type="button" className={btn} disabled={off} onClick={() => onPicker("paste")}>
        Paste edits…
      </button>
      {many && (
        <button type="button" className={btn} disabled={off} onClick={() => onPicker("apply")}>
          Apply to {selected} selected
        </button>
      )}
      {many && (
        <button type="button" className={btn} disabled={off} onClick={onAutoSelected}>
          Auto on {selected} selected
        </button>
      )}
      <button type="button" className={btn} disabled={!(s.api.disabled === null || s.status === "unreadable")} onClick={s.reset}>
        Reset
      </button>
      <p role="status" className="flex items-center gap-2">
        {details ? (
          <>
            <span>{head} — </span>
            <button type="button" className="underline" onClick={onDetails}>
              show details
            </button>
            <span>.</span>
          </>
        ) : (
          head
        )}
        {batch && batch.changed.length > 0 && (
          <button type="button" className={btn} onClick={onUndoBatch}>
            Undo
          </button>
        )}
      </p>
    </div>
  );
}
