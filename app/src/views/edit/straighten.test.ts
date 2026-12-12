// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { straightenPreview } from "./Canvas";

it("straighten preview: nothing when the frame on screen is at the angle asked for", () => {
  expect(straightenPreview(2, 2, { width: 300, height: 200 })).toBeUndefined();
  expect(straightenPreview(2, 0, null)).toBeUndefined();
});

it("straighten preview turns by minus the difference and zooms in as the angle grows", () => {
  const t = straightenPreview(3, 0, { width: 300, height: 200 }) ?? "";
  expect(t).toMatch(/^rotate\(-3deg\) scale\(/);
  expect(Number(/scale\(([\d.]+)\)/.exec(t)?.[1])).toBeGreaterThan(1);
  const back = straightenPreview(0, 3, { width: 300, height: 200 }) ?? "";
  expect(Number(/scale\(([\d.]+)\)/.exec(back)?.[1])).toBeLessThan(1);
});
