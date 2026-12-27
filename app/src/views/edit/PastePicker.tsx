// SPDX-License-Identifier: GPL-3.0-or-later
// The group picker of S05 §2.7: one checkbox per group, the six default groups ticked the first time.
import { useState } from "react";
import type { Group } from "../../bindings/Group";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";

/** S05 §3.2: the groups pasted by default. */
export const DEFAULT_GROUPS: Group[] = ["preset", "light", "wb", "colour", "detail", "effects"];

const ALL: Array<[Group, string]> = [
  ["preset", "Preset and strength"],
  ["light", "Light and tone curve"],
  ["wb", "White balance"],
  ["colour", "Colour"],
  ["detail", "Detail"],
  ["effects", "Effects"],
  ["geometry", "Geometry"],
  ["optics", "Optics"],
  ["normalize", "Auto normalisation"],
  ["retouch", "Retouch spots"],
  ["local", "Masks"],
];

export function PastePicker({
  initial,
  action,
  onConfirm,
  onClose,
}: {
  initial: Group[];
  /** The confirm button's text: "Paste" or "Apply to 3 photos". */
  action: string;
  onConfirm(groups: Group[]): void;
  onClose(): void;
}) {
  const [ticked, setTicked] = useState<Group[]>(initial);
  return (
    <Dialog title="Choose what to paste" onClose={onClose}>
      <fieldset className="flex flex-col gap-1">
        <legend className="sr-only">Groups</legend>
        {ALL.map(([id, label]) => (
          <label key={id} className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={ticked.includes(id)}
              onChange={(e) => setTicked((t) => (e.target.checked ? [...t, id] : t.filter((g) => g !== id)))}
            />
            {label}
          </label>
        ))}
      </fieldset>
      <div className="flex justify-end gap-2">
        <button type="button" className={btn} onClick={onClose}>
          Cancel
        </button>
        <button type="button" className={btnPrimary} disabled={ticked.length === 0} onClick={() => onConfirm(ALL.map(([g]) => g).filter((g) => ticked.includes(g)))}>
          {action}
        </button>
      </div>
    </Dialog>
  );
}
