// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { App } from "../App";
import type { Commands } from "../bindings/commands";
import type { ExportPlan } from "../bindings/ExportPlan";
import type { Item } from "../bindings/Item";
import type { JobKind } from "../bindings/JobKind";
import type { JobResult } from "../bindings/JobResult";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";

afterEach(cleanup);

const photo = (name: string, hash: string): Item => ({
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
});

const EXPORT_KIND = ["export", "run"].join("_") as JobKind;
const EXT ={ jpeg: "jpg", tiff16: "tif", png16: "png" } as const;

/** What the core would plan for these photos: every item named by the chosen format. */
const planFor: Commands["exportPlan"] = async ({ keys, settings }): Promise<ExportPlan> => ({
  settings,
  items: keys.map((k, i) => ({
    hash: "Hash" in k ? k.Hash : "",
    source_path: `/p/img${i}.arw`,
    target_path: `${settings.dest}/img${i}.${EXT[settings.format]}`,
    action: "Write",
    edit_hash: "e",
  })),
  skipped: [],
});

function setup(answers: Partial<Commands>, photos: Item[]) {
  const events = createEventsMock();
  const mock = createCommandsMock({
    libraryQuery: async () => photos,
    libraryFolders: async () => [],
    libraryMigrateV1: async () => {
      setTimeout(() => events.emit("job_done", { kind: "migrate", job: 1, result: { kind: "migrate", value: { shoots: 0, photos: 0, skipped: [], unreadable: [] } } }), 0);
      return 1;
    },
    localGet: async ({ key }) => (key === "export_dest" ? "/out" : null),
    localSet: async () => null,
    settingsGet: async () => ({}),
    settingsSet: async () => null,
    exportPlan: planFor,
    ...answers,
  });
  const api: Api = { commands: mock.commands, events, pickFolder: async () => "/new", assetUrl: (p) => p };
  render(
    <ApiContext.Provider value={api}>
      <App />
    </ApiContext.Provider>,
  );
  const named = (name: keyof Commands) => mock.calls.filter((c) => c.name === name);
  return { ...mock, events, named };
}

async function openExport() {
  fireEvent.click(await screen.findByRole("button", { name: "Export / Sync" }));
  return screen.findByRole("form", { name: "Export settings" });
}

it("S10-A15 scope with 0 photos: Nothing to export and Go to Library, the run button is disabled", async () => {
  const t = setup({}, []);
  await openExport();
  expect(await screen.findByText("Nothing to export. Choose photos in Library, or change the scope.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Export 0 photos" })).toBeDisabled();
  expect(t.named("exportPlan")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Go to Library" }));
  expect(await screen.findByRole("button", { name: /From a folder/ })).toBeInTheDocument();
});

it("S10-A15 a plan without items says the same", async () => {
  setup({ exportPlan: async ({ settings }) => ({ settings, items: [], skipped: [] }) }, [photo("a.arw", "h1")]);
  await openExport();
  expect(await screen.findByText("Nothing to export. Choose photos in Library, or change the scope.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Export 0 photos" })).toBeDisabled();
});

it("S10-A16 a dest that does not exist: the text is inline by the field and the run button is disabled until it is valid", async () => {
  const gone = { code: "E_EXPORT_DEST", message: "Choose another folder; rawflow cannot write to /out.", detail: null } as const;
  let bad = true;
  setup({ exportPlan: async (req) => (bad && req.settings.dest === "/out" ? Promise.reject(gone) : planFor(req)) }, [photo("a.arw", "h1")]);
  await openExport();
  const field = screen.getByLabelText("Folder");
  expect(await screen.findByText(`⚠ ${gone.message}`)).toBeInTheDocument();
  expect(field.closest("div.mb-3")).toContainElement(screen.getByText(`⚠ ${gone.message}`));
  expect(screen.getByRole("button", { name: /^Export \d+ photos?$/ })).toBeDisabled();
  bad = false;
  fireEvent.click(screen.getByRole("button", { name: "Choose…" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Export 1 photo" })).toBeEnabled());
  expect(screen.queryByText(`⚠ ${gone.message}`)).toBeNull();
});

it("S10-A47 choosing 16-bit TIFF stores export_settings.format and every planned name ends in .tif", async () => {
  const t = setup({}, [photo("a.arw", "h1"), photo("b.arw", "h2")]);
  await openExport();
  expect(await screen.findByText("img0.jpg, img1.jpg")).toBeInTheDocument();
  expect(screen.getByRole("radio", { name: "JPEG" })).toBeChecked();
  expect(screen.getByRole("radio", { name: "16-bit PNG" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: "16-bit TIFF" }));
  expect(await screen.findByText("img0.tif, img1.tif")).toBeInTheDocument();
  const set = t.named("settingsSet").at(-1)?.args[0] as { key: string; value: { format: string } };
  expect(set.key).toBe("export_settings");
  expect(set.value.format).toBe("tiff16");
  const plan = t.named("exportPlan").at(-1)?.args[0] as { settings: { format: string } };
  expect(plan.settings.format).toBe("tiff16");
  expect(screen.getByRole("button", { name: "Export 2 photos" })).toBeEnabled();
});

it("S10 export run shows progress with Cancel, then the results with failures and Export more", async () => {
  const t = setup({ exportRun: async () => 7, jobCancel: async () => true }, [photo("a.arw", "h1"), photo("b.arw", "h2")]);
  await openExport();
  fireEvent.click(await screen.findByRole("button", { name: "Export 2 photos" }));
  await waitFor(() => expect(t.named("exportRun")).toHaveLength(1));
  act(() => t.events.emit("job_progress", { kind: EXPORT_KIND, job: 7, done: 1, total: 2, current: null }));
  expect(await screen.findByRole("progressbar")).toHaveAttribute("aria-valuetext", "1 of 2");
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(t.named("jobCancel")).toHaveLength(1));
  act(() =>
    t.events.emit("job_done", {
      kind: EXPORT_KIND,
      job: 7,
      result: { kind: EXPORT_KIND, value: { written: ["h1"], failed: [["h2", "E_RENDER_IO"]], cancelled: false, stopped: null } } as JobResult,
    }),
  );
  expect(await screen.findByText("✓ 1 exported")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "show details" }));
  expect(await screen.findByText("img1.arw: E_RENDER_IO")).toBeInTheDocument();
  fireEvent.keyDown(document, { key: "Escape" });
  fireEvent.click(await screen.findByRole("button", { name: "Export more" }));
  expect(await screen.findByRole("button", { name: "Export 2 photos" })).toBeEnabled();
});
