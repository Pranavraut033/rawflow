// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import type { BackupPlan } from "../../bindings/BackupPlan";
import type { BackupReport } from "../../bindings/BackupReport";
import type { CardBackupReq } from "../../bindings/CardBackupReq";
import { btn, btnPrimary } from "../../components/ui";
import { errorText, useApi } from "../../ipc/client";
import { useApp } from "../../state/app";
import { Alert, bytes, plural, Running, rowText, useJob, type StepProps } from "./parts";

const input = "h-7 rounded-md border border-rf-line bg-rf-bg px-2 text-rf-text";

type PlanState = { at: "none" } | { at: "checking" } | { at: "ready"; plan: BackupPlan } | { at: "error"; text: string };

/** S10 §2.7.8 step 3: choose where, read the plan, back up. */
export function Backup({ active, done, goto }: StepProps) {
  const { commands, pickFolder } = useApi();
  const { cardShoots } = useApp();
  const job = useJob<BackupReport>("backup");
  const [kind, setKind] = useState<"local" | "remote">("local");
  const [folder, setFolder] = useState<string | null>(null);
  const [remote, setRemote] = useState("");
  const [rejects, setRejects] = useState(false);
  const [videos, setVideos] = useState(false);
  const [plan, setPlan] = useState<PlanState>({ at: "none" });
  const [again, setAgain] = useState(0);

  const value = kind === "local" ? folder : remote.trim();
  const req: CardBackupReq | null = value ? { shoot: null, shoots: [...cardShoots], dest: { kind, value }, rejects, videos } : null;
  const reqJson = JSON.stringify(req);
  const running = job.run.at === "running";

  // The plan is read whenever the choice changes (and when the step is shown or a run ended); it writes nothing.
  useEffect(() => {
    if (!active || running) return;
    if (!reqJson || reqJson === "null") return setPlan({ at: "none" });
    let stale = false;
    setPlan({ at: "checking" });
    commands
      .cardBackupPlan(JSON.parse(reqJson) as CardBackupReq)
      .then((p) => !stale && setPlan({ at: "ready", plan: p }))
      .catch((e) => !stale && setPlan({ at: "error", text: errorText(e) }));
    return () => {
      stale = true;
    };
  }, [commands, active, running, reqJson, again]);

  const choose = async () => {
    const picked = await pickFolder();
    if (picked) {
      setKind("local");
      setFolder(picked);
    }
  };
  const apply = async () => {
    if (!req) return;
    const rep = await job.start(() => commands.cardBackupApply(req));
    if (rep) {
      setAgain((a) => a + 1);
      if (!rep.cancelled && rep.failed.length === 0) done();
    }
  };

  const ready = plan.at === "ready" ? plan.plan : null;
  const n = ready?.selected ?? 0;
  const rep = job.run.at === "done" ? job.run.value : null;
  return (
    <section className="flex flex-col gap-3" aria-label="Back up">
      {running && (
        <>
          <Running label="Copying and checking…" job={job} />
          <p className="text-rf-muted">
            You can go to Edit; the backup keeps running and shows in the top bar. Cancel keeps what is checked; starting again does only the rest.
          </p>
        </>
      )}
      {rep && (
        <>
          <p role="status">
            {rep.cancelled ? "Stopped; starting again does only the rest. " : ""}✓ {plural(rep.verified, "photo")} copied and checked.
            {rep.failed.length > 0 && ` ⚠ ${rep.failed.length} failed:`}
          </p>
          {rep.failed.length > 0 && (
            <>
              <ul>
                {rep.failed.map((f, i) => (
                  <li key={i}>{rowText(f)}</li>
                ))}
              </ul>
              <div>
                <button type="button" className={btnPrimary} onClick={() => void apply()}>
                  Retry failed
                </button>
              </div>
            </>
          )}
          {rep.failed.length === 0 && !rep.cancelled && (
            <div>
              <button type="button" className={btnPrimary} onClick={() => goto("free")}>
                Next: Free card →
              </button>
            </div>
          )}
        </>
      )}
      {job.run.at === "error" && (
        <>
          <Alert text={job.run.text} />
          <div className="flex gap-2">
            <button type="button" className={btnPrimary} onClick={() => void apply()}>
              Try again
            </button>
            <button type="button" className={btn} onClick={job.reset}>
              Choose another destination
            </button>
          </div>
        </>
      )}
      {!running && (
        <>
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-xs font-semibold text-rf-muted">Destination</legend>
            <div className="flex items-center gap-2">
              <label className="flex items-center gap-1">
                <input type="radio" name="backup-dest" checked={kind === "local"} onChange={() => setKind("local")} />
                Folder on a drive
              </label>
              <button type="button" className={btn} onClick={() => void choose()}>
                Choose…
              </button>
              <span className="text-rf-muted">{folder ?? "No folder chosen"}</span>
            </div>
            <div className="flex items-center gap-2">
              <label className="flex items-center gap-1">
                <input type="radio" name="backup-dest" checked={kind === "remote"} onChange={() => setKind("remote")} />
                rclone remote
              </label>
              <input
                aria-label="rclone remote name"
                className={input}
                placeholder="name:"
                value={remote}
                onFocus={() => setKind("remote")}
                onChange={(e) => {
                  setKind("remote");
                  setRemote(e.target.value);
                }}
              />
            </div>
          </fieldset>
          <fieldset className="flex items-center gap-4">
            <legend className="mb-1 text-xs font-semibold text-rf-muted">Include</legend>
            <label className="flex items-center gap-1">
              <input type="checkbox" checked={rejects} onChange={(e) => setRejects(e.target.checked)} />
              Rejects (into &quot;rejects/&quot;)
            </label>
            <label className="flex items-center gap-1">
              <input type="checkbox" checked={videos} onChange={(e) => setVideos(e.target.checked)} />
              Videos (into &quot;videos/&quot;)
            </label>
          </fieldset>
          {plan.at === "checking" && <p role="status">Checking…</p>}
          {plan.at === "error" && <Alert text={plan.text} />}
          {ready && (
            <p role="status" className="rounded border border-rf-line p-3">
              Plan: {plural(n, "photo")}, {bytes(ready.bytes)} to <b>{ready.dest}</b>. {plural(ready.rejects_left_out, "reject")} and{" "}
              {plural(ready.videos_left_out, "video")} left out. {ready.already_verified} already backed up and checked.
            </p>
          )}
          <div>
            <button type="button" className={btnPrimary} disabled={n === 0} onClick={() => void apply()}>
              {`Back up ${plural(n, "photo")}`}
            </button>
          </div>
          <p className="text-rf-muted">
            Signing in to Google Drive or OneDrive and a list of remotes come with Sync (Phase 6); here a remote is one you set up with rclone.
          </p>
        </>
      )}
    </section>
  );
}
