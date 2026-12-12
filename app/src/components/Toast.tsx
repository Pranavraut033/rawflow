// SPDX-License-Identifier: GPL-3.0-or-later
import { btn } from "./ui";

/** One toast at a time: the caller holds a single value and renders this for it. */
export function Toast({
  text,
  action,
  onClose,
}: {
  text: string;
  action?: { label: string; onClick(): void };
  onClose(): void;
}) {
  return (
    <div role="status" className="fixed bottom-10 left-1/2 z-40 flex -translate-x-1/2 items-center gap-3 rounded-lg border border-rf-line bg-rf-surface px-3 py-1.5 text-rf-text shadow-lg">
      <span>{text}</span>
      {action && (
        <button type="button" className={btn} onClick={action.onClick}>
          {action.label}
        </button>
      )}
      <button type="button" className={btn} aria-label="Close" onClick={onClose}>
        ✕
      </button>
    </div>
  );
}
