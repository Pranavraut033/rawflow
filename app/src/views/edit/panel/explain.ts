// SPDX-License-Identifier: GPL-3.0-or-later
// What the "?" renders (S12 §2.1 item 3): two copies of the document, the control at each `push` value.
import type { EditDoc } from "../../../bindings/EditDoc";
import type { ExplainView } from "../../../bindings/ExplainView";
import { text } from "../../../text";
import { HUES, getField, setField } from "./fields";

export type HslTab = "h" | "s" | "l";

export interface ExplainPlan {
  docs: [EditDoc, EditDoc];
  /** The two push values, for the pane labels. */
  values: [unknown, unknown];
  view: ExplainView;
}

/** Two renders differing by at most this in every channel show `help.no_change` instead (of 255). */
export const NO_CHANGE_MAX = 2;

const FIT: ExplainView = { fit: { w: 480, h: 320 } };
/** A fitted render skips kernels below 0.3 px, so these are looked at 1:1 (S12 item 3). */
const CROP: ExplainView = { crop1to1: { w: 240, h: 160 } };

function pushed(doc: EditDoc, id: string, value: unknown, tab: HslTab): EditDoc {
  switch (id) {
    case "basic.hsl":
      return HUES.reduce((d, hue) => setField(d, `basic.hsl.${hue}.${tab}`, value), doc);
    case "curve":
      return setField(doc, "curve.luma", value);
    case "wb_picker":
      return setField(doc, "basic.wb_pick", value);
    case "basic.split_tone":
      return Object.entries(value as Record<string, unknown>).reduce(
        (d, [field, v]) => setField(d, `basic.split_tone.${field}`, v),
        doc,
      );
    default:
      return setField(doc, id, value);
  }
}

/** The plan for control `id` on `doc`; null when the text file gives it no two-value `push` (`auto`). */
export function explainPlan(id: string, doc: EditDoc, tab: HslTab = "h"): ExplainPlan | null {
  const entry = text(id);
  const push = entry?.push;
  if (!Array.isArray(push) || push.length !== 2) return null;
  // A companion value is set when the field it names is 0 in the document, so the two renders differ.
  let base = doc;
  for (const [field, v] of Object.entries(entry?.with ?? {})) {
    const have = getField(doc, field);
    if (have === undefined || have === 0) base = setField(base, field, v);
  }
  return {
    docs: [pushed(base, id, push[0], tab), pushed(base, id, push[1], tab)],
    values: [push[0], push[1]],
    view: id.startsWith("detail.") || id.startsWith("effects.grain.") ? CROP : FIT,
  };
}

/** The largest difference in any colour channel between two RGBA8 frames; Infinity when their sizes differ. */
export function maxChannelDiff(a: Uint8ClampedArray, b: Uint8ClampedArray): number {
  if (a.length !== b.length) return Infinity;
  let max = 0;
  for (let i = 0; i < a.length; i++) {
    if (i % 4 === 3) continue;
    const d = Math.abs((a[i] ?? 0) - (b[i] ?? 0));
    if (d > max) max = d;
  }
  return max;
}
