// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "../App";
import type { Commands } from "../bindings/commands";
import type { Credit } from "../bindings/Credit";
import type { IpcError } from "../bindings/IpcError";
import type { Item } from "../bindings/Item";
import type { PhotoState } from "../bindings/PhotoState";
import type { PresetEntry } from "../bindings/PresetEntry";
import type { JsonValue } from "../bindings/serde_json/JsonValue";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";

// The dialog plugin has no window in jsdom: the file choosers answer from here.
const dialogs = vi.hoisted(() => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => dialogs);

const T = { timeout: 4000 };
const SESSION = 7;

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

function frame(id: number, session: number, w = 2, h = 2): ArrayBuffer {
  const buf = new ArrayBuffer(32 + w * h * 4);
  const v = new DataView(buf);
  v.setBigUint64(0, BigInt(id), true);
  v.setBigUint64(8, BigInt(session), true);
  v.setUint32(16, w, true);
  v.setUint32(20, h, true);
  return buf;
}

const entry = (id: string, name: string, category: string, over: Partial<PresetEntry> = {}): PresetEntry => ({
  id: `${id}@1.0.0`,
  name,
  version: "1.0.0",
  category,
  builtin: true,
  has_lut: false,
  state: "Ok",
  ...over,
});
const COOL = entry("cool-negative", "Cool Negative", "film-colour");
const PASTEL = entry("pastel-negative", "Pastel Negative", "film-colour");
const MONO = entry("mono-classic", "Mono Classic", "black-and-white");
const TRUE = entry("true-natural", "True Natural", "utility");
const MINE = entry("warm-dusk", "Warm Dusk", "utility", { builtin: false });
const ALL = [COOL, PASTEL, MONO, TRUE, MINE];

const err = (code: string, message: string, detail: unknown = null) => ({ code, message, detail }) as unknown as IpcError;

const credit = (over: Partial<Credit> = {}): Credit => ({
  name: "Night Teal",
  description: "Moody teal night look.",
  authors: [
    {
      name: "Ana R.",
      role: "editor",
      links: [
        { label: "site", url: "https://example.org", clickable: true },
        { label: "other", url: "javascript:alert(1)", clickable: false },
      ],
    },
  ],
  license: "CC-BY-4.0",
  verified: "Not verified",
  lineage: ["Based on Teal & Amber by rawflow"],
  ...over,
});

