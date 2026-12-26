// SPDX-License-Identifier: GPL-3.0-or-later
// The control table of S10 §2.2 as data, in table order. Slider ranges and defaults are S01 §3.2;
// steps are S10 §2.2 "Slider steps and reset". `default: null` means the field is absent (S01 §3.1).

export const GROUP_IDS = ["light", "colour", "detail", "effects", "geometry", "optics"] as const;

export type GroupId = (typeof GROUP_IDS)[number];

export type CompositeKind = "curve" | "hsl" | "split_tone" | "crop" | "rotate" | "wb_picker" | "auto";

export type Control = {
  id: string;
  label: string;
  group: GroupId | null;
  front: boolean;
  kind?: CompositeKind;
  range?: readonly [number, number];
  default?: number | boolean | string | null;
  step?: number;
};

export const CONTROLS: readonly Control[] = [
  { id: "auto", label: "Auto", group: "light", front: true, kind: "auto" },
  { id: "basic.exposure_ev", label: "Exposure", group: "light", front: true, range: [-3, 3], default: 0, step: 0.05 },
  { id: "basic.contrast", label: "Contrast", group: "light", front: true, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.highlights", label: "Highlights", group: "light", front: true, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.shadows", label: "Shadows", group: "light", front: true, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.whites", label: "Whites", group: "light", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.blacks", label: "Blacks", group: "light", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.skew", label: "Midtone balance", group: "light", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "curve", label: "Tone curve", group: "light", front: false, kind: "curve" },
  { id: "basic.temp", label: "Temperature", group: "colour", front: true, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.vibrance", label: "Vibrance", group: "colour", front: true, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.tint", label: "Tint", group: "colour", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.wb_preset", label: "White balance", group: "colour", front: false, default: "as_shot" },
  { id: "wb_picker", label: "White balance picker", group: "colour", front: false, kind: "wb_picker" },
  { id: "basic.saturation", label: "Saturation", group: "colour", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "basic.hsl", label: "HSL", group: "colour", front: false, kind: "hsl" },
  { id: "basic.split_tone", label: "Colour grading", group: "colour", front: false, kind: "split_tone" },
  { id: "basic.monochrome", label: "Black and white", group: "colour", front: false, default: false },
  { id: "detail.sharpen.amount", label: "Sharpening amount", group: "detail", front: false, range: [0, 100], default: 0, step: 1 },
  { id: "detail.sharpen.radius", label: "Sharpening radius", group: "detail", front: false, range: [0.5, 3], default: null, step: 0.1 },
  { id: "detail.sharpen.masking", label: "Sharpening masking", group: "detail", front: false, range: [0, 100], default: null, step: 1 },
  { id: "detail.nr.luma", label: "Noise reduction, luminance", group: "detail", front: false, range: [0, 100], default: 0, step: 1 },
  { id: "detail.nr.color", label: "Noise reduction, colour", group: "detail", front: false, range: [0, 100], default: 0, step: 1 },
  { id: "detail.clarity", label: "Clarity", group: "detail", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "effects.vignette", label: "Vignette", group: "effects", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "effects.grain.amount", label: "Grain amount", group: "effects", front: false, range: [0, 100], default: 0, step: 1 },
  { id: "effects.grain.size", label: "Grain size", group: "effects", front: false, range: [0.5, 4], default: null, step: 0.1 },
  { id: "effects.fade", label: "Fade", group: "effects", front: false, range: [0, 100], default: 0, step: 1 },
  { id: "geometry.crop", label: "Crop", group: "geometry", front: true, kind: "crop" },
  { id: "geometry.rotate", label: "Rotate", group: "geometry", front: true, kind: "rotate" },
  { id: "geometry.flip_h", label: "Flip horizontal", group: "geometry", front: false, default: false },
  { id: "geometry.flip_v", label: "Flip vertical", group: "geometry", front: false, default: false },
  { id: "geometry.straighten", label: "Straighten", group: "geometry", front: false, range: [-45, 45], default: 0, step: 0.1 },
  { id: "optics.distortion", label: "Distortion correction", group: "optics", front: false, default: true },
  { id: "optics.distortion_amount", label: "Manual distortion", group: "optics", front: false, range: [-100, 100], default: 0, step: 1 },
  { id: "strength", label: "Strength", group: null, front: false, range: [0, 1.5], default: 1, step: 0.01 },
];
