// SPDX-License-Identifier: GPL-3.0-or-later
// A modal dialog (HANDOVER "dialogs"): focus trapped, Esc cancels, focus returns to the opener.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

let openDialogs = 0;

/** True while any modal dialog is open; the key router (keys.ts) does nothing then (S10-A48). */
export function isModalOpen(): boolean {
  return openDialogs > 0;
}

const TABBABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/**
 * Render it while it is open (`{open && <Dialog …/>}`). `alertdialog` is for confirmations; a destructive one
 * sets `initialFocus` to its Cancel button, e.g. `"[data-cancel]"`. Without it the first tab stop takes focus.
 */
export function Dialog({
  title,
  role = "dialog",
  onClose,
  initialFocus,
  children,
}: {
  title: string;
  role?: "dialog" | "alertdialog";
  /** Esc, or the caller's own Cancel button. */
  onClose(): void;
  /** CSS selector of the element inside to focus first. */
  initialFocus?: string;
  children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [opener] = useState(() => document.activeElement);
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    openDialogs++;
    const el = box.current;
    const tabbable = () => Array.from(el?.querySelectorAll<HTMLElement>(TABBABLE) ?? []);
    const first = (initialFocus ? el?.querySelector<HTMLElement>(initialFocus) : null) ?? tabbable()[0] ?? el;
    first?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        close.current();
      } else if (e.key === "Tab" && el) {
        const stops = tabbable();
        const a = stops[0];
        const z = stops[stops.length - 1];
        if (!a || !z) return void e.preventDefault();
        if (!el.contains(document.activeElement)) {
          e.preventDefault();
          a.focus();
        } else if (e.shiftKey && document.activeElement === a) {
          e.preventDefault();
          z.focus();
        } else if (!e.shiftKey && document.activeElement === z) {
          e.preventDefault();
          a.focus();
        }
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      openDialogs--;
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per open
  }, []);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-rf-bg/80">
      <div
        ref={box}
        role={role}
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        className="flex max-h-[80vh] min-w-80 max-w-xl flex-col gap-2.5 overflow-auto rounded-lg border border-rf-line bg-rf-surface p-4 text-rf-text shadow-lg"
      >
        <h2 id={titleId} className="text-sm font-semibold">
          {title}
        </h2>
        {children}
      </div>
    </div>
  );
}
