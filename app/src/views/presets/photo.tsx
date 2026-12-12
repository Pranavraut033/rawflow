// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets view draws its cards on the selected photo: a preview session of that photo, its stored
// document (to apply a preset over it), and the look thumbnails. Errors leave the cards as plain tiles.
import { useCallback, useEffect, useRef, useState } from "react";
import type { EditDoc } from "../../bindings/EditDoc";
import type { Item } from "../../bindings/Item";
import { errorText, useApi } from "../../ipc/client";
import { parseFrames } from "../../ipc/frame";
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
    let dead = false;
    let open: number | null = null;
    commands
      .previewOpen({ path, wb: "as_shot" })
      .then((s) => {
        if (dead) return void commands.previewClose({ session: s }).catch(() => {});
        open = s;
        setSession(s);
      })
      .catch(() => {});
    return () => {
      dead = true;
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

/** Thumbnails of the photo under each preset in `ids`, over the rest of its edit (preset and strength left out). */
export function useLookThumbs(session: number | null, doc: EditDoc | null, ids: string[]): Map<string, ImageData> {
  const { commands } = useApi();
  const [thumbs, setThumbs] = useState(() => new Map<string, ImageData>());
  const docKey = JSON.stringify({ ...(doc ?? { v: 2 }), preset: undefined, strength: undefined });
  const idsKey = ids.join("\n");
  useEffect(() => {
    setThumbs(new Map());
  }, [session, docKey]);
  useEffect(() => {
    if (session === null || idsKey === "") return;
    let live = true;
    const want = idsKey.split("\n");
    void (async () => {
      for (let i = 0; live && i < want.length; i += BATCH) {
        const batch = want.slice(i, i + BATCH);
        try {
          const buf = await commands.previewLookThumbs({ session, request_id: nextRequest++, doc_json: docKey, preset_ids: batch, long_edge: THUMB_PX });
          const frames = parseFrames(buf);
          if (!live || "error" in frames) return;
          setThumbs((m) => {
            const next = new Map(m);
            frames.forEach((f, k) => next.set(batch[k] ?? "", new ImageData(new Uint8ClampedArray(f.rgba), f.width, f.height)));
            return next;
          });
        } catch {
          return; // the session closed or the preset is gone: the card keeps its plain tile
        }
      }
    })();
    return () => {
      live = false;
    };
  }, [commands, session, docKey, idsKey]);
  return thumbs;
}

/** A 4:3 tile with the thumbnail drawn in; a plain tile until one arrives. */
export function Thumb({ data }: { data: ImageData | undefined }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c || !data) return;
    c.width = data.width;
    c.height = data.height;
    c.getContext("2d")?.putImageData(data, 0, 0);
  }, [data]);
  return <canvas ref={ref} aria-hidden="true" className="block aspect-[4/3] w-full bg-rf-photo-surround object-cover" />;
}
