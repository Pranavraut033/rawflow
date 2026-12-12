// SPDX-License-Identifier: GPL-3.0-or-later
// The info card of the focused photo (S10 §2.7.2): name, size, capture time, ISO, focal length, its preset, export state.
import { useEffect, useState } from "react";
import type { Item } from "../../bindings/Item";
import type { Meta } from "../../bindings/Meta";
import { useApi } from "../../ipc/client";

const EXPORT_TEXT = { left: "Not exported", exported: "Exported", changed: "Changed since export" } as const;

export function InfoCard({ item }: { item: Item | null }) {
  const { commands } = useApi();
  const [meta, setMeta] = useState<Meta | null>(null);
  const [look, setLook] = useState<string | null>(null);
  const path = item?.path ?? null;
  const hash = item && "Hash" in item.key ? item.key.Hash : null;
  const edited = item?.edited ?? false;

  // Both reads may fail (a missing file, a pending photo): the card then shows what the item already says.
  useEffect(() => {
    setMeta(null);
    if (path === null) return;
    let off = false;
    commands
      .libraryMetadata({ path })
      .then((m) => !off && setMeta(m))
      .catch(() => {});
    return () => {
      off = true;
    };
  }, [commands, path]);
  useEffect(() => {
    setLook(null);
    if (hash === null || !edited) return;
    let off = false;
    commands
      .libraryState({ hash })
      .then((s) => {
        if (off || !("Current" in s.document)) return;
        const d = s.document.Current;
        setLook(d.preset ? `${d.preset}${d.strength === undefined ? "" : `, ${Math.round(d.strength * 100)} %`}` : "own edits");
      })
      .catch(() => {});
    return () => {
      off = true;
    };
  }, [commands, hash, edited]);

  if (!item)
    return (
      <section aria-label="Info" className="p-2.5 text-rf-muted">
        <p>No photo focused.</p>
      </section>
    );
  const mp = meta && meta.width > 0 && meta.height > 0 ? `${Math.round((meta.width * meta.height) / 1e5) / 10} MP` : null;
  const shot = [meta?.iso != null ? `ISO ${meta.iso}` : null, meta?.focal_mm != null ? `${meta.focal_mm} mm` : null].filter(Boolean);
  return (
    <section aria-label="Info" className="flex flex-col gap-0.5 p-2.5 text-xs text-rf-muted">
      <b className="pb-1 text-sm font-semibold text-rf-text">Info</b>
      <span className="truncate">{[item.name, mp].filter(Boolean).join(" · ")}</span>
      <span>{meta?.captured_at ?? item.captured_at ?? "No capture time"}</span>
      {shot.length > 0 && <span>{shot.join(" · ")}</span>}
      <span>{item.edited ? `✎ Edit: ${look ?? "edited"}` : "No edits"}</span>
      <span>⇪ {EXPORT_TEXT[item.export_state]}</span>
    </section>
  );
}
