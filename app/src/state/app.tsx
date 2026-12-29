// SPDX-License-Identifier: GPL-3.0-or-later
// App state as plain React: library items, current view, selected photo, job progress, the export job.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { ExportState as ExportStateName } from "../bindings/ExportState";
import type { Flag } from "../bindings/Flag";
import type { Folder } from "../bindings/Folder";
import type { HashReport } from "../bindings/HashReport";
import type { IpcError } from "../bindings/IpcError";
import type { Item } from "../bindings/Item";
import type { ItemKey } from "../bindings/ItemKey";
import type { JobProgress } from "../bindings/JobProgress";
import type { Query } from "../bindings/Query";
import type { Setting } from "../bindings/Setting";
import type { Sort } from "../bindings/Sort";
import type { JsonValue } from "../bindings/serde_json/JsonValue";
import { errorCode, errorText, useApi } from "../ipc/client";
import { itemId } from "./doc";
import { abortable, JobWatch } from "./jobs";
import { keyStr, rangeKeys, settleKeys, swapKey, toggleKey } from "./selection";

export type ViewName = "start" | "library" | "edit" | "export" | "settings" | "card" | "presets";

/** The four Card steps (S10 §2.7.8). */
export type CardStep = "import" | "cull" | "backup" | "free";
/** Where the Card screen is: kept here so leaving Card (Esc, Library) loses nothing. */
export interface CardRun {
  step: CardStep;
  finished: ReadonlySet<CardStep>;
  /** Counts finished imports: the later steps are keyed by it, so a new card starts them from scratch. */
  gen: number;
}

/** The synced settings (S09 §3.7) by key, each with its typed value. Absent until the settings are read. */
export type Settings = Partial<{ [S in Setting as S["key"]]: S["value"] }>;

/** S09 §3.9: kept as read at start-up, never refreshed mid-run (S10-A31). */
const FROZEN_SETTINGS = ["panel_layout", "control_usage"];

/** One toast at a time (S10 §2.7). */
export interface ToastData {
  text: string;
  action?: { label: string; onClick(): void };
}

export interface Notice {
  text: string;
  /** true: `role="alert"`; false: `role="status"`. */
  alert: boolean;
}

/** The export job lives here, not in a view, so its progress and Cancel survive a view switch. */
export interface ExportState {
  /** The photo the message is about. */
  itemId: string;
  busy: boolean;
  jobId: number | null;
  msg: Notice | null;
}

/** The smart lists of S10 §2.7.2; "rejects" is the Cull result held in `suggestedRejects` (PLAN entry 96). */
export type Smart = "unedited" | "unexported" | "rejects";

/** How Library looks at the photos: the filter chips (S04 item 23), a smart list and the sort. */
export interface LibView {
  sort: Sort;
  descending: boolean;
  kept: boolean;
  rejected: boolean;
  edited: boolean;
  exported: boolean;
  minRating: number;
  smart: Smart | null;
}

export const DEFAULT_VIEW: LibView = {
  sort: "capture_time",
  descending: false,
  kept: false,
  rejected: false,
  edited: false,
  exported: false,
  minRating: 0,
  smart: null,
};

/** True while a chip or a smart list narrows the grid. */
export const narrowed = (v: LibView): boolean => v.kept || v.rejected || v.edited || v.exported || v.minRating > 0 || v.smart !== null;

/** Terms combine with AND, values inside one term with OR (S04 item 23). A smart list's terms win over a chip's. */
function buildQuery(folder: number | null, v: LibView): Query {
  const flags: Flag[] = [...(v.kept ? (["pick"] as const) : []), ...(v.rejected ? (["reject"] as const) : [])];
  const left: ExportStateName[] = ["left", "changed"];
  return {
    folder,
    sort: v.sort,
    descending: v.descending,
    show_paired_jpegs: false,
    filter: {
      min_rating: v.minRating,
      flags: flags.length > 0 ? flags : null,
      edited: v.smart === "unedited" ? false : v.smart === "unexported" || v.edited ? true : null,
      export: v.smart === "unexported" ? left : v.exported ? ["exported"] : null,
      kinds: null,
      offline: null,
    },
  };
}

