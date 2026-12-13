// SPDX-License-Identifier: GPL-3.0-or-later
import { useRef, useState } from "react";
import type { CullReport } from "../../bindings/CullReport";
import type { Flag } from "../../bindings/Flag";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary } from "../../components/ui";
import { errorCode, errorText, useApi } from "../../ipc/client";
import { useAction } from "../../keys";
import { useApp } from "../../state/app";
import { useThumbnail } from "../library/thumb";
import { Alert, plural, rowText, Running, useJob, type StepProps } from "./parts";

interface Suggested {
  id: string;
  /** The photo's library hash. */
  hash: string;
  /** Its working copy: hashed into the library first when it is still pending. */
  path: string;
  reason: string;
}

/** The photos whose tag is not `ok` or `best_of_burst`, with the sentence for people (S10 §2.7.8). */
function suggested(report: CullReport): Suggested[] {
  return report.photos.flatMap((p) => {
    const s = p.suggestion;
    if (typeof s !== "object" || s === null || Array.isArray(s)) return [];
    const { tag, reason } = s;
    if (typeof tag !== "string" || tag === "ok" || tag === "best_of_burst") return [];
    return [{ id: p.id, hash: p.blake3, path: p.path, reason: typeof reason === "string" ? reason : tag }];
  });
}

/** One suggestion: its thumbnail (a neutral box until there is one), the file name and the state as text. */
function CullTile({ s, on, tabStop, onFocus, onClick }: { s: Suggested; on: boolean; tabStop: boolean; onFocus(): void; onClick(): void }) {
  // A just-imported photo may not be in the library yet: no thumbnail, the tile stays text only.
  const { src, ref } = useThumbnail({ Hash: s.hash });
  return (
    <button
      ref={ref}
      type="button"
      role="checkbox"
      aria-checked={on}
      aria-label={`${s.id}: ${s.reason}`}
      tabIndex={tabStop ? 0 : -1}
      className="flex flex-col overflow-hidden rounded-lg border border-rf-line bg-rf-surface text-left text-sm aria-checked:outline-2 aria-checked:outline-rf-accent"
      onFocus={onFocus}
      onClick={onClick}
    >
      <span className="flex aspect-[3/2] w-full items-center justify-center bg-rf-photo-surround">
        {src && <img src={src} alt="" className="max-h-full max-w-full" />}
      </span>
      <span className="flex w-full min-w-0 flex-col gap-0.5 p-2">
        <span className="flex w-full min-w-0 items-center justify-between gap-2">
          <b className="truncate">{s.id}</b>
          <span aria-hidden="true" className="shrink-0">
            {on ? "☑" : "☐"}
          </span>
        </span>
        <span aria-hidden="true" className="text-rf-muted">
          ✦ Suggested reject: {s.reason}
        </span>
      </span>
    </button>
  );
}

const FLAG_TEXT: Record<Flag, string> = { pick: "kept", reject: "rejected", none: "cleared" };

