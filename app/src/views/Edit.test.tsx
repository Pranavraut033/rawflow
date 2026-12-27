// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "../App";
import type { Commands } from "../bindings/commands";
import type { HistoryEntry } from "../bindings/HistoryEntry";
import type { Item } from "../bindings/Item";
import type { JobDone } from "../bindings/JobDone";
import type { PhotoState } from "../bindings/PhotoState";
import type { PresetEntry } from "../bindings/PresetEntry";
import type { PreviewRenderReq } from "../bindings/PreviewRenderReq";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";
import { clampDivider } from "./edit/Canvas";
import { formatWhen } from "./edit/History";
import { clipboard, slowNotice } from "./edit/session";

// A stand-in for F2's panel: controls that talk to Edit only through the EditContext seam.
vi.mock("./edit/panel/Panel", async () => {
  const React = await import("react");
  const { useEdit } = await import("./edit/context");
  const { withBasic } = await import("../state/doc");
  const h = React.createElement;
  function Panel() {
    const e = useEdit();
    const latest = React.useRef(e);
    latest.current = e;
    const pending = React.useRef<ReturnType<typeof withBasic> | null>(null);
    React.useEffect(
      () =>
        e.onFlush(() => {
          const d = pending.current;
          pending.current = null;
          if (d) latest.current.commit(d, "edit");
        }),
      [e.onFlush], // eslint-disable-line react-hooks/exhaustive-deps -- the stable function of the context
    );
    const off = e.disabled !== null;
    return h(
      "div",
      null,
      h("p", { "data-testid": "edit-state" }, e.disabled ?? "on"),
      h("button", { type: "button", disabled: off, onClick: () => e.commit(withBasic(e.doc, { contrast: 30 }), "edit") }, "Contrast +30"),
      h("button", { type: "button", disabled: off, onClick: () => e.commit(withBasic(e.doc, { monochrome: true }), "edit") }, "Monochrome"),
      h("button", { type: "button", disabled: off, onClick: () => (pending.current = withBasic(e.doc, { exposure_ev: 0.5 })) }, "Type 0.5"),
      h("button", { type: "button", disabled: off, onClick: () => e.preview(withBasic(e.doc, { contrast: 10 })) }, "Drag"),
      h("button", { type: "button", disabled: off, onClick: () => e.commit(withBasic(e.doc, { wb_preset: "shade" }), "edit") }, "WB shade"),
    );
  }
  return { Panel };
});

const SESSION = 7;

const photo = (name: string, hash: string, extra: Partial<Item> = {}): Item => ({
  key: { Hash: hash },
  path: `/p/${name}`,
  name,
  kind: "raw",
  captured_at: null,
  rating: 0,
  flag: "none",
  edited: false,
  export_state: "left",
  offline: false,
  ...extra,
});
const a = photo("a.arw", "h1");
const b = photo("b.arw", "h2");
const c = photo("c.arw", "h3");

const stateOf = (hash: string, document: PhotoState["document"] = { Current: { v: 2 } }): PhotoState =>
  ({ hash, document, rating: 0, flag: "none", look_source: "manual", reason: null, rev_edit: 0, rev_rating: 0, rev_flag: 0, paths: [], offline: false }) as PhotoState;

/** A buffer laid out like the shell's frame (S09 §3.6). */
function frame(id: number, session: number, w = 2, h = 2): ArrayBuffer {
  const buf = new ArrayBuffer(32 + w * h * 4);
  const v = new DataView(buf);
  v.setBigUint64(0, BigInt(id), true);
  v.setBigUint64(8, BigInt(session), true);
  v.setUint32(16, w, true);
  v.setUint32(20, h, true);
  return buf;
}

const put = vi.fn();

