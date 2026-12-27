// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { App } from "../App";
import type { BackupPlan } from "../bindings/BackupPlan";
import type { BackupReport } from "../bindings/BackupReport";
import type { CardFreePlan } from "../bindings/CardFreePlan";
import type { Commands } from "../bindings/commands";
import type { CullReport } from "../bindings/CullReport";
import type { FreeResult } from "../bindings/FreeResult";
import type { ImportReport } from "../bindings/ImportReport";
import type { IpcError } from "../bindings/IpcError";
import type { Item } from "../bindings/Item";
import type { JobKind } from "../bindings/JobKind";
import type { JobResult } from "../bindings/JobResult";
import type { PlannedTrip } from "../bindings/PlannedTrip";
import type { TripPlan } from "../bindings/TripPlan";
import type { TripsImportResult } from "../bindings/TripsImportResult";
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
const PHOTOS = [photo("a.arw", "h1"), photo("b.arw", "h2"), photo("c.arw", "h3"), photo("d.arw", "h4")];

// Built, not quoted: the lint check keeps command names out of strings, and these kinds are command names too.
// Import runs the trip-wise job (S13 §3.6).
const kind = (step: "import" | "cull" | "backup" | "free") => `card_${step}${step === "import" ? "_trips" : ""}` as JobKind;
const E_V1: IpcError = { code: "E_V1", message: "The card folder was removed while copying.", detail: null };

function setup(answers: Partial<Commands> = {}, pickFolder: Api["pickFolder"] = async () => "/card") {
  const events = createEventsMock();
  const mock = createCommandsMock({
    libraryMigrateV1: async () => {
      setTimeout(() => events.emit("job_done", { kind: "migrate", job: 900, result: { kind: "migrate", value: { shoots: 0, photos: 0, skipped: [], unreadable: [] } } }), 0);
      return 900;
    },
    libraryQuery: async () => PHOTOS,
    libraryFolders: async () => [],
    localGet: async () => null,
    localSet: async () => null,
    settingsGet: async () => ({}),
    jobCancel: async () => true,
    librarySetFlag: async () => null,
    ...answers,
  });
  const api: Api = { commands: mock.commands, events, pickFolder, assetUrl: (p) => p };
  render(
    <ApiContext.Provider value={api}>
      <App />
    </ApiContext.Provider>,
  );
  const named = (name: keyof Commands) => mock.calls.filter((c) => c.name === name);
  const finish = (step: "import" | "cull" | "backup" | "free", job: number, value: unknown) =>
    act(() => events.emit("job_done", { kind: kind(step), job, result: { kind: kind(step), value } as JobResult }));
  const fail = (step: "import" | "cull" | "backup" | "free", job: number) => act(() => events.emit("job_failed", { kind: kind(step), job, error: E_V1 }));
  const progress = (step: "import" | "cull" | "backup" | "free", job: number, done: number, total: number) =>
    act(() => events.emit("job_progress", { kind: kind(step), job, done, total, current: null }));
  return { ...mock, events, named, finish, fail, progress };
}

const press = (init: KeyboardEventInit) => fireEvent.keyDown(document.activeElement ?? document.body, init);

async function openCard() {
  await screen.findByRole("option", { name: "a.arw" });
  press({ key: "I", metaKey: true, shiftKey: true });
  await screen.findByRole("heading", { name: "Card" });
}
const step = (n: number, label: string) => screen.getByRole("button", { name: new RegExp(`^${n} ${label}(, finished)?$`) });
const alertWith = (text: string) => screen.findByText((_, el) => el?.getAttribute("role") === "alert" && el.textContent === `⚠ ${text}`);

const report = (over: Partial<ImportReport> = {}): ImportReport => ({
  left_out: {},
  shoot: "2026-12-09 Lisbon",
  cache_dir: "/cache",
  photos_found: 252,
  imported: 212,
  already_imported: 40,
  jpeg_pairs: 12,
  videos: 3,
  video_bytes: 1000,
  bytes_copied: 5.1e9,
  conflicts: [],
  cancelled: false,
  ...over,
});
const trip = (name: string, start: string, end: string, photos: number, over: Partial<PlannedTrip> = {}): PlannedTrip => ({
  name,
  start,
  end,
  photos,
  videos: 0,
  bytes: photos * 25e6,
  already: 0,
  joins: null,
  ...over,
});
/** Three trips: the first joins a trip already in the library, the last is already imported in full. */
const PLAN: TripPlan = {
  left_out: {},
  src: "/card",
  already: 0,
  default_root: "/Users/me/Pictures/rawflow",
  trips: [
    trip("2026-11-28 to 11-30", "2026-11-28", "2026-11-30", 120, { joins: "2026-11-28 to 11-30" }),
    trip("2026-12-05", "2026-12-05", "2026-12-05", 212, { videos: 3 }),
    trip("2026-12-09 to 12-11", "2026-12-09", "2026-12-11", 40, { already: 40 }),
  ],
};
/** The import's result: one entry per trip sent, each with its library folder (7, 8, …). */
const imported = (names: string[], over: Partial<ImportReport> = {}, complete = true): TripsImportResult => ({
  report: {
    trips: names.map((name) => ({ name, dir: `/Users/me/Pictures/rawflow/${name}`, report: report({ shoot: name, ...over }), complete })),
    cancelled: over.cancelled ?? false,
    left_out: {},
  },
  trips: names.map((name, i) => ({ name, folder: 7 + i })),
  auto: null,
});
const importing = (answers: Partial<Commands> = {}, pickFolder?: Api["pickFolder"]) =>
  setup({ cardTripsPlan: async () => PLAN, libraryTrips: async () => [], cardImportTrips: async () => 11, ...answers }, pickFolder);
