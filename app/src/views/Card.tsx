// SPDX-License-Identifier: GPL-3.0-or-later
import { ArrowLeft } from "lucide-react";
import { useState } from "react";
import { btn } from "../components/ui";
import { useApp } from "../state/app";
import { Backup } from "./card/Backup";
import { Cull } from "./card/Cull";
import { Free } from "./card/Free";
import { Import } from "./card/Import";
import type { StepName } from "./card/parts";

const STEPS: [StepName, string][] = [
  ["import", "Import"],
  ["cull", "Cull"],
  ["backup", "Back up"],
  ["free", "Free card"],
];

/**
 * S10 §2.7.8: the four card steps, in any order. Every step stays mounted (hidden when not shown) so a running
 * job and its result survive a switch between steps.
 */
export function Card() {
  const { back, cardShoot } = useApp();
  const [step, setStep] = useState<StepName>("import");
  const [finished, setFinished] = useState<ReadonlySet<StepName>>(new Set());
  const props = (name: StepName) => ({
    active: step === name,
    done: () => setFinished((f) => new Set(f).add(name)),
    goto: setStep,
  });
  const pane = (name: StepName) => ({ hidden: step !== name, className: "min-h-0 flex-1 overflow-auto px-6 py-4 [&>section]:max-w-3xl" });

  return (
    <div className="flex h-full flex-col bg-rf-bg text-rf-text">
      <div className="flex items-center gap-3 border-b border-rf-line bg-rf-surface px-3 py-1.5">
        <button type="button" className={btn} onClick={back}>
          <ArrowLeft size={14} aria-hidden="true" />
          Back
        </button>
        <h1 className="font-semibold">Card</h1>
        <span className="text-rf-muted">Shoot: {cardShoot ?? "newest shoot"}</span>
        <nav aria-label="Card steps" className="ml-2 flex rounded-md bg-rf-bg p-0.5">
          {STEPS.map(([name, label], i) => (
            <button
              key={name}
              type="button"
              className={`flex items-center gap-1 rounded px-3 py-1 ${step === name ? "bg-rf-surface text-rf-text ring-1 ring-rf-line" : "text-rf-muted hover:text-rf-text"}`}
              aria-current={step === name ? "step" : undefined}
              onClick={() => setStep(name)}
            >
              {finished.has(name) ? "✓ " : ""}
              {i + 1} {label}
            </button>
          ))}
        </nav>
        <span className="ml-auto truncate text-xs text-rf-muted">Steps can be visited in any order; each shows what it still needs.</span>
      </div>
      <div {...pane("import")}>
        <Import {...props("import")} />
      </div>
      <div {...pane("cull")}>
        <Cull {...props("cull")} />
      </div>
      <div {...pane("backup")}>
        <Backup {...props("backup")} />
      </div>
      <div {...pane("free")}>
        <Free {...props("free")} />
      </div>
    </div>
  );
}
