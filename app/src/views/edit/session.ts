// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit view's state for one photo: the preview session and its render loop, the document on screen,
// every write to the library (one chain, so flush -> undo lands in order), and the view (zoom, before/after, crop).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { EditDoc } from "../../bindings/EditDoc";
import type { Flag } from "../../bindings/Flag";
import type { Group } from "../../bindings/Group";
import type { Histogram } from "../../bindings/Histogram";
import type { Item } from "../../bindings/Item";
import type { Meta } from "../../bindings/Meta";
import type { Origin } from "../../bindings/Origin";
import { errorCode, errorText, useApi } from "../../ipc/client";
import { acceptFrame, noFrames, parseFrame, type FrameOrder } from "../../ipc/frame";
import { openLatest } from "../../ipc/previewOpen";
import { latency } from "../../perf/latency";
import { useApp } from "../../state/app";
import { EMPTY_DOC, readGeometry, withBasic, withGeometry } from "../../state/doc";
import { MAX_ZOOM, outSize, panBy, zoomAt, type ViewPos } from "./viewMath";
import { useHelp } from "../../state/help";
import type { EditApi } from "./context";

/** The app clipboard of S05 §2.6: memory only, shared by every photo of the run. */
export const clipboard: { doc: EditDoc | null } = { doc: null };

export type Status = "none" | "loading" | "current" | "newer" | "unreadable";
export type Rect = [number, number, number, number];

/** What the user sees of the photo besides the document (S10 §2.7.3). */
export interface ViewState {
  zoom: "fit" | number;
  center: [number, number];
  clipH: boolean;
  clipS: boolean;
  /** `\` held. */
  hold: boolean;
  split: boolean;
  cropping: boolean;
  picking: boolean;
  /** The Level flyout is open: an alignment grid is drawn over the photo. */
  levelling: boolean;
}

const VIEW0: ViewState = { zoom: "fit", center: [0.5, 0.5], clipH: false, clipS: false, hold: false, split: false, cropping: false, picking: false, levelling: false };

/** S03 §2 item 16: the full-quality frame follows 150 ms after the last drag change. */
export const SETTLE_MS = 150;
/** S10 §2.7.3: the spinner on the photo after 200 ms. */
export const SPINNER_MS = 200;
const PAN_STEP = 0.1;

/** S03-A5: the slower-preview notice shows once per app start, however it arrives. */
export const slowNotice = { shown: false };
const SLOW_TEXT = "Using the slower preview (no graphics acceleration).";

export interface Flush {
  all(): void;
  on(fn: () => void): () => void;
}

interface Live {
  session: number | null;
  hash: string | null;
  doc: EditDoc;
  view: ViewState;
  /** The newest request id; ids are shared by every kind of frame. */
  nextId: number;
  order: FrameOrder;
  beforeOrder: FrameOrder;
  /** Slider input time by request id, for the latency readout. */
  starts: Map<number, number>;
  /** The straighten angle each main request was rendered at, to know the angle of the frame on screen. */
  angles: Map<number, number>;
  /** The view each main request was rendered for (Canvas shows the difference by CSS until it arrives). */
  views: Map<number, ViewPos>;
  histId: number;
  chain: Promise<unknown>;
  /** Writes queued or running. */
  queued: number;
  /** A drag whose full frame has not been sent yet. */
  dragging: boolean;
  hovering: boolean;
  /** The preview runs on the CPU: histograms wait for idle (S03 §2 item 19). */
  cpu: boolean;
  renders: number;
  settle?: ReturnType<typeof setTimeout>;
  spin?: ReturnType<typeof setTimeout>;
  writable: boolean;
}

/** The canvas in `ref` (made on first use) at `width` × `height`; it is resized only when the size changes. */
export function sized(ref: { current: HTMLCanvasElement | null }, width: number, height: number): HTMLCanvasElement {
  const cv = (ref.current ??= document.createElement("canvas"));
  // Assigning width or height clears the canvas and reallocates it: only when the size changed.
  if (cv.width !== width) cv.width = width;
  if (cv.height !== height) cv.height = height;
  return cv;
}

