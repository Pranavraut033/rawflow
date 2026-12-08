// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { parseFrame } from "./frame";

/** Builds a buffer the way the shell's `frame_bytes` lays it out. */
function buildFrame(o: { id: number; session: number; w: number; h: number; kind?: number; backend?: number }): ArrayBuffer {
  const buf = new ArrayBuffer(32 + o.w * o.h * 4);
  const v = new DataView(buf);
  v.setBigUint64(0, BigInt(o.id), true);
  v.setBigUint64(8, BigInt(o.session), true);
  v.setUint32(16, o.w, true);
  v.setUint32(20, o.h, true);
  v.setUint8(24, o.kind ?? 0);
  v.setUint8(25, o.backend ?? 1);
  v.setUint8(26, 1);
  v.setFloat32(28, 2.5, true);
  new Uint8Array(buf, 32).fill(7);
  return buf;
}

it("parses a hand-built frame", () => {
  const f = parseFrame(buildFrame({ id: 5, session: 9, w: 3, h: 2 }));
  if ("error" in f) throw new Error(f.error);
  expect(f).toMatchObject({ requestId: 5, session: 9, width: 3, height: 2, kind: "main", backend: "cpu", embedded: true, ms: 2.5 });
  expect(f.rgba.length).toBe(24);
  expect(f.rgba.every((b) => b === 7)).toBe(true);
});

it("reads every kind and backend byte, and rejects unknown ones", () => {
  const kinds = [0, 1, 2].map((kind) => parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, kind })));
  expect(kinds.map((f) => ("error" in f ? f.error : f.kind))).toEqual(["main", "hover", "explain"]);
  const gpu = parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, backend: 0 }));
  expect("error" in gpu ? gpu.error : gpu.backend).toBe("gpu");
  expect(parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, kind: 3 }))).toHaveProperty("error");
  expect(parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, backend: 2 }))).toHaveProperty("error");
});

it("rejects a short buffer and a wrong length without throwing", () => {
  expect(parseFrame(new ArrayBuffer(31))).toHaveProperty("error");
  const bad = buildFrame({ id: 1, session: 1, w: 2, h: 2 });
  expect(parseFrame(bad.slice(0, bad.byteLength - 1))).toHaveProperty("error");
});
