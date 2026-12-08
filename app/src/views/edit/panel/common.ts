// SPDX-License-Identifier: GPL-3.0-or-later
// Hooks every panel control shares: the commands and settings (Deps), and "commit a change made with control X".
import { useCallback, useEffect, useMemo, useRef } from "react";
import type { EditDoc } from "../../../bindings/EditDoc";
import { errorText, useApi } from "../../../ipc/client";
import { useApp } from "../../../state/app";
import { useHelp } from "../../../state/help";
import { useEdit, type EditApi } from "../context";
import { recordUsage, type Deps } from "./run";

export function useDeps(): Deps {
  const { commands } = useApi();
  const { setSetting } = useApp();
  const help = useHelp();
  return useMemo(() => ({ commands, setSetting, fail: (e: unknown) => help.error(errorText(e)) }), [commands, setSetting, help]);
}

/** The latest `EditApi` without re-subscribing: handlers that outlive a render (timers, flushes) read it here. */
export function useLatestEdit(): { current: EditApi } {
  const edit = useEdit();
  const ref = useRef(edit);
  useEffect(() => {
    ref.current = edit;
  });
  return ref;
}

/** Commit `doc` as an `edit` made with control `usageId`, and count that control's use (S10 §2.4). */
export function useCommitFrom(): (usageId: string, doc: EditDoc) => void {
  const edit = useLatestEdit();
  const deps = useDeps();
  const depsRef = useRef(deps);
  useEffect(() => {
    depsRef.current = deps;
  });
  return useCallback(
    (usageId, doc) => {
      edit.current.commit(doc, "edit");
      recordUsage(depsRef.current, usageId);
    },
    [edit],
  );
}
