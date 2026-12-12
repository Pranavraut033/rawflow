// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit view (S10 §2.7.3), look-first (owner OK 2026-12-12): the tool rail, the photo with its floating action bar,
// the right column (Look: Auto, preset cards, strength; then the Fine-tune fold: histogram, groups, history), the filmstrip. `Workspace` is one photo (it restarts on a photo switch); the filmstrip and the
// selection live above it.
import { ChevronRight } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import type { BatchReport } from "../bindings/BatchReport";
import type { Group } from "../bindings/Group";
import type { Item } from "../bindings/Item";
import type { ItemKey } from "../bindings/ItemKey";
import type { PresetEntry } from "../bindings/PresetEntry";
import { Dialog } from "../components/Dialog";
import { btn, SUMMARY } from "../components/ui";
import { errorText, useApi } from "../ipc/client";
import { useAction } from "../keys";
import { useApp } from "../state/app";
import { itemId } from "../state/doc";
import { useHelp } from "../state/help";
import { ActionBar, type BatchNote } from "./edit/ActionBar";
import { Canvas } from "./edit/Canvas";
import { EditContext } from "./edit/context";
import { Filmstrip } from "./edit/Filmstrip";
import { History } from "./edit/History";
import { Info } from "./edit/Info";
import { DEFAULT_GROUPS, PastePicker } from "./edit/PastePicker";
import { Panel } from "./edit/panel/Panel";
import { LookPanel } from "./edit/LookPanel";
import { useEditSession, type Flush } from "./edit/session";
import { ToolStrip } from "./edit/ToolStrip";
import { TopBar } from "./edit/TopBar";

const REASON: Record<string, string> = {
  E_DOC_NEWER: "its edit is from a newer version",
  E_DOC_PARSE: "its edit cannot be read",
  E_BATCH_STALE: "Changed since; not undone.",
  E_FILE_UNREADABLE: "the file cannot be read",
};

const NONE: PresetEntry[] = [];

const photos = (n: number) => `${n} photo${n === 1 ? "" : "s"}`;

