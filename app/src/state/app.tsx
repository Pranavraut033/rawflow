// SPDX-License-Identifier: GPL-3.0-or-later
// App state as plain React: library items, current view, selected photo, job progress, the export job.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Item } from "../bindings/Item";
import type { ItemKey } from "../bindings/ItemKey";
import type { JobProgress } from "../bindings/JobProgress";
import type { Query } from "../bindings/Query";
import { errorCode, errorText, useApi } from "../ipc/client";
import { itemId } from "./doc";
import { abortable, JobWatch } from "./jobs";

export type ViewName = "library" | "edit";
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

// ponytail: one fixed query (every folder, by capture time); filters and folders come with the full Library.
const QUERY: Query = {
  folder: null,
  sort: "capture_time",
  descending: false,
  show_paired_jpegs: false,
  filter: { min_rating: 0, flags: null, edited: null, export: null, kinds: null, offline: null },
};

const REFRESH_DEBOUNCE_MS = 100;

interface AppState {
  items: Item[];
  /** Folders the user has added; tells "no folder yet" from "folder without photos". */
  folderCount: number;
  /** The last query or folder list failed: the empty state would be a lie. */
  loadFailed: boolean;
  view: ViewName;
  setView(v: ViewName): void;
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
  const [view, setView] = useState<ViewName>("library");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [jobs, setJobs] = useState<Record<number, JobProgress>>({});
  const [notice, setNotice] = useState<Notice | null>(null);
  const [exportState, setExportState] = useState<ExportState | null>(null);
  const [watch] = useState(() => new JobWatch());
  const seq = useRef(0);

  const refresh = useCallback(() => {
    const n = ++seq.current;
    Promise.all([commands.libraryQuery(QUERY), commands.libraryFolders()])
      .then(([it, fo]) => {
        if (n !== seq.current) return; // a newer refresh is in flight
        setItems(it);
        setFolderCount(fo.length);
        setLoadFailed(false);
      })
      .catch((e) => {
        if (n !== seq.current) return;
        setLoadFailed(true);
        setNotice({ text: errorText(e), alert: true });
      });
  }, [commands]);

  useEffect(() => {
    refresh();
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
  }, [events, refresh, watch]);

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
      loadFailed,
      view,
      setView,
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
    [items, folderCount, loadFailed, view, selectedId, jobs, watch, ensureHashed, notice, exportState, exportPhoto],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
