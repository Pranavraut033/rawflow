// SPDX-License-Identifier: GPL-3.0-or-later
// RGB and luma of the picture on screen (S03 §2 item 19), drawn as four lines.
import type { Histogram as Bins } from "../../bindings/Histogram";

const W = 256;
const H = 64;

function path(bins: number[], max: number): string {
  return bins.map((v, i) => `${i === 0 ? "M" : "L"}${i},${(H - (v / max) * H).toFixed(1)}`).join(" ");
}

export function Histogram({ bins }: { bins: Bins | null }) {
  const max = bins ? Math.max(1, ...bins.r, ...bins.g, ...bins.b, ...bins.luma) : 1;
  return (
    <svg
      role="img"
      aria-label={bins ? "Histogram of red, green, blue and luminance" : "Histogram, not drawn yet"}
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="none"
      className="h-16 w-full rounded border border-rf-line bg-rf-bg"
    >
      {bins && (
        <g fill="none" strokeWidth={1}>
          <path d={path(bins.r, max)} className="stroke-rf-danger" />
          <path d={path(bins.g, max)} className="stroke-rf-success" />
          <path d={path(bins.b, max)} className="stroke-rf-info" />
          <path d={path(bins.luma, max)} className="stroke-rf-text" />
        </g>
      )}
    </svg>
  );
}
