// SPDX-License-Identifier: GPL-3.0-or-later
// S09-A3: no call of Tauri's `invoke` and no command-name string in src/ outside src/bindings/.
// The command names come from the generated src/bindings/runtime.ts, so the list cannot drift.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const src = new URL("../src", import.meta.url).pathname;
const names = [...readFileSync(join(src, "bindings/runtime.ts"), "utf8")
  .split("COMMAND_NAMES")[1]
  .split("] as const")[0]
  .matchAll(/"([a-z_]+)"/g)].map((m) => m[1]);
if (names.length === 0) {
  console.error("check-commands: no command names found in src/bindings/runtime.ts");
  process.exit(1);
}

function* files(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (p !== join(src, "bindings")) yield* files(p);
    } else if (/\.(ts|tsx|js|jsx|mjs|css|html)$/.test(e.name)) {
      yield p;
    }
  }
}

const bad = [];
for (const f of files(src)) {
  const text = readFileSync(f, "utf8");
  if (/\binvoke\b/.test(text)) bad.push(`${f}: mentions invoke`);
  for (const n of names) {
    if (new RegExp(`["'\`]${n}["'\`]`).test(text)) bad.push(`${f}: command name "${n}"`);
  }
}
if (bad.length > 0) {
  console.error(`check-commands: commands are called only through src/bindings/commands.ts:\n${bad.join("\n")}`);
  process.exit(1);
}
console.log(`check-commands: ok (${names.length} command names, no use outside src/bindings/)`);