beforeEach(() => {
  put.mockClear();
  clipboard.doc = null;
  slowNotice.shown = false;
  vi.stubGlobal("ImageData", class { constructor(public data: Uint8ClampedArray, public width: number, public height: number) {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ putImageData: put } as unknown as CanvasRenderingContext2D);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(answers: Partial<Commands> = {}, items: Item[] = [a]) {
  const events = createEventsMock();
  const mock = createCommandsMock({
    // Start: no v1 data, so the workspace opens at once.
    libraryMigrateV1: async () => {
      events.emit("job_done", { kind: "migrate", job: 1, result: { kind: "migrate", value: { shoots: 0, photos: 0, skipped: [] } } } as unknown as JobDone);
      return 1;
    },
    libraryQuery: async () => items,
    libraryFolders: async () => [],
    localGet: async () => null,
    localSet: async () => null,
    settingsGet: async () => ({}),
    libraryThumbnail: async () => "/t/a.jpg",
    previewBackend: async () => ({ gpu: { adapter: "test" } }),
    previewOpen: async () => SESSION,
    previewClose: async () => null,
    previewRender: async (r) => frame(r.request_id, SESSION),
    previewHistogram: async () => ({ r: [1], g: [1], b: [1], luma: [1] }),
    libraryState: async (r) => stateOf(r.hash),
    libraryCommit: async () => true,
    libraryHistory: async () => [],
    libraryMetadata: async () => Promise.reject(new Error("no metadata")),
    presetList: async () => [],
    editBeforeDoc: async (r) => JSON.parse(r.doc_json),
    editOriginLabel: async (r) => r.origin,
    autoReasonParts: async () => [],
    libraryUndo: async () => true,
    libraryRedo: async () => true,
    ...answers,
  });
  const api: Api = { commands: mock.commands, events, pickFolder: async () => "/out", assetUrl: (p) => `asset:${p}` };
  render(
    <ApiContext.Provider value={api}>
      <App />
    </ApiContext.Provider>,
  );
  const named = (name: keyof Commands) => mock.calls.filter((x) => x.name === name);
  const renders = () => named("previewRender").map((x) => x.args[0] as PreviewRenderReq);
  return { ...mock, events, named, renders };
}

type T = ReturnType<typeof setup>;

const press = (init: KeyboardEventInit, target?: Element) => fireEvent.keyDown(target ?? document.activeElement ?? document.body, init);

/** Library -> Edit for one photo; resolves when the photo group is there. */
async function openEdit(name = "a.arw") {
  fireEvent.doubleClick(await screen.findByRole("option", { name }));
  await screen.findByRole("group", { name: "Photo" });
}

/** ... and the controls are enabled (the hash and the stored document are in). */
async function ready() {
  await waitFor(() => expect(screen.getByRole("button", { name: "Contrast +30" })).toBeEnabled());
}

const commitArgs = (t: T) => t.named("libraryCommit").map((x) => x.args[0] as { hash: string; doc_json: string; origin: string; reason: string | null });

it("S10-A10 Edit with no active photo says what to do and enables no control", async () => {
  const t = setup();
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  expect((await screen.findAllByText("Choose a photo in the filmstrip, or press G for the grid.")).length).toBeGreaterThan(0);
  for (const name of ["Undo", "Redo", "Before / After", "Auto", "Copy edits", "Paste edits…", "Reset to original", "Crop", "Rotate right", "1:1", "Contrast +30"]) {
    expect(screen.getByRole("button", { name }), name).toBeDisabled();
  }
  expect(t.named("previewOpen")).toHaveLength(0);
});

it("S10-A11 a corrupt RAW shows the banner, keeps the thumbnail, and 3 and P still set rating and flag", async () => {
  const t = setup({ previewRender: async () => Promise.reject({ code: "E_DECODE_CORRUPT", message: "This photo's file is damaged.", detail: null }) });
  await openEdit();
  expect(await screen.findByText("This photo's file is damaged.")).toBeInTheDocument();
  expect(screen.getByAltText("a.arw")).toHaveAttribute("src", "asset:/t/a.jpg");
  press({ key: "3" });
  press({ key: "p" });
  await waitFor(() => expect(t.named("librarySetFlag")).toHaveLength(1));
  expect(t.named("librarySetRating")[0]?.args).toEqual([{ hash: "h1", rating: 3 }]);
  expect(t.named("librarySetFlag")[0]?.args).toEqual([{ hash: "h1", flag: "pick" }]);
});

it("S10-A12 a newer document turns every edit control off; rating and flag work", async () => {
  const t = setup({ libraryState: async (r) => stateOf(r.hash, { Newer: { v: 3, raw: "{}" } }) });
  await openEdit();
  await waitFor(() => expect(screen.getByTestId("edit-state")).toHaveTextContent("newer version"));
  for (const name of ["Auto", "Paste edits…", "Reset to original", "Undo", "Redo", "Crop", "Contrast +30"]) {
    expect(screen.getByRole("button", { name }), name).toBeDisabled();
  }
  press({ key: "4" });
  press({ key: "x" });
  await waitFor(() => expect(t.named("librarySetFlag")).toHaveLength(1));
  expect(t.named("librarySetRating")[0]?.args).toEqual([{ hash: "h1", rating: 4 }]);
  expect(t.named("librarySetFlag")[0]?.args).toEqual([{ hash: "h1", flag: "reject" }]);
  expect(t.named("libraryCommit")).toHaveLength(0);
});

it("S10-A51 a pending photo shows its preview at once; the controls wait for the hash", async () => {
  const pending = photo("a.arw", "", { key: { Pending: "/p/a.arw" } });
  const t = setup({ libraryEnsureHashed: async () => 5 }, [pending]);
  await openEdit();
  await waitFor(() => expect(t.renders().length).toBeGreaterThan(0)); // the preview is up before any hash
  await waitFor(() => expect(t.named("libraryEnsureHashed")).toHaveLength(1));
  expect(screen.getByRole("button", { name: "Contrast +30" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Auto" })).toBeDisabled();
  act(() => t.events.emit("job_done", { kind: "ensure_hashed", job: 5, result: { kind: "ensure_hashed", value: "h1" } } as unknown as JobDone));
  await ready();
  expect(t.named("libraryState")[0]?.args).toEqual([{ hash: "h1" }]);
});

it("S05-A33 a photo whose preset is not installed: a contrast commit works and the banner shows", async () => {
  const missing = { code: "E_PRESET_MISSING", message: "This look needs a preset that is not installed.", detail: null };
  const t = setup({ previewRender: async () => Promise.reject(missing) });
  await openEdit();
  await ready();
  expect(await screen.findByText(missing.message)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Contrast +30" }));
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(1));
  expect(commitArgs(t)[0]).toMatchObject({ hash: "h1", origin: "edit" });
  expect(JSON.parse(commitArgs(t)[0].doc_json)).toEqual({ v: 2, ops: [{ basic: { contrast: 30 } }] });
  await waitFor(() => expect(t.renders().length).toBeGreaterThan(1)); // one render after the commit
  expect(screen.getByText(missing.message)).toBeInTheDocument();
});

it("S05-A46 a typed value waiting in a control is committed to its own photo before the switch, and before undo", async () => {
  const t = setup({}, [a, b]);
  await openEdit();
  await ready();
  fireEvent.click(screen.getByRole("button", { name: "Type 0.5" }));
  expect(t.named("libraryCommit")).toHaveLength(0);
  fireEvent.click(screen.getByRole("option", { name: "b.arw" }));
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(1));
  expect(commitArgs(t)[0].hash).toBe("h1");
  expect(JSON.parse(commitArgs(t)[0].doc_json)).toEqual({ v: 2, ops: [{ basic: { exposure_ev: 0.5 } }] });
  await waitFor(() => expect(t.named("libraryState").some((x) => (x.args[0] as { hash: string }).hash === "h2")).toBe(true));
  expect(commitArgs(t).filter((x) => x.hash === "h2")).toHaveLength(0);

  // A nudge still waiting at ⌘Z is committed first, then undone.
  fireEvent.click(screen.getByRole("option", { name: "a.arw" }));
  await ready();
  fireEvent.click(screen.getByRole("button", { name: "Type 0.5" }));
  press({ key: "z", metaKey: true });
  await waitFor(() => expect(t.named("libraryUndo")).toHaveLength(1));
  const order = t.calls.map((x) => x.name);
  expect(order.lastIndexOf("libraryCommit")).toBeLessThan(order.lastIndexOf("libraryUndo"));
  expect(t.named("libraryUndo")[0]?.args).toEqual([{ hash: "h1" }]);
});

it("S05-A7 undo and redo at the ends write nothing and the help line says so", async () => {
  const t = setup({ libraryUndo: async () => false, libraryRedo: async () => false });
  await openEdit();
  await ready();
  press({ key: "z", metaKey: true });
  expect(await screen.findByText("Nothing to undo")).toBeInTheDocument();
  press({ key: "z", metaKey: true, shiftKey: true });
  expect(await screen.findByText("Nothing to redo")).toBeInTheDocument();
  expect(t.named("libraryUndo")).toHaveLength(1);
  expect(t.named("libraryRedo")).toHaveLength(1);
  expect(t.named("libraryCommit")).toHaveLength(0);
});

it("S05-A27 the divider starts at 0.5, stays within 0..1 and writes nothing", async () => {
  expect(clampDivider(1.4)).toBe(1);
  expect(clampDivider(-0.2)).toBe(0);
  const t = setup();
  await openEdit();
  await ready();
  const history = t.named("libraryHistory").length;
  press({ key: "y" });
  const slider = await screen.findByRole("slider", { name: "Before and after divider" });
  expect(slider).toHaveAttribute("aria-valuenow", "0.5");
  for (let i = 0; i < 12; i++) fireEvent.keyDown(slider, { key: "ArrowRight" });
  expect(slider).toHaveAttribute("aria-valuenow", "1");
  for (let i = 0; i < 25; i++) fireEvent.keyDown(slider, { key: "ArrowLeft" });
  expect(slider).toHaveAttribute("aria-valuenow", "0");
  expect(t.named("libraryCommit")).toHaveLength(0);
  expect(t.named("libraryHistory")).toHaveLength(history);
  expect(t.named("libraryUndo")).toHaveLength(0);
});

it("S10-A34 view keys: \\ before while held, Y split, Z 1:1, J clipping, R crop, W picker, zooming and panning write nothing", async () => {
  const t = setup();
  await openEdit();
  await ready();
  await waitFor(() => expect(t.renders().length).toBeGreaterThan(0));
  const history = t.named("libraryHistory").length;

  press({ key: "\\" });
  await waitFor(() => expect(t.renders().some((r) => r.before)).toBe(true));
  const beforeCanvas = document.querySelectorAll("canvas")[1] as HTMLCanvasElement;
  expect(beforeCanvas).not.toHaveClass("hidden"); // shown while held
  await waitFor(() => expect(beforeCanvas.width).toBeGreaterThan(0));
  fireEvent.keyUp(window, { key: "\\" });
  await waitFor(() => expect(beforeCanvas).toHaveClass("hidden")); // and gone on release
  expect([beforeCanvas.width, beforeCanvas.height]).toEqual([0, 0]); // its pixels freed

  press({ key: "y" });
  expect(await screen.findByRole("slider", { name: "Before and after divider" })).toBeInTheDocument();
  press({ key: "y" });
  expect(screen.queryByRole("slider", { name: "Before and after divider" })).toBeNull();

  press({ key: "z" });
  await waitFor(() => expect(t.renders().at(-1)?.view.zoom).toEqual({ ratio: 1 }));
  press({ key: "ArrowRight", altKey: true });
  await waitFor(() => expect(t.renders().at(-1)?.view.center).toEqual([0.6, 0.5]));
  press({ key: "=", metaKey: true });
  await waitFor(() => expect(t.renders().at(-1)?.view.zoom).toEqual({ ratio: 2 }));
  press({ key: "-", metaKey: true });
  await waitFor(() => expect(t.renders().at(-1)?.view.zoom).toEqual({ ratio: 1 }));
  press({ key: "z" });
  await waitFor(() => expect(t.renders().at(-1)?.view.zoom).toBe("fit"));

  press({ key: "j" });
  await waitFor(() => expect(t.renders().at(-1)).toMatchObject({ clip_highlights: true, clip_shadows: true }));
  press({ key: "j" });
  await waitFor(() => expect(t.renders().at(-1)).toMatchObject({ clip_highlights: false, clip_shadows: false }));

  press({ key: "r" });
  const crop = await screen.findByRole("group", { name: /^Crop area/ });
  fireEvent.keyDown(crop, { key: "Escape" });
  expect(screen.queryByRole("group", { name: /^Crop area/ })).toBeNull();

  press({ key: "w" });
  expect(screen.getByRole("button", { name: "White balance picker" })).toHaveAttribute("aria-pressed", "true");

  expect(t.named("libraryHistory")).toHaveLength(history);
  expect(t.named("libraryCommit")).toHaveLength(0);
});

it("S10-A34 A runs the core auto-look and commits it once with origin auto; ⌘[ and ⌘] rotate; an error goes to the help line", async () => {
  const auto = { doc: { v: 2, ops: [{ basic: { shadows: 20 } }] }, reason: "Lifted the shadows.", expect_cursor: 0 };
  const t = setup({ workflowAuto: async () => auto });
  await openEdit();
  await ready();
  press({ key: "a" });
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(1));
  expect(commitArgs(t)[0]).toMatchObject({ hash: "h1", origin: "auto", reason: "Lifted the shadows." });
  expect(JSON.parse(commitArgs(t)[0].doc_json)).toEqual(auto.doc);
  press({ key: "]", metaKey: true });
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(2));
  expect(JSON.parse(commitArgs(t)[1].doc_json).ops).toContainEqual({ geometry: { rotate: 90 } });
  expect(commitArgs(t)[1].origin).toBe("edit");
  press({ key: "[", metaKey: true });
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(3));
  expect(JSON.parse(commitArgs(t)[2].doc_json).ops).not.toContainEqual(expect.objectContaining({ geometry: expect.anything() }));
});

it("S10-A34 an Auto error is shown in the help line and commits nothing", async () => {
  const t = setup({ workflowAuto: async () => Promise.reject({ code: "E_DOC_NEWER", message: "This photo was edited by a newer version.", detail: null }) });
  await openEdit();
  await ready();
  press({ key: "a" });
  expect(await screen.findByText("This photo was edited by a newer version.")).toBeInTheDocument();
  expect(t.named("libraryCommit")).toHaveLength(0);
});

it("S05-A25 Auto commits origin auto with the core's reason, the reason is in the help line and in Why this look", async () => {
  const reason = "Raised exposure by 0.6 EV.";
  const t = setup({
    workflowAuto: async () => ({ doc: { v: 2, ops: [{ basic: { exposure_ev: 0.6 } }] }, reason, expect_cursor: 0 }),
    autoReasonParts: async () => [["Exposure", ["Raised by 0.6 EV"]]],
  });
  await openEdit();
  await ready();
  fireEvent.click(screen.getByRole("button", { name: "Auto" }));
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(1));
  expect(commitArgs(t)[0]).toMatchObject({ origin: "auto", reason });
  expect(await screen.findByText(reason)).toBeInTheDocument();
  const why = screen.getByRole("region", { name: "Why this look" });
  expect(within(why).getByText("Exposure")).toBeInTheDocument();
  expect(within(why).getByText("Raised by 0.6 EV")).toBeInTheDocument();
});

it("S10-A35 ⌘Z after Auto undoes that one commit; ⌘C then ⇧⌘V opens the picker with the six default groups; none ticked disables Paste", async () => {
  let undos = 0;
  const t = setup({
    workflowAuto: async () => ({ doc: { v: 2, ops: [{ basic: { shadows: 20 } }] }, reason: "r", expect_cursor: 0 }),
    libraryUndo: async () => undos++ === 0,
  });
  await openEdit();
  await ready();
  press({ key: "a" });
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(1));
  press({ key: "z", metaKey: true });
  await waitFor(() => expect(t.named("libraryUndo")).toHaveLength(1));
  expect(t.named("libraryUndo")[0]?.args).toEqual([{ hash: "h1" }]);
  press({ key: "z", metaKey: true, shiftKey: true });
  await waitFor(() => expect(t.named("libraryRedo")).toHaveLength(1));
  press({ key: "z", metaKey: true });
  expect(await screen.findByText("Nothing to undo")).toBeInTheDocument();

  press({ key: "c", metaKey: true });
  await waitFor(() => expect(clipboard.doc).not.toBeNull());
  press({ key: "v", metaKey: true, shiftKey: true });
  const dlg = await screen.findByRole("dialog");
  const boxes = within(dlg).getAllByRole("checkbox") as HTMLInputElement[];
  const ticked = boxes.filter((x) => x.checked).map((x) => x.parentElement?.textContent);
  expect(ticked).toEqual(["Preset and strength", "Light and tone curve", "White balance", "Colour", "Detail", "Effects"]);
  expect(boxes).toHaveLength(11);
  const paste = within(dlg).getByRole("button", { name: "Paste" });
  expect(paste).toBeEnabled();
  for (const box of boxes.filter((x) => x.checked)) fireEvent.click(box);
  expect(paste).toBeDisabled();
});

