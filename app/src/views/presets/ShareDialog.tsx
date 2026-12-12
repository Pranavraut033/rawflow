// SPDX-License-Identifier: GPL-3.0-or-later
// Share (S06 items 10-12): one dialog, three tabs. The file and the QR image are written by the share-export command;
// an existing target asks to replace, then retries with `overwrite` (S06 §4, `E_PRESET_IO` why "exists").
import { useEffect, useState } from "react";
import type { ExportKind } from "../../bindings/ExportKind";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
import { useApi } from "../../ipc/client";
import { LUT_TEXT, fileStem, pickSavePath, presetErrorText, whyOf } from "./parts";

type Tab = "code" | "qr" | "file";
const QR_PX = 768;

interface Target {
  id: string;
  name: string;
  has_lut: boolean;
}

export function ShareDialog({ preset, onClose }: { preset: Target; onClose(): void }) {
  const { commands } = useApi();
  const [tab, setTab] = useState<Tab>("code");
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [replace, setReplace] = useState<{ path: string; kind: ExportKind } | null>(null);
  const [busy, setBusy] = useState(false);
  const stem = fileStem(preset.name);
  const [code, setCode] = useState<string | null>(null);
  const [codeError, setCodeError] = useState<string | null>(null);
  const [qrUrl, setQrUrl] = useState<string | null>(null);
  const [qrError, setQrError] = useState<string | null>(null);

  // The code is the preset's text through the share-to-code command; a preset with a LUT has none (file only).
  useEffect(() => {
    if (preset.has_lut) return;
    let dead = false;
    commands
      .presetGet({ id: preset.id })
      .then((preset_json) => commands.shareToCode({ preset_json }))
      .then((c) => !dead && setCode(c))
      .catch((e) => !dead && setCodeError(presetErrorText(e)));
    return () => {
      dead = true;
    };
  }, [commands, preset.id, preset.has_lut]);

  // The QR image of the code, shown from a blob URL that is revoked when it is replaced or the dialog closes.
  useEffect(() => {
    if (code === null) return;
    let dead = false;
    let url: string | null = null;
    commands
      .shareQrPng({ code, px: QR_PX })
      .then((png) => {
        if (dead) return;
        url = URL.createObjectURL(new Blob([png], { type: "image/png" }));
        setQrUrl(url);
      })
      .catch((e) => !dead && setQrError(presetErrorText(e)));
    return () => {
      dead = true;
      if (url !== null) URL.revokeObjectURL(url);
    };
  }, [commands, code]);

  const copy = async () => {
    if (code === null) return;
    try {
      await navigator.clipboard.writeText(code);
      setSaved(null);
      setCopied(true);
    } catch {
      setError("The code could not be copied. Select it and copy it by hand.");
    }
  };
  const [copied, setCopied] = useState(false);

  const write = async (path: string, kind: ExportKind, overwrite: boolean) => {
    setBusy(true);
    try {
      await commands.shareExportPath({ id: preset.id, path, kind, overwrite });
      setReplace(null);
      setSaved(path);
    } catch (e) {
      if (!overwrite && whyOf(e) === "exists") setReplace({ path, kind });
      else {
        setReplace(null);
        setError(presetErrorText(e));
      }
    } finally {
      setBusy(false);
    }
  };

  const choose = async (kind: ExportKind) => {
    setError(null);
    setSaved(null);
    setReplace(null);
    const isFile = kind === "File";
    try {
      const path = await pickSavePath(isFile ? `${stem}.rawflowpreset` : `${stem}.png`, isFile ? "rawflow preset" : "PNG image", isFile ? "rawflowpreset" : "png");
      if (path !== null) await write(path, kind, false);
    } catch (e) {
      setError(presetErrorText(e));
    }
  };

  const go = (t: Tab) => {
    setTab(t);
    setError(null);
    setSaved(null);
    setReplace(null);
  };

  return (
    <Dialog title={`Share "${preset.name}"`} onClose={onClose}>
      <div role="tablist" aria-label="Share as" className="flex gap-2">
        {(
          [
            ["code", "Code"],
            ["qr", "QR code"],
            ["file", "File"],
          ] as [Tab, string][]
        ).map(([id, label]) => (
          <button key={id} type="button" role="tab" aria-selected={tab === id} className={tab === id ? btnPrimary : btn} onClick={() => go(id)}>
            {label}
          </button>
        ))}
      </div>
      <div role="tabpanel" className="flex flex-col gap-2">
        {tab === "code" &&
          (preset.has_lut ? (
            <p>{LUT_TEXT}</p>
          ) : (
            <>
              <p>Anyone with rawflow can paste this code with Import… → Paste code.</p>
              {codeError ? <p>⚠ {codeError}</p> : code === null ? <p>Making the code…</p> : <p className="break-all rounded border border-rf-line p-2 font-mono text-sm">{code}</p>}
              <div className="flex items-center gap-2">
                <button type="button" className={btnPrimary} disabled={code === null} onClick={() => void copy()}>
                  Copy code
                </button>
                {copied && <span role="status">✓ Copied</span>}
              </div>
            </>
          ))}
        {tab === "qr" &&
          (preset.has_lut ? (
            <p>{LUT_TEXT}</p>
          ) : (
            <>
              <p>Scan or drop this image into rawflow&apos;s Import… to add the preset.</p>
              {qrUrl && <img src={qrUrl} alt={`QR code for ${preset.name}`} className="h-40 w-40 bg-white" />}
              {qrError && <p>⚠ {qrError}</p>}
              <div>
                <button type="button" className={btnPrimary} disabled={busy} onClick={() => void choose({ QrPng: { px: QR_PX } })}>
                  Save image…
                </button>
              </div>
            </>
          ))}
        {tab === "file" && (
          <>
            <p>
              Saves <b>{stem}.rawflowpreset</b>
              {preset.has_lut ? " (with its LUT inside)" : ""}.
            </p>
            <div>
              <button type="button" className={btnPrimary} disabled={busy} onClick={() => void choose("File")}>
                Save file…
              </button>
            </div>
          </>
        )}
        {replace && (
          <div role="alert" className="flex flex-col gap-2">
            <p>⚠ A file with this name already exists.</p>
            <div className="flex gap-2">
              <button type="button" className={btn} onClick={() => setReplace(null)}>
                Cancel
              </button>
              <button type="button" className={btnPrimary} disabled={busy} onClick={() => void write(replace.path, replace.kind, true)}>
                Replace
              </button>
            </div>
          </div>
        )}
        {error && <p role="alert">⚠ {error}</p>}
        {saved && <p role="status">✓ Saved {saved}</p>}
      </div>
      <div className="flex justify-end gap-2">
        <button type="button" className={btn} onClick={onClose}>
          Close
        </button>
      </div>
    </Dialog>
  );
}
