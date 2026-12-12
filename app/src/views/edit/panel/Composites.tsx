// SPDX-License-Identifier: GPL-3.0-or-later
// The controls that are not a plain slider: switches, the white balance choice, the tone curve, HSL, split toning,
// and the buttons that hand over to a tool or turn the photo.
import { useState } from "react";
import type { EditDoc } from "../../../bindings/EditDoc";
import { runAction } from "../../../keys";
import { btn } from "../../../components/ui";
import { useEdit } from "../context";
import { useCommitFrom, useLatestEdit } from "./common";
import { getField, HUES, resetField, sameDoc, setField } from "./fields";
import { Slider, type SliderSpec } from "./Slider";

/** A document with `id` set to `v`, or absent when `v` is the default (the canonical form). */
const withValue = (doc: EditDoc, id: string, v: unknown, dflt: unknown): EditDoc =>
  v === dflt ? resetField(doc, id) : setField(doc, id, v);

export function Switch({ id, label, dflt, disabled }: { id: string; label: string; dflt: boolean; disabled: boolean }) {
  const { doc } = useEdit();
  const edit = useLatestEdit();
  const commitFrom = useCommitFrom();
  const stored = getField(doc, id);
  const on = typeof stored === "boolean" ? stored : dflt;
  const change = (v: boolean) => {
    const next = withValue(edit.current.doc, id, v, dflt);
    if (!sameDoc(next, edit.current.doc)) commitFrom(id, next);
  };
  return (
    <label className="flex items-center justify-between gap-2">
      <span>{label}</span>
      <input
        type="checkbox"
        role="switch"
        checked={on}
        disabled={disabled}
        className="size-4 accent-rf-accent"
        onChange={(e) => change(e.target.checked)}
        onKeyDown={(e) => {
          if (e.key !== "Backspace") return;
          e.preventDefault();
          change(dflt);
        }}
      />
    </label>
  );
}

const WB_CHOICES: [string, string][] = [
  ["as_shot", "As shot"],
  ["daylight", "Daylight"],
  ["cloudy", "Cloudy"],
  ["shade", "Shade"],
  ["tungsten", "Tungsten"],
  ["fluorescent", "Fluorescent"],
  ["flash", "Flash"],
];

