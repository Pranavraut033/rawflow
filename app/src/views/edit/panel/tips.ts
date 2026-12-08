// SPDX-License-Identifier: GPL-3.0-or-later
// Tip triggers (S12 §2.1 item 4), in integer arithmetic, and the control each tip names.
import type { Histogram } from "../../../bindings/Histogram";
import type { GroupId } from "../../../controls";

export const TIP_IDS = ["tip.highlights_clipped", "tip.shadows_clipped", "tip.dark_photo", "tip.high_iso_noise"] as const;
export type TipId = (typeof TIP_IDS)[number];

/** The control a tip points at and its group (for "Show it"). */
export const TIP_CONTROL: Record<TipId, { control: string; group: GroupId }> = {
  "tip.highlights_clipped": { control: "basic.highlights", group: "light" },
  "tip.shadows_clipped": { control: "basic.shadows", group: "light" },
  "tip.dark_photo": { control: "basic.exposure_ev", group: "light" },
  "tip.high_iso_noise": { control: "detail.nr.luma", group: "detail" },
};

export const ISO_TIP_AT = 3200;
/** A tip counts toward the 3-per-run cap once it has been visible this long. */
export const TIP_VISIBLE_MS = 1000;
export const TIPS_PER_RUN = 3;

/** The histogram tips that trigger, in S12's order. Empty for an empty histogram. */
export function histogramTips(h: Histogram): TipId[] {
  const luma = h.luma;
  const n = luma.reduce((a, b) => a + b, 0);
  if (n <= 0) return [];
  const out: TipId[] = [];
  if (200 * (luma[255] ?? 0) > n) out.push("tip.highlights_clipped");
  if (200 * (luma[0] ?? 0) > n) out.push("tip.shadows_clipped");
  let below = 0;
  let median = luma.length - 1;
  for (const [b, count] of luma.entries()) {
    below += count;
    if (2 * below >= n) {
      median = b;
      break;
    }
  }
  if (median <= 50) out.push("tip.dark_photo");
  return out;
}

/** `tip.high_iso_noise`: ISO of 3200 or more and no luminance noise reduction. */
export const isoTrigger = (iso: number | null, nrLuma: number): boolean => iso !== null && iso >= ISO_TIP_AT && nrLuma === 0;
