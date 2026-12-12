// SPDX-License-Identifier: GPL-3.0-or-later
// The tone curve's point rules (S01 §3.2) and its drawn line: the same monotone cubic (Fritsch–Carlson) as the
// core's `curve_table` in render.rs, so the line on screen is the curve the render applies.

export type Point = [number, number];
export const IDENTITY: Point[] = [
  [0, 0],
  [1, 1],
];
/** S01 §3.2: x increases by at least this per point; at most 16 points. */
export const MIN_DX = 1 / 1024;
export const MAX_POINTS = 16;

const r4 = (v: number) => Number(Math.min(1, Math.max(0, v)).toFixed(4));

/** `points` with point `i` moved toward (x, y): y in 0..1, x kept between its neighbours; the ends keep their x. */
export function movePoint(points: Point[], i: number, x: number, y: number): Point[] {
  const last = points.length - 1;
  let nx = points[i][0];
  if (i > 0 && i < last) {
    const lo = points[i - 1][0] + MIN_DX;
    const hi = points[i + 1][0] - MIN_DX;
    nx = Math.min(hi, Math.max(lo, r4(x)));
  }
  return points.map((p, j): Point => (j === i ? [nx, r4(y)] : p));
}

/** `points` with a point added at (x, y), and its index; null when full or too close to a neighbour. */
export function insertPoint(points: Point[], x: number, y: number): { points: Point[]; i: number } | null {
  if (points.length >= MAX_POINTS) return null;
  const nx = r4(x);
  const i = points.findIndex((p) => p[0] > nx);
  if (i <= 0 || nx - points[i - 1][0] < MIN_DX || points[i][0] - nx < MIN_DX) return null;
  return { points: [...points.slice(0, i), [nx, r4(y)], ...points.slice(i)], i };
}

/** The curve sampled at `n` evenly spaced x in 0..1 (the core's algorithm; identity on bad input). */
export function sampleCurve(points: Point[], n = 128): number[] {
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  const k = xs.length;
  const grid = Array.from({ length: n }, (_, i) => i / (n - 1));
  if (k < 2 || xs.some((x, i) => i > 0 && !(x > xs[i - 1]))) return grid;
  const d = xs.slice(1).map((x, i) => (ys[i + 1] - ys[i]) / (x - xs[i]));
  const m = xs.map((_, i) => (i === 0 ? d[0] : i === k - 1 ? d[k - 2] : d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) / 2));
  for (let i = 0; i < k - 1; i++) {
    if (d[i] === 0) {
      m[i] = 0;
      m[i + 1] = 0;
      continue;
    }
    const a = m[i] / d[i];
    const b = m[i + 1] / d[i];
    if (a * a + b * b > 9) {
      const tau = 3 / Math.hypot(a, b);
      m[i] = tau * a * d[i];
      m[i + 1] = tau * b * d[i];
    }
  }
  let seg = 0;
  return grid.map((x) => {
    while (seg + 2 < k && x > xs[seg + 1]) seg++;
    const h = xs[seg + 1] - xs[seg];
    const t = (x - xs[seg]) / h;
    const t2 = t * t;
    const t3 = t2 * t;
    return (2 * t3 - 3 * t2 + 1) * ys[seg] + (t3 - 2 * t2 + t) * h * m[seg] + (-2 * t3 + 3 * t2) * ys[seg + 1] + (t3 - t2) * h * m[seg + 1];
  });
}
