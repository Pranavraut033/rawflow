// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { App } from "../App";
import type { Commands } from "../bindings/commands";
import type { Folder } from "../bindings/Folder";
import type { Item } from "../bindings/Item";
import type { JobDone } from "../bindings/JobDone";
import type { Query } from "../bindings/Query";
import type { Trip } from "../bindings/Trip";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";
import { AppProvider } from "../state/app";
import { MergeTrip } from "./library/TripActions";
import { DEFAULT_SIZE, FALLBACK, metrics, windowOf } from "./library/virtual";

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

/** The photo tiles (the sort and rating menus have options too). */
const tiles = () => within(screen.getByRole("listbox", { name: "Photos" })).getAllByRole("option");

const firstQueryFolder =(t: ReturnType<typeof setup>) => (t.named("libraryQuery")[0]?.args[0] as { folder: number | null }).folder;

it("S09-A22 last_folder set to an added folder opens that folder", async () => {
  const t = setup({ localGet: async () => 3, libraryFolders: async () => [folder(3)] });
  await screen.findByRole("option", { name: "a.arw" });
  expect(firstQueryFolder(t)).toBe(3);
});

it("S09-A22 last_folder unset opens the empty state", async () => {
  const t = setup({ libraryQuery: async () => [] });
  expect(await screen.findByRole("button", { name: /^From a folder/ })).toBeInTheDocument();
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
  const add = await screen.findByRole("button", { name: /^From a folder/ });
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
  fireEvent.click(await screen.findByRole("button", { name: /^From a folder/ }));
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
  fireEvent.click(await screen.findByRole("button", { name: /^From a folder/ }));
  await waitFor(() => expect(t.named("libraryScan")).toHaveLength(1));
  expect(await screen.findByText("Done: 0 new photos to read, 0 unreadable.")).toBeInTheDocument();
  expect(screen.queryByRole("progressbar")).toBeNull();
});

it("S09-A30 a file named like markup shows as text and creates no element", async () => {
  const evil = "<img src=x onerror=alert(1)>";
  setup({ libraryQuery: async () => [photo(evil, { Hash: "h2" }, "/p/evil.arw")] });
  const tile = await screen.findByRole("option", { name: evil });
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
  await waitFor(() => expect(tiles()).toHaveLength(3));
  expect(screen.getByRole("option", { name: "b.arw" })).toHaveAttribute("aria-selected", "true");
  expect(tiles().filter((o) => o.getAttribute("aria-selected") === "true")).toHaveLength(1);
});

// ---- Phase 4: the full Library workspace ----

type T = ReturnType<typeof setup>;
const press = (init: KeyboardEventInit, target?: Element) => fireEvent.keyDown(target ?? document.activeElement ?? document.body, init);
const lastQuery = (t: T) => t.named("libraryQuery").at(-1)?.args[0] as Query;
const many = (n: number, mk: (i: number) => Item["key"] = (i) => ({ Hash: `h${i}` })) =>
  Array.from({ length: n }, (_, i) => photo(`p${i}.arw`, mk(i), `/p/p${i}.arw`));
const IPC = (code: string, message = code) => ({ code, message, detail: null });
const done = (job: number, kind: string, value: unknown) => ({ kind, job, result: { kind, value } }) as unknown as JobDone;
const EMPTY_BATCH = { changed: [], unchanged: [], skipped: [], cancelled: false };

it("S10-A6 a rating filter with no match says so; Show all clears it and the grid shows all photos", async () => {
  const t = setup({ libraryQuery: async (q) => (q.filter.min_rating >= 5 ? [] : [a]) });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.change(screen.getByRole("combobox", { name: "Minimum rating" }), { target: { value: "5" } });
  expect(await screen.findByText("No photo matches")).toBeInTheDocument();
  expect(lastQuery(t).filter.min_rating).toBe(5);
  fireEvent.click(screen.getByRole("button", { name: "Show all" }));
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
  expect(lastQuery(t).filter.min_rating).toBe(0);
  expect(screen.getByRole("combobox", { name: "Minimum rating" })).toHaveValue("0");
});

