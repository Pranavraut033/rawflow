// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { GAP, metrics } from "./virtual";


it("tiles stretch so the columns fill the row: no gap at the right edge at any size", () => {
  for (const size of [120, 160, 213, 300]) {
    const m = metrics(1000, size);
    expect(m.tile).toBeGreaterThanOrEqual(size);
    expect(m.cols * m.tile + (m.cols - 1) * GAP).toBeGreaterThan(1000 - m.cols);
    expect(m.cols * m.tile + (m.cols - 1) * GAP).toBeLessThanOrEqual(1000);
  }
});
