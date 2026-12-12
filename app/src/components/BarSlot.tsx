// SPDX-License-Identifier: GPL-3.0-or-later
// The one top bar: a view puts its own tools (Edit's undo, redo, before/after) into the shell's header.
import { createContext, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";

export const BarSlot = createContext<HTMLElement | null>(null);

/** Renders into the header slot; inline (its own slim bar) when the view is shown without the shell. */
export function InBar({ children }: { children: ReactNode }) {
  const el = useContext(BarSlot);
  return el ? createPortal(children, el) : <div className="flex h-9 items-center gap-1 border-b border-rf-line bg-rf-surface px-2">{children}</div>;
}