const REFRESH_DEBOUNCE_MS = 100;
/** S10 §2.7.2: the tile shows a spinner when a photo's action has waited this long. */
const SPINNER_MS = 200;
/** S04 item 13: files per `hash_pending` call. */
const HASH_BATCH = 200;
/** Where there is no grid to name the tiles on screen, the first call waits this long for one. */
const HASH_START_MS = 250;

/** The selection (S10 §2.5): `id` is the anchor and the active photo, `edge` the end ⇧-arrows move. */
interface Sel {
  keys: ItemKey[];
  id: string | null;
  edge: string | null;
}

interface AppState {
  items: Item[];
  /** Folders the user has added; tells "no folder yet" from "folder without photos". */
  folderCount: number;
  folders: Folder[];
  /** The folder the grid shows; null is "All folders". */
  currentFolder: number | null;
  chooseFolder(id: number | null): void;
  /** Takes a folder out of the library (files and edits stay), then reads again; rejects with the command's error. */
  removeFolder(id: number): Promise<void>;
  /** Read the photos and the folder list again (after a trip rename, whose folder changed). */
  refresh(): Promise<void>;
  /** Per photo hash, how often `library_changed` named it: a tile asks again for its `edited` thumbnail when it grows. */
  thumbRev: Readonly<Record<string, number>>;
  /**
   * Start calls this when it is done (S09 §2 item 8): reads `last_folder`, the folders and the settings,
   * then opens Library. Safe to call twice.
   */
  openLibrary(): Promise<void>;
  /** The last query or folder list failed: the empty state would be a lie. */
  loadFailed: boolean;
  view: ViewName;
  setView(v: ViewName): void;
  /** Esc: from Export, Settings, Card or Presets back to the workspace they were opened from. */
  back(): void;
  /** Synced settings; `panel_layout` is the start-up copy (S10-A31). Empty until Library opens. */
  settings: Settings;
  /** Saves one setting; resolves with the error to show inline, or null. */
  setSetting(key: string, value: JsonValue): Promise<IpcError | null>;
  toast: ToastData | null;
  showToast(t: ToastData | null): void;
  /** The focused photo: the anchor of a range and the one Edit opens. */
  selectedId: string | null;
  selected: Item | null;
  /** Moves focus to a photo; the selection stays as it is. */
  select(id: string): void;
  /** Where focus is: the end ⇧-arrows moved to, else `selectedId`. */
  cursorId: string | null;
  /** The selection, in the order it was made. Keys are `ItemKey`s so it survives hashing (S04 item 15). */
  selection: ItemKey[];
  /** The shown photos that are selected, in grid order. */
  selectedItems: Item[];
  isSelected(item: Item): boolean;
  /** Click: this photo alone. */
  selectOne(id: string): void;
  /** ⌘-click: toggles; `follow` also moves focus to it. */
  toggleSel(id: string, follow?: boolean): void;
  /** ⇧-click: from the anchor to this photo. */
  selectTo(id: string): void;
  /** ⇧-arrow: the selection edge moves `delta` photos. */
  extendBy(delta: number): void;
  selectAll(): void;
  selectNone(): void;
  openEdit(id: string): void;
  /** Library's chips, smart list and sort; each change queries again. */
  lib: LibView;
  setLib(patch: Partial<LibView>): void;
  /** Hashes held in memory by the Card screen's Cull; empty until it fills them (PLAN entry 96). */
  suggestedRejects: string[];
  setSuggestedRejects(hashes: string[]): void;
  /** The trips (shoots) imported in this run; empty = the newest shoot (PLAN entry 97, S13 §3.7). */
  cardShoots: readonly string[];
  /** A finished import: its trips become the card's, and the steps finished for an earlier card are cleared. */
  setCardShoots(names: readonly string[]): void;
  /**
   * A trip renamed or merged in Library (S13 §3.7 item 3): `from` becomes `to` in the card's trips (a merge's `to` is the
   * trip it went into; a name that is then listed twice is kept once). The card run and its finished steps stay.
   */
  renameCardShoot(from: string, to: string): void;
  /** The Card screen's run: null until Card is first opened in this run of the app. */
  cardRun: CardRun | null;
  setCardStep(step: CardStep): void;
  finishCardStep(step: CardStep): void;
  /** Put the card run away (Library's in-progress bar): Card unmounts and opens fresh next time. */
  endCardRun(): void;
  /** Photos with an action waiting for their hash for over 200 ms (the tile spinner). */
  working: ReadonlySet<string>;
  /** Photos whose file could not be read while an action waited for its hash. */
  unreadable: ReadonlySet<string>;
  /** One rating call per photo; a pending photo is hashed first (S10 §2.7.2). */
  ratePhotos(photos: Item[], rating: number): Promise<void>;
  setFlagPhotos(photos: Item[], flag: Flag): Promise<void>;
  /** The paths of the tiles on screen, handed to `hash_pending` as `visible`. */
  setVisible(paths: string[]): void;
  /** Running jobs by id, from `job_progress`. */
  jobs: Record<number, JobProgress>;
  watch: JobWatch;
  /** Hash a Pending photo; waits its turn on E_JOB_BUSY, stops when the signal aborts. */
  ensureHashed(path: string, signal?: AbortSignal): Promise<string>;
  notice: Notice | null;
  setNotice(n: Notice | null): void;
  exportState: ExportState | null;
  exportPhoto(photo: Item): Promise<void>;
}

