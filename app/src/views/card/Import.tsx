// SPDX-License-Identifier: GPL-3.0-or-later
import { useRef, useState } from "react";
import type { CardImportTripsReq } from "../../bindings/CardImportTripsReq";
import type { Trip } from "../../bindings/Trip";
import type { TripsImportResult } from "../../bindings/TripsImportResult";
import { btn, btnPrimary } from "../../components/ui";
import { errorText, useApi } from "../../ipc/client";
import { useAction } from "../../keys";
import { useApp } from "../../state/app";
import { Alert, bytes, plural, Running, useJob, type StepProps } from "./parts";
import { problemOf, selectionOf, TripRows, type TripRow } from "./Trips";

type PlanState = { at: "none" } | { at: "reading" } | { at: "ready"; already: number } | { at: "error"; text: string };

/**
 * S10 §2.7.8 step 1, trip-wise (S13 §3.7 item 1): choose the card folder, read its trips, name, skip or merge them,
 * choose where they go, copy them and count what came.
 */
export function Import({ active, done, goto }: StepProps) {
  const { commands, pickFolder } = useApi();
  const { setCardShoots, chooseFolder, setView } = useApp();
  const [src, setSrc] = useState<string | null>(null);
  const [plan, setPlan] = useState<PlanState>({ at: "none" });
  const [rows, setRows] = useState<TripRow[]>([]);
  const [root, setRoot] = useState("");
  const [existing, setExisting] = useState<ReadonlySet<string>>(new Set());
  const [sent, setSent] = useState<CardImportTripsReq | null>(null);
  const job = useJob<TripsImportResult>("import", "_trips");
  /** The latest read: an older one that answers later (two folders chosen in a row) is dropped. */
  const reads = useRef(0);

  /** The plan is read-only: nothing is written until "Import N trips". */
  const read = async (from: string) => {
    const at = ++reads.current;
    setSrc(from);
    job.reset();
    setPlan({ at: "reading" });
    try {
      const [p, trips] = await Promise.all([commands.cardTripsPlan({ src: from }), commands.libraryTrips().catch(() => [] as Trip[])]);
      if (at !== reads.current) return;
      setRows(p.trips.map((t) => ({ ...t, include: true })));
      setRoot(p.default_root);
      setExisting(new Set(trips.map((t) => t.name)));
      setPlan({ at: "ready", already: p.already });
    } catch (e) {
      if (at === reads.current) setPlan({ at: "error", text: errorText(e) });
    }
  };
  const choose = async () => {
    const picked = await pickFolder();
    if (picked) await read(picked);
  };
  const copy = async (req: CardImportTripsReq) => {
    setSent(req);
    const res = await job.start(() => commands.cardImportTrips(req));
    if (res && !res.report.cancelled) {
      // The trips that are shoots now: a new name with nothing left to copy made no trip (and has no folder).
      const shoots = res.trips.filter((t) => t.folder !== null).map((t) => t.name);
      // None at all: the card's trips stay as they were (an empty list would mean the newest, unrelated shoot).
      if (shoots.length === 0) return;
      setCardShoots(shoots);
      done();
    }
  };
  const changeRoot = async () => {
    const picked = await pickFolder();
    if (picked) setRoot(picked);
  };
  useAction("file.add_folder", () => void choose(), active && job.run.at !== "running" && plan.at !== "reading");

  const { run } = job;
  const res = run.at === "done" ? run.value : null;
  const rep = res?.report;
  const nothingNew = res !== null && !res.report.cancelled && res.trips.every((t) => t.folder === null);
  const problem = problemOf(rows);
  const n = rows.filter((r) => r.include).length;
  return (
    <section className="flex flex-col gap-3" aria-label="Import">
      {run.at === "idle" && plan.at === "none" && (
        <>
          <p className="rounded border border-rf-line p-3">Insert the card, then choose its folder (usually the card itself, with a DCIM folder inside).</p>
          <div>
            <button type="button" className={btnPrimary} onClick={() => void choose()}>
              Choose card folder…
            </button>
          </div>
          <p className="text-rf-muted">
            rawflow splits the card into trips by date. You name them, then the photos are copied into one folder per trip, checked by hash, and appear in
            Library. The card is not changed.
          </p>
        </>
      )}
      {run.at === "idle" && plan.at === "reading" && <p role="status">Reading the card…</p>}
      {run.at === "idle" && plan.at === "error" && (
        <>
          <Alert text={plan.text} />
          <div className="flex gap-2">
            {src && (
              <button type="button" className={btnPrimary} onClick={() => void read(src)}>
                Try again
              </button>
            )}
            <button type="button" className={btn} onClick={() => void choose()}>
              Choose another folder…
            </button>
          </div>
        </>
      )}
      {run.at === "idle" && plan.at === "ready" && rows.length === 0 && (
        <>
          <p role="status">
            {plan.already > 0
              ? `Everything on this card is already imported (${plural(plan.already, "file")}).`
              : `No photos or videos were found in ${src}.`}
          </p>
          <div>
            <button type="button" className={btn} onClick={() => void choose()}>
              Choose another folder…
            </button>
          </div>
        </>
      )}
      {run.at === "idle" && plan.at === "ready" && rows.length > 0 && src && (
        <>
          <h2 className="font-semibold">
            This card holds {plural(rows.length, "trip")}
            {plan.already > 0 && <span className="font-normal text-rf-muted"> · {plural(plan.already, "file")} already imported</span>}
          </h2>
          <TripRows rows={rows} existing={existing} onChange={setRows} />
          <div className="flex min-w-0 items-center gap-2">
            <span className="min-w-0 truncate" title={root}>
              Into: <b>{root}</b>
            </span>
            <button type="button" className={`${btn} shrink-0`} onClick={() => void changeRoot()}>
              Change…
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <button type="button" className={btnPrimary} disabled={problem !== null} onClick={() => void copy({ src, root, trips: selectionOf(rows), auto: false })}>
              {`Import ${plural(n, "trip")}`}
            </button>
            {problem && !problem.alert && <span className="text-rf-muted">{problem.text}</span>}
            <button type="button" className={btn} onClick={() => void choose()}>
              Choose another folder…
            </button>
          </div>
          <Alert text={problem?.alert ? problem.text : ""} />
        </>
      )}
      {run.at === "running" && (
        <>
          <Running label={`Copying from ${sent?.src ?? src}…`} job={job} />
          <p className="text-rf-muted">Cancel keeps what is copied; importing again copies only the rest.</p>
        </>
      )}
      {rep && (
        <>
          <p role="status">
            {rep.cancelled
              ? "Stopped; importing again copies only the rest."
              : nothingNew
                ? "Nothing new to import from this card."
                : `✓ Imported ${plural(rep.trips.length, "trip")}.`}
          </p>
          <ul aria-label="Imported trips" className="flex flex-col gap-1">
            {rep.trips.map((t) => {
              const r = t.report;
              return (
                <li key={t.name}>
                  <b>{t.name}</b>
                  {": "}
                  {t.complete
                    ? `✓ Imported ${plural(r.imported, "photo")} (${bytes(r.bytes_copied)}), ${r.already_imported} already imported, ${r.jpeg_pairs} RAW + JPEG pairs.`
                    : `stopped after ${plural(r.imported, "photo")}; importing again copies the rest.`}
                  {r.videos > 0 && ` Videos: ${r.videos} (counted; copied only when you back up with videos).`}
                  {r.conflicts.length > 0 && (
                    <span className="mt-0.5 block border-l-4 border-rf-danger pl-2">
                      ⚠ {plural(r.conflicts.length, "file")} {r.conflicts.length === 1 ? "has" : "have"} the same name as an imported photo but different
                      content and {r.conflicts.length === 1 ? "was" : "were"} not imported: {r.conflicts.join(", ")}
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
          <div className="flex flex-wrap gap-2">
            {!rep.cancelled && !nothingNew && (
              <button type="button" className={btnPrimary} onClick={() => goto("cull")}>
                Next: Cull →
              </button>
            )}
            {nothingNew && (
              <button type="button" className={btn} onClick={() => void choose()}>
                Choose another folder…
              </button>
            )}
            {rep.cancelled && sent && (
              <button type="button" className={btnPrimary} onClick={() => void copy(sent)}>
                Import again
              </button>
            )}
            {(res?.trips ?? []).map(
              (t) =>
                t.folder !== null && (
                  <button
                    key={t.name}
                    type="button"
                    className={btn}
                    onClick={() => {
                      chooseFolder(t.folder);
                      setView("library");
                    }}
                  >
                    {`Open ${t.name} in Library`}
                  </button>
                ),
            )}
          </div>
        </>
      )}
      {run.at === "error" && (
        <>
          <Alert text={run.text} />
          <div className="flex gap-2">
            {sent && (
              <button type="button" className={btnPrimary} onClick={() => void copy(sent)}>
                Try again
              </button>
            )}
            {plan.at === "ready" && (
              // A taken or bad name: back to the rows as they were typed.
              <button type="button" className={btn} onClick={job.reset}>
                Back to the trips
              </button>
            )}
            <button type="button" className={btn} onClick={() => void choose()}>
              Choose another folder…
            </button>
          </div>
        </>
      )}
      {run.at !== "error" && plan.at !== "error" && <Alert text="" />}
    </section>
  );
}
