// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import type { Item } from "../bindings/Item";
import type { ItemKey } from "../bindings/ItemKey";
import { ExportControl } from "../components/ExportControl";
import { Dialog } from "../components/Dialog";
import { btn, btnPrimary, chip } from "../components/ui";
import { errorCode, errorText, useApi } from "../ipc/client";
import { useAction } from "../keys";
import { useApp } from "../state/app";
import { itemId } from "../state/doc";

/** Rating and states as icon + text (never colour alone). */
export function itemStates(item: Item): string[] {
  const s: string[] = [];
  if (item.rating > 0) s.push(`★ ${item.rating}`);
  if (item.flag === "pick") s.push("✓ Kept");
  if (item.flag === "reject") s.push("✗ Rejected");
  if (item.edited) s.push("✎ Edited");
  if (item.export_state === "exported") s.push("⇪ Exported");
  if (item.export_state === "changed") s.push("↻ Changed since export");
  if (item.offline) s.push("⚠ Offline");
  return s;
}

/**
 * The base thumbnail of one photo (null until there is one: a neutral tile). It is requested only
 * when `ref`'s element is near the viewport, or at once with `eager` or without IntersectionObserver (jsdom).
 */
export function useThumbnail(key: ItemKey, eager = false) {
  const { commands, assetUrl } = useApi();
  const [src, setSrc] = useState<string | null>(null);
  const [el, ref] = useState<HTMLElement | null>(null);
  const [near, setNear] = useState(eager || typeof IntersectionObserver === "undefined");
  const keyJson = JSON.stringify(key);
  useEffect(() => {
    if (near || !el) return;
    const io = new IntersectionObserver((es) => es.some((e) => e.isIntersecting) && setNear(true), { rootMargin: "400px" });
    io.observe(el);
    return () => io.disconnect();
  }, [near, el]);
  useEffect(() => {
    if (!near) return;
    let dead = false;
    commands
      .libraryThumbnail({ key: JSON.parse(keyJson) as ItemKey, kind: "base" })
      .then((p) => !dead && setSrc(assetUrl(p)))
      .catch(() => {});
    return () => {
      dead = true;
    };
  }, [commands, assetUrl, keyJson, near]);
  return { src, ref };
}

function Tile({
  item,
  tabIndex,
  selected,
  onSelect,
  onOpen,
}: {
  item: Item;
  tabIndex: number;
  selected: boolean;
  onSelect(): void;
  onOpen(): void;
}) {
  const { src, ref } = useThumbnail(item.key);
  const states = itemStates(item);
  return (
    <li
      ref={ref}
      role="option"
      aria-selected={selected}
      aria-label={[item.name, ...states].join(", ")}
      tabIndex={tabIndex}
      onClick={onSelect}
      onDoubleClick={onOpen}
      className={`flex flex-col border bg-rf-surface ${selected ? "border-rf-text outline-2 outline-rf-accent" : "border-rf-line"}`}
    >
      <div className="flex aspect-3/2 items-center justify-center bg-rf-photo-surround">
        {src && <img src={src} alt="" className="max-h-full max-w-full" />}
      </div>
      <div className="flex flex-wrap items-center gap-1 p-1">
        <span className="truncate text-sm">{item.name}</span>
        {states.map((s) => (
          <span key={s} className={chip}>
            {s}
          </span>
        ))}
      </div>
    </li>
  );
}

/** Folder problems the user must read and answer: a dialog, nothing removed (S10 §4). */
const FOLDER_DIALOG = ["E_FOLDER_MISSING", "E_FOLDER_DENIED", "E_FOLDER_NESTED", "E_LIBRARY_BUSY"];

