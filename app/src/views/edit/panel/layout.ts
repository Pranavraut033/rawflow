// SPDX-License-Identifier: GPL-3.0-or-later
// The adaptive panel's layout as pure functions (S10 §2.4). Ids the UI does not know are kept in every result.
import type { PanelLayout } from "../../../bindings/PanelLayout";
import { CONTROLS, type Control, type GroupId } from "../../../controls";

export type { PanelLayout };

export const EMPTY_LAYOUT: PanelLayout = { pinned: [], hidden: [], promoted: [], reset_gen: 0 };

/** Promotion: a count of at least this, at most this many controls per start. */
export const PROMOTE_AT = 3;
export const PROMOTE_MAX = 2;

const strings = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);

/** A stored `panel_layout` of any shape as a layout; anything wrong falls back to the empty one (S09 §3.7). */
export function parseLayout(v: unknown): PanelLayout {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return EMPTY_LAYOUT;
  const o = v as Record<string, unknown>;
  const gen = o.reset_gen;
  return {
    pinned: strings(o.pinned),
    hidden: strings(o.hidden),
    promoted: strings(o.promoted),
    reset_gen: typeof gen === "number" && Number.isInteger(gen) && gen >= 0 ? gen : 0,
  };
}

const inGroup = (g: GroupId): Control[] => CONTROLS.filter((c) => c.group === g);
const append = (list: string[], ids: string[]): string[] => [...list, ...ids.filter((id, i) => !list.includes(id) && ids.indexOf(id) === i)];

/** Front controls of a group: default ones in table order minus `hidden`, then the others in `pinned` order. */
export function frontIds(group: GroupId, layout: PanelLayout): string[] {
  const all = inGroup(group);
  const defaults = all.filter((c) => c.front && !layout.hidden.includes(c.id)).map((c) => c.id);
  const added = layout.pinned.filter((id, i) => layout.pinned.indexOf(id) === i && all.some((c) => c.id === id && !c.front));
  return [...defaults, ...added];
}

/** Everything else in the group, in table order (what "More" opens). */
export function moreIds(group: GroupId, layout: PanelLayout): string[] {
  const front = frontIds(group, layout);
  return inGroup(group)
    .map((c) => c.id)
    .filter((id) => !front.includes(id));
}

/** Pin: append to `pinned` and leave `hidden`. */
export function pin(l: PanelLayout, id: string): PanelLayout {
  return { ...l, pinned: append(l.pinned, [id]), hidden: l.hidden.filter((x) => x !== id) };
}

/** Unpin: leave `pinned` and enter `hidden`. */
export function unpin(l: PanelLayout, id: string): PanelLayout {
  return { ...l, pinned: l.pinned.filter((x) => x !== id), hidden: append(l.hidden, [id]) };
}

/** Every group control id (not `strength`) is in `pinned`; `hidden` is empty. */
export function showEverything(l: PanelLayout): PanelLayout {
  const ids = CONTROLS.filter((c) => c.group !== null).map((c) => c.id);
  return { ...l, pinned: append(l.pinned, ids), hidden: [] };
}

/** The reset of S10 §2.4: the three lists empty, `reset_gen` one higher. */
export function resetLayout(l: PanelLayout): PanelLayout {
  return { pinned: [], hidden: [], promoted: [], reset_gen: l.reset_gen + 1 };
}

/** Add promoted controls: onto `promoted` and the end of `pinned`. */
export function promote(l: PanelLayout, ids: string[]): PanelLayout {
  return { ...l, promoted: append(l.promoted, ids), pinned: append(l.pinned, ids) };
}

/** Undo of a promotion: out of `pinned` and `promoted`, into `hidden` (never promoted again). */
export function undoPromotion(l: PanelLayout, ids: string[]): PanelLayout {
  return {
    ...l,
    pinned: l.pinned.filter((x) => !ids.includes(x)),
    promoted: l.promoted.filter((x) => !ids.includes(x)),
    hidden: append(l.hidden, ids),
  };
}

/** The More controls to promote at start: count >= 3, not hidden, not already front; highest count first, ties in table order, at most 2. */
export function toPromote(layout: PanelLayout, counts: Record<string, number>): string[] {
  const rows = CONTROLS.map((c, order) => ({ c, order, n: counts[c.id] ?? 0 })).filter(
    ({ c, n }) =>
      c.group !== null &&
      !c.front &&
      n >= PROMOTE_AT &&
      !layout.hidden.includes(c.id) &&
      !layout.pinned.includes(c.id) &&
      !layout.promoted.includes(c.id),
  );
  rows.sort((a, b) => b.n - a.n || a.order - b.order);
  return rows.slice(0, PROMOTE_MAX).map(({ c }) => c.id);
}

/** "Added Whites and Clarity to the panel because you use them often." (one or two controls). */
export function promotionText(ids: string[]): string {
  const names = ids.map((id) => CONTROLS.find((c) => c.id === id)?.label ?? id);
  const one = names.length === 1;
  return `Added ${names.join(" and ")} to the panel because you use ${one ? "it" : "them"} often.`;
}