export function WbChoice({ label, disabled }: { label: string; disabled: boolean }) {
  const id = "basic.wb_preset";
  const { doc } = useEdit();
  const edit = useLatestEdit();
  const commitFrom = useCommitFrom();
  const value = typeof getField(doc, id) === "string" ? (getField(doc, id) as string) : "as_shot";
  return (
    <label className="flex items-center justify-between gap-2">
      <span>{label}</span>
      <select
        value={value}
        disabled={disabled}
        className="h-6 rounded-md border border-rf-line bg-rf-bg px-1 text-rf-text"
        onChange={(e) => {
          const next = withValue(edit.current.doc, id, e.target.value, "as_shot");
          if (!sameDoc(next, edit.current.doc)) commitFrom(id, next);
        }}
      >
        {WB_CHOICES.map(([v, name]) => (
          <option key={v} value={v}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
}

export function ActionButton({ action, children, disabled }: { action: string; children: string; disabled: boolean }) {
  return (
    <button type="button" className={btn} disabled={disabled} onClick={() => runAction(action, null)}>
      {children}
    </button>
  );
}

export function RotateButtons({ disabled }: { disabled: boolean }) {
  const id = "geometry.rotate";
  const edit = useLatestEdit();
  const commitFrom = useCommitFrom();
  const turn = (by: number) => {
    const d = edit.current.doc;
    const cur = getField(d, id);
    const next = (((typeof cur === "number" ? cur : 0) + by) % 360 + 360) % 360;
    commitFrom(id, withValue(d, id, next, 0));
  };
  return (
    <div className="flex gap-2">
      <button type="button" className={btn} disabled={disabled} onClick={() => turn(-90)}>
        Rotate left
      </button>
      <button type="button" className={btn} disabled={disabled} onClick={() => turn(90)}>
        Rotate right
      </button>
    </div>
  );
}

const HSL_TABS: { tab: "h" | "s" | "l"; name: string }[] = [
  { tab: "h", name: "Hue" },
  { tab: "s", name: "Saturation" },
  { tab: "l", name: "Luminance" },
];

export function Hsl({ tab, onTab, disabled }: { tab: "h" | "s" | "l"; onTab(t: "h" | "s" | "l"): void; disabled: boolean }) {
  const name = HSL_TABS.find((t) => t.tab === tab)?.name ?? "";
  return (
    <div className="flex flex-col gap-2">
      <div role="tablist" aria-label="HSL" className="flex gap-1">
        {HSL_TABS.map((t) => (
          <button
            key={t.tab}
            type="button"
            role="tab"
            aria-selected={t.tab === tab}
            className={`${btn} ${t.tab === tab ? "border-rf-text" : ""}`}
            onClick={() => onTab(t.tab)}
          >
            {t.name}
          </button>
        ))}
      </div>
      {HUES.map((hue) => (
        <Slider
          key={`${hue}.${tab}`}
          disabled={disabled}
          spec={{
            id: `basic.hsl.${hue}.${tab}`,
            usageId: "basic.hsl",
            label: `${hue[0]?.toUpperCase()}${hue.slice(1)} ${name.toLowerCase()}`,
            range: [-100, 100],
            step: 1,
          }}
        />
      ))}
    </div>
  );
}

const SPLIT: SliderSpec[] = [
  { id: "basic.split_tone.shadow_hue", usageId: "basic.split_tone", label: "Shadow hue", range: [0, 360], step: 1 },
  { id: "basic.split_tone.shadow_sat", usageId: "basic.split_tone", label: "Shadow saturation", range: [0, 100], step: 1 },
  { id: "basic.split_tone.highlight_hue", usageId: "basic.split_tone", label: "Highlight hue", range: [0, 360], step: 1 },
  { id: "basic.split_tone.highlight_sat", usageId: "basic.split_tone", label: "Highlight saturation", range: [0, 100], step: 1 },
  { id: "basic.split_tone.balance", usageId: "basic.split_tone", label: "Balance", range: [-100, 100], step: 1 },
];

export function SplitTone({ disabled }: { disabled: boolean }) {
  return (
    <div className="flex flex-col gap-2">
      {SPLIT.map((s) => (
        <Slider key={s.id} spec={s} disabled={disabled} />
      ))}
    </div>
  );
}

type Point = [number, number];
const IDENTITY: Point[] = [
  [0, 0],
  [1, 1],
];
const CHANNELS = [
  { ch: "luma", name: "Luma" },
  { ch: "r", name: "Red" },
  { ch: "g", name: "Green" },
  { ch: "b", name: "Blue" },
] as const;
/** S01 §3.2: x increases by at least this per point; at most 16 points. */
const MIN_DX = 1 / 1024;
const MAX_POINTS = 16;

function readPoints(doc: EditDoc, ch: string): Point[] {
  const v = getField(doc, `curve.${ch}`);
  return Array.isArray(v) ? (v as Point[]) : IDENTITY;
}

/** A number box that commits on Enter or blur when the text is a different number. */
function NumBox({ label, value, disabled, onCommit }: { label: string; value: number; disabled: boolean; onCommit(v: number): void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const done = () => {
    const n = Number((draft ?? "").replace(",", "."));
    setDraft(null);
    if (draft !== null && draft.trim() !== "" && Number.isFinite(n) && n !== value) onCommit(n);
  };
  return (
    <input
      type="text"
      inputMode="decimal"
      aria-label={label}
      value={draft ?? String(value)}
      disabled={disabled}
      className="w-16 rounded border border-rf-line bg-rf-bg px-1 text-right text-rf-text"
      onChange={(e) => setDraft(e.target.value)}
      onKeyDown={(e) => {
        if (e.key !== "Enter") return;
        e.preventDefault();
        done();
      }}
      onBlur={done}
    />
  );
}

/** The tone curve as a list of points per channel (a drawn editor can replace this list; the document is the same). */
export function Curve({ disabled }: { disabled: boolean }) {
  const { doc } = useEdit();
  const edit = useLatestEdit();
  const commitFrom = useCommitFrom();
  const [ch, setCh] = useState<(typeof CHANNELS)[number]["ch"]>("luma");
  const points = readPoints(doc, ch);
  const name = CHANNELS.find((c) => c.ch === ch)?.name ?? "";

  const write = (next: Point[]) => {
    const identity = JSON.stringify(next) === JSON.stringify(IDENTITY);
    const d = identity ? resetField(edit.current.doc, `curve.${ch}`) : setField(edit.current.doc, `curve.${ch}`, next);
    if (!sameDoc(d, edit.current.doc)) commitFrom("curve", d);
  };
  const clamp01 = (v: number) => Math.min(1, Math.max(0, Number(v.toFixed(4))));
  const setY = (i: number, y: number) => write(points.map((p, j): Point => (j === i ? [p[0], clamp01(y)] : p)));
  const setX = (i: number, x: number) => {
    const nx = clamp01(x);
    const prev = points[i - 1]?.[0] ?? -1;
    const next = points[i + 1]?.[0] ?? 2;
    if (nx - prev < MIN_DX || next - nx < MIN_DX) return;
    write(points.map((p, j): Point => (j === i ? [nx, p[1]] : p)));
  };
  const add = () => {
    if (points.length >= MAX_POINTS) return;
    let at = 0; // the widest gap gets the new point
    for (let i = 1; i < points.length - 1; i++) {
      if (points[i + 1][0] - points[i][0] > points[at + 1][0] - points[at][0]) at = i;
    }
    const a = points[at];
    const b = points[at + 1];
    const mid: Point = [clamp01((a[0] + b[0]) / 2), clamp01((a[1] + b[1]) / 2)];
    write([...points.slice(0, at + 1), mid, ...points.slice(at + 1)]);
  };
  const remove = (i: number) => {
    if (points.length > 2) write(points.filter((_, j) => j !== i));
  };

  return (
    <div className="flex flex-col gap-2">
      <div role="tablist" aria-label="Curve channel" className="flex gap-1">
        {CHANNELS.map((c) => (
          <button
            key={c.ch}
            type="button"
            role="tab"
            aria-selected={c.ch === ch}
            className={`${btn} ${c.ch === ch ? "border-rf-text" : ""}`}
            onClick={() => setCh(c.ch)}
          >
            {c.name}
          </button>
        ))}
      </div>
      <svg viewBox="0 0 100 100" role="img" aria-label={`${name} curve`} className="h-24 w-24 border border-rf-line">
        <polyline fill="none" stroke="currentColor" strokeWidth="2" points={points.map(([x, y]) => `${x * 100},${100 - y * 100}`).join(" ")} />
      </svg>
      <ul className="flex flex-col gap-1">
        {points.map(([x, y], i) => {
          const end = i === 0 || i === points.length - 1;
          return (
            <li key={i} className="flex items-center gap-1">
              <span className="w-12">Point {i + 1}</span>
              {end ? (
                <span className="w-16 text-right">{x}</span>
              ) : (
                <NumBox label={`${name} point ${i + 1} input`} value={x} disabled={disabled} onCommit={(v) => setX(i, v)} />
              )}
              <NumBox label={`${name} point ${i + 1} output`} value={y} disabled={disabled} onCommit={(v) => setY(i, v)} />
              {!end && (
                <button type="button" className={btn} disabled={disabled} aria-label={`Remove ${name} point ${i + 1}`} onClick={() => remove(i)}>
                  Remove
                </button>
              )}
            </li>
          );
        })}
      </ul>
      <button type="button" className={btn} disabled={disabled || points.length >= MAX_POINTS} onClick={add}>
        Add point
      </button>
    </div>
  );
}
