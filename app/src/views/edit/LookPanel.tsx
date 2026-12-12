// SPDX-License-Identifier: GPL-3.0-or-later
// "Look", the top of the Edit panel (look-first rework, owner OK 2026-12-12): the Auto card with its reason, preset
// cards drawn on this photo (the look-thumbs command), strength, and Save / Share / Import. Replaces the presets drawer.
import { Download, Save, Search, Share2, Sparkles } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import type { PresetEntry } from "../../bindings/PresetEntry";
import { IconButton } from "../../components/IconButton";
import { card, chipBtn, field, sectionHead } from "../../components/ui";
import { useApi } from "../../ipc/client";
import { parseFrames } from "../../ipc/frame";
import { useAction } from "../../keys";
import { useApp } from "../../state/app";
import { withPreset } from "../../state/doc";
import { ImportDialog } from "../presets/ImportDialog";
import { SaveDialog } from "../presets/SaveDialog";
import { ShareDialog } from "../presets/ShareDialog";
import { bareId, categoryName } from "../presets/parts";
import type { Session } from "./session";

const ALL = "All";
const FAVOURITES = "Favourites";
/** Look cards per look-thumbs call: small batches so the first cards show quickly. */
const BATCH = 6;
/** Wait for the edit to settle before drawing the cards again. */
const SETTLE_MS = 400;
const THUMB_PX = 160;

/** The preset the photo uses, matched with or without its version. */
export const activePreset = (presets: PresetEntry[] | null, id: string | undefined) =>
  id === undefined ? undefined : (presets ?? []).find((p) => p.id === id || bareId(p.id) === bareId(id));

let nextRequest = 1;

/** Thumbnails of the photo under each preset in `ids`, redrawn when the edit (other than the preset) settles. */
function useLookThumbs(s: Session, ids: string[]): Map<string, ImageData> {
  const { commands } = useApi();
  const [thumbs, setThumbs] = useState(() => new Map<string, ImageData>());
  const session = s.api.session;
  // The cards show each preset over the rest of the edit, so a preset or strength change does not redraw them.
  const docKey = JSON.stringify({ ...s.api.doc, preset: undefined, strength: undefined });
  const idsKey = ids.join("\n");
  useEffect(() => {
    if (session === null || idsKey === "") return;
    let live = true;
    const want = idsKey.split("\n");
    const t = setTimeout(async () => {
      for (let i = 0; live && i < want.length; i += BATCH) {
        const batch = want.slice(i, i + BATCH);
        try {
          const buf = await commands.previewLookThumbs({
            session,
            request_id: nextRequest++,
            doc_json: docKey,
            preset_ids: batch,
            long_edge: THUMB_PX,
          });
          const frames = parseFrames(buf);
          if (!live || "error" in frames) return;
          setThumbs((m) => {
            const next = new Map(m);
            frames.forEach((f, k) => next.set(batch[k] ?? "", new ImageData(new Uint8ClampedArray(f.rgba), f.width, f.height)));
            return next;
          });
        } catch {
          return; // superseded by a newer batch, or the preset is gone: the card keeps its plain tile
        }
      }
    }, SETTLE_MS);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [commands, session, docKey, idsKey]);
  return thumbs;
}

function Thumb({ data }: { data: ImageData | undefined }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c || !data) return;
    c.width = data.width;
    c.height = data.height;
    c.getContext("2d")?.putImageData(data, 0, 0);
  }, [data]);
  return <canvas ref={ref} aria-hidden="true" className="aspect-[4/3] w-full bg-rf-photo-surround object-cover" />;
}

