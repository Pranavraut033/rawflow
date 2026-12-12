// SPDX-License-Identifier: GPL-3.0-or-later
import { useHelpLine } from "../state/help";
import { floating } from "./ui";

/**
 * The one polite live region; `fallback` is the view's default line. Text sits in the status bar; a tip (a node
 * with its own buttons) floats as a small card at the top right of the photo instead.
 */
export function HelpLine({ fallback }: { fallback: string }) {
  const line = useHelpLine();
  const tip = line !== null && typeof line !== "string";
  return (
    <span
      aria-live="polite"
      className={tip ? `${floating} fixed top-12 right-[284px] z-20 max-w-72 whitespace-normal p-2.5 text-xs text-rf-muted` : "truncate text-rf-muted"}
    >
      {line ?? fallback}
    </span>
  );
}
