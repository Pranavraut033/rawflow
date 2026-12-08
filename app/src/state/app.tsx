// SPDX-License-Identifier: GPL-3.0-or-later
// App state as plain React: library items, current view, selected photo, job progress, the export job.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Folder } from "../bindings/Folder";
import type { IpcError } from "../bindings/IpcError";
import type { Item } from "../bindings/Item";
import type { ItemKey } from "../bindings/ItemKey";
import type { JobProgress } from "../bindings/JobProgress";
import type { Query } from "../bindings/Query";
import type { Setting } from "../bindings/Setting";
import type { JsonValue } from "../bindings/serde_json/JsonValue";
import { errorCode, errorText, useApi } from "../ipc/client";
import { itemId } from "./doc";
import { abortable, JobWatch } from "./jobs";

export type ViewName = "start" | "library" | "edit" | "export" | "settings";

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

// ponytail: one fixed query (by capture time) for the open folder or all folders; filters come with the full Library.
const query = (folder: number | null): Query => ({
  folder,
  sort: "capture_time",
  descending: false,
  show_paired_jpegs: false,
  filter: { min_rating: 0, flags: null, edited: null, export: null, kinds: null, offline: null },
});

const REFRESH_DEBOUNCE_MS = 100;

interface AppState {
  items: Item[];
  /** Folders the user has added; tells "no folder yet" from "folder without photos". */
  folderCount: number;
  folders: Folder[];
  /** The folder the grid shows; null is "All folders". */
  currentFolder: number | null;
  chooseFolder(id: number | null): void;
  /**
   * Start calls this when it is done (S09 §2 item 8): reads `last_folder`, the folders and the settings,
   * then opens Library. Safe to call twice.
   */
  openLibrary(): Promise<void>;
  /** The last query or folder list failed: the empty state would be a lie. */
  loadFailed: boolean;
  view: ViewName;
  setView(v: ViewName): void;
  /** Esc: from Export or Settings back to the workspace they were opened from. */
  back(): void;
  /** Synced settings; `panel_layout` is the start-up copy (S10-A31). Empty until Library opens. */
  settings: Settings;
  /** Saves one setting; resolves with the error to show inline, or null. */
  setSetting(key: string, value: JsonValue): Promise<IpcError | null>;
  toast: ToastData | null;
  showToast(t: ToastData | null): void;
  selectedId: string | null;
  selected: Item | null;
  select(id: string): void;
  openEdit(id: string): void;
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

const Ctx = createContext<AppState | null>(null);

export function useApp(): AppState {
  const s = useContext(Ctx);
  if (!s) throw new Error("useApp outside AppProvider");
  return s;
}

export function AppProvider({ children }: { children: ReactNode }) {
  const { commands, events, pickFolder } = useApi();
  const [items, setItems] = useState<Item[]>([]);
  const [folderCount, setFolderCount] = useState(0);
  const [loadFailed, setLoadFailed] = useState(false);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [currentFolder, setCurrentFolder] = useState<number | null>(null);
  const [view, setViewState] = useState<ViewName>("start");
  const [settings, setSettings] = useState<Settings>({});
  const [toast, showToast] = useState<ToastData | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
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

  const setView = useCallback((v: ViewName) => {
    if ((viewRef.current === "library" || viewRef.current === "edit") && v !== viewRef.current) origin.current = viewRef.current;
    viewRef.current = v;
    setViewState(v);
  }, []);
  const back = useCallback(() => {
    if (viewRef.current === "export" || viewRef.current === "settings") setView(origin.current);
  }, [setView]);

  const refresh = useCallback((): Promise<void> => {
    if (!ready.current) return Promise.resolve();
    const n = ++seq.current;
    return Promise.all([commands.libraryQuery(query(folderRef.current)), commands.libraryFolders()])
      .then(([it, fo]) => {
        if (n !== seq.current) return; // a newer refresh is in flight
        setItems(it);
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
    })();
    return opening.current;
  }, [commands, refresh, setView]);

  const chooseFolder = useCallback(
    (id: number | null) => {
      folderRef.current = id;
      setCurrentFolder(id);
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
      events.on("library_changed", refreshSoon),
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
      events.on("job_done", (d) => {
        ended(d.job);
        watch.done(d);
        if (d.result.kind === "scan") {
          const r = d.result.value;
          setNotice({
            text: `${r.cancelled ? "Stopped" : "Done"}: ${r.pending} new photos to read, ${r.unreadable} unreadable.`,
            alert: false,
          });
        }
        refresh();
      }),
      events.on("job_failed", (f) => {
        ended(f.job);
        watch.failed(f);
        // The hash and export jobs report to whoever waits for them.
        if (f.kind === "scan" || f.kind === "hash_pending") setNotice({ text: errorText(f.error), alert: true });
      }),
    ];
    return () => {
      clearTimeout(timer);
      offs.forEach((off) => off());
    };
  }, [events, commands, refresh, watch]);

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
            metadata: "all",
            scope: "all",
            jobs: 2,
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
        if (typeof rep === "string" || !("written" in rep)) throw new Error("unexpected job result");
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

  const value = useMemo<AppState>(
    () => ({
      items,
      folderCount,
      folders,
      currentFolder,
      chooseFolder,
      openLibrary,
      loadFailed,
      view,
      setView,
      back,
      settings,
      setSetting,
      toast,
      showToast,
      selectedId,
      selected: items.find((i) => itemId(i) === selectedId) ?? null,
      select: setSelectedId,
      openEdit: (id) => {
        setSelectedId(id);
        setView("edit");
      },
      jobs,
      watch,
      ensureHashed,
      notice,
      setNotice,
      exportState,
      exportPhoto,
    }),
    [items, folderCount, folders, currentFolder, chooseFolder, openLibrary, loadFailed, view, setView, back, settings, setSetting, toast, selectedId, jobs, watch, ensureHashed, notice, exportState, exportPhoto],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
