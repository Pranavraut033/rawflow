// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import type { Item } from "../bindings/Item";
import { enqueue, prunePending } from "./app";

const item = (key: Item["key"]): Item => ({
  key,
  path: "Pending" in key ? key.Pending : "/p/x.arw",
  name: "x.arw",
  kind: "raw",
  captured_at: null,
  rating: 0,
  flag: "none",
  edited: false,
  export_state: "left",
  offline: false,
});

it("learned hashes are kept only for photos still Pending in the list or with an action queued", () => {
  const hashes = new Map([
    ["/p/a.arw", "ha"],
    ["/p/b.arw", "hb"],
    ["/p/c.arw", "hc"],
  ]);
  prunePending(hashes, [item({ Pending: "/p/a.arw" }), item({ Hash: "hb" })], new Map([["/p/c.arw", 1]]));
  expect([...hashes.keys()]).toEqual(["/p/a.arw", "/p/c.arw"]);
});

it("a photo's action queue keeps its order and forgets the photo once the last action settles", async () => {
  const tails = new Map<string, Promise<boolean>>();
  const order: number[] = [];
  let open!: () => void;
  const a = enqueue(tails, "p", false, () => new Promise<boolean>((r) => (open = () => (order.push(1), r(false)))));
  const b = enqueue(tails, "p", false, async () => (order.push(2), true));
  expect(tails.size).toBe(1);
  await Promise.resolve();
  open();
  await expect(a).resolves.toBe(false);
  await expect(b).resolves.toBe(true);
  await Promise.resolve();
  expect(order).toEqual([1, 2]);
  expect(tails.size).toBe(0);
});
