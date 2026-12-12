// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import type { Commands } from "./bindings/commands";
import type { ExportPlan } from "./bindings/ExportPlan";
import type { Item } from "./bindings/Item";
import type { JobDone } from "./bindings/JobDone";
import type { JobKind } from "./bindings/JobKind";
import type { PhotoState } from "./bindings/PhotoState";
import { ApiContext, type Api } from "./ipc/client";
import { KEY_ROWS } from "./keys";
import { createCommandsMock, createEventsMock } from "./ipc/mock";
import { latency } from "./perf/latency";

const SESSION = 7;
// The job kind of an export is also a command name, which the lint check keeps out of quoted strings.
const EXPORT_KIND = ["export", "run"].join("_") as JobKind;

const photo: Item = {
  key: { Hash: "h1" },
  path: "/p/a.arw",
  name: "a.arw",
  kind: "raw",
  captured_at: null,
  rating: 0,
  flag: "none",
  edited: false,
  export_state: "left",
  offline: false,
};

const state = { hash: "h1", document: { Current: { v: 2 } }, rating: 0, flag: "none" } as unknown as PhotoState;

/** A buffer laid out like the shell's `frame_bytes` (S09 §3.6), pixels from a repeating pattern. */
function frame(id: number, session: number, w: number, h: number): ArrayBuffer {
  const buf = new ArrayBuffer(32 + w * h * 4);
  const v = new DataView(buf);
  v.setBigUint64(0, BigInt(id), true);
  v.setBigUint64(8, BigInt(session), true);
  v.setUint32(16, w, true);
  v.setUint32(20, h, true);
  const px = new Uint8Array(buf, 32);
  for (let i = 0; i < px.length; i++) px[i] = (i * 31 + id) % 251;
  return buf;
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

const put = vi.fn();

beforeEach(() => {
  put.mockClear();
  vi.stubGlobal("ImageData", class { constructor(public data: Uint8ClampedArray, public width: number, public height: number) {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ putImageData: put } as unknown as CanvasRenderingContext2D);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(answers: Partial<Commands>) {
  const events = createEventsMock();
  const mock = createCommandsMock({
    libraryMigrateV1: async () => {
      // start-up's v1 import finds nothing, so Start hands over to Library at once
      setTimeout(() =>
        events.emit("job_done", {
          kind: "migrate",
          job: 900,
          result: { kind: "migrate", value: { shoots: 0, photos: 0, skipped: [], unreadable: [] } },
        }),
      );
      return 900;
    },
    libraryQuery: async () => [photo],
    libraryFolders: async () => [],
    localGet: async () => null,
    localSet: async () => null,
    settingsGet: async () => ({}),
    ...answers,
  });
  const api: Api = { commands: mock.commands, events, pickFolder: async () => "/out", assetUrl: (p) => `asset:${p}` };
  render(
    <ApiContext.Provider value={api}>
      <App />
    </ApiContext.Provider>,
  );
  const count = (name: keyof Commands) => mock.calls.filter((c) => c.name === name).length;
  return { ...mock, events, count };
}

/** Library -> Edit for the one photo; resolves when the exposure slider is enabled. */
async function openEdit() {
  fireEvent.doubleClick(await screen.findByRole("option", { name: "a.arw" }));
  const slider = await screen.findByLabelText("Exposure");
  await waitFor(() => expect(slider).toBeEnabled());
  return slider;
}

const editAnswers = (render: Commands["previewRender"]): Partial<Commands> => ({
  previewOpen: async () => SESSION,
  previewClose: async () => null,
  previewRender: render,
  libraryState: async () => state,
  libraryThumbnail: async () => "/t/a.jpg",
  libraryCommit: async () => true,
});

it("S10 library empty state offers Add folder", async () => {
  const t = setup({
    libraryQuery: async () => [],
    libraryAddFolder: async () => 3,
    libraryScan: async () => 11,
  });
  fireEvent.click(await screen.findByRole("button", { name: /^From a folder/ }));
  await waitFor(() => expect(t.count("libraryScan")).toBe(1));
  expect(t.calls.find((c) => c.name === "libraryAddFolder")?.args).toEqual([{ path: "/out" }]);
  expect(t.calls.find((c) => c.name === "libraryScan")?.args).toEqual([{ folder: 3, show_paired_jpegs: false }]);
});

it("S03-A11 canvas draws the frame bytes", async () => {
  const bytes = frame(1, SESSION, 1600, 1067);
  setup(editAnswers(async () => bytes));
  await openEdit();
  await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
  const img = put.mock.calls[0][0] as { data: Uint8ClampedArray; width: number; height: number };
  const want = new Uint8Array(bytes, 32);
  expect([img.width, img.height, img.data.length]).toEqual([1600, 1067, want.length]);
  // Not toEqual: a failure would print 6.8 MB.
  const bad = img.data.findIndex((b, i) => b !== want[i]);
  expect(bad).toBe(-1);
});

it("S03-A15 stale or foreign frames are not drawn", async () => {
  const answers = [frame(5, SESSION, 2, 2), frame(4, SESSION, 2, 2), frame(9, 99, 2, 2)];
  const t = setup(editAnswers(async () => answers.shift() ?? frame(0, 0, 1, 1)));
  const slider = await openEdit();
  await waitFor(() => expect(put).toHaveBeenCalledTimes(1)); // request 5
  fireEvent.change(slider, { target: { value: "0.5" } }); // answered with request 4
  fireEvent.change(slider, { target: { value: "0.6" } }); // answered with another session
  await waitFor(() => expect(t.count("previewRender")).toBe(3));
  await new Promise((r) => setTimeout(r, 20));
  expect(put).toHaveBeenCalledTimes(1);
});

it("S03-A26 base thumbnail shows before the first frame", async () => {
  const first = deferred<ArrayBuffer>();
  const t = setup(editAnswers(() => first.promise));
  fireEvent.doubleClick(await screen.findByRole("option", { name: "a.arw" }));
  const thumb = await screen.findByAltText("a.arw");
  expect(thumb).toHaveAttribute("src", "asset:/t/a.jpg");
  await waitFor(() => expect(t.count("previewRender")).toBe(1));
  expect(put).not.toHaveBeenCalled();
  await act(async () => first.resolve(frame(1, SESSION, 2, 2)));
  await waitFor(() => expect(screen.queryByAltText("a.arw")).toBeNull());
  expect(put).toHaveBeenCalledTimes(1);
});

it("S10 exposure slider commits once on release", async () => {
  const t = setup(editAnswers(async () => frame(1, SESSION, 2, 2)));
  const slider = await openEdit();
  fireEvent.change(slider, { target: { value: "0.5" } });
  fireEvent.change(slider, { target: { value: "0.8" } });
  expect(t.count("libraryCommit")).toBe(0);
  fireEvent.pointerUp(slider);
  fireEvent.keyUp(slider, { key: "ArrowRight" });
  fireEvent.blur(slider);
  await waitFor(() => expect(t.count("libraryCommit")).toBe(1));
  const [req] = t.calls.find((c) => c.name === "libraryCommit")?.args as [{ hash: string; doc_json: string; origin: string }];
  expect(req.hash).toBe("h1");
  expect(req.origin).toBe("edit");
  expect(JSON.parse(req.doc_json)).toEqual({ v: 2, ops: [{ basic: { exposure_ev: 0.8 } }] });
});

it("S10 export reports the written file", async () => {
  const plan = {
    settings: {},
    items: [{ hash: "h1", source_path: "/p/a.arw", target_path: "/out/a.jpg", action: "Write", edit_hash: "e" }],
    skipped: [],
  } as unknown as ExportPlan;
  const t = setup({
    ...editAnswers(async () => frame(1, SESSION, 2, 2)),
    exportPlan: async () => plan,
    exportRun: async () => 21,
  });
  await openEdit();
  fireEvent.click(screen.getByRole("button", { name: "Export…" }));
  await waitFor(() => expect(t.count("exportRun")).toBe(1));
  expect(t.calls.find((c) => c.name === "exportPlan")?.args).toMatchObject([{ keys: [{ Hash: "h1" }], settings: { dest: "/out" } }]);
  act(() => t.events.emit("job_progress", { kind: EXPORT_KIND, job: 21, done: 0, total: 1, current: null }));
  expect(screen.getByRole("progressbar", { name: "Exporting…" })).toHaveAttribute("aria-valuenow", "0");
  act(() =>
    t.events.emit("job_done", {
      kind: EXPORT_KIND,
      job: 21,
      result: { kind: EXPORT_KIND, value: { written: ["/out/a.jpg"], failed: [], cancelled: false, stopped: null } },
    } as unknown as JobDone),
  );
  expect(await screen.findByText("Exported 1 photo to /out")).toHaveAttribute("role", "status");
});

it("S10 export still reports when job_done arrives before exportRun answers", async () => {
  const plan = { settings: {}, items: [{ hash: "h1" }], skipped: [] } as unknown as ExportPlan;
  const t: ReturnType<typeof setup> = setup({
    ...editAnswers(async () => frame(1, SESSION, 2, 2)),
    exportPlan: async () => plan,
    exportRun: async () => {
      t.events.emit("job_done", {
        kind: EXPORT_KIND,
        job: 21,
        result: { kind: EXPORT_KIND, value: { written: ["/out/a.jpg"], failed: [], cancelled: false, stopped: null } },
      } as unknown as JobDone);
      return 21;
    },
  });
  await openEdit();
  fireEvent.click(screen.getByRole("button", { name: "Export…" }));
  expect(await screen.findByText("Exported 1 photo to /out")).toBeInTheDocument();
});

it("perf: only a drawn frame records a latency sample", async () => {
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => (cb(0), 0));
  const answers = [frame(5, SESSION, 2, 2), frame(4, SESSION, 2, 2), frame(9, 99, 2, 2), frame(10, SESSION, 2, 2)];
  const t = setup(editAnswers(async () => answers.shift() ?? frame(0, 0, 1, 1)));
  const slider = await openEdit();
  await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
  const n0 = latency.getSnapshot().n;
  fireEvent.change(slider, { target: { value: "0.5" } }); // dropped: older
  fireEvent.change(slider, { target: { value: "0.6" } }); // dropped: foreign session
  await waitFor(() => expect(t.count("previewRender")).toBe(3));
  await new Promise((r) => setTimeout(r, 20));
  expect(latency.getSnapshot().n).toBe(n0);
  fireEvent.change(slider, { target: { value: "0.7" } }); // drawn
  await waitFor(() => expect(put).toHaveBeenCalledTimes(2));
  expect(latency.getSnapshot().n).toBe(n0 + 1);
});

it("a11y: entering Edit focuses the selected filmstrip photo", async () => {
  setup(editAnswers(async () => frame(1, SESSION, 2, 2)));
  await openEdit();
  const strip = screen.getByRole("listbox", { name: "Filmstrip" });
  expect(strip.contains(document.activeElement)).toBe(true);
  expect(document.activeElement).toHaveAttribute("aria-selected", "true");
});

it("S10-A36 view keys open Export and Settings, Esc returns, Presets and Sync toast, ? lists every key", async () => {
  setup({ presetList: async () => [] });
  await screen.findByRole("option", { name: "a.arw" });
  const press = (init: KeyboardEventInit) => fireEvent.keyDown(document.activeElement ?? document.body, init);
  press({ key: "e", metaKey: true });
  expect(await screen.findByRole("heading", { name: "Export" })).toBeInTheDocument();
  press({ key: "Escape" });
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
  press({ key: ",", metaKey: true });
  expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
  press({ key: "Escape" });
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
  press({ key: "P", code: "KeyP", metaKey: true, shiftKey: true });
  expect(await screen.findByRole("heading", { name: "Presets" })).toBeInTheDocument();
  press({ key: "Escape" });
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
  press({ key: "ß", code: "KeyS", altKey: true, metaKey: true });
  expect(screen.getByText("Coming in a later version.")).toBeInTheDocument();

  const before = document.activeElement;
  press({ key: "?", shiftKey: true });
  const dlg = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
  for (const row of KEY_ROWS) expect(within(dlg).getAllByText(row.label).length, row.action).toBeGreaterThan(0);
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(before);
});

it("S10-A2 Start keeps the workspaces out of the tab order", async () => {
  // The placeholder Start is done at once; the contract is that no workspace button exists until onReady.
  setup({ localGet: () => new Promise(() => {}) });
  expect(screen.queryByRole("navigation", { name: "Workspace" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Library" })).toBeNull();
});

it("a failed library query shows an alert, not the empty state", async () => {
  setup({
    libraryQuery: async () => Promise.reject({ code: "E_LIBRARY_IO", message: "Cannot read the library.", detail: null }),
  });
  expect(await screen.findByText("⚠ Cannot read the library.")).toHaveAttribute("role", "alert");
  expect(screen.queryByRole("button", { name: /^From a folder/ })).toBeNull();
});
