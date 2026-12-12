// SPDX-License-Identifier: GPL-3.0-or-later
// The virtual grid (S10 §2.6): only the tiles on screen plus a 20-tile prefetch each way are mounted. One tab stop
// (the focused tile), arrow keys move focus, the focused tile is scrolled into view.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import type { Item } from "../../bindings/Item";
import { chip } from "../../components/ui";
import { useAction } from "../../keys";
import { useApp } from "../../state/app";
import { itemId } from "../../state/doc";
import { tileStates, useThumbnail } from "./thumb";
import { FALLBACK, GAP, metrics, scrollFor, windowOf } from "./virtual";

/** A status pill on the photo: solid, one line (HANDOVER: never text straight on a photo, never a broken word). */
const pill = `${chip} whitespace-nowrap shrink-0`;
/** A row of pills on the photo: one line only; what does not fit is cut off (the accessible name has it all). */
const pillRow = "absolute left-1 right-1 flex flex-nowrap gap-1 overflow-hidden";

interface TileProps {
  item: Item;
  pos: number;
  total: number;
  x: number;
  y: number;
  size: number;
  thumbH: number;
  /** The tile's height: a row less the gap, so anything taller is clipped, not laid over the next row. */
  rowH: number;
  tabStop: boolean;
  selected: boolean;
  working: boolean;
  dropped: boolean;
  onClick(e: MouseEvent): void;
  onOpen(): void;
  onFocus(): void;
  onMouseDown(): void;
}

function Tile({ item, pos, total, x, y, size, thumbH, rowH, tabStop, selected, working, dropped, onClick, onOpen, onFocus, onMouseDown }: TileProps) {
  // Only mounted tiles ask for a thumbnail (`eager`): the grid decides which tiles are due.
  const { thumbRev } = useApp();
  const rev = "Hash" in item.key ? (thumbRev[item.key.Hash] ?? 0) : 0;
  const { src, unreadable } = useThumbnail(item.key, true, item.edited, rev);
  const states = tileStates(item, unreadable, dropped, working);
  const pipeline = states.filter((t) => t.kind === "pipeline").map((t) => t.text);
  // "Cannot open" already sits in the middle of an empty picture; the corner repeats it only over a stale thumbnail.
  const cull = states.filter((t) => t.kind === "cull" && !(t.text === "⚠ Cannot open" && !src)).map((t) => t.text);
  return (
    <div
      role="option"
      data-id={itemId(item)}
      aria-selected={selected}
      aria-posinset={pos + 1}
      aria-setsize={total}
      aria-busy={working || undefined}
      aria-label={[item.name, ...states.map((t) => t.text)].join(", ")}
      tabIndex={tabStop ? 0 : -1}
      onClick={onClick}
      onDoubleClick={onOpen}
      onFocus={onFocus}
      onMouseDown={onMouseDown}
      style={{ position: "absolute", left: x, top: y, width: size, height: rowH }}
      className={`flex flex-col overflow-hidden rounded-lg bg-rf-surface ${selected ? "outline-2 outline-offset-1 outline-rf-accent" : ""}`}
    >
      <div style={{ height: thumbH }} className="relative flex items-center justify-center bg-rf-photo-surround">
        {src && <img src={src} alt="" className={`max-h-full max-w-full ${item.flag === "reject" ? "opacity-45" : ""}`} />}
        {unreadable && !src && <span className={pill}>⚠ Cannot open</span>}
        {/* Two fixed slots (HANDOVER): Selected and cull state along the top, pipeline state along the bottom. One line each. */}
        {(selected || cull.length > 0) && (
          <span aria-hidden data-slot="cull" className={`${pillRow} top-1`}>
            {selected && <span className={pill}>☑ Selected</span>}
            <span className="ml-auto flex flex-nowrap gap-1">
              {cull.map((t) => (
                <span key={t} className={pill}>
                  {t}
                </span>
              ))}
            </span>
          </span>
        )}
        {pipeline.length > 0 && (
          <span aria-hidden data-slot="pipeline" className={`${pillRow} bottom-1`}>
            {pipeline.map((t) => (
              <span key={t} className={pill}>
                {t}
              </span>
            ))}
          </span>
        )}
      </div>
      <span className="truncate px-1.5 py-0.5 text-xs text-rf-muted">{item.name}</span>
    </div>
  );
}

