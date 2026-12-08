// SPDX-License-Identifier: GPL-3.0-or-later
import { useHelpLine } from "../state/help";

/** The one polite live region at the bottom of the window; `fallback` is the view's default line. */
export function HelpLine({ fallback }: { fallback: string }) {
  const line = useHelpLine();
  return (
    <span aria-live="polite" className="text-rf-muted">
      {line ?? fallback}
    </span>
  );
}
