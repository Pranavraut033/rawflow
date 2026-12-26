// SPDX-License-Identifier: GPL-3.0-or-later
// Pure get / set / reset of one document field by its S10 §2.2 control id (an S01 §3.2 path).
// state/doc.ts has only the exposure helpers; the panel needs every field, so they live here.
import type { EditDoc } from "../../../bindings/EditDoc";
import type { Op } from "../../../bindings/Op";
import { CONTROLS, type Control } from "../../../controls";

type Obj = Record<string, unknown>;

const isObj = (v: unknown): v is Obj => typeof v === "object" && v !== null && !Array.isArray(v);

/** What an absent field shows when `Control.default` is null (S01 §3.2: S02 renders these as 1.0, 0, 1.0). */
const SHOWN_WHEN_ABSENT: Record<string, number> = {
  "detail.sharpen.radius": 1,
  "detail.sharpen.masking": 0,
  "effects.grain.size": 1,
};

export function controlById(id: string): Control | undefined {
  return CONTROLS.find((c) => c.id === id);
}

/** Decimals of a step: 0.05 -> 2, 0.1 -> 1, 1 -> 0. */
export function decimals(step: number): number {
  const s = String(step);
  const dot = s.indexOf(".");
  return dot < 0 ? 0 : s.length - dot - 1;
}

/** `v` clamped to `range` and rounded to the step's decimals, so repeated nudges do not drift. */
export function snap(v: number, range: readonly [number, number], step: number): number {
  const c = Math.min(range[1], Math.max(range[0], v));
  return Number(c.toFixed(decimals(step)));
}

/** The op name and the path inside it; `strength` lives on the document itself. */
function split(id: string): { op: string | null; path: string[] } {
  const parts = id.split(".");
  if (id === "strength") return { op: null, path: ["strength"] };
  return { op: parts[0] ?? "", path: parts.slice(1) };
}

function opBody(doc: EditDoc, name: string): Obj | undefined {
  const op = doc.ops?.find((o) => name in o) as Obj | undefined;
  const body = op?.[name];
  return isObj(body) ? body : undefined;
}

/** The field's stored value; undefined when absent. */
export function getField(doc: EditDoc, id: string): unknown {
  const { op, path } = split(id);
  let cur: unknown = op === null ? doc : opBody(doc, op);
  for (const key of path) {
    if (!isObj(cur)) return undefined;
    cur = cur[key];
  }
  return cur;
}

/** The number the control shows: the stored value, else the S01 default. */
export function readNumber(doc: EditDoc, c: { id: string; default?: unknown }): number {
  const v = getField(doc, c.id);
  if (typeof v === "number") return v;
  return typeof c.default === "number" ? c.default : (SHOWN_WHEN_ABSENT[c.id] ?? 0);
}

/** Sets a path in a copy of `obj`; an object left empty is dropped (canonical documents hold no empty ops). */
function put(obj: Obj, path: string[], value: unknown): Obj | undefined {
  const [head, ...rest] = path;
  if (head === undefined) return obj;
  const next: Obj = { ...obj };
  if (rest.length === 0) {
    if (value === undefined) delete next[head];
    else next[head] = value;
  } else {
    const child = put(isObj(obj[head]) ? obj[head] : {}, rest, value);
    if (child === undefined) delete next[head];
    else next[head] = child;
  }
  return Object.keys(next).length === 0 ? undefined : next;
}

/** A copy of `doc` with the field set; `undefined` makes it absent (the S01 default). Nothing else changes. */
export function setField(doc: EditDoc, id: string, value: unknown): EditDoc {
  const { op, path } = split(id);
  if (op === null) {
    const next: Obj = { ...doc };
    if (value === undefined) delete next.strength;
    else next.strength = value;
    return next as EditDoc;
  }
  const ops: Op[] = doc.ops ?? [];
  const i = ops.findIndex((o) => op in o);
  const body = i < 0 ? {} : (ops[i] as unknown as Obj)[op];
  const nextBody = put(isObj(body) ? body : {}, path, value);
  const nextOp = nextBody === undefined ? null : ({ [op]: nextBody } as unknown as Op);
  let nextOps: Op[];
  if (i < 0) nextOps = nextOp === null ? ops : [...ops, nextOp];
  else nextOps = nextOp === null ? ops.filter((_, j) => j !== i) : ops.map((o, j) => (j === i ? nextOp : o));
  const next: EditDoc = { ...doc, ops: nextOps };
  if (nextOps.length === 0) delete next.ops;
  return next;
}

/** The S01 default of a field: it is absent (S05 §2 item 3; `optics.distortion` absent means on). */
export function resetField(doc: EditDoc, id: string): EditDoc {
  return setField(doc, id, undefined);
}

/** The fields a control edits (a composite has several); none for `auto`, which sets `normalize`. */
export function fieldsOf(id: string): string[] {
  switch (id) {
    case "auto":
      return [];
    case "basic.hsl":
      return HUES.flatMap((hue) => ["h", "s", "l"].map((k) => `basic.hsl.${hue}.${k}`));
    case "basic.split_tone":
      return ["shadow_hue", "shadow_sat", "midtone_hue", "midtone_sat", "highlight_hue", "highlight_sat", "balance"].map(
        (k) => `basic.split_tone.${k}`,
      );
    case "curve":
      return ["luma", "r", "g", "b"].map((k) => `curve.${k}`);
    case "wb_picker":
      return ["basic.wb_pick"];
    default:
      return [id];
  }
}

/** The document with every field of the control at its S01 default. */
export const resetControl = (doc: EditDoc, id: string): EditDoc => fieldsOf(id).reduce(resetField, doc);

/** Same document, field for field. */
export const sameDoc = (a: EditDoc, b: EditDoc): boolean => JSON.stringify(a) === JSON.stringify(b);

export const HUES = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta"] as const;
