// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { clampCenter, fitScale, outSize, panBy, viewTransform, zoomAt, type Out } from "./viewMath";

const O: Out = { w: 6000, h: 4000 };
const VW = 1600;
const VH = 1000;

it("zoom about a point keeps that picture point under the pointer", () => {
  const v = zoomAt({ zoom: 1, center: [0.5, 0.5] }, O, VW, VH, 2, 400, 200);
  expect(v.zoom).toBe(2);
  const before = 0.5 + 400 / (O.w * 1);
  const after = v.center[0] + 400 / (O.w * 2);
  expect(after).toBeCloseTo(before, 6);
});

it("zooming out to or past the fit scale returns to Fit", () => {
  const f = fitScale(O, VW, VH);
  expect(zoomAt({ zoom: f * 1.2, center: [0.5, 0.5] }, O, VW, VH, 0.5, 0, 0)).toEqual({ zoom: "fit", center: [0.5, 0.5] });
});

it("pan moves the centre and is clamped at the picture's edges; at Fit it does nothing", () => {
  const v = panBy({ zoom: 1, center: [0.5, 0.5] }, O, VW, VH, 600, 0);
  expect(v.center[0]).toBeCloseTo(0.6, 6);
  expect(panBy({ zoom: 1, center: [0.5, 0.5] }, O, VW, VH, 1e6, 1e6).center).toEqual(clampCenter([1, 1], O, 1, VW, VH));
  expect(panBy({ zoom: "fit", center: [0.5, 0.5] }, O, VW, VH, 600, 0).zoom).toBe("fit");
});

it("the CSS stand-in is nothing when the view on screen is the one asked for, and scales by the zoom ratio", () => {
  expect(viewTransform({ zoom: 1, center: [0.5, 0.5] }, { zoom: 1, center: [0.5, 0.5] }, O, VW, VH, 2)).toBeUndefined();
  expect(viewTransform({ zoom: 1, center: [0.5, 0.5] }, { zoom: 2, center: [0.5, 0.5] }, O, VW, VH, 2)).toBe("translate(0px, 0px) scale(2)");
});

it("output size follows orientation, a quarter turn and the crop", () => {
  const meta = { width: 6000, height: 4000, orientation: 6 } as Parameters<typeof outSize>[0];
  expect(outSize(meta, {})).toEqual({ w: 4000, h: 6000 });
  expect(outSize(meta, { rotate: 90, crop: [0, 0, 0.5, 0.5] })).toEqual({ w: 3000, h: 2000 });
});
