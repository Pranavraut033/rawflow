// SPDX-License-Identifier: GPL-3.0-or-later
// Slider -> screen latency: the time from the slider's input event to the canvas being drawn.

export const WINDOW = 200;
export const LOG_EVERY = 50;

/** Nearest-rank percentile (p in 0..100) of the samples; 0 for none. */
export function percentile(samples: readonly number[], p: number): number {
  if (samples.length === 0) return 0;
  const sorted = [...samples].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1))];
}

export interface Summary {
  p50: number;
  p95: number;
  n: number;
  backend: string;
}

export class LatencyLog {
  private samples: number[] = [];
  private total = 0;
  private snapshot: Summary = { p50: 0, p95: 0, n: 0, backend: "unknown" };
  private listeners = new Set<() => void>();

  record(ms: number, backend: string) {
    this.samples.push(ms);
    if (this.samples.length > WINDOW) this.samples.shift();
    this.total++;
    this.snapshot = {
      p50: percentile(this.samples, 50),
      p95: percentile(this.samples, 95),
      n: this.samples.length,
      backend,
    };
    if (this.total % LOG_EVERY === 0 && perfEnabled()) console.info(formatSummary(this.snapshot));
    this.listeners.forEach((l) => l());
  }

  // Arrow properties: passed straight to `useSyncExternalStore`.
  getSnapshot = (): Summary => this.snapshot;
  subscribe = (l: () => void): (() => void) => {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  };
}

export function formatSummary(s: Summary): string {
  return `Slider → screen p50 ${s.p50.toFixed(0)} ms / p95 ${s.p95.toFixed(0)} ms (${s.n} samples, backend ${s.backend})`;
}

export const latency = new LatencyLog();

/** The readout and the console line show only with `?perf` in the URL or in a dev build. */
export const perfEnabled = (): boolean => import.meta.env.DEV || new URLSearchParams(location.search).has("perf");
