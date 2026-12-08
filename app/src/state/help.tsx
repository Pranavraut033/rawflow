// SPDX-License-Identifier: GPL-3.0-or-later
// The help line model (S12 §2.1 item 2). Priority: error > Auto reason > hovered control text > tip.
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useApp } from "./app";

/** How long an error or the Auto reason holds the line. */
export const HELP_HOLD_MS = 8000;

export interface Help {
  /** An error text; always shown, replaces everything else. Leaves after 8 s or on `clear()`. */
  error(text: string): void;
  /** The Auto reason; always shown for 8 s or until the next `hover` of a control. */
  auto(reason: string): void;
  /** The control under the pointer or focus, with its sentence; `hover(null, "")` when it leaves. Ignored in learning mode off. */
  hover(controlId: string | null, text: string): void;
  /** The pending tip; null withdraws it. Ignored in learning mode off. */
  tip(node: ReactNode | null): void;
  /** Drops the error, the Auto reason, the hover and the tip. */
  clear(): void;
}

interface Model {
  api: Help;
  line: ReactNode | null;
}

const Ctx = createContext<Model | null>(null);

export function HelpProvider({ children }: { children: ReactNode }) {
  const { settings } = useApp();
  const learning = settings.learning_mode !== false;
  const learningRef = useRef(learning);
  const [error, setError] = useState<string | null>(null);
  const [reason, setReason] = useState<string | null>(null);
  const [hovered, setHovered] = useState<string | null>(null);
  const [pending, setPending] = useState<ReactNode | null>(null);
  const timers = useRef<{ error?: ReturnType<typeof setTimeout>; reason?: ReturnType<typeof setTimeout> }>({});

  useEffect(() => {
    learningRef.current = learning;
  }, [learning]);
  useEffect(
    () => () => {
      clearTimeout(timers.current.error);
      clearTimeout(timers.current.reason);
    },
    [],
  );

  const api = useMemo<Help>(() => {
    const hold = (which: "error" | "reason", set: (v: string | null) => void, text: string) => {
      clearTimeout(timers.current[which]);
      set(text);
      timers.current[which] = setTimeout(() => set(null), HELP_HOLD_MS);
    };
    return {
      error: (text) => hold("error", setError, text),
      auto: (text) => hold("reason", setReason, text),
      hover: (id, text) => {
        if (!learningRef.current) return;
        if (id === null) return setHovered(null);
        clearTimeout(timers.current.reason);
        setReason(null);
        setHovered(text);
      },
      tip: (node) => {
        if (learningRef.current) setPending(node);
      },
      clear: () => {
        clearTimeout(timers.current.error);
        clearTimeout(timers.current.reason);
        setError(null);
        setReason(null);
        setHovered(null);
        setPending(null);
      },
    };
  }, []);

  const line = error ?? reason ?? (learning ? (hovered ?? pending) : null);
  const model = useMemo(() => ({ api, line }), [api, line]);
  return <Ctx.Provider value={model}>{children}</Ctx.Provider>;
}

function useModel(): Model {
  const m = useContext(Ctx);
  if (!m) throw new Error("useHelp outside HelpProvider");
  return m;
}

export const useHelp = (): Help => useModel().api;

/** What the help line says now, or null when nothing is pending (the view's default line then shows). */
export const useHelpLine = (): ReactNode | null => useModel().line;
