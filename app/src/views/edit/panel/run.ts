// SPDX-License-Identifier: GPL-3.0-or-later
// What the panel keeps for one app run (S10 §2.4: start-of-run promotion, counts, "More" open state; S12 §2.1: tip caps).
// Module-level on purpose: the panel is mounted and unmounted with the Edit view, the run is not.
import type { Commands } from "../../../bindings/commands";
import type { IpcError } from "../../../bindings/IpcError";
import type { JsonValue } from "../../../bindings/serde_json/JsonValue";
import type { GroupId } from "../../../controls";
import { parseLayout, promote, promotionText, resetLayout, showEverything, toPromote, undoPromotion, type PanelLayout } from "./layout";

export type Counts = Record<string, number>;

/** What Undo on a notice puts back. A promotion is undone by id; the others restore what was there. */
export type Undo =
  | { kind: "promotion"; ids: string[] }
  | { kind: "restore"; stored: PanelLayout; shown: PanelLayout; counts: Counts; gen: number };

export interface PanelNotice {
  text: string;
  undo: Undo;
}

/** What the panel needs from the app shell and the commands. */
export interface Deps {
  commands: Commands;
  setSetting(key: string, value: JsonValue): Promise<IpcError | null>;
  /** Shown in the help line. */
  fail(e: unknown): void;
}

interface Run {
  start: Promise<{ layout: PanelLayout; notice: PanelNotice | null }> | null;
  /** The layout on screen: the start-up copy plus this run's promotion and hand changes. */
  layout: PanelLayout | null;
  /** The start's promotion notice until the panel takes it. */
  notice: PanelNotice | null;
  counts: Counts;
  gen: number;
  /** Controls whose count has gone up in this run (it goes up at most once). */
  recorded: Set<string>;
  more: Partial<Record<GroupId, boolean>>;
  /** Tips that have been visible for 1 s. */
  tipsCounted: number;
  /** Photos whose tip has been evaluated. */
  tipPhotos: Set<string>;
  dismissed: string[];
  /** Writes to settings, one after the other. */
  chain: Promise<unknown>;
}

const fresh = (): Run => ({
  start: null,
  layout: null,
  notice: null,
  counts: {},
  gen: 0,
  recorded: new Set(),
  more: {},
  tipsCounted: 0,
  tipPhotos: new Set(),
  dismissed: [],
  chain: Promise.resolve(),
});

export let run: Run = fresh();

/** Forgets the run: the next Edit open is a start. For tests. */
export function resetPanelRun(): void {
  run = fresh();
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

function parseCounts(v: unknown): Counts {
  const out: Counts = {};
  if (isRecord(v)) for (const [k, n] of Object.entries(v)) if (typeof n === "number" && Number.isInteger(n) && n >= 0) out[k] = n;
  return out;
}

const local = (d: Deps, key: string) => d.commands.localGet({ key }).catch(() => null);

async function saveLocal(d: Deps, key: string, value: JsonValue): Promise<void> {
  try {
    await d.commands.localSet({ key, value });
  } catch (e) {
    d.fail(e);
  }
}

/**
 * One change to the stored `panel_layout` (S10 §2.4): re-read it, apply the change to the fresh copy, write it.
 * Unknown ids stay because the change never filters. Resolves with the stored layout as it was before.
 */
export function updateStored(d: Deps, change: (l: PanelLayout) => PanelLayout): Promise<PanelLayout> {
  const step = run.chain.then(async () => {
    const st = await d.commands.settingsGet().catch(() => null);
    const before = parseLayout(isRecord(st) ? st.panel_layout : null);
    const err = await d.setSetting("panel_layout", change(before) as unknown as JsonValue);
    if (err) d.fail(err);
    return before;
  });
  run.chain = step.catch(() => undefined);
  return step;
}

/** The start of the run, once (S10 §2.4): zero the counts after a remote reset, promote, tell. */
export function startRun(d: Deps, startCopy: PanelLayout): Promise<{ layout: PanelLayout; notice: PanelNotice | null }> {
  run.start ??= (async () => {
    const [gen, usage, dismissed] = await Promise.all([local(d, "control_usage_gen"), local(d, "control_usage"), local(d, "tips_dismissed")]);
    run.gen = typeof gen === "number" ? gen : 0;
    run.counts = parseCounts(usage);
    run.dismissed = Array.isArray(dismissed) ? dismissed.filter((x): x is string => typeof x === "string") : [];
    if (startCopy.reset_gen !== run.gen) {
      run.counts = {};
      run.gen = startCopy.reset_gen;
      await saveLocal(d, "control_usage", {});
      await saveLocal(d, "control_usage_gen", run.gen);
    }
    const ids = toPromote(startCopy, run.counts);
    let layout = startCopy;
    let notice: PanelNotice | null = null;
    if (ids.length > 0) {
      layout = promote(startCopy, ids);
      await updateStored(d, (l) => promote(l, ids));
      notice = { text: promotionText(ids), undo: { kind: "promotion", ids } };
    }
    run.layout = layout;
    run.notice = notice;
    return { layout, notice };
  })();
  return run.start;
}

/** The start's notice, once: the first time Edit opens in a run (S10-A46). */
export function takeNotice(): PanelNotice | null {
  const n = run.notice;
  run.notice = null;
  return n;
}

/** A control was changed and committed: its count goes up by one, the first time in this run. */
export function recordUsage(d: Deps, id: string): void {
  if (run.recorded.has(id)) return;
  run.recorded.add(id);
  run.counts = { ...run.counts, [id]: (run.counts[id] ?? 0) + 1 };
  void saveLocal(d, "control_usage", run.counts);
}

/** A hand change: shows at once on the displayed layout, and is applied to the fresh stored one. */
export function handChange(d: Deps, change: (l: PanelLayout) => PanelLayout): PanelLayout {
  run.layout = change(run.layout ?? parseLayout(null));
  void updateStored(d, change);
  return run.layout;
}

/** "Show everything" or "Reset layout": the notice that undoes it. */
export async function bulkChange(d: Deps, kind: "show" | "reset"): Promise<{ layout: PanelLayout; notice: PanelNotice }> {
  const shown = run.layout ?? parseLayout(null);
  const counts = run.counts;
  const gen = run.gen;
  const stored = await updateStored(d, kind === "show" ? showEverything : resetLayout);
  if (kind === "show") {
    run.layout = showEverything(shown);
  } else {
    // The same step: the lists, the generation and this device's counts.
    run.layout = { ...resetLayout(shown), reset_gen: stored.reset_gen + 1 };
    run.counts = {};
    run.gen = run.layout.reset_gen;
    await saveLocal(d, "control_usage", {});
    await saveLocal(d, "control_usage_gen", run.gen);
  }
  return {
    layout: run.layout,
    notice: {
      text: kind === "show" ? "Every control is now in the panel." : "The panel is back to its default layout.",
      undo: { kind: "restore", stored, shown, counts, gen },
    },
  };
}

/** Undo on a notice. Returns the layout to show. */
export async function undoNotice(d: Deps, u: Undo): Promise<PanelLayout> {
  if (u.kind === "promotion") return handChange(d, (l) => undoPromotion(l, u.ids));
  const err = await d.setSetting("panel_layout", u.stored as unknown as JsonValue);
  if (err) d.fail(err);
  run.layout = u.shown;
  run.counts = u.counts;
  run.gen = u.gen;
  await saveLocal(d, "control_usage", u.counts);
  await saveLocal(d, "control_usage_gen", u.gen);
  return u.shown;
}
