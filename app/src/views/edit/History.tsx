// SPDX-License-Identifier: GPL-3.0-or-later
// The History list of the active photo (S05 §2.15): newest first, a marker on the cursor, click restores.
import { useEffect, useState } from "react";
import type { HistoryEntry } from "../../bindings/HistoryEntry";
import type { PresetEntry } from "../../bindings/PresetEntry";
import { useApi } from "../../ipc/client";
import { SUMMARY } from "../../components/ui";

/** Short date and time in the system locale (S05-A45: en-GB gives "07/12/2026, 14:05"). */
export function formatWhen(iso: string, locale: string = navigator.language): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "short" }).format(d);
}

const UNREADABLE = "This edit could not be read, so it cannot be restored.";

interface Row {
  entry: HistoryEntry;
  label: string;
}

export function History({
  hash,
  rev,
  presets,
  disabled,
  onRestore,
}: {
  hash: string | null;
  /** Raised after every write, so the list is read again. */
  rev: number;
  presets: PresetEntry[];
  disabled: boolean;
  onRestore(seq: number): void;
}) {
  const { commands } = useApi();
  const [rows, setRows] = useState<Row[] | null>(null);

  useEffect(() => {
    if (!hash) return;
    let dead = false;
    (async () => {
      const entries = await commands.libraryHistory({ hash });
      const out = await Promise.all(
        entries.map(async (entry): Promise<Row> => {
          const id = "Current" in entry.document ? entry.document.Current.preset : undefined;
          const name = presets.find((p) => p.id === id)?.name ?? null;
          const label = await commands
            .editOriginLabel({ origin: entry.origin, label: entry.label, preset_name: name, device_name: entry.device })
            .catch(() => entry.label ?? entry.origin);
          return { entry, label };
        }),
      );
      if (!dead) setRows(out);
    })().catch(() => !dead && setRows([]));
    return () => {
      dead = true;
    };
  }, [commands, hash, rev, presets]);

  return (
    <section aria-label="History">
      <details className="group border-b border-rf-line">
        <summary className={SUMMARY}>History</summary>
        {rows !== null && rows.length === 0 && <p className="px-2.5 pb-2 text-rf-muted">No edits yet.</p>}
        <ol className="flex flex-col px-1.5 pb-2">
          {rows?.map(({ entry, label }) => (
            <li key={entry.seq}>
              <button
                type="button"
                className="flex min-h-7 w-full items-center gap-2 rounded-md px-2 text-left hover:bg-rf-line disabled:opacity-50"
                disabled={disabled || !entry.readable}
                title={entry.readable ? undefined : UNREADABLE}
                aria-current={entry.is_cursor ? "true" : undefined}
                onClick={() => onRestore(entry.seq)}
              >
                <span className="min-w-0 flex-1 truncate">
                  {entry.is_cursor ? "● " : ""}
                  {label}
                </span>
                <span className="shrink-0 text-xs text-rf-muted">{formatWhen(entry.created_at)}</span>
              </button>
            </li>
          ))}
        </ol>
      </details>
    </section>
  );
}