it("S05-A16 Paste with nothing copied calls the core for nothing and says so", async () => {
  const t = setup();
  await openEdit();
  await ready();
  press({ key: "v", metaKey: true });
  expect(await screen.findByText("Nothing copied yet")).toBeInTheDocument();
  expect(t.named("workflowPasteBatch")).toHaveLength(0);
  expect(t.named("libraryCommit")).toHaveLength(0);
});

it("S10-A42 Apply to 3 selected: the picker, then the batch, the result line with Undo, and Undo removes the action", async () => {
  const report = { changed: [["h1", 2], ["h2", 2], ["h3", 2]], unchanged: [], skipped: [], cancelled: false };
  const t = setup({ workflowPasteBatch: async () => 9, libraryUndoBatch: async () => ({ changed: [["h1", 1], ["h2", 1], ["h3", 1]], unchanged: [], skipped: [], cancelled: false }) }, [a, b, c]);
  await openEdit();
  await ready();
  fireEvent.click(screen.getByRole("button", { name: "Copy edits" }));
  press({ key: "a", metaKey: true });
  fireEvent.click(await screen.findByRole("button", { name: "Apply to 3 selected" }));
  const dlg = await screen.findByRole("dialog");
  fireEvent.click(within(dlg).getByRole("button", { name: "Apply to 3 photos" }));
  await waitFor(() => expect(t.named("workflowPasteBatch")).toHaveLength(1));
  expect(t.named("workflowPasteBatch")[0]?.args[0]).toMatchObject({ targets: [{ Hash: "h1" }, { Hash: "h2" }, { Hash: "h3" }], groups: ["preset", "light", "wb", "colour", "detail", "effects"] });
  act(() => t.events.emit("job_done", { kind: "paste_batch", job: 9, result: { kind: "paste_batch", value: report } } as unknown as JobDone));
  const line = await screen.findByText(/Pasted to 3 photos\./);
  expect(line.closest("[role=status]")).toHaveTextContent("Pasted to 3 photos. 0 skipped — show details.");
  const status = line.closest("[role=status]") as HTMLElement;
  fireEvent.click(within(status).getByRole("button", { name: "Undo" }));
  await waitFor(() => expect(t.named("libraryUndoBatch")).toHaveLength(1));
  expect(t.named("libraryUndoBatch")[0]?.args).toEqual([{ done: report.changed }]);
  await waitFor(() => expect(within(status).queryByRole("button", { name: "Undo" })).toBeNull());
});

