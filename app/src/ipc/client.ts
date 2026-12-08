// SPDX-License-Identifier: GPL-3.0-or-later
// What the views talk to: the typed commands, the core's events and the two Tauri helpers that do not
// work in jsdom. Components read it from context so tests can inject mocks (src/ipc/mock.ts).
import type { UnlistenFn } from "@tauri-apps/api/event";
import { convertFileSrc } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { createContext, useContext } from "react";
import {
  commands,
  onJobDone,
  onJobFailed,
  onJobProgress,
  onLibraryChanged,
  onPhotoHashed,
  onPreviewNotice,
  onSettingsChanged,
  onMenu,
  type Commands,
  type EventMap,
} from "../bindings/commands";

/** The shape of `createEventsMock()`: `on` returns the function that stops listening. */
export interface Events {
  on<K extends keyof EventMap>(name: K, handler: (payload: EventMap[K]) => void): () => void;
}

export interface Api {
  commands: Commands;
  events: Events;
  /** Folder chooser; null when the user cancels. */
  pickFolder(): Promise<string | null>;
  /** URL the webview can load for a file path (thumbnails). */
  assetUrl(path: string): string;
}

const subscribe: { [K in keyof EventMap]: (h: (p: EventMap[K]) => void) => Promise<UnlistenFn> } = {
  job_progress: onJobProgress,
  job_done: onJobDone,
  job_failed: onJobFailed,
  library_changed: onLibraryChanged,
  photo_hashed: onPhotoHashed,
  preview_notice: onPreviewNotice,
  settings_changed: onSettingsChanged,
  menu: onMenu,
};

const events: Events = {
  on(name, handler) {
    let off: UnlistenFn | null = null;
    let stopped = false;
    // The real `listen` is async; stopping before it answers must still unlisten.
    subscribe[name](handler)
      .then((u) => (stopped ? u() : (off = u)))
      .catch(() => {});
    return () => {
      stopped = true;
      off?.();
    };
  },
};

export const defaultApi: Api = {
  commands,
  events,
  async pickFolder() {
    const r = await open({ directory: true });
    return typeof r === "string" ? r : null;
  },
  assetUrl: convertFileSrc,
};

export const ApiContext = createContext<Api>(defaultApi);
export const useApi = () => useContext(ApiContext);

/** `IpcError` arrives as a plain object, not an `Error`. */
export function errorCode(e: unknown): string | null {
  return typeof e === "object" && e !== null && "code" in e && typeof e.code === "string" ? e.code : null;
}

/** The sentence to show (S09 §3.4); an empty `message` falls back to the code. */
export function errorText(e: unknown): string {
  if (typeof e === "object" && e !== null && "message" in e && typeof e.message === "string" && e.message) {
    return e.message;
  }
  return errorCode(e) ?? "Something went wrong. Please try again.";
}
