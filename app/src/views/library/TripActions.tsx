// SPDX-License-Identifier: GPL-3.0-or-later
// Library rail, a folder that is a trip (S13 §3.7 item 3): the ⋯ menu, the inline rename and the Merge into… dialog.
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import type { MergePlan } from "../../bindings/MergePlan";
import type { MergeReport } from "../../bindings/MergeReport";
import type { Trip } from "../../bindings/Trip";
import { Dialog } from "../../components/Dialog";
import { btn, btnPrimary, field, floating, listRow } from "../../components/ui";
import { errorCode, errorText, useApi } from "../../ipc/client";
import { useApp } from "../../state/app";
import { bytes, plural } from "../card/parts";

/** The small menu under a trip's ⋯ button: focus starts on its first item, ↑ ↓ move, Esc and Tab away close it. */
export function TripMenu({ trip, onRename, onMerge, onClose }: { trip: Trip; onRename(): void; onMerge(): void; onClose(refocus: boolean): void }) {
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => box.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus(), []);
  // A press anywhere else closes it; the ⋯ button that opened it toggles it itself. Not on blur: WebKit does not focus a
  // clicked button, so blur would close the menu before a click on its item lands.
  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      const t = e.target;
      if (!(t instanceof Element) || box.current?.contains(t) || t.closest('[aria-haspopup="menu"][aria-expanded="true"]')) return;
      close.current(false);
    };
    document.addEventListener("pointerdown", onDown);
    return () => document.removeEventListener("pointerdown", onDown);
  }, []);
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const items = Array.from(box.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape") {
      e.preventDefault(); // the key router's Esc is not for Library here
      onClose(true);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]?.focus();
    }
  };
  return (
    <div
      ref={box}
      role="menu"
      aria-label={`Trip actions for ${trip.name}`}
      className={`${floating} absolute top-full right-0 z-20 flex min-w-36 flex-col p-1`}
      onKeyDown={onKeyDown}
      onBlur={(e) => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) onClose(false); // Tab moved focus out
      }}
    >
      <button type="button" role="menuitem" tabIndex={-1} className={listRow} onClick={onRename}>
        Rename…
      </button>
      <button type="button" role="menuitem" tabIndex={-1} className={listRow} onClick={onMerge}>
        Merge into…
      </button>
    </div>
  );
}

/** The trip's name as a text field: Enter saves, Esc cancels; an unchanged or empty name is a cancel. */
export function RenameTrip({ trip, onDone }: { trip: Trip; onDone(renamed: Trip | null): void }) {
  const { commands } = useApi();
  const [text, setText] = useState(trip.name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const errorId = useId();
  const save = async () => {
    const to = text.trim();
    if (to === "" || to === trip.name) return onDone(null);
    setBusy(true);
    setError("");
    try {
      onDone(await commands.libraryTripRename({ from: trip.name, to }));
    } catch (e) {
      setError(errorText(e)); // E_TRIP_EXISTS, a bad name, E_JOB_BUSY: the field stays for another try
      setBusy(false);
    }
  };
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-0.5">
      <input
        autoFocus // opened from the menu to type straight away
        className={`${field} min-w-0`}
        aria-label={`New name for ${trip.name}`}
        aria-describedby={error ? errorId : undefined}
        aria-invalid={error ? true : undefined}
        spellCheck={false}
        value={text}
        readOnly={busy}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            if (!busy) void save();
          } else if (e.key === "Escape") {
            e.preventDefault();
            if (!busy) onDone(null); // a rename in flight ends with its result, not dropped
          }
        }}
      />
      <p id={errorId} role="alert" className="px-1 text-xs text-rf-danger empty:hidden">
        {error}
      </p>
    </div>
  );
}

type PlanState = { at: "none" } | { at: "checking" } | { at: "ready"; plan: MergePlan } | { at: "collision"; names: string[] } | { at: "error"; text: string };

/** E_TRIP_COLLISION's `detail.names`, as strings. */
function collisionNames(e: unknown): string[] {
  const detail = typeof e === "object" && e !== null && "detail" in e ? e.detail : null;
  const names = typeof detail === "object" && detail !== null && "names" in detail ? detail.names : null;
  return Array.isArray(names) ? names.filter((n): n is string => typeof n === "string") : [];
}