it("S05-A20 a batch with two skipped photos says '3 photos. 2 skipped' and lists the reasons", async () => {
  const report = {
    changed: [["h1", 2], ["h2", 2], ["h3", 2]],
    unchanged: [],
    skipped: [[{ Hash: "h4" }, "E_DOC_NEWER"], [{ Hash: "h5" }, "E_DOC_PARSE"]],
    cancelled: false,
  };
  const items = ["a", "b", "c", "d", "e"].map((n, i) => photo(`${n}.arw`, `h${i + 1}`));
  const t = setup({ workflowPasteBatch: async () => 9 }, items);
  await openEdit();
  await ready();
  fireEvent.click(screen.getByRole("button", { name: "Copy edits" }));
  press({ key: "a", metaKey: true });
  fireEvent.click(await screen.findByRole("button", { name: "Apply to 5 selected" }));
  fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Apply to 5 photos" }));
  await waitFor(() => expect(t.named("workflowPasteBatch")).toHaveLength(1));
  act(() => t.events.emit("job_done", { kind: "paste_batch", job: 9, result: { kind: "paste_batch", value: report } } as unknown as JobDone));
  await waitFor(() => expect(screen.getAllByRole("status").some((s) => s.textContent?.includes("Pasted to 3 photos. 2 skipped — show details."))).toBe(true));
  fireEvent.click(screen.getByRole("button", { name: "show details" }));
  const dlg = await screen.findByRole("dialog");
  expect(dlg).toHaveTextContent("d.arw: its edit is from a newer version");
  expect(dlg).toHaveTextContent("e.arw: its edit cannot be read");
});

