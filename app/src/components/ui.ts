// SPDX-License-Identifier: GPL-3.0-or-later
// Shared class strings (colours only via the rf-* tokens; 28 px controls, targets at least 24 px).
export const btn =
  "inline-flex min-h-7 min-w-7 items-center justify-center gap-1.5 rounded-lg border border-rf-line bg-rf-surface px-2.5 py-0.5 text-rf-text hover:bg-rf-line disabled:opacity-50";
export const btnPrimary =
  "inline-flex min-h-7 min-w-7 items-center justify-center gap-1.5 rounded-lg bg-rf-accent px-3 py-0.5 font-medium text-rf-on-accent disabled:opacity-50";
/** Icon-only button; pressed tools fill with the accent. */
export const iconBtn =
  "grid size-7 shrink-0 place-items-center rounded-md text-rf-muted hover:bg-rf-line hover:text-rf-text disabled:opacity-40 aria-pressed:bg-rf-accent aria-pressed:text-rf-on-accent";
/** Small text input or select. */
export const field = "h-7 rounded-md border border-rf-line bg-rf-bg px-2 text-rf-text";
/** Solid chip behind status text, never text straight on a photo (HANDOVER). */
export const chip = "rounded bg-rf-bg px-1 text-xs text-rf-text";
/** A floating card over the photo (tool flyouts, tips, the action bar). */
export const floating = "rounded-xl border border-rf-line bg-rf-surface shadow-lg";
/** The header of a fold-away group (`<details>`) in a side panel. */
export const SUMMARY =
  "flex cursor-default list-none items-center gap-1.5 px-2.5 py-2 text-[14px] font-semibold select-none [&::-webkit-details-marker]:hidden";
/** A full-width row in a side list (folders, smart lists); pressed = the current one. */
export const listRow =
  "flex min-h-7 w-full min-w-0 items-center gap-2 rounded-md px-2 text-left hover:bg-rf-line aria-pressed:bg-rf-accent aria-pressed:text-rf-on-accent";
/** A filter chip (a toggle button). */
export const chipBtn =
  "inline-flex h-6 shrink-0 items-center gap-1 whitespace-nowrap rounded-full border border-rf-line px-2.5 text-xs text-rf-text hover:bg-rf-line disabled:opacity-50 aria-pressed:border-rf-accent aria-pressed:bg-rf-accent aria-pressed:text-rf-on-accent";
/** A small heading over a group in a side panel. */
export const groupHead = "px-2 pt-2 pb-1 text-xs font-semibold text-rf-muted";
/** A rounded card in a side panel (the Auto card, look cards). */
export const card = "overflow-hidden rounded-xl border border-rf-line bg-rf-surface";
/** A section title in a side panel (Look, Fine-tune): 14 px, the Darkroom type step above the 12 px body. */
export const sectionHead = "text-[14px] font-semibold text-rf-text";
