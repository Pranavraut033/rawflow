// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import type { ErrorCode } from "../bindings/ErrorCode";
import { COMMAND_NAMES, ERROR_CODES, JOB_KINDS } from "../bindings/runtime";

type Equal<A, B> =
  (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2 ? true : false;

// Type level: the generated union and the runtime list are the same set (a difference fails `npm run typecheck`).
const sameSet: Equal<ErrorCode, (typeof ERROR_CODES)[number]> = true;

it("S09-A3 bindings: ErrorCode holds every §3.4 code", () => {
  expect(sameSet).toBe(true);
  // 82 codes: S01-S08 and S12 (§3.4), the version and library copy codes, the mask limit, the five model codes, the S09 shell codes, E_V1 and the three S13 trip codes (S13 §4).
  // cargo test checks the list against the spec text.
  expect(ERROR_CODES).toHaveLength(82);
  expect(new Set(ERROR_CODES).size).toBe(82);
  for (const code of ["E_DOC_RANGE", "E_PREVIEW_SESSION", "E_SYNC_BUSY", "E_UPSCALE_TOO_LARGE", "E_IPC_ARG", "E_V1", "E_TRIP_EXISTS", "E_TRIP_COLLISION", "E_TRIP_UNKNOWN"]) {
    expect(ERROR_CODES).toContain(code);
  }
  // the exact built set is checked against the registry by cargo test (S09-A1); here: no duplicates, and the
  // Phase 1 and Phase 3 kinds are present
  for (const kind of ["scan", "auto_batch", "migrate", "paste_batch"]) expect(JOB_KINDS).toContain(kind);
  expect(new Set(COMMAND_NAMES).size).toBe(COMMAND_NAMES.length);
});
