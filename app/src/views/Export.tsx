// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { ExportFormat } from "../bindings/ExportFormat";
import type { ExportPlan } from "../bindings/ExportPlan";
import type { ExportReport } from "../bindings/ExportReport";
import type { ExportSettings } from "../bindings/ExportSettings";
import type { MetadataMode } from "../bindings/MetadataMode";
import type { Scope } from "../bindings/Scope";
import { Dialog } from "../components/Dialog";
import { Progress } from "../components/Progress";
import { btn, btnPrimary } from "../components/ui";
import { errorCode, errorText, useApi } from "../ipc/client";
import { useApp } from "../state/app";

/** The stored `export_settings` has no `dest` (S09 §3.7); it is a local setting. */
type Form = Omit<ExportSettings, "dest">;

/** S08 §3.1 defaults, for a library whose settings are not read yet. */
const DEFAULTS: Form = {
  format: "jpeg",
  quality: 90,
  resize: "Original",
  enlarge: "None",
  name: "{name}",
  metadata: "no_gps",
  scope: "pending",
  jobs: 2,
  every_version: false,
};

const FORMATS: [ExportFormat, string][] = [
  ["jpeg", "JPEG"],
  ["tiff16", "16-bit TIFF"],
  ["png16", "16-bit PNG"],
];

const input = "h-7 rounded-md border border-rf-line bg-rf-bg px-2 text-rf-text";

type PlanState = { at: "none" } | { at: "checking" } | { at: "ready"; plan: ExportPlan } | { at: "error"; text: string };
type RunState = { at: "idle" } | { at: "running" } | { at: "done"; report: ExportReport; names: Record<string, string> };

const base = (path: string) => path.split(/[\\/]/).pop() ?? path;

function Field({ label, htmlFor, error, children }: { label: string; htmlFor?: string; error?: string; children: ReactNode }) {
  return (
    <div className="mb-3 flex flex-col gap-1">
      <label htmlFor={htmlFor} className="text-xs font-semibold text-rf-muted">
        {label}
      </label>
      {children}
      <p role="alert" className="text-rf-danger">
        {error ? `⚠ ${error}` : ""}
      </p>
    </div>
  );
}