it("S05-A41 Auto on a selection of 3 photos reports 'Auto applied to 3 photos. 0 skipped'", async () => {
  const report = { changed: [["h1", 2], ["h2", 2], ["h3", 2]], unchanged: [], skipped: [], cancelled: false };
  const t = setup({ workflowAutoBatch: async () => 4 }, [a, b, c]);
  await openEdit();
  await ready();
  press({ key: "a", metaKey: true });
  fireEvent.click(await screen.findByRole("button", { name: "Auto on 3 selected" }));
  await waitFor(() => expect(t.named("workflowAutoBatch")).toHaveLength(1));
  expect(t.named("workflowAutoBatch")[0]?.args).toEqual([{ targets: [{ Hash: "h1" }, { Hash: "h2" }, { Hash: "h3" }] }]);
  act(() => t.events.emit("job_done", { kind: "auto_batch", job: 4, result: { kind: "auto_batch", value: report } } as unknown as JobDone));
  await waitFor(() => expect(screen.getAllByRole("status").some((s) => s.textContent?.includes("Auto applied to 3 photos. 0 skipped — show details."))).toBe(true));
});

const moody: PresetEntry = { id: "moody@1.0.0", name: "Moody", version: "1.0.0", category: "Mood", builtin: true, has_lut: false, state: "Ok" };