/** Merge into…: choose the trip, read the plan, merge. A shared file name refuses the merge; nothing is overwritten. */
export function MergeTrip({ from, trips, onClose, onMerged }: { from: Trip; trips: Trip[]; onClose(): void; onMerged(r: MergeReport): void }) {
  const { commands } = useApi();
  const { watch } = useApp();
  const others = trips.filter((t) => t.name !== from.name);
  const [into, setInto] = useState(others[0]?.name ?? "");
  const [plan, setPlan] = useState<PlanState>({ at: "none" });
  const [busy, setBusy] = useState(false);
  // The trips were read again (one renamed, merged or removed) and the chosen one is gone: choose the first again.
  const first = others[0]?.name ?? "";
  if (!busy && into !== first && !others.some((t) => t.name === into)) setInto(first);
  const [failure, setFailure] = useState("");
  const selectId = useId();

  useEffect(() => {
    if (!into) return setPlan({ at: "none" });
    let stale = false;
    setPlan({ at: "checking" });
    commands
      .libraryTripMergePlan({ from: from.name, into })
      .then((p) => !stale && setPlan({ at: "ready", plan: p }))
      .catch((e) => {
        if (stale) return;
        setPlan(errorCode(e) === "E_TRIP_COLLISION" ? { at: "collision", names: collisionNames(e) } : { at: "error", text: errorText(e) });
      });
    return () => {
      stale = true;
    };
  }, [commands, from.name, into]);

  // Not cancellable: once it runs the dialog waits for its end.
  const merge = async () => {
    setBusy(true);
    setFailure("");
    try {
      const job = await commands.libraryTripMergeApply({ from: from.name, into });
      const done = await watch.wait(job);
      if (done.result.kind !== "trip_merge") throw new Error("unexpected job result");
      onMerged(done.result.value);
    } catch (e) {
      setFailure(errorText(e));
      setBusy(false);
    }
  };

  const ready = plan.at === "ready" ? plan.plan : null;
  return (
    <Dialog title={`Merge ${from.name} into another trip`} onClose={() => !busy && onClose()}>
      {others.length === 0 ? (
        <p>There is no other trip to merge into.</p>
      ) : (
        <div className="flex items-center gap-2">
          <label htmlFor={selectId}>Into</label>
          <select id={selectId} className={`${field} min-w-0 flex-1`} value={into} disabled={busy} onChange={(e) => setInto(e.target.value)}>
            {others.map((t) => (
              <option key={t.name} value={t.name}>
                {t.name}
              </option>
            ))}
          </select>
        </div>
      )}
      {plan.at === "checking" && <p role="status">Checking…</p>}
      {ready && (
        <p role="status">
          {plural(ready.photos, "photo")} ({plural(ready.files.length, "file")}, {bytes(ready.bytes)}) move from <b>{ready.from}</b> into <b>{ready.into}</b>.
          {ready.resume && " An earlier merge stopped part-way; this finishes it."}
        </p>
      )}
      {plan.at === "collision" && (
        <p role="alert" className="border-l-4 border-rf-danger pl-2">
          ⚠ Both trips have files named {plan.names.join(", ")}. Rename or move them first; nothing was changed.
        </p>
      )}
      {plan.at === "error" && (
        <p role="alert" className="text-rf-danger">
          ⚠ {plan.text}
        </p>
      )}
      <p className="text-rf-muted">Edits, ratings and flags go with them. Nothing is overwritten.</p>
      {busy && <p role="status">Merging…</p>}
      <p role="alert" className="text-rf-danger empty:hidden">
        {failure ? `⚠ ${failure}` : ""}
      </p>
      <div className="flex gap-2">
        <button type="button" className={btn} disabled={busy} onClick={onClose}>
          Cancel
        </button>
        <span className="flex-1" />
        <button type="button" className={btnPrimary} disabled={!ready || busy} onClick={() => void merge()}>
          Merge
        </button>
      </div>
    </Dialog>
  );
}
