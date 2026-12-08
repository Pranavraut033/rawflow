// SPDX-License-Identifier: GPL-3.0-or-later
// The seam between the Edit view (photo, render loop, commits) and the right panel (controls, "?", tips).
// Edit provides it; the panel only reads it, so each side can be built and tested apart.
import { createContext, useContext } from "react";
import type { EditDoc } from "../../bindings/EditDoc";
import type { Histogram } from "../../bindings/Histogram";
import type { Item } from "../../bindings/Item";
import type { Origin } from "../../bindings/Origin";

export interface EditApi {
  /** The active photo; null on the empty state. */
  photo: Item | null;
  /** The photo's hash once known; commands that need one wait for it. */
  hash: string | null;
  /** The preview session, for the explain and pick-white commands. */
  session: number | null;
  /** The document on screen, including an uncommitted drag. */
  doc: EditDoc;
  /** Why edit controls are off (no photo, pending hash, newer or unreadable document); null when they work. */
  disabled: string | null;
  /** Render a document without committing it (slider drag). */
  preview(doc: EditDoc): void;
  /** One commit and one full render (slider release, reset, paste). */
  commit(doc: EditDoc, origin: Origin): void;
  /** Luma/RGB histogram of the document on screen; null until the first one arrives. */
  histogram: Histogram | null;
  /**
   * A control with an uncommitted change (typed value, arrow nudge waiting for quiet) registers its
   * commit here; Edit runs every registered one before Undo, Redo, a photo switch or Auto (S05-A46).
   * Returns the function that unregisters it.
   */
  onFlush(fn: () => void): () => void;
}

export const EditContext = createContext<EditApi | null>(null);

export function useEdit(): EditApi {
  const e = useContext(EditContext);
  if (!e) throw new Error("useEdit outside EditContext");
  return e;
}
