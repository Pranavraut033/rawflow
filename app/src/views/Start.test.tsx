// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { App } from "../App";
import type { Commands } from "../bindings/commands";
import type { IpcError } from "../bindings/IpcError";
import type { MigrationReport } from "../bindings/MigrationReport";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const NEWER: IpcError = {
  code: "E_LIBRARY_NEWER",
  message: "This library was last used by a newer rawflow. Update rawflow to open it.",
  detail: null,
};
const BUSY: IpcError = { code: "E_LIBRARY_BUSY", message: "Another rawflow is using the library. Try again.", detail: null };
const IO: IpcError = {
  code: "E_LIBRARY_IO",
  message: "The library could not be read: disk error. Your photos are not affected.",
  detail: null,
};

function setup(answers: Partial<Commands>) {
  const mock = createCommandsMock({
    libraryQuery: async () => [],
    libraryFolders: async () => [],
    libraryMigrateV1: async () => 1,
    localGet: async () => null,
    localSet: async () => null,
    settingsGet: async () => ({ learning_mode: true }),
    ...answers,
  });
  const events = createEventsMock();
  const api: Api = { commands: mock.commands, events, pickFolder: async () => "/new", assetUrl: (p) => p };
  render(
    <ApiContext.Provider value={api}>
      <App />
    </ApiContext.Provider>,
  );
  const count = (name: keyof Commands) => mock.calls.filter((c) => c.name === name).length;
  const migrated = (value: MigrationReport) =>
    act(() => events.emit("job_done", { kind: "migrate", job: 1, result: { kind: "migrate", value } }));
  return { ...mock, events, count, migrated };
}

const report = (shoots: number, photos: number, skipped = 0): MigrationReport => ({
  shoots,
  photos,
  skipped: Array.from({ length: skipped }, (_, i) => ({ source: `v1-${i}.sqlite`, id: `r${i}`, why: "no hash" })),
  unreadable: [],
});

/** The workspace is not reachable: no tab, no Settings button, only what Start offers. */
const buttons = () => screen.queryAllByRole("button").map((b) => b.textContent);

it("S10-A1 first run: nothing found by the migration opens Library's empty state at once, Start draws no card", async () => {
  const t = setup({});
  await waitFor(() => expect(t.count("libraryMigrateV1")).toBe(1));
  expect(t.calls.find((c) => c.name === "libraryMigrateV1")?.args).toEqual([{ dry_run: false }]);
  expect(screen.queryByRole("progressbar")).toBeNull();
  t.migrated(report(0, 0));
  expect(await screen.findByRole("button", { name: /^From a folder/ })).toBeInTheDocument();
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
  // learning_mode is true in the settings Library opened with.
  expect(t.count("settingsGet")).toBeGreaterThan(0);
});

it("S10-A2 library at schema_version 2: S01's text and Quit only, no Retry, no workspace in the tab order", async () => {
  const t = setup({ libraryFolders: async () => Promise.reject(NEWER) });
  expect(await screen.findByText(NEWER.message)).toBeInTheDocument();
  expect(buttons()).toEqual(["Quit"]);
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  expect(screen.getByRole("button", { name: "Quit" })).toHaveFocus();
  expect(t.count("libraryMigrateV1")).toBe(0);
  expect(t.count("libraryQuery")).toBe(0);
});

it("S09-A19 a newer library gives the start screen with S01's text and Quit only", async () => {
  const quit = vi.spyOn(window, "close").mockImplementation(() => {});
  setup({ libraryFolders: async () => Promise.reject(NEWER) });
  expect(await screen.findByText(NEWER.message)).toBeInTheDocument();
  expect(buttons()).toEqual(["Quit"]);
  fireEvent.click(screen.getByRole("button", { name: "Quit" }));
  expect(quit).toHaveBeenCalledTimes(1);
});

it("S10-A3 E_LIBRARY_BUSY: text, Retry and Quit; after the lock is released Retry opens Library", async () => {
  let held = true;
  const t = setup({ libraryFolders: async () => (held ? Promise.reject(BUSY) : []) });
  expect(await screen.findByText(BUSY.message)).toBeInTheDocument();
  expect(buttons()).toEqual(["Retry", "Quit"]);
  expect(screen.getByRole("button", { name: "Retry" })).toHaveFocus();
  held = false;
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(t.count("libraryMigrateV1")).toBe(1));
  t.migrated(report(0, 0));
  expect(await screen.findByRole("button", { name: /^From a folder/ })).toBeInTheDocument();
});

it("S09-A20 busy library: S01's text, Retry and Quit; Retry after release opens the workspace; E_LIBRARY_IO shows its text", async () => {
  let held = true;
  const t = setup({ libraryFolders: async () => (held ? Promise.reject(BUSY) : []) });
  expect(await screen.findByText(BUSY.message)).toBeInTheDocument();
  expect(buttons()).toEqual(["Retry", "Quit"]);
  held = false;
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(t.count("libraryMigrateV1")).toBe(1));
  t.migrated(report(0, 0));
  expect(await screen.findByRole("button", { name: /^From a folder/ })).toBeInTheDocument();
  cleanup();

  setup({ libraryFolders: async () => Promise.reject(IO) });
  expect(await screen.findByText(IO.message)).toBeInTheDocument();
  expect(buttons()).toEqual(["Retry", "Quit"]);
});

it("S10-A4 migration progress 0 of 1 then 1, then the summary line; Continue opens Library", async () => {
  const t = setup({});
  await waitFor(() => expect(t.count("libraryMigrateV1")).toBe(1));
  act(() => t.events.emit("job_progress", { kind: "migrate", job: 1, done: 0, total: 1, current: null }));
  const bar = await screen.findByRole("progressbar");
  expect(bar).toHaveAttribute("aria-valuenow", "0");
  expect(bar).toHaveAttribute("aria-valuetext", "0 of 1");
  expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  act(() => t.events.emit("job_progress", { kind: "migrate", job: 1, done: 1, total: 1, current: null }));
  await waitFor(() => expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "1"));
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuetext", "1 of 1");
  t.migrated(report(5, 412, 2));
  const line = await screen.findByText((_, el) => el?.textContent === "Imported edits from 5 shoots (412 photos). 2 skipped — show details.");
  expect(line).toHaveAttribute("role", "status");
  expect(screen.getByRole("button", { name: "Continue" })).toHaveFocus();
  fireEvent.click(screen.getByRole("button", { name: "show details" }));
  expect(await screen.findByText("v1-1.sqlite r1: no hash")).toBeInTheDocument();
  fireEvent.keyDown(document, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  expect(await screen.findByRole("button", { name: /^From a folder/ })).toBeInTheDocument();
});

it("S09-A21 a migration that fails with E_LIBRARY_IO shows that text with Retry and Quit and opens no workspace", async () => {
  const t = setup({});
  await waitFor(() => expect(t.count("libraryMigrateV1")).toBe(1));
  act(() => t.events.emit("job_progress", { kind: "migrate", job: 1, done: 0, total: 1, current: null }));
  expect(await screen.findByRole("progressbar")).toBeInTheDocument();
  act(() => t.events.emit("job_failed", { kind: "migrate", job: 1, error: IO }));
  expect(await screen.findByText(IO.message)).toBeInTheDocument();
  expect(buttons()).toEqual(["Retry", "Quit"]);
  expect(screen.getByRole("button", { name: "Retry" })).toHaveFocus();
  expect(t.count("libraryQuery")).toBe(0);
  // The summary line of a finished run is S09-A21's other half (S10-A4).
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(t.count("libraryMigrateV1")).toBe(2));
});
