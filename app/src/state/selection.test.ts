// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import type { ItemKey } from "../bindings/ItemKey";
import { rangeKeys, swapKey, toggleKey } from "./selection";

const pending = (p: string): ItemKey => ({ Pending: p });
const hash = (h: string): ItemKey => ({ Hash: h });

it("S04-A12 A46 swapKey replaces Pending(p) by Hash(h), keeps Pending(q), and collapses two paths with one hash", () => {
  expect(swapKey([pending("/p")], "/p", "h")).toEqual([hash("h")]);
  expect(swapKey([pending("/p"), pending("/q")], "/p", "h")).toEqual([hash("h"), pending("/q")]);
  // p and q both hash to h: one key after both swaps, whichever order they arrive in
  const both = swapKey(swapKey([pending("/p"), pending("/q")], "/p", "h"), "/q", "h");
  expect(both).toEqual([hash("h")]);
  expect(swapKey(swapKey([pending("/q"), pending("/p")], "/p", "h"), "/q", "h")).toEqual([hash("h")]);
  // a second call, or a path that is not selected, changes nothing
  expect(swapKey([hash("h")], "/p", "h")).toEqual([hash("h")]);
  expect(swapKey([hash("x"), pending("/q")], "/p", "h")).toEqual([hash("x"), pending("/q")]);
});

it("S10-A49 range and toggle helpers: range in item order either way round, toggle adds then removes", () => {
  const items = ["a", "b", "c", "d"].map((n) => ({ key: hash(n) })) as Parameters<typeof rangeKeys>[0];
  expect(rangeKeys(items, 1, 3)).toEqual([hash("b"), hash("c"), hash("d")]);
  expect(rangeKeys(items, 2, 0)).toEqual([hash("a"), hash("b"), hash("c")]);
  expect(toggleKey([hash("a")], hash("b"))).toEqual([hash("a"), hash("b")]);
  expect(toggleKey([hash("a"), hash("b")], hash("a"))).toEqual([hash("b")]);
});
