// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef, useState } from "react";
import type { MigrationReport } from "../bindings/MigrationReport";
import { Dialog } from "../components/Dialog";
import { btn, btnPrimary } from "../components/ui";
import { errorCode, errorText, useApi } from "../ipc/client";
import { useApp } from "../state/app";

/** Nothing is drawn but the background for this long, so a fast start never flashes a card (S10 §2.7.1). */
const DRAW_AFTER_MS = 300;

type Phase =
  | { at: "working" }
  | { at: "done"; report: MigrationReport }
  | { at: "error"; text: string; retry: boolean };

/** Window close; the shell has no other quit path (no `core:window:allow-close` in the capabilities). */
const quit = () => window.close();

/**
 * Before any workspace: opens the library (its errors are S01's start-up texts), runs the v1 migration as a
 * job and says what it did. Nothing to say (no v1 data) means `onReady` at once and nothing is drawn.
 */
export function Start({ onReady }: { onReady: () => void }) {
  const { commands } = useApi();
  const { watch, jobs } = useApp();
  const [phase, setPhase] = useState<Phase>({ at: "working" });
  const [attempt, setAttempt] = useState(0);
  const [job, setJob] = useState<number | null>(null);
  const [drawn, setDrawn] = useState(false);
  const [details, setDetails] = useState(false);
  const alive = useRef(false);
  const started = useRef(-1);
  const ready = useRef(onReady);
  ready.current = onReady;
  const first = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    alive.current = true;
    const t = setTimeout(() => setDrawn(true), DRAW_AFTER_MS);
    return () => {
      alive.current = false;
      clearTimeout(t);
    };
  }, []);

  useEffect(() => {
    if (started.current === attempt) return; // StrictMode runs effects twice
    started.current = attempt;
    void (async () => {
      try {
        await commands.libraryFolders();
        const id = await commands.libraryMigrateV1({ dry_run: false });
        if (alive.current) setJob(id);
        const report = (await watch.wait(id)).result;
        if (report.kind !== "migrate") throw new Error("unexpected job result");
        const r = report.value;
        if (!alive.current) return;
        if (r.shoots === 0 && r.photos === 0 && r.skipped.length === 0) ready.current();
        else setPhase({ at: "done", report: r });
      } catch (e) {
        if (!alive.current) return;
        // S10 §4: Retry for a busy library and a failed import; a newer library only offers Quit.
        setPhase({ at: "error", text: errorText(e), retry: errorCode(e) !== "E_LIBRARY_NEWER" });
      }
    })();
  }, [attempt, commands, watch]);

  useEffect(() => {
    if (drawn && phase.at === "error") first.current?.focus();
  }, [drawn, phase.at]);

  // Enter presses the default button even when focus is elsewhere; Esc does nothing.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) first.current?.click();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  const retry = () => {
    setPhase({ at: "working" });
    setJob(null);
    setAttempt((n) => n + 1);
  };

  if (!drawn) return <div className="h-full bg-rf-bg" />;

  const progress = job === null ? undefined : jobs[job];
  const done = progress?.done ?? 0;
  const total = progress?.total ?? 0;
  const text = `${done} of ${total}`;
  return (
    <div className="flex h-full items-center justify-center bg-rf-bg text-rf-text">
      <div className="flex min-h-48 w-96 flex-col gap-2.5 rounded-lg border border-rf-line bg-rf-surface p-4 shadow-lg">
        {phase.at === "working" && (
          <>
            <b>Bringing in your edits from rawflow 1…</b>
            <div
              role="progressbar"
              aria-label="Bringing in your edits"
              aria-valuemin={0}
              aria-valuemax={total}
              aria-valuenow={done}
              aria-valuetext={text}
              className="h-1 w-full overflow-hidden rounded-sm bg-rf-line"
            >
              <div className="h-full bg-rf-accent" style={{ width: `${total > 0 ? Math.round((done / total) * 100) : 0}%` }} />
            </div>
            <p role="status">{text}</p>
            <p className="text-rf-muted">This cannot be cancelled; it takes a few seconds.</p>
          </>
        )}
        {phase.at === "done" && (
          <>
            <b>✓ Done</b>
            <p role="status">
              Imported edits from {phase.report.shoots} shoots ({phase.report.photos} photos).
              {phase.report.skipped.length > 0 && (
                <>
                  {" "}
                  {phase.report.skipped.length} skipped —{" "}
                  <button type="button" className="underline" onClick={() => setDetails(true)}>
                    show details
                  </button>
                  .
                </>
              )}
            </p>
            <div className="mt-auto flex justify-end gap-2">
              <button ref={first} type="button" autoFocus className={btnPrimary} onClick={() => ready.current()}>
                Continue
              </button>
            </div>
          </>
        )}
        {phase.at === "error" && (
          <>
            <b>⚠ rawflow cannot open its library</b>
            <p role="status">{phase.text}</p>
            <div className="mt-auto flex justify-end gap-2">
              {phase.retry && (
                <button ref={first} type="button" className={btnPrimary} onClick={retry}>
                  Retry
                </button>
              )}
              <button ref={phase.retry ? undefined : first} type="button" className={btn} onClick={quit}>
                Quit
              </button>
            </div>
          </>
        )}
      </div>
      {details && phase.at === "done" && (
        <Dialog title="Skipped" onClose={() => setDetails(false)}>
          <ul>
            {phase.report.skipped.map((n, i) => (
              <li key={i}>
                {n.source}
                {n.id ? ` ${n.id}` : ""}: {n.why}
              </li>
            ))}
          </ul>
          <button type="button" className={btn} onClick={() => setDetails(false)}>
            Close
          </button>
        </Dialog>
      )}
    </div>
  );
}
