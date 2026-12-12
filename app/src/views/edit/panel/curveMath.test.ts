// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { IDENTITY, insertPoint, MAX_POINTS, MIN_DX, movePoint, sampleCurve, type Point } from "./curveMath";

it("the identity samples to y = x and an S curve stays monotone and inside 0..1", () => {
  expect(sampleCurve(IDENTITY, 5)).toEqual([0, 0.25, 0.5, 0.75, 1]);
  const s = sampleCurve([[0, 0], [0.25, 0.15], [0.75, 0.85], [1, 1]], 64);
  s.slice(1).forEach((y, i) => expect(y).toBeGreaterThanOrEqual(s[i]));
  expect(Math.min(...s)).toBeGreaterThanOrEqual(0);
  expect(Math.max(...s)).toBeLessThanOrEqual(1);
});

it("a moved point keeps x order and the ends keep their x", () => {
  const p: Point[] = [[0, 0], [0.5, 0.5], [1, 1]];
  expect(movePoint(p, 1, 2, 0.7)).toEqual([[0, 0], [1 - MIN_DX, 0.7], [1, 1]]);
  expect(movePoint(p, 1, -1, 0.7)[1][0]).toBe(MIN_DX);
  expect(movePoint(p, 0, 0.3, 0.2)[0]).toEqual([0, 0.2]);
  expect(movePoint(p, 2, 0.3, 1.5)[2]).toEqual([1, 1]);
});

it("a point is added in x order, never past 16 or on top of another", () => {
  expect(insertPoint(IDENTITY, 0.25, 0.4)).toEqual({ points: [[0, 0], [0.25, 0.4], [1, 1]], i: 1 });
  expect(insertPoint(IDENTITY, 0, 0.4)).toBeNull();
  const full = Array.from({ length: MAX_POINTS }, (_, i): Point => [i / (MAX_POINTS - 1), 0]);
  expect(insertPoint(full, 0.51, 0)).toBeNull();
});
