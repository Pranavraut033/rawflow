// SPDX-License-Identifier: GPL-3.0-or-later
import { defineConfig } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

export default defineConfig(
  { ignores: ["dist", "node_modules", "src-tauri", "src/bindings"] },
  tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}"],
    plugins: { "react-hooks": reactHooks },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "warn",
      // S09-A3: commands are called only through the generated wrappers in src/bindings/ (excluded above).
      // Command-name strings are checked by scripts/check-commands.mjs.
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@tauri-apps/api/core",
              importNames: ["invoke"],
              message: "Call commands through src/bindings/commands.ts (S09-A3).",
            },
          ],
        },
      ],
    },
  },
);
