// SPDX-License-Identifier: GPL-3.0-or-later
// Key routing from keys.json (S10 §2.5). One keydown listener on window; the native menu's `menu` event
// runs the same handlers by action name. Views register handlers with `useAction`.
import { useEffect, useRef } from "react";
import { isModalOpen } from "./components/Dialog";
import { useApi } from "./ipc/client";
import data from "./keys.json";

export interface KeyRow {
  action: string;
  keys: string[];
  label: string;
  menu: string;
  accelerator: boolean;
}

export const KEY_ROWS: KeyRow[] = data.keys;

/** Not in keys.json: Esc is the platform's close key (see its `_note`). The shell registers this to go back. */
export const BACK = "nav.back";

interface Combo {
  cmd: boolean;
  shift: boolean;
  alt: boolean;
  key: string;
}

/** "Shift+Cmd+Z" -> modifiers and the key (one character: lower case; "Plus" is "+"). */
export function parseCombo(s: string): Combo {
  const parts = s.split("+");
  const raw = parts[parts.length - 1] ?? "";
  const mods = parts.slice(0, -1);
  const key = raw === "Plus" ? "+" : raw.length === 1 ? raw.toLowerCase() : raw;
  return { cmd: mods.includes("Cmd"), shift: mods.includes("Shift"), alt: mods.includes("Alt"), key };
}

// Ctrl keys (the Mac app's versions) are listed but not routed here: `parseCombo` would read Ctrl+1 as 1.
const COMBOS = KEY_ROWS.flatMap((row) =>
  row.keys.filter((k) => !k.startsWith("Ctrl+")).map((k) => ({ row, k, c: parseCombo(k) })),
);

/** macOS changes `key` while Alt is held, so letters and digits come from the physical key then. */
function eventKey(e: KeyboardEvent): string {
  if (e.altKey) {
    if (/^Key[A-Z]$/.test(e.code)) return e.code.slice(3).toLowerCase();
    if (/^Digit[0-9]$/.test(e.code)) return e.code.slice(5);
  }
  return e.key.length === 1 ? e.key.toLowerCase() : e.key;
}

/** The action and the keys.json key a keydown stands for, or null. */
export function matchKey(e: KeyboardEvent): { action: string; key: string } | null {
  if (e.ctrlKey) return null;
  const key = eventKey(e);
  for (const { row, k, c } of COMBOS) {
    if (c.key !== key || c.cmd !== e.metaKey || c.alt !== e.altKey) continue;
    // Shift is part of the key for symbols ("?", "+"): only letters, digits and named keys compare it.
    const symbol = c.key.length === 1 && !/[a-z0-9]/.test(c.key);
    if (!symbol && c.shift !== e.shiftKey) continue;
    return { action: row.action, key: k };
  }
  return null;
}

const NON_TEXT_INPUTS = ["range", "checkbox", "radio", "button", "submit", "reset", "file", "color", "image"];

/** Focus is where typing makes text (S10-A32): text inputs, textarea, select, contenteditable. */
export function isTextEntry(t: EventTarget | null): boolean {
  if (!(t instanceof HTMLElement)) return false;
  if (t.closest('[contenteditable=""], [contenteditable="true"]')) return true;
  if (t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement) return true;
  return t instanceof HTMLInputElement && !NON_TEXT_INPUTS.includes(t.type);
}

/** ⌘Z ⌘A ⌘C ⌘V ⌘X stay with a text field (⇧⌘Z too). */
function fieldOwns(e: KeyboardEvent): boolean {
  return e.metaKey && !e.altKey && ["z", "a", "c", "v", "x"].includes(e.key.toLowerCase());
}

export type ActionHandler = (key: string | null) => void;
interface Entry {
  call: ActionHandler;
}

/** Per action, in registration order; the newest enabled one runs (a view can take over an action). */
const registry = new Map<string, Entry[]>();

/** Runs the newest handler of `action`; true when there was one. `key` is the keys.json key, null from the menu. */
export function runAction(action: string, key: string | null): boolean {
  const top = registry.get(action)?.at(-1);
  top?.call(key);
  return top !== undefined;
}

/**
 * Registers `handler` for `action` while `enabled`. It sees the latest closure. With two enabled
 * handlers for one action only the most recently registered one runs.
 */
export function useAction(action: string, handler: ActionHandler, enabled = true): void {
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(() => {
    if (!enabled) return;
    const entry: Entry = { call: (k) => latest.current(k) };
    registry.set(action, [...(registry.get(action) ?? []), entry]);
    return () => {
      registry.set(action, (registry.get(action) ?? []).filter((x) => x !== entry));
    };
  }, [action, enabled]);
}

/** A press that reaches us by both paths (key and menu) runs once: the second arrival inside this window is dropped. */
const SAME_PRESS_MS = 100;

/** The one listener on window and the `menu` event. The shell calls it once. */
export function useKeyRouter(): void {
  const { events } = useApi();
  useEffect(() => {
    let last: { action: string; via: "key" | "menu"; at: number } | null = null;
    const fresh = (action: string, via: "key" | "menu") => {
      const now = Date.now();
      const dup = last !== null && last.action === action && last.via !== via && now - last.at < SAME_PRESS_MS;
      last = { action, via, at: now };
      return !dup;
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || isModalOpen()) return;
      const text = isTextEntry(e.target);
      if (text && fieldOwns(e)) return;
      if (text && !e.metaKey) return; // typing: bare keys are characters
      const hit = e.key === "Escape" && !e.metaKey && !e.altKey ? { action: BACK, key: "Escape" } : matchKey(e);
      if (!hit) return;
      const t = e.target;
      if (t instanceof HTMLInputElement && t.type === "range" && e.key.startsWith("Arrow") && !e.altKey) return; // the slider's own
      if (e.key === "Enter" && t instanceof HTMLElement && t.closest("button, a[href], summary, [role=button]")) return; // presses it
      if (!fresh(hit.action, "key")) return;
      if (runAction(hit.action, hit.key)) e.preventDefault();
    };
    window.addEventListener("keydown", onKeyDown);
    const off = events.on("menu", ({ action }) => {
      if (isModalOpen() || !fresh(action, "menu")) return;
      runAction(action, null);
    });
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      off();
    };
  }, [events]);
}