function Workspace({
  item,
  flush,
  selected,
  batch,
  setBatch,
  tune,
  setTune,
}: {
  item: Item | null;
  flush: Flush;
  /** The photos selected in the filmstrip, the active one included. */
  selected: Item[];
  batch: BatchNote | null;
  setBatch(b: BatchNote | null): void;
  /** Fine-tune is open (kept across photos). */
  tune: boolean;
  setTune(open: boolean): void;
}) {
  const { commands } = useApi();
  const { items, watch, setSetting } = useApp();
  const help = useHelp();
  const s = useEditSession(item, flush);
  const [picker, setPicker] = useState<"paste" | "apply" | null>(null);
  const [details, setDetails] = useState(false);
  const groups: Group[] = s.pasteGroups ?? DEFAULT_GROUPS;
  const edit = s.api.disabled === null;
  const here = item !== null;
  const [presets, setPresets] = useState<PresetEntry[] | null>(null);
  const loadPresets = useCallback(() => {
    commands
      .presetList()
      .then(setPresets)
      .catch(() => setPresets([]));
  }, [commands]);
  useEffect(() => loadPresets(), [loadPresets]);

  const nameOf = (k: ItemKey) =>
    items.find((i) => ("Hash" in k ? "Hash" in i.key && i.key.Hash === k.Hash : i.path === k.Pending))?.name ?? ("Hash" in k ? k.Hash : k.Pending);

  const note = (lead: string, rep: BatchReport): BatchNote => ({
    text: `${lead}. ${rep.skipped.length} skipped — show details.`,
    changed: rep.changed,
    skipped: rep.skipped.map(([k, code]) => [nameOf(k), code]),
  });

  /** Paste to, or Auto on, every selected photo: a job; its result is the line under the photo (S05 §2.10). */
  const runBatch = async (kind: "paste" | "auto", g: Group[]) => {
    flush.all();
    const targets = selected.map((i) => i.key);
    try {
      const job =
        kind === "paste"
          ? await commands.workflowPasteBatch({ doc_json: JSON.stringify(s.api.doc), groups: g, targets })
          : await commands.workflowAutoBatch({ targets });
      const { result } = await watch.wait(job);
      if (result.kind !== "paste_batch" && result.kind !== "auto_batch") return;
      const rep = result.value;
      if (rep.cancelled) return setBatch({ text: "Cancelled. No photo was changed.", changed: [], skipped: [] });
      const n = rep.changed.length + rep.unchanged.length;
      setBatch(note(kind === "paste" ? `Pasted to ${photos(n)}` : `Auto applied to ${photos(n)}`, rep));
    } catch (e) {
      help.error(errorText(e));
    }
  };

  const undoBatch = async () => {
    if (!batch) return;
    try {
      const rep = await commands.libraryUndoBatch({ done: batch.changed });
      setBatch({ ...note(`Undid ${photos(rep.changed.length)}`, rep), changed: [] }); // once: the action goes (S05 §2.11)
    } catch (e) {
      help.error(errorText(e));
    }
  };

  const confirmPicker = (g: Group[]) => {
    const mode = picker;
    setPicker(null);
    void setSetting("paste_groups", g);
    if (mode === "paste") s.paste(g);
    else void runBatch("paste", g);
  };

  // `\` shows the before frame while it is held (keys.ts hears the press only).
  const { setView } = s;
  useEffect(() => {
    const up = (e: KeyboardEvent) => e.key === "\\" && setView({ hold: false });
    const off = () => setView({ hold: false });
    window.addEventListener("keyup", up);
    window.addEventListener("blur", off);
    return () => {
      window.removeEventListener("keyup", up);
      window.removeEventListener("blur", off);
    };
  }, [setView]);

  useAction("edit.undo", () => s.step("undo"), edit);
  useAction("edit.redo", () => s.step("redo"), edit);
  useAction("edit.copy", s.copy, s.api.hash !== null);
  useAction("edit.paste", () => s.paste(groups), edit);
  useAction("edit.paste_picker", () => setPicker("paste"), edit);
  useAction("edit.auto", s.auto, edit);
  useAction("edit.reset_all", s.reset, edit || s.status === "unreadable");
  useAction("view.before_hold", (k) => s.setView((v) => ({ hold: k === null ? !v.hold : true })), here);
  useAction("view.split", () => s.setView((v) => ({ split: !v.split })), here);
  useAction("view.zoom_toggle", s.zoomToggle, here);
  useAction("view.zoom_in", s.zoomIn, here);
  useAction("view.zoom_out", s.zoomOut, here);
  useAction("view.clipping", () => s.setView((v) => ({ clipH: !(v.clipH || v.clipS), clipS: !(v.clipH || v.clipS) })), here);
  useAction(
    "view.pan",
    (k) => s.pan(k === "Alt+ArrowLeft" ? -1 : k === "Alt+ArrowRight" ? 1 : 0, k === "Alt+ArrowUp" ? -1 : k === "Alt+ArrowDown" ? 1 : 0),
    here,
  );
  useAction("tool.crop", () => s.setView((v) => ({ cropping: !v.cropping, picking: false })), edit);
  useAction("tool.wb_picker", () => s.setView((v) => ({ picking: !v.picking, cropping: false })), edit);
  useAction("photo.rotate_left", () => s.rotate(-1), edit);
  useAction("photo.rotate_right", () => s.rotate(1), edit);
  useAction("photo.rate", (k) => k !== null && s.rate(Number(k)), here);
  useAction("photo.pick", () => s.flag("pick"), here);
  useAction("photo.reject", () => s.flag("reject"), here);
  useAction("photo.unflag", () => s.flag("none"), here);
  useAction("photo.open", () => s.stage.current?.focus(), here);

  return (
    <EditContext.Provider value={s.api}>
      <TopBar s={s} />
      <div className="grid min-h-0 grid-cols-[44px_minmax(0,1fr)_288px] grid-rows-[minmax(0,1fr)]">
        <ToolStrip s={s} />
        <section aria-label="Photo and actions" className="relative flex min-h-0 min-w-0 flex-col">
          {item ? (
            <Canvas item={item} s={s} />
          ) : (
            <p className="flex-1 bg-rf-photo-surround p-4 text-rf-text">Choose a photo in the filmstrip, or press G for the grid.</p>
          )}
          <ActionBar
            s={s}
            selected={selected.length}
            batch={batch}
            onPicker={setPicker}
            onAutoSelected={() => void runBatch("auto", groups)}
            onUndoBatch={() => void undoBatch()}
            onDetails={() => setDetails(true)}
          />
        </section>
        <aside aria-label="Edit controls" className="flex min-h-0 flex-col overflow-auto border-l border-rf-line bg-rf-surface">
          <LookPanel s={s} presets={presets} load={loadPresets} />
          <details open={tune} onToggle={(e) => setTune(e.currentTarget.open)} className="group">
            <summary className={SUMMARY}>
              <ChevronRight size={12} aria-hidden="true" className="text-rf-muted transition-transform group-open:rotate-90" />
              <h2>Fine-tune</h2>
            </summary>
            <Info s={s} />
            <Panel />
            <History hash={s.api.hash} rev={s.rev} presets={presets ?? NONE} disabled={s.api.disabled !== null} onRestore={s.restore} />
          </details>
        </aside>
      </div>
      {picker && (
        <PastePicker
          initial={groups}
          action={picker === "paste" ? "Paste" : `Apply to ${photos(selected.length)}`}
          onConfirm={confirmPicker}
          onClose={() => setPicker(null)}
        />
      )}
      {details && batch && (
        <Dialog title="Skipped photos" onClose={() => setDetails(false)}>
          {batch.skipped.length === 0 ? (
            <p>No photo was skipped.</p>
          ) : (
            <ul>
              {batch.skipped.map(([name, code]) => (
                <li key={name}>
                  {name}: {REASON[code] ?? code}
                </li>
              ))}
            </ul>
          )}
          <button type="button" className={btn} onClick={() => setDetails(false)}>
            Close
          </button>
        </Dialog>
      )}
    </EditContext.Provider>
  );
}

