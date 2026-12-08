// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { KEY_ROWS, matchKey, parseCombo } from "./keys";

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);

it("S10-A37 the key table has no duplicate, no reserved key, a menu per row and accelerators only on ⌘ keys", () => {
  const all = KEY_ROWS.flatMap((r) => r.keys);
  expect(new Set(all).size).toBe(all.length);
  const reserved = ["Cmd+Q", "Cmd+W", "Cmd+H", "Cmd+M", "Cmd+Tab", "Cmd+Space"];
  expect(all.filter((k) => reserved.includes(k))).toEqual([]);
  for (const r of KEY_ROWS) {
    expect(r.menu, r.action).not.toBe("");
    const bare = r.keys.every((k) => !k.split("+").includes("Cmd"));
    if (bare) expect(r.accelerator, r.action).toBe(false);
    else expect(r.accelerator, r.action).toBe(true);
  }
});

it("parses combos and matches events", () => {
  expect(parseCombo("Shift+Cmd+Z")).toEqual({ cmd: true, shift: true, alt: false, key: "z" });
  expect(parseCombo("Cmd+Plus").key).toBe("+");
  expect(matchKey(key({ key: "g" }))?.action).toBe("view.library");
  expect(matchKey(key({ key: "G", shiftKey: true }))).toBeNull(); // shift is part of a letter key
  expect(matchKey(key({ key: "?", shiftKey: true }))?.action).toBe("help.shortcuts");
  expect(matchKey(key({ key: "z", metaKey: true, shiftKey: true }))?.action).toBe("edit.redo");
  expect(matchKey(key({ key: "+", metaKey: true, shiftKey: true }))?.action).toBe("view.zoom_in");
  expect(matchKey(key({ key: "ß", code: "KeyS", altKey: true, metaKey: true }))?.action).toBe("go.sync");
  expect(matchKey(key({ key: "3" }))).toEqual({ action: "photo.rate", key: "3" });
  expect(matchKey(key({ key: "g", ctrlKey: true }))).toBeNull();
});
