// SPDX-License-Identifier: GPL-3.0-or-later
import { ArrowLeft, ArrowRight, Check } from "lucide-react";
import { btn, btnPrimary, chipBtn } from "../components/ui";
import { useApp } from "../state/app";
import { Backup } from "./card/Backup";
import { Cull } from "./card/Cull";
import { Free } from "./card/Free";
import { Import } from "./card/Import";
import { STEPS, type StepName } from "./card/parts";

/** The first unfinished step after `step`, or null when every later one is done. */
export function nextStep(step: StepName, finished: ReadonlySet<StepName>): [StepName, string] | null {
  const at = STEPS.findIndex(([n]) => n === step);
  return STEPS.slice(at + 1).find(([n]) => !finished.has(n)) ?? null;
}

const NONE: ReadonlySet<StepName> = new Set();

/**
 * S10 §2.7.8: the four card steps, in any order. Every step stays mounted (hidden when not shown) so a running
 * job and its result survive a switch between steps; App keeps this screen mounted too once it was opened, and the
 * step and the finished steps live in the app state, so leaving Card loses nothing.
 */
export function Card() {
  const { back, cardShoots, view, cardRun, setCardStep, finishCardStep } = useApp();
  const step = cardRun?.step ?? "import";
  const finished = cardRun?.finished ?? NONE;
  const next = nextStep(step, finished);
  // S13 §3.7: the import's trips; before an import the steps act on the newest one.
  const trips = `Trips: ${cardShoots.length === 0 ? "newest trip" : cardShoots.join(", ")}`;
  // Keys reach a step only while Card is on screen: hidden behind Library it must not take Library's keys.
  const props = (name: StepName) => ({
    active: view === "card" && step === name,
    done: () => finishCardStep(name),
    goto: setCardStep,
  });
  const pane = (name: StepName) => ({ hidden: step !== name, className: "min-h-0 flex-1 overflow-auto px-6 py-4 [&>section]:max-w-3xl" });

  return (
    <div className="flex h-full flex-col bg-rf-bg text-rf-text">
      <div className="flex items-center gap-3 border-b border-rf-line bg-rf-surface px-3 py-1.5">
        <button type="button" className={btn} onClick={back}>
          <ArrowLeft size={14} aria-hidden="true" />
          Back
        </button>
        <h1 className="shrink-0 font-semibold">Card</h1>
        <span className="min-w-0 max-w-[40ch] shrink truncate whitespace-nowrap text-rf-muted" title={trips}>
          {trips}
        </span>
        <nav aria-label="Card steps" className="ml-2 flex min-w-0 items-center gap-1.5 overflow-x-auto">
          {STEPS.map(([name, label], i) => (
            <button
              key={name}
              type="button"
              // The current step looks pressed: chipBtn fills aria-pressed, so the same fill is given to aria-current.
              className={`${chipBtn} aria-[current=step]:border-rf-accent aria-[current=step]:bg-rf-accent aria-[current=step]:text-rf-on-accent`}
              aria-current={step === name ? "step" : undefined}
              onClick={() => setCardStep(name)}
            >
              {finished.has(name) && <Check size={12} aria-hidden="true" />}
              {i + 1} {label}
              {finished.has(name) && <span className="sr-only">, finished</span>}
            </button>
          ))}
        </nav>
        {next && (
          <button type="button" className={`${btnPrimary} ml-auto shrink-0 whitespace-nowrap`} onClick={() => setCardStep(next[0])}>
            Next: {next[1]}
            <ArrowRight size={14} aria-hidden="true" />
          </button>
        )}
      </div>
      <div {...pane("import")}>
        <Import {...props("import")} />
      </div>
      <div {...pane("cull")}>
        {/* Keyed by import: a new card starts these steps from scratch, not from the last card's results. */}
        <Cull key={cardRun?.gen ?? 0} {...props("cull")} />
      </div>
      <div {...pane("backup")}>
        <Backup key={cardRun?.gen ?? 0} {...props("backup")} />
      </div>
      <div {...pane("free")}>
        <Free key={cardRun?.gen ?? 0} {...props("free")} />
      </div>
    </div>
  );
}
