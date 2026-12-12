// SPDX-License-Identifier: GPL-3.0-or-later
// Zoom and pan arithmetic for the photo (S03 `View`: zoom ratio 1.0 = 100 %, `center` 0..1 of the cropped output,
// viewport in device pixels). Pure functions; Canvas and the session use them for Figma-style wheel zoom, pan and
// the CSS stand-in shown until the next render arrives.
import type { Geometry } from "../../bindings/Geometry";
import type { Meta } from "../../bindings/Meta";

export const MIN_ZOOM = 0.05;
export const MAX_ZOOM = 8;

export type Zoom = "fit" | number;
export interface ViewPos {
  zoom: Zoom;
  center: [number, number];
}
/** Output size in pixels. */
export interface Out {
  w: number;
  h: number;
}

/** v1 straighten's inscribed-crop factor (core geometry.rs `Straighten::new`): output = source × k. */
export const inscribe = (deg: number, ratio: number) => {
  const r = (Math.abs(deg) * Math.PI) / 180;
  return 1 / (Math.cos(r) + Math.sin(r) * ratio);
};

/**
 * The cropped output's size from the file's size and the geometry, as the core chains it (orientation, rotate,
 * straighten, crop). ponytail: lens distortion and rounding are left out; a few pixels off only shifts the zoom
 * anchor by as much.
 */
export function outSize(meta: Meta | null, g: Geometry): Out | null {
  if (!meta || meta.width <= 0 || meta.height <= 0) return null;
  let [w, h] = meta.orientation >= 5 ? [meta.height, meta.width] : [meta.width, meta.height];
  if ((g.rotate ?? 0) % 180 !== 0) [w, h] = [h, w];
  if (Math.abs(g.straighten ?? 0) > 0.01) {
    const k = inscribe(g.straighten ?? 0, Math.max(w, h) / Math.min(w, h));
    [w, h] = [w * k, h * k];
  }
  if (g.crop) [w, h] = [w * g.crop[2], h * g.crop[3]];
  return { w, h };
}

export const fitScale = (o: Out, vw: number, vh: number) => Math.min(vw / o.w, vh / o.h);

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));

/** The centre the core will use: clamped so the visible rectangle stays inside the picture (S03 item 9). */
export function clampCenter(c: [number, number], o: Out, r: number, vw: number, vh: number): [number, number] {
  const axis = (x: number, size: number, v: number) => {
    const half = v / (2 * size * r);
    return half >= 0.5 ? 0.5 : clamp(x, half, 1 - half);
  };
  return [axis(c[0], o.w, vw), axis(c[1], o.h, vh)];
}

/** Ratio and clamped centre actually shown for a view. */
export function resolve(v: ViewPos, o: Out, vw: number, vh: number): { r: number; c: [number, number] } {
  if (v.zoom === "fit") return { r: fitScale(o, vw, vh), c: [0.5, 0.5] };
  return { r: v.zoom, c: clampCenter(v.center, o, v.zoom, vw, vh) };
}

/**
 * Zoom by `factor` keeping the picture point under (px, py) still; px, py in device pixels from the viewport's
 * centre. At or below the fit scale the view goes back to Fit.
 */
export function zoomAt(v: ViewPos, o: Out, vw: number, vh: number, factor: number, px: number, py: number): ViewPos {
  const { r, c } = resolve(v, o, vw, vh);
  const fit = fitScale(o, vw, vh);
  const r2 = clamp(r * factor, MIN_ZOOM, MAX_ZOOM);
  if (r2 <= fit * 1.001) return { zoom: "fit", center: [0.5, 0.5] };
  const u = c[0] + px / (o.w * r);
  const w = c[1] + py / (o.h * r);
  return { zoom: r2, center: clampCenter([u - px / (o.w * r2), w - py / (o.h * r2)], o, r2, vw, vh) };
}

/** Pan by (dx, dy) device pixels of screen movement (content follows the scroll direction, as Figma). */
export function panBy(v: ViewPos, o: Out, vw: number, vh: number, dx: number, dy: number): ViewPos {
  if (v.zoom === "fit") return v;
  const { r, c } = resolve(v, o, vw, vh);
  return { zoom: v.zoom, center: clampCenter([c[0] + dx / (o.w * r), c[1] + dy / (o.h * r)], o, r, vw, vh) };
}

/**
 * The CSS transform that makes the frame on screen (rendered for `drawn`) look like `want` until its render
 * arrives: scale about the frame's centre, then shift. `dpr` turns device pixels into CSS pixels.
 */
export function viewTransform(drawn: ViewPos, want: ViewPos, o: Out, vw: number, vh: number, dpr: number): string | undefined {
  const a = resolve(drawn, o, vw, vh);
  const b = resolve(want, o, vw, vh);
  const sc = b.r / a.r;
  const tx = ((a.c[0] - b.c[0]) * o.w * b.r) / dpr;
  const ty = ((a.c[1] - b.c[1]) * o.h * b.r) / dpr;
  if (Math.abs(sc - 1) < 1e-4 && Math.abs(tx) < 0.5 && Math.abs(ty) < 0.5) return undefined;
  return `translate(${tx}px, ${ty}px) scale(${sc})`;
}
