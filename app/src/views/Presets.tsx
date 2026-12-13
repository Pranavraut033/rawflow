// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets view (S10 §2.7.4): a row of shelves over a grid of preset cards drawn on the selected photo,
// the detail on the right.
// The UI holds view state only; the list is read again after every change.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Commands } from "../bindings/commands";
import type { Credit } from "../bindings/Credit";
import type { PresetEntry } from "../bindings/PresetEntry";
import { Dialog } from "../components/Dialog";
import { ArrowLeft, Download, Search, Star } from "lucide-react";
import { btn, btnPrimary, card, chipBtn, field, sectionHead } from "../components/ui";
import { errorText, useApi } from "../ipc/client";
import { useAction } from "../keys";
import { useApp } from "../state/app";
import { CreditCard } from "./presets/CreditCard";
import { ImportDialog } from "./presets/ImportDialog";
import { Thumb, useLookThumbs, usePhotoLook } from "./presets/photo";
import { ShareDialog } from "./presets/ShareDialog";
import { CATEGORIES, bareId, categoryName, isProblem, presetErrorText, problemText } from "./presets/parts";

const COMMUNITY = "Community — coming soon";
const KNOWN = new Set(CATEGORIES.map(([id]) => id));
const categoryOf = (p: PresetEntry) => (KNOWN.has(p.category) ? p.category : "utility");
const photos = (n: number) => `${n} photo${n === 1 ? "" : "s"}`;

type Setting = "favourite_presets" | "hidden_presets";

interface Info {
  credit: Credit;
  tags: string[];
}

/** The preset's text, then its credit, for one preset; null when either fails (the row falls back to its category). */
async function readInfo(commands: Commands, id: string): Promise<[string, Info] | null> {
  try {
    const preset_json = await commands.presetGet({ id });
    const credit = await commands.shareCredit({ preset_json });
    const parsed: unknown = JSON.parse(preset_json);
    const t = typeof parsed === "object" && parsed !== null && "tags" in parsed ? parsed.tags : [];
    return [id, { credit, tags: Array.isArray(t) ? t.filter((x): x is string => typeof x === "string") : [] }];
  } catch {
    return null;
  }
}

const noAsking = () => {};
const byLine = (c: Credit) => `by ${c.authors[0]?.name ?? "unknown"} · ${c.license ?? "no licence"}`;

