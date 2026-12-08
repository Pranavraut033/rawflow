// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useEffect, useRef, useState, type ChangeEvent, type KeyboardEvent } from "react";
import type { EditDoc } from "../bindings/EditDoc";
import type { Item } from "../bindings/Item";
import { chip } from "../components/ui";
import { errorCode, errorText, useApi } from "../ipc/client";
import { parseFrame } from "../ipc/frame";
import { latency } from "../perf/latency";
import { useApp } from "../state/app";
import { EMPTY_DOC, EXPOSURE, itemId, readExposure, withExposure } from "../state/doc";
import { itemStates, useThumbnail } from "./Library";

/** Everything the render loop needs between renders; refs so a slider drag never waits for React. */
interface Live {
  session: number | null;
  /** Request id of the frame on screen; older frames are dropped (S03 row 17). */
  lastDrawn: number;
  nextId: number;
  /** Slider input time by request id, for the latency readout. */
  starts: Map<number, number>;
  doc: EditDoc;
  hash: string | null;
  ev: number;
  committed: number;
  /** Changed since the last release. */
  dirty: boolean;
  /** Commits run one after the other, so the latest document is written last. */
  chain: Promise<unknown>;
}

const fmt = (ev: number) => `${ev > 0 ? "+" : ""}${ev.toFixed(2)}`;

