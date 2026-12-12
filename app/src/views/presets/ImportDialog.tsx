// SPDX-License-Identifier: GPL-3.0-or-later
// Import (S06 items 10-13): a pasted code or a chosen file or QR image, then the credit, then "Add preset".
// Nothing is installed before "Add preset" (S06-A43).
import { useCallback, useRef, useState } from "react";
import type { ImportedReply } from "../../bindings/ImportedReply";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
import { useApi } from "../../ipc/client";
import { useApp } from "../../state/app";
import { CreditCard } from "./CreditCard";
import { pickPresetFile, presetErrorText } from "./parts";

type Tab = "code" | "file";

export function ImportDialog({ onClose, onInstalled }: { onClose(): void; onInstalled(): void }) {
  const { commands } = useApi();
  const { showToast } = useApp();
  const [tab, setTab] = useState<Tab>("code");
  const [code, setCode] = useState("");
  const [found, setFound] = useState<ImportedReply | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const asking = useRef(false);
  const setAsking = useCallback((a: boolean) => void (asking.current = a), []);
  const close = () => {
    if (!asking.current) onClose();
  };

  const fromCode = async () => {
    setError(null);
    setBusy(true);
    try {
      const preset_json = await commands.shareFromCode({ code });
      const credit = await commands.shareCredit({ preset_json });
      setFound({ preset_json, lut: null, credit });
    } catch (e) {
      setError(presetErrorText(e));
    } finally {
      setBusy(false);
    }
  };

  const fromFile = async () => {
    setError(null);
    setBusy(true);
    try {
      const path = await pickPresetFile();
      if (path !== null) setFound(await commands.shareImportPath({ path }));
    } catch (e) {
      setError(presetErrorText(e));
    } finally {
      setBusy(false);
    }
  };

  const add = async () => {
    if (!found || busy) return;
    setError(null);
    setBusy(true);
    try {
      const out = await commands.presetInstall({ preset_json: found.preset_json, lut: found.lut });
      showToast({ text: "AlreadyInstalled" in out ? `"${found.credit.name}" is already installed.` : `Added "${found.credit.name}".` });
      onInstalled();
      onClose();
    } catch (e) {
      setError(presetErrorText(e));
      setBusy(false);
    }
  };

  if (found) {
    return (
      <Dialog title={`Add "${found.credit.name}"?`} onClose={close}>
        <CreditCard credit={found.credit} onError={setError} onAsking={setAsking} />
        <p className="text-rf-muted">If its id is taken by a different preset, it is added under a new id; the name stays.</p>
        {error && <p role="alert">⚠ {error}</p>}
        <div className="flex justify-end gap-2">
          <button type="button" className={btn} onClick={onClose}>
            Cancel
          </button>
          <button type="button" className={btnPrimary} disabled={busy} onClick={() => void add()}>
            Add preset
          </button>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog title="Import a preset" onClose={onClose}>
      <div role="tablist" aria-label="Import from" className="flex gap-2">
        {(
          [
            ["code", "Paste code"],
            ["file", "Choose file or QR image…"],
          ] as [Tab, string][]
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            className={tab === id ? btnPrimary : btn}
            onClick={() => {
              setTab(id);
              setError(null);
            }}
          >
            {label}
          </button>
        ))}
      </div>
      {tab === "code" ? (
        <label className="flex flex-col gap-1">
          <span>Paste an RF1. code here</span>
          <textarea
            value={code}
            rows={4}
            onChange={(e) => setCode(e.target.value)}
            className="rounded border border-rf-line bg-rf-bg px-2 py-1 font-mono text-rf-text"
          />
        </label>
      ) : (
        <div className="flex flex-col gap-2">
          <p>Choose a .rawflowpreset file, or a PNG or JPEG image with a preset QR code.</p>
          <button type="button" className={btn} disabled={busy} onClick={() => void fromFile()}>
            Choose file…
          </button>
        </div>
      )}
      {error && <p role="alert">⚠ {error}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" className={btn} onClick={onClose}>
          Cancel
        </button>
        {tab === "code" && (
          <button type="button" className={btnPrimary} disabled={busy || code.trim() === ""} onClick={() => void fromCode()}>
            Continue
          </button>
        )}
      </div>
    </Dialog>
  );
}
