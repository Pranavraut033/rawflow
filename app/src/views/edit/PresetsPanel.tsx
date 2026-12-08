// SPDX-License-Identifier: GPL-3.0-or-later
// The left panel: preset search and list, the strength slider, Save / Share / Import (Phase 5) and History.
import { useEffect, useRef, useState } from "react";
import type { PresetEntry } from "../../bindings/PresetEntry";
import { btn } from "../../components/ui";
import { useApi } from "../../ipc/client";
import { useAction } from "../../keys";
import { withPreset } from "../../state/doc";
import { History } from "./History";
import type { Session } from "./session";

const LATER = "Coming in a later version.";
const NONE: PresetEntry[] = [];

export function PresetsPanel({ s }: { s: Session }) {
  const { commands } = useApi();
  const [presets, setPresets] = useState<PresetEntry[] | null>(null);
  const [query, setQuery] = useState("");
  const search = useRef<HTMLInputElement>(null);
  const touched = useRef(false);
  const off = s.api.disabled !== null;
  const doc = s.api.doc;

  useAction("go.preset_search", () => search.current?.focus());
  useEffect(() => {
    let dead = false;
    commands
      .presetList()
      .then((l) => !dead && setPresets(l))
      .catch(() => !dead && setPresets([]));
    return () => {
      dead = true;
    };
  }, [commands]);

  const q = query.trim().toLowerCase();
  const shown = (presets ?? []).filter((p) => !q || p.name.toLowerCase().includes(q) || p.category.toLowerCase().includes(q));
  const groups = [...new Set(shown.map((p) => p.category))];
  const strength = doc.strength ?? 1;

  const release = () => {
    if (!touched.current) return;
    touched.current = false;
    s.commit(s.api.doc, "edit");
  };

  return (
    <aside aria-label="Presets" className="flex min-h-0 flex-col gap-3 overflow-auto border-r border-rf-line bg-rf-surface p-3">
      <label className="flex flex-col gap-1">
        <span>Find a preset</span>
        <input
          ref={search}
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          className="rounded border border-rf-line bg-rf-bg px-2 py-1 text-rf-text"
        />
      </label>
      <div className="flex flex-col gap-2">
        {presets !== null && shown.length === 0 && <p className="text-rf-muted">No preset found.</p>}
        {groups.map((g) => (
          <section key={g} aria-label={g} className="flex flex-col gap-1">
            <b className="text-sm">{g}</b>
            {shown
              .filter((p) => p.category === g)
              .map((p) => {
                const usable = p.state === "Ok";
                return (
                  <button
                    key={p.id}
                    type="button"
                    className={`${btn} text-left`}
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
      <div className="flex flex-col gap-1">
        <div className="flex justify-between">
          <label htmlFor="preset-strength">Strength</label>
          <output htmlFor="preset-strength">{Math.round(strength * 100)} %</output>
        </div>
        <input
          id="preset-strength"
          type="range"
          min={0}
          max={1.5}
          step={0.01}
          value={strength}
          disabled={off || doc.preset === undefined}
          aria-valuetext={`${Math.round(strength * 100)} %`}
          className="h-6 w-full accent-rf-accent"
          onChange={(e) => {
            touched.current = true;
            s.api.preview({ ...doc, strength: Number(e.target.value) });
          }}
          onPointerUp={release}
          onPointerCancel={release}
          onKeyUp={release}
          onBlur={release}
        />
      </div>
      <div className="flex flex-col gap-1">
        {["Save as preset…", "Share…", "Import…"].map((label, i) => (
          <div key={label} className="flex flex-col">
            <button type="button" className={btn} disabled aria-describedby={`later-${i}`}>
              {label}
            </button>
            <span id={`later-${i}`} className="sr-only">
              {LATER}
            </span>
          </div>
        ))}
      </div>
      <History hash={s.api.hash} rev={s.rev} presets={presets ?? NONE} disabled={off} onRestore={s.restore} />
    </aside>
  );
}