it("S05-A5 a toggle, a preset click and a crop confirm each add one entry at once; a cancelled crop adds none", async () => {
  const t = setup({ presetList: async () => [moody] });
  await openEdit();
  await ready();
  fireEvent.click(screen.getByRole("button", { name: "Monochrome" }));
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(1));
  fireEvent.click(await screen.findByRole("button", { name: "Moody" }));
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(2));
  expect(commitArgs(t)[1]).toMatchObject({ origin: "preset", reason: "Moody — chosen by you" });
  expect(JSON.parse(commitArgs(t)[1].doc_json)).toMatchObject({ preset: "moody@1.0.0", strength: 1 });

  press({ key: "r" });
  fireEvent.keyDown(await screen.findByRole("button", { name: "Crop right edge" }), { key: "ArrowLeft", shiftKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Confirm crop" }));
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(3));
  expect(commitArgs(t)[2].origin).toBe("edit");
  expect(JSON.parse(commitArgs(t)[2].doc_json).ops).toContainEqual({ geometry: { crop: [0, 0, 0.95, 1] } });

  press({ key: "r" });
  fireEvent.click(await screen.findByRole("button", { name: "Cancel crop" }));
  expect(screen.queryByRole("group", { name: /^Crop area/ })).toBeNull();
  await new Promise((r) => setTimeout(r, 20));
  expect(t.named("libraryCommit")).toHaveLength(3);
});

const entry = (seq: number, over: Partial<HistoryEntry> = {}): HistoryEntry => ({
  seq,
  origin: "edit",
  label: null,
  device: "Mac",
  created_at: new Date(2026, 11, 7, 14, 5).toISOString(),
  rev: null,
  pinned: false,
  is_cursor: false,
  readable: true,
  document: { Current: { v: 2 } },
  ...over,
});

