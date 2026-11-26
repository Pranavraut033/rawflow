// App state shared by the screens. ponytail: one module-level $state object, no store library.
import type { Photo, Shoot } from './core';

export const STEPS = ['Import', 'Cull', 'Back up', 'Edit', 'Export', 'Free SD card'] as const;
export type Step = (typeof STEPS)[number];

export const ui = $state({
  step: 'Import' as Step,
  shoot: null as Shoot | null,
  undo: [] as { label: string; restore: () => void }[],
  toast: '' as string,
});

/** Snapshot the given photos' fields, run a change, and push an Undo for it. */
export function change(label: string, photos: Photo[], fn: () => void) {
  const before = photos.map((p) => ({ p, snap: { ...$state.snapshot(p) } }));
  fn();
  ui.undo.push({ label, restore: () => before.forEach(({ p, snap }) => Object.assign(p, snap)) });
  ui.toast = label;
}

export function undo() {
  const u = ui.undo.pop();
  if (u) { u.restore(); ui.toast = `Undone: ${u.label}`; }
}
