// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it, vi } from "vitest";
import { LatencyLog, percentile } from "./latency";

it("percentile is nearest-rank", () => {
  const xs = Array.from({ length: 100 }, (_, i) => 100 - i); // unsorted on purpose
  expect(percentile(xs, 50)).toBe(50);
  expect(percentile(xs, 95)).toBe(95);
  expect(percentile(xs, 100)).toBe(100);
  expect(percentile([7], 95)).toBe(7);
  expect(percentile([], 50)).toBe(0);
});

it("keeps the last 200 samples and logs every 50th", () => {
  const info = vi.spyOn(console, "info").mockImplementation(() => {});
  const log = new LatencyLog();
  for (let i = 1; i <= 250; i++) log.record(i, "cpu");
  expect(log.getSnapshot().n).toBe(200);
  expect(log.getSnapshot().p50).toBe(150); // samples 51..250
  expect(info).toHaveBeenCalledTimes(5);
  info.mockRestore();
});