beforeEach(() => {
  dialogs.open.mockReset();
  dialogs.save.mockReset();
  vi.stubGlobal("ImageData", class { constructor(public data: Uint8ClampedArray, public width: number, public height: number) {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ putImageData: vi.fn(), drawImage: vi.fn() } as unknown as CanvasRenderingContext2D);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(answers: Partial<Commands> = {}, settings: { [key in string]: JsonValue } = {}) {
  const events = createEventsMock();
  const mock = createCommandsMock({
    libraryMigrateV1: async () => {
      setTimeout(() => events.emit("job_done", { kind: "migrate", job: 900, result: { kind: "migrate", value: { shoots: 0, photos: 0, skipped: [], unreadable: [] } } }));
      return 900;
    },
    libraryQuery: async () => [photo],
    libraryFolders: async () => [],
    localGet: async () => null,
    localSet: async () => null,
    settingsGet: async () => settings,
    settingsSet: async () => null,
    presetList: async () => ALL,
    libraryPresetUsage: async () => 0,
    previewBackend: async () => ({ gpu: { adapter: "test" } }),
    previewOpen: async () => SESSION,
    previewClose: async () => null,
    previewRender: async (r) => frame(r.request_id, SESSION),
    previewHover: async (r) => frame(r.request_id, SESSION),
    previewHistogram: async () => ({ r: [1], g: [1], b: [1], luma: [1] }),
    libraryState: async () => state,
    libraryHistory: async () => [],
    libraryMetadata: async () => Promise.reject(new Error("no metadata")),
    libraryThumbnail: async () => "/t/a.jpg",
    libraryCommit: async () => true,
    editBeforeDoc: async (r) => JSON.parse(r.doc_json),
    autoReasonParts: async () => [],
    ...answers,
  });
  const api: Api = { commands: mock.commands, events, pickFolder: async () => "/out", assetUrl: (p) => `asset:${p}` };
  render(
    <ApiContext.Provider value={api}>
      <App />
    </ApiContext.Provider>,
  );
  const named = (name: keyof Commands) => mock.calls.filter((c) => c.name === name);
  return { ...mock, events, named };
}

const press = (init: KeyboardEventInit) => fireEvent.keyDown(document.activeElement ?? document.body, init);

async function openPresets() {
  await screen.findByRole("option", { name: "a.arw" }, T);
  press({ key: "P", code: "KeyP", metaKey: true, shiftKey: true });
  await screen.findByRole("heading", { name: "Presets" }, T);
}
const group = (name: string) => screen.getByRole("button", { name });
const row = (name: string) => screen.findByRole("button", { name: new RegExp(`^${name}`) }, T);
const click = (el: HTMLElement) => fireEvent.click(el);

it("S10 Presets view: loading shows a status, then the rows; the detail of a built-in has no Update or Delete", async () => {
  let release: (l: PresetEntry[]) => void = () => {};
  const t = setup({ presetList: () => new Promise((r) => (release = r)) });
  await openPresets();
  expect(screen.getByText("Loading presets…")).toBeInTheDocument();
  await act(async () => release(ALL));
  click(await row("Cool Negative"));
  expect(screen.getByRole("heading", { name: "Cool Negative" })).toBeInTheDocument();
  await waitFor(() => expect(t.named("libraryPresetUsage")[0]?.args).toEqual([{ id: "cool-negative@1.0.0" }]), T);
  expect(await screen.findByText("Used by 0 photos", undefined, T)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Delete…" })).toBeNull();
  expect(screen.queryByRole("button", { name: /Update from photo/ })).toBeNull();
  expect(screen.getByText("Built-in presets cannot be changed or deleted. You can hide this one.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Share…" })).toBeEnabled();
});

it("S10 Presets view error: the text and Try again reads the list again", async () => {
  let broken = true;
  const t = setup({ presetList: async () => (broken ? Promise.reject(err("E_PRESET_IO", "The preset could not be saved or read: gone. Nothing was changed.")) : ALL) });
  await openPresets();
  expect(await screen.findByText("⚠ The preset could not be saved or read: gone. Nothing was changed.", undefined, T)).toBeInTheDocument();
  const n0 = t.named("presetList").length;
  broken = false;
  click(screen.getByRole("button", { name: "Try again" }));
  await row("Cool Negative");
  expect(t.named("presetList")).toHaveLength(n0 + 1);
});

it("S10-A13 no own preset: the text, built-ins listed, and Community does nothing and makes no request", async () => {
  const fetchSpy = vi.fn();
  vi.stubGlobal("fetch", fetchSpy);
  const t = setup({ presetList: async () => [COOL, TRUE] });
  await openPresets();
  await row("Cool Negative");
  click(group("Yours (0)"));
  expect(screen.getByText("No presets of your own yet. Save one from the Edit view.")).toBeInTheDocument();
  click(group("Utility"));
  expect(await row("True Natural")).toBeInTheDocument();
  const before = t.calls.length;
  const community = screen.getByRole("button", { name: "Community — coming soon" });
  click(community);
  fireEvent.keyDown(community, { key: "Enter" });
  expect(t.calls).toHaveLength(before);
  expect(fetchSpy).not.toHaveBeenCalled();
  expect(screen.getByRole("heading", { name: "Utility" })).toBeInTheDocument();
});

it("S06-A24 Favourites lists exactly the installed presets in favourite_presets; the star toggles one and saves the list", async () => {
  const t = setup({}, { favourite_presets: ["cool-negative", "mono-classic", "gone"] });
  await openPresets();
  click(group("Favourites"));
  const list = await screen.findByRole("region", { name: "Favourites" }, T);
  expect(within(list).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
    expect.stringContaining("Cool Negative"),
    expect.stringContaining("Mono Classic"),
  ]);
  click(within(list).getByRole("button", { name: "Favourite Mono Classic" }));
  await waitFor(() => expect(t.named("settingsSet")[0]?.args).toEqual([{ key: "favourite_presets", value: ["cool-negative", "gone"] }]), T);
  await waitFor(() => expect(within(screen.getByRole("region", { name: "Favourites" })).queryByText(/Mono Classic/)).toBeNull(), T);
});

it("S06-A23 a hidden preset leaves the browse list and shows under Hidden; Hide saves hidden_presets, Unhide takes it out", async () => {
  const t = setup({}, { hidden_presets: ["true-natural"] });
  await openPresets();
  click(group("Utility"));
  await screen.findByRole("region", { name: "Utility" }, T);
  expect(screen.queryByRole("button", { name: /^True Natural/ })).toBeNull();
  click(group("Hidden (1)"));
  click(await row("True Natural"));
  click(screen.getByRole("button", { name: "Unhide" }));
  await waitFor(() => expect(t.named("settingsSet")[0]?.args).toEqual([{ key: "hidden_presets", value: [] }]), T);
  click(group("Hidden (0)"));
  click(group("Film colour"));
  click(await row("Cool Negative"));
  click(screen.getByRole("button", { name: "Hide" }));
  await waitFor(() => expect(t.named("settingsSet")[1]?.args).toEqual([{ key: "hidden_presets", value: ["cool-negative"] }]), T);
});

it("S06-A25 search matches name and category display name, ignoring case; no match says so", async () => {
  setup();
  await openPresets();
  await row("Cool Negative");
  const find = screen.getByLabelText("Find a preset (⌘F)");
  const names = () => within(screen.getByRole("region", { name: /^Search results/ })).getAllByRole("listitem").map((li) => li.textContent);
  fireEvent.change(find, { target: { value: "NEG" } });
  expect(names()).toEqual([expect.stringContaining("Cool Negative"), expect.stringContaining("Pastel Negative")]);
  fireEvent.change(find, { target: { value: "film" } });
  expect(names()).toHaveLength(2);
  fireEvent.change(find, { target: { value: "black & W" } });
  expect(names()).toEqual([expect.stringContaining("Mono Classic")]);
  fireEvent.change(find, { target: { value: "zzz" } });
  expect(screen.getByText("No preset found.")).toBeInTheDocument();
});

it("S06-A22 Delete asks with the usage count; Cancel deletes nothing; Delete removes the preset and reads the list again", async () => {
  const t = setup({ libraryPresetUsage: async () => 3, presetDelete: async () => null });
  await openPresets();
  click(group("Yours (1)"));
  click(await row("Warm Dusk"));
  const n0 = t.named("presetList").length;
  expect(screen.queryByRole("button", { name: "Update from photo" })).toBeNull();
  await screen.findByText("Used by 3 photos", undefined, T);
  click(screen.getByRole("button", { name: "Delete…" }));
  const dlg = await screen.findByRole("alertdialog", undefined, T);
  expect(dlg).toHaveTextContent("Used by 3 photos. They will be shown without it.");
  expect(within(dlg).getByRole("button", { name: "Cancel" })).toHaveFocus();
  click(within(dlg).getByRole("button", { name: "Cancel" }));
  expect(t.named("presetDelete")).toHaveLength(0);
  click(screen.getByRole("button", { name: "Delete…" }));
  click(within(await screen.findByRole("alertdialog", undefined, T)).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(t.named("presetDelete")[0]?.args).toEqual([{ id: "warm-dusk@1.0.0" }]), T);
  await waitFor(() => expect(t.named("presetList")).toHaveLength(n0 + 1), T);
});

it("S06 Needs a newer rawflow is greyed with text and cannot be shared; problems open in a dialog with their texts", async () => {
  const old = entry("old-look", "Old Look", "film-colour", { state: "NeedsNewer" });
  const bad = entry("true-natural", "true-natural", "utility", { state: { Problem: "E_PRESET_RESERVED_ID" } });
  setup({ presetList: async () => [COOL, old, bad] });
  await openPresets();
  click(await row("Old Look"));
  expect(screen.getAllByText(/Needs a newer rawflow/).length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: "Share…" })).toBeDisabled();
  click(screen.getByRole("button", { name: "⚠ Presets with problems (1)…" }));
  const dlg = await screen.findByRole("dialog", { name: "Presets with problems" }, T);
  expect(dlg).toHaveTextContent("The id true-natural belongs to a built-in preset, so this file was not loaded.");
  press({ key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("S10-A14 an image with no preset QR code: the import dialog shows the text and the list is unchanged", async () => {
  dialogs.open.mockResolvedValue("/x/photo.png");
  const t = setup({ shareImportPath: async () => Promise.reject(err("E_QR_NOT_FOUND", "x")) });
  await openPresets();
  await row("Cool Negative");
  const n0 = t.named("presetList").length;
  click(screen.getByRole("button", { name: "Import…" }));
  click(await screen.findByRole("tab", { name: "Choose file or QR image…" }, T));
  click(screen.getByRole("button", { name: "Choose file…" }));
  expect(await screen.findByText("⚠ No QR code was found in this image.", undefined, T)).toBeInTheDocument();
  expect(t.named("shareImportPath")[0]?.args).toEqual([{ path: "/x/photo.png" }]);
  expect(t.named("presetInstall")).toHaveLength(0);
  expect(t.named("presetList")).toHaveLength(n0);
});

it("S10 Presets view shelves: one row of chips in order, All first; with no photo selected Use on photo is off and says why", async () => {
  setup();
  await openPresets();
  await row("Cool Negative");
  const shelves = within(screen.getByRole("group", { name: "Preset shelves" })).getAllByRole("button").map((b) => b.textContent);
  expect(shelves.slice(0, 4)).toEqual(["All", "Yours (1)", "Favourites", "Film colour"]);
  expect(screen.getByRole("button", { name: "All" })).toHaveAttribute("aria-pressed", "true");
  click(await row("Cool Negative"));
  expect(screen.getByRole("button", { name: /^Cool Negative/ })).toHaveAttribute("aria-pressed", "true");
  const use = screen.getByRole("button", { name: "Use on photo" });
  expect(use).toBeDisabled();
  expect(use).toHaveAttribute("title", "Select a photo first");
});

it("S10 Presets view with a photo selected: cards are drawn on it and Use on photo commits the preset over its edit", async () => {
  const t = setup({
    libraryState: async () => ({ ...state, document: { Current: { v: 2, ops: [{ basic: { exposure_ev: 0.5 } }] } } }) as unknown as PhotoState,
    previewLookThumbs: async (r) => {
      const one = frame(r.request_id, SESSION);
      const out = new Uint8Array(one.byteLength * r.preset_ids.length);
      r.preset_ids.forEach((_, k) => out.set(new Uint8Array(one), k * one.byteLength));
      return out.buffer;
    },
  });
  click(await screen.findByRole("option", { name: "a.arw" }, T));
  await openPresets();
  await waitFor(() => expect(t.named("previewLookThumbs").length).toBeGreaterThan(0), T);
  expect(t.named("previewOpen")[0]?.args).toEqual([{ path: "/p/a.arw", wb: "as_shot" }]);
  expect(t.named("previewLookThumbs")[0]?.args[0]).toMatchObject({ session: SESSION, long_edge: 160 });
  expect((t.named("previewLookThumbs")[0]?.args[0] as { preset_ids: string[] }).preset_ids.length).toBeLessThanOrEqual(6);
  click(await row("Cool Negative"));
  const use = screen.getByRole("button", { name: "Use on photo" });
  await waitFor(() => expect(use).toBeEnabled(), T);
  click(use);
  await waitFor(() => expect(t.named("libraryCommit")).toHaveLength(1), T);
  expect(t.named("libraryCommit")[0]?.args[0]).toMatchObject({ hash: "h1", origin: "preset", reason: "Cool Negative — chosen by you" });
  expect(JSON.parse((t.named("libraryCommit")[0]?.args[0] as { doc_json: string }).doc_json)).toEqual({
    v: 2,
    ops: [{ basic: { exposure_ev: 0.5 } }],
    preset: "cool-negative@1.0.0",
    strength: 1,
  });
});

async function importCode(t: ReturnType<typeof setup>) {
  await openPresets();
  await row("Cool Negative");
  click(screen.getByRole("button", { name: "Import…" }));
  const box = await screen.findByLabelText("Paste an RF1. code here", undefined, T);
  fireEvent.change(box, { target: { value: "RF1.abc" } });
  click(screen.getByRole("button", { name: "Continue" }));
  await screen.findByRole("dialog", { name: 'Add "Night Teal"?' }, T);
  expect(t.named("shareFromCode")[0]?.args).toEqual([{ code: "RF1.abc" }]);
}

const importAnswers = (over: Partial<Commands> = {}): Partial<Commands> => ({
  shareFromCode: async () => '{"id":"night-teal"}',
  shareCredit: async () => credit(),
  presetInstall: async () => ({ Installed: { id: "night-teal" } }),
  ...over,
});

it("S06-A43 Cancel installs nothing; Add preset installs once and reads the list again", async () => {
  const t = setup(importAnswers());
  await importCode(t);
  const n0 = t.named("presetList").length;
  click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(t.named("presetInstall")).toHaveLength(0);

  click(screen.getByRole("button", { name: "Import…" }));
  fireEvent.change(await screen.findByLabelText("Paste an RF1. code here", undefined, T), { target: { value: "RF1.abc" } });
  click(screen.getByRole("button", { name: "Continue" }));
  const add = await screen.findByRole("button", { name: "Add preset" }, T);
  click(add);
  click(add);
  await waitFor(() => expect(t.named("presetInstall")).toHaveLength(1), T);
  expect(t.named("presetInstall")[0]?.args).toEqual([{ preset_json: '{"id":"night-teal"}', lut: null }]);
  await waitFor(() => expect(t.named("presetList")).toHaveLength(n0 + 1), T);
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("S06-A44 the credit shows authors, licence, lineage; an https link asks before opening; javascript: is plain text", async () => {
  const t = setup(importAnswers({ openExternal: async () => null }));
  await importCode(t);
  const dlg = screen.getByRole("dialog", { name: 'Add "Night Teal"?' });
  expect(dlg).toHaveTextContent("Moody teal night look.");
  expect(dlg).toHaveTextContent("By Ana R. (editor)");
  expect(dlg).toHaveTextContent("Licence: CC-BY-4.0");
  expect(dlg).toHaveTextContent("Not verified");
  expect(dlg).toHaveTextContent("Based on Teal & Amber by rawflow");
  expect(screen.getByText("javascript:alert(1)").closest("button")).toBeNull();
  click(screen.getByRole("button", { name: "https://example.org" }));
  const ask = await screen.findByRole("alertdialog", undefined, T);
  expect(ask).toHaveTextContent("Open https://example.org in your browser?");
  expect(t.named("openExternal")).toHaveLength(0);
  // Esc closes only the question, not the import dialog under it.
  press({ key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.getByRole("dialog", { name: 'Add "Night Teal"?' })).toBeInTheDocument();
  expect(t.named("openExternal")).toHaveLength(0);
  click(screen.getByRole("button", { name: "https://example.org" }));
  click(within(await screen.findByRole("alertdialog", undefined, T)).getByRole("button", { name: "Open" }));
  await waitFor(() => expect(t.named("openExternal")).toHaveLength(1), T);
  expect(t.named("openExternal")[0]?.args).toEqual([{ credit: credit(), author: 0, link: 0 }]);
});

it("S06 import errors show the S06 text inside the dialog and install nothing", async () => {
  const t = setup(importAnswers({ shareFromCode: async () => Promise.reject(err("E_SHARE_CORRUPT", "x")) }));
  await openPresets();
  await row("Cool Negative");
  click(screen.getByRole("button", { name: "Import…" }));
  fireEvent.change(await screen.findByLabelText("Paste an RF1. code here", undefined, T), { target: { value: "RF1.bad" } });
  click(screen.getByRole("button", { name: "Continue" }));
  expect(await screen.findByText("⚠ This code is damaged or is not a rawflow preset code. Copy it again in full.", undefined, T)).toBeInTheDocument();
  expect(t.named("presetInstall")).toHaveLength(0);
});

it("S06-A46 the Community row makes no request", async () => {
  const fetchSpy = vi.fn();
  vi.stubGlobal("fetch", fetchSpy);
  const t = setup();
  await openPresets();
  await row("Cool Negative");
  const before = t.calls.length;
  click(screen.getByText("Community — coming soon"));
  expect(t.calls).toHaveLength(before);
  expect(fetchSpy).not.toHaveBeenCalled();
});

it("S06 Share: the file tab saves through the chooser and asks before replacing; the answer retries with overwrite", async () => {
  dialogs.save.mockResolvedValue("/out/cool-negative.rawflowpreset");
  let n = 0;
  const t = setup({ shareExportPath: async () => (n++ === 0 ? Promise.reject(err("E_PRESET_IO", "x", { why: "exists" })) : null) });
  await openPresets();
  click(await row("Cool Negative"));
  click(screen.getByRole("button", { name: "Share…" }));
  await screen.findByRole("dialog", { name: 'Share "Cool Negative"' }, T);
  click(screen.getByRole("tab", { name: "File" }));
  click(screen.getByRole("button", { name: "Save file…" }));
  expect(await screen.findByText("⚠ A file with this name already exists.", undefined, T)).toBeInTheDocument();
  expect(t.named("shareExportPath")[0]?.args).toEqual([{ id: "cool-negative@1.0.0", path: "/out/cool-negative.rawflowpreset", kind: "File", overwrite: false }]);
  click(screen.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(t.named("shareExportPath")).toHaveLength(2), T);
  expect(t.named("shareExportPath")[1]?.args).toEqual([{ id: "cool-negative@1.0.0", path: "/out/cool-negative.rawflowpreset", kind: "File", overwrite: true }]);
  expect(await screen.findByText("✓ Saved /out/cool-negative.rawflowpreset", undefined, T)).toBeInTheDocument();
});

it("S06-A41 a QR that is too long says so in the tab; a preset with a LUT says to share it as a file", async () => {
  dialogs.save.mockResolvedValue("/out/q.png");
  const lut = entry("film-vivid-slide", "Film Vivid Slide", "film-colour", { has_lut: true });
  const t = setup({ presetList: async () => [COOL, lut], shareExportPath: async () => Promise.reject(err("E_SHARE_QR_TOO_LONG", "x")) });
  await openPresets();
  click(await row("Cool Negative"));
  click(screen.getByRole("button", { name: "Share…" }));
  click(await screen.findByRole("tab", { name: "QR code" }, T));
  click(screen.getByRole("button", { name: "Save image…" }));
  expect(await screen.findByText("⚠ This preset is too detailed for a QR code. Share the code or the file.", undefined, T)).toBeInTheDocument();
  expect(t.named("shareExportPath")[0]?.args).toEqual([{ id: "cool-negative@1.0.0", path: "/out/q.png", kind: { QrPng: { px: 768 } }, overwrite: false }]);
  click(screen.getByRole("button", { name: "Close" }));
  click(await row("Film Vivid Slide"));
  click(screen.getByRole("button", { name: "Share…" }));
  click(await screen.findByRole("tab", { name: "Code" }, T));
  expect(screen.getByText("Share this preset as a file.")).toBeInTheDocument();
});

async function openEdit() {
  fireEvent.doubleClick(await screen.findByRole("option", { name: "a.arw" }, T));
  const slider = await screen.findByLabelText("Exposure", undefined, T);
  await waitFor(() => expect(slider).toBeEnabled(), T);
}

it("S06-A26 hover or focus on a preset card in Edit renders it on the photo and commits nothing", async () => {
  const t = setup({}, { hidden_presets: ["mono-classic"], favourite_presets: ["pastel-negative"] });
  await openEdit();
  const shelves = within(screen.getByRole("group", { name: "Preset shelves" })).getAllByRole("button").map((b) => b.textContent);
  expect(shelves.slice(0, 2)).toEqual(["All", "Favourites"]);
  const panel = screen.getByRole("list", { name: "Presets" });
  expect(within(panel).queryByRole("button", { name: "Mono Classic" })).toBeNull();
  const cool = await within(panel).findByRole("button", { name: "Cool Negative" }, T);
  fireEvent.mouseEnter(cool);
  await waitFor(() => expect(t.named("previewHover")).toHaveLength(1), T);
  expect(t.named("previewHover")[0]?.args[0]).toMatchObject({ session: SESSION, preset_id: "cool-negative@1.0.0" });
  fireEvent.mouseLeave(cool);
  fireEvent.focus(cool);
  await waitFor(() => expect(t.named("previewHover")).toHaveLength(2), T);
  fireEvent.blur(cool);
  await new Promise((r) => setTimeout(r, 30));
  expect(t.named("libraryCommit")).toHaveLength(0);
  expect(t.named("libraryUndo")).toHaveLength(0);
});

it("S06 Save as preset in Edit: name and groups go to the preset-from-edit command, then one install; Cancel writes nothing", async () => {
  const t = setup({ presetFromEdit: async () => '{"id":"mine"}', presetInstall: async () => ({ Installed: { id: "mine" } }) }, { author_name: "Pranav" });
  await openEdit();
  const n0 = t.named("presetList").length;
  click(screen.getByRole("button", { name: "Save as preset…" }));
  const dlg = await screen.findByRole("dialog", { name: "Save as preset" }, T);
  expect(dlg).toHaveTextContent("Author: Pranav (change in Settings).");
  expect(within(dlg).getByRole("button", { name: "Save" })).toBeDisabled();
  click(within(dlg).getByRole("button", { name: "Cancel" }));
  expect(t.named("presetFromEdit")).toHaveLength(0);
  click(screen.getByRole("button", { name: "Save as preset…" }));
  const d2 = await screen.findByRole("dialog", { name: "Save as preset" }, T);
  fireEvent.change(within(d2).getByLabelText("Name"), { target: { value: "Warm Dusk" } });
  click(within(d2).getByRole("checkbox", { name: "Detail" }));
  click(within(d2).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(t.named("presetInstall")).toHaveLength(1), T);
  expect(t.named("presetFromEdit")[0]?.args[0]).toMatchObject({ source_preset_json: null, name: "Warm Dusk", groups: ["light", "colour", "effects"] });
  expect(t.named("presetInstall")[0]?.args).toEqual([{ preset_json: '{"id":"mine"}', lut: null }]);
  await waitFor(() => expect(t.named("presetList")).toHaveLength(n0 + 1), T);
});

it("S06 Edit panel Import… opens the import dialog; Share… is off until a preset is chosen", async () => {
  setup();
  await openEdit();
  expect(screen.getByRole("button", { name: "Share…" })).toBeDisabled();
  click(screen.getByRole("button", { name: "Import…" }));
  expect(await screen.findByRole("dialog", { name: "Import a preset" }, T)).toBeInTheDocument();
});

const jsonOf = (id: string) => JSON.stringify({ id, tags: id === "cool-negative" ? ["cinematic"] : [] });
const getAnswers = (over: Partial<Commands> = {}): Partial<Commands> => ({
  presetGet: async (r) => jsonOf(r.id.split("@")[0] ?? r.id),
  shareCredit: async () => credit({ name: "Cool Negative" }),
  ...over,
});

it("S06-A44 the detail shows the credit and lineage of the selected preset; rows say by author and licence; tags are searched", async () => {
  const t = setup(getAnswers());
  await openPresets();
  expect(await screen.findAllByText(/by Ana R\. · CC-BY-4\.0/, undefined, T)).toHaveLength(5);
  expect(t.named("presetGet").length).toBeGreaterThanOrEqual(5);
  click(await row("Cool Negative"));
  const detail = screen.getByRole("complementary", { name: "Preset detail" });
  expect(detail).toHaveTextContent("Licence: CC-BY-4.0");
  expect(detail).toHaveTextContent("Based on Teal & Amber by rawflow");
  fireEvent.change(screen.getByLabelText("Find a preset (⌘F)"), { target: { value: "CINEMA" } });
  const list = screen.getByRole("region", { name: /^Search results/ });
  expect(within(list).getAllByRole("listitem")).toHaveLength(1);
  expect(list).toHaveTextContent("Cool Negative");
});

it("S06 Share Code tab shows the code and Copy writes it to the clipboard; the QR tab shows the image and revokes its URL on close", async () => {
  const writeText = vi.fn(async () => {});
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  const make = vi.fn(() => "blob:qr");
  const revoke = vi.fn();
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: make, revokeObjectURL: revoke }));
  const t = setup(getAnswers({ shareToCode: async () => "RF1.xyz", shareQrPng: async () => new ArrayBuffer(8) }));
  await openPresets();
  click(await row("Cool Negative"));
  click(screen.getByRole("button", { name: "Share…" }));
  expect(await screen.findByText("RF1.xyz", undefined, T)).toBeInTheDocument();
  click(screen.getByRole("button", { name: "Copy code" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("RF1.xyz"), T);
  click(screen.getByRole("tab", { name: "QR code" }));
  expect(await screen.findByAltText("QR code for Cool Negative", undefined, T)).toHaveAttribute("src", "blob:qr");
  expect(t.named("shareQrPng")[0]?.args).toEqual([{ code: "RF1.xyz", px: 768 }]);
  click(screen.getByRole("button", { name: "Close" }));
  expect(revoke).toHaveBeenCalledWith("blob:qr");
});

it("S06 Save as preset with a preset on the photo passes its text as the source and the preset group", async () => {
  const t = setup(
    getAnswers({
      libraryState: async () => ({ ...state, document: { Current: { v: 2, preset: "cool-negative@1.0.0" } } }) as unknown as PhotoState,
      presetFromEdit: async () => '{"id":"mine"}',
      presetInstall: async () => ({ Installed: { id: "mine" } }),
    }),
  );
  await openEdit();
  await waitFor(() => expect(t.named("presetList").length).toBeGreaterThan(1), T);
  click(screen.getByRole("button", { name: "Save as preset…" }));
  const dlg = await screen.findByRole("dialog", { name: "Save as preset" }, T);
  fireEvent.change(within(dlg).getByLabelText("Name"), { target: { value: "Mine" } });
  const box = within(dlg).getByRole("checkbox", { name: "Current preset and its strength" });
  await waitFor(() => expect(box).toBeEnabled(), T);
  expect(box).toBeChecked();
  click(within(dlg).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(t.named("presetFromEdit")).toHaveLength(1), T);
  expect(t.named("presetGet")[0]?.args).toEqual([{ id: "cool-negative@1.0.0" }]);
  expect(t.named("presetFromEdit")[0]?.args[0]).toMatchObject({ source_preset_json: jsonOf("cool-negative"), groups: ["preset", "light", "colour", "detail", "effects"] });
});
