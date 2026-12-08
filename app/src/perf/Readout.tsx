// SPDX-License-Identifier: GPL-3.0-or-later
import { useSyncExternalStore } from "react";
import { formatSummary, latency, perfEnabled } from "./latency";

export function LatencyReadout() {
  const s = useSyncExternalStore(latency.subscribe, latency.getSnapshot);
  return perfEnabled() && s.n > 0 ? <span>{formatSummary(s)}</span> : null;
}