/** S10 §2.7.5: settings on the left; plan, progress and results on the right. */
export function Export() {
  const { commands, pickFolder } = useApi();
  const { items, selectedItems, jobs, watch, settings, setSetting, setView } = useApp();
  const stored = settings.export_settings;
  const [form, setForm] = useState<Form>(() => {
    if (!stored) return DEFAULTS;
    const rest: Partial<ExportSettings> = { ...stored };
    delete rest.dest;
    return { ...DEFAULTS, ...rest };
  });
  const [saved, setSaved] = useState(form); // what the plan uses: the last form the core accepted
  const [nameDraft, setNameDraft] = useState(form.name);
  const [edgeDraft, setEdgeDraft] = useState(typeof form.resize === "object" ? String(form.resize.LongEdge) : "2048");
  const [dest, setDest] = useState<string | null | undefined>(undefined); // undefined: not read yet
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [plan, setPlan] = useState<PlanState>({ at: "none" });
  const [run, setRun] = useState<RunState>({ at: "idle" });
  const [again, setAgain] = useState(0);
  const [dialog, setDialog] = useState<{ title: string; lines: string[] } | null>(null);
  // PLAN entry 99: the selection when there is one, else the photos shown.
  const keys = (selectedItems.length > 0 ? selectedItems : items).map((i) => i.key);
  const keyJson = JSON.stringify(keys);
  const itemsRef = useRef(items);
  itemsRef.current = items;
  const [jobId, setJobId] = useState<number | null>(null);
  const exporting = run.at === "running" && jobId !== null ? jobs[jobId] : undefined;

  useEffect(() => {
    let off = false;
    commands
      .localGet({ key: "export_dest" })
      .then((v) => !off && setDest(typeof v === "string" && v ? v : null))
      .catch(() => !off && setDest(null));
    return () => {
      off = true;
    };
  }, [commands]);

  useEffect(() => {
    if (dest === undefined) return;
    if (keys.length === 0 || dest === null) {
      setPlan({ at: "none" });
      return;
    }
    let stale = false;
    setPlan({ at: "checking" });
    commands
      .exportPlan({ keys: JSON.parse(keyJson) as typeof keys, settings: { ...saved, dest } })
      .then((p) => {
        if (stale) return;
        setErrors((e) => ({ ...e, dest: "" }));
        setPlan({ at: "ready", plan: p });
      })
      .catch((e) => {
        if (stale) return;
        const code = errorCode(e);
        const field = code === "E_EXPORT_DEST" ? "dest" : code === "E_EXPORT_NAME" ? "name" : null;
        if (field) setErrors((cur) => ({ ...cur, [field]: errorText(e) }));
        setPlan(field ? { at: "none" } : { at: "error", text: errorText(e) });
      });
    return () => {
      stale = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `keys` is read through its JSON
  }, [commands, saved, dest, keyJson, again]);

  const commit = async (field: string, next: Form) => {
    setForm(next);
    setErrors((e) => ({ ...e, [field]: "" }));
    const err = await setSetting("export_settings", next);
    if (err) setErrors((e) => ({ ...e, [field]: errorText(err) }));
    else setSaved(next);
  };

  const choose = async () => {
    const picked = await pickFolder();
    if (!picked) return;
    setErrors((e) => ({ ...e, dest: "" }));
    try {
      await commands.localSet({ key: "export_dest", value: picked });
      setDest(picked);
    } catch (e) {
      setErrors((cur) => ({ ...cur, dest: errorText(e) }));
    }
  };

  const commitEdge = () => {
    const n = Number(edgeDraft);
    if (!Number.isInteger(n)) return setErrors((e) => ({ ...e, resize: "Enter a whole number of pixels." }));
    void commit("resize", { ...form, resize: { LongEdge: n } });
  };

  const start = async () => {
    if (plan.at !== "ready") return;
    const running = plan.plan;
    const names = Object.fromEntries(running.items.map((i) => [i.hash, base(i.source_path)]));
    setRun({ at: "running" });
    try {
      const job = await commands.exportRun({ plan: running });
      setJobId(job);
      const rep = (await watch.wait(job)).result.value;
      if (rep === null || typeof rep === "string" || !("written" in rep)) throw new Error("unexpected job result");
      setRun({ at: "done", report: rep, names });
    } catch (e) {
      setRun({ at: "idle" });
      if (errorCode(e) === "E_EXPORT_DEST") setErrors((cur) => ({ ...cur, dest: errorText(e) }));
      else setDialog({ title: "Export stopped", lines: [errorText(e)] });
    }
  };

  const anyError = Object.values(errors).some(Boolean);
  const ready = plan.at === "ready" ? plan.plan : null;
  const n = ready?.items.length ?? 0;
  const empty = keys.length === 0 || (ready !== null && n === 0);
  const unchanged = ready ? Math.max(0, keys.length - n - ready.skipped.length) : 0;
  const canRun = ready !== null && n > 0 && !anyError && run.at === "idle";
  const nameOf = (k: (typeof keys)[number]) =>
    items.find((i) => JSON.stringify(i.key) === JSON.stringify(k))?.name ?? ("Hash" in k ? k.Hash : k.Pending);

  return (
    <div className="grid h-full grid-cols-[340px_minmax(0,1fr)] overflow-auto bg-rf-bg text-rf-text">
      <form className="overflow-auto border-r border-rf-line bg-rf-surface p-3" onSubmit={(e) => e.preventDefault()} aria-label="Export settings">
        <h1 className="mb-3 text-base font-semibold">Export</h1>
        <Field label="Folder" htmlFor="export-dest" error={errors.dest}>
          <div className="flex gap-2">
            <input id="export-dest" readOnly className={`${input} min-w-0 flex-1`} value={dest ?? ""} placeholder="No folder chosen" />
            <button type="button" className={btn} onClick={() => void choose()}>
              Choose…
            </button>
          </div>
        </Field>
        <Field label="Photos" htmlFor="export-scope" error={errors.scope}>
          <select
            id="export-scope"
            className={input}
            value={form.scope}
            onChange={(e) => void commit("scope", { ...form, scope: e.target.value as Scope })}
          >
            <option value="pending">Only what changed</option>
            <option value="all">All</option>
          </select>
        </Field>
        <fieldset className="mb-3">
          <legend className="text-xs font-semibold text-rf-muted">Format</legend>
          <div className="flex flex-wrap gap-3">
            {FORMATS.map(([value, label]) => (
              <label key={value} className="flex items-center gap-1">
                <input
                  type="radio"
                  name="export-format"
                  value={value}
                  checked={form.format === value}
                  onChange={() => void commit("format", { ...form, format: value })}
                />
                {label}
              </label>
            ))}
          </div>
          <p role="alert" className="text-rf-danger">
            {errors.format ? `⚠ ${errors.format}` : ""}
          </p>
        </fieldset>
        <Field label={`Quality ${form.quality}`} htmlFor="export-quality" error={errors.quality}>
          <input
            id="export-quality"
            type="range"
            min={1}
            max={100}
            value={form.quality}
            disabled={form.format !== "jpeg"}
            onChange={(e) => void commit("quality", { ...form, quality: Number(e.target.value) })}
          />
          {form.format !== "jpeg" && <span className="text-rf-muted">Quality applies to JPEG only.</span>}
        </Field>
        <Field label="Size" htmlFor="export-resize" error={errors.resize}>
          <div className="flex gap-2">
            <select
              id="export-resize"
              className={input}
              value={form.resize === "Original" ? "original" : "edge"}
              onChange={(e) => {
                if (e.target.value === "original") void commit("resize", { ...form, resize: "Original" });
                else commitEdge();
              }}
            >
              <option value="original">Original</option>
              <option value="edge">Long edge</option>
            </select>
            {form.resize !== "Original" && (
              <input
                aria-label="Long edge in pixels"
                type="number"
                min={256}
                max={20000}
                className={`${input} w-24`}
                value={edgeDraft}
                onChange={(e) => setEdgeDraft(e.target.value)}
                onBlur={commitEdge}
              />
            )}
          </div>
        </Field>
        <Field label="Enlarge" htmlFor="export-enlarge" error={errors.enlarge}>
          <select id="export-enlarge" className={input} value="none" disabled>
            <option value="none">Off</option>
          </select>
        </Field>
        <Field label="File names" htmlFor="export-name" error={errors.name}>
          <input
            id="export-name"
            className={input}
            value={nameDraft}
            onChange={(e) => setNameDraft(e.target.value)}
            onBlur={() => nameDraft !== form.name && void commit("name", { ...form, name: nameDraft })}
          />
          <span className="text-rf-muted">{"Use {name}, {date}, {seq}, {preset}."}</span>
        </Field>
        <Field label="Metadata" htmlFor="export-metadata" error={errors.metadata}>
          <select
            id="export-metadata"
            className={input}
            value={form.metadata}
            onChange={(e) => void commit("metadata", { ...form, metadata: e.target.value as MetadataMode })}
          >
            <option value="all">Keep camera info and location</option>
            <option value="no_gps">Keep camera info, drop location</option>
            <option value="none">Drop all</option>
          </select>
        </Field>
        <Field label="Speed" htmlFor="export-jobs" error={errors.jobs}>
          <select
            id="export-jobs"
            className={input}
            value={form.jobs}
            onChange={(e) => void commit("jobs", { ...form, jobs: Number(e.target.value) })}
          >
            {[1, 2, 3, 4, 5, 6, 7, 8].map((j) => (
              <option key={j} value={j}>
                {j} at a time
              </option>
            ))}
          </select>
        </Field>
      </form>

      <section className="flex max-w-3xl flex-col gap-3 p-4" aria-label="Plan and results">
        {run.at === "done" ? (
          <>
            <p role="status" className="font-bold">
              ✓ {run.report.written.length} exported
              {run.report.cancelled ? " · cancelled" : ""}
            </p>
            {run.report.stopped && <p role="alert">⚠ Stopped: {run.report.stopped}</p>}
            {run.report.failed.length > 0 && (
              <p>
                ⚠ {run.report.failed.length} failed —{" "}
                <button
                  type="button"
                  className="underline"
                  onClick={() =>
                    setDialog({
                      title: "Photos that were not exported",
                      lines: run.report.failed.map(([hash, why]) => `${run.names[hash] ?? hash}: ${why}`),
                    })
                  }
                >
                  show details
                </button>
              </p>
            )}
            <div className="flex gap-2">
              {/* ponytail: no command or opener permission reveals a folder yet. */}
              <button type="button" className={btnPrimary} disabled title="Not available yet">
                Open folder
              </button>
              <button
                type="button"
                className={btn}
                onClick={() => {
                  setRun({ at: "idle" });
                  setAgain((a) => a + 1);
                }}
              >
                Export more
              </button>
            </div>
          </>
        ) : (
          <>
            {exporting ? (
              <Progress
                label="Exporting…"
                progress={exporting}
                onCancel={() => commands.jobCancel({ job: exporting.job }).catch(() => {})}
              />
            ) : empty ? (
              <>
                <p role="status">Nothing to export. Choose photos in Library, or change the scope.</p>
                <div>
                  <button type="button" className={btnPrimary} onClick={() => setView("library")}>
                    Go to Library
                  </button>
                </div>
              </>
            ) : plan.at === "checking" ? (
              <p role="status">Checking…</p>
            ) : plan.at === "error" ? (
              <p role="alert">⚠ {plan.text}</p>
            ) : ready ? (
              <>
                <p role="status">
                  <b>
                    {n} photo{n === 1 ? "" : "s"} will be exported
                  </b>
                  {unchanged > 0 && ` · ${unchanged} unchanged skipped`}
                </p>
                <p className="text-rf-muted">
                  {ready.items
                    .slice(0, 3)
                    .map((i) => base(i.target_path))
                    .join(", ")}
                  {n > 3 ? ", …" : ""}
                </p>
                {ready.skipped.length > 0 && (
                  <p>
                    ⚠ {ready.skipped.length} warning{ready.skipped.length === 1 ? "" : "s"} —{" "}
                    <button
                      type="button"
                      className="underline"
                      onClick={() =>
                        setDialog({ title: "Photos that will be skipped", lines: ready.skipped.map(([k, why]) => `${nameOf(k)}: ${why}`) })
                      }
                    >
                      show details
                    </button>
                  </p>
                )}
              </>
            ) : (
              <p role="status">{dest === null ? "Choose a folder to export to." : ""}</p>
            )}
            <div>
              <button type="button" className={btnPrimary} disabled={!canRun} onClick={() => void start()}>
                {`Export ${n} photo${n === 1 ? "" : "s"}`}
              </button>
            </div>
          </>
        )}
      </section>
      {dialog && (
        <Dialog title={dialog.title} onClose={() => setDialog(null)}>
          <ul>
            {dialog.lines.map((l, i) => (
              <li key={i}>{l}</li>
            ))}
          </ul>
          <button type="button" className={btn} onClick={() => setDialog(null)}>
            Close
          </button>
        </Dialog>
      )}
    </div>
  );
}
