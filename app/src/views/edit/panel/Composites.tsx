// SPDX-License-Identifier: GPL-3.0-or-later
// The controls that are not a plain slider: switches, the white balance choice, the tone curve, HSL, colour grading,
// and the buttons that hand over to a tool or turn the photo.
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import type { EditDoc } from "../../../bindings/EditDoc";
import { runAction } from "../../../keys";
import { btn, chipBtn } from "../../../components/ui";
import { useEdit } from "../context";
import { useCommitFrom, useLatestEdit } from "./common";
import { getField, HUES, resetField, sameDoc, setField } from "./fields";
import { IDENTITY, insertPoint, MAX_POINTS, movePoint, sampleCurve, type Point } from "./curveMath";
import { NUDGE_QUIET_MS, Slider, type SliderSpec } from "./Slider";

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
  { id: "basic.split_tone.shadow_sat", usageId: "basic.split_tone", label: "Shadow strength", range: [0, 100], step: 1 },
  { id: "basic.split_tone.midtone_hue", usageId: "basic.split_tone", label: "Midtone hue", range: [0, 360], step: 1 },
  { id: "basic.split_tone.midtone_sat", usageId: "basic.split_tone", label: "Midtone strength", range: [0, 100], step: 1 },
  { id: "basic.split_tone.highlight_hue", usageId: "basic.split_tone", label: "Highlight hue", range: [0, 360], step: 1 },
  { id: "basic.split_tone.highlight_sat", usageId: "basic.split_tone", label: "Highlight strength", range: [0, 100], step: 1 },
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

const CHANNELS = [
  { ch: "luma", name: "Luma", stroke: "stroke-rf-text", fill: "fill-rf-text" },
  { ch: "r", name: "Red", stroke: "stroke-rf-danger", fill: "fill-rf-danger" },
  { ch: "g", name: "Green", stroke: "stroke-rf-success", fill: "fill-rf-success" },
  { ch: "b", name: "Blue", stroke: "stroke-rf-info", fill: "fill-rf-info" },
] as const;
type Channel = (typeof CHANNELS)[number]["ch"];

function readPoints(doc: EditDoc, ch: string): Point[] {
  const v = getField(doc, `curve.${ch}`);
  return Array.isArray(v) ? (v as Point[]) : IDENTITY;
}

/** A gesture on one point not yet committed: the document it started from and the points it has now. */
interface CurveGesture {
  base: EditDoc;
  start: Point[];
  points: Point[];
}

const S = 256; // the graph's viewBox side
const to255 = (v: number) => Math.round(v * 255);
/** Two presses on one point this close together remove it. */
const DOUBLE_PRESS_MS = 350;
/** The hit radius in viewBox units: 24px across at the panel's ~260px graph width. */
const HIT_R = 12;

/**
 * The drawn tone curve: drag a point, click the graph to add one, double-click or Delete to remove one.
 * A drag previews and commits once on release; arrow nudges on a focused point commit after S05's quiet time.
 */
