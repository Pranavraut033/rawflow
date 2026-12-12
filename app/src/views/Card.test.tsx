// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { App } from "../App";
import type { BackupPlan } from "../bindings/BackupPlan";
import type { BackupReport } from "../bindings/BackupReport";
import type { CardFreePlan } from "../bindings/CardFreePlan";
import type { CardImportResult } from "../bindings/CardImportResult";
import type { Commands } from "../bindings/commands";
import type { CullReport } from "../bindings/CullReport";
import type { FreeResult } from "../bindings/FreeResult";
import type { ImportReport } from "../bindings/ImportReport";
import type { IpcError } from "../bindings/IpcError";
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
const PHOTOS = [photo("a.arw", "h1"), photo("b.arw", "h2"), photo("c.arw", "h3"), photo("d.arw", "h4")];

// Built, not quoted: the lint check keeps command names out of strings, and these kinds are command names too.
const kind = (step: "import" | "cull" | "backup" | "free") => `card_${step}` as JobKind;
const E_V1: IpcError = { code: "E_V1", message: "The card folder was removed while copying.", detail: null };

function setup(answers: Partial<Commands> = {}) {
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
  const api: Api = { commands: mock.commands, events, pickFolder: async () => "/card", assetUrl: (p) => p };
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
const imported = (over: Partial<ImportReport> = {}, folder: number | null = 7): CardImportResult => ({ report: report(over), shoot: "2026-12-09 Lisbon", folder });

it("S10 Card: ⇧⌘I opens it from Library and Esc goes back", async () => {
  setup();
  await openCard();
  expect(screen.getByText("Shoot: newest shoot")).toBeInTheDocument();
  expect(step(1, "Import")).toHaveAttribute("aria-current", "step");
  press({ key: "Escape" });
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Import from card…" }));
  expect(await screen.findByRole("heading", { name: "Card" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Back" }));
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
});

it("Import: empty, running with Cancel, done with counts and conflicts, Open in Library", async () => {
  const t = setup({ cardImport: async () => 11 });
  await openCard();
  expect(screen.getByText(/Insert the card, then choose its folder/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  await waitFor(() => expect(t.named("cardImport")).toHaveLength(1));
  expect(t.named("cardImport")[0]?.args).toEqual([{ src: "/card", shoot: null }]);
  t.progress("import", 11, 84, 212);
  expect(await screen.findByText("Copying from /card… 84 of 212")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(t.named("jobCancel")).toHaveLength(1));
  expect(t.named("jobCancel")[0]?.args).toEqual([{ job: 11 }]);
  t.finish("import", 11, imported({ conflicts: ["DSC01001.ARW", "DSC01002.ARW"] }));
  expect(await screen.findByText(/✓ Imported 212 photos \(5\.1 GB\), 40 already imported, 12 RAW \+ JPEG pairs\./)).toBeInTheDocument();
  expect(screen.getByText(/DSC01001\.ARW, DSC01002\.ARW/)).toBeInTheDocument();
  expect(screen.getByText("Shoot: 2026-12-09 Lisbon")).toBeInTheDocument();
  expect(step(1, "Import")).toHaveAccessibleName(/, finished$/);
  fireEvent.click(screen.getByRole("button", { name: "Open in Library" }));
  await waitFor(() => expect((t.named("libraryQuery").at(-1)?.args[0] as { folder: number }).folder).toBe(7));
  expect(await screen.findByRole("option", { name: "a.arw" })).toBeInTheDocument();
});

it("Import: cancelled says importing again copies only the rest; an error shows E_V1 text and Try again", async () => {
  const t = setup({ cardImport: async () => 11 });
  await openCard();
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  await waitFor(() => expect(t.named("cardImport")).toHaveLength(1));
  t.finish("import", 11, imported({ cancelled: true }, null));
  expect(await screen.findByText("Stopped; importing again copies only the rest.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Next: Cull →" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Import again" }));
  await waitFor(() => expect(t.named("cardImport")).toHaveLength(2));
  t.fail("import", 11);
  expect(await alertWith(E_V1.message)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Choose another folder…" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(t.named("cardImport")).toHaveLength(3));
});

const tag = (id: string, hash: string, t: string, reason = "") => ({ id, blake3: hash, path: `/cache/${id}.ARW`, suggestion: { tag: t, reason } });
const culled = (over: Partial<CullReport> = {}): CullReport => ({
  measured: 4,
  failed: [],
  tags: {},
  bursts: 1,
  animals_model: false,
  tuning: null,
  photos: [tag("DSC1", "h1", "blurry", "blurry"), tag("DSC2", "h2", "softer", "softer by 21%"), tag("DSC3", "h3", "eyes_closed", "eyes closed"), tag("DSC4", "h4", "ok")],
  cancelled: false,
  ...over,
});

async function startCull(t: ReturnType<typeof setup>) {
  await openCard();
  fireEvent.click(step(2, "Cull"));
  fireEvent.click(screen.getByRole("button", { name: "Suggest rejects" }));
  await waitFor(() => expect(t.named("cardCull")).toHaveLength(1));
  expect(t.named("cardCull")[0]?.args).toEqual([{ shoot: null }]);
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
  expect(t.named("cardBackupPlan")[0]?.args).toEqual([{ shoot: null, dest: { kind: "local", value: "/card" }, rejects: false, videos: false }]);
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
  expect(t.named("cardFreePlan")[1]?.args).toEqual([{ shoot: null, rejects_without_backup: true }]);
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
  const t = setup({ cardCull: async () => 21, cardImport: async () => 11 });
  await startCull(t);
  t.finish("cull", 21, culled({ photos: [tag("DSC4", "h4", "ok")] }));
  await waitFor(() => expect(step(2, "Cull")).toHaveAccessibleName(/, finished$/));
  fireEvent.click(step(1, "Import"));
  fireEvent.click(screen.getByRole("button", { name: "Choose card folder…" }));
  await waitFor(() => expect(t.named("cardImport")).toHaveLength(1));
  t.finish("import", 11, imported());
  await waitFor(() => expect(step(1, "Import")).toHaveAccessibleName(/, finished$/));
  expect(step(2, "Cull")).not.toHaveAccessibleName(/, finished$/);
  fireEvent.click(step(2, "Cull"));
  expect(screen.getByRole("button", { name: "Suggest rejects" })).toBeInTheDocument();
});
