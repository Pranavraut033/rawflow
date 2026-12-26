// SPDX-License-Identifier: GPL-3.0-or-later
// Save as preset (S06 item 7): the open photo's look, by group, becomes a new user preset.
import { useState } from "react";
import type { Group } from "../../bindings/Group";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
import { useApi } from "../../ipc/client";
import { useApp } from "../../state/app";
import { presetErrorText } from "./parts";

const MAX_NAME = 60;

const GROUPS: [Group, string][] = [
  ["light", "Light (exposure, contrast, tone, curve)"],
  ["colour", "Colour (saturation, vibrance, colour mixer, colour grading, mono)"],
  ["detail", "Detail"],
  ["effects", "Effects"],
];

export function SaveDialog({ docJson, activeId, onClose, onSaved }: { docJson: string; activeId?: string; onClose(): void; onSaved(): void }) {
  const { commands } = useApi();
  const { settings, showToast } = useApp();
  const [name, setName] = useState("");
  const [withPreset, setWithPreset] = useState(activeId !== undefined);
  const [on, setOn] = useState<ReadonlySet<Group>>(new Set(GROUPS.map(([g]) => g)));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const trimmed = name.trim();

  const save = async () => {
    if (busy || trimmed === "") return;
    setError(null);
    setBusy(true);
    try {
      const picked = GROUPS.map(([g]) => g).filter((g) => on.has(g));
      const usePreset = withPreset && activeId !== undefined;
      const source_preset_json = usePreset ? await commands.presetGet({ id: activeId }) : null;
      const groups: Group[] = usePreset ? ["preset", ...picked] : picked;
      const preset_json = await commands.presetFromEdit({ source_preset_json, doc_json: docJson, name: trimmed, groups });
      await commands.presetInstall({ preset_json, lut: null });
      showToast({ text: `Saved "${trimmed}" in My presets.` });
      onSaved();
      onClose();
    } catch (e) {
      setError(presetErrorText(e));
      setBusy(false);
    }
  };

  return (
    <Dialog title="Save as preset" onClose={onClose}>
      <label className="flex flex-col gap-1">
        <span>Name</span>
        <input
          type="text"
          value={name}
          maxLength={MAX_NAME}
          onChange={(e) => setName(e.target.value)}
          className="rounded border border-rf-line bg-rf-bg px-2 py-1 text-rf-text"
        />
      </label>
      <fieldset className="flex flex-col gap-1">
        <legend>Include</legend>
        {GROUPS.map(([g, label]) => (
          <label key={g} className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={on.has(g)}
              onChange={(e) =>
                setOn((cur) => {
                  const next = new Set(cur);
                  if (e.target.checked) next.add(g);
                  else next.delete(g);
                  return next;
                })
              }
            />
            {label}
          </label>
        ))}
        <label className={`flex items-center gap-2 ${activeId === undefined ? "text-rf-muted" : ""}`}>
          <input type="checkbox" checked={withPreset} disabled={activeId === undefined} onChange={(e) => setWithPreset(e.target.checked)} />
          Current preset and its strength
        </label>
      </fieldset>
      <p className="text-rf-muted">
        White balance, crop, rotate and lens are never saved in a preset. Author: {settings.author_name ?? "Me"} (change in Settings).
      </p>
      {error && <p role="alert">⚠ {error}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" className={btn} onClick={onClose}>
          Cancel
        </button>
        <button type="button" className={btnPrimary} disabled={busy || trimmed === ""} onClick={() => void save()}>
          Save
        </button>
      </div>
    </Dialog>
  );
}