export function useEditSession(item: Item | null, flush: Flush) {
  const { commands, events } = useApi();
  const { ensureHashed, watch, showToast, settings } = useApp();
  const help = useHelp();
  const path = item?.path ?? null;
  const keyHash = item && "Hash" in item.key ? item.key.Hash : null;
  const here = item !== null;
  const itemOffline = item?.offline ?? false;

  const mainCanvas = useRef<HTMLCanvasElement>(null);
  const beforeCanvas = useRef<HTMLCanvasElement>(null);
  /** The one off-screen canvas a hover frame is unpacked into before it is scaled onto the photo. */
  const scratch = useRef<HTMLCanvasElement | null>(null);
  const stage = useRef<HTMLDivElement>(null);
  const live = useRef<Live>({
    session: null,
    hash: keyHash,
    doc: EMPTY_DOC,
    view: VIEW0,
    nextId: 0,
    order: noFrames,
    beforeOrder: noFrames,
    starts: new Map(),
    angles: new Map(),
    views: new Map(),
    histId: 0,
    chain: Promise.resolve(),
    queued: 0,
    dragging: false,
    hovering: false,
    cpu: false,
    renders: 0,
    writable: false,
  });

  const [doc, setDoc] = useState<EditDoc>(EMPTY_DOC);
  const [hash, setHash] = useState<string | null>(keyHash);
  const [status, setStatus] = useState<Status>(here ? "loading" : "none");
  const [sessionId, setSessionId] = useState<number | null>(null);
  /** A render failed; the next good frame clears it. */
  const [renderError, setBanner] = useState<string | null>(null);
  /** The photo could not be opened or read; a good frame does not clear it. */
  const [loadError, setLoadError] = useState<string | null>(null);
  const banner = renderError ?? loadError;
  const [histogram, setHistogram] = useState<Histogram | null>(null);
  const [drawn, setDrawn] = useState(false);
  /** Straighten angle of the main frame on screen (Canvas turns it by the difference while a drag waits for renders). */
  const [drawnAngle, setDrawnAngle] = useState(0);
  const [drawnView, setDrawnView] = useState<ViewPos>({ zoom: "fit", center: [0.5, 0.5] });
  const [spinner, setSpinner] = useState(false);
  const [parts, setParts] = useState<Array<[string, string[]]>>([]);
  const [rev, setRev] = useState(0);
  const [offline, setOffline] = useState(itemOffline);
  const [meta, setMeta] = useState<Meta | null>(null);
  const metaRef = useRef<Meta | null>(null);
  metaRef.current = meta;
  const [view, setViewState] = useState<ViewState>(VIEW0);
  const [divider, setDivider] = useState(0.5);

  const disabled =
    !here
      ? "Choose a photo in the filmstrip, or press G for the grid."
      : status === "newer"
        ? "This photo's edits are from a newer version, so the controls are off."
        : status === "unreadable"
          ? "This photo's edits cannot be read, so the controls are off. Reset starts again from the original."
          : hash === null
            ? "Reading this photo…"
            : status === "loading"
              ? "Loading this photo…"
              : null;

  useEffect(() => {
    live.current.view = view;
    live.current.writable = disabled === null;
  });

  const setView = useCallback((patch: Partial<ViewState> | ((v: ViewState) => Partial<ViewState>)) => {
    setViewState((v) => {
      const p = typeof patch === "function" ? patch(v) : patch;
      // The crop frame is drawn over the whole picture, so it starts at Fit.
      const next: Partial<ViewState> = p.cropping ? { ...p, zoom: "fit", center: [0.5, 0.5] } : p;
      // A key held down repeats: the same view must not render again.
      if (Object.entries(next).every(([k, val]) => v[k as keyof ViewState] === val)) return v;
      return { ...v, ...next };
    });
  }, []);

  /** Runs `fn` after every earlier write. `fn` handles its own errors. */
  const enqueue = useCallback((fn: () => Promise<void>) => {
    const l = live.current;
    l.queued++;
    l.chain = l.chain
      .then(fn)
      .catch(() => {})
      .finally(() => l.queued--);
  }, []);

  const busy = useCallback((delta: number) => {
    const l = live.current;
    l.renders = Math.max(0, l.renders + delta);
    if (l.renders > 0 && l.spin === undefined) l.spin = setTimeout(() => setSpinner(true), SPINNER_MS);
    if (l.renders === 0) {
      clearTimeout(l.spin);
      l.spin = undefined;
      setSpinner(false);
    }
  }, []);

  /** Draw a frame unless it is older than the one shown or belongs to another session (S09-A18). */
  const draw = useCallback(
    (buf: ArrayBuffer, lane: "main" | "before", id: number, histJson: string | null) => {
      const f = parseFrame(buf);
      if ("error" in f) return setBanner(f.error);
      const l = live.current;
      // A before frame that lands after hold and split are off would allocate the hidden canvas again.
      if (lane === "before" && !l.view.hold && !l.view.split) return;
      const next = acceptFrame(lane === "main" ? l.order : l.beforeOrder, l.session, f);
      if (!next) return void l.starts.delete(id);
      const cv = (lane === "main" ? mainCanvas : beforeCanvas).current;
      const ctx = cv?.getContext("2d");
      if (!cv || !ctx) return;
      if (lane === "main") l.order = next;
      else l.beforeOrder = next;
      // A hover frame (long edge 320) is scaled into the canvas at its current size, so the photo keeps its size
      // and place while presets are tried; only when the shapes differ (a zoomed view) does the canvas resize.
      const img = new ImageData(f.rgba, f.width, f.height);
      const same = cv.width > 0 && cv.height > 0 && Math.abs(cv.width / cv.height - f.width / f.height) < 0.02;
      if (f.kind === "hover" && same && (cv.width !== f.width || cv.height !== f.height)) {
        const tmp = sized(scratch, f.width, f.height);
        tmp.getContext("2d")?.putImageData(img, 0, 0);
        ctx.drawImage(tmp, 0, 0, cv.width, cv.height);
      } else {
        // Assigning width or height clears the canvas and reallocates it: only when the size changed.
        if (cv.width !== f.width) cv.width = f.width;
        if (cv.height !== f.height) cv.height = f.height;
        ctx.putImageData(img, 0, 0);
      }
      if (lane !== "main") return;
      setDrawn(true);
      if (f.kind === "main") {
        setDrawnAngle(l.angles.get(id) ?? 0);
        const dv = l.views.get(id);
        if (dv) setDrawnView(dv);
        for (const k of l.angles.keys()) if (k <= id) l.angles.delete(k);
        for (const k of l.views.keys()) if (k <= id) l.views.delete(k);
      }
      setBanner(null);
      const t0 = l.starts.get(id);
      // Older requests will never be drawn now: forget their start times.
      for (const k of l.starts.keys()) if (k <= id) l.starts.delete(k);
      // ponytail: the rAF callback runs before the paint, so this under-reports by about one compositing step.
      if (t0 !== undefined) requestAnimationFrame(() => latency.record(performance.now() - t0, f.backend));
      if (histJson !== null && l.session !== null) {
        const hid = ++l.histId;
        commands
          .previewHistogram({ session: l.session, doc_json: histJson })
          .then((h) => hid === l.histId && setHistogram(h))
          .catch(() => {});
      }
    },
    [commands],
  );

  const failed = useCallback((e: unknown) => {
    if (errorCode(e) !== "E_PREVIEW_SUPERSEDED") setBanner(errorText(e));
  }, []);

  const request = useCallback(() => {
    const l = live.current;
    const dpr = window.devicePixelRatio || 1;
    const v = l.view;
    return {
      view: {
        zoom: v.zoom === "fit" ? ("fit" as const) : { ratio: v.zoom },
        center: v.center,
        viewport: [Math.round((stage.current?.clientWidth || 1600) * dpr), Math.round((stage.current?.clientHeight || 1067) * dpr)] as [number, number],
      },
      clip_highlights: v.clipH,
      clip_shadows: v.clipS,
      uncropped: false,
      tones_before_curve: false,
    };
  }, []);

  const renderMain = useCallback(
    (d: EditDoc, dragging: boolean, t0?: number): Promise<void> => {
      const l = live.current;
      if (l.session === null) return Promise.resolve();
      const id = ++l.nextId;
      if (t0 !== undefined) l.starts.set(id, t0);
      l.angles.set(id, readGeometry(d).straighten ?? 0);
      l.views.set(id, { zoom: l.view.zoom, center: l.view.center });
      // While the crop frame is drawn the whole picture shows under it.
      const json = JSON.stringify(l.view.cropping ? withGeometry(d, { crop: undefined }) : d);
      busy(1);
      return commands
        .previewRender({ session: l.session, request_id: id, doc_json: json, before: false, dragging, ...request() })
        .then((buf) => draw(buf, "main", id, dragging && l.cpu ? null : json))
        .catch((e) => {
          l.starts.delete(id);
          failed(e);
        })
        .finally(() => busy(-1));
    },
    [commands, busy, draw, failed, request],
  );

  const renderBefore = useCallback(
    (d: EditDoc): Promise<void> => {
      const l = live.current;
      if (l.session === null) return Promise.resolve();
      const session = l.session;
      return commands
        .editBeforeDoc({ doc_json: JSON.stringify(d) })
        .then((b) => {
          const id = ++l.nextId;
          return commands
            .previewRender({ session, request_id: id, doc_json: JSON.stringify(b), before: true, dragging: false, ...request() })
            .then((buf) => draw(buf, "before", id, null));
        })
        .catch(failed);
    },
    [commands, draw, failed, request],
  );

  /** The picture for `d`; the before frame follows the after frame (one latest-wins lane in the engine). */
  const renderAll = useCallback(
    (d: EditDoc, dragging: boolean, t0?: number) => {
      const l = live.current;
      const main = renderMain(d, dragging, t0);
      if (!dragging && (l.view.hold || l.view.split)) void main.then(() => renderBefore(d));
    },
    [renderMain, renderBefore],
  );

  /** Re-reads the stored document of the photo. `only`: act only when it differs from the one on screen. */
  const reload = useCallback(
    async (opts: { render?: boolean; only?: boolean } = {}) => {
      const l = live.current;
      const h = l.hash;
      if (!h) return;
      try {
        const st = await commands.libraryState({ hash: h });
        if (l.hash !== h) return;
        setOffline(st.offline || itemOffline);
        if ("Current" in st.document) {
          if (opts.only && JSON.stringify(st.document.Current) === JSON.stringify(l.doc)) return;
          l.doc = st.document.Current;
          setDoc(l.doc);
          setStatus("current");
        } else {
          l.doc = EMPTY_DOC;
          setDoc(EMPTY_DOC);
          setStatus("Newer" in st.document ? "newer" : "unreadable");
        }
        setRev((r) => r + 1);
        if (st.look_source === "auto" && st.reason) {
          const reason = st.reason;
          commands
            .autoReasonParts({ reason })
            .then(setParts)
            .catch(() => setParts([]));
        }
        if (opts.render !== false) renderAll(l.doc, false);
      } catch (e) {
        setLoadError(errorText(e));
      }
    },
    [commands, renderAll, itemOffline],
  );

  // On unmount: whatever is waiting is committed to this photo first; then the timers stop.
  useEffect(
    () => () => {
      const l = live.current;
      flush.all();
      clearTimeout(l.settle);
      clearTimeout(l.spin);
    },
    [flush],
  );

  // The preview session of this photo.
  useEffect(() => {
    if (!here) return;
    const l = live.current;
    const hoverBuf = scratch; // the off-screen canvas, not a rendered node: read at cleanup on purpose
    if (path === null) {
      setLoadError("This photo's file is not available.");
      return;
    }
    const cancel = openLatest(
      commands,
      "edit",
      path,
      (s) => {
        l.session = s;
        setSessionId(s);
      },
      (e) => setLoadError(errorText(e)),
    );
    return () => {
      cancel();
      if (l.session !== null) commands.previewClose({ session: l.session }).catch(() => {});
      l.session = null;
      l.order = noFrames;
      l.beforeOrder = noFrames;
      if (hoverBuf.current) hoverBuf.current.width = hoverBuf.current.height = 0;
    };
  }, [commands, here, path]);

  // With neither hold nor split on, the before canvas is hidden: free its pixels; the next before frame starts afresh.
  useEffect(() => {
    if (view.hold || view.split) return;
    const cv = beforeCanvas.current;
    if (cv && (cv.width > 0 || cv.height > 0)) cv.width = cv.height = 0;
    live.current.beforeOrder = noFrames;
  }, [view.hold, view.split]);

  // A pending photo is hashed first (S04).
  useEffect(() => {
    if (keyHash !== null) return setHash(keyHash);
    if (path === null) return;
    const abort = new AbortController();
    ensureHashed(path, abort.signal)
      .then(setHash)
      .catch((e) => !abort.signal.aborted && setLoadError(errorText(e)));
    return () => abort.abort();
  }, [keyHash, path, ensureHashed]);

  // The stored document of a hashed photo becomes the current one; the status change renders it.
  useEffect(() => {
    live.current.hash = hash;
    if (hash) void reload({ render: false });
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per hash
  }, [hash]);

  // The first frame needs the session and, for a hashed photo, its document; every view change renders again.
  const loaded = status !== "loading" || keyHash === null;
  const seen = useRef("");
  useEffect(() => {
    const l = live.current;
    if (sessionId === null || !loaded) return;
    const main = JSON.stringify([sessionId, status, view.zoom, view.center, view.clipH, view.clipS, view.cropping]);
    if (main !== seen.current) {
      seen.current = main;
      renderAll(l.doc, false);
    } else if (view.hold || view.split) {
      void renderBefore(l.doc);
    }
  }, [sessionId, loaded, status, view, renderAll, renderBefore]);

  // Changes made elsewhere (undo of a batch, sync) show here too, unless this photo has a write under way.
  useEffect(
    () =>
      events.on("library_changed", ({ hashes }) => {
        const l = live.current;
        if (l.hash && hashes.includes(l.hash) && l.queued === 0 && !l.dragging) void reload({ only: true });
      }),
    [events, reload],
  );

  // The CPU path is told once per app start (S03-A5): by the backend at open, or by a notice later.
  useEffect(() => {
    const l = live.current;
    const slow = () => {
      l.cpu = true;
      if (slowNotice.shown) return;
      slowNotice.shown = true;
      help.error(SLOW_TEXT);
    };
    let dead = false;
    commands
      .previewBackend()
      .then((b) => !dead && "cpu" in b && slow())
      .catch(() => {});
    const off = events.on("preview_notice", (n) => n.code === "E_PREVIEW_GPU_LOST" && slow());
    return () => {
      dead = true;
      off();
    };
  }, [commands, events, help]);

  useEffect(() => {
    if (path === null) return;
    let dead = false;
    commands
      .libraryMetadata({ path })
      .then((m) => !dead && setMeta(m))
      .catch(() => {});
    return () => {
      dead = true;
    };
  }, [commands, path]);

  // ---- the document ----

  const preview = useCallback(
    (d: EditDoc) => {
      const l = live.current;
      if (!l.writable) return;
      l.doc = d;
      l.dragging = true;
      setDoc(d);
      renderAll(d, true, performance.now());
      clearTimeout(l.settle);
      l.settle = setTimeout(() => {
        l.dragging = false;
        renderAll(l.doc, false);
      }, SETTLE_MS);
    },
    [renderAll],
  );

  const commit = useCallback(
    (d: EditDoc, origin: Origin, reason: string | null = null) => {
      const l = live.current;
      const h = l.hash;
      if (!l.writable || !h) return;
      clearTimeout(l.settle);
      l.dragging = false;
      l.doc = d;
      setDoc(d);
      enqueue(async () => {
        try {
          const ok = await commands.libraryCommit({ hash: h, doc_json: JSON.stringify(d), origin, reason });
          if (l.hash !== h) return;
          if (ok) setRev((r) => r + 1);
          renderAll(l.doc, false);
        } catch (e) {
          help.error(errorText(e));
          if (l.hash === h) await reload();
        }
      });
    },
    [commands, enqueue, renderAll, help, reload],
  );

  const apiCommit = useCallback((d: EditDoc, origin: Origin) => commit(d, origin), [commit]);

  const api = useMemo<EditApi>(
    () => ({ photo: item, hash, session: sessionId, doc, disabled, preview, commit: apiCommit, histogram, onFlush: flush.on }),
    [item, hash, sessionId, doc, disabled, preview, apiCommit, histogram, flush.on],
  );

  /** Writes that need the photo's hash; a pending photo is hashed first. */
  const withHash = useCallback(
    async (fn: (h: string) => Promise<unknown>) => {
      try {
        const h = live.current.hash ?? (path ? await ensureHashed(path) : null);
        if (h) await fn(h);
      } catch (e) {
        help.error(errorText(e));
      }
    },
    [ensureHashed, path, help],
  );

  const step = useCallback(
    (kind: "undo" | "redo") => {
      flush.all();
      enqueue(async () => {
        const h = live.current.hash;
        if (!h) return;
        try {
          const ok = await (kind === "undo" ? commands.libraryUndo({ hash: h }) : commands.libraryRedo({ hash: h }));
          if (!ok) return help.error(kind === "undo" ? "Nothing to undo" : "Nothing to redo");
          await reload();
        } catch (e) {
          help.error(errorText(e));
        }
      });
    },
    [commands, enqueue, flush, help, reload],
  );

  const showReason = useCallback(
    (reason: string) => {
      help.auto(reason);
      commands
        .autoReasonParts({ reason })
        .then(setParts)
        .catch(() => setParts([]));
    },
    [commands, help],
  );

  const auto = useCallback(() => {
    flush.all();
    enqueue(async () => {
      const l = live.current;
      const h = l.hash;
      if (!h) return;
      try {
        const a = await commands.workflowAuto({ hash: h });
        await commands.libraryCommit({ hash: h, doc_json: JSON.stringify(a.doc), origin: "auto", reason: a.reason });
        if (l.hash !== h) return;
        l.doc = a.doc;
        setDoc(a.doc);
        setRev((r) => r + 1);
        renderAll(a.doc, false);
        showReason(a.reason);
      } catch (e) {
        help.error(errorText(e));
      }
    });
  }, [commands, enqueue, flush, help, renderAll, showReason]);

  const reset = useCallback(() => {
    flush.all();
    enqueue(async () => {
      const h = live.current.hash;
      if (!h) return;
      try {
        if (await commands.libraryReset({ hash: h })) await reload();
      } catch (e) {
        help.error(errorText(e));
      }
    });
  }, [commands, enqueue, flush, help, reload]);

  const restore = useCallback(
    (seq: number) => {
      flush.all();
      enqueue(async () => {
        const h = live.current.hash;
        if (!h) return;
        try {
          if (await commands.libraryRestore({ hash: h, seq })) await reload();
        } catch (e) {
          if (errorCode(e) === "E_HISTORY_UNKNOWN") {
            showToast({ text: "That history entry no longer exists." });
            setRev((r) => r + 1);
          } else {
            help.error(errorText(e));
          }
        }
      });
    },
    [commands, enqueue, flush, help, reload, showToast],
  );

  const copy = useCallback(() => {
    flush.all();
    enqueue(async () => {
      const h = live.current.hash;
      if (!h) return;
      try {
        const st = await commands.libraryState({ hash: h });
        if ("Current" in st.document) clipboard.doc = st.document.Current;
        else help.error("This photo's edit cannot be copied.");
      } catch {
        help.error("This photo's edit cannot be copied.");
      }
    });
  }, [commands, enqueue, flush, help]);

  /** Paste the clipboard into this photo: one `paste` entry (the batch of one, since the core has no single paste command). */
  const paste = useCallback(
    (groups: Group[]) => {
      if (clipboard.doc === null) return help.error("Nothing copied yet");
      const source = clipboard.doc;
      flush.all();
      enqueue(async () => {
        const h = live.current.hash;
        if (!h) return;
        try {
          const job = await commands.workflowPasteBatch({ doc_json: JSON.stringify(source), groups, targets: [{ Hash: h }] });
          const done = await watch.wait(job);
          const rep = done.result.kind === "paste_batch" ? done.result.value : null;
          const skipped = rep?.skipped[0];
          if (skipped) help.error(`This photo was skipped (${skipped[1]}).`);
          await reload();
        } catch (e) {
          help.error(errorText(e));
        }
      });
    },
    [commands, enqueue, flush, help, reload, watch],
  );

  // ---- the view ----

  const rotate = useCallback(
    (dir: 1 | -1) => {
      const cur = readGeometry(live.current.doc).rotate ?? 0;
      const next = (((cur + 90 * dir) % 360) + 360) % 360;
      commit(withGeometry(live.current.doc, { rotate: next === 0 ? undefined : next }), "edit");
    },
    [commit],
  );

  const flip = useCallback(
    (axis: "flip_h" | "flip_v") => {
      const on = readGeometry(live.current.doc)[axis] ? undefined : true;
      commit(withGeometry(live.current.doc, axis === "flip_h" ? { flip_h: on } : { flip_v: on }), "edit");
    },
    [commit],
  );

  const confirmCrop = useCallback(
    (rect: Rect | null) => {
      setView({ cropping: false });
      commit(withGeometry(live.current.doc, { crop: rect ?? undefined }), "edit");
    },
    [commit, setView],
  );

  const pickWhite = useCallback(
    (u: number, v: number) => {
      const l = live.current;
      setView({ picking: false });
      if (l.session === null) return;
      commands
        .previewPickWhite({ session: l.session, doc_json: JSON.stringify(l.doc), u, v })
        .then((xy) => commit(withBasic(l.doc, { wb_pick: xy }), "edit"))
        .catch((e) => help.error(errorText(e)));
    },
    [commands, commit, help, setView],
  );

  const zoomToggle = useCallback(() => setView((v) => ({ zoom: v.zoom === "fit" ? 1 : "fit", center: [0.5, 0.5] })), [setView]);
  const zoomIn = useCallback(() => setView((v) => ({ zoom: v.zoom === "fit" ? 1 : Math.min(MAX_ZOOM, v.zoom * 2) })), [setView]);
  const zoomOut = useCallback(() => setView((v) => ({ zoom: v.zoom === "fit" || v.zoom <= 0.5 ? "fit" : v.zoom / 2 })), [setView]);
  /** The output size and the viewport in device pixels, for wheel zoom and drag pan; null before the photo's size is known. */
  const geo = useCallback(() => {
    const o = outSize(metaRef.current, readGeometry(live.current.doc));
    const [vw, vh] = request().view.viewport;
    return o ? { o, vw, vh } : null;
  }, [request]);
  /** ⌘-scroll or pinch: zoom by `factor` about (px, py), device pixels from the viewport centre (Figma). */
  const zoomAround = useCallback(
    (factor: number, px: number, py: number) => {
      const g = geo();
      if (g) setView((v) => zoomAt(v, g.o, g.vw, g.vh, factor, px, py));
    },
    [geo, setView],
  );
  /** Scroll or drag: move the view by (dx, dy) device pixels. */
  const panPx = useCallback(
    (dx: number, dy: number) => {
      const g = geo();
      if (g) setView((v) => panBy(v, g.o, g.vw, g.vh, dx, dy));
    },
    [geo, setView],
  );
  const pan = useCallback(
    (dx: number, dy: number) =>
      setView((v) => {
        if (v.zoom === "fit") return {};
        const c = (n: number) => Math.min(1, Math.max(0, Math.round(n * 1000) / 1000));
        return { center: [c(v.center[0] + dx * PAN_STEP), c(v.center[1] + dy * PAN_STEP)] };
      }),
    [setView],
  );

  /** A preset under the pointer or focus is shown on the photo; nothing is written (S03 hover). */
  const hover = useCallback(
    (id: string | null) => {
      const l = live.current;
      if (l.session === null || !l.writable) return;
      if (id === null) {
        if (!l.hovering) return;
        l.hovering = false;
        return renderAll(l.doc, false);
      }
      l.hovering = true;
      const rid = ++l.nextId;
      commands
        .previewHover({ session: l.session, request_id: rid, doc_json: JSON.stringify(l.doc), preset_id: id })
        .then((buf) => l.hovering && draw(buf, "main", rid, null))
        .catch(() => {});
    },
    [commands, draw, renderAll],
  );

  const rate = useCallback((rating: number) => void withHash((h) => commands.librarySetRating({ hash: h, rating })), [commands, withHash]);
  const flag = useCallback((f: Flag) => void withHash((h) => commands.librarySetFlag({ hash: h, flag: f })), [commands, withHash]);

  const pasteGroups = settings.paste_groups;

  return {
    api,
    status,
    banner,
    parts,
    rev,
    offline,
    meta,
    drawn,
    drawnAngle,
    drawnView,
    geo,
    zoomAround,
    panPx,
    spinner,
    view,
    setView,
    divider,
    setDivider,
    stage,
    mainCanvas,
    beforeCanvas,
    pasteGroups,
    step,
    auto,
    reset,
    restore,
    copy,
    paste,
    rotate,
    flip,
    confirmCrop,
    pickWhite,
    zoomToggle,
    zoomIn,
    zoomOut,
    pan,
    hover,
    rate,
    flag,
    commit,
  };
}

export type Session = ReturnType<typeof useEditSession>;