export function Grid({ size }: { size: number }) {
  const { items, cursorId, selectedId, isSelected, working, unreadable, select, selectOne, toggleSel, selectTo, extendBy, openEdit, setVisible } = useApp();
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState(FALLBACK);
  const [top, setTop] = useState(0);
  const m = metrics(box.width, size);
  const win = windowOf(items.length, m, top, box.height);
  const cur = items.findIndex((i) => itemId(i) === cursorId);
  const tabIdx = cur >= win.start && cur < win.end ? cur : win.start;

  // The viewport: measured where there is layout, the fixed fallback where there is none (jsdom).
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const measure = () => {
      // The scroller pads the grid by one GAP on every side, so the tiles never touch the rail or the edges.
      const next = el.clientWidth > 0 && el.clientHeight > 0 ? { width: el.clientWidth - 2 * GAP, height: el.clientHeight } : FALLBACK;
      setBox((b) => (b.width === next.width && b.height === next.height ? b : next));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // `hash_pending` hashes the tiles on screen first.
  useEffect(() => {
    setVisible(items.slice(win.start, win.end).flatMap((i) => (i.path === null ? [] : [i.path])));
  }, [items, win.start, win.end, setVisible]);
  useEffect(() => () => setVisible([]), [setVisible]);

  // Focus follows the cursor: scroll its row into view, then focus the tile once it is mounted. On entering the view
  // focus is taken even from a button (a11y: focus must not fall to the page); later only from the grid or the page.
  const want = useRef<string | null>(null);
  const first = useRef(true);
  const quiet = useRef(false);
  useEffect(() => {
    // A focused photo that is not shown (a filter hides it) falls back to the first one.
    let i = items.findIndex((x) => itemId(x) === cursorId);
    if (i < 0) i = 0;
    const id = items[i] ? itemId(items[i]) : null;
    if (id === null) return;
    want.current = id;
    const next = scrollFor(Math.floor(i / m.cols), m, top - GAP, box.height) + GAP; // in grid coordinates, past the padding
    if (next !== top && scroller.current) {
      scroller.current.scrollTop = next;
      setTop(next);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- when the cursor moves, not on every scroll
  }, [cursorId]);
  useEffect(() => {
    const id = want.current;
    if (id === null) return;
    const tile = Array.from(list.current?.children ?? []).find((c) => (c as HTMLElement).dataset.id === id) as HTMLElement | undefined;
    if (!tile) return; // not mounted yet: the scroll above renders it, and this runs again
    const active = document.activeElement;
    if (first.current || !active || active === document.body || list.current?.contains(active)) {
      quiet.current = true; // our own focus must not choose a photo (entering Library selects nothing)
      tile.focus({ preventScroll: true });
      quiet.current = false;
    }
    first.current = false;
    want.current = null;
  });

  function move(delta: number) {
    const to = Math.min(items.length - 1, Math.max(0, (cur < 0 ? 0 : cur) + delta));
    if (items[to]) select(itemId(items[to]));
  }
  useAction("photo.prev", () => move(-1));
  useAction("photo.next", () => move(1));
  useAction("select.extend", (k) => extendBy(k === "Shift+ArrowLeft" ? -1 : 1));

  // ↑ ↓ and Space are not in keys.json (the table has ← → only); the grid handles them itself.
  function onKeyDown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const delta = (e.key === "ArrowUp" ? -1 : 1) * m.cols;
      if (e.shiftKey) extendBy(delta);
      else move(delta);
    } else if (e.key === " ") {
      const id = (e.target as HTMLElement).closest<HTMLElement>("[data-id]")?.dataset.id;
      if (id === undefined) return;
      e.preventDefault();
      toggleSel(id); // the tile with focus; a first toggle also makes it the anchor
    }
  }

  const pointer = useRef(false);
  const click = (id: string, e: MouseEvent) => {
    pointer.current = false;
    if (e.metaKey || e.ctrlKey) toggleSel(id, true);
    else if (e.shiftKey && selectedId !== null) selectTo(id);
    else selectOne(id);
  };

  return (
    <div ref={scroller} onScroll={(e) => setTop(e.currentTarget.scrollTop)} className="min-h-0 flex-1 overflow-auto p-2">
      <div
        ref={list}
        role="listbox"
        aria-label="Photos"
        aria-multiselectable="true"
        onKeyDown={onKeyDown}
        className="relative"
        style={{ height: Math.ceil(items.length / m.cols) * m.rowH }}
      >
        {items.slice(win.start, win.end).map((item, k) => {
          const i = win.start + k;
          const id = itemId(item);
          return (
            <Tile
              key={id}
              item={item}
              pos={i}
              total={items.length}
              x={(i % m.cols) * (m.tile + GAP)}
              y={Math.floor(i / m.cols) * m.rowH}
              size={m.tile}
              thumbH={m.thumbH}
              rowH={m.rowH - GAP}
              tabStop={i === tabIdx}
              selected={isSelected(item)}
              working={working.has(id)}
              dropped={unreadable.has(id)}
              onClick={(e) => click(id, e)}
              onOpen={() => openEdit(id)}
              onMouseDown={() => (pointer.current = true)}
              onFocus={() => {
                if (pointer.current) pointer.current = false; // a click is about to choose; do not move the anchor first
                else if (!quiet.current && id !== cursorId) select(id);
              }}
            />
          );
        })}
      </div>
    </div>
  );
}