const row = (when: string) => ({
  include: () => screen.getByRole("checkbox", { name: `Import the trip of ${when}` }),
  name: () => screen.getByRole("textbox", { name: `Name of the trip of ${when}` }),
  merge: () => screen.getByRole("button", { name: `Merge with next (${when})` }),
});
const sel = (name: string, start: string, end: string) => ({ name, start, end });

async function readCard(t: ReturnType<typeof setup>) {
  await openCard();
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  await screen.findByRole("heading", { name: /^This card holds/ });
  expect(t.named("cardTripsPlan")[0]?.args).toEqual([{ src: "/card" }]);
}

it("S13-A7 Import: the plan lists the card's trips with name, tag and count; Import N trips sends the ticked ones", async () => {
  const t = importing();
  await openCard();
  expect(screen.getByText(/Insert the card, then choose its folder/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  expect(await screen.findByRole("heading", { name: "This card holds 3 trips" })).toBeInTheDocument();
  expect(t.named("cardTripsPlan")[0]?.args).toEqual([{ src: "/card" }]);
  expect(t.named("cardImportTrips")).toHaveLength(0); // the plan writes nothing
  const rows = within(screen.getByRole("list", { name: "Trips on the card" })).getAllByRole("listitem");
  expect(rows).toHaveLength(3);
  expect(rows[0]).toHaveTextContent("adds to existing trip");
  expect(rows[0]).toHaveTextContent("120 photos");
  expect(rows[1]).toHaveTextContent("new trip");
  expect(rows[1]).toHaveTextContent("212 photos, 3 videos");
  expect(rows[2]).toHaveTextContent("already imported");
  expect(row("2026-12-05").name()).toHaveValue("2026-12-05");
  expect(row("2026-12-09 to 2026-12-11").merge()).toBeDisabled(); // the last row has no next
  expect(screen.getByText("/Users/me/Pictures/rawflow")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Import 3 trips" })).toBeEnabled();

  fireEvent.change(row("2026-12-05").name(), { target: { value: "  Lisbon " } });
  expect(rows[1]).toHaveTextContent("new trip");
  fireEvent.change(row("2026-11-28 to 2026-11-30").name(), { target: { value: "Porto" } });
  expect(rows[0]).toHaveTextContent("new trip"); // a new name no longer joins the existing trip
  fireEvent.change(row("2026-11-28 to 2026-11-30").name(), { target: { value: "2026-11-28 to 11-30" } });
  fireEvent.click(row("2026-12-09 to 2026-12-11").include());
  fireEvent.click(screen.getByRole("button", { name: "Change…" })); // the folder picker answers /card here
  expect(await screen.findByText("/card")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Import 2 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  expect(t.named("cardImportTrips")[0]?.args).toEqual([
    {
      src: "/card",
      root: "/card",
      trips: [sel("2026-11-28 to 11-30", "2026-11-28", "2026-11-30"), sel("Lisbon", "2026-12-05", "2026-12-05")],
      auto: false,
    },
  ]);
  t.progress("import", 11, 84, 332);
  expect(await screen.findByText("Copying from /card… 84 of 332")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(t.named("jobCancel")).toHaveLength(1));
  expect(t.named("jobCancel")[0]?.args).toEqual([{ job: 11 }]);
  t.finish("import", 11, imported(["2026-11-28 to 11-30", "Lisbon"], { conflicts: ["DSC01001.ARW", "DSC01002.ARW"] }));
  expect(await screen.findByText("✓ Imported 2 trips.")).toBeInTheDocument();
  const done = within(screen.getByRole("list", { name: "Imported trips" })).getAllByRole("listitem");
  expect(done[1]).toHaveTextContent(/Lisbon: ✓ Imported 212 photos \(5\.1 GB\), 40 already imported, 12 RAW \+ JPEG pairs\./);
  expect(done[1]).toHaveTextContent(/DSC01001\.ARW, DSC01002\.ARW/);
  expect(screen.getByText("Trips: 2026-11-28 to 11-30, Lisbon")).toBeInTheDocument();
  expect(step(1, "Import")).toHaveAccessibleName(/, finished$/);
  fireEvent.click(screen.getByRole("button", { name: "Open Lisbon in Library" }));
  await waitFor(() => expect((t.named("libraryQuery").at(-1)?.args[0] as { folder: number }).folder).toBe(8));
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
});

it("S13-A7 Import: Merge with next joins a row and the next under the first one's name, with the counts summed", async () => {
  const t = importing();
  await readCard(t);
  fireEvent.click(row("2026-11-28 to 2026-11-30").merge());
  expect(screen.getByRole("heading", { name: "This card holds 2 trips" })).toBeInTheDocument();
  const merged = row("2026-11-28 to 2026-12-05");
  expect(merged.name()).toHaveValue("2026-11-28 to 11-30");
  const rows = within(screen.getByRole("list", { name: "Trips on the card" })).getAllByRole("listitem");
  expect(rows[0]).toHaveTextContent("332 photos, 3 videos");
  expect(rows[0]).toHaveTextContent("adds to existing trip");
  merged.name().focus();
  fireEvent.change(merged.name(), { target: { value: "Portugal" } });
  expect(merged.name()).toHaveFocus(); // typing keeps the field
  fireEvent.click(screen.getByRole("button", { name: "Import 2 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  expect((t.named("cardImportTrips")[0]?.args[0] as { trips: unknown }).trips).toEqual([
    sel("Portugal", "2026-11-28", "2026-12-05"),
    sel("2026-12-09 to 12-11", "2026-12-09", "2026-12-11"),
  ]);
});

it("S13-A7 Import: an empty or repeated name, or nothing ticked, blocks Import with the reason", async () => {
  const t = importing();
  await readCard(t);
  fireEvent.change(row("2026-12-05").name(), { target: { value: "   " } });
  expect(screen.getByRole("button", { name: "Import 3 trips" })).toBeDisabled();
  expect(await alertWith("Every trip to import needs a name.")).toBeInTheDocument();
  fireEvent.change(row("2026-12-05").name(), { target: { value: "2026-11-28 to 11-30 " } });
  expect(await alertWith('Two trips to import are named "2026-11-28 to 11-30". Give one another name, or merge them.')).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Import 3 trips" })).toBeDisabled();
  fireEvent.click(row("2026-12-05").include()); // an unticked row's name does not count
  expect(screen.getByRole("button", { name: "Import 2 trips" })).toBeEnabled();
  fireEvent.click(row("2026-11-28 to 2026-11-30").include());
  fireEvent.click(row("2026-12-09 to 2026-12-11").include());
  expect(screen.getByRole("button", { name: "Import 0 trips" })).toBeDisabled();
  expect(screen.getByText("Tick at least one trip to import.")).toBeInTheDocument();
  expect(t.named("cardImportTrips")).toHaveLength(0);
});

it("S13-A7 Import: a trip with nothing left to copy made no shoot, so the later steps leave it out", async () => {
  const t = importing({ cardCull: async () => 21 });
  await readCard(t);
  fireEvent.click(screen.getByRole("button", { name: "Import 3 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  const res = imported(["2026-11-28 to 11-30", "2026-12-05", "2026-12-09 to 12-11"]);
  res.trips[2] = { name: "2026-12-09 to 12-11", folder: null }; // every file was already in another trip
  t.finish("import", 11, res);
  expect(await screen.findByText("Trips: 2026-11-28 to 11-30, 2026-12-05")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Open 2026-12-09 to 12-11 in Library" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Next: Cull →" }));
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(1));
  expect(t.named("cardCull")[0]?.args).toEqual([{ shoot: null, shoots: ["2026-11-28 to 11-30", "2026-12-05"] }]);
});

it("S13-A7 Import: an import where no trip made a shoot keeps the card's trips and says nothing new came", async () => {
  let job = 10;
  const t = importing({ cardImportTrips: async () => ++job, cardCull: async () => 21 });
  await readCard(t);
  fireEvent.click(screen.getByRole("button", { name: "Import 3 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  t.finish("import", 11, imported(["2026-11-28 to 11-30", "2026-12-05"]));
  expect(await screen.findByText("Trips: 2026-11-28 to 11-30, 2026-12-05")).toBeInTheDocument();
  // The same card again: every file is in already, so no trip has a folder.
  press({ key: "o", metaKey: true });
  fireEvent.click(await screen.findByRole("button", { name: "Import 3 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(2));
  const res = imported(["2026-11-28 to 11-30", "2026-12-05", "2026-12-09 to 12-11"]);
  res.trips = res.trips.map((tr) => ({ ...tr, folder: null }));
  t.finish("import", 12, res);
  expect(await screen.findByText("Nothing new to import from this card.")).toHaveAttribute("role", "status");
  expect(screen.getByText("Trips: 2026-11-28 to 11-30, 2026-12-05")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Next: Cull →" })).toBeNull();
  fireEvent.click(step(2, "Cull"));
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(1));
  expect(t.named("cardCull")[0]?.args).toEqual([{ shoot: null, shoots: ["2026-11-28 to 11-30", "2026-12-05"] }]);
});

it("S13-A7 Import: of two folders chosen in a row the later one's plan is shown, and Add folder waits while a plan is read", async () => {
  const picks: Array<(path: string) => void> = [];
  const plans = new Map<string, (p: TripPlan) => void>();
  const t = importing(
    { cardTripsPlan: ({ src }) => new Promise<TripPlan>((resolve) => plans.set(src, resolve)) },
    () => new Promise<string | null>((resolve) => picks.push(resolve)),
  );
  await openCard();
  press({ key: "o", metaKey: true });
  press({ key: "o", metaKey: true }); // a second folder chosen before the first plan came back
  expect(picks).toHaveLength(2);
  await act(async () => picks[0]?.("/a"));
  expect(await screen.findByText("Reading the card…")).toBeInTheDocument();
  press({ key: "o", metaKey: true }); // inactive while the plan is read
  expect(picks).toHaveLength(2);
  await act(async () => picks[1]?.("/b"));
  await waitFor(() => expect(plans.size).toBe(2));
  await act(async () => plans.get("/b")?.({ ...PLAN, src: "/b", trips: PLAN.trips.slice(0, 1) }));
  expect(await screen.findByRole("heading", { name: "This card holds 1 trip" })).toBeInTheDocument();
  await act(async () => plans.get("/a")?.(PLAN)); // the older read answers last: dropped
  expect(screen.getByRole("heading", { name: "This card holds 1 trip" })).toBeInTheDocument();
  expect(t.named("cardTripsPlan").map((c) => c.args[0])).toEqual([{ src: "/a" }, { src: "/b" }]);
});

it("S13-A7 a trip of this card renamed in the Library rail goes on under its new name in the header and in Cull", async () => {
  const t = importing({
    libraryFolders: async () => [
      { id: 7, path: "/r/2026-11-28 to 11-30", offline: false, photos: 120, pending: 0 },
      { id: 8, path: "/r/2026-12-05", offline: false, photos: 212, pending: 0 },
    ],
    libraryTrips: async () => [
      { name: "2026-11-28 to 11-30", dir: "/r/2026-11-28 to 11-30", folder: 7 },
      { name: "2026-12-05", dir: "/r/2026-12-05", folder: 8 },
    ],
    libraryTripRename: async ({ to }) => ({ name: to, dir: `/r/${to}`, folder: 9 }),
    cardCull: async () => 21,
  });
  await readCard(t);
  fireEvent.click(row("2026-12-09 to 2026-12-11").include());
  fireEvent.click(screen.getByRole("button", { name: "Import 2 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  t.finish("import", 11, imported(["2026-11-28 to 11-30", "2026-12-05"]));
  expect(await screen.findByText("Trips: 2026-11-28 to 11-30, 2026-12-05")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Back" }));
  fireEvent.click(await screen.findByRole("button", { name: "Trip actions for 2026-12-05" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  const field = screen.getByRole("textbox", { name: "New name for 2026-12-05" });
  fireEvent.change(field, { target: { value: "Lisbon" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(t.named("libraryTripRename")).toHaveLength(1));
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "New name for 2026-12-05" })).toBeNull());
  press({ key: "I", metaKey: true, shiftKey: true });
  expect(await screen.findByText("Trips: 2026-11-28 to 11-30, Lisbon")).toBeInTheDocument();
  fireEvent.click(step(2, "Cull"));
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(1));
  expect(t.named("cardCull")[0]?.args).toEqual([{ shoot: null, shoots: ["2026-11-28 to 11-30", "Lisbon"] }]);
});

it("S13-A7 Import: a refused import (a taken name) can go back to the trips as typed", async () => {
  const t = importing();
  await readCard(t);
  fireEvent.change(row("2026-12-05").name(), { target: { value: "Lisbon" } });
  fireEvent.click(screen.getByRole("button", { name: "Import 3 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  t.fail("import", 11);
  expect(await alertWith(E_V1.message)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Back to the trips" }));
  expect(row("2026-12-05").name()).toHaveValue("Lisbon");
  expect(t.named("cardTripsPlan")).toHaveLength(1); // not read again
});

it("Import: a plan error offers Try again; cancelled says importing again copies only the rest; an error shows E_V1 text and Try again", async () => {
  let planFails = true;
  const t = importing({
    cardTripsPlan: async () => {
      if (planFails) throw E_V1;
      return PLAN;
    },
  });
  await openCard();
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  expect(await alertWith(E_V1.message)).toBeInTheDocument();
  planFails = false;
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  fireEvent.click(await screen.findByRole("button", { name: "Import 3 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  t.finish("import", 11, imported(["2026-11-28 to 11-30"], { cancelled: true }, false));
  expect(await screen.findByText("Stopped; importing again copies only the rest.")).toBeInTheDocument();
  expect(screen.getByText(/stopped after 212 photos; importing again copies the rest\./)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Next: Cull →" })).toBeNull();
  expect(step(1, "Import")).not.toHaveAccessibleName(/, finished$/);
  expect(screen.getByText("Trips: newest trip")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Import again" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(2));
  expect(t.named("cardImportTrips")[1]?.args).toEqual(t.named("cardImportTrips")[0]?.args);
  t.fail("import", 11);
  expect(await alertWith(E_V1.message)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Choose another folder…" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(3));
});

it("S13-A7 after a trip-wise import the header names the trips and Cull, Back up and Free card send them as shoots", async () => {
  const t = importing({ cardCull: async () => 21, cardBackupPlan: async () => backupPlan(), cardFreePlan: async () => freePlan({}, "p-a+p-b") });
  await readCard(t);
  fireEvent.change(row("2026-12-05").name(), { target: { value: "Lisbon" } });
  fireEvent.click(row("2026-12-09 to 2026-12-11").include());
  fireEvent.click(screen.getByRole("button", { name: "Import 2 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  t.finish("import", 11, imported(["2026-11-28 to 11-30", "Lisbon"]));
  expect(await screen.findByText("Trips: 2026-11-28 to 11-30, Lisbon")).toBeInTheDocument();
  const shoots = ["2026-11-28 to 11-30", "Lisbon"];
  fireEvent.click(screen.getByRole("button", { name: "Next: Cull →" }));
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(1));
  expect(t.named("cardCull")[0]?.args).toEqual([{ shoot: null, shoots }]);
  fireEvent.click(step(3, "Back up"));
  fireEvent.click(screen.getByRole("button", { name: "Choose…" }));
  await waitFor(() => expect(t.named("cardBackupPlan")).toHaveLength(1));
  expect(t.named("cardBackupPlan")[0]?.args).toEqual([{ shoot: null, shoots, dest: { kind: "local", value: "/card" }, rejects: false, videos: false }]);
  fireEvent.click(step(4, "Free card"));
  await waitFor(() => expect(t.named("cardFreePlan")).toHaveLength(1));
  expect(t.named("cardFreePlan")[0]?.args).toEqual([{ shoot: null, shoots, rejects_without_backup: false }]);
});

const tag = (id: string, hash: string, t: string, reason = "") => ({ id, blake3: hash, path: `/cache/${id}.ARW`, suggestion: { tag: t, reason } });
const culled = (over: Partial<CullReport> = {}): CullReport => ({
  skipped: 0,
  measured: 4,
  failed: [],
  tags: {},
  bursts: 1,
  animals_model: false,
  tuning: null,
  photos: [tag("DSC1", "h1", "blurry", "blurry"), tag("DSC2", "h2", "softer", "softer by 21%"), tag("DSC3", "h3", "eyes_closed", "eyes closed"), tag("DSC4", "h4", "ok")],
  cancelled: false,
  suggested: [],
  ...over,
});

async function startCull(t: ReturnType<typeof setup>) {
  await openCard();
  fireEvent.click(step(2, "Cull"));
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(1));
  expect(t.named("cardCull")[0]?.args).toEqual([{ shoot: null, shoots: [] }]);
}

it("Cull: running with Cancel; Space unticks; Confirm rejects the ticked ones and fills the Suggested rejects list", async () => {
  const t = setup({ cardCull: async () => 21 });
  await startCull(t);
  t.progress("cull", 21, 40, 212);
  expect(await screen.findByText("Looking at photos… 40 of 212")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(t.named("jobCancel")).toHaveLength(1));
  t.finish("cull", 21, culled());
  expect(await screen.findByText("3 suggested rejects")).toBeInTheDocument();
  expect(screen.queryByRole("checkbox", { name: /DSC4/ })).toBeNull(); // `ok` is not a suggestion
  const second = screen.getByRole("checkbox", { name: "DSC2: softer by 21%" });
  expect(second).toBeChecked();
  fireEvent.click(second);
  expect(second).not.toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "Confirm 2 rejects" }));
  expect(await screen.findByText(/✓ 2 photos marked Rejected/)).toBeInTheDocument();
  expect(t.named("librarySetFlag").map((c) => c.args[0])).toEqual([
    { hash: "h1", flag: "reject" },
    { hash: "h3", flag: "reject" },
  ]);
  expect(step(2, "Cull")).toHaveAccessibleName(/, finished$/);
  press({ key: "Escape" });
  fireEvent.click(await screen.findByRole("button", { name: "Suggested rejects" }));
  await waitFor(() => expect(screen.queryByRole("option", { name: "d.arw" })).toBeNull());
  for (const n of ["a.arw", "b.arw", "c.arw"]) expect(screen.getByRole("option", { name: n })).toBeInTheDocument(); // all three, also the unticked one
});

it("Cull: a just-imported photo still pending in the library is hashed from its working copy, then flagged", async () => {
  const unknown: IpcError = { code: "E_PHOTO_UNKNOWN", message: "No such photo.", detail: null };
  let events: ReturnType<typeof setup>["events"] | null = null;
  const t = setup({
    cardCull: async () => 21,
    librarySetFlag: async ({ hash }) => {
      if (hash === "h1") throw unknown;
      return null;
    },
    libraryEnsureHashed: async ({ path }) => {
      setTimeout(() => events?.emit("job_done", { kind: "ensure_hashed", job: 31, result: { kind: "ensure_hashed", value: `new-${path}` } }), 0);
      return 31;
    },
  });
  events = t.events;
  await startCull(t);
  t.finish("cull", 21, culled({ photos: [tag("DSC1", "h1", "blurry", "blurry")] }));
  fireEvent.click(await screen.findByRole("button", { name: "Confirm 1 reject" }));
  await waitFor(() => expect(t.named("librarySetFlag")).toHaveLength(2));
  expect(t.named("libraryEnsureHashed")[0]?.args).toEqual([{ path: "/cache/DSC1.ARW" }]);
  expect(t.named("librarySetFlag")[1]?.args).toEqual([{ hash: "new-/cache/DSC1.ARW", flag: "reject" }]);
});

it("Cull: ← → move focus and X rejects the focused photo", async () => {
  const t = setup({ cardCull: async () => 21 });
  await startCull(t);
  t.finish("cull", 21, culled());
  const first = await screen.findByRole("checkbox", { name: /DSC1/ });
  first.focus();
  press({ key: "ArrowRight" });
  expect(screen.getByRole("checkbox", { name: /DSC2/ })).toHaveFocus();
  press({ key: "x" });
  await waitFor(() => expect(t.named("librarySetFlag")).toHaveLength(1));
  expect(t.named("librarySetFlag")[0]?.args).toEqual([{ hash: "h2", flag: "reject" }]);
  press({ key: "p" });
  await waitFor(() => expect(t.named("librarySetFlag")).toHaveLength(2));
  expect(screen.getByRole("checkbox", { name: /DSC2/ })).not.toBeChecked(); // kept: Confirm must not reject it
});

it("Cull: nothing flagged, partial failure with details, and an E_V1 error", async () => {
  const t = setup({ cardCull: async () => 21 });
  await startCull(t);
  t.finish("cull", 21, culled({ photos: [tag("DSC4", "h4", "ok")] }));
  expect(await screen.findByText("✓ No photo looks soft or blurry. Every photo is kept.")).toBeInTheDocument();
  expect(step(2, "Cull")).toHaveAccessibleName(/, finished$/);
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(2));
  t.finish("cull", 21, culled({ failed: ["DSC0120.ARW", "DSC0121.ARW", "DSC0122.ARW"] }));
  expect(await alertWith("3 photos could not be looked at. The rest were.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "show details" }));
  expect(within(screen.getByRole("dialog")).getByText("DSC0121.ARW")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(3));
  t.fail("cull", 21);
  expect(await alertWith(E_V1.message)).toBeInTheDocument();
});

const backupPlan = (over: Partial<BackupPlan> = {}): BackupPlan => ({
  dest: "/Volumes/Backup/2026-12-09 Lisbon",
  selected: 204,
  bytes: 4.8e9,
  rejects_left_out: 8,
  videos_left_out: 3,
  already_verified: 40,
  files: [],
  ...over,
});
const backupReport = (over: Partial<BackupReport> = {}): BackupReport => ({
  dest: "/Volumes/Backup",
  method: "check",
  selected: 204,
  bytes: 4.8e9,
  verified: 201,
  already_verified: 0,
  failed: [],
  layout: null,
  cancelled: false,
  ...over,
});

async function openBackup(t: ReturnType<typeof setup>) {
  await openCard();
  fireEvent.click(step(3, "Back up"));
  fireEvent.click(screen.getByRole("button", { name: "Choose…" }));
  await waitFor(() => expect(t.named("cardBackupPlan")).toHaveLength(1));
}

it("Back up: the plan follows the choice; running with Cancel; failures with Retry failed; E_V1 with Try again", async () => {
  const t = setup({ cardBackupPlan: async () => backupPlan(), cardBackupApply: async () => 31 });
  await openBackup(t);
  expect(t.named("cardBackupPlan")[0]?.args).toEqual([{ shoot: null, shoots: [], dest: { kind: "local", value: "/card" }, rejects: false, videos: false }]);
  expect(
    await screen.findByText((_, el) => el?.tagName === "P" && el.textContent === "Plan: 204 photos, 4.8 GB to /Volumes/Backup/2026-12-09 Lisbon. 8 rejects and 3 videos left out. 40 already backed up and checked."),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("checkbox", { name: /Rejects/ }));
  await waitFor(() => expect(t.named("cardBackupPlan")).toHaveLength(2));
  expect((t.named("cardBackupPlan")[1]?.args[0] as { rejects: boolean }).rejects).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Back up 204 photos" }));
  await waitFor(() => expect(t.named("cardBackupApply")).toHaveLength(1));
  t.progress("backup", 31, 120, 204);
  expect(await screen.findByText("Copying and checking… 120 of 204")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(t.named("jobCancel")).toHaveLength(1));
  t.finish("backup", 31, backupReport({ failed: [["DSC0130.ARW", "local copy differs from the import hash"]] }));
  expect(await screen.findByText(/✓ 201 photos copied and checked\./)).toBeInTheDocument();
  expect(screen.getByText("DSC0130.ARW — local copy differs from the import hash")).toBeInTheDocument();
  expect(step(3, "Back up")).not.toHaveAccessibleName(/, finished$/);
  fireEvent.click(screen.getByRole("button", { name: "Retry failed" }));
  await waitFor(() => expect(t.named("cardBackupApply")).toHaveLength(2));
  t.fail("backup", 31);
  expect(await alertWith(E_V1.message)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(t.named("cardBackupApply")).toHaveLength(3));
  t.finish("backup", 31, backupReport());
  expect(await screen.findByRole("button", { name: "Next: Free card →" })).toBeInTheDocument();
  expect(step(3, "Back up")).toHaveAccessibleName(/, finished$/);
});

it("Back up: a remote is typed, and the empty plan disables the button", async () => {
  const t = setup({ cardBackupPlan: async () => backupPlan({ selected: 0 }) });
  await openCard();
  fireEvent.click(step(3, "Back up"));
  expect(screen.getByRole("button", { name: "Back up 0 photos" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("rclone remote name"), { target: { value: "gdrive:rawflow" } });
  await waitFor(() => expect(t.named("cardBackupPlan")).toHaveLength(1));
  expect((t.named("cardBackupPlan")[0]?.args[0] as { dest: unknown }).dest).toEqual({ kind: "remote", value: "gdrive:rawflow" });
  expect(screen.getByText(/Signing in to Google Drive or OneDrive and a list of remotes come with Sync/)).toBeInTheDocument();
});

const freePlan = (over: Partial<CardFreePlan> = {}, id = "plan-1"): CardFreePlan => ({
  plan_id: id,
  shoot: "2026-12-09 Lisbon",
  files: [
    { card_path: "/CARD/DSC0001.ARW", size: 100 },
    { card_path: "/CARD/DSC0001.JPG", size: 50 },
  ],
  bytes: 5.1e9,
  remotes: ["/Volumes/Backup"],
  only_copy: [],
  skipped: [{ card_path: "/CARD/DSC0009.ARW", why: "no verified copy" }],
  ...over,
});
const freed = (over: Partial<FreeResult> = {}): FreeResult => ({ refused: [], deleted: ["a", "b"], bytes: 5.1e9, errors: [], cancelled: false, ...over });

async function openFree(t: ReturnType<typeof setup>) {
  await openCard();
  fireEvent.click(step(4, "Free card"));
  await screen.findByText("2 files (5.1 GB) are backed up and checked on: /Volumes/Backup.");
  expect(t.named("cardFreePlan")).toHaveLength(1);
}

it("Free card: plan text, show why, rejects checkbox re-plans, no files disables with the reason", async () => {
  let plan = freePlan();
  const t = setup({ cardFreePlan: async () => plan });
  await openFree(t);
  fireEvent.click(screen.getByRole("button", { name: "show why" }));
  expect(screen.getByText("/CARD/DSC0009.ARW: no verified copy")).toBeInTheDocument();
  plan = freePlan({ files: [], remotes: [], bytes: 0 });
  fireEvent.click(screen.getByRole("checkbox", { name: "Also delete rejects that have no backup" }));
  await waitFor(() => expect(t.named("cardFreePlan")).toHaveLength(2));
  expect(t.named("cardFreePlan")[1]?.args).toEqual([{ shoot: null, shoots: [], rejects_without_backup: true }]);
  expect(await screen.findByText("Nothing is backed up and checked yet: back up first.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Free card…" })).toBeDisabled();
});

it("Free card: the alert dialog starts on Cancel, Enter and Esc never delete, the danger button applies the fresh plan once", async () => {
  let plan = freePlan();
  const t = setup({ cardFreePlan: async () => plan, cardFreeApply: async () => 41 });
  await openFree(t);
  plan = freePlan({ only_copy: ["/Volumes/Backup"] }, "plan-2"); // the card changed since: the dialog uses this one
  fireEvent.click(screen.getByRole("button", { name: "Free card…" }));
  const dlg = await screen.findByRole("alertdialog", { name: "Delete 2 files (5.1 GB) from the card?" });
  expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  expect(within(dlg).getByText(/\/Volumes\/Backup will be the only copy/)).toBeInTheDocument();
  expect(within(dlg).getByText("/CARD/DSC0001.JPG")).toBeInTheDocument();
  const del = within(dlg).getByRole("button", { name: "Delete 2 files" });
  expect(del.compareDocumentPosition(screen.getByRole("button", { name: "Cancel" })) & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy(); // far end
  expect(fireEvent.keyDown(del, { key: "Enter" })).toBe(false); // default prevented: the browser's click never comes
  fireEvent.keyDown(screen.getByRole("button", { name: "Cancel" }), { key: "Enter" });
  expect(t.named("cardFreeApply")).toHaveLength(0);
  press({ key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(t.named("cardFreeApply")).toHaveLength(0);

  fireEvent.click(screen.getByRole("button", { name: "Free card…" }));
  fireEvent.click(await screen.findByRole("button", { name: "Delete 2 files" }));
  await waitFor(() => expect(t.named("cardFreeApply")).toHaveLength(1));
  expect(t.named("cardFreeApply")[0]?.args).toEqual([{ plan_id: "plan-2" }]);
  t.progress("free", 41, 1, 2);
  expect(await screen.findByText("Deleting… 1 of 2")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(t.named("jobCancel")).toHaveLength(1));
  t.finish("free", 41, freed({ errors: [{ card_path: "/CARD/DSC0212.ARW", why: "card removed" }] }));
  expect(await screen.findByText("✓ Freed 5.1 GB: 2 files deleted.")).toBeInTheDocument();
  expect(await alertWith("1 could not be deleted: /CARD/DSC0212.ARW (card removed)")).toBeInTheDocument();
  expect(step(4, "Free card")).toHaveAccessibleName(/, finished$/);
});

it("Free card: a refused apply says nothing was deleted and offers a new plan; an error shows E_V1", async () => {
  const t = setup({ cardFreePlan: async () => freePlan(), cardFreeApply: async () => 41 });
  await openFree(t);
  fireEvent.click(screen.getByRole("button", { name: "Free card…" }));
  fireEvent.click(await screen.findByRole("button", { name: "Delete 2 files" }));
  await waitFor(() => expect(t.named("cardFreeApply")).toHaveLength(1));
  t.finish("free", 41, freed({ deleted: [], bytes: 0, refused: [{ card_path: "/CARD/DSC0005.ARW", why: "size changed on the card" }] }));
  expect(await alertWith("Something changed since the plan; nothing was deleted.")).toBeInTheDocument();
  expect(screen.getByText("/CARD/DSC0005.ARW: size changed on the card")).toBeInTheDocument();
  expect(step(4, "Free card")).not.toHaveAccessibleName(/, finished$/);
  fireEvent.click(screen.getByRole("button", { name: "Make a new plan" }));
  await waitFor(() => expect(t.named("cardFreePlan")).toHaveLength(3)); // first, the dialog's, the new one
  fireEvent.click(await screen.findByRole("button", { name: "Free card…" }));
  fireEvent.click(await screen.findByRole("button", { name: "Delete 2 files" }));
  await waitFor(() => expect(t.named("cardFreeApply")).toHaveLength(2));
  t.fail("free", 41);
  expect(await alertWith(E_V1.message)).toBeInTheDocument();
});

it("Card header: Next goes to the next unfinished step after the current one and is gone when none is left", async () => {
  const t = setup({ cardCull: async () => 21 });
  await openCard();
  expect(screen.queryByText(/Steps can be visited in any order/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Next: Cull" }));
  expect(step(2, "Cull")).toHaveAttribute("aria-current", "step");
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(1));
  t.finish("cull", 21, culled({ photos: [tag("DSC4", "h4", "ok")] })); // nothing to reject: Cull is finished
  await waitFor(() => expect(step(2, "Cull")).toHaveAccessibleName(/, finished$/));
  fireEvent.click(step(1, "Import"));
  fireEvent.click(screen.getByRole("button", { name: "Next: Back up" })); // skips the finished Cull
  expect(step(3, "Back up")).toHaveAttribute("aria-current", "step");
  fireEvent.click(step(4, "Free card"));
  expect(screen.queryByRole("button", { name: /^Next: / })).toBeNull(); // no step after the last
});

it("Cull tiles show the photo's thumbnail with its name and state as text", async () => {
  const t = setup({ cardCull: async () => 21, libraryThumbnail: async ({ key }) => `/t/${"Hash" in key ? key.Hash : ""}.jpg` });
  await startCull(t);
  t.finish("cull", 21, culled());
  const tile = await screen.findByRole("checkbox", { name: "DSC2: softer by 21%" });
  await waitFor(() => expect(tile.querySelector("img")).toHaveAttribute("src", "/t/h2.jpg"));
  expect(tile).toHaveTextContent("DSC2");
  expect(tile).toHaveTextContent("Suggested reject: softer by 21%");
});

it("Card state survives leaving it: back in Library the hidden Cull takes no keys, and Card opens on the same step", async () => {
  const t = setup({ cardCull: async () => 21 });
  await startCull(t);
  press({ key: "Escape" });
  const tile = await screen.findByRole("option", { name: "c.arw" });
  t.finish("cull", 21, culled()); // the result arrives while Library is on screen
  await screen.findByText("3 suggested rejects"); // in the hidden Card
  fireEvent.click(tile);
  press({ key: "x" }); // Library's reject, on its own photo (Cull's first suggestion is h1)
  await waitFor(() => expect(t.named("librarySetFlag")).toHaveLength(1));
  expect(t.named("librarySetFlag")[0]?.args).toEqual([{ hash: "h3", flag: "reject" }]);
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  expect(await screen.findByRole("checkbox", { name: /DSC1/ })).toBeInTheDocument(); // the result is still there
  expect(step(2, "Cull")).toHaveAttribute("aria-current", "step");
});

it("a new import starts the later steps afresh: the last card's finished Cull and its result are gone", async () => {
  const t = importing({ cardCull: async () => 21 });
  await startCull(t);
  t.finish("cull", 21, culled({ photos: [tag("DSC4", "h4", "ok")] }));
  await waitFor(() => expect(step(2, "Cull")).toHaveAccessibleName(/, finished$/));
  fireEvent.click(step(1, "Import"));
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  fireEvent.click(await screen.findByRole("button", { name: "Import 3 trips" }));
  await waitFor(() => expect(t.named("cardImportTrips")).toHaveLength(1));
  t.finish("import", 11, imported(["2026-11-28 to 11-30", "2026-12-05", "2026-12-09 to 12-11"]));
  await waitFor(() => expect(step(1, "Import")).toHaveAccessibleName(/, finished$/));
  expect(step(2, "Cull")).not.toHaveAccessibleName(/, finished$/);
  fireEvent.click(step(2, "Cull"));
  expect(screen.getByRole("button", { name: "Suggest rejects" })).toBeInTheDocument();
});

it("S13-A7 Import: a card whose files are all imported already says so instead of listing trips", async () => {
  importing({ cardTripsPlan: async () => ({ ...PLAN, trips: [], already: 12 }) });
  await openCard();
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  expect(await screen.findByText("Everything on this card is already imported (12 files).")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^Import \d/ })).toBeNull();
});
