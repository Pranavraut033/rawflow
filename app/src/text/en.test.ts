// SPDX-License-Identifier: GPL-3.0-or-later
import { describe, expect, it } from "vitest";
import en from "./en.json";
import { validate } from "./index";
import { CONTROLS } from "../controls";

type Doc = { text_v: unknown; text: Record<string, Record<string, unknown>> };

// A deep copy of the shipped file, so each test mutates only its own copy.
function copy(): Doc {
  return JSON.parse(JSON.stringify(en)) as Doc;
}

describe("guidance text file (S12 §5)", () => {
  it("S12-A1 the shipped file has no validation errors", () => {
    expect(validate(en)).toEqual([]);
  });

  it("S12-A1 removing basic.shadows.example fails naming the key", () => {
    const c = copy();
    delete c.text["basic.shadows"].example;
    expect(validate(c)).toEqual(["basic.shadows.example: missing or empty"]);
  });

  it("S12-A1 removing a control entry fails naming its id", () => {
    const c = copy();
    delete c.text["basic.contrast"];
    expect(validate(c)).toEqual(["basic.contrast: missing entry"]);
  });

  it("S12-A1 a push on auto fails", () => {
    const c = copy();
    c.text["auto"].push = [1, 2];
    expect(validate(c)).toEqual(["auto.push: auto has no push"]);
  });

  it("S12-A2 a sentence of 21 words fails naming the key", () => {
    const c = copy();
    c.text["basic.exposure_ev"].sentence = Array(21).fill("word").join(" ");
    expect(validate(c)).toEqual(["basic.exposure_ev.sentence: more than 20 words"]);
  });

  it("S12-A2 exposure push [-4, 4] fails and the shipped [-1.5, 1.5] passes", () => {
    const c = copy();
    c.text["basic.exposure_ev"].push = [-4, 4];
    expect(validate(c)).toEqual([
      "basic.exposure_ev.push: -4 is outside -3..3",
      "basic.exposure_ev.push: 4 is outside -3..3",
    ]);
    expect(en.text["basic.exposure_ev"].push).toEqual([-1.5, 1.5]);
  });

  it("S12-A2 strength push [0.25, 1.6] fails", () => {
    const c = copy();
    c.text["strength"].push = [0.25, 1.6];
    expect(validate(c)).toEqual(["strength.push: 1.6 is outside 0..1.5"]);
  });

  it("S12-A2 text_v must be 1", () => {
    const c = copy();
    c.text_v = 2;
    expect(validate(c)).toEqual(["text_v: must be 1"]);
  });

  it("S12-A3 removing the Luminance HSL tab fails naming it", () => {
    const c = copy();
    delete c.text["basic.hsl.tab_luminance"];
    expect(validate(c)).toEqual(["basic.hsl.tab_luminance: missing entry"]);
  });

  it("S12-A3 curve, basic.hsl and basic.split_tone each have exactly one control entry", () => {
    for (const id of ["curve", "basic.hsl", "basic.split_tone"]) {
      expect(CONTROLS.filter((control) => control.id === id)).toHaveLength(1);
      expect(Object.hasOwn(en.text, id)).toBe(true);
    }
  });

  it("S12-A3 an empty upscale.fast.size passes", () => {
    const c = copy();
    c.text["upscale.fast"].size = "";
    expect(validate(c)).toEqual([]);
  });

  it("S12-A3 an empty upscale.fast.what fails", () => {
    const c = copy();
    c.text["upscale.fast"].what = "";
    expect(validate(c)).toEqual(["upscale.fast.what: missing or empty"]);
  });
});
