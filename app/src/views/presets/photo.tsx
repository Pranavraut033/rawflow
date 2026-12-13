// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets view draws its cards on the selected photo: a preview session of that photo, its stored
// document (to apply a preset over it), and the look thumbnails. Errors leave the cards as plain tiles.
import { useCallback, useEffect, useRef, useState } from "react";
import type { EditDoc } from "../../bindings/EditDoc";
import type { Item } from "../../bindings/Item";
import { errorText, useApi } from "../../ipc/client";
import { parseFrames } from "../../ipc/frame";
import { openLatest } from "../../ipc/previewOpen";
import { useApp } from "../../state/app";
import { withPreset } from "../../state/doc";

/** Look cards per look-thumbs call: small batches so the first cards show quickly. */
const BATCH = 6;
const THUMB_PX = 160;

let nextRequest = 1;

export interface PhotoLook {
  session: number | null;
  /** The photo's stored document; null while it loads, when there is no photo, or when it cannot be read. */
  doc: EditDoc | null;
  /** Commits `id` over the photo's edit; resolves to an error text, or null when it was written. */
  apply(id: string, name: string): Promise<string | null>;
}

/** The preview session and stored document of `item`; both close or reset when the photo changes. */
export function usePhotoLook(item: Item | null): PhotoLook {
  const { commands } = useApi();
  const { ensureHashed } = useApp();
  const path = item?.path ?? null;
  const keyHash = item && "Hash" in item.key ? item.key.Hash : null;
  const [session, setSession] = useState<number | null>(null);
  const [hash, setHash] = useState<string | null>(null);
  const [doc, setDoc] = useState<EditDoc | null>(null);

  useEffect(() => {
    setSession(null);
    if (path === null) return;
    let open: number | null = null;
    const cancel = openLatest(
      commands,
      "presets",
      path,
      (s) => {
        open = s;
        setSession(s);
      },
      () => {},
    );
    return () => {
      cancel();
      if (open !== null) commands.previewClose({ session: open }).catch(() => {});
    };
  }, [commands, path]);

  useEffect(() => {
    if (keyHash !== null) return setHash(keyHash);
    setHash(null);
    if (path === null) return;
    const abort = new AbortController();
    ensureHashed(path, abort.signal)
      .then((h) => !abort.signal.aborted && setHash(h))
      .catch(() => {});
    return () => abort.abort();
  }, [keyHash, path, ensureHashed]);

  useEffect(() => {
    setDoc(null);
    if (hash === null) return;
    let dead = false;
    commands
      .libraryState({ hash })
      .then((st) => !dead && setDoc("Current" in st.document ? st.document.Current : null))
      .catch(() => {});
    return () => {
      dead = true;
    };
  }, [commands, hash]);

  const apply = useCallback(
    async (id: string, name: string) => {
      if (hash === null || doc === null) return "Select a photo first.";
      try {
        // Read again: an edit made just before this view opened may have landed after the first read.
        const st = await commands.libraryState({ hash });
        if (!("Current" in st.document)) return "This photo's edits cannot be read, so no preset was applied.";
        const next = withPreset(st.document.Current, id);
        await commands.libraryCommit({ hash, doc_json: JSON.stringify(next), origin: "preset", reason: `${name} — chosen by you` });
        setDoc(next);
        return null;
      } catch (e) {
        return errorText(e);
      }
    },
    [commands, hash, doc],
  );

  return { session, doc, apply };
}

/** One thumbnail on its own canvas, not in the page; `Thumb` shows it. Only the RGBA view is read, so `rgba` may share a buffer. */
function canvasOf(f: { rgba: Uint8ClampedArray<ArrayBuffer>; width: number; height: number }): HTMLCanvasElement {
  const c = document.createElement("canvas");
  c.width = f.width;
  c.height = f.height;
  c.getContext("2d")?.putImageData(new ImageData(f.rgba, f.width, f.height), 0, 0);
  return c;
}

/**
 * Thumbnails of the photo under each preset in `ids`, over the rest of its edit (preset and strength left out), asked for
 * `settleMs` after the edit stops changing. Each is one detached canvas (no second copy of its pixels); all are freed
 * when the session changes or the view closes. Used by the Edit look panel and the Presets view.
 */
export function useLookThumbs(session: number | null, doc: EditDoc | null, ids: string[], settleMs = 0): Map<string, HTMLCanvasElement> {
  const { commands } = useApi();
  const store = useRef(new Map<string, HTMLCanvasElement>());
  const [thumbs, setThumbs] = useState(store.current);
  /** Canvases replaced by a newer drawing; freed once the cards show the new ones. */
  const retired = useRef<HTMLCanvasElement[]>([]);
  const docKey = JSON.stringify({ ...(doc ?? { v: 2 }), preset: undefined, strength: undefined });
  const idsKey = ids.join("\n");
  // After the cards' own effects have put the new canvases in, the replaced ones are freed (no blank flash).
  useEffect(() => {
    for (const c of retired.current.splice(0)) c.width = c.height = 0;
  }, [thumbs]);
  useEffect(
    () => () => {
      for (const c of store.current.values()) c.width = c.height = 0;
      store.current = new Map();
      setThumbs(store.current);
    },
    [session],
  );
  useEffect(() => {
    if (session === null || idsKey === "") return;
    let live = true;
    const want = idsKey.split("\n");
    const t = setTimeout(async () => {
      for (let i = 0; live && i < want.length; i += BATCH) {
        const batch = want.slice(i, i + BATCH);
        try {
          const buf = await commands.previewLookThumbs({ session, request_id: nextRequest++, doc_json: docKey, preset_ids: batch, long_edge: THUMB_PX });
          const frames = parseFrames(buf);
          if (!live || "error" in frames) return;
          const next = new Map(store.current);
          frames.forEach((f, k) => {
            const id = batch[k] ?? "";
            const old = next.get(id);
            if (old) retired.current.push(old);
            next.set(id, canvasOf(f));
          });
          store.current = next;
          setThumbs(next);
        } catch {
          return; // superseded, the session closed or the preset is gone: the card keeps its plain tile
        }
      }
    }, settleMs);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [commands, session, docKey, idsKey, settleMs]);
  return thumbs;
}

/**
 * A 4:3 tile showing the thumbnail canvas; a plain tile until one arrives. A canvas sits in one place only, so a
 * second tile of the same preset (the Presets detail panel) passes `copy` and draws its own.
 */
export function Thumb({ data, copy = false }: { data: HTMLCanvasElement | undefined; copy?: boolean }) {
  const box = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const b = box.current;
    if (!b || !data) return;
    let shown = data;
    if (copy) {
      shown = document.createElement("canvas");
      shown.width = data.width;
      shown.height = data.height;
      shown.getContext("2d")?.drawImage(data, 0, 0);
    }
    shown.className = "block h-full w-full object-cover";
    b.replaceChildren(shown);
    return () => {
      if (shown.parentNode === b) b.removeChild(shown);
      if (copy) shown.width = shown.height = 0;
    };
  }, [data, copy]);
  return <span ref={box} aria-hidden="true" className="block aspect-[4/3] w-full overflow-hidden bg-rf-photo-surround" />;
}
