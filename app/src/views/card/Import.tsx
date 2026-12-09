// SPDX-License-Identifier: GPL-3.0-or-later
import { useState } from "react";
import type { CardImportResult } from "../../bindings/CardImportResult";
import { btn, btnPrimary } from "../../components/ui";
import { useApi } from "../../ipc/client";
import { useAction } from "../../keys";
import { useApp } from "../../state/app";
import { Alert, bytes, plural, Running, useJob, type StepProps } from "./parts";

/** S10 §2.7.8 step 1: choose the card folder, copy it, count what came. */
export function Import({ active, done, goto }: StepProps) {
  const { commands, pickFolder } = useApi();
  const { setCardShoot, chooseFolder, setView } = useApp();
  const [src, setSrc] = useState<string | null>(null);
  const job = useJob<CardImportResult>("import");

  const copy = async (from: string) => {
    setSrc(from);
    const res = await job.start(() => commands.cardImport({ src: from, shoot: null }));
    if (res && !res.report.cancelled) {
      setCardShoot(res.shoot);
      done();
    }
  };
  const choose = async () => {
    const picked = await pickFolder();
    if (picked) await copy(picked);
  };
  useAction("file.add_folder", () => void choose(), active && job.run.at !== "running");

  const { run } = job;
  const res = run.at === "done" ? run.value : null;
  const rep = res?.report;
  return (
    <section className="flex flex-col gap-3" aria-label="Import">
      {run.at === "idle" && (
        <>
          <p className="rounded border border-rf-line p-3">Insert the card, then choose its folder (usually the card itself, with a DCIM folder inside).</p>
          <div>
            <button type="button" className={btnPrimary} onClick={() => void choose()}>
              Choose card folder…
            </button>
          </div>
          <p className="text-rf-muted">
            Photos are copied to rawflow&apos;s working copy, checked by hash, and appear in Library as a new folder. The card is not changed.
          </p>
        </>
      )}
      {run.at === "running" && (
        <>
          <Running label={`Copying from ${src}…`} job={job} />
          <p className="text-rf-muted">Cancel keeps what is copied; importing again copies only the rest.</p>
        </>
      )}
      {rep && (
        <>
          {rep.cancelled ? (
            <p role="status">Stopped; importing again copies only the rest.</p>
          ) : (
            <p role="status">
              ✓ Imported {plural(rep.imported, "photo")} ({bytes(rep.bytes_copied)}), {rep.already_imported} already imported, {rep.jpeg_pairs} RAW + JPEG pairs.
              {rep.videos > 0 && ` Videos: ${rep.videos} (counted; copied only when you back up with videos).`}
            </p>
          )}
          {rep.conflicts.length > 0 && (
            <p className="border-l-4 border-rf-danger pl-2">
              ⚠ {plural(rep.conflicts.length, "file")} {rep.conflicts.length === 1 ? "has" : "have"} the same name as an imported photo but different content and{" "}
              {rep.conflicts.length === 1 ? "was" : "were"} not imported: {rep.conflicts.join(", ")}
            </p>
          )}
          <div className="flex gap-2">
            {!rep.cancelled && (
              <button type="button" className={btnPrimary} onClick={() => goto("cull")}>
                Next: Cull →
              </button>
            )}
            {rep.cancelled && src && (
              <button type="button" className={btnPrimary} onClick={() => void copy(src)}>
                Import again
              </button>
            )}
            {res?.folder != null && (
              <button
                type="button"
                className={btn}
                onClick={() => {
                  chooseFolder(res.folder);
                  setView("library");
                }}
              >
                Open in Library
              </button>
            )}
          </div>
        </>
      )}
      {run.at === "error" && (
        <>
          <Alert text={run.text} />
          <div className="flex gap-2">
            {src && (
              <button type="button" className={btnPrimary} onClick={() => void copy(src)}>
                Try again
              </button>
            )}
            <button type="button" className={btn} onClick={() => void choose()}>
              Choose another folder…
            </button>
          </div>
        </>
      )}
      {run.at !== "error" && <Alert text="" />}
    </section>
  );
}
