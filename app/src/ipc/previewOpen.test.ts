// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { createCommandsMock } from "./mock";
import { openLatest } from "./previewOpen";

it("keeps one open in flight, delivers only the latest and closes every other session once", async () => {
  let inFlight = 0;
  let peak = 0;
  let nextSession = 1;
  const closed: number[] = [];
  const t = createCommandsMock({
    previewOpen: async () => {
      peak = Math.max(peak, ++inFlight);
      await new Promise((r) => setTimeout(r, 5));
      inFlight--;
      return nextSession++;
    },
    previewClose: async ({ session }) => {
      closed.push(session);
      return null;
    },
  });
  const opened: [number, number][] = [];
  const errors: unknown[] = [];
  for (let i = 0; i < 20; i++) {
    openLatest(t.commands, "test", `/p/${i}.arw`, (s) => opened.push([i, s]), (e) => errors.push(e));
  }
  await new Promise((r) => setTimeout(r, 50));

  expect(peak).toBe(1);
  expect(errors).toEqual([]);
  expect(opened).toHaveLength(1);
  expect(opened[0]?.[0]).toBe(19);
  const opens = t.calls.filter((c) => c.name === "previewOpen");
  expect(opens.map((c) => c.args[0])).toEqual([
    { path: "/p/0.arw", wb: "as_shot" },
    { path: "/p/19.arw", wb: "as_shot" },
  ]);
  const others = [...Array(nextSession - 1).keys()].map((k) => k + 1).filter((s) => s !== opened[0]?.[1]);
  expect([...closed].sort((a, b) => a - b)).toEqual(others);
});
