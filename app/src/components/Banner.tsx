// SPDX-License-Identifier: GPL-3.0-or-later
import { btn } from "./ui";

/** A message on the photo, on a solid chip (never text straight on the photo), with an optional action. */
export function Banner({ text, action }: { text: string; action?: { label: string; onClick(): void } }) {
  return (
    <div role="alert" className="absolute inset-x-2 top-2 flex items-center gap-3 rounded-lg border border-rf-line bg-rf-surface px-3 py-1.5 text-rf-text shadow-lg">
      <span>{text}</span>
      {action && (
        <button type="button" className={btn} onClick={action.onClick}>
          {action.label}
        </button>
      )}
    </div>
  );
}