export function Presets() {
  const { commands } = useApi();
  const { back, settings, setSetting, showToast, selected: current } = useApp();
  const photo = usePhotoLook(current);
  const [applying, setApplying] = useState(false);
  const [list, setList] = useState<PresetEntry[] | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [group, setGroup] = useState("all");
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [dialog, setDialog] = useState<"import" | "problems" | "share" | "delete" | null>(null);
  const [usage, setUsage] = useState<number | null>(null);
  const [favs, setFavs] = useState<string[]>(settings.favourite_presets ?? []);
  const [hidden, setHidden] = useState<string[]>(settings.hidden_presets ?? []);
  const search = useRef<HTMLInputElement>(null);

  useAction("go.preset_search", () => search.current?.focus());
  // The settings change on another device or in another window (`settings_changed`): follow them.
  useEffect(() => {
    if (settings.favourite_presets) setFavs(settings.favourite_presets);
  }, [settings.favourite_presets]);
  useEffect(() => {
    if (settings.hidden_presets) setHidden(settings.hidden_presets);
  }, [settings.hidden_presets]);

  const [info, setInfo] = useState<Record<string, Info>>({});
  const reads = useRef(0);

  const load = useCallback(() => {
    setFailed(null);
    const n = ++reads.current;
    commands
      .presetList()
      .then(async (l) => {
        setList(l);
        // The text of every listed preset, once per read: credit for the rows and the detail, tags for search.
        const got = await Promise.all(l.filter((p) => !isProblem(p)).map((p) => readInfo(commands, p.id)));
        if (n === reads.current) setInfo(Object.fromEntries(got.flatMap((g) => (g ? [g] : []))));
      })
      .catch((e) => setFailed(errorText(e)));
  }, [commands]);
  useEffect(load, [load]);

  const toggle = async (key: Setting, id: string) => {
    const cur = key === "favourite_presets" ? favs : hidden;
    const b = bareId(id);
    const next = cur.includes(b) ? cur.filter((x) => x !== b) : [...cur, b];
    const err = await setSetting(key, next);
    if (err) return showToast({ text: errorText(err) });
    (key === "favourite_presets" ? setFavs : setHidden)(next);
  };

  const all = list ?? [];
  const problems = all.filter(isProblem);
  const usable = all.filter((p) => !isProblem(p));
  const isHidden = (p: PresetEntry) => hidden.includes(bareId(p.id));
  const isFav = (p: PresetEntry) => favs.includes(bareId(p.id));
  const shown = usable.filter((p) => !isHidden(p));
  const mine = shown.filter((p) => !p.builtin);
  const hiddenRows = usable.filter(isHidden);
  const favRows = shown.filter(isFav);

  const q = query.trim().toLowerCase();
  const searching = q !== "";
  const rows = useMemo(() => {
    if (searching) {
      return shown.filter(
        (p) =>
          p.name.toLowerCase().includes(q) ||
          categoryName(p.category).toLowerCase().includes(q) ||
          (info[p.id]?.tags ?? []).some((t) => t.toLowerCase().includes(q)),
      );
    }
    if (group === "all") return shown;
    if (group === "fav") return favRows;
    if (group === "mine") return mine;
    if (group === "hidden") return hiddenRows;
    if (group.startsWith("cat:")) return shown.filter((p) => categoryOf(p) === group.slice(4));
    return [];
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the lists are derived from `list`, `favs` and `hidden`
  }, [list, favs, hidden, group, q, info]);

  // Only a preset with a card on screen stays open in the detail panel (a shelf, search or Hide can remove it).
  const selected = rows.find((p) => p.id === selectedId) ?? null;
  const thumbs = useLookThumbs(
    photo.session,
    photo.doc,
    rows.filter((p) => p.state === "Ok").map((p) => p.id),
  );
  useEffect(() => {
    setUsage(null);
    if (!selectedId) return;
    let dead = false;
    commands
      .libraryPresetUsage({ id: selectedId })
      .then((n) => !dead && setUsage(n))
      .catch(() => {});
    return () => {
      dead = true;
    };
  }, [commands, selectedId, list]);

  const remove = async () => {
    if (!selected) return;
    setDialog(null);
    try {
      await commands.presetDelete({ id: selected.id });
      showToast({ text: `Deleted "${selected.name}".` });
      setSelectedId(null);
    } catch (e) {
      showToast({ text: presetErrorText(e) });
    }
    load();
  };

  const shelf = (id: string, label: string) => (
    <button
      key={id}
      type="button"
      className={chipBtn}
      aria-pressed={!searching && group === id}
      onClick={() => {
        setQuery("");
        setGroup(id);
      }}
    >
      {label}
    </button>
  );

  const listTitle = searching
    ? `Search results (${rows.length})`
    : group === "all"
      ? "All presets"
      : group === "fav"
        ? "Favourites"
        : group === "mine"
          ? "Your presets"
          : group === "hidden"
            ? "Hidden"
            : categoryName(group.slice(4));

  const applyTo = async (p: PresetEntry) => {
    setApplying(true);
    const e = await photo.apply(p.id, p.name);
    setApplying(false);
    showToast({ text: e ?? `Used "${p.name}" on ${current?.name ?? "the photo"}.` });
  };
  const applyTitle = current === null ? "Select a photo first" : photo.doc === null ? "This photo's edits are not loaded yet." : undefined;

  return (
    <div className="grid h-full grid-rows-[auto_minmax(0,1fr)] bg-rf-bg text-rf-text">
      <div className="flex min-w-0 items-center gap-3 border-b border-rf-line bg-rf-surface px-3 py-1.5">
        <button type="button" className={`${btn} whitespace-nowrap`} onClick={back}>
          <ArrowLeft size={14} aria-hidden="true" />
          Back
        </button>
        <h1 className="font-semibold">Presets</h1>
        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          {problems.length > 0 && (
            <button type="button" className={`${btn} whitespace-nowrap text-rf-warning`} onClick={() => setDialog("problems")}>
              ⚠ Presets with problems ({problems.length})…
            </button>
          )}
          <button type="button" className={`${btn} whitespace-nowrap`} onClick={() => setDialog("import")}>
            <Download size={14} aria-hidden="true" />
            Import…
          </button>
        </div>
      </div>
      <div className="grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)_280px] grid-rows-[minmax(0,1fr)]">
        <div className="flex min-h-0 min-w-0 flex-col">
          <div className="flex min-w-0 items-center gap-2 border-b border-rf-line px-3 py-2">
            <label className="relative flex w-56 shrink-0 items-center">
              <Search size={13} aria-hidden="true" className="pointer-events-none absolute left-2 text-rf-muted" />
              <span className="sr-only">Find a preset (⌘F)</span>
              <input
                ref={search}
                type="search"
                placeholder="Find a preset  ⌘F"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                className={`${field} w-full rounded-lg pl-6`}
              />
            </label>
            <div role="group" aria-label="Preset shelves" className="flex min-w-0 flex-1 flex-wrap items-center gap-1 py-0.5">
              {shelf("all", "All")}
              {shelf("mine", `Yours (${mine.length})`)}
              {shelf("fav", "Favourites")}
              {CATEGORIES.map(([id, name]) => shelf(`cat:${id}`, name))}
              {shelf("hidden", `Hidden (${hiddenRows.length})`)}
              <button type="button" className={`${chipBtn} text-rf-muted`} aria-disabled="true" tabIndex={-1}>
                {COMMUNITY}
              </button>
            </div>
          </div>
          <section aria-label={listTitle} className="min-h-0 flex-1 overflow-auto p-3">
            {failed !== null ? (
              <div role="alert" className="flex flex-col gap-2">
                <p>⚠ {failed}</p>
                <div>
                  <button type="button" className={btn} onClick={load}>
                    Try again
                  </button>
                </div>
              </div>
            ) : list === null ? (
              <p role="status">Loading presets…</p>
            ) : (
              <>
                <h2 className="mb-2 text-xs font-semibold text-rf-muted">{listTitle}</h2>
                {rows.length === 0 &&
                  (searching ? (
                    <p className="text-rf-muted">No preset found.</p>
                  ) : group === "mine" ? (
                    <p>No presets of your own yet. Save one from the Edit view.</p>
                  ) : (
                    <p className="text-rf-muted">No presets here.</p>
                  ))}
                <ul className="grid grid-cols-[repeat(auto-fill,minmax(140px,1fr))] gap-2">
                  {rows.map((p) => {
                    const newer = p.state === "NeedsNewer";
                    const on = selectedId === p.id;
                    return (
                      <li key={p.id} className="relative min-w-0">
                        <button
                          type="button"
                          className={`${card} flex w-full flex-col text-left hover:border-rf-muted aria-pressed:outline-2 aria-pressed:outline-rf-accent`}
                          aria-pressed={on}
                          title={p.name}
                          onClick={() => setSelectedId(p.id)}
                        >
                          <Thumb data={thumbs.get(p.id)} />
                          <span className={`block truncate px-1.5 pt-1 text-xs font-semibold ${newer ? "text-rf-muted" : ""}`}>{p.name}</span>
                          <span className="block truncate px-1.5 pb-1 text-xs text-rf-muted">
                            {newer
                              ? "⚠ Needs a newer rawflow"
                              : `${info[p.id] ? byLine(info[p.id].credit) : categoryName(p.category)}${p.has_lut ? " · has a LUT" : ""}`}
                          </span>
                        </button>
                        <button
                          type="button"
                          className="absolute top-1 right-1 grid size-7 place-items-center rounded-md bg-rf-surface text-rf-muted hover:text-rf-text aria-pressed:text-rf-warning"
                          aria-pressed={isFav(p)}
                          aria-label={`Favourite ${p.name}`}
                          title="Favourite"
                          onClick={() => void toggle("favourite_presets", p.id)}
                        >
                          <Star size={15} aria-hidden="true" fill={isFav(p) ? "currentColor" : "none"} />
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </>
            )}
          </section>
        </div>
        <aside aria-label="Preset detail" className="flex min-h-0 min-w-0 flex-col gap-2 overflow-auto border-l border-rf-line bg-rf-surface p-3">
          {selected === null ? (
            <p className="text-rf-muted">Pick a preset to see its details.</p>
          ) : (
            <>
              <h2 className={`${sectionHead} break-words`}>{selected.name}</h2>
              <div className={card}>
                <Thumb data={thumbs.get(selected.id)} copy />
              </div>
              <p className="text-xs text-rf-muted">
                {info[selected.id] ? `${byLine(info[selected.id].credit)} · ` : ""}
                {categoryName(selected.category)}
              </p>
              <p className="text-xs text-rf-muted">
                {selected.version} · {selected.builtin ? "Built in" : "Yours"}
              </p>
              {selected.state === "NeedsNewer" && <p role="status">⚠ Needs a newer rawflow</p>}
              {info[selected.id] && <CreditCard credit={info[selected.id].credit} onError={(text) => showToast({ text })} onAsking={noAsking} />}
              <div className="flex flex-wrap gap-1.5">
                <button
                  type="button"
                  className={`${btnPrimary} whitespace-nowrap`}
                  disabled={selected.state !== "Ok" || applyTitle !== undefined || applying}
                  title={applyTitle}
                  onClick={() => void applyTo(selected)}
                >
                  Use on photo
                </button>
                <button type="button" className={`${btn} whitespace-nowrap`} disabled={selected.state !== "Ok"} onClick={() => setDialog("share")}>
                  Share…
                </button>
                <button type="button" className={`${btn} whitespace-nowrap`} aria-pressed={isFav(selected)} onClick={() => void toggle("favourite_presets", selected.id)}>
                  {isFav(selected) ? "★" : "☆"} Favourite
                </button>
                <button type="button" className={`${btn} whitespace-nowrap`} onClick={() => void toggle("hidden_presets", selected.id)}>
                  {isHidden(selected) ? "Unhide" : "Hide"}
                </button>
                {!selected.builtin && (
                  <button type="button" className={`${btn} whitespace-nowrap border-rf-danger text-rf-danger`} onClick={() => setDialog("delete")}>
                    Delete…
                  </button>
                )}
              </div>
              {usage !== null && <p className="text-xs">Used by {photos(usage)}</p>}
              {selected.builtin && <p className="text-xs text-rf-muted">Built-in presets cannot be changed or deleted. You can hide this one.</p>}
            </>
          )}
        </aside>
      </div>
      {dialog === "import" && <ImportDialog onClose={() => setDialog(null)} onInstalled={load} />}
      {dialog === "share" && selected && <ShareDialog preset={selected} onClose={() => setDialog(null)} />}
      {dialog === "delete" && selected && (
        <Dialog title={`Delete "${selected.name}"?`} role="alertdialog" onClose={() => setDialog(null)} initialFocus="[data-cancel]">
          <p>{usage === null ? "Photos using it will be shown without it." : `Used by ${photos(usage)}. They will be shown without it.`}</p>
          <div className="flex justify-end gap-2">
            <button type="button" className={btn} data-cancel onClick={() => setDialog(null)}>
              Cancel
            </button>
            <button type="button" className={btnPrimary} onClick={() => void remove()}>
              Delete
            </button>
          </div>
        </Dialog>
      )}
      {dialog === "problems" && (
        <Dialog title="Presets with problems" onClose={() => setDialog(null)}>
          <ul className="flex flex-col gap-2">
            {problems.map((p) => (
              <li key={p.id}>
                <b>{p.name || p.id}</b>
                <span className="block">⚠ {problemText(p)}</span>
              </li>
            ))}
          </ul>
          <div className="flex justify-end">
            <button type="button" className={btn} onClick={() => setDialog(null)}>
              Close
            </button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