it("S10-A7 a folder inside an added folder opens a dialog with the error text and the folder list stays", async () => {
  const t = setup({
    libraryFolders: async () => [folder(3)],
    libraryAddFolder: async () => Promise.reject(IPC("E_FOLDER_NESTED", "That folder is inside one you already added.")),
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(screen.getByRole("button", { name: "Add folder…" }));
  expect(await screen.findByRole("alertdialog")).toHaveTextContent("That folder is inside one you already added.");
  expect(t.named("libraryScan")).toHaveLength(0);
  expect(t.named("localSet")).toHaveLength(0);
  expect(screen.getByRole("button", { name: "/p3" })).toBeInTheDocument();
  expect(screen.getByRole("option", { name: "a.arw" })).toBeInTheDocument();
});

it("S10-A9 a tile whose file cannot be read says 'cannot open' and keeps saying it after a re-read", async () => {
  const t = setup({ libraryThumbnail: async () => Promise.reject(IPC("E_FILE_UNREADABLE", "This file cannot be read.")) });
  expect(await screen.findByRole("option", { name: "a.arw, ⚠ Cannot open" })).toBeInTheDocument();
  expect(screen.getAllByText("⚠ Cannot open").length).toBeGreaterThan(0);
  act(() => t.events.emit("library_changed", { hashes: [], folders: false }));
  await waitFor(() => expect(t.named("libraryQuery").length).toBeGreaterThan(1));
  expect(await screen.findByRole("option", { name: "a.arw, ⚠ Cannot open" })).toBeInTheDocument();
});

it("S10-A33 keys: ← → move, 0–5 rate, P X U flag, ⌘A and ⇧⌘A select, ⌘O adds a folder, Enter and E open Edit, G comes back", async () => {
  const items = many(3);
  const t = setup({
    libraryQuery: async () => items,
    libraryAddFolder: async () => 3,
    libraryScan: async () => 11,
    librarySetRating: async () => null,
    librarySetFlag: async () => null,
  });
  await screen.findByRole("option", { name: "p0.arw" });
  await waitFor(() => expect(screen.getByRole("option", { name: "p0.arw" })).toHaveFocus());
  press({ key: "ArrowRight" });
  await waitFor(() => expect(screen.getByRole("option", { name: "p1.arw" })).toHaveFocus());
  press({ key: "ArrowLeft" });
  await waitFor(() => expect(screen.getByRole("option", { name: "p0.arw" })).toHaveFocus());
  press({ key: "ArrowRight" });
  await waitFor(() => expect(screen.getByRole("option", { name: "p1.arw" })).toHaveFocus());

  press({ key: "3" }); // nothing selected: the focused photo
  await waitFor(() => expect(t.named("librarySetRating")).toHaveLength(1));
  expect(t.named("librarySetRating")[0]?.args).toEqual([{ hash: "h1", rating: 3 }]);

  press({ key: "a", metaKey: true });
  expect(await screen.findByText("3 selected")).toBeInTheDocument();
  press({ key: "0" });
  press({ key: "p" });
  press({ key: "x" });
  press({ key: "u" });
  await waitFor(() => expect(t.named("librarySetFlag")).toHaveLength(9));
  expect(t.named("librarySetRating").slice(1).map((c) => c.args[0])).toEqual(items.map((i, n) => ({ hash: `h${n}`, rating: 0 })));
  expect(t.named("librarySetFlag").map((c) => (c.args[0] as { flag: string }).flag)).toEqual([...Array(3).fill("pick"), ...Array(3).fill("reject"), ...Array(3).fill("none")]);
  press({ key: "A", metaKey: true, shiftKey: true });
  expect(await screen.findByText("No photo selected")).toBeInTheDocument();

  press({ key: "o", metaKey: true });
  await waitFor(() => expect(t.named("libraryScan")).toHaveLength(1));
  expect(t.named("libraryAddFolder")[0]?.args).toEqual([{ path: "/new" }]);

  const tab = (name: string) => screen.getByRole("button", { name });
  press({ key: "Enter" }, screen.getByRole("option", { name: "p1.arw" }));
  await waitFor(() => expect(tab("Edit")).toHaveAttribute("aria-current", "page"));
  const strip = await screen.findByRole("listbox", { name: "Filmstrip" });
  expect(within(strip).getByRole("option", { name: "p1.arw" })).toHaveAttribute("aria-current", "true"); // the focused photo opened
  press({ key: "g" }, document.body);
  await waitFor(() => expect(tab("Library")).toHaveAttribute("aria-current", "page"));
  press({ key: "e" }, await screen.findByRole("option", { name: "p1.arw" }));
  await waitFor(() => expect(tab("Edit")).toHaveAttribute("aria-current", "page"));
});

it("S10-A41 with 1,000 photos at most the visible tiles plus 40 are mounted, before and after scrolling", async () => {
  setup({ libraryQuery: async () => many(1000) });
  await screen.findByRole("option", { name: "p0.arw" });
  const m = metrics(FALLBACK.width, DEFAULT_SIZE);
  const visible = windowOf(1000, m, 0, FALLBACK.height).visible;
  expect(visible).toBeGreaterThan(0);
  expect(tiles().length).toBeLessThanOrEqual(visible + 40);
  expect(tiles().length).toBeGreaterThan(visible);
  const scroller = screen.getByRole("listbox", { name: "Photos" }).parentElement as HTMLElement;
  fireEvent.scroll(scroller, { target: { scrollTop: 40 * m.rowH } });
  await screen.findByRole("option", { name: `p${40 * m.cols}.arw` });
  expect(screen.queryByRole("option", { name: "p0.arw" })).toBeNull();
  expect(tiles().length).toBeLessThanOrEqual(visible + 40);
});

it("S10-A49 keyboard: focus the first tile, Space, ⇧→ four times, 3 rates five; click, ⇧-click and ⌘-click give single, range and toggle", async () => {
  const t = setup({ libraryQuery: async () => many(8), librarySetRating: async () => null });
  const first = await screen.findByRole("option", { name: "p0.arw" });
  first.focus();
  press({ key: " " });
  for (let i = 0; i < 4; i++) {
    press({ key: "ArrowRight", shiftKey: true });
    await waitFor(() => expect(screen.getByRole("option", { name: `p${i + 1}.arw` })).toHaveFocus());
  }
  expect(await screen.findByText("5 selected")).toBeInTheDocument();
  press({ key: "3" });
  await waitFor(() => expect(t.named("librarySetRating")).toHaveLength(5));
  expect(t.named("librarySetRating").map((c) => c.args[0])).toEqual([0, 1, 2, 3, 4].map((n) => ({ hash: `h${n}`, rating: 3 })));

  const on = () => tiles().filter((o) => o.getAttribute("aria-selected") === "true").map((o) => o.getAttribute("aria-label"));
  const tile = (n: number) => screen.getByRole("option", { name: `p${n}.arw` });
  fireEvent.click(tile(2));
  expect(on()).toEqual(["p2.arw"]);
  fireEvent.click(tile(5), { shiftKey: true });
  expect(on()).toEqual(["p2.arw", "p3.arw", "p4.arw", "p5.arw"]);
  fireEvent.click(tile(7), { metaKey: true });
  expect(on()).toEqual(["p2.arw", "p3.arw", "p4.arw", "p5.arw", "p7.arw"]);
  fireEvent.click(tile(3), { metaKey: true });
  expect(on()).toEqual(["p2.arw", "p4.arw", "p5.arw", "p7.arw"]);
});

it("S10-A50 ⌘A then 3 on 20 pending photos hashes them one at a time, waits on E_JOB_BUSY, shows spinners after 200 ms and rates all 20", async () => {
  const items = many(20, (i) => ({ Pending: `/p/p${i}.arw` }));
  let refused = false;
  let next = 100;
  let running = 0;
  let overlap = 0;
  const hashes: string[] = [];
  const t: T = setup({
    libraryQuery: async () => items,
    librarySetRating: async () => null,
    libraryEnsureHashed: async ({ path }) => {
      if (!refused) {
        refused = true;
        return Promise.reject(IPC("E_JOB_BUSY", "This is already running."));
      }
      const job = next++;
      overlap = Math.max(overlap, ++running);
      hashes.push(path);
      setTimeout(() => {
        running--;
        t.events.emit("job_done", done(job, "ensure_hashed", `h-${path}`));
      }, 20);
      return job;
    },
  });
  const grid = await screen.findByRole("listbox", { name: "Photos" });
  within(grid).getAllByRole("option")[0].focus();
  press({ key: "a", metaKey: true });
  expect(await screen.findByText("20 selected", {}, { timeout: 4000 })).toBeInTheDocument();
  press({ key: "3" });
  expect(screen.queryAllByText("⟳ Working…")).toHaveLength(0); // not before 200 ms
  await waitFor(() => expect(t.named("libraryEnsureHashed")).toHaveLength(1));
  expect((await screen.findAllByText("⟳ Working…", {}, { timeout: 4000 })).length).toBe(20);
  expect(t.named("libraryEnsureHashed")).toHaveLength(1); // refused: waiting for the next job_done
  act(() => t.events.emit("job_done", done(77, "paste_batch", EMPTY_BATCH)));
  await waitFor(() => expect(t.named("librarySetRating")).toHaveLength(20), { timeout: 4000 });
  expect(overlap).toBe(1);
  expect(hashes).toEqual(items.map((i) => i.path));
  expect(t.named("librarySetRating").map((c) => c.args[0])).toEqual(items.map((i) => ({ hash: `h-${i.path}`, rating: 3 })));
  expect(screen.getByRole("alert")).toHaveTextContent("");
  expect(screen.queryByText(/Could not read/)).toBeNull();
  await waitFor(() => expect(screen.queryAllByText("⟳ Working…")).toHaveLength(0));
});

it("S10-A52 an unreadable pending file drops its queued rating, the tile says Unreadable and one toast names '1 photo'", async () => {
  const items = [photo("a.arw", { Pending: "/p/a.arw" }, "/p/a.arw"), photo("b.arw", { Hash: "h2" }, "/p/b.arw")];
  const t = setup({
    libraryQuery: async () => items,
    libraryEnsureHashed: async () => Promise.reject(IPC("E_FILE_UNREADABLE", "This file cannot be read.")),
    librarySetRating: async () => null,
  });
  fireEvent.click(await screen.findByRole("option", { name: "a.arw" }));
  press({ key: "3" });
  press({ key: "4" }); // queued behind the first
  expect(await screen.findByRole("option", { name: "a.arw, ⚠ Unreadable" })).toBeInTheDocument();
  expect(await screen.findByText(/Could not read 1 photo/)).toBeInTheDocument();
  await new Promise((r) => setTimeout(r, 300)); // past the 200 ms spinner delay
  expect(t.named("librarySetRating")).toHaveLength(0);
  expect(t.named("libraryEnsureHashed")).toHaveLength(1);
  expect(screen.getByRole("option", { name: "a.arw, ⚠ Unreadable" })).toBeInTheDocument(); // no spinner left behind
  expect(screen.queryByText("⟳ Working…")).toBeNull();
});

it("smart lists query edited no, and edited yes with export left or changed; Suggested rejects starts empty with its hint", async () => {
  const t = setup({});
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(screen.getByRole("button", { name: "Not yet edited" }));
  await waitFor(() => expect(lastQuery(t).filter).toMatchObject({ edited: false, export: null }));
  expect(screen.getByRole("button", { name: "Not yet edited" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Edited, not exported" }));
  await waitFor(() => expect(lastQuery(t).filter).toMatchObject({ edited: true, export: ["left", "changed"] }));
  expect(screen.getByRole("button", { name: "Edited" })).toBeDisabled(); // the list sets that term itself
  fireEvent.click(screen.getByRole("button", { name: "Suggested rejects" }));
  expect(await screen.findByText("Run Cull on a card import to get suggestions.")).toBeInTheDocument();
  expect(screen.queryByRole("option", { name: "a.arw" })).toBeNull();
});

it("filter chips are toggle buttons that map to the query and combine with AND; sort and order map too", async () => {
  const t = setup({});
  await screen.findByRole("option", { name: "a.arw" });
  const chip = (name: string) => screen.getByRole("button", { name });
  for (const name of ["Kept", "Rejected", "Edited", "Exported"]) {
    expect(chip(name)).toHaveAttribute("aria-pressed", "false");
    expect(chip(name)).not.toHaveTextContent(/\d/); // no counts (PLAN entry 100)
  }
  fireEvent.click(chip("Rating ≥ 3"));
  await waitFor(() => expect(lastQuery(t).filter.min_rating).toBe(3));
  expect(chip("Rating ≥ 3")).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(chip("Rating ≥ 3"));
  await waitFor(() => expect(lastQuery(t).filter.min_rating).toBe(0));
  fireEvent.click(chip("Kept"));
  await waitFor(() => expect(lastQuery(t).filter.flags).toEqual(["pick"]));
  fireEvent.click(chip("Rejected"));
  await waitFor(() => expect(lastQuery(t).filter.flags).toEqual(["pick", "reject"]));
  fireEvent.click(chip("Edited"));
  fireEvent.click(chip("Exported"));
  fireEvent.change(screen.getByRole("combobox", { name: "Minimum rating" }), { target: { value: "3" } });
  await waitFor(() => expect(lastQuery(t).filter).toEqual({ min_rating: 3, flags: ["pick", "reject"], edited: true, export: ["exported"], kinds: null, offline: null }));
  expect(chip("Edited")).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(chip("Kept"));
  await waitFor(() => expect(lastQuery(t).filter.flags).toEqual(["reject"]));
  fireEvent.change(screen.getByRole("combobox", { name: "Sort by" }), { target: { value: "name" } });
  await waitFor(() => expect(lastQuery(t)).toMatchObject({ sort: "name", descending: false }));
  fireEvent.change(screen.getByRole("combobox", { name: "Sort order" }), { target: { value: "down" } });
  await waitFor(() => expect(lastQuery(t)).toMatchObject({ sort: "name", descending: true }));
  expect(screen.getByRole("slider", { name: "Size" })).toBeInTheDocument();
});

it("the hash loop sends the tiles on screen as visible, loops until nothing is pending and reads the library once per call", async () => {
  let left = ["/p/p0.arw", "/p/p1.arw", "/p/p2.arw"];
  let calls = 0;
  const t: T = setup({
    libraryQuery: async () => many(3).map((i) => (left.includes(i.path as string) ? { ...i, key: { Pending: i.path as string } } : i)),
    libraryFolders: async () => [{ ...folder(1), photos: 3, pending: left.length }],
    libraryHashPending: async () => {
      const job = 50 + calls++;
      const n = calls === 1 ? 2 : 1;
      setTimeout(() => {
        for (const p of left.slice(0, n)) t.events.emit("photo_hashed", { path: p, hash: `h-${p}` });
        left = left.slice(n);
        t.events.emit("job_done", done(job, "hash_pending", { hashed: n, failed: [], cancelled: false }));
      }, 5);
      return job;
    },
  });
  await waitFor(() => expect(t.named("libraryHashPending")).toHaveLength(2), { timeout: 3000 });
  expect(t.named("libraryHashPending")[0]?.args).toEqual([{ max_files: 200, visible: ["/p/p0.arw", "/p/p1.arw", "/p/p2.arw"] }]);
  await waitFor(() => expect(t.named("libraryQuery")).toHaveLength(3)); // the first read and one per call
  await new Promise((r) => setTimeout(r, 400)); // no third call, no more reads
  expect(t.named("libraryHashPending")).toHaveLength(2);
  expect(t.named("libraryQuery")).toHaveLength(3);
  expect(await screen.findByText("Read 3 photos.")).toBeInTheDocument();
});

it("the hash loop stops when a call is cancelled and when a call hashes nothing", async () => {
  const t: T = setup({
    libraryQuery: async () => many(2, (i) => ({ Pending: `/p/p${i}.arw` })),
    libraryHashPending: async () => {
      setTimeout(() => t.events.emit("job_done", done(60, "hash_pending", { hashed: 0, failed: [["/p/p0.arw", "E_FILE_UNREADABLE"]], cancelled: false })));
      return 60;
    },
  });
  await waitFor(() => expect(t.named("libraryHashPending")).toHaveLength(1));
  expect(await screen.findByText("⚠ 1 photo could not be read.")).toHaveAttribute("role", "alert");
  await new Promise((r) => setTimeout(r, 300));
  expect(t.named("libraryHashPending")).toHaveLength(1);
});

it("the hash loop stops after a cancelled call even with photos left", async () => {
  const t: T = setup({
    libraryQuery: async () => many(5, (i) => ({ Pending: `/p/p${i}.arw` })),
    libraryHashPending: async () => {
      setTimeout(() => t.events.emit("job_done", done(61, "hash_pending", { hashed: 2, failed: [], cancelled: true })));
      return 61;
    },
  });
  await waitFor(() => expect(t.named("libraryHashPending")).toHaveLength(1));
  await new Promise((r) => setTimeout(r, 300));
  expect(t.named("libraryHashPending")).toHaveLength(1);
});

it("Library and Edit share one selection: three selected in Library are 'Apply to 3 selected' in Edit", async () => {
  setup({ libraryQuery: async () => many(4) });
  fireEvent.click(await screen.findByRole("option", { name: "p0.arw" }));
  fireEvent.click(screen.getByRole("option", { name: "p2.arw" }), { shiftKey: true });
  press({ key: "Enter" }, screen.getByRole("option", { name: "p0.arw" }));
  expect(await screen.findByRole("button", { name: "Apply to 3 selected" })).toBeInTheDocument();
});

it("states: while a scan has found nothing yet the grid says it is looking", async () => {
  const t = setup({ libraryQuery: async () => [], libraryFolders: async () => [folder(3)] });
  await screen.findByText("No photos here. Choose another folder.");
  act(() => t.events.emit("job_progress", { kind: "scan", job: 9, done: 0, total: 0, current: null }));
  expect(await screen.findByText("Looking for photos…")).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toBeInTheDocument();
});

it("states: a folder without photos says so, keeps the folder list and offers Add folder", async () => {
  setup({ libraryQuery: async () => [], libraryFolders: async () => [folder(3)] });
  expect(await screen.findByText("No photos here. Choose another folder.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Add folder…" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "/p3" })).toBeInTheDocument();
  expect(screen.getByText("0 photos")).toBeInTheDocument();
});

it("an offline folder shows a warning icon, the word offline and its photo count", async () => {
  setup({ libraryFolders: async () => [{ ...folder(3, true), photos: 42 }] });
  await screen.findByRole("option", { name: "a.arw" });
  const row = screen.getByRole("button", { name: "/p3 (offline)" }).closest("li") as HTMLElement;
  expect(within(row).getByText("⚠")).toHaveAttribute("aria-hidden", "true");
  expect(within(row).getByText("42")).toBeInTheDocument();
});

it("Export… opens Export with the selection, else the photos shown", async () => {
  const items = many(3);
  const plan = { settings: {}, items: [], skipped: [] };
  const t = setup({ libraryQuery: async () => items, exportPlan: async () => plan as never, localGet: async (r) => (r.key === "export_dest" ? "/out" : null) });
  fireEvent.click(await screen.findByRole("option", { name: "p1.arw" }));
  fireEvent.click(screen.getByRole("option", { name: "p2.arw" }), { shiftKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Export…" }));
  await waitFor(() => expect(t.named("exportPlan")).toHaveLength(1));
  expect((t.named("exportPlan")[0]?.args[0] as { keys: unknown }).keys).toEqual([{ Hash: "h1" }, { Hash: "h2" }]);
  fireEvent.click(screen.getByRole("button", { name: "Back" }));
  await screen.findByRole("option", { name: "p0.arw" });
  press({ key: "A", metaKey: true, shiftKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Export…" }));
  await waitFor(() => expect(t.named("exportPlan")).toHaveLength(2));
  expect((t.named("exportPlan")[1]?.args[0] as { keys: unknown }).keys).toEqual([{ Hash: "h0" }, { Hash: "h1" }, { Hash: "h2" }]);
});

it("the selection panel: Auto look runs the batch on the selection and Undo reverts it", async () => {
  const items = many(3);
  const report = { changed: [["h0", 2], ["h1", 2]], unchanged: [], skipped: [[{ Hash: "h2" }, "E_DOC_NEWER"]], cancelled: false };
  const t = setup({
    libraryQuery: async () => items,
    workflowAutoBatch: async () => 4,
    libraryUndoBatch: async () => ({ changed: [["h0", 1], ["h1", 1]], unchanged: [], skipped: [], cancelled: false }),
  });
  fireEvent.click(await screen.findByRole("option", { name: "p0.arw" }));
  fireEvent.click(screen.getByRole("option", { name: "p2.arw" }), { shiftKey: true });
  expect(screen.getByText("3 selected")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Auto look" }));
  await waitFor(() => expect(t.named("workflowAutoBatch")).toHaveLength(1));
  expect(t.named("workflowAutoBatch")[0]?.args).toEqual([{ targets: [{ Hash: "h0" }, { Hash: "h1" }, { Hash: "h2" }] }]);
  act(() => t.events.emit("job_done", done(4, "auto_batch", report)));
  expect(await screen.findByText("Auto applied to 2 photos. 1 skipped")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "show details" }));
  expect(await screen.findByRole("dialog")).toHaveTextContent("p2.arw: its edit is from a newer version");
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await waitFor(() => expect(t.named("libraryUndoBatch")).toHaveLength(1));
  expect(t.named("libraryUndoBatch")[0]?.args).toEqual([{ done: report.changed }]);
});

it("the info card shows the focused photo's size, time, ISO, focal length and export state", async () => {
  const meta = { captured_at: "2026-10-12 18:42", width: 6000, height: 4000, iso: 100, focal_mm: 35 } as never;
  setup({ libraryMetadata: async () => meta });
  fireEvent.click(await screen.findByRole("option", { name: "a.arw" }));
  const card = await screen.findByRole("region", { name: "Info" });
  await waitFor(() => expect(card).toHaveTextContent("a.arw · 24 MP"));
  expect(card).toHaveTextContent("2026-10-12 18:42");
  expect(card).toHaveTextContent("ISO 100 · 35 mm");
  expect(card).toHaveTextContent("Not exported");
});

// ---- Phase 4 leftovers: remove folder, offline help line, edited thumbnails ----

const removeButton = (path: string) => screen.getByRole("button", { name: `Remove ${path} from library…` });

it("S04-9 Remove from library… opens a confirm with focus on Cancel; Esc cancels and nothing is called", async () => {
  const t = setup({ libraryFolders: async () => [folder(3)], libraryRemoveFolder: async () => null });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(removeButton("/p3"));
  const dlg = await screen.findByRole("alertdialog", { name: "Remove /p3 from the library?" });
  expect(dlg).toHaveTextContent("The photos stay in the folder and their edits are kept; adding the folder again brings them back.");
  expect(within(dlg).getByRole("button", { name: "Cancel" })).toHaveFocus();
  press({ key: "Escape" }, document.activeElement as Element);
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(t.named("libraryRemoveFolder")).toHaveLength(0);
});

it("S04-9 Remove calls libraryRemoveFolder once and the folder list updates; another folder stays current", async () => {
  let folders = [folder(3), folder(4)];
  const t = setup({
    localGet: async () => 4,
    libraryFolders: async () => folders,
    libraryRemoveFolder: async (id) => {
      folders = folders.filter((f) => f.id !== id);
      return null;
    },
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(removeButton("/p3"));
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "/p3" })).toBeNull());
  expect(t.named("libraryRemoveFolder").map((c) => c.args[0])).toEqual([3]);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.getByRole("button", { name: "/p4" })).toHaveAttribute("aria-pressed", "true");
});

it("S04-9 removing the current folder goes to All folders", async () => {
  let folders = [folder(3)];
  const t = setup({
    localGet: async () => 3,
    libraryFolders: async () => folders,
    libraryRemoveFolder: async () => {
      folders = [];
      return null;
    },
  });
  await screen.findByRole("option", { name: "a.arw" });
  expect(firstQueryFolder(t)).toBe(3);
  fireEvent.click(removeButton("/p3"));
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(lastQuery(t).folder).toBeNull());
  expect(screen.getByRole("button", { name: "All folders" })).toHaveAttribute("aria-pressed", "true");
});

it("S04-9 E_JOB_BUSY keeps the folder and shows the error text in the dialog", async () => {
  const t = setup({
    localGet: async () => 3,
    libraryFolders: async () => [folder(3)],
    libraryRemoveFolder: async () => Promise.reject(IPC("E_JOB_BUSY", "A scan of this folder is still running.")),
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(removeButton("/p3"));
  const dlg = await screen.findByRole("alertdialog");
  fireEvent.click(within(dlg).getByRole("button", { name: "Remove" }));
  expect(await within(dlg).findByRole("alert")).toHaveTextContent("A scan of this folder is still running.");
  expect(screen.getByRole("button", { name: "/p3" })).toBeInTheDocument();
  expect(firstQueryFolder(t)).toBe(3);
  expect(lastQuery(t).folder).toBe(3);
});

it("S10-A8 an offline folder's photos make the help line say to reconnect the drive", async () => {
  setup({ libraryQuery: async () => [{ ...a, offline: true }], libraryFolders: async () => [folder(3, true)] });
  await screen.findByRole("option", { name: /a\.arw/ });
  expect(await screen.findByText("Reconnect the drive to see changes; its photos are shown as last known.")).toBeInTheDocument();
});

it("an online library keeps the default help line", async () => {
  setup({});
  await screen.findByRole("option", { name: "a.arw" });
  expect(screen.queryByText(/Reconnect the drive/)).toBeNull();
});

it("PLAN-102 library_changed naming one hash asks again for that mounted tile's edited thumbnail only", async () => {
  const items = [
    { ...photo("a.arw", { Hash: "h1" }, "/p/a.arw"), edited: true },
    { ...photo("b.arw", { Hash: "h2" }, "/p/b.arw"), edited: true },
  ];
  const t = setup({ libraryQuery: async () => items, libraryThumbnail: async () => "/t.jpg" });
  await screen.findByRole("option", { name: /a\.arw/ });
  const edited = (h: string) =>
    t.named("libraryThumbnail").filter((c) => JSON.stringify(c.args[0]) === JSON.stringify({ key: { Hash: h }, kind: "edited" })).length;
  await waitFor(() => expect([edited("h1"), edited("h2")]).toEqual([1, 1]));
  act(() => t.events.emit("library_changed", { hashes: ["h1"], folders: false }));
  await waitFor(() => expect(edited("h1")).toBe(2));
  await waitFor(() => expect(t.named("libraryQuery").length).toBeGreaterThan(1)); // the debounced re-read has run
  expect(edited("h1")).toBe(2);
  expect(edited("h2")).toBe(1);
});

it("first run: 'Bring in a shoot' offers an SD card and a folder; From an SD card opens Card", async () => {
  setup({ libraryQuery: async () => [] });
  expect(await screen.findByRole("heading", { name: "Bring in a shoot" })).toBeInTheDocument();
  const folderChoice = screen.getByRole("button", { name: "From a folder" });
  expect(folderChoice).toHaveAccessibleDescription("Photos already on this Mac");
  expect(folderChoice).toHaveFocus();
  expect(screen.getByRole("button", { name: "From an SD card" })).toHaveAccessibleDescription("Import, pick, back up, free the card");
  fireEvent.click(screen.getByRole("button", { name: /^From an SD card/ }));
  expect(await screen.findByRole("heading", { name: "Card" })).toBeInTheDocument();
});

it("first run: the learning-mode switch is on unless the setting is false, and saves a change", async () => {
  const t = setup({ libraryQuery: async () => [], settingsSet: async () => null });
  const sw = await screen.findByRole("switch", { name: "Explain things as I go (learning mode)" });
  expect(sw).toBeChecked();
  fireEvent.click(sw);
  await waitFor(() => expect(t.named("settingsSet").at(-1)?.args).toEqual([{ key: "learning_mode", value: false }]));
  await waitFor(() => expect(sw).not.toBeChecked());
  cleanup();
  setup({ libraryQuery: async () => [], settingsGet: async () => ({ learning_mode: false }) });
  expect(await screen.findByRole("switch", { name: /learning mode/ })).not.toBeChecked();
});

it("first run: a refused learning-mode change keeps the switch and says why", async () => {
  setup({ libraryQuery: async () => [], settingsSet: async () => Promise.reject({ code: "E_SETTINGS_IO", message: "Settings could not be saved.", detail: null }) });
  const sw = await screen.findByRole("switch", { name: /learning mode/ });
  fireEvent.click(sw);
  expect(await screen.findByText("⚠ Settings could not be saved.")).toHaveAttribute("role", "alert");
  expect(sw).toBeChecked();
});

it("a tile's pill rows stay one line and its accessible name still lists every state", async () => {
  const busy = { ...a, rating: 4, flag: "pick" as const, edited: true, export_state: "changed" as const, offline: true };
  setup({ libraryQuery: async () => [busy] });
  const tile = await screen.findByRole("option", { name: /^a\.arw/ });
  expect(tile).toHaveAccessibleName("a.arw, ★ 4, ✓ Kept, ✎ Edited, ↻ Changed since export, ⚠ Offline");
  const rows = tile.querySelectorAll("[data-slot]");
  expect(rows).toHaveLength(2);
  for (const row of rows) {
    expect(row).toHaveClass("flex-nowrap", "overflow-hidden");
    expect(row).not.toHaveClass("flex-wrap");
  }
  expect(tile.querySelector('[data-slot="pipeline"]')).toHaveTextContent("✎ Edited↻ Changed since export");
  expect(tile.querySelector('[data-slot="cull"]')).toHaveTextContent("★ 4✓ Kept⚠ Offline");
});

it("a card run left unfinished shows its step above the grid; Continue goes back to the same step", async () => {
  setup({});
  await screen.findByRole("option", { name: "a.arw" });
  expect(screen.queryByText(/Card import in progress/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Import from card…" }));
  fireEvent.click(await screen.findByRole("button", { name: /^2 Cull/ }));
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await screen.findByRole("option", { name: "a.arw" });
  expect(screen.getByText("Card import in progress · step 2 of 4: Cull")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  expect(await screen.findByRole("heading", { name: "Card" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /^2 Cull/ })).toHaveAttribute("aria-current", "step");
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  fireEvent.click(await screen.findByRole("button", { name: "Dismiss" }));
  expect(screen.queryByText(/Card import in progress/)).toBeNull();
});

it("a Card opened and left untouched on its first step shows no in-progress bar", async () => {
  setup({});
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(screen.getByRole("button", { name: "Import from card…" }));
  await screen.findByRole("heading", { name: "Card" });
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await screen.findByRole("option", { name: "a.arw" });
  expect(screen.queryByText(/Card import in progress/)).toBeNull();
});

// ---- S13 §3.7 item 3: trips in the rail ----

const LISBON: Trip = { name: "Lisbon", dir: "/p3", folder: 3 };
const PORTO: Trip = { name: "Porto", dir: "/p4", folder: 4 };
const tripMenu = (name: string) => screen.getByRole("button", { name: `Trip actions for ${name}` });

it("S13-A7 a trip folder has a ⋯ menu with Rename… and Merge into…; a plain folder has none; Esc closes it", async () => {
  setup({ localGet: async () => 3, libraryFolders: async () => [folder(3), folder(5)], libraryTrips: async () => [LISBON] });
  await screen.findByRole("option", { name: "a.arw" });
  const more = await screen.findByRole("button", { name: "Trip actions for Lisbon" });
  expect(screen.queryAllByRole("button", { name: /^Trip actions for/ })).toHaveLength(1); // /p5 is not a trip
  expect(more).toHaveAttribute("aria-haspopup", "menu");
  fireEvent.click(more);
  const menu = screen.getByRole("menu", { name: "Trip actions for Lisbon" });
  const items = within(menu).getAllByRole("menuitem");
  expect(items.map((i) => i.textContent)).toEqual(["Rename…", "Merge into…"]);
  expect(items[0]).toHaveFocus();
  fireEvent.keyDown(items[0] as Element, { key: "ArrowDown" });
  expect(items[1]).toHaveFocus();
  fireEvent.keyDown(items[1] as Element, { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(more).toHaveFocus();
  fireEvent.contextMenu(screen.getByRole("button", { name: "/p3" })); // the row's context menu is the same menu
  expect(screen.getByRole("menu", { name: "Trip actions for Lisbon" })).toBeInTheDocument();
  fireEvent.pointerDown(screen.getByRole("button", { name: "All folders" })); // a press elsewhere closes it
  expect(screen.queryByRole("menu")).toBeNull();
});

it("S13-A7 Rename…: Enter saves through the rename command and follows the renamed folder; Esc cancels with no call", async () => {
  let trips = [LISBON];
  let folders = [folder(3)];
  const t = setup({
    localGet: async () => 3,
    libraryFolders: async () => folders,
    libraryTrips: async () => trips,
    libraryTripRename: async ({ to }) => {
      folders = [{ ...folder(6), path: `/${to}` }];
      trips = [{ name: to, dir: `/${to}`, folder: 6 }];
      return trips[0] as Trip;
    },
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(await screen.findByRole("button", { name: "Trip actions for Lisbon" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  let field = screen.getByRole("textbox", { name: "New name for Lisbon" });
  expect(field).toHaveFocus();
  expect(field).toHaveValue("Lisbon");
  fireEvent.change(field, { target: { value: "Sintra" } });
  fireEvent.keyDown(field, { key: "Escape" });
  expect(screen.queryByRole("textbox", { name: "New name for Lisbon" })).toBeNull();
  expect(screen.getByRole("button", { name: "/p3" })).toBeInTheDocument();
  expect(screen.getByRole("listbox", { name: "Photos" })).toBeInTheDocument(); // Esc stayed in the field: still Library
  expect(t.named("libraryTripRename")).toHaveLength(0);

  fireEvent.click(tripMenu("Lisbon"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  field = screen.getByRole("textbox", { name: "New name for Lisbon" });
  fireEvent.change(field, { target: { value: " Lisbon 2026 " } });
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(t.named("libraryTripRename")).toHaveLength(1));
  expect(t.named("libraryTripRename")[0]?.args).toEqual([{ from: "Lisbon", to: "Lisbon 2026" }]);
  await waitFor(() => expect(lastQuery(t).folder).toBe(6)); // the renamed folder was on screen: it still is
  expect(await screen.findByRole("button", { name: "/Lisbon 2026" })).toHaveAttribute("aria-pressed", "true");
  expect(await screen.findByRole("button", { name: "Trip actions for Lisbon 2026" })).toBeInTheDocument();
  expect(screen.getByRole("listbox", { name: "Photos" })).toBeInTheDocument(); // Enter did not open Edit
});

it("S13-A7 Rename…: a taken name keeps the field open with the error; an unchanged name is a cancel", async () => {
  const t = setup({
    libraryFolders: async () => [folder(3), folder(4)],
    libraryTrips: async () => [LISBON, PORTO],
    libraryTripRename: async () => Promise.reject(IPC("E_TRIP_EXISTS", 'A trip or folder named "Porto" already exists. Choose another name.')),
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(await screen.findByRole("button", { name: "Trip actions for Lisbon" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  const field = screen.getByRole("textbox", { name: "New name for Lisbon" });
  fireEvent.keyDown(field, { key: "Enter" }); // unchanged
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(t.named("libraryTripRename")).toHaveLength(0);
  fireEvent.click(tripMenu("Lisbon"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  fireEvent.change(screen.getByRole("textbox", { name: "New name for Lisbon" }), { target: { value: "Porto" } });
  fireEvent.keyDown(screen.getByRole("textbox", { name: "New name for Lisbon" }), { key: "Enter" });
  expect(await screen.findByText('A trip or folder named "Porto" already exists. Choose another name.')).toHaveAttribute("role", "alert");
  expect(screen.getByRole("textbox", { name: "New name for Lisbon" })).toHaveValue("Porto");
  expect(screen.getByRole("textbox", { name: "New name for Lisbon" })).toHaveAttribute("aria-invalid", "true");
});

it("S13-A7 Merge into…: the dialog lists the other trips with the plan's count and the note; Merge runs the job and follows the trip", async () => {
  const t = setup({
    localGet: async () => 3,
    libraryFolders: async () => [folder(3), folder(4), folder(5)],
    libraryTrips: async () => [LISBON, PORTO, { name: "Sintra", dir: "/p5", folder: 5 }],
    libraryTripMergePlan: async ({ from, into }) => ({ from, into, files: ["a.ARW", "a.JPG", "b.ARW"], photos: 2, bytes: 5e7, resume: false }),
    libraryTripMergeApply: async () => 77,
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(await screen.findByRole("button", { name: "Trip actions for Lisbon" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Merge into…" }));
  const dlg = await screen.findByRole("dialog", { name: "Merge Lisbon into another trip" });
  const into = within(dlg).getByRole("combobox", { name: "Into" });
  expect(within(into).getAllByRole("option").map((o) => o.textContent)).toEqual(["Porto", "Sintra"]);
  expect(await within(dlg).findByText(/^2 photos \(3 files, 50\.0 MB\) move from/)).toHaveTextContent("2 photos (3 files, 50.0 MB) move from Lisbon into Porto.");
  expect(dlg).toHaveTextContent("Edits, ratings and flags go with them. Nothing is overwritten.");
  fireEvent.change(into, { target: { value: "Sintra" } });
  await waitFor(() => expect(t.named("libraryTripMergePlan")).toHaveLength(2));
  expect(t.named("libraryTripMergePlan").map((c) => c.args[0])).toEqual([
    { from: "Lisbon", into: "Porto" },
    { from: "Lisbon", into: "Sintra" },
  ]);
  await within(dlg).findByText((_, el) => el?.tagName === "P" && el.textContent === "2 photos (3 files, 50.0 MB) move from Lisbon into Sintra.");
  fireEvent.click(within(dlg).getByRole("button", { name: "Merge" }));
  await waitFor(() => expect(t.named("libraryTripMergeApply")).toHaveLength(1));
  expect(t.named("libraryTripMergeApply")[0]?.args).toEqual([{ from: "Lisbon", into: "Sintra" }]);
  expect(within(dlg).getByText("Merging…")).toBeInTheDocument();
  expect(within(dlg).getByRole("button", { name: "Merge" })).toBeDisabled();
  act(() =>
    t.events.emit("job_done", {
      kind: "trip_merge",
      job: 77,
      result: { kind: "trip_merge", value: { from: "Lisbon", into: "Sintra", moved: 3, photos: 2, dir: "/p5", folder: 5, left_behind: [] } },
    }),
  );
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(lastQuery(t).folder).toBe(5)); // Lisbon was on screen: now its photos are in Sintra
  expect(await screen.findByText("Merged Lisbon into Sintra: 3 files moved.")).toBeInTheDocument();
});

it("S13-A7 Merge into…: a name in both trips shows the names and disables Merge; Cancel closes with no merge", async () => {
  const t = setup({
    libraryFolders: async () => [folder(3), folder(4)],
    libraryTrips: async () => [LISBON, PORTO],
    libraryTripMergePlan: async () =>
      Promise.reject({ code: "E_TRIP_COLLISION", message: "Both trips have DSC0001.ARW.", detail: { names: ["DSC0001.ARW", "DSC0002.ARW"] } }),
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(await screen.findByRole("button", { name: "Trip actions for Lisbon" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Merge into…" }));
  const dlg = await screen.findByRole("dialog", { name: "Merge Lisbon into another trip" });
  expect(await within(dlg).findByText(/Both trips have files named DSC0001\.ARW, DSC0002\.ARW\./)).toHaveAttribute("role", "alert");
  expect(within(dlg).getByRole("button", { name: "Merge" })).toBeDisabled();
  fireEvent.click(within(dlg).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(t.named("libraryTripMergeApply")).toHaveLength(0);
  expect(tripMenu("Lisbon")).toHaveFocus();
});

it("S13-A7 Rename…: Esc while the rename is saving does not drop it; the rail follows the new name", async () => {
  let answer: (t: Trip) => void = () => {};
  let trips = [LISBON];
  let folders = [folder(3)];
  const t = setup({
    libraryFolders: async () => folders,
    libraryTrips: async () => trips,
    libraryTripRename: () => new Promise<Trip>((resolve) => (answer = resolve)),
  });
  await screen.findByRole("option", { name: "a.arw" });
  fireEvent.click(await screen.findByRole("button", { name: "Trip actions for Lisbon" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  const field = screen.getByRole("textbox", { name: "New name for Lisbon" });
  fireEvent.change(field, { target: { value: "Sintra" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(t.named("libraryTripRename")).toHaveLength(1));
  fireEvent.keyDown(field, { key: "Escape" });
  expect(screen.getByRole("textbox", { name: "New name for Lisbon" })).toBeInTheDocument(); // still saving
  folders = [{ ...folder(6), path: "/Sintra" }];
  trips = [{ name: "Sintra", dir: "/Sintra", folder: 6 }];
  await act(async () => answer(trips[0] as Trip));
  expect(await screen.findByRole("button", { name: "Trip actions for Sintra" })).toHaveFocus();
  expect(screen.queryByRole("textbox")).toBeNull();
});

it("S13-A7 Merge into…: when the trips are read again without the chosen one, Into falls back to the first other trip", async () => {
  const events = createEventsMock();
  const mock = createCommandsMock({
    libraryTripMergePlan: async ({ from, into }) => ({ from, into, files: ["a.ARW"], photos: 1, bytes: 1e6, resume: false }),
  });
  const api: Api = { commands: mock.commands, events, pickFolder: async () => null, assetUrl: (p) => p };
  const SINTRA: Trip = { name: "Sintra", dir: "/p5", folder: 5 };
  const ui = (trips: Trip[]) => (
    <ApiContext.Provider value={api}>
      <AppProvider>
        <MergeTrip from={LISBON} trips={trips} onClose={() => {}} onMerged={() => {}} />
      </AppProvider>
    </ApiContext.Provider>
  );
  const { rerender } = render(ui([LISBON, PORTO, SINTRA]));
  const into = await screen.findByRole("combobox", { name: "Into" });
  fireEvent.change(into, { target: { value: "Sintra" } });
  await screen.findByText((_, el) => el?.tagName === "P" && el.textContent === "1 photo (1 file, 1.0 MB) move from Lisbon into Sintra.");
  rerender(ui([LISBON, PORTO])); // Sintra was merged or removed elsewhere
  expect(screen.getByRole("combobox", { name: "Into" })).toHaveValue("Porto");
  await screen.findByText((_, el) => el?.tagName === "P" && el.textContent === "1 photo (1 file, 1.0 MB) move from Lisbon into Porto.");
  const plans = mock.calls.filter((c) => c.name === "libraryTripMergePlan").map((c) => c.args[0]);
  expect(plans.at(-1)).toEqual({ from: "Lisbon", into: "Porto" });
});
