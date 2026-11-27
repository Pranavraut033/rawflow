// Applies design/themes.json tokens as --rf-* variables (design/HANDOVER.md). No hex values live in CSS.
import themes from '../../../design/themes.json';
import { invoke, isTauri } from '@tauri-apps/api/core';

export type Appearance = 'system' | 'light' | 'dark' | 'high-contrast';
type Mode = 'light' | 'dark' | 'high-contrast';
const KEY = 'rawflow.appearance';
const THEME = 'studio'; // ponytail: Studio only in the shell; the picker over all 12 themes comes later.

function mode(a: Appearance): Mode {
  if (a !== 'system') return a;
  if (matchMedia('(prefers-contrast: more)').matches) return 'high-contrast';
  if (matchMedia('(prefers-color-scheme: light)').matches) return 'light';
  return 'dark'; // themes.json default is studio/dark
}

export function applyTheme(a: Appearance) {
  const t = themes.themes.find((x) => x.id === THEME) ?? themes.themes[0];
  const m = mode(a);
  const el = document.documentElement;
  for (const [k, v] of Object.entries((t.variants as Record<Mode, Record<string, string>>)[m])) el.style.setProperty(`--rf-${k}`, v);
  el.style.setProperty('--rf-on-danger', '#ffffff');
  el.style.colorScheme = m === 'light' ? 'light' : 'dark';
  el.dataset.contrast = m === 'high-contrast' ? 'more' : 'normal';
}

export function savedAppearance(): Appearance {
  try { return (localStorage.getItem(KEY) as Appearance) || 'system'; } catch { return 'system'; }
}

export function setAppearance(a: Appearance) {
  try { localStorage.setItem(KEY, a); } catch { /* private mode: still applies for this run */ }
  applyTheme(a);
  checkMenu(a);
}

/** Ticks the matching View › Appearance item in the native menu. */
export function checkMenu(a: Appearance) {
  if (isTauri()) invoke('check_appearance', { id: a }).catch(() => {});
}

/** Re-apply when the OS switches light/dark or contrast while on "System". */
export function followSystem() {
  const re = () => savedAppearance() === 'system' && applyTheme('system');
  for (const q of ['(prefers-color-scheme: light)', '(prefers-contrast: more)']) matchMedia(q).addEventListener('change', re);
}
