// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import type { CardFreePlan } from "../../bindings/CardFreePlan";
import type { CardFreePlanReq } from "../../bindings/CardFreePlanReq";
import type { FreeResult } from "../../bindings/FreeResult";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
import { errorText, useApi } from "../../ipc/client";
import { useApp } from "../../state/app";
import { Alert, bytes, danger, plural, Running, useJob, type StepProps } from "./parts";

type PlanState = { at: "none" } | { at: "checking" } | { at: "ready"; plan: CardFreePlan } | { at: "error"; text: string };

/** S10 §2.7.8 step 4: plan, confirm in an alert dialog, apply. Deletes only the files in a verified plan. */
export function Free({ active, done }: StepProps) {
  const { commands } = useApi();
  const { cardShoots } = useApp();
  const job = useJob<FreeResult>("free");
  const [rejects, setRejects] = useState(false);
  const [plan, setPlan] = useState<PlanState>({ at: "none" });
  const [again, setAgain] = useState(0);
  const [why, setWhy] = useState(false);
  const [confirm, setConfirm] = useState<CardFreePlan | null>(null);
  const [error, setError] = useState("");
  const state = job.run.at;
  const running = state === "running";
  // Every trip of the import at once (S13 §3.5); the plan id joins the per-trip ids and goes back unchanged.
  const req: CardFreePlanReq = { shoot: null, shoots: [...cardShoots], rejects_without_backup: rejects };
  const reqJson = JSON.stringify(req);

  useEffect(() => {
    if (!active || state !== "idle") return; // a result or an error is on screen: "Make a new plan" / "Done" plan again
    let stale = false;
    setPlan({ at: "checking" });
    commands
      .cardFreePlan(JSON.parse(reqJson) as CardFreePlanReq)
      .then((p) => !stale && setPlan({ at: "ready", plan: p }))
      .catch((e) => !stale && setPlan({ at: "error", text: errorText(e) }));
    return () => {
      stale = true;
    };
  }, [commands, active, state, reqJson, again]);

  // The dialog shows a plan fetched now, not the one on screen: the card may have changed since.
  const open = async () => {
    setError("");
    try {
      const fresh = await commands.cardFreePlan(req);
      setPlan({ at: "ready", plan: fresh });
      if (fresh.files.length > 0) setConfirm(fresh);
    } catch (e) {
      setError(errorText(e));
    }
  };
  const apply = async (p: CardFreePlan) => {
    setConfirm(null);
    const res = await job.start(() => commands.cardFreeApply({ plan_id: p.plan_id }));
    if (res && res.refused.length === 0 && res.deleted.length > 0) done();
  };
  const again_ = () => {
    job.reset();
    setAgain((a) => a + 1);
  };

  const ready = plan.at === "ready" ? plan.plan : null;
  const res = job.run.at === "done" ? job.run.value : null;
  const reason = plan.at === "error" ? "" : plan.at === "ready" && plan.plan.files.length === 0 ? "Nothing is backed up and checked yet: back up first." : "";
  return (
    <section className="flex flex-col gap-3" aria-label="Free card">
      {running && <Running label="Deleting…" job={job} />}
      {res && res.refused.length > 0 && (
        <>
          <p role="alert">⚠ Something changed since the plan; nothing was deleted.</p>
          <ul>
            {res.refused.map((r) => (
              <li key={r.card_path}>
                {r.card_path}: {r.why}
              </li>
            ))}
          </ul>
          <div>
            <button type="button" className={btnPrimary} onClick={again_}>
              Make a new plan
            </button>
          </div>
        </>
      )}
      {res && res.refused.length === 0 && (
        <>
          <p role="status">
            {res.cancelled ? "Stopped. " : ""}✓ Freed {bytes(res.bytes)}: {plural(res.deleted.length, "file")} deleted.
          </p>
          {res.errors.length > 0 && (
            <Alert text={`${res.errors.length} could not be deleted: ${res.errors.map((e) => `${e.card_path} (${e.why})`).join(", ")}`} />
          )}
          <div>
            <button type="button" className={btnPrimary} onClick={again_}>
              Done
            </button>
          </div>
        </>
      )}
      {job.run.at === "error" && (
        <>
          <Alert text={job.run.text} />
          <div>
            <button type="button" className={btnPrimary} onClick={again_}>
              Make a new plan
            </button>
          </div>
        </>
      )}
      {!running && !res && job.run.at !== "error" && (
        <>
          {plan.at === "checking" && <p role="status">Checking…</p>}
          {plan.at === "error" && <Alert text={plan.text} />}
          {ready && (
            <div className="rounded border border-rf-line p-3">
              <p role="status">
                {ready.files.length > 0
                  ? `${plural(ready.files.length, "file")} (${bytes(ready.bytes)}) ${ready.files.length === 1 ? "is" : "are"} backed up and checked on: ${ready.remotes.join(", ")}.`
                  : "No file on the card is backed up and checked yet."}
              </p>
              {ready.skipped.length > 0 && (
                <p>
                  {plural(ready.skipped.length, "file")} {ready.skipped.length === 1 ? "is" : "are"} not and stay on the card (
                  <button type="button" className="underline" aria-expanded={why} onClick={() => setWhy(!why)}>
                    show why
                  </button>
                  ).
                </p>
              )}
              {why && (
                <ul>
                  {ready.skipped.map((s) => (
                    <li key={s.card_path}>
                      {s.card_path}: {s.why}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
          <label className="flex items-center gap-1">
            <input type="checkbox" checked={rejects} onChange={(e) => setRejects(e.target.checked)} />
            Also delete rejects that have no backup
          </label>
          <div className="flex items-center gap-3">
            <button type="button" className={danger} disabled={!ready || ready.files.length === 0} onClick={() => void open()}>
              Free card…
            </button>
            <span className="text-rf-muted">{reason}</span>
          </div>
          <Alert text={error} />
          <p className="text-rf-muted">Nothing here formats the card; only the files in a verified plan are deleted.</p>
        </>
      )}
      {confirm && (
        <Dialog
          title={`Delete ${plural(confirm.files.length, "file")} (${bytes(confirm.bytes)}) from the card?`}
          role="alertdialog"
          initialFocus="[data-cancel]"
          onClose={() => setConfirm(null)}
        >
          <p>They are verified on: {confirm.remotes.join(", ")}. This cannot be undone on the card.</p>
          {confirm.only_copy.length > 0 && (
            <p className="border-l-4 border-rf-danger pl-2">
              ⚠ {confirm.only_copy.join(", ")} will be the only copy. Consider also keeping a second copy.
            </p>
          )}
          <ul className="max-h-48 overflow-auto" aria-label="Files to delete" tabIndex={0}>
            {confirm.files.map((f) => (
              <li key={f.card_path} className="border-b border-rf-line py-0.5">
                {f.card_path}
              </li>
            ))}
          </ul>
          <div className="flex gap-2">
            <button type="button" className={btn} data-cancel onClick={() => setConfirm(null)}>
              Cancel
            </button>
            <span className="flex-1" />
            <button
              type="button"
              className={danger}
              onKeyDown={(e) => e.key === "Enter" && e.preventDefault()} // Enter never deletes: a click or Space does
              onClick={() => void apply(confirm)}
            >
              {`Delete ${plural(confirm.files.length, "file")}`}
            </button>
          </div>
        </Dialog>
      )}
    </section>
  );
}
