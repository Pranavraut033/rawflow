// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { App } from "../App";
import type { Commands } from "../bindings/commands";
import type { Folder } from "../bindings/Folder";
import type { Item } from "../bindings/Item";
import type { JobDone } from "../bindings/JobDone";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";

afterEach(cleanup);

const photo = (name: string, key: Item["key"], path: string): Item => ({
  key,
  path,
  name,
  kind: "raw",
  captured_at: null,
  rating: 0,
  flag: "none",
  edited: false,
  export_state: "left",
  offline: false,
});
const a = photo("a.arw", { Hash: "h1" }, "/p/a.arw");
const folder = (id: number, offline = false): Folder => ({ id, path: `/p${id}`, offline, photos: 1, pending: 0 });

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
    libraryQuery: async () => [a],
    libraryFolders: async () => [],
    localGet: async () => null,
    localSet: async () => null,
    settingsGet: async () => ({}),
    libraryThumbnail: async () => Promise.reject(new Error("no thumbnail")),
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

const firstQueryFolder = (t: ReturnType<typeof setup>) => (t.named("libraryQuery")[0]?.args[0] as { folder: number | null }).folder;

it("S09-A22 last_folder set to an added folder opens that folder", async () => {
  const t = setup({ localGet: async () => 3, libraryFolders: async () => [folder(3)] });
  await screen.findByRole("option", { name: "a.arw" });
  expect(firstQueryFolder(t)).toBe(3);
});

it("S09-A22 last_folder unset opens the empty state", async () => {
  const t = setup({ libraryQuery: async () => [] });
  expect(await screen.findByRole("button", { name: "Add folder…" })).toBeInTheDocument();
  expect(firstQueryFolder(t)).toBeNull();
});

it("S09-A22 an unplugged last_folder opens All folders with the folder shown offline", async () => {
  const t = setup({ localGet: async () => 3, libraryFolders: async () => [folder(3, true)] });
  await screen.findByRole("option", { name: "a.arw" });
  expect(firstQueryFolder(t)).toBeNull();
  expect(screen.getByRole("button", { name: "/p3 (offline)" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "All folders" })).toBeInTheDocument();
});

it("S09-A22 a last_folder naming a removed folder opens All folders", async () => {
  const t = setup({ localGet: async () => 9, libraryFolders: async () => [folder(3)] });
  await screen.findByRole("option", { name: "a.arw" });
  expect(firstQueryFolder(t)).toBeNull();
});

it("S10-A5 no folders: Add folder is shown and focused, no grid, no count", async () => {
  setup({ libraryQuery: async () => [] });
  const add = await screen.findByRole("button", { name: "Add folder…" });
  expect(add).toHaveFocus();
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(screen.queryByText(/\d+ photos?/)).toBeNull();
});

it("S10-A8 an offline folder is listed with its photos; a scan answering E_FOLDER_MISSING opens a dialog and removes nothing", async () => {
  const t = setup({
    localGet: async () => 3,
    libraryFolders: async () => [folder(3, true)],
    libraryScan: async () => Promise.reject({ code: "E_FOLDER_MISSING", message: "That folder is not there.", detail: null }),
  });
  await screen.findByRole("option", { name: "a.arw" });
  expect(screen.getByText(/offline/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Scan /p3" }));
  const dlg = await screen.findByRole("alertdialog");
  expect(dlg).toHaveTextContent("That folder is not there.");
  expect(t.calls.filter((c) => /remove/i.test(c.name))).toHaveLength(0);
  expect(screen.getByRole("option", { name: "a.arw" })).toBeInTheDocument();
});

it("S10-A1 Add folder sets last_folder at once, starts the scan, and tiles appear before job_done", async () => {
  let items: Item[] = [];
  const t = setup({
    libraryQuery: async () => items,
    libraryAddFolder: async () => 3,
    libraryScan: async () => 11,
  });
  fireEvent.click(await screen.findByRole("button", { name: "Add folder…" }));
  await waitFor(() => expect(t.named("libraryScan")).toHaveLength(1));
  const order = t.calls.map((c) => c.name);
  expect(order.indexOf("localSet")).toBeLessThan(order.indexOf("libraryScan"));
  expect(t.named("localSet")[0]?.args).toEqual([{ key: "last_folder", value: 3 }]);
  items = [a];
  act(() => t.events.emit("library_changed", { hashes: [], folders: true }));
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument(); // no job_done sent
});

it("S09-A39 job_progress and job_done before the scan answer returns its id close the progress", async () => {
  const t: ReturnType<typeof setup> = setup({
    libraryQuery: async () => [],
    libraryAddFolder: async () => 3,
    libraryScan: async () => {
      t.events.emit("job_progress", { kind: "scan", job: 9, done: 0, total: 0, current: null });
      t.events.emit("job_done", {
        kind: "scan",
        job: 9,
        result: { kind: "scan", value: { cancelled: false, pending: 0, unreadable: 0 } },
      } as unknown as JobDone);
      return 9;
    },
  });
  fireEvent.click(await screen.findByRole("button", { name: "Add folder…" }));
  await waitFor(() => expect(t.named("libraryScan")).toHaveLength(1));
  expect(await screen.findByText("Done: 0 new photos to read, 0 unreadable.")).toBeInTheDocument();
  expect(screen.queryByRole("progressbar")).toBeNull();
});

it("S09-A30 a file named like markup shows as text and creates no element", async () => {
  const evil = "<img src=x onerror=alert(1)>";
  setup({ libraryQuery: async () => [photo(evil, { Hash: "h2" }, "/p/evil.arw")] });
  const tile = await screen.findByRole("option");
  expect(tile).toHaveTextContent(evil);
  expect(document.querySelector("img[src='x']")).toBeNull();
  expect(tile.querySelectorAll("img")).toHaveLength(0);
});

it("S09-A15 three photo_hashed events swap the Pending keys and the selection survives", async () => {
  let items = ["a", "b", "c"].map((n) => photo(`${n}.arw`, { Pending: `/p/${n}.arw` }, `/p/${n}.arw`));
  const t = setup({ libraryQuery: async () => items });
  fireEvent.click(await screen.findByRole("option", { name: "b.arw" }));
  expect(screen.getByRole("option", { name: "b.arw" })).toHaveAttribute("aria-selected", "true");
  items = items.map((i, n) => ({ ...i, key: { Hash: `h${n}` } }));
  for (const [n, name] of ["a", "b", "c"].entries()) {
    act(() => t.events.emit("photo_hashed", { path: `/p/${name}.arw`, hash: `h${n}` }));
  }
  act(() => t.events.emit("library_changed", { hashes: ["h0", "h1", "h2"], folders: false }));
  await waitFor(() => expect(t.named("libraryQuery").length).toBeGreaterThan(1));
  await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(3));
  expect(screen.getByRole("option", { name: "b.arw" })).toHaveAttribute("aria-selected", "true");
  expect(screen.getAllByRole("option").filter((o) => o.getAttribute("aria-selected") === "true")).toHaveLength(1);
});
