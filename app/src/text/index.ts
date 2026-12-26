// SPDX-License-Identifier: GPL-3.0-or-later
// Typed access to the guidance text (S12 §2.1, §3.1) and its validator (S12 §3.1 validation row).

import data from "./en.json";
import { CONTROLS, type Control } from "../controls";

export type Entry = {
  label?: string;
  sentence?: string;
  example?: string;
  push?: unknown;
  with?: Record<string, unknown>;
  text?: string;
  what?: string;
  size?: string;
  speed?: string;
  best_for?: string;
  avoid_for?: string;
};

type TextFile = { text_v: number; lang: string; text: Record<string, Entry> };

const file = data as TextFile;

export function text(key: string): Entry | undefined {
  return Object.hasOwn(file.text, key) ? file.text[key] : undefined;
}

export function helpLine(key: string): string | undefined {
  const entry = text(key);
  if (entry?.label === undefined || entry.sentence === undefined || entry.example === undefined) {
    return undefined;
  }
  return `${entry.label}: ${entry.sentence} Example: ${entry.example}`;
}

const WB_PRESETS = ["as_shot", "daylight", "cloudy", "shade", "tungsten", "fluorescent", "flash"];
const HSL_TABS = ["basic.hsl.tab_hue", "basic.hsl.tab_saturation", "basic.hsl.tab_luminance"];
const TIPS = [
  "tip.highlights_clipped",
  "tip.shadows_clipped",
  "tip.dark_photo",
  "tip.high_iso_noise",
  "tip.dont_show_again",
  "tip.show_it",
];
// Controls of the Mac app's panel that this app's `CONTROLS` does not have yet.
const MAC_ONLY = ["normalize.subject_lift", "detail.nr.detail", "detail.dehaze"];
const HELP = ["help.no_change", "help.updating"];
const METHODS = ["standard", "fast", "detailed", "faithful"];
const UPSCALE_TEXT = [
  "upscale.honesty",
  "upscale.speed_unmeasured",
  "upscale.no_runtime",
  "upscale.download_prompt",
];
const SPLIT_TONE_RANGES: Record<string, [number, number]> = {
  shadow_hue: [0, 360],
  midtone_hue: [0, 360],
  highlight_hue: [0, 360],
  shadow_sat: [0, 100],
  midtone_sat: [0, 100],
  highlight_sat: [0, 100],
  balance: [-100, 100],
};

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function isNum(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

function inRange(v: unknown, lo: number, hi: number): boolean {
  return isNum(v) && v >= lo && v <= hi;
}

function nonEmpty(v: unknown): boolean {
  return typeof v === "string" && v.trim() !== "";
}

function known(key: string): boolean {
  return (
    CONTROLS.some((c) => c.id === key) ||
    HSL_TABS.includes(key) ||
    MAC_ONLY.includes(key) ||
    TIPS.includes(key) ||
    HELP.includes(key) ||
    UPSCALE_TEXT.includes(key) ||
    METHODS.some((m) => key === `upscale.${m}`) ||
    key.startsWith("auto.")
  );
}

function curveErrors(v: unknown): string | undefined {
  if (!Array.isArray(v) || v.length < 2 || v.length > 16) return "needs 2 to 16 points";
  let prevX = -Infinity;
  for (const [i, p] of v.entries()) {
    if (!Array.isArray(p) || p.length !== 2 || !inRange(p[0], 0, 1) || !inRange(p[1], 0, 1)) {
      return `point ${i} is not [x, y] in 0..1`;
    }
    const x = p[0] as number;
    if (i > 0 && x - prevX < 1 / 1024) return `x must increase by at least 1/1024 at point ${i}`;
    prevX = x;
  }
  const first = v[0] as [number, number];
  const last = v[v.length - 1] as [number, number];
  if (first[0] !== 0 || last[0] !== 1) return "first x must be 0 and last x must be 1";
  return undefined;
}

function cropErrors(v: unknown): string | undefined {
  if (!Array.isArray(v) || v.length !== 4 || !v.every((n) => inRange(n, 0, 1))) {
    return "needs [x, y, w, h] with each in 0..1";
  }
  const [x, y, w, h] = v as [number, number, number, number];
  if (w < 0.05 || h < 0.05) return "w and h must be at least 0.05";
  if (x + w > 1 || y + h > 1) return "x + w and y + h must be at most 1";
  return undefined;
}

// Returns why one push value is wrong for its control, or undefined when it is valid.
function valueError(c: Control, v: unknown): string | undefined {
  if (c.id === "basic.wb_preset") {
    return typeof v === "string" && WB_PRESETS.includes(v) ? undefined : "not a white balance preset";
  }
  if (c.range !== undefined) {
    const [lo, hi] = c.range;
    return inRange(v, lo, hi) ? undefined : `${String(v)} is outside ${lo}..${hi}`;
  }
  switch (c.kind) {
    case "curve":
      return curveErrors(v);
    case "hsl":
      return inRange(v, -100, 100) ? undefined : "must be a number in -100..100";
    case "split_tone":
      if (!isRecord(v)) return "must be an object";
      for (const [field, fv] of Object.entries(v)) {
        const r = SPLIT_TONE_RANGES[field];
        if (r === undefined) return `unknown field ${field}`;
        if (!inRange(fv, r[0], r[1])) return `${field} is outside ${r[0]}..${r[1]}`;
      }
      return undefined;
    case "wb_picker":
      return Array.isArray(v) && v.length === 2 && v.every((g) => inRange(g, 0.25, 4))
        ? undefined
        : "must be [r, b] with each in 0.25..4";
    case "crop":
      return cropErrors(v);
    case "rotate":
      return [0, 90, 180, 270].includes(v as number) ? undefined : "must be 0, 90, 180 or 270";
    default:
      return typeof v === "boolean" ? undefined : "must be a boolean";
  }
}

// Returns the errors of a text file, each naming its key (`key.field` where a field is wrong).
// Empty when the file is valid. Input is untrusted: it is checked, never assumed.
export function validate(input: unknown): string[] {
  if (!isRecord(input)) return ["file: not a JSON object"];
  const errors: string[] = [];
  if (input.text_v !== 1) errors.push("text_v: must be 1");
  const entries = input.text;
  if (!isRecord(entries)) return [...errors, "text: missing"];

  for (const key of Object.keys(entries)) {
    if (!known(key)) errors.push(`${key}: unknown key`);
  }

  for (const c of CONTROLS) {
    const entry = entries[c.id];
    if (!isRecord(entry)) {
      errors.push(`${c.id}: missing entry`);
      continue;
    }
    for (const field of ["label", "sentence", "example"]) {
      if (!nonEmpty(entry[field])) errors.push(`${c.id}.${field}: missing or empty`);
    }
    if (nonEmpty(entry.sentence) && String(entry.sentence).trim().split(/\s+/).length > 20) {
      errors.push(`${c.id}.sentence: more than 20 words`);
    }
    if (c.id === "auto") {
      if ("push" in entry) errors.push("auto.push: auto has no push");
      continue;
    }
    const push = entry.push;
    if (!Array.isArray(push) || push.length !== 2) {
      errors.push(`${c.id}.push: needs two values`);
      continue;
    }
    if (JSON.stringify(push[0]) === JSON.stringify(push[1])) {
      errors.push(`${c.id}.push: the two values are equal`);
    }
    for (const v of push) {
      const why = valueError(c, v);
      if (why !== undefined) errors.push(`${c.id}.push: ${why}`);
    }
  }

  for (const tab of HSL_TABS) {
    const entry = entries[tab];
    if (!isRecord(entry)) {
      errors.push(`${tab}: missing entry`);
      continue;
    }
    for (const field of ["label", "sentence", "example"]) {
      if (!nonEmpty(entry[field])) errors.push(`${tab}.${field}: missing or empty`);
    }
  }

  for (const key of [...TIPS, ...HELP, ...UPSCALE_TEXT]) {
    const entry = entries[key];
    if (!isRecord(entry) || !nonEmpty(entry.text)) errors.push(`${key}.text: missing or empty`);
  }

  for (const key of Object.keys(entries)) {
    const entry = entries[key];
    if (key.startsWith("auto.") && !(isRecord(entry) && nonEmpty(entry.text))) {
      errors.push(`${key}.text: missing or empty`);
    }
  }

  for (const method of METHODS) {
    const entry = entries[`upscale.${method}`];
    if (!isRecord(entry)) {
      errors.push(`upscale.${method}: missing entry`);
      continue;
    }
    for (const field of ["label", "what", "best_for", "avoid_for"]) {
      if (!nonEmpty(entry[field])) errors.push(`upscale.${method}.${field}: missing or empty`);
    }
    for (const field of ["size", "speed"]) {
      if (typeof entry[field] !== "string") errors.push(`upscale.${method}.${field}: missing`);
    }
  }

  return errors;
}