export function Library() {
  const { commands, pickFolder } = useApi();
  const { items, folders, currentFolder, chooseFolder, folderCount, loadFailed, jobs, selectedId, selected, select, openEdit, setNotice } =
    useApp();
  const [problem, setProblem] = useState<string | null>(null);
  const grid = useRef<HTMLUListElement>(null);
  const reading = Object.values(jobs).some((j) => j.kind === "scan" || j.kind === "hash_pending");
  const cur = Math.max(0, items.findIndex((i) => itemId(i) === selectedId));

  // Back from Edit: focus the selected tile (a11y: focus must not fall to the page).
  useEffect(() => {
    (grid.current?.children[cur] as HTMLElement | undefined)?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- on entering the view only
  }, []);

  function report(e: unknown) {
    if (FOLDER_DIALOG.includes(errorCode(e) ?? "")) setProblem(errorText(e));
    else setNotice({ text: errorText(e), alert: true });
  }

  async function addFolder() {
    try {
      const path = await pickFolder();
      if (!path) return;
      const folder = await commands.libraryAddFolder({ path });
      await commands.localSet({ key: "last_folder", value: folder }); // at once, before the scan
      chooseFolder(folder);
      await commands.libraryScan({ folder, show_paired_jpegs: false });
    } catch (e) {
      report(e);
    }
  }

  function scan(folder: number) {
    commands.libraryScan({ folder, show_paired_jpegs: false }).catch(report);
  }

  useAction("file.add_folder", () => void addFolder());

  function move(to: number) {
    const i = Math.min(items.length - 1, Math.max(0, to));
    select(itemId(items[i]));
    (grid.current?.children[i] as HTMLElement | undefined)?.focus();
  }

  function onKeyDown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey || items.length === 0) return;
    const cols = Math.max(1, getComputedStyle(grid.current as Element).gridTemplateColumns.split(" ").length);
    const step: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols };
    if (e.key in step) {
      e.preventDefault();
      move(cur + step[e.key]);
    } else if (e.key === "Enter" || e.key === "e" || e.key === "E") {
      e.preventDefault();
      openEdit(itemId(items[cur]));
    }
  }

  const failure = problem && (
    <Dialog title="Cannot use this folder" role="alertdialog" onClose={() => setProblem(null)}>
      <p>{problem}</p>
      <div>
        <button type="button" className={btnPrimary} onClick={() => setProblem(null)}>
          OK
        </button>
      </div>
    </Dialog>
  );

  if (items.length === 0 && !reading && loadFailed) {
    return <p className="p-4">The library could not be read. The reason is in the message below.</p>;
  }
  if (items.length === 0 && !reading) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3">
        <p>{folderCount > 0 ? "No photos here. Choose another folder." : "Add a folder of photos to begin."}</p>
        <button type="button" className={btnPrimary} autoFocus onClick={addFolder}>
          Add folder…
        </button>
        {failure}
      </div>
    );
  }

  return (
    <div className="grid h-full grid-cols-[1fr_260px]">
      <section className="flex min-h-0 flex-col gap-2 overflow-auto p-2">
        <div>
          <button type="button" className={btn} onClick={addFolder}>
            Add folder…
          </button>
        </div>
        <ul
          ref={grid}
          role="listbox"
          aria-label="Photos"
          onKeyDown={onKeyDown}
          className="grid grid-cols-[repeat(auto-fill,minmax(160px,1fr))] content-start gap-2"
        >
          {items.map((item, i) => (
            <Tile
              key={itemId(item)}
              item={item}
              tabIndex={i === cur ? 0 : -1}
              selected={itemId(item) === selectedId}
              onSelect={() => select(itemId(item))}
              onOpen={() => openEdit(itemId(item))}
            />
          ))}
        </ul>
      </section>
      <aside className="flex flex-col gap-3 border-l border-rf-line bg-rf-surface p-2">
        {/* ponytail: a plain folder list; the sidebar with smart lists is Phase 4. */}
        <nav aria-label="Folders">
          <ul className="flex flex-col gap-1">
            <li>
              <button type="button" className={currentFolder === null ? btnPrimary : btn} onClick={() => chooseFolder(null)}>
                All folders
              </button>
            </li>
            {folders.map((f) => (
              <li key={f.id} className="flex items-center gap-1">
                <button type="button" className={currentFolder === f.id ? btnPrimary : btn} onClick={() => chooseFolder(f.id)}>
                  {f.path}
                  {f.offline ? " (offline)" : ""}
                </button>
                <button type="button" className={btn} aria-label={`Scan ${f.path}`} onClick={() => scan(f.id)}>
                  Scan
                </button>
              </li>
            ))}
          </ul>
        </nav>
        <b>{selected ? selected.name : "No photo selected"}</b>
        <button type="button" className={btn} disabled={!selected} onClick={() => selected && openEdit(itemId(selected))}>
          Open in Edit (Enter)
        </button>
        <ExportControl item={selected} />
      </aside>
      {failure}
    </div>
  );
}
