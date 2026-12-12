// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import { acceptFrame, noFrames, parseFrame, parseFrames } from "./frame";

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
  const kinds = [0, 1, 2, 3].map((kind) => parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, kind })));
  expect(kinds.map((f) => ("error" in f ? f.error : f.kind))).toEqual(["main", "hover", "explain", "look"]);
  const gpu = parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, backend: 0 }));
  expect("error" in gpu ? gpu.error : gpu.backend).toBe("gpu");
  expect(parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, kind: 4 }))).toHaveProperty("error");
  expect(parseFrame(buildFrame({ id: 1, session: 1, w: 1, h: 1, backend: 2 }))).toHaveProperty("error");
});

it("rejects a short buffer and a wrong length without throwing", () => {
  expect(parseFrame(new ArrayBuffer(31))).toHaveProperty("error");
  const bad = buildFrame({ id: 1, session: 1, w: 2, h: 2 });
  expect(parseFrame(bad.slice(0, bad.byteLength - 1))).toHaveProperty("error");
});

it("parses concatenated frames and rejects a truncated buffer", () => {
  const a = new Uint8Array(buildFrame({ id: 1, session: 4, w: 2, h: 1, kind: 3 }));
  const b = new Uint8Array(buildFrame({ id: 1, session: 4, w: 1, h: 3, kind: 3 }));
  const both = new Uint8Array(a.length + b.length);
  both.set(a);
  both.set(b, a.length);
  const fs = parseFrames(both.buffer);
  if ("error" in fs) throw new Error(fs.error);
  expect(fs.map((f) => [f.kind, f.width, f.height, f.rgba.length])).toEqual([
    ["look", 2, 1, 8],
    ["look", 1, 3, 12],
  ]);
  expect(parseFrames(both.buffer.slice(0, both.length - 1))).toHaveProperty("error");
});

it("S09-A18 frame ordering per session and kind", () => {
  const f = (session: number, requestId: number, kind: "main" | "hover") => ({ session, requestId, kind });
  let o = noFrames;
  const draw = (active: number, fr: ReturnType<typeof f>) => {
    const next = acceptFrame(o, active, fr);
    if (next) o = next;
    return next !== null;
  };
  expect(draw(1, f(1, 5, "main"))).toBe(true);
  expect(draw(1, f(1, 4, "main"))).toBe(false);
  expect(draw(1, f(1, 5, "main"))).toBe(false); // not higher
  // Switched to photo B (session 2): A's late frame 40 is dropped, B's frame 1 is drawn.
  expect(draw(2, f(1, 40, "main"))).toBe(false);
  expect(draw(2, f(2, 1, "main"))).toBe(true);
  // Hover has its own order.
  expect(draw(2, f(2, 40, "main"))).toBe(true);
  expect(draw(2, f(2, 3, "hover"))).toBe(true);
  expect(draw(2, f(2, 2, "hover"))).toBe(false);
});
