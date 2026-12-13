// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import type { Item } from "../../bindings/Item";
import { itemStateList, itemStates, limiter, tileStates } from "./thumb";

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

it("the thumbnail limiter runs at most 4 at once, starts the newest waiting one first and never starts a dropped one", async () => {
  const lim = limiter(4);
  const started: number[] = [];
  const finish: (() => void)[] = [];
  const jobs = [0, 1, 2, 3, 4, 5, 6].map((n) =>
    lim.run(() => {
      started.push(n);
      return new Promise<number>((r) => finish.push(() => r(n)));
    }),
  );
  expect(started).toEqual([0, 1, 2, 3]);
  jobs[6].drop(); // its tile unmounted before its turn
  finish[0]();
  await expect(jobs[0].done).resolves.toBe(0);
  await Promise.resolve();
  expect(started).toEqual([0, 1, 2, 3, 5]); // newest first, 6 dropped
  finish[1]();
  await jobs[1].done;
  await Promise.resolve();
  expect(started).toEqual([0, 1, 2, 3, 5, 4]);
});
