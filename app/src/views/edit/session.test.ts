// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { sized } from "./session";

it("hover frames reuse one scratch canvas, resized only when the frame size changes", () => {
  const ref: { current: HTMLCanvasElement | null } = { current: null };
  const a = sized(ref, 320, 213);
  expect([a.width, a.height]).toEqual([320, 213]);
  expect(sized(ref, 320, 213)).toBe(a);
  const b = sized(ref, 213, 320);
  expect(b).toBe(a);
  expect([b.width, b.height]).toEqual([213, 320]);
});