export function LookPanel({ s, presets, load }: { s: Session; presets: PresetEntry[] | null; /** Reads the list again. */ load(): void }) {
  const { settings } = useApp();
  const [query, setQuery] = useState("");
  const [shelf, setShelf] = useState(ALL);
  const [dialog, setDialog] = useState<"save" | "share" | "import" | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const touched = useRef(false);
  const off = s.api.disabled !== null;
  const doc = s.api.doc;

  useAction("go.preset_search", () => search.current?.focus());

  const hidden = settings.hidden_presets ?? [];
  const favs = settings.favourite_presets ?? [];
  const usable = (presets ?? []).filter((p) => !hidden.includes(bareId(p.id)));
  const shelves = [ALL, ...(usable.some((p) => favs.includes(bareId(p.id))) ? [FAVOURITES] : []), ...new Set(usable.map((p) => categoryName(p.category)))];
  const q = query.trim().toLowerCase();
  const shown = usable.filter(
    (p) =>
      (shelf === ALL || (shelf === FAVOURITES ? favs.includes(bareId(p.id)) : categoryName(p.category) === shelf)) &&
      (!q || p.name.toLowerCase().includes(q) || categoryName(p.category).toLowerCase().includes(q)),
  );
  const thumbs = useLookThumbs(
    s,
    shown.filter((p) => p.state === "Ok").map((p) => p.id),
  );
  const active = activePreset(presets, doc.preset);
  const strength = doc.strength ?? 1;
  const byAuto = s.parts.length > 0;

  const release = () => {
    if (!touched.current) return;
    touched.current = false;
    s.commit(s.api.doc, "edit");
  };

  return (
    <section aria-label="Look" className="flex flex-col gap-2.5 border-b border-rf-line p-2.5">
      <h2 className={sectionHead}>Look</h2>

      <section aria-label="Why this look" className={`${card} ${byAuto ? "border-rf-accent" : ""}`}>
        <button type="button" className="flex w-full items-start gap-2 p-2.5 text-left hover:bg-rf-line disabled:opacity-50" disabled={off} onClick={s.auto} title="Auto (A)">
          <Sparkles size={16} aria-hidden="true" className="mt-0.5 shrink-0 text-rf-text" />
          <span className="min-w-0 flex-1">
            <b className="block truncate font-semibold">{byAuto && active ? `Auto: ${active.name}` : "Auto"}</b>
            <span className="block text-xs text-rf-muted">{byAuto ? "Chosen for this photo:" : "Pick a look for this photo and say why."}</span>
          </span>
        </button>
        {byAuto && (
          <dl className="flex flex-col gap-1 px-2.5 pb-2.5 text-xs text-rf-muted">
            {s.parts.map(([title, lines]) => (
              <div key={title}>
                <dt className="font-semibold text-rf-text">{title}</dt>
                {lines.map((l) => (
                  <dd key={l}>{l}</dd>
                ))}
              </div>
            ))}
          </dl>
        )}
      </section>

      <label className="relative flex min-w-0 items-center">
        <Search size={13} aria-hidden="true" className="pointer-events-none absolute left-2 text-rf-muted" />
        <span className="sr-only">Find a preset</span>
        <input ref={search} type="search" placeholder="Find a preset" value={query} onChange={(e) => setQuery(e.target.value)} className={`${field} w-full rounded-lg pl-6`} />
      </label>

      <div role="group" aria-label="Preset shelves" className="flex flex-wrap gap-1">
        {shelves.map((g) => (
          <button key={g} type="button" className={chipBtn} aria-pressed={shelf === g} onClick={() => setShelf(g)}>
            {g}
          </button>
        ))}
      </div>

      {presets !== null && shown.length === 0 && <p className="text-rf-muted">No preset found.</p>}
      <ul aria-label="Presets" className="grid grid-cols-3 gap-1.5">
        {shown.map((p) => {
          const ok = p.state === "Ok";
          const on = active?.id === p.id;
          return (
            <li key={p.id}>
              <button
                type="button"
                className={`${card} flex w-full flex-col text-left hover:border-rf-muted disabled:opacity-50 aria-pressed:outline-2 aria-pressed:outline-rf-accent`}
                disabled={off || !ok}
                aria-pressed={on}
                title={ok ? p.name : "This preset cannot be used."}
                onClick={() => s.commit(withPreset(doc, p.id), "preset", `${p.name} — chosen by you`)}
                onMouseEnter={() => s.hover(p.id)}
                onMouseLeave={() => s.hover(null)}
                onFocus={() => s.hover(p.id)}
                onBlur={() => s.hover(null)}
              >
                <Thumb data={thumbs.get(p.id)} />
                <span className="truncate px-1.5 py-1 text-xs">{p.name}</span>
              </button>
            </li>
          );
        })}
      </ul>

      <div className="grid grid-cols-[64px_minmax(0,1fr)_40px] items-center gap-2">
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
          className="rf-range h-6 w-full"
          style={{ "--rf-from": "0%", "--rf-to": `${(strength / 1.5) * 100}%`, "--rf-zero": `${100 / 1.5}%` } as CSSProperties}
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

      <div className="flex items-center gap-1">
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
    </section>
  );
}