function EditPhoto({ item }: { item: Item }) {
  const { commands } = useApi();
  const { ensureHashed } = useApp();
  // The item object is replaced on every library refresh; this photo's session must not restart for that.
  const [initial] = useState(item);
  const { src: thumb } = useThumbnail(initial.key, true);
  const canvas = useRef<HTMLCanvasElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const live = useRef<Live>({
    session: null,
    lastDrawn: -1,
    nextId: 0,
    starts: new Map(),
    doc: EMPTY_DOC,
    hash: null,
    ev: 0,
    committed: 0,
    dirty: false,
    chain: Promise.resolve(),
  });
  const [drawn, setDrawn] = useState(false);
  const [banner, setBanner] = useState<string | null>(null);
  const [ev, setEv] = useState(0);
  const [editable, setEditable] = useState(false);

  /** Draw a frame unless it is older than the one shown or belongs to another session (S03-A15). */
  const draw = useCallback((buf: ArrayBuffer, id: number) => {
    const f = parseFrame(buf);
    if ("error" in f) return setBanner(f.error);
    const l = live.current;
    if (f.session !== l.session || f.requestId < l.lastDrawn) return void l.starts.delete(id);
    const cv = canvas.current;
    const ctx = cv?.getContext("2d");
    if (!cv || !ctx) return;
    // Assigning width or height clears the canvas and reallocates it: only when the size changed.
    if (cv.width !== f.width) cv.width = f.width;
    if (cv.height !== f.height) cv.height = f.height;
    ctx.putImageData(new ImageData(f.rgba, f.width, f.height), 0, 0);
    l.lastDrawn = f.requestId;
    setDrawn(true);
    const t0 = l.starts.get(id);
    // Older requests will never be drawn now: forget their start times.
    for (const k of l.starts.keys()) if (k <= id) l.starts.delete(k);
    // ponytail: the rAF callback runs before the paint, so this under-reports by about one compositing step.
    if (t0 !== undefined) requestAnimationFrame(() => latency.record(performance.now() - t0, f.backend));
  }, []);

  const render = useCallback(
    (doc: EditDoc, dragging: boolean, t0?: number) => {
      const l = live.current;
      if (l.session === null) return;
      const id = ++l.nextId;
      if (t0 !== undefined) l.starts.set(id, t0);
      const dpr = window.devicePixelRatio || 1;
      const viewport: [number, number] = [
        Math.round((stage.current?.clientWidth || 1600) * dpr),
        Math.round((stage.current?.clientHeight || 1067) * dpr),
      ];
      commands
        .previewRender({
          session: l.session,
          request_id: id,
          doc_json: JSON.stringify(doc),
          view: { zoom: "fit", center: [0.5, 0.5], viewport },
          before: false,
          clip_highlights: false,
          clip_shadows: false,
          dragging,
        })
        .then((buf) => draw(buf, id))
        .catch((e) => {
          l.starts.delete(id);
          if (errorCode(e) !== "E_PREVIEW_SUPERSEDED") setBanner(errorText(e));
        });
    },
    [commands, draw],
  );

  /** Release (pointer, key, blur or cancel): one full-quality render and one commit, however many events fire. */
  const release = useCallback(() => {
    const l = live.current;
    if (!l.dirty) return;
    l.dirty = false;
    render(l.doc, false);
    if (l.hash && l.ev !== l.committed) {
      const { hash, doc, ev } = { hash: l.hash, doc: JSON.stringify(l.doc), ev: l.ev };
      l.chain = l.chain
        .then(() => commands.libraryCommit({ hash, doc_json: doc, origin: "edit", reason: null }))
        .then(
          (ok) => {
            if (ok !== false) l.committed = ev;
          },
          (e) => {
            l.dirty = true; // a later release tries again
            setBanner(errorText(e));
          },
        );
    }
  }, [commands, render]);

  // Declared before the session effect so it runs first on unmount: an unreleased drag is still committed.
  useEffect(() => release, [release]);

  useEffect(() => {
    const l = live.current;
    let dead = false;
    const abort = new AbortController();
    /** The stored document of a hashed photo becomes the current one, then it is rendered. */
    const load = async (hash: string) => {
      const st = await commands.libraryState({ hash });
      if (dead) return;
      l.hash = hash;
      if ("Current" in st.document) {
        l.doc = st.document.Current;
        l.ev = l.committed = readExposure(l.doc);
        setEv(l.ev);
        setEditable(true);
      } else {
        setBanner("This photo's edits are from a newer version or cannot be read, so the controls are off.");
      }
      render(l.doc, false);
    };
    (async () => {
      if (initial.path === null) throw new Error("This photo's file is not available.");
      const session = await commands.previewOpen({ path: initial.path, wb: "as_shot" });
      if (dead) {
        commands.previewClose({ session }).catch(() => {});
        return;
      }
      l.session = session;
      if ("Hash" in initial.key) return load(initial.key.Hash);
      // Pending: show it with the default look; the slider waits for the hash.
      render(l.doc, false);
      return load(await ensureHashed(initial.path, abort.signal));
    })().catch((e) => !dead && setBanner(errorText(e)));
    return () => {
      dead = true;
      abort.abort();
      if (l.session !== null) commands.previewClose({ session: l.session }).catch(() => {});
      l.session = null;
    };
  }, [commands, render, ensureHashed, initial]);

  const apply = (v: number, t0: number) => {
    const l = live.current;
    l.ev = Math.round(v * 100) / 100;
    l.dirty = true;
    l.doc = withExposure(l.doc, l.ev);
    setEv(l.ev);
    render(l.doc, true, t0);
  };

  const reset = () => {
    apply(0, performance.now());
    release();
  };

  return (
    <>
      <section className="flex min-h-0 min-w-0 items-center justify-center bg-rf-photo-surround p-2">
        <div ref={stage} className="relative flex h-full w-full items-center justify-center">
          {!drawn && thumb && <img src={thumb} alt={initial.name} className="max-h-full max-w-full object-contain" />}
          <canvas
            ref={canvas}
            role="img"
            aria-label={`${initial.name}, edited preview`}
            aria-hidden={!drawn}
            className={drawn ? "max-h-full max-w-full object-contain" : "hidden"}
          />
          {banner && (
            <div role="alert" className="absolute inset-x-2 top-2 rounded bg-rf-bg p-2 text-rf-danger">
              ⚠ {banner}
            </div>
          )}
        </div>
      </section>
      <aside className="flex flex-col gap-3 overflow-auto border-l border-rf-line bg-rf-surface p-3">
        <b>Light</b>
        <div className="flex flex-col gap-1">
          <div className="flex justify-between">
            <label htmlFor="exposure">Exposure</label>
            <output htmlFor="exposure">{fmt(ev)} EV</output>
          </div>
          <input
            id="exposure"
            type="range"
            min={EXPOSURE.min}
            max={EXPOSURE.max}
            step={EXPOSURE.step}
            value={ev}
            disabled={!editable}
            aria-valuetext={`${fmt(ev)} EV`}
            className="h-6 w-full accent-rf-accent"
            onChange={(e: ChangeEvent<HTMLInputElement>) => apply(Number(e.target.value), performance.now())}
            onPointerUp={release}
            onPointerCancel={release}
            onLostPointerCapture={release}
            onKeyUp={release}
            onBlur={release}
            onDoubleClick={reset}
            onKeyDown={(e) => e.key === "Backspace" && reset()}
          />
        </div>
        {["Contrast", "Highlights", "Shadows"].map((name) => (
          <div key={name} className="flex flex-col gap-1">
            <label htmlFor={name}>{name}</label>
            <input id={name} type="range" disabled className="h-6 w-full" />
          </div>
        ))}
      </aside>
    </>
  );
}

