// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import type { Item } from "../../bindings/Item";
import type { ItemKey } from "../../bindings/ItemKey";
import { errorCode, useApi } from "../../ipc/client";

/** Thumbnail calls in flight at once; each holds a decode in the core, so a fast scroll must not start hundreds. */
export const THUMBS_IN_FLIGHT = 4;

export interface Limiter {
  /** Runs `task` when a slot is free, newest waiting task first. `drop` forgets it if it has not started yet. */
  run<T>(task: () => Promise<T>): { done: Promise<T>; drop(): void };
}

/** At most `max` tasks run at once; the waiting ones start newest first (what was just scrolled to is on screen). */
export function limiter(max: number): Limiter {
  let running = 0;
  const waiting: (() => void)[] = [];
  const next = () => {
    while (running < max && waiting.length > 0) waiting.pop()?.();
  };
  return {
    run<T>(task: () => Promise<T>) {
      let start!: () => void;
      const done = new Promise<T>((resolve, reject) => {
        start = () => {
          running++;
          task()
            .then(resolve, reject)
            .finally(() => {
              running--;
              next();
            });
        };
      });
      waiting.push(start);
      next();
      return {
        done,
        drop() {
          const i = waiting.indexOf(start);
          if (i >= 0) waiting.splice(i, 1);
        },
      };
    },
  };
}

/** One limiter per API (a test's mock gets its own, so one that never answers cannot starve the next test). */
const limiters = new WeakMap<object, Limiter>();
function limiterFor(api: object): Limiter {
  let l = limiters.get(api);
  if (!l) limiters.set(api, (l = limiter(THUMBS_IN_FLIGHT)));
  return l;
}

/** Where a state belongs: the photo's cull state (rating, flag, offline) or its edit and export pipeline. */
export type StateKind = "cull" | "pipeline";
export interface ItemState {
  kind: StateKind;
  /** Icon + text (never colour alone). */
  text: string;
}

/** The photo's rating and states, each with its kind; the tile puts the two kinds in two fixed slots. */
export function itemStateList(item: Item): ItemState[] {
  const s: ItemState[] = [];
  const cull = (text: string) => s.push({ kind: "cull", text });
  const pipeline = (text: string) => s.push({ kind: "pipeline", text });
  if (item.rating > 0) cull(`★ ${item.rating}`);
  if (item.flag === "pick") cull("✓ Kept");
  if (item.flag === "reject") cull("✗ Rejected");
  if (item.edited) pipeline("✎ Edited");
  if (item.export_state === "exported") pipeline("⇪ Exported");
  if (item.export_state === "changed") pipeline("↻ Changed since export");
  if (item.offline) cull("⚠ Offline");
  return s;
}

/** Rating and states as icon + text (never colour alone). */
export function itemStates(item: Item): string[] {
  return itemStateList(item).map((t) => t.text);
}

/** The tile's states: the photo's own, then what the grid knows (cannot open, unreadable, working). */
export function tileStates(item: Item, unreadable: boolean, dropped: boolean, working: boolean): ItemState[] {
  return [
    ...itemStateList(item),
    ...(unreadable ? [{ kind: "cull" as const, text: "⚠ Cannot open" }] : []),
    ...(dropped ? [{ kind: "cull" as const, text: "⚠ Unreadable" }] : []),
    ...(working ? [{ kind: "pipeline" as const, text: "⟳ Working…" }] : []),
  ];
}

/**
 * The thumbnail of one photo (null until there is one: a neutral tile): the `edited` one for an edited photo, falling
 * back to `base` on any error. It is requested only when `ref`'s element is near the viewport, or at once with `eager`
 * (the virtual grid mounts only tiles that are due) or without IntersectionObserver (jsdom). `unreadable` is true
 * when the file itself cannot be read (`E_FILE_UNREADABLE`, S10-A9). A new `rev` asks again for an `edited` thumbnail.
 * Requests wait for one of `THUMBS_IN_FLIGHT` slots; one whose tile unmounts before its turn is never sent.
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
    const job = limiterFor(commands).run(() => (edited ? commands.libraryThumbnail({ key: k, kind: "edited" }).catch(base) : base()));
    job.done
      .then((p) => {
        if (dead) return;
        setSrc(assetUrl(p));
        setUnreadable(false);
      })
      .catch((e) => !dead && setUnreadable(errorCode(e) === "E_FILE_UNREADABLE"));
    return () => {
      dead = true;
      job.drop();
    };
  }, [commands, assetUrl, keyJson, near, edited, editedRev]);
  return { src, unreadable, ref };
}
