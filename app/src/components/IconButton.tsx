// SPDX-License-Identifier: GPL-3.0-or-later
// An icon-only button: the label is its accessible name and its tooltip, with the shortcut from keys.json.
import type { LucideIcon } from "lucide-react";
import type { ButtonHTMLAttributes } from "react";
import { KEY_ROWS } from "../keys";
import { iconBtn } from "./ui";

const GLYPH: Record<string, string> = { Cmd: "⌘", Shift: "⇧", Alt: "⌥", Plus: "+", ArrowLeft: "←", ArrowRight: "→" };

/** "Shift+Cmd+Z" as "⇧⌘Z". */
export function shortcutOf(action: string): string | undefined {
  const k = KEY_ROWS.find((r) => r.action === action)?.keys[0];
  return k?.split("+").map((p) => GLYPH[p] ?? p).join("");
}

export function IconButton({
  icon: Icon,
  label,
  action,
  className = "",
  ...rest
}: { icon: LucideIcon; label: string; /** keys.json action whose shortcut the tooltip names. */ action?: string } & ButtonHTMLAttributes<HTMLButtonElement>) {
  const key = action ? shortcutOf(action) : undefined;
  return (
    <button type="button" aria-label={label} title={key ? `${label}  ${key}` : label} className={`${iconBtn} ${className}`} {...rest}>
      <Icon size={16} strokeWidth={1.75} aria-hidden="true" />
    </button>
  );
}