it("S05-A30 an unreadable entry's button is disabled with the tooltip; a restore of a removed seq toasts and re-reads the list", async () => {
  const list = [entry(3, { is_cursor: true }), entry(2), entry(1, { origin: "unreadable", pinned: true, readable: false, document: { Unreadable: { text: "not json" } } })];
  const t = setup({
    libraryHistory: async () => list,
    libraryRestore: async () => Promise.reject({ code: "E_HISTORY_UNKNOWN", message: "gone", detail: null }),
    editOriginLabel: async (r) => (r.origin === "unreadable" ? "Unreadable edit" : "Edit"),
  });
  await openEdit();
  await ready();
  const history = within(await screen.findByRole("region", { name: "History" }));
  const bad = await history.findByRole("button", { name: /Unreadable edit/ });
  expect(bad).toBeDisabled();
  expect(bad).toHaveAttribute("title", "This edit could not be read, so it cannot be restored.");
  const reads = t.named("libraryHistory").length;
  fireEvent.click(history.getAllByRole("button")[1] as HTMLElement); // seq 2
  await waitFor(() => expect(t.named("libraryRestore")).toHaveLength(1));
  expect(t.named("libraryRestore")[0]?.args).toEqual([{ hash: "h1", seq: 2 }]);
  expect(await screen.findByText("That history entry no longer exists.")).toBeInTheDocument();
  await waitFor(() => expect(t.named("libraryHistory").length).toBeGreaterThan(reads));
});

it("S05-A45 a history entry created at 14:05 local time shows '07/12/2026, 14:05' in en-GB", async () => {
  expect(formatWhen(new Date(2026, 11, 7, 14, 5).toISOString(), "en-GB")).toBe("07/12/2026, 14:05");
  vi.spyOn(navigator, "language", "get").mockReturnValue("en-GB");
  setup({ libraryHistory: async () => [entry(1, { is_cursor: true })] });
  await openEdit();
  await ready();
  expect(await screen.findByText("07/12/2026, 14:05")).toBeInTheDocument();
});

it("history is listed newest first with a marker on the cursor entry", async () => {
  setup({
    libraryHistory: async () => [entry(2, { origin: "auto", is_cursor: true }), entry(1, { origin: "initial" })],
    editOriginLabel: async (r) => (r.origin === "auto" ? "Auto" : "Original"),
  });
  await openEdit();
  await ready();
  const buttons = await screen.findAllByRole("button", { name: /Auto|Original/ });
  const history = buttons.filter((x) => x.closest("section[aria-label=History]"));
  expect(history.map((x) => x.textContent)).toEqual([expect.stringContaining("● Auto"), expect.stringContaining("Original")]);
  expect(history[0]).toHaveAttribute("aria-current", "true");
});

it("loading: the spinner shows after 200 ms and the full frame follows a drag after 150 ms", async () => {
  let hang = false;
  const t = setup({
    previewRender: async (r) => (hang ? new Promise<ArrayBuffer>(() => {}) : frame(r.request_id, SESSION)),
  });
  await openEdit();
  await ready();
  await waitFor(() => expect(t.renders().length).toBeGreaterThan(0));

  vi.useFakeTimers({ shouldAdvanceTime: true });
  hang = true;
  press({ key: "z" });
  await act(async () => {
    await vi.advanceTimersByTimeAsync(150);
  });
  expect(screen.queryByText("Rendering…")).toBeNull();
  await act(async () => {
    await vi.advanceTimersByTimeAsync(60);
  });
  expect(screen.getByText("Rendering…")).toBeInTheDocument();

  hang = false;
  const before = t.renders().length;
  fireEvent.click(screen.getByRole("button", { name: "Drag" }));
  expect(t.renders().slice(before).map((r) => r.dragging)).toEqual([true]);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(160);
  });
  expect(t.renders().slice(before).map((r) => r.dragging)).toEqual([true, false]);
});

const SLOW = "Using the slower preview (no graphics acceleration).";

it("S03-A5 on the CPU path two GPU-lost notices show the slower-preview notice once; on the GPU path never", async () => {
  const t = setup({ previewBackend: async () => ({ cpu: { reason: "no adapter" } }) });
  await openEdit();
  await ready();
  await screen.findByText(SLOW);
  act(() => {
    t.events.emit("preview_notice", { code: "E_PREVIEW_GPU_LOST", text: "lost" });
    t.events.emit("preview_notice", { code: "E_PREVIEW_GPU_LOST", text: "lost" });
  });
  expect(screen.getAllByText(SLOW)).toHaveLength(1);
  cleanup();

  slowNotice.shown = false;
  setup();
  await openEdit();
  await ready();
  await new Promise((r) => setTimeout(r, 30));
  expect(screen.queryByText(SLOW)).toBeNull();
});

