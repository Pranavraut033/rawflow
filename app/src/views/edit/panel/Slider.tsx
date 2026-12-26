// SPDX-License-Identifier: GPL-3.0-or-later
// One range slider with a typed value field, and S05's commit rules: a drag previews and commits once on release,
// arrow nudges commit after 600 ms of quiet, a typed value commits on Enter, a reset commits the S01 default.
import { useEffect, useId, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import type { EditDoc } from "../../../bindings/EditDoc";
import { useEdit } from "../context";
import { useCommitFrom, useLatestEdit } from "./common";
import { decimals, readNumber, resetField, sameDoc, setField, snap } from "./fields";

/** An arrow nudge commits after this much quiet (S05-A3). */
export const NUDGE_QUIET_MS = 600;

export interface SliderSpec {
  /** The field this slider edits (an S01 §3.2 path). */
  id: string;
  /** The control whose use count it raises: the composite's id for HSL and colour grading. */
  usageId: string;
  label: string;
  range: readonly [number, number];
  step: number;
  /** What an absent field shows. */
  fallback?: number;
}

/** A gesture not yet committed: the document it started from and the values it went through. */
interface Gesture {
  base: EditDoc;
  start: number;
  value: number;
}

const ARROWS: Record<string, number> = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 };
const OTHER_KEYS = ["Home", "End", "PageUp", "PageDown"];

export function Slider({ spec, disabled }: { spec: SliderSpec; disabled: boolean }) {
  const { id, usageId, label, range, step } = spec;
  const { doc } = useEdit();
  const edit = useLatestEdit();
  const commitFrom = useCommitFrom();
  const uid = useId();
  const [gesture, setGesture] = useState<number | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const g = useRef<Gesture | null>(null);
  const draftRef = useRef<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const unreg = useRef<(() => void) | null>(null);
  const flushRef = useRef<() => void>(() => {});

  const current = readNumber(doc, { id, default: spec.fallback ?? 0 });
  const shown = gesture ?? current;
  const dec = decimals(step);
  const text = shown.toFixed(dec);
  // The fill grows from zero (or the range's low end when zero is outside it), so the push direction shows.
  const pct = (v: number) => ((v - range[0]) / (range[1] - range[0])) * 100;
  const zero = pct(Math.min(Math.max(0, range[0]), range[1]));
  const at = pct(shown);
  const fill = { "--rf-from": `${Math.min(zero, at)}%`, "--rf-to": `${Math.max(zero, at)}%`, "--rf-zero": `${zero}%` } as CSSProperties;

  const arm = () => {
    unreg.current ??= edit.current.onFlush(() => flushRef.current());
  };
  const disarm = () => {
    if (g.current === null && draftRef.current === null) {
      unreg.current?.();
      unreg.current = null;
    }
  };

  /** End the slider gesture: one commit if the value moved, nothing (and the committed look back) if not. */
  const finish = () => {
    clearTimeout(timer.current);
    const cur = g.current;
    g.current = null;
    setGesture(null);
    disarm();
    if (!cur) return;
    if (cur.value === cur.start) edit.current.preview(cur.base);
    else commitFrom(usageId, setField(cur.base, id, cur.value));
  };

  const commitTyped = () => {
    const raw = draftRef.current;
    draftRef.current = null;
    setDraft(null);
    disarm();
    if (raw === null) return;
    const n = Number(raw.trim().replace(",", "."));
    if (raw.trim() === "" || !Number.isFinite(n)) return;
    const base = edit.current.doc;
    const v = snap(n, range, step);
    if (v === readNumber(base, { id, default: spec.fallback ?? 0 })) return;
    commitFrom(usageId, setField(base, id, v));
  };

  flushRef.current = () => {
    finish();
    commitTyped();
  };

  useEffect(
    () => () => {
      flushRef.current();
      unreg.current?.();
    },
    [],
  );

  const begin = (): Gesture => {
    g.current ??= { base: edit.current.doc, start: current, value: current };
    return g.current;
  };

  const move = (v: number) => {
    const cur = begin();
    cur.value = v;
    setGesture(v);
    edit.current.preview(setField(cur.base, id, v));
  };

  const reset = () => {
    clearTimeout(timer.current);
    const base = g.current?.base ?? edit.current.doc;
    g.current = null;
    setGesture(null);
    disarm();
    const next = resetField(base, id);
    if (sameDoc(next, base)) return void edit.current.preview(base);
    commitFrom(usageId, next);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "Backspace") {
      e.preventDefault();
      return reset();
    }
    if (OTHER_KEYS.includes(e.key)) return e.preventDefault();
    const dir = ARROWS[e.key];
    if (dir === undefined) return;
    e.preventDefault();
    const cur = begin();
    const v = snap(cur.value + dir * step * (e.shiftKey ? 10 : 1), range, step);
    if (v === cur.value) return;
    move(v);
    arm();
    clearTimeout(timer.current);
    timer.current = setTimeout(finish, NUDGE_QUIET_MS);
  };

  return (
    <div className="grid grid-cols-[78px_minmax(0,1fr)_46px] items-center gap-1.5">
      <label htmlFor={uid} className="truncate text-rf-muted" title={label}>
        {label}
      </label>
      <input
        id={uid}
        type="range"
        min={range[0]}
        max={range[1]}
        step={step}
        value={shown}
        disabled={disabled}
        aria-valuetext={text}
        className="rf-range h-6 w-full min-w-0"
        style={fill}
        onChange={(e) => move(snap(Number(e.target.value), range, step))}
        onPointerUp={finish}
        onPointerCancel={finish}
        onLostPointerCapture={finish}
        onBlur={finish}
        onDoubleClick={reset}
        onKeyDown={onKeyDown}
      />
        <input
          type="text"
          inputMode="decimal"
          aria-label={`${label} value`}
          value={draft ?? text}
          disabled={disabled}
          className="h-6 w-full rounded border border-transparent bg-transparent px-1 text-right text-rf-text tabular-nums hover:border-rf-line focus:border-rf-line focus:bg-rf-bg"
          onFocus={(e) => e.currentTarget.select()}
          onChange={(e) => {
            draftRef.current = e.target.value;
            setDraft(e.target.value);
            arm();
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              commitTyped();
            } else if (e.key === "Escape" && draftRef.current !== null) {
              e.preventDefault();
              draftRef.current = null;
              setDraft(null);
              disarm();
            }
          }}
          onBlur={commitTyped}
        />
    </div>
  );
}
