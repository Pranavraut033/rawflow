// SPDX-License-Identifier: GPL-3.0-or-later
import type { Basic } from "../bindings/Basic";
import type { EditDoc } from "../bindings/EditDoc";
import type { Geometry } from "../bindings/Geometry";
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

/** `patch` over `cur`; a field set to `undefined` is removed (absent = default, S01 §3.1). */
function merge<T extends object>(cur: T | undefined, patch: Partial<T>): T {
  const out: Record<string, unknown> = { ...cur, ...patch };
  for (const k of Object.keys(out)) if (out[k] === undefined) delete out[k];
  return out as T;
}

/** The document with `patch` applied to its `basic` op; an op left empty is dropped. */
export function withBasic(doc: EditDoc, patch: Partial<Basic>): EditDoc {
  const ops = doc.ops ?? [];
  const i = ops.findIndex((o) => "basic" in o);
  const op = ops[i];
  const next = merge(op && "basic" in op ? op.basic : undefined, patch);
  const rest = ops.filter((_, j) => j !== i);
  return withOps(doc, Object.keys(next).length === 0 ? rest : i < 0 ? [...rest, { basic: next }] : [...rest.slice(0, i), { basic: next }, ...rest.slice(i)]);
}

/** `ops` is omitted when empty, so a document edited back to nothing equals the one that never had any. */
function withOps(doc: EditDoc, ops: NonNullable<EditDoc["ops"]>): EditDoc {
  const out: EditDoc = { ...doc, ops };
  if (ops.length === 0) delete out.ops;
  return out;
}

export function readGeometry(doc: EditDoc): Geometry {
  const op = doc.ops?.find((o) => "geometry" in o);
  return op && "geometry" in op ? op.geometry : {};
}

/** The document with `patch` applied to its `geometry` op; an op left empty is dropped. */
export function withGeometry(doc: EditDoc, patch: Partial<Geometry>): EditDoc {
  const ops = doc.ops ?? [];
  const i = ops.findIndex((o) => "geometry" in o);
  const next = merge(readGeometry(doc), patch);
  const rest = ops.filter((_, j) => j !== i);
  return withOps(doc, Object.keys(next).length === 0 ? rest : i < 0 ? [...rest, { geometry: next }] : [...rest.slice(0, i), { geometry: next }, ...rest.slice(i)]);
}

/** S05 §2.12: the preset at full strength, ops untouched. */
export function withPreset(doc: EditDoc, id: string): EditDoc {
  return { ...doc, preset: id, strength: 1 };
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