export function Curve({ disabled }: { disabled: boolean }) {
  const { doc, histogram } = useEdit();
  const edit = useLatestEdit();
  const commitFrom = useCommitFrom();
  const [ch, setCh] = useState<Channel>("luma");
  const [live, setLive] = useState<Point[] | null>(null);
  const [active, setActive] = useState<number | null>(null);
  const g = useRef<CurveGesture | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const unreg = useRef<(() => void) | null>(null);
  const flushRef = useRef<() => void>(() => {});
  const svg = useRef<SVGSVGElement>(null);
  /** The point a pointer is dragging; set from pointerdown, so a blur the press causes does not end the drag. */
  const drag = useRef<number | null>(null);
  /** The last press on a point, for double-press removal (pointer capture retargets dblclick to the graph). */
  const lastDown = useRef<{ i: number; t: number } | null>(null);
  const meta = CHANNELS.find((c) => c.ch === ch) ?? CHANNELS[0];
  const points = live ?? readPoints(doc, ch);

  const docWith = (base: EditDoc, pts: Point[]) =>
    JSON.stringify(pts) === JSON.stringify(IDENTITY) ? resetField(base, `curve.${ch}`) : setField(base, `curve.${ch}`, pts);
  const commit = (base: EditDoc, pts: Point[]) => {
    const d = docWith(base, pts);
    if (sameDoc(d, base)) edit.current.preview(base);
    else commitFrom("curve", d);
  };

  const finish = () => {
    clearTimeout(timer.current);
    const cur = g.current;
    g.current = null;
    setLive(null);
    unreg.current?.();
    unreg.current = null;
    if (cur) commit(cur.base, cur.points);
  };
  flushRef.current = finish;
  useEffect(
    () => () => {
      flushRef.current();
    },
    [],
  );

  /** Start (or continue) a gesture and show `pts` live. */
  const show = (pts: Point[], base?: EditDoc) => {
    g.current ??= { base: base ?? edit.current.doc, start: points, points };
    g.current.points = pts;
    unreg.current ??= edit.current.onFlush(() => flushRef.current());
    setLive(pts);
    edit.current.preview(docWith(g.current.base, pts));
  };

  const at = (e: { clientX: number; clientY: number }): Point => {
    const r = svg.current?.getBoundingClientRect();
    if (!r || r.width === 0) return [0, 0];
    return [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height];
  };

  const remove = (i: number) => {
    if (i <= 0 || i >= points.length - 1) return;
    finish();
    setActive(null);
    commit(edit.current.doc, readPoints(edit.current.doc, ch).filter((_, j) => j !== i));
  };

  const add = () => {
    let at0 = 0; // the widest gap gets the new point, on the curve
    for (let i = 1; i < points.length - 1; i++) {
      if (points[i + 1][0] - points[i][0] > points[at0 + 1][0] - points[at0][0]) at0 = i;
    }
    const x = (points[at0][0] + points[at0 + 1][0]) / 2;
    const y = (points[at0][1] + points[at0 + 1][1]) / 2;
    const r = insertPoint(points, x, y);
    if (r) commit(edit.current.doc, r.points);
  };

  const onPointDown = (e: ReactPointerEvent, i: number) => {
    if (disabled || e.button !== 0) return;
    e.stopPropagation();
    const prev = lastDown.current;
    lastDown.current = { i, t: e.timeStamp };
    if (prev?.i === i && e.timeStamp - prev.t < DOUBLE_PRESS_MS) {
      lastDown.current = null;
      return remove(i);
    }
    svg.current?.setPointerCapture?.(e.pointerId);
    drag.current = i;
    setActive(i);
  };
  const onGraphDown = (e: ReactPointerEvent) => {
    if (disabled || e.button !== 0) return;
    const [x, y] = at(e);
    const r = insertPoint(points, x, y);
    if (!r) return;
    svg.current?.setPointerCapture?.(e.pointerId);
    drag.current = r.i;
    setActive(r.i);
    show(r.points);
  };
  const onMove = (e: ReactPointerEvent) => {
    const i = drag.current;
    if (i === null) return;
    const [x, y] = at(e);
    show(movePoint(g.current?.points ?? points, i, x, y));
  };
  const onUp = (e: ReactPointerEvent) => {
    if (svg.current?.hasPointerCapture?.(e.pointerId)) svg.current.releasePointerCapture(e.pointerId);
    const i = drag.current;
    drag.current = null;
    finish();
    // The dragged point keeps focus, so the readout stays and arrow keys carry on from it.
    if (i !== null) svg.current?.querySelectorAll<SVGGElement>('[role="slider"]')[i]?.focus();
  };

  const onPointKey = (e: KeyboardEvent, i: number) => {
    if (disabled) return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      return remove(i);
    }
    const step = (e.shiftKey ? 10 : 1) / 255;
    const dx = e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : 0;
    const dy = e.key === "ArrowUp" ? step : e.key === "ArrowDown" ? -step : 0;
    if (dx === 0 && dy === 0) return;
    e.preventDefault();
    const cur = g.current?.points ?? points;
    show(movePoint(cur, i, cur[i][0] + dx, cur[i][1] + dy));
    clearTimeout(timer.current);
    timer.current = setTimeout(finish, NUDGE_QUIET_MS);
  };

  const line = sampleCurve(points)
    .map((y, i, all) => `${((i / (all.length - 1)) * S).toFixed(1)},${((1 - Math.min(1, Math.max(0, y))) * S).toFixed(1)}`)
    .join(" ");
  const bins = histogram?.[ch];
  const peak = bins ? Math.max(1, ...bins) : 1;
  const hist = bins ? `M0,${S} ${bins.map((v, i) => `L${i},${S - (v / peak) * S * 0.9}`).join(" ")} L${S},${S} Z` : null;
  const shown = active !== null ? points[active] : null;

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-1">
        <div role="tablist" aria-label="Curve channel" className="flex gap-1">
          {CHANNELS.map((c) => (
            <button
              key={c.ch}
              type="button"
              role="tab"
              aria-selected={c.ch === ch}
              className={`${chipBtn} ${c.ch === ch ? "border-rf-accent text-rf-text" : ""}`}
              onClick={() => {
                finish();
                setActive(null);
                setCh(c.ch);
              }}
            >
              {c.name}
            </button>
          ))}
        </div>
        <button
          type="button"
          className={`${chipBtn} ml-auto`}
          disabled={disabled || readPoints(doc, ch) === IDENTITY}
          aria-label={`Reset ${meta.name} curve`}
          onClick={() => commit(edit.current.doc, IDENTITY)}
        >
          Reset
        </button>
      </div>
      <svg
        ref={svg}
        viewBox={`0 0 ${S} ${S}`}
        role="group"
        aria-label={`${meta.name} curve`}
        className={`aspect-square w-full touch-none select-none rounded-lg border border-rf-line bg-rf-bg ${disabled ? "opacity-50" : "cursor-crosshair"}`}
        onPointerDown={onGraphDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
      >
        {hist && <path d={hist} className={`${meta.fill} opacity-15`} />}
        <g className="stroke-rf-line" strokeWidth={1}>
          {[1, 2, 3].map((k) => (
            <g key={k}>
              <line x1={(k * S) / 4} y1={0} x2={(k * S) / 4} y2={S} />
              <line x1={0} y1={(k * S) / 4} x2={S} y2={(k * S) / 4} />
            </g>
          ))}
        </g>
        <line x1={0} y1={S} x2={S} y2={0} className="stroke-rf-muted" strokeWidth={1} strokeDasharray="4 4" opacity={0.5} />
        <polyline points={line} fill="none" className={meta.stroke} strokeWidth={2} />
        {points.map(([x, y], i) => (
          // A 24px hit area (HANDOVER) around a small visible dot; the group is the focusable slider.
          <g
            key={i}
            tabIndex={disabled ? -1 : 0}
            role="slider"
            aria-label={`${meta.name} point ${i + 1}`}
            aria-valuemin={0}
            aria-valuemax={255}
            aria-valuenow={to255(y)}
            aria-valuetext={`input ${to255(x)}, output ${to255(y)}`}
            className="group outline-none"
            style={{ cursor: disabled ? undefined : "grab" }}
            onPointerDown={(e) => onPointDown(e, i)}
            onFocus={() => !disabled && setActive(i)}
            onBlur={() => {
              if (drag.current !== null) return;
              finish();
              setActive(null);
            }}
            onKeyDown={(e) => onPointKey(e, i)}
          >
            <circle cx={x * S} cy={(1 - y) * S} r={HIT_R} fill="transparent" />
            <circle
              cx={x * S}
              cy={(1 - y) * S}
              r={active === i ? 7 : 5.5}
              pointerEvents="none"
              className={`${active === i ? "fill-rf-accent" : "fill-rf-bg"} stroke-rf-text group-focus-visible:stroke-rf-accent`}
              strokeWidth={2}
            />
          </g>
        ))}
      </svg>
      <div className="flex items-center justify-between text-rf-muted tabular-nums">
        <span aria-live="polite">{shown ? `Input ${to255(shown[0])} · Output ${to255(shown[1])}` : "Click to add a point, drag to shape"}</span>
        <button type="button" className={chipBtn} disabled={disabled || points.length >= MAX_POINTS} onClick={add}>
          Add point
        </button>
      </div>
    </div>
  );
}
