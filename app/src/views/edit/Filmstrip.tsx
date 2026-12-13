// SPDX-License-Identifier: GPL-3.0-or-later
// The bottom strip: one tab stop, ← → change the photo (Edit does that), click selects, ⇧-click a range, ⌘-click toggles.
import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type MouseEvent } from "react";
import type { Item } from "../../bindings/Item";
import { itemId } from "../../state/doc";
import { itemStates, useThumbnail } from "../Library";
import { FALLBACK, windowOf, type Metrics } from "../library/virtual";

interface ThumbProps {
  item: Item;
  pos: number;
  total: number;
  selected: boolean;
  active: boolean;
  tabStop: boolean;
  onClick(e: MouseEvent): void;
}

function Thumb({ item, pos, total, selected, active, tabStop, onClick }: ThumbProps) {
  const { src, ref } = useThumbnail(item.key);
  const states = itemStates(item);
  const label = [item.name, ...states].join(", ");
  return (
    <div
      ref={ref}
      role="option"
      data-index={pos}
      aria-posinset={pos + 1}
      aria-setsize={total}
      aria-selected={selected}
      aria-current={active ? "true" : undefined}
      aria-label={label}
      title={label}
      tabIndex={tabStop ? 0 : -1}
      onClick={onClick}
      style={{ position: "absolute", left: pos * STEP, top: 0 }}
      className={`flex h-full w-24 shrink-0 items-center justify-center overflow-hidden rounded-sm bg-rf-photo-surround ${
        active ? "outline-2 outline-offset-1 outline-rf-info" : selected ? "outline-1 outline-rf-info" : ""
      }`}
    >
      {src && <img src={src} alt="" className="max-h-full max-w-full" />}
      {states.length > 0 && <span className="absolute right-0.5 bottom-0.5 rounded-sm bg-rf-bg px-1 text-[10px] leading-4 text-rf-text">{states[0]}</span>}
    </div>
  );
}

/** Tile width (w-24) plus the gap (gap-1), px: the strip is one row of these. */
const STEP = 100;
/** The strip's own padding at each end (px-2), px. */
const PAD = 8;
const ROW: Metrics = { cols: 1, tile: 96, rowH: STEP, thumbH: 0 };

export interface FilmstripHandle {
  /** Focus photo `i`, scrolling it into view and mounting it first when it is outside the window. */
  focusAt(i: number): void;
}

/** Mounts only the photos in view plus S04's prefetch each way (S10 §2.6), and always the active one (the tab stop). */
export const Filmstrip = forwardRef<
  FilmstripHandle,
  { items: Item[]; activeId: string | null; selected: Set<string>; onPick(id: string, e: MouseEvent): void }
>(function Filmstrip({ items, activeId, selected, onPick }, ref) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(FALLBACK.width);
  const [left, setLeft] = useState(0);
  const want = useRef<number | null>(null);
  const cur = items.findIndex((i) => itemId(i) === activeId);
  const win = windowOf(items.length, ROW, left - PAD, width);
  const shown = [...Array(win.end - win.start).keys()].map((k) => win.start + k);
  if (cur >= 0 && (cur < win.start || cur >= win.end)) shown.push(cur);

  // The viewport: measured where there is layout, the fixed fallback where there is none (jsdom).
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth > 0 ? el.clientWidth : FALLBACK.width);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const tile = (i: number) => box.current?.querySelector<HTMLElement>(`[data-index="${i}"]`) ?? null;
  useImperativeHandle(ref, () => ({
    focusAt(i) {
      const el = box.current;
      if (!el || i < 0 || i >= items.length) return;
      // The tile with the strip's padding either side spans [x0, x1) in scroll coordinates: bring all of it into view.
      const view = el.clientWidth > 0 ? el.clientWidth : width;
      const x0 = i * STEP;
      const x1 = x0 + ROW.tile + 2 * PAD;
      const next = x0 < el.scrollLeft ? x0 : x1 > el.scrollLeft + view ? x1 - view : el.scrollLeft;
      if (next !== el.scrollLeft) {
        el.scrollLeft = next;
        setLeft(next);
      }
      const t = tile(i);
      if (t) t.focus({ preventScroll: true });
      else want.current = i; // mounted by the render the scroll above causes
    },
  }));
  useEffect(() => {
    if (want.current === null) return;
    const t = tile(want.current);
    if (!t) return;
    want.current = null;
    t.focus({ preventScroll: true });
  });

  return (
    <div
      ref={box}
      role="listbox"
      aria-label="Filmstrip"
      aria-orientation="horizontal"
      aria-multiselectable="true"
      onScroll={(e) => setLeft(e.currentTarget.scrollLeft)}
      className="h-[84px] overflow-x-auto border-t border-rf-line bg-rf-surface px-2 py-1.5"
    >
      <div className="relative h-full" style={{ width: Math.max(0, items.length * STEP - (STEP - ROW.tile)) }}>
        {shown.map((i) => {
          const item = items[i];
          const id = itemId(item);
          return (
            <Thumb
              key={id}
              item={item}
              pos={i}
              total={items.length}
              selected={selected.has(id)}
              active={id === activeId}
              tabStop={cur < 0 ? i === win.start : i === cur}
              onClick={(e) => onPick(id, e)}
            />
          );
        })}
      </div>
    </div>
  );
});
