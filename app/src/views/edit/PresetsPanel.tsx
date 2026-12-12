// SPDX-License-Identifier: GPL-3.0-or-later
// The presets drawer over the photo: preset search and list, the strength slider, Save / Share / Import (Phase 5).
import { Download, Save, Search, Share2, X } from "lucide-react";
import { useRef, useState } from "react";
import type { PresetEntry } from "../../bindings/PresetEntry";
import { IconButton } from "../../components/IconButton";
import { field } from "../../components/ui";
import { useAction } from "../../keys";
import { useApp } from "../../state/app";
import { withPreset } from "../../state/doc";
import { ImportDialog } from "../presets/ImportDialog";
import { SaveDialog } from "../presets/SaveDialog";
import { ShareDialog } from "../presets/ShareDialog";
import { bareId, categoryName } from "../presets/parts";
import type { Session } from "./session";

const FAVOURITES = "Favourites";

/** The preset the photo uses, matched with or without its version. */
export const activePreset = (presets: PresetEntry[] | null, id: string | undefined) =>
  id === undefined ? undefined : (presets ?? []).find((p) => p.id === id || bareId(p.id) === bareId(id));

export function PresetsPanel({
  s,
  presets,
  load,
  open,
  onOpen,
}: {
  s: Session;
  presets: PresetEntry[] | null;
  /** Reads the list again (after a save or an import). */
  load(): void;
  open: boolean;
  onOpen(open: boolean): void;
}) {
  const { settings } = useApp();
  const [query, setQuery] = useState("");
  const [dialog, setDialog] = useState<"save" | "share" | "import" | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const touched = useRef(false);
  const off = s.api.disabled !== null;
  const doc = s.api.doc;

  useAction("go.preset_search", () => {
    onOpen(true);
    requestAnimationFrame(() => search.current?.focus());
  });

  const hidden = settings.hidden_presets ?? [];
  const favs = settings.favourite_presets ?? [];
  const q = query.trim().toLowerCase();
  const shown = (presets ?? []).filter(
    (p) => !hidden.includes(bareId(p.id)) && (!q || p.name.toLowerCase().includes(q) || categoryName(p.category).toLowerCase().includes(q)),
  );
  const favRows = shown.filter((p) => favs.includes(bareId(p.id)));
  const rest = shown.filter((p) => !favs.includes(bareId(p.id)));
  const groups: [string, PresetEntry[]][] = [
    ...(favRows.length > 0 ? [[FAVOURITES, favRows] as [string, PresetEntry[]]] : []),
    ...[...new Set(rest.map((p) => categoryName(p.category)))].map((g) => [g, rest.filter((p) => categoryName(p.category) === g)] as [string, PresetEntry[]]),
  ];
  const active = activePreset(presets, doc.preset);
  const strength = doc.strength ?? 1;

  const release = () => {
    if (!touched.current) return;
    touched.current = false;
    s.commit(s.api.doc, "edit");
  };

  return (
    <aside
      aria-label="Presets"
      className={`${open ? "flex" : "hidden"} absolute inset-y-0 left-0 z-20 w-64 min-h-0 flex-col border-r border-rf-line bg-rf-surface shadow-lg`}
    >
      <div className="flex items-center gap-1 border-b border-rf-line p-2">
        <label className="relative flex min-w-0 flex-1 items-center">
          <Search size={13} aria-hidden="true" className="pointer-events-none absolute left-2 text-rf-muted" />
          <span className="sr-only">Find a preset</span>
          <input
            ref={search}
            type="search"
            placeholder="Find a preset"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className={`${field} w-full pl-6`}
          />
        </label>
        <IconButton icon={X} label="Close presets" onClick={() => onOpen(false)} />
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-auto p-1.5">
        {presets !== null && shown.length === 0 && <p className="p-2 text-rf-muted">No preset found.</p>}
        {groups.map(([g, members]) => (
          <section key={g} aria-label={g} className="flex flex-col">
            <b className="px-2 py-1 text-xs font-semibold text-rf-muted">{g}</b>
            {members.map((p) => {
              const usable = p.state === "Ok";
              return (
                <button
                  key={p.id}
                  type="button"
                  className="flex min-h-7 items-center truncate rounded-md px-2 text-left hover:bg-rf-line disabled:opacity-50 aria-pressed:bg-rf-accent aria-pressed:text-rf-on-accent"
                  disabled={off || !usable}
                  aria-pressed={doc.preset === p.id}
                  title={usable ? undefined : "This preset cannot be used."}
                  onClick={() => s.commit(withPreset(doc, p.id), "preset", `${p.name} — chosen by you`)}
                  onMouseEnter={() => s.hover(p.id)}
                  onMouseLeave={() => s.hover(null)}
                  onFocus={() => s.hover(p.id)}
                  onBlur={() => s.hover(null)}
                >
                  {p.name}
                </button>
              );
            })}
          </section>
        ))}
      </div>
      <div className="grid grid-cols-[64px_minmax(0,1fr)_40px] items-center gap-2 border-t border-rf-line px-2.5 py-1.5">
        <label htmlFor="preset-strength" className="text-rf-muted">
          Strength
        </label>
        <input
          id="preset-strength"
          type="range"
          min={0}
          max={1.5}
          step={0.01}
          value={strength}
          disabled={off || doc.preset === undefined}
          aria-valuetext={`${Math.round(strength * 100)} %`}
          className="h-4 w-full accent-rf-muted"
          onChange={(e) => {
            touched.current = true;
            s.api.preview({ ...doc, strength: Number(e.target.value) });
          }}
          onPointerUp={release}
          onPointerCancel={release}
          onKeyUp={release}
          onBlur={release}
        />
        <output htmlFor="preset-strength" className="text-right tabular-nums">
          {Math.round(strength * 100)} %
        </output>
      </div>
      <div className="flex items-center gap-1 border-t border-rf-line px-2 py-1.5">
        <IconButton icon={Save} label="Save as preset…" disabled={off} onClick={() => setDialog("save")} />
        <IconButton
          icon={Share2}
          label="Share…"
          disabled={active?.state !== "Ok"}
          title={active ? "Share…" : "Choose a preset to share it."}
          onClick={() => setDialog("share")}
        />
        <IconButton icon={Download} label="Import…" onClick={() => setDialog("import")} />
      </div>
      {dialog === "save" && <SaveDialog docJson={JSON.stringify(doc)} activeId={active?.id} onClose={() => setDialog(null)} onSaved={load} />}
      {dialog === "share" && active && <ShareDialog preset={active} onClose={() => setDialog(null)} />}
      {dialog === "import" && <ImportDialog onClose={() => setDialog(null)} onInstalled={load} />}
    </aside>
  );
}
