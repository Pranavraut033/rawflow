// SPDX-License-Identifier: GPL-3.0-or-later
// Shared by the Presets view, its dialogs and the Edit presets panel: category names, the S06 §4 texts, file pickers.
import { open, save } from "@tauri-apps/plugin-dialog";
import type { PresetEntry } from "../../bindings/PresetEntry";
import { errorCode, errorText } from "../../ipc/client";

/** The 11 categories of S06 §3.1 with the display names of docs/v2/preset-catalogue.md. */
export const CATEGORIES: [string, string][] = [
  ["film-colour", "Film colour"],
  ["black-and-white", "Black & white"],
  ["portrait", "Portrait"],
  ["landscape", "Landscape"],
  ["cinematic", "Cinematic"],
  ["vintage", "Vintage"],
  ["travel-street", "Travel / street"],
  ["food-lifestyle", "Food / lifestyle"],
  ["night", "Night"],
  ["warm-cool", "Warm / cool"],
  ["utility", "Utility"],
];

/** The display name of a category id; a preset with no known category is in Utility (S06 §3.1). */
export function categoryName(id: string): string {
  return CATEGORIES.find(([k]) => k === id)?.[1] ?? (id === "" ? "Utility" : id);
}

/** The id without its version: what the synced favourite and hidden lists hold. */
export const bareId = (id: string): string => id.split("@")[0] ?? id;

/** S06 §4: the sentence for each code the Presets dialogs can show. Other codes show the command's own message. */
const TEXTS: Record<string, string> = {
  E_PRESET_NEWER: "This preset was made by a newer rawflow. Update rawflow to use it.",
  E_PRESET_BUILTIN: "Built-in presets cannot be changed or deleted. You can hide this one.",
  E_PRESET_UNKNOWN: "No such preset.",
  E_SHARE_CORRUPT: "This code is damaged or is not a rawflow preset code. Copy it again in full.",
  E_SHARE_NEWER: "This code was made by a newer rawflow. Update rawflow to import it.",
  E_SHARE_TOO_LARGE: "This preset or code is too large to share or import.",
  E_SHARE_QR_TOO_LONG: "This preset is too detailed for a QR code. Share the code or the file.",
  E_SHARE_LUT: "Share this preset as a file.",
  E_SHARE_ARCHIVE: "This file is not a valid preset file. It was not opened.",
  E_QR_NOT_FOUND: "No QR code was found in this image.",
};

export const LUT_TEXT = TEXTS.E_SHARE_LUT;

export function presetErrorText(e: unknown): string {
  const code = errorCode(e);
  const why = whyOf(e);
  if (code === "E_PRESET_IO" && why === "exists") return "A file with this name already exists.";
  if (code === "E_PRESET_IO" && why === "protected") return "This file cannot be replaced.";
  return (code !== null ? TEXTS[code] : undefined) ?? errorText(e);
}

/** `E_PRESET_IO` carries `why` in its detail: "exists" or "protected" (S06 §4). */
export function whyOf(e: unknown): string | null {
  const d = typeof e === "object" && e !== null && "detail" in e ? e.detail : null;
  return typeof d === "object" && d !== null && !Array.isArray(d) && "why" in d && typeof d.why === "string" ? d.why : null;
}

/** What a "Presets with problems" row says (S06 §4). The row's own id stands in for the file. */
export function problemText(e: PresetEntry): string {
  if (typeof e.state === "string") return "";
  const code = e.state.Problem;
  if (code === "E_PRESET_RESERVED_ID") return `The id ${bareId(e.id)} belongs to a built-in preset, so this file was not loaded.`;
  if (code === "E_PRESET_INVALID") return `Not a valid preset: ${e.id}.`;
  return TEXTS[code] ?? `This preset could not be loaded (${code}).`;
}

export const isProblem = (e: PresetEntry): boolean => typeof e.state !== "string";

/** A short file name for a preset: letters and digits, dashes between. */
export function fileStem(name: string): string {
  return name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "preset";
}

/** File chooser for an import; null when the user cancels. */
export async function pickPresetFile(): Promise<string | null> {
  const r = await open({
    multiple: false,
    filters: [{ name: "Preset or QR image", extensions: ["rawflowpreset", "json", "png", "jpg", "jpeg"] }],
  });
  return typeof r === "string" ? r : null;
}

/** Save chooser for an export; null when the user cancels. */
export async function pickSavePath(defaultPath: string, name: string, extension: string): Promise<string | null> {
  return (await save({ defaultPath, filters: [{ name, extensions: [extension] }] })) ?? null;
}