function Thumb({
  item,
  selected,
  tabStop,
  onSelect,
}: {
  item: Item;
  selected: boolean;
  tabStop: boolean;
  onSelect(): void;
}) {
  const { src, ref } = useThumbnail(item.key);
  const states = itemStates(item);
  return (
    <div
      ref={ref}
      role="option"
      aria-selected={selected}
      aria-label={[item.name, ...states].join(", ")}
      tabIndex={tabStop ? 0 : -1}
      onClick={onSelect}
      className={`flex w-28 shrink-0 flex-col border bg-rf-surface ${selected ? "border-rf-text outline-2 outline-rf-accent" : "border-rf-line"}`}
    >
      <div className="flex h-14 items-center justify-center bg-rf-photo-surround">
        {src && <img src={src} alt="" className="max-h-full max-w-full" />}
      </div>
      <span className="truncate px-1 text-xs">{item.name}</span>
      {states.length > 0 && <span className={chip}>{states[0]}</span>}
    </div>
  );
}

export function Edit() {
  const { items, selected, selectedId, select, setView } = useApp();
  const strip = useRef<HTMLDivElement>(null);
  const cur = items.findIndex((i) => itemId(i) === selectedId);

  // Entering Edit: focus the current photo in the filmstrip (a11y: focus must not fall to the page).
  useEffect(() => {
    (strip.current?.children[Math.max(cur, 0)] as HTMLElement | undefined)?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- on entering the view only
  }, []);

  const onStripKey =(e: KeyboardEvent) => {
    const step = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
    if (!step || cur < 0) return;
    e.preventDefault();
    const i = Math.min(items.length - 1, Math.max(0, cur + step));
    select(itemId(items[i]));
    (strip.current?.children[i] as HTMLElement | undefined)?.focus();
  };

  return (
    <div
      className="grid h-full grid-rows-[1fr_auto]"
      onKeyDown={(e) => {
        // Single-key shortcut: not while a control has the keys (WCAG 2.1.4).
        if (e.metaKey || e.ctrlKey || e.altKey) return;
        if ((e.key === "g" || e.key === "G") && !(e.target instanceof HTMLInputElement)) setView("library");
      }}
    >
      <div className="grid min-h-0 grid-cols-[1fr_300px]">
        {selected ? (
          <EditPhoto key={itemId(selected)} item={selected} />
        ) : (
          <p className="col-span-2 p-4">Choose a photo in the filmstrip, or press G for the grid.</p>
        )}
      </div>
      <div
        ref={strip}
        role="listbox"
        aria-label="Filmstrip"
        aria-orientation="horizontal"
        onKeyDown={onStripKey}
        className="flex gap-2 overflow-x-auto border-t border-rf-line bg-rf-surface p-2"
      >
        {items.map((item, i) => (
          <Thumb
            key={itemId(item)}
            item={item}
            selected={itemId(item) === selectedId}
            tabStop={cur < 0 ? i === 0 : i === cur}
            onSelect={() => select(itemId(item))}
          />
        ))}
      </div>
    </div>
  );
}
