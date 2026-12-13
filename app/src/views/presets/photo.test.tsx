// SPDX-License-Identifier: GPL-3.0-or-later
import { cleanup, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ApiContext, type Api } from "../../ipc/client";
import { createCommandsMock, createEventsMock } from "../../ipc/mock";
import type { EditDoc } from "../../bindings/EditDoc";
import { useLookThumbs } from "./photo";

function frames(n: number): ArrayBuffer {
  const one = 32 + 2 * 2 * 4;
  const buf = new ArrayBuffer(one * n);
  for (let k = 0; k < n; k++) {
    const v = new DataView(buf, k * one);
    v.setUint32(16, 2, true);
    v.setUint32(20, 2, true);
    v.setUint8(24, 3); // look
  }
  return buf;
}

beforeEach(() => {
  vi.stubGlobal("ImageData", class { constructor(public data: Uint8ClampedArray, public width: number, public height: number) {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ putImageData: vi.fn() } as unknown as CanvasRenderingContext2D);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("look thumbnails are one detached canvas each, freed when redrawn and forgotten when the session changes", async () => {
  const mock = createCommandsMock({ previewLookThumbs: async (r) => frames(r.preset_ids.length) });
  const api: Api = { commands: mock.commands, events: createEventsMock(), pickFolder: async () => null, assetUrl: (p) => p };
  const wrapper = ({ children }: { children: ReactNode }) => <ApiContext.Provider value={api}>{children}</ApiContext.Provider>;
  const ids = ["a@1", "b@1"];
  const warm: EditDoc = { v: 2, ops: [{ basic: { exposure_ev: 0.5 } }] } as unknown as EditDoc;
  const { result, rerender } = renderHook(({ session, doc }) => useLookThumbs(session, doc, ids), {
    wrapper,
    initialProps: { session: 1, doc: { v: 2 } as EditDoc },
  });
  await waitFor(() => expect(result.current.size).toBe(2));
  const first = result.current.get("a@1");
  expect(first).toBeInstanceOf(HTMLCanvasElement);
  expect(first?.isConnected).toBe(false);
  expect([first?.width, first?.height]).toEqual([2, 2]);
  rerender({ session: 1, doc: warm }); // the edit changed: drawn again, the replaced canvas is freed
  await waitFor(() => expect(result.current.get("a@1")).not.toBe(first));
  expect([first?.width, first?.height]).toEqual([0, 0]);
  const a = result.current.get("a@1");
  rerender({ session: 2, doc: warm });
  expect([a?.width, a?.height]).toEqual([0, 0]); // the old photo's pixels are freed at once
  await waitFor(() => expect(result.current.size).toBe(2));
  expect(result.current.get("a@1")).not.toBe(a);
});
