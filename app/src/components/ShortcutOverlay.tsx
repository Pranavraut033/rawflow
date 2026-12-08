// SPDX-License-Identifier: GPL-3.0-or-later
import { KEY_ROWS } from "../keys";
import { Dialog } from "./Dialog";
import { btn } from "./ui";

/** "Shift+Cmd+Z" shown as "⇧⌘Z". */
export function showKey(k: string): string {
  return k
    .replace("Shift+", "⇧")
    .replace("Alt+", "⌥")
    .replace("Cmd+", "⌘")
    .replace("Plus", "+")
    .replace("Arrow", "")
    .replace("Left", "←")
    .replace("Right", "→")
    .replace("Up", "↑")
    .replace("Down", "↓");
}

/** Every row of keys.json (S10-A36); Esc closes it and the dialog returns focus. */
export function ShortcutOverlay({ onClose }: { onClose(): void }) {
  return (
    <Dialog title="Keyboard shortcuts" onClose={onClose}>
      <ul className="grid grid-cols-2 gap-x-6 gap-y-1">
        {KEY_ROWS.map((row) => (
          <li key={row.action} className="flex justify-between gap-4">
            <span>{row.label}</span>
            <span className="text-rf-muted">{row.keys.map(showKey).join(" ")}</span>
          </li>
        ))}
      </ul>
      <div>
        <button type="button" className={btn} onClick={onClose}>
          Close
        </button>
      </div>
    </Dialog>
  );
}
