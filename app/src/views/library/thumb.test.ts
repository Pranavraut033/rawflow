// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import type { Item } from "../../bindings/Item";
import { itemStateList, itemStates, tileStates } from "./thumb";

const item = (over: Partial<Item> = {}): Item => ({
  key: { Hash: "h1" },
  path: "/p/a.arw",
  name: "a.arw",
  kind: "raw",
  captured_at: null,
  rating: 0,
  flag: "none",
  edited: false,
  export_state: "left",
  offline: false,
  ...over,
});

const split = (states: { kind: string; text: string }[]) => ({
  cull: states.filter((s) => s.kind === "cull").map((s) => s.text),
  pipeline: states.filter((s) => s.kind === "pipeline").map((s) => s.text),
});

it("states carry their slot: rating, flag and offline are cull state; edited and export are pipeline state", () => {
  expect(split(itemStateList(item({ rating: 4, flag: "pick", edited: true, export_state: "changed", offline: true })))).toEqual({
    cull: ["★ 4", "✓ Kept", "⚠ Offline"],
    pipeline: ["✎ Edited", "↻ Changed since export"],
  });
  expect(split(itemStateList(item({ flag: "reject", export_state: "exported" })))).toEqual({ cull: ["✗ Rejected"], pipeline: ["⇪ Exported"] });
  expect(itemStateList(item())).toEqual([]);
});

it("the tile adds cannot open and unreadable as cull state and working as pipeline state; itemStates keeps the texts", () => {
  expect(split(tileStates(item({ edited: true }), true, true, true))).toEqual({
    cull: ["⚠ Cannot open", "⚠ Unreadable"],
    pipeline: ["✎ Edited", "⟳ Working…"],
  });
  const it2 = item({ rating: 2, edited: true });
  expect(itemStates(it2)).toEqual(itemStateList(it2).map((s) => s.text));
});
