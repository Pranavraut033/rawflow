// SPDX-License-Identifier: GPL-3.0-or-later
import type { Basic } from "../bindings/Basic";
import type { EditDoc } from "../bindings/EditDoc";
import type { Item } from "../bindings/Item";

/** The identity of a photo that survives its hash (Pending -> Hash): its path. */
export function itemId(item: Item): string {
  return item.path ?? ("Hash" in item.key ? item.key.Hash : item.key.Pending);
}

export const EMPTY_DOC: EditDoc = { v: 2 };

/** S01 §3.2 `basic.exposure_ev`: -3..3, step 0.05 (S10 §2.2). */
export const EXPOSURE = { min: -3, max: 3, step: 0.05 } as const;

export function readExposure(doc: EditDoc): number {
  const op = doc.ops?.find((o) => "basic" in o);
  return op && "basic" in op ? (op.basic.exposure_ev ?? 0) : 0;
}

/** The document with only `basic.exposure_ev` changed; everything else is kept as it came. */
export function withExposure(doc: EditDoc, ev: number): EditDoc {
  const ops = doc.ops ?? [];
  const basic = (b: Basic) => ({ basic: { ...b, exposure_ev: ev } });
  const i = ops.findIndex((o) => "basic" in o);
  const next =
    i < 0 ? [...ops, basic({})] : ops.map((o, j) => (j === i && "basic" in o ? basic(o.basic) : o));
  return { ...doc, ops: next };
}
