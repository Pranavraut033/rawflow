// SPDX-License-Identifier: GPL-3.0-or-later
// Opening a preview session decodes the whole RAW, so a view keeps at most one open in flight. Opens
// asked for meanwhile wait, and only the latest of them starts: flicking through ten photos decodes the
// first and the last, not all ten. The state lives here, not in a component, because the Edit workspace
// remounts on every photo switch. A session that opens after it was superseded or cancelled is closed.
import type { Commands } from "../bindings/commands";

interface Request {
  commands: Commands;
  path: string;
  onOpen: (session: number) => void;
  onError: (e: unknown) => void;
  dead: boolean;
}

interface Lane {
  running: boolean;
  next: Request | null;
}

const lanes = new Map<string, Lane>();

/**
 * Opens a preview session of `path` on `lane`, latest wins. `onOpen` gets the session, which the caller
 * then owns and closes; `onError` gets a failure. Neither is called once the request is superseded by a
 * later call on the same lane or cancelled with the returned function.
 */
export function openLatest(
  commands: Commands,
  lane: string,
  path: string,
  onOpen: (session: number) => void,
  onError: (e: unknown) => void,
): () => void {
  const req: Request = { commands, path, onOpen, onError, dead: false };
  let l = lanes.get(lane);
  if (!l) lanes.set(lane, (l = { running: false, next: null }));
  const state = l;
  if (state.running) state.next = req;
  else start(state, req);
  return () => {
    req.dead = true;
    if (state.next === req) state.next = null;
  };
}

function start(lane: Lane, req: Request): void {
  lane.running = true;
  const stale = () => req.dead || lane.next !== null;
  req.commands
    .previewOpen({ path: req.path, wb: "as_shot" })
    .then(
      (s) => {
        if (stale()) return void req.commands.previewClose({ session: s }).catch(() => {});
        req.onOpen(s);
      },
      (e) => {
        if (!stale()) req.onError(e);
      },
    )
    .catch(() => {})
    .finally(() => {
      lane.running = false;
      const next = lane.next;
      lane.next = null;
      if (next) start(lane, next);
    });
}