/** One empty list: a fresh `[]` per render would re-run every effect that depends on the card's trips. */
const NO_SHOOTS: readonly string[] = [];

const Ctx = createContext<AppState | null>(null);

/** Drops learned hashes whose photo is no longer `Pending` in `items` and has no action queued (`busy`): the list then holds its key. */
export function prunePending(hashes: Map<string, string>, items: Item[], busy: Map<string, number>): void {
  const pending = new Set(items.flatMap((i) => ("Pending" in i.key ? [i.key.Pending] : [])));
  for (const path of hashes.keys()) if (!pending.has(path) && !busy.has(path)) hashes.delete(path);
}

/** Queues `step` behind the earlier actions on `id`; the entry is removed once the last queued action settles. */
export function enqueue<T>(tails: Map<string, Promise<T>>, id: string, first: T, step: () => Promise<T>): Promise<T> {
  const queued = (tails.get(id) ?? Promise.resolve(first)).then(step);
  tails.set(id, queued);
  const settle = () => {
    if (tails.get(id) === queued) tails.delete(id);
  };
  queued.then(settle, settle);
  return queued;
}

export function useApp(): AppState {
  const s = useContext(Ctx);
  if (!s) throw new Error("useApp outside AppProvider");
  return s;
}

export function AppProvider({ children }: { children: ReactNode }) {
  const { commands, events, pickFolder } = useApi();
  const [rawItems, setRawItems] = useState<Item[]>([]);
  const [lib, setLibState] = useState<LibView>(DEFAULT_VIEW);
  const [suggestedRejects, setSuggestedRejects] = useState<string[]>([]);
  const [cardShoots, setCardShootsState] = useState<readonly string[]>(NO_SHOOTS);
  const [cardRun, setCardRun] = useState<CardRun | null>(null);
  const [folderCount, setFolderCount] = useState(0);
  const [loadFailed, setLoadFailed] = useState(false);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [currentFolder, setCurrentFolder] = useState<number | null>(null);
  const [thumbRev, setThumbRev] = useState<Record<string, number>>({});
  const [view, setViewState] = useState<ViewName>("start");
  const [settings, setSettings] = useState<Settings>({});
  const [toast, showToast] = useState<ToastData | null>(null);
  const [sel, setSel] = useState<Sel>({ keys: [], id: null, edge: null });
  const [working, setWorking] = useState<ReadonlySet<string>>(new Set());
  const [unreadable, setUnreadable] = useState<ReadonlySet<string>>(new Set());
  const [jobs, setJobs] = useState<Record<number, JobProgress>>({});
  const [notice, setNotice] = useState<Notice | null>(null);
  const [exportState, setExportState] = useState<ExportState | null>(null);
  const [watch] = useState(() => new JobWatch());
  const seq = useRef(0);
  const folderRef = useRef<number | null>(null);
  const viewRef = useRef<ViewName>("start");
  const origin = useRef<ViewName>("library");
  const opening = useRef<Promise<void> | null>(null);
  /** Every library command answers with the open error until Start is done (STATE entries 69, 71). */
  const ready = useRef(false);
  const libRef = useRef<LibView>(DEFAULT_VIEW);
  /** True while the last query or the folder list shows a file still to be hashed. */
  const pendingLeft = useRef(false);
  const pumping = useRef(false);
  /** Set when the loop gave up (cancel, failed call, nothing hashed); a new scan clears it. */
  const halted = useRef(false);
  const quitting = useRef(false);
  const lastRefresh = useRef<Promise<void>>(Promise.resolve());
  const visible = useRef<string[]>([]);
  /** Hashes learned from `photo_hashed` and `ensure_hashed`, by photo id (its path). */
  const hashes = useRef(new Map<string, string>());
  const hashLock = useRef<Promise<unknown>>(Promise.resolve());
  const tails = useRef(new Map<string, Promise<boolean>>());
  const live = useRef(new Map<string, number>());
  const dead = useRef(new Set<string>());

  // The shown photos: the query's, narrowed to the Cull result for the "Suggested rejects" list.
  const items = useMemo(() => {
    if (lib.smart !== "rejects") return rawItems;
    const hot = new Set(suggestedRejects);
    return rawItems.filter((i) => "Hash" in i.key && hot.has(i.key.Hash));
  }, [rawItems, lib.smart, suggestedRejects]);
  const itemsRef = useRef(items);
  itemsRef.current = items;

  const setView = useCallback((v: ViewName) => {
    if ((viewRef.current === "library" || viewRef.current === "edit") && v !== viewRef.current) origin.current = viewRef.current;
    viewRef.current = v;
    setViewState(v);
    if (v === "card") setCardRun((r) => r ?? { step: "import", finished: new Set(), gen: 0 });
  }, []);
  const setCardShoots = useCallback((names: readonly string[]) => {
    setCardShootsState(names.length === 0 ? NO_SHOOTS : names);
    setCardRun((r) => r && { step: r.step, finished: new Set(), gen: r.gen + 1 });
  }, []);
  const renameCardShoot = useCallback((from: string, to: string) => {
    setCardShootsState((names) => (names.includes(from) ? [...new Set(names.map((n) => (n === from ? to : n)))] : names));
  }, []);
  const endCardRun = useCallback(() => setCardRun(null), []);
  const setCardStep = useCallback((step: CardStep) => setCardRun((r) => ({ finished: new Set(), gen: 0, ...r, step })), []);
  const finishCardStep = useCallback(
    (step: CardStep) => setCardRun((r) => (r?.finished.has(step) ? r : { step: r?.step ?? step, finished: new Set(r?.finished).add(step), gen: r?.gen ?? 0 })),
    [],
  );
  const back = useCallback(() => {
    if (viewRef.current === "export" || viewRef.current === "settings" || viewRef.current === "card" || viewRef.current === "presets") {
      setView(origin.current);
    }
  }, [setView]);

  const refresh = useCallback((): Promise<void> => {
    if (!ready.current) return Promise.resolve();
    const n = ++seq.current;
    return Promise.all([commands.libraryQuery(buildQuery(folderRef.current, libRef.current)), commands.libraryFolders()])
      .then(([it, fo]) => {
        if (n !== seq.current) return; // a newer refresh is in flight
        pendingLeft.current = it.some((i) => "Pending" in i.key) || fo.some((f) => f.pending > 0);
        prunePending(hashes.current, it, live.current);
        setRawItems(it);
        setSel((s) => {
          const keys = settleKeys(s.keys, it);
          return keys === s.keys ? s : { ...s, keys };
        });
        setFolders(fo);
        setFolderCount(fo.length);
        setLoadFailed(false);
      })
      .catch((e) => {
        if (n !== seq.current) return;
        setLoadFailed(true);
        setNotice({ text: errorText(e), alert: true });
      });
  }, [commands]);

  /** S04 item 15: the key `Pending(path)` is `Hash(hash)` from now on, in the selection and in the shown photos. */
  const swapHashed = useCallback((path: string, hash: string) => {
    hashes.current.set(path, hash);
    setSel((s) => ({ ...s, keys: swapKey(s.keys, path, hash) }));
    setRawItems((r) =>
      r.some((i) => "Pending" in i.key && i.key.Pending === path)
        ? r.map((i) => ("Pending" in i.key && i.key.Pending === path ? { ...i, key: { Hash: hash } } : i))
        : r,
    );
  }, []);

  /**
   * S04 item 13: hash what is pending, `HASH_BATCH` files a call, the tiles on screen first, and read the library
   * again when each call ends. Stops when nothing is left, a call hashes no file (the rest failed), on cancel and at quit.
   */
  const pump = useCallback(async () => {
    if (pumping.current || !ready.current) return;
    pumping.current = true;
    let hashed = 0;
    let failed = 0;
    try {
      while (pendingLeft.current && !quitting.current && !halted.current) {
        const mark = watch.count;
        let job: number;
        try {
          job = await commands.libraryHashPending({ max_files: HASH_BATCH, visible: visible.current });
        } catch (e) {
          if (errorCode(e) === "E_JOB_BUSY") {
            await watch.nextDone(mark); // a scan or another job is running: its end is our turn
            continue;
          }
          if (errorCode(e)) setNotice({ text: errorText(e), alert: true });
          halted.current = true;
          break;
        }
        let rep: HashReport;
        try {
          const done = await watch.wait(job);
          if (done.result.kind !== "hash_pending") break;
          rep = done.result.value;
        } catch {
          halted.current = true; // job_failed already told the person
          break;
        }
        hashed += rep.hashed;
        failed += rep.failed.length;
        await lastRefresh.current; // the job_done handler's one query for this call
        if (rep.cancelled || rep.hashed === 0) {
          halted.current = true; // cancelled, or only unreadable files are left: a new scan tries again
          break;
        }
      }
    } finally {
      pumping.current = false;
    }
    if (failed > 0) setNotice({ text: `${failed} photo${failed === 1 ? "" : "s"} could not be read.`, alert: true });
    else if (hashed > 0) setNotice({ text: `Read ${hashed} photo${hashed === 1 ? "" : "s"}.`, alert: false });
  }, [commands, watch]);

  const openLibrary = useCallback(() => {
    opening.current ??= (async () => {
      const [last, fo, st] = await Promise.all([
        commands.localGet({ key: "last_folder" }).catch(() => null),
        commands.libraryFolders().catch(() => [] as Folder[]),
        commands.settingsGet().catch(() => null),
      ]);
      // S09-A22: a folder that is set, still listed and plugged in; else "All folders".
      const f = typeof last === "number" ? fo.find((x) => x.id === last) : undefined;
      folderRef.current = f && !f.offline ? f.id : null;
      setCurrentFolder(folderRef.current);
      if (typeof st === "object" && st !== null && !Array.isArray(st)) setSettings(st as Settings);
      ready.current = true;
      await refresh();
      setView("library");
      // The grid starts the first call as soon as it knows which tiles are on screen (`setVisible`); this covers a
      // view with no grid.
      setTimeout(() => void pump(), HASH_START_MS);
    })();
    return opening.current;
  }, [commands, refresh, setView, pump]);

  const chooseFolder = useCallback(
    (id: number | null) => {
      folderRef.current = id;
      setCurrentFolder(id);
      void refresh();
    },
    [refresh],
  );

  const removeFolder = useCallback(
    async (id: number) => {
      await commands.libraryRemoveFolder(id);
      if (folderRef.current === id) chooseFolder(null); // reads again
      else await refresh();
    },
    [commands, chooseFolder, refresh],
  );

  const setLib = useCallback(
    (patch: Partial<LibView>) => {
      libRef.current = { ...libRef.current, ...patch };
      setLibState(libRef.current);
      void refresh();
    },
    [refresh],
  );

  const setSetting = useCallback(
    async (key: string, value: JsonValue): Promise<IpcError | null> => {
      try {
        await commands.settingsSet({ key, value });
        return null;
      } catch (e) {
        return e as IpcError;
      }
    },
    [commands],
  );

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    // A scan sends many library_changed events; one query per burst.
    const refreshSoon = () => {
      clearTimeout(timer);
      timer = setTimeout(refresh, REFRESH_DEBOUNCE_MS);
    };
    const ended = (job: number) =>
      setJobs((j) => {
        const rest = { ...j };
        delete rest[job];
        return rest;
      });
    const offs = [
      events.on("library_changed", ({ hashes }) => {
        if (hashes.length > 0) {
          setThumbRev((r) => {
            const next = { ...r };
            for (const h of hashes) next[h] = (next[h] ?? 0) + 1;
            return next;
          });
        }
        refreshSoon();
      }),
      events.on("settings_changed", ({ keys }) => {
        commands
          .settingsGet()
          .then((fresh) => {
            if (typeof fresh !== "object" || fresh === null || Array.isArray(fresh)) return;
            const f = fresh as Record<string, unknown>;
            setSettings((cur) => {
              const next: Record<string, unknown> = { ...cur };
              for (const k of keys) if (!FROZEN_SETTINGS.includes(k) && k in f) next[k] = f[k];
              return next as Settings;
            });
          })
          .catch(() => {}); // not open yet: openLibrary reads everything
      }),
      events.on("job_progress", (p) => setJobs((j) => ({ ...j, [p.job]: p }))),
      events.on("photo_hashed", ({ path, hash }) => swapHashed(path, hash)),
      events.on("job_done", (d) => {
        ended(d.job);
        watch.done(d);
        if (d.result.kind === "scan") {
          const r = d.result.value;
          setNotice({
            text: `${r.cancelled ? "Stopped" : "Done"}: ${r.pending} new photos to read, ${r.unreadable} unreadable.`,
            alert: false,
          });
          halted.current = false;
          dead.current.clear(); // a new read of the folder gives a dropped photo another chance
          setUnreadable(new Set());
        }
        const again = refresh();
        lastRefresh.current = again;
        if (d.result.kind === "scan") void again.then(pump);
      }),
      events.on("job_failed", (f) => {
        ended(f.job);
        watch.failed(f);
        // The hash and export jobs report to whoever waits for them.
        if (f.kind === "scan" || f.kind === "hash_pending") setNotice({ text: errorText(f.error), alert: true });
      }),
    ];
    const quit = () => (quitting.current = true);
    window.addEventListener("pagehide", quit);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pagehide", quit);
      offs.forEach((off) => off());
    };
  }, [events, commands, refresh, watch, swapHashed, pump]);

  const ensureHashed = useCallback(
    async (path: string, signal?: AbortSignal): Promise<string> => {
      for (;;) {
        signal?.throwIfAborted();
        const mark = watch.count; // a job ending between the refusal and the wait must not be missed
        try {
          const job = await abortable(commands.libraryEnsureHashed({ path }), signal);
          const done = await abortable(watch.wait(job), signal);
          if (done.result.kind !== "ensure_hashed") throw new Error("unexpected job result");
          return done.result.value;
        } catch (e) {
          if (signal?.aborted || errorCode(e) !== "E_JOB_BUSY") throw e;
          await abortable(watch.nextDone(mark), signal);
        }
      }
    },
    [commands, watch],
  );

  const exportPhoto = useCallback(
    async (photo: Item) => {
      const id = itemId(photo);
      const patch = (p: Partial<ExportState>) =>
        setExportState((s) => ({ itemId: id, busy: false, jobId: null, msg: null, ...(s?.itemId === id ? s : {}), ...p }));
      setExportState({ itemId: id, busy: false, jobId: null, msg: null });
      try {
        const dest = await pickFolder();
        if (!dest) return;
        patch({ busy: true });
        const key: ItemKey =
          "Pending" in photo.key ? { Hash: await ensureHashed(photo.path ?? photo.key.Pending) } : photo.key;
        const plan = await commands.exportPlan({
          keys: [key],
          // ponytail: fixed settings (JPEG q90, original size, file name); the Export workspace (S10 §2.7.5) adds the controls.
          settings: {
            dest,
            format: "jpeg",
            quality: 90,
            resize: "Original",
            enlarge: "None",
            name: "{name}",
            metadata: "no_gps",
            scope: "all",
            jobs: 2,
            every_version: false,
          },
        });
        if (plan.items.length === 0) {
          const why = plan.skipped.map(([, reason]) => reason).join(", ");
          patch({ msg: { text: `Nothing exported${why ? `: ${why}` : ""}`, alert: true } });
          return;
        }
        const job = await commands.exportRun({ plan });
        patch({ jobId: job });
        const rep = (await watch.wait(job)).result.value;
        if (rep === null || typeof rep === "string" || !("written" in rep)) throw new Error("unexpected job result");
        const n = rep.written.length;
        const parts = [`Exported ${n} photo${n === 1 ? "" : "s"} to ${dest}`];
        if (rep.failed.length > 0) parts.push(`${rep.failed.length} failed (${rep.failed[0][1]})`);
        if (plan.skipped.length > 0) parts.push(`${plan.skipped.length} skipped`);
        if (rep.cancelled) parts.push("cancelled");
        if (rep.stopped) parts.push(`stopped: ${rep.stopped}`);
        patch({ msg: { text: parts.join(", "), alert: (n === 0 && rep.failed.length > 0) || rep.stopped !== null } });
      } catch (e) {
        patch({ msg: { text: errorText(e), alert: true } });
      } finally {
        patch({ busy: false, jobId: null });
      }
    },
    [commands, pickFolder, ensureHashed, watch],
  );

  // The selection (S10 §2.5). Photos are told apart by `itemId` (their path), which hashing does not change.
  const indexOf = useCallback((id: string | null) => itemsRef.current.findIndex((i) => itemId(i) === id), []);
  const select = useCallback((id: string) => setSel((s) => ({ ...s, id, edge: null })), []);
  const selectOne = useCallback(
    (id: string) => {
      const key = itemsRef.current[indexOf(id)]?.key;
      setSel({ keys: key ? [key] : [], id, edge: null });
    },
    [indexOf],
  );
  const toggleSel = useCallback(
    (id: string, follow = false) => {
      const key = itemsRef.current[indexOf(id)]?.key;
      if (!key) return;
      setSel((s) => ({ keys: toggleKey(s.keys, key), id: follow || s.id === null ? id : s.id, edge: follow || s.id === null ? null : s.edge }));
    },
    [indexOf],
  );
  const selectTo = useCallback(
    (id: string) =>
      setSel((s) => {
        const a = indexOf(s.id);
        const b = indexOf(id);
        if (a < 0 || b < 0) return s;
        return { keys: rangeKeys(itemsRef.current, a, b), id: s.id, edge: id };
      }),
    [indexOf],
  );
  const extendBy = useCallback(
    (delta: number) =>
      setSel((s) => {
        const list = itemsRef.current;
        if (list.length === 0) return s;
        const a = Math.max(0, indexOf(s.id)); // nothing focused yet: start from the first photo
        const to = Math.min(list.length - 1, Math.max(0, (s.edge === null && s.id === null ? 0 : indexOf(s.edge ?? s.id)) + delta));
        return { keys: rangeKeys(list, a, to), id: s.id ?? itemId(list[a]), edge: itemId(list[to]) };
      }),
    [indexOf],
  );
  const selectAll = useCallback(() => setSel((s) => ({ ...s, keys: itemsRef.current.map((i) => i.key) })), []);
  const selectNone = useCallback(() => setSel((s) => ({ ...s, keys: [] })), []);
  const selectedKeys = useMemo(() => new Set(sel.keys.map(keyStr)), [sel.keys]);
  const selectedItems = useMemo(() => items.filter((i) => selectedKeys.has(keyStr(i.key))), [items, selectedKeys]);
  const isSelected = useCallback((item: Item) => selectedKeys.has(keyStr(item.key)), [selectedKeys]);

  /**
   * One action on one photo, queued behind that photo's earlier actions. A pending photo is hashed first, one at a
   * time across the app; `E_FILE_UNREADABLE` drops this photo's queued actions. Resolves true when it was dropped.
   */
  const photoOp = useCallback(
    (photo: Item, run: (hash: string) => Promise<unknown>): Promise<boolean> => {
      const id = itemId(photo);
      live.current.set(id, (live.current.get(id) ?? 0) + 1);
      const timer = setTimeout(() => setWorking((w) => new Set(w).add(id)), SPINNER_MS);
      const step = async (): Promise<boolean> => {
        try {
          if (dead.current.has(id)) return true; // inside the try: the spinner timer below is cleared on every path
          let hash = "Hash" in photo.key ? photo.key.Hash : hashes.current.get(id);
          if (hash === undefined) {
            const path = photo.path ?? ("Pending" in photo.key ? photo.key.Pending : "");
            const next = hashLock.current.then(() => ensureHashed(path));
            hashLock.current = next.catch(() => {});
            hash = await next;
            swapHashed(path, hash);
          }
          await run(hash);
          return false;
        } catch (e) {
          if (errorCode(e) === "E_FILE_UNREADABLE") {
            dead.current.add(id);
            setUnreadable((u) => new Set(u).add(id));
            return true;
          }
          setNotice({ text: errorText(e), alert: true });
          return false;
        } finally {
          clearTimeout(timer);
          const left = (live.current.get(id) ?? 1) - 1;
          if (left > 0) live.current.set(id, left);
          else {
            live.current.delete(id);
            setWorking((w) => {
              const rest = new Set(w);
              rest.delete(id);
              return rest;
            });
          }
        }
      };
      return enqueue(tails.current, id, false, step);
    },
    [ensureHashed, swapHashed],
  );

  const onPhotos = useCallback(
    async (photos: Item[], run: (hash: string) => Promise<unknown>) => {
      const dropped = (await Promise.all(photos.map((p) => photoOp(p, run)))).filter(Boolean).length;
      if (dropped > 0) {
        showToast({ text: `Could not read ${dropped} photo${dropped === 1 ? "" : "s"}; the changes were dropped.` });
      }
    },
    [photoOp],
  );
  const ratePhotos = useCallback(
    (photos: Item[], rating: number) => onPhotos(photos, (hash) => commands.librarySetRating({ hash, rating })),
    [commands, onPhotos],
  );
  const setFlagPhotos = useCallback(
    (photos: Item[], flag: Flag) => onPhotos(photos, (hash) => commands.librarySetFlag({ hash, flag })),
    [commands, onPhotos],
  );
  const setVisible = useCallback(
    (paths: string[]) => {
      visible.current = paths;
      if (paths.length > 0 && pendingLeft.current && !halted.current) void pump(); // the grid is up: start (a running loop ignores it)
    },
    [pump],
  );

  const value = useMemo<AppState>(
    () => ({
      items,
      folderCount,
      folders,
      currentFolder,
      chooseFolder,
      removeFolder,
      refresh,
      thumbRev,
      openLibrary,
      loadFailed,
      view,
      setView,
      back,
      settings,
      setSetting,
      toast,
      showToast,
      selectedId: sel.id,
      selected: items.find((i) => itemId(i) === sel.id) ?? null,
      select,
      cursorId: sel.edge ?? sel.id,
      selection: sel.keys,
      selectedItems,
      isSelected,
      selectOne,
      toggleSel,
      selectTo,
      extendBy,
      selectAll,
      selectNone,
      openEdit: (id) => {
        select(id);
        setView("edit");
      },
      lib,
      setLib,
      suggestedRejects,
      setSuggestedRejects,
      cardShoots,
      setCardShoots,
      renameCardShoot,
      cardRun,
      endCardRun,
      setCardStep,
      finishCardStep,
      working,
      unreadable,
      ratePhotos,
      setFlagPhotos,
      setVisible,
      jobs,
      watch,
      ensureHashed,
      notice,
      setNotice,
      exportState,
      exportPhoto,
    }),
    [items, folderCount, folders, currentFolder, chooseFolder, removeFolder, refresh, thumbRev, openLibrary, loadFailed, view, setView, back, settings, setSetting, toast, sel, select, selectedItems, isSelected, selectOne, toggleSel, selectTo, extendBy, selectAll, selectNone, lib, setLib, suggestedRejects, cardShoots, setCardShoots, renameCardShoot, cardRun, endCardRun, setCardStep, finishCardStep, working, unreadable, ratePhotos, setFlagPhotos, setVisible, jobs, watch, ensureHashed, notice, exportState, exportPhoto],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
