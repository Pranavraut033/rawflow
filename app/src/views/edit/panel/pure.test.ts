// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import type { EditDoc } from "../../../bindings/EditDoc";
import type { Histogram } from "../../../bindings/Histogram";
import { explainPlan, maxChannelDiff } from "./explain";
import { getField, resetField, setField, snap } from "./fields";
import { EMPTY_LAYOUT, frontIds, moreIds, parseLayout, pin, promote, toPromote, unpin } from "./layout";
import { histogramTips, isoTrigger } from "./tips";

const hist = (set: Record<number, number>, n = 20000): Histogram => {
  const luma = new Array<number>(256).fill(0);
  let used = 0;
  for (const [bin, c] of Object.entries(set)) {
    luma[Number(bin)] = c;
    used += c;
  }
  luma[128] += n - used; // the rest sits mid-grey
  return { r: [], g: [], b: [], luma };
};

it("fields: set, nested set, reset removes the key and empty containers", () => {
  const d0: EditDoc = { v: 2 };
  const d1 = setField(d0, "detail.sharpen.amount", 40);
  expect(d1.ops).toEqual([{ detail: { sharpen: { amount: 40 } } }]);
  expect(getField(d1, "detail.sharpen.amount")).toBe(40);
  const d2 = setField(d1, "basic.contrast", 25);
  expect(resetField(d2, "basic.contrast")).toEqual(d1);
  expect(resetField(d1, "detail.sharpen.amount")).toEqual({ v: 2 });
  expect(setField(d0, "strength", 0.5)).toEqual({ v: 2, strength: 0.5 });
  expect(snap(0.1 + 0.2, [-3, 3], 0.05)).toBe(0.3);
  expect(snap(9, [-3, 3], 0.05)).toBe(3);
});

it("S10-A43 front list: defaults in table order minus hidden, then pinned in order", () => {
  const l = pin({ ...EMPTY_LAYOUT }, "basic.tint");
  const p = promote(l, ["basic.whites"]);
  expect(frontIds("colour", p)).toEqual(["basic.temp", "basic.vibrance", "basic.tint"]);
  expect(frontIds("light", p)).toEqual(["auto", "basic.exposure_ev", "basic.contrast", "basic.highlights", "basic.shadows", "basic.whites"]);
  const un = unpin(p, "basic.contrast");
  expect(frontIds("light", un)).not.toContain("basic.contrast");
  expect(moreIds("light", un)[0]).toBe("basic.contrast");
  const back = pin(un, "basic.contrast"); // a re-pinned default goes back to its default slot
  expect(frontIds("light", back).slice(0, 5)).toEqual(["auto", "basic.exposure_ev", "basic.contrast", "basic.highlights", "basic.shadows"]);
  expect(back.hidden).not.toContain("basic.contrast");
});

it("S10-A25 promotion picks at most two, highest count first, ties by table order", () => {
  const l = EMPTY_LAYOUT;
  expect(toPromote(l, { "basic.blacks": 3, "basic.whites": 3, "detail.clarity": 3 })).toEqual(["basic.whites", "basic.blacks"]);
  expect(toPromote(l, { "basic.whites": 5, "detail.clarity": 4, "basic.blacks": 3 })).toEqual(["basic.whites", "detail.clarity"]);
  expect(toPromote(l, { "basic.whites": 2 })).toEqual([]);
  expect(toPromote({ ...l, hidden: ["basic.whites"] }, { "basic.whites": 9 })).toEqual([]);
});

it("S10-A44 unknown ids survive parse and pin", () => {
  const l = parseLayout({ pinned: ["zz.future"], hidden: [], promoted: [], reset_gen: 2 });
  expect(pin(l, "basic.tint").pinned).toEqual(["zz.future", "basic.tint"]);
  expect(frontIds("light", l)).not.toContain("zz.future");
  expect(parseLayout(null)).toEqual(EMPTY_LAYOUT);
});

it("S12-A4 the clipping triggers are 200 x bin > N", () => {
  expect(histogramTips(hist({ 255: 100 }))).toEqual([]);
  expect(histogramTips(hist({ 255: 101 }))).toEqual(["tip.highlights_clipped"]);
  expect(histogramTips(hist({ 0: 100 }))).toEqual([]);
  expect(histogramTips(hist({ 0: 101 }))).toEqual(["tip.shadows_clipped"]);
});

it("S12-A5 median bin 50 is dark, 51 is not", () => {
  const dark = (bin: number) => hist({ [bin]: 10001 }); // 10001 of 20000 is past the half
  expect(histogramTips(dark(50))).toEqual(["tip.dark_photo"]);
  expect(histogramTips(dark(51))).toEqual([]);
  expect(histogramTips({ r: [], g: [], b: [], luma: new Array<number>(256).fill(0) })).toEqual([]);
});

it("S12-A6 ISO 3200 with no luminance noise reduction", () => {
  expect(isoTrigger(3200, 0)).toBe(true);
  expect(isoTrigger(3199, 0)).toBe(false);
  expect(isoTrigger(3200, 10)).toBe(false);
  expect(isoTrigger(null, 0)).toBe(false);
});

it("explain plan: pushes, companion value, view, and the colour-channel difference", () => {
  const e = explainPlan("basic.exposure_ev", { v: 2 });
  expect(e?.view).toEqual({ fit: { w: 480, h: 320 } });
  expect(getField(e!.docs[0], "basic.exposure_ev")).toBe(-1.5);
  expect(getField(e!.docs[1], "basic.exposure_ev")).toBe(1.5);
  const r = explainPlan("detail.sharpen.radius", { v: 2 });
  expect(r?.view).toEqual({ crop1to1: { w: 240, h: 160 } });
  expect(getField(r!.docs[0], "detail.sharpen.amount")).toBe(80);
  expect(getField(r!.docs[1], "detail.sharpen.radius")).toBe(3);
  const kept = explainPlan("detail.sharpen.radius", setField({ v: 2 }, "detail.sharpen.amount", 20));
  expect(getField(kept!.docs[0], "detail.sharpen.amount")).toBe(20);
  expect(explainPlan("auto", { v: 2 })).toBeNull();
  const a = new Uint8ClampedArray([10, 10, 10, 255]);
  expect(maxChannelDiff(a, new Uint8ClampedArray([12, 8, 10, 0]))).toBe(2);
  expect(maxChannelDiff(a, new Uint8ClampedArray([13, 10, 10, 255]))).toBe(3);
});
