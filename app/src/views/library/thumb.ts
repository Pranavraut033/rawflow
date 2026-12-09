// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import type { Item } from "../../bindings/Item";
import type { ItemKey } from "../../bindings/ItemKey";
import { errorCode, useApi } from "../../ipc/client";

/** Rating and states as icon + text (never colour alone). */
export function itemStates(item: Item): string[] {
  const s: string[] = [];
  if (item.rating > 0) s.push(`★ ${item.rating}`);
  if (item.flag === "pick") s.push("✓ Kept");
  if (item.flag === "reject") s.push("✗ Rejected");
  if (item.edited) s.push("✎ Edited");
  if (item.export_state === "exported") s.push("⇪ Exported");
  if (item.export_state === "changed") s.push("↻ Changed since export");
  if (item.offline) s.push("⚠ Offline");
  return s;
}

/**
 * The thumbnail of one photo (null until there is one: a neutral tile): the `edited` one for an edited photo, falling
 * back to `base` on any error. It is requested only when `ref`'s element is near the viewport, or at once with `eager`
 * (the virtual grid mounts only tiles that are due) or without IntersectionObserver (jsdom). `unreadable` is true
 * when the file itself cannot be read (`E_FILE_UNREADABLE`, S10-A9). A new `rev` asks again for an `edited` thumbnail.
 */
export function useThumbnail(key: ItemKey, eager = false, edited = false, rev = 0) {
  const { commands, assetUrl } = useApi();
  const [src, setSrc] = useState<string | null>(null);
  const [unreadable, setUnreadable] = useState(false);
  const [el, ref] = useState<HTMLElement | null>(null);
  const [near, setNear] = useState(eager || typeof IntersectionObserver === "undefined");
  const keyJson = JSON.stringify(key);
  const editedRev = edited ? rev : 0; // an edit renames the `edited` file: a new `rev` asks again
  useEffect(() => {
    if (near || !el) return;
    const io = new IntersectionObserver((es) => es.some((e) => e.isIntersecting) && setNear(true), { rootMargin: "400px" });
    io.observe(el);
    return () => io.disconnect();
  }, [near, el]);
  useEffect(() => {
    if (!near) return;
    let dead = false;
    const k = JSON.parse(keyJson) as ItemKey;
    const base = () => commands.libraryThumbnail({ key: k, kind: "base" });
    (edited ? commands.libraryThumbnail({ key: k, kind: "edited" }).catch(base) : base())
      .then((p) => {
        if (dead) return;
        setSrc(assetUrl(p));
        setUnreadable(false);
      })
      .catch((e) => !dead && setUnreadable(errorCode(e) === "E_FILE_UNREADABLE"));
    return () => {
      dead = true;
    };
  }, [commands, assetUrl, keyJson, near, edited, editedRev]);
  return { src, unreadable, ref };
}
