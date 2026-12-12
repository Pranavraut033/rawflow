// SPDX-License-Identifier: GPL-3.0-or-later
import { X } from "lucide-react";
import type { JobProgress } from "../bindings/JobProgress";
import { IconButton } from "./IconButton";

/** "Reading folder… 3 of 10" with a slim progress bar and Cancel (HANDOVER: never a bare percentage). */
export function Progress({ label, progress, onCancel }: { label: string; progress: JobProgress; onCancel(): void }) {
  // ponytail: no failed count: JobProgress does not carry one; the end report names unreadable files.
  const text = `${progress.done} of ${progress.total}`;
  const pct = progress.total > 0 ? Math.round((progress.done / progress.total) * 100) : 0;
  return (
    <div className="flex items-center gap-2 text-xs text-rf-muted">
      <span className="whitespace-nowrap">
        {label} {text}
      </span>
      <div
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={progress.total}
        aria-valuenow={progress.done}
        aria-valuetext={text}
        className="h-[3px] w-20 overflow-hidden rounded-sm bg-rf-line"
      >
        <div className="h-full bg-rf-info" style={{ width: `${pct}%` }} />
      </div>
      <IconButton icon={X} label="Cancel" onClick={onCancel} />
    </div>
  );
}