export function Edit() {
  const { items, selected, selectedId, selectedItems, selectOne, toggleSel, selectTo, extendBy, selectAll, selectNone } = useApp();
  const strip = useRef<HTMLDivElement>(null);
  const flushes = useRef(new Set<() => void>());
  const flush = useMemo<Flush>(
    () => ({
      all: () => [...flushes.current].forEach((f) => f()),
      on: (fn) => {
        flushes.current.add(fn);
        return () => void flushes.current.delete(fn);
      },
    }),
    [],
  );
  const ids = items.map(itemId);
  const cur = ids.indexOf(selectedId ?? "");
  const [batch, setBatch] = useState<BatchNote | null>(null);
  const [tune, setTune] = useState(false);

  // Entering Edit: focus the current photo in the filmstrip (a11y: focus must not fall to the page).
  useEffect(() => {
    (strip.current?.children[Math.max(cur, 0)] as HTMLElement | undefined)?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- on entering the view only
  }, []);

  /** Change the active photo (and the selection to it alone): what is waiting in a control is committed to the old one first (S05-A46). */
  const go = (i: number) => {
    const to = Math.min(ids.length - 1, Math.max(0, i));
    const id = ids[to];
    if (id === undefined) return;
    flush.all();
    selectOne(id);
    (strip.current?.children[to] as HTMLElement | undefined)?.focus();
  };

  const pick = (id: string, e: MouseEvent) => {
    if (e.metaKey || e.ctrlKey) {
      if (id !== selectedId) toggleSel(id);
    } else if (e.shiftKey && cur >= 0) {
      selectTo(id);
    } else {
      go(ids.indexOf(id));
    }
  };

  useAction("photo.prev", () => go(cur < 0 ? 0 : cur - 1));
  useAction("photo.next", () => go(cur < 0 ? 0 : cur + 1));
  useAction("select.all", selectAll);
  useAction("select.none", selectNone);
  useAction("select.extend", (k) => cur >= 0 && extendBy(k === "Shift+ArrowLeft" ? -1 : 1));

  // The shared selection (STATE entry 99), and the active photo even when it is not in it.
  const all = new Set(selectedId ? [...selectedItems.map(itemId), selectedId] : []);
  const chosen = items.filter((i) => all.has(itemId(i)));

  return (
    <div className="flex h-full flex-col">
      <div className="flex min-h-0 flex-1 flex-col [&>.grid]:flex-1">
        <Workspace
          key={selected ? itemId(selected) : "none"}
          item={selected}
          flush={flush}
          selected={chosen}
          batch={batch}
          setBatch={setBatch}
          tune={tune}
          setTune={setTune}
        />
      </div>
      <Filmstrip ref={strip} items={items} activeId={selectedId} selected={all} onPick={pick} />
    </div>
  );
}
