// SPDX-License-Identifier: GPL-3.0-or-later
// The arithmetic of the virtual grid (S10 §2.6): which tiles are mounted. No layout is read from the DOM here.

/** Space between tiles, px. */
export const GAP = 8;
/** S04 item 13b: tiles mounted before and after what is on screen. */
export const PREFETCH = 20;
/** Room for the one-line name under the picture (state pills sit on the photo), px. */
export const LABEL_H = 22;
/** The viewport used where there is no layout (jsdom), so tests count the same tiles every run. */
export const FALLBACK = { width: 1000, height: 600 };

export interface Metrics {
  cols: number;
  /** Tile width: `size` stretched so the columns fill the row (no gap at the right edge). */
  tile: number;
  rowH: number;
  /** Height of the picture area of a tile. */
  thumbH: number;
}

/** Columns, tile width and row height for tiles at least `size` px wide in a container `width` px wide. */
export function metrics(width: number, size: number): Metrics {
  const cols = Math.max(1, Math.floor((width + GAP) / (size + GAP)));
  const tile = Math.max(size, Math.floor((width + GAP) / cols - GAP));
  const thumbH = Math.round((tile * 2) / 3);
  return { cols, tile, rowH: thumbH + LABEL_H + GAP, thumbH };
}

/** The mounted range `[start, end)` and how many tiles are really on screen. */
export function windowOf(n: number, m: Metrics, top: number, height: number) {
  const first = Math.max(0, Math.floor(top / m.rowH));
  const last = Math.max(first, Math.ceil((top + height) / m.rowH) - 1);
  const from = Math.min(n, first * m.cols);
  const to = Math.min(n, (last + 1) * m.cols);
  return { start: Math.max(0, from - PREFETCH), end: Math.min(n, to + PREFETCH), visible: to - from };
}

/** The scroll position that brings row `row` fully into a viewport `height` high, from `top`. */
export function scrollFor(row: number, m: Metrics, top: number, height: number): number {
  const y0 = row * m.rowH;
  if (y0 < top) return y0;
  const y1 = y0 + m.rowH - GAP;
  return y1 > top + height ? y1 - height : top;
}

/** The tile width the size slider starts at, px. */
export const DEFAULT_SIZE = 160;
