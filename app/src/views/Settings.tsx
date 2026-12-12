// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState, type ReactNode } from "react";
import type { AppPaths } from "../bindings/AppPaths";
import type { Theme } from "../bindings/Theme";
import type { JsonValue } from "../bindings/serde_json/JsonValue";
import { btn } from "../components/ui";
import { errorText, useApi } from "../ipc/client";
import { useApp } from "../state/app";
import { useDeps } from "./edit/panel/common";
import { bulkChange, undoNotice } from "./edit/panel/run";

const THEMES: [Theme, string][] = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
  ["high-contrast", "High contrast"],
];

/** The copy theme-boot.js reads before the first paint. */
const THEME_COPY = "rawflow.theme";

/** The class on <html> that selects the colours (`system` follows the OS). */
function applyTheme(theme: Theme) {
  const light = typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: light)").matches;
  const effective = theme === "system" ? (light ? "light" : "dark") : theme;
  const classes = document.documentElement.classList;
  classes.remove("theme-light", "theme-dark", "theme-high-contrast");
  classes.add(`theme-${effective}`);
}

/** Applies `theme` and keeps the copy theme-boot.js reads. The shell calls it on every stored theme too. */
export function syncTheme(theme: Theme) {
  applyTheme(theme);
  try {
    localStorage.setItem(THEME_COPY, theme);
  } catch {
    // No storage: the next start shows the default until the settings are read.
  }
}

function Section({ title, error, children }: { title: string; error?: string; children: ReactNode }) {
  return (
    <section className="border-t border-rf-line py-3">
      <h2 className="mb-1.5 text-xs font-semibold text-rf-muted">{title}</h2>
      {children}
      <p role="alert" className="text-rf-danger">
        {error ? `⚠ ${error}` : ""}
      </p>
    </section>
  );
}

/** S10 §2.7.7: one column; a change applies at once, an error shows by its control and the old value stays. */
export function Settings() {
  const { commands } = useApi();
  const { settings, setSetting, showToast } = useApp();
  // Values the core accepted, until the next `settings_changed` brings the stored ones.
  const [accepted, setAccepted] = useState<Record<string, unknown>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [paths, setPaths] = useState<AppPaths | null>(null);
  const [authorDraft, setAuthorDraft] = useState<string | null>(null);

  useEffect(() => setAccepted({}), [settings]);
  useEffect(() => {
    let off = false;
    commands
      .appPaths()
      .then((p) => !off && setPaths(p))
      .catch(() => {});
    return () => {
      off = true;
    };
  }, [commands]);

  const value = <T,>(key: string, fallback: T): T => (accepted[key] ?? (settings as Record<string, unknown>)[key] ?? fallback) as T;
  const save = async (key: string, v: JsonValue) => {
    setErrors((e) => ({ ...e, [key]: "" }));
    const err = await setSetting(key, v);
    if (err) setErrors((e) => ({ ...e, [key]: errorText(err) }));
    else setAccepted((a) => ({ ...a, [key]: v }));
  };

  // The same steps and notice (with Undo) as the Edit panel's menu (S10 §2.4), shown as the app toast.
  const deps = useDeps();
  const bulk = async (kind: "show" | "reset") => {
    try {
      const { notice } = await bulkChange(deps, kind);
      showToast({
        text: notice.text,
        action: { label: "Undo", onClick: () => void undoNotice(deps, notice.undo).then(() => showToast(null)) },
      });
    } catch (e) {
      deps.fail(e);
    }
  };

  const theme = value<Theme>("theme", "system");
  useEffect(() => syncTheme(theme), [theme]);

  const learning = value("learning_mode", true);
  const paired = value("show_paired_jpegs", false);
  const author = authorDraft ?? value("author_name", "Me");

  return (
    <div className="h-full overflow-auto bg-rf-bg px-6 py-4 text-rf-text">
      <div className="max-w-140">
        <h1 className="mb-2 text-base font-semibold">Settings</h1>
        <Section title="Appearance" error={errors.theme}>
          <fieldset>
            <legend className="sr-only">Theme</legend>
            <div className="flex flex-wrap gap-3">
              {THEMES.map(([id, label]) => (
                <label key={id} className="flex items-center gap-1">
                  <input type="radio" name="theme" value={id} checked={theme === id} onChange={() => void save("theme", id)} />
                  {label}
                </label>
              ))}
            </div>
          </fieldset>
        </Section>
        <Section title="Learning mode" error={errors.learning_mode}>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              role="switch"
              checked={learning}
              onChange={(e) => void save("learning_mode", e.target.checked)}
            />
            {learning ? "On" : "Off"} — explains each control in the help line, shows "?" and tips
          </label>
        </Section>
        <Section title="Panel">
          <div className="flex gap-2">
            <button type="button" className={btn} onClick={() => void bulk("show")}>
              Show everything
            </button>
            <button type="button" className={btn} onClick={() => void bulk("reset")}>
              Reset layout
            </button>
          </div>
        </Section>
        <Section title="Photos" error={errors.show_paired_jpegs}>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              role="switch"
              checked={paired}
              onChange={(e) => void save("show_paired_jpegs", e.target.checked)}
            />
            {paired ? "On" : "Off"} — show camera JPEGs next to their RAW files
          </label>
        </Section>
        <Section title="Credit" error={errors.author_name}>
          <label className="flex flex-col gap-1">
            Your name on presets you share
            <input
              className="h-7 rounded-md border border-rf-line bg-rf-bg px-2 text-rf-text"
              value={author}
              onChange={(e) => setAuthorDraft(e.target.value)}
              onBlur={() => {
                if (authorDraft !== null) void save("author_name", authorDraft).then(() => setAuthorDraft(null));
              }}
            />
          </label>
        </Section>
        <Section title="Paths">
          <dl>
            <dt>Library</dt>
            <dd className="break-all text-rf-muted">{paths?.data_dir ?? "…"}</dd>
            <dt>Cache</dt>
            <dd className="break-all text-rf-muted">{paths?.cache_dir ?? "…"}</dd>
            <dt>Logs</dt>
            <dd className="break-all text-rf-muted">{paths?.log_dir ?? "…"}</dd>
          </dl>
        </Section>
        <Section title="About and licences">
          <p>rawflow is free software, licensed GPL-3.0-or-later.</p>
          <p className="text-rf-muted">
            It is built from open-source parts; each keeps its own licence, which comes with its source.
          </p>
        </Section>
      </div>
    </div>
  );
}