it("S03-A22 a 10-step drag asks for 10 histograms on the GPU path; on the CPU path none, then one after 150 ms", async () => {
  const drag = async (t: T) => {
    await openEdit();
    await ready();
    await waitFor(() => expect(t.named("previewHistogram").length).toBeGreaterThan(0));
    await new Promise((r) => setTimeout(r, 200)); // the first render has settled
    const n0 = t.named("previewHistogram").length;
    for (let i = 0; i < 10; i++) fireEvent.click(screen.getByRole("button", { name: "Drag" }));
    return n0;
  };
  const gpu = setup();
  const g0 = await drag(gpu);
  await waitFor(() => expect(gpu.named("previewHistogram")).toHaveLength(g0 + 10));
  cleanup();

  const cpu = setup({ previewBackend: async () => ({ cpu: { reason: "no adapter" } }) });
  const c0 = await drag(cpu);
  await new Promise((r) => setTimeout(r, 60));
  expect(cpu.named("previewHistogram")).toHaveLength(c0);
  await waitFor(() => expect(cpu.named("previewHistogram")).toHaveLength(c0 + 1));
});

it("S03-A33 after a white balance preset change the spinner shows until the frame answering it is drawn", async () => {
  let hang = false;
  let answer: (() => void) | null = null;
  const t = setup({
    previewRender: (r) =>
      hang ? new Promise<ArrayBuffer>((res) => (answer = () => res(frame(r.request_id, SESSION)))) : Promise.resolve(frame(r.request_id, SESSION)),
  });
  await openEdit();
  await ready();
  await waitFor(() => expect(t.renders().length).toBeGreaterThan(0));
  vi.useFakeTimers({ shouldAdvanceTime: true });
  hang = true;
  fireEvent.click(screen.getByRole("button", { name: "WB shade" }));
  await act(async () => {
    await vi.advanceTimersByTimeAsync(300);
  });
  expect(screen.getByText("Rendering…")).toBeInTheDocument();
  expect(JSON.parse(t.renders().at(-1)?.doc_json ?? "{}").ops).toContainEqual({ basic: { wb_preset: "shade" } });
  await act(async () => {
    (answer as (() => void) | null)?.();
  });
  await waitFor(() => expect(screen.queryByText("Rendering…")).toBeNull());
});

it("S05-A15 a picker choice of light only is stored and ⌘V on another photo, and after a restart, pastes light only", async () => {
  let stored: Record<string, unknown> = {};
  const answers = {
    settingsGet: async () => stored,
    settingsSet: async (r: { key: string; value: unknown }) => {
      stored = { ...stored, [r.key]: r.value };
      return null;
    },
    workflowPasteBatch: async () => 3,
  } as Partial<Commands>;
  const t = setup(answers, [a, b]);
  await openEdit();
  await ready();
  fireEvent.click(screen.getByRole("button", { name: "Copy edits" }));
  await waitFor(() => expect(clipboard.doc).not.toBeNull());
  press({ key: "v", metaKey: true, shiftKey: true });
  const dlg = await screen.findByRole("dialog");
  for (const box of within(dlg).getAllByRole("checkbox") as HTMLInputElement[]) {
    if (box.checked && box.parentElement?.textContent !== "Light and tone curve") fireEvent.click(box);
  }
  fireEvent.click(within(dlg).getByRole("button", { name: "Paste" }));
  await waitFor(() => expect(t.named("settingsSet")).toHaveLength(1));
  expect(t.named("settingsSet")[0]?.args).toEqual([{ key: "paste_groups", value: ["light"] }]);
  act(() => t.events.emit("settings_changed", { keys: ["paste_groups"] } as never));
  fireEvent.click(screen.getByRole("option", { name: "b.arw" }));
  await ready();
  await waitFor(() => expect(t.named("libraryState").some((x) => (x.args[0] as { hash: string }).hash === "h2")).toBe(true));
  press({ key: "v", metaKey: true });
  await waitFor(() => expect(t.named("workflowPasteBatch")).toHaveLength(2));
  expect(t.named("workflowPasteBatch")[1]?.args[0]).toMatchObject({ groups: ["light"], targets: [{ Hash: "h2" }] });
  cleanup();

  // A restart: the setting is read from the stored settings.
  const again = setup(answers, [a, b]);
  clipboard.doc = { v: 2 };
  await openEdit();
  await ready();
  press({ key: "v", metaKey: true });
  await waitFor(() => expect(again.named("workflowPasteBatch")).toHaveLength(1));
  expect(again.named("workflowPasteBatch")[0]?.args[0]).toMatchObject({ groups: ["light"] });
});