/** S10 §2.7.8 step 2: suggest rejects, untick what to keep, confirm. */
export function Cull({ active, done, goto }: StepProps) {
  const { commands } = useApi();
  const { cardShoots, setSuggestedRejects, ensureHashed } = useApp();
  const job = useJob<CullReport>("cull");
  const [unticked, setUnticked] = useState<ReadonlySet<string>>(new Set());
  const [cur, setCur] = useState(0);
  const [busy, setBusy] = useState(false);
  const [confirmed, setConfirmed] = useState<{ n: number; bad: string[] } | null>(null);
  const [note, setNote] = useState<{ text: string; alert: boolean } | null>(null);
  const [details, setDetails] = useState<string[] | null>(null);
  const grid = useRef<HTMLDivElement>(null);

  const suggest = async () => {
    setUnticked(new Set());
    setConfirmed(null);
    setNote(null);
    setCur(0);
    const rep = await job.start(() => commands.cardCull({ shoot: null, shoots: [...cardShoots] }));
    if (rep && !rep.cancelled && rep.failed.length === 0 && suggested(rep).length === 0) done();
  };

  const { run } = job;
  const report = run.at === "done" ? run.value : null;
  const list = report ? suggested(report) : [];
  const ticked = list.filter((s) => !unticked.has(s.hash));
  const reviewing = list.length > 0 && confirmed === null;

  const toggle = (hash: string) =>
    setUnticked((u) => {
      const next = new Set(u);
      if (!next.delete(hash)) next.add(hash);
      return next;
    });
  const move = (d: number) => {
    const i = Math.min(list.length - 1, Math.max(0, cur + d));
    setCur(i);
    grid.current?.querySelectorAll<HTMLElement>('[role="checkbox"]')[i]?.focus();
  };
  /** By its hash; a photo still pending in the library (just imported) is hashed from its working copy first. */
  const setFlag = async (s: Suggested, f: Flag) => {
    try {
      await commands.librarySetFlag({ hash: s.hash, flag: f });
    } catch (e) {
      if (errorCode(e) !== "E_PHOTO_UNKNOWN") throw e;
      await commands.librarySetFlag({ hash: await ensureHashed(s.path), flag: f });
    }
  };
  const flag = async (f: Flag) => {
    const s = list[cur];
    if (!s) return;
    if (f === "pick") setUnticked((u) => new Set(u).add(s.hash)); // a kept photo must not be rejected by Confirm
    try {
      await setFlag(s, f);
      setNote({ text: `${s.id}: ${FLAG_TEXT[f]}`, alert: false });
    } catch (e) {
      setNote({ text: errorText(e), alert: true });
    }
  };
  useAction("photo.prev", () => move(-1), active && reviewing);
  useAction("photo.next", () => move(1), active && reviewing);
  useAction("photo.pick", () => void flag("pick"), active && reviewing);
  useAction("photo.reject", () => void flag("reject"), active && reviewing);
  useAction("photo.unflag", () => void flag("none"), active && reviewing);

  const confirm = async () => {
    setBusy(true);
    // One at a time: a pending working copy is hashed into the library first (entry 96).
    const out: PromiseSettledResult<void>[] = [];
    for (const s of ticked) {
      try {
        await setFlag(s, "reject");
        out.push({ status: "fulfilled", value: undefined });
      } catch (reason) {
        out.push({ status: "rejected", reason });
      }
    }
    const bad = out.flatMap((o, i) => (o.status === "rejected" ? [`${ticked[i]?.id ?? ""}: ${errorText(o.reason)}`] : []));
    setSuggestedRejects(list.map((s) => s.hash));
    setConfirmed({ n: ticked.length - bad.length, bad });
    if (bad.length === 0) done();
    setBusy(false);
  };

  const failed = report?.failed ?? [];
  return (
    <section className="flex flex-col gap-3" aria-label="Cull">
      <div className="flex items-center gap-3">
        <button type="button" className={btnPrimary} disabled={run.at === "running"} onClick={() => void suggest()}>
          Suggest rejects
        </button>
        <span>Finds soft, blurry and eyes-closed shots, and the best of each burst.</span>
      </div>
      {run.at === "running" && <Running label="Looking at photos…" job={job} />}
      {report?.cancelled && <p role="status">Stopped; the photos looked at so far are shown.</p>}
      {failed.length > 0 && (
        <div className="flex items-center gap-3">
          <Alert text={`${plural(failed.length, "photo")} could not be looked at. The rest were.`} />
          <button type="button" className="underline" onClick={() => setDetails(failed.map(rowText))}>
            show details
          </button>
          <button type="button" className={btn} onClick={() => void suggest()}>
            Try again
          </button>
        </div>
      )}
      {report && list.length === 0 && failed.length === 0 && (
        <>
          <p role="status">✓ No photo looks soft or blurry. Every photo is kept.</p>
          <div>
            <button type="button" className={btnPrimary} onClick={() => goto("backup")}>
              Next: Back up →
            </button>
          </div>
        </>
      )}
      {reviewing && (
        <>
          <p role="status">
            <b>{plural(list.length, "suggested reject")}</b> — untick any you want to keep, then Confirm. Nothing is deleted.
          </p>
          <div ref={grid} className="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-2">
            {list.map((s, i) => (
              <CullTile
                key={s.hash}
                s={s}
                on={!unticked.has(s.hash)}
                tabStop={i === cur}
                onFocus={() => setCur(i)}
                onClick={() => toggle(s.hash)}
              />
            ))}
          </div>
          <p className="text-rf-muted">← → move · Space untick/tick · P keep · X reject · U clear</p>
          <p role="status">{note && !note.alert ? note.text : ""}</p>
          <Alert text={note?.alert ? note.text : ""} />
          <div>
            <button type="button" className={btnPrimary} disabled={busy || ticked.length === 0} onClick={() => void confirm()}>
              {`Confirm ${plural(ticked.length, "reject")}`}
            </button>
          </div>
        </>
      )}
      {confirmed && (
        <>
          <p role="status">
            ✓ {plural(confirmed.n, "photo")} marked Rejected. Rejects only hide photos; the &quot;Suggested rejects&quot; list in Library shows this result.
          </p>
          {confirmed.bad.length > 0 && <Alert text={`${plural(confirmed.bad.length, "photo")} could not be marked: ${confirmed.bad.join("; ")}`} />}
          <div>
            <button type="button" className={btnPrimary} onClick={() => goto("backup")}>
              Next: Back up →
            </button>
          </div>
        </>
      )}
      {run.at === "error" && (
        <>
          <Alert text={run.text} />
          <div>
            <button type="button" className={btnPrimary} onClick={() => void suggest()}>
              Try again
            </button>
          </div>
        </>
      )}
      {details && (
        <Dialog title="Photos that could not be looked at" onClose={() => setDetails(null)}>
          <ul>
            {details.map((l, i) => (
              <li key={i}>{l}</li>
            ))}
          </ul>
          <button type="button" className={btn} onClick={() => setDetails(null)}>
            Close
          </button>
        </Dialog>
      )}
    </section>
  );
}
