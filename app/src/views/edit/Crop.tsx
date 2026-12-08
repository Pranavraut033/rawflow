// SPDX-License-Identifier: GPL-3.0-or-later
// The crop frame over the whole picture. Confirm is one commit, Cancel none (S05-A5). Every handle has a key
// equivalent: arrows move it, Shift makes the step larger (S10 §2.7.3).
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { btn, btnPrimary } from "../../components/ui";
import type { Rect } from "./session";

export const CROP_STEP = 0.01;
export const CROP_BIG = 0.05;
const MIN = 0.05;

type Handle = "move" | "left" | "right" | "top" | "bottom";

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));
const round = (n: number) => Math.round(n * 10000) / 10000;

/** The rectangle after moving `handle` by (dx, dy), as fractions of the picture; it stays inside and at least MIN wide. */
export function nudge([x, y, w, h]: Rect, handle: Handle, dx: number, dy: number): Rect {
  switch (handle) {
    case "move":
      return [round(clamp(x + dx, 0, 1 - w)), round(clamp(y + dy, 0, 1 - h)), w, h];
    case "left": {
      const nx = clamp(x + dx, 0, x + w - MIN);
      return [round(nx), y, round(w - (nx - x)), h];
    }
    case "right":
      return [x, y, round(clamp(w + dx, MIN, 1 - x)), h];
    case "top": {
      const ny = clamp(y + dy, 0, y + h - MIN);
      return [x, round(ny), w, round(h - (ny - y))];
    }
    case "bottom":
      return [x, y, w, round(clamp(h + dy, MIN, 1 - y))];
  }
}

const ARROWS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

const HANDLES: Array<{ id: Exclude<Handle, "move">; label: string; at: string }> = [
  { id: "left", label: "Crop left edge", at: "left-0 top-1/2 -translate-x-1/2 -translate-y-1/2" },
  { id: "right", label: "Crop right edge", at: "right-0 top-1/2 translate-x-1/2 -translate-y-1/2" },
  { id: "top", label: "Crop top edge", at: "left-1/2 top-0 -translate-x-1/2 -translate-y-1/2" },
  { id: "bottom", label: "Crop bottom edge", at: "bottom-0 left-1/2 -translate-x-1/2 translate-y-1/2" },
];

export function Crop({ initial, onConfirm, onCancel }: { initial?: Rect; onConfirm(rect: Rect | null): void; onCancel(): void }) {
  const [rect, setRect] = useState<Rect>(initial ?? [0, 0, 1, 1]);
  const box = useRef<HTMLDivElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; y: number; from: Rect } | null>(null);
  useEffect(() => box.current?.focus(), []);

  const key = (e: KeyboardEvent, handle: Handle) => {
    const a = ARROWS[e.key];
    if (!a) return;
    e.preventDefault(); // the photo does not change
    const step = e.shiftKey ? CROP_BIG : CROP_STEP;
    setRect((r) => nudge(r, handle, a[0] * step, a[1] * step));
  };

  const confirm = () => onConfirm(rect.every((v, i) => v === (i < 2 ? 0 : 1)) ? null : rect);

  const move = (e: PointerEvent) => {
    const r = root.current?.getBoundingClientRect();
    const d = drag.current;
    if (!r || !d || r.width <= 0 || r.height <= 0 || e.buttons !== 1) return;
    setRect(nudge(d.from, "move", (e.clientX - d.x) / r.width, (e.clientY - d.y) / r.height));
  };

  return (
    <div
      ref={root}
      className="absolute inset-0"
      onKeyDown={(e) => {
        if (e.key === "Escape") onCancel();
        else if (e.key === "Enter" && e.target === box.current) confirm();
      }}
    >
      <div
        ref={box}
        role="group"
        tabIndex={0}
        aria-label={`Crop area, ${Math.round(rect[2] * 100)} by ${Math.round(rect[3] * 100)} percent. Arrow keys move it, Shift for larger steps, Enter confirms, Esc cancels.`}
        className="absolute border-2 border-rf-accent bg-rf-accent/10"
        style={{ left: `${rect[0] * 100}%`, top: `${rect[1] * 100}%`, width: `${rect[2] * 100}%`, height: `${rect[3] * 100}%` }}
        onKeyDown={(e) => key(e, "move")}
        onPointerDown={(e) => {
          drag.current = { x: e.clientX, y: e.clientY, from: rect };
          e.currentTarget.setPointerCapture?.(e.pointerId);
        }}
        onPointerMove={move}
        onPointerUp={() => (drag.current = null)}
      >
        {HANDLES.map((h) => (
          <button
            key={h.id}
            type="button"
            aria-label={h.label}
            className={`absolute size-4 rounded-sm border border-rf-line bg-rf-text ${h.at}`}
            onKeyDown={(e) => {
              e.stopPropagation(); // not the box's own move
              key(e, h.id);
            }}
          />
        ))}
      </div>
      <div className="absolute bottom-2 left-1/2 flex -translate-x-1/2 gap-2">
        <button type="button" className={btnPrimary} onClick={confirm}>
          Confirm crop
        </button>
        <button type="button" className={btn} onClick={onCancel}>
          Cancel crop
        </button>
      </div>
    </div>
  );
}
