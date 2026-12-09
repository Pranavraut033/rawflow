// SPDX-License-Identifier: GPL-3.0-or-later
import { useState } from "react";
import { btn, btnPrimary } from "../components/ui";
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
  const pane = (name: StepName) => ({ hidden: step !== name, className: "min-h-0 flex-1 overflow-auto p-4" });

  return (
    <div className="flex h-full flex-col bg-rf-bg text-rf-text">
      <div className="flex items-center gap-4 border-b border-rf-line px-4 py-2">
        <button type="button" className={btn} onClick={back}>
          ← Back
        </button>
        <h1 className="font-bold">Card</h1>
        <span>Shoot: {cardShoot ?? "newest shoot"}</span>
      </div>
      <nav aria-label="Card steps" className="flex items-center gap-2 border-b border-rf-line px-4 py-2">
        {STEPS.map(([name, label], i) => (
          <button
            key={name}
            type="button"
            className={step === name ? btnPrimary : btn}
            aria-current={step === name ? "step" : undefined}
            onClick={() => setStep(name)}
          >
            {finished.has(name) ? "✓ " : ""}
            {i + 1} {label}
          </button>
        ))}
        <span className="ml-auto text-rf-muted">Steps can be visited in any order; each shows what it still needs.</span>
      </nav>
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
