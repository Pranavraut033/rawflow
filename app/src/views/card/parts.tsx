// SPDX-License-Identifier: GPL-3.0-or-later
// What the four Card steps share: one job's life cycle, its running line and the plain-text helpers.
import { useState } from "react";
import type { JobProgress } from "../../bindings/JobProgress";
import type { JobResult } from "../../bindings/JobResult";
import { Progress } from "../../components/Progress";
import { btn } from "../../components/ui";
import { errorText, useApi } from "../../ipc/client";
import { useApp, type CardStep } from "../../state/app";

export type StepName = CardStep;

/** The steps in order, with the words people see (the Card header and Library's "in progress" bar). */
export const STEPS: [StepName, string][] = [
  ["import", "Import"],
  ["cull", "Cull"],
  ["backup", "Back up"],
  ["free", "Free card"],
];

/** What every step gets: whether it is the one on screen, and how it tells the frame it is done. */
export interface StepProps {
  active: boolean;
  done(): void;
  goto(step: StepName): void;
}

/** The destructive button: heavy border, never the accent (HANDOVER "Confirm dialog"). */
export const danger =
  "inline-flex min-h-7 min-w-7 items-center justify-center rounded-md border-2 border-rf-danger bg-rf-surface px-3 py-0.5 font-semibold text-rf-danger disabled:opacity-50";

/** Decimal units, as the wireframe shows them ("5.1 GB"). */
export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(n / 1e3))} KB`;
}

export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** A row the core keeps as JSON (a failed photo, a failed file): text as it is, a pair joined, else its JSON. */
export function rowText(row: unknown): string {
  if (typeof row === "string") return row;
  if (Array.isArray(row)) return row.map(rowText).join(" — ");
  return JSON.stringify(row);
}

export type Run<T> = { at: "idle" } | { at: "running"; job: number | null } | { at: "done"; value: T } | { at: "error"; text: string };

/**
 * Starts a job and waits for its end; `T` is the `value` of its `kind`'s result. `jobs` has its progress, `jobCancel` stops it.
 * The kind is the step's command plus `suffix` (Import's trip-wise job adds "_trips", S13 §3.6).
 */
export function useJob<T>(step: StepName, suffix = "") {
  const kind = `card_${step}${suffix}` as JobResult["kind"]; // built, not quoted: the lint check keeps command names out of strings
  const { commands } = useApi();
  const { watch, jobs } = useApp();
  const [run, setRun] = useState<Run<T>>({ at: "idle" });
  const start = async (begin: () => Promise<number>): Promise<T | null> => {
    setRun({ at: "running", job: null });
    try {
      const job = await begin();
      setRun({ at: "running", job });
      const done = await watch.wait(job);
      if (done.result.kind !== kind) throw new Error("unexpected job result");
      const value = done.result.value as T;
      setRun({ at: "done", value });
      return value;
    } catch (e) {
      setRun({ at: "error", text: errorText(e) });
      return null;
    }
  };
  const job = run.at === "running" ? run.job : null;
  return {
    run,
    start,
    progress: job === null ? undefined : jobs[job],
    cancel: () => {
      if (job !== null) commands.jobCancel({ job }).catch(() => {});
    },
    reset: () => setRun({ at: "idle" }),
  };
}

/** "Copying… 84 of 212" with Cancel; before the first progress event only the label. */
export function Running({ label, job }: { label: string; job: { progress?: JobProgress; cancel(): void } }) {
  if (job.progress) return <Progress label={label} progress={job.progress} onCancel={job.cancel} />;
  return (
    <div className="flex items-center gap-2">
      <span className="text-rf-muted">{label}</span>
      <button type="button" className={btn} onClick={job.cancel}>
        Cancel
      </button>
    </div>
  );
}

/** The step's error area: always in the page so a screen reader hears it appear. */
export function Alert({ text }: { text: string }) {
  return (
    <p role="alert" className="text-rf-danger empty:hidden">
      {text ? `⚠ ${text}` : ""}
    </p>
  );
}
