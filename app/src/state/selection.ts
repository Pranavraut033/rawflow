// SPDX-License-Identifier: GPL-3.0-or-later
// The one app-wide selection (PLAN entry 99): an ordered list of `ItemKey`s, shared by Library and the Edit filmstrip.
import type { Item } from "../bindings/Item";
import type { ItemKey } from "../bindings/ItemKey";

/** One string per key, for sets and equality. */
export const keyStr = (k: ItemKey): string => ("Hash" in k ? `h:${k.Hash}` : `p:${k.Pending}`);

/**
 * S04 item 15: `Pending(path)` becomes `Hash(hash)` in place. Keys that are equal afterwards collapse into the first,
 * order kept (two pending paths with one hash are one photo). Safe to call twice.
 */
export function swapKey(selection: ItemKey[], path: string, hash: string): ItemKey[] {
  const seen = new Set<string>();
  const out: ItemKey[] = [];
  for (const k of selection) {
    const next: ItemKey = "Pending" in k && k.Pending === path ? { Hash: hash } : k;
    const s = keyStr(next);
    if (!seen.has(s)) {
      seen.add(s);
      out.push(next);
    }
  }
  return out;
}

/** `swapKey` for every pending key whose photo now shows a hash (a re-query can learn what `photo_hashed` did not). */
export function settleKeys(selection: ItemKey[], items: Item[]): ItemKey[] {
  if (!selection.some((k) => "Pending" in k)) return selection;
  const hashed = new Map<string, string>();
  for (const i of items) if (i.path !== null && "Hash" in i.key) hashed.set(i.path, i.key.Hash);
  return selection.reduce((sel, k) => ("Pending" in k && hashed.has(k.Pending) ? swapKey(sel, k.Pending, hashed.get(k.Pending) as string) : sel), selection);
}

/** The keys of `items[from..to]`, either way round, in item order. */
export function rangeKeys(items: Item[], from: number, to: number): ItemKey[] {
  return items.slice(Math.min(from, to), Math.max(from, to) + 1).map((i) => i.key);
}

/** `key` removed when it is in the selection, else added at the end. */
export function toggleKey(selection: ItemKey[], key: ItemKey): ItemKey[] {
  const s = keyStr(key);
  return selection.some((k) => keyStr(k) === s) ? selection.filter((k) => keyStr(k) !== s) : [...selection, key];
}
