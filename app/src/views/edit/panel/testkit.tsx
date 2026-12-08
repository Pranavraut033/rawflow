// SPDX-License-Identifier: GPL-3.0-or-later
// Test helpers for the panel: a fake Edit seam, a stateful settings store behind the mocked commands, and frames.
import { act, render, screen, type RenderResult } from "@testing-library/react";
import { useEffect, useState, type ReactNode } from "react";
import type { Commands } from "../../../bindings/commands";
import type { EditDoc } from "../../../bindings/EditDoc";
import type { Item } from "../../../bindings/Item";
import type { Origin } from "../../../bindings/Origin";
import type { PreviewExplainReq } from "../../../bindings/PreviewExplainReq";
import { HelpLine } from "../../../components/HelpLine";
import { ApiContext, type Api } from "../../../ipc/client";
import { createCommandsMock, createEventsMock } from "../../../ipc/mock";
import { AppProvider, useApp } from "../../../state/app";
import { HelpProvider } from "../../../state/help";
import { EditContext, type EditApi } from "../context";
import { Panel } from "./Panel";
import { resetPanelRun } from "./run";

export const photo = (name: string): Item => ({
  key: { Hash: `hash-${name}` },
  path: `/p/${name}`,
  name,
  kind: "raw",
  captured_at: null,
  rating: 0,
  flag: "none",
  edited: false,
  export_state: "left",
  offline: false,
});

/** What the core would have stored: synced settings and this device's local settings. */
export interface Store {
  settings: Record<string, unknown>;
  local: Record<string, unknown>;
}

export const makeStore = (settings: Record<string, unknown> = {}, local: Record<string, unknown> = {}): Store => ({ settings, local });

/** The Edit side the panel talks to; everything it is asked to do is recorded. */
export interface Fake {
  previews: EditDoc[];
  commits: { doc: EditDoc; origin: Origin }[];
  flushes: Set<() => void>;
  /** Changes what Edit offers (photo, histogram, doc, disabled, session); call inside `act`. */
  set(p: Partial<EditApi>): void;
}

function FakeEdit({ fake, doc, children }: { fake: Fake; doc: EditDoc; children: ReactNode }) {
  const [over, setOver] = useState<Partial<EditApi>>({});
  const [current, setCurrent] = useState(doc);
  fake.set = (p) => {
    if (p.doc) setCurrent(p.doc);
    setOver((o) => ({ ...o, ...p }));
  };
  const api: EditApi = {
    photo: photo("a.arw"),
    hash: "hash-a.arw",
    session: 1,
    disabled: null,
    histogram: null,
    ...over,
    doc: current,
    preview: (d) => {
      fake.previews.push(d);
      setCurrent(d);
    },
    commit: (d, origin) => {
      fake.commits.push({ doc: d, origin });
      setCurrent(d);
    },
    onFlush: (fn) => {
      fake.flushes.add(fn);
      return () => void fake.flushes.delete(fn);
    },
  };
  return <EditContext.Provider value={api}>{children}</EditContext.Provider>;
}

/** Library has to be open for the settings to be read; the panel mounts after that. */
function Boot({ children }: { children: ReactNode }) {
  const { openLibrary, view } = useApp();
  useEffect(() => {
    void openLibrary();
  }, [openLibrary]);
  return view === "library" ? <>{children}</> : null;
}

export interface Mounted extends RenderResult {
  fake: Fake;
  store: Store;
  calls: ReturnType<typeof createCommandsMock>["calls"];
  events: ReturnType<typeof createEventsMock>;
  /** Calls of one wrapper, by name. */
  named(name: keyof Commands): { name: keyof Commands; args: unknown[] }[];
  /** The text of the help line. */
  line(): string;
}

export interface MountOptions {
  store?: Store;
  doc?: EditDoc;
  answers?: Partial<Commands>;
  /** Mount as a new app start: the run state is forgotten. Default true. */
  restart?: boolean;
}

/** Mounts the panel under the app providers and waits until its start-of-run work is on screen. */
export async function mountPanel(o: MountOptions = {}): Promise<Mounted> {
  if (o.restart !== false) resetPanelRun();
  const store = o.store ?? makeStore();
  const mock = createCommandsMock({
    libraryQuery: async () => [],
    libraryFolders: async () => [],
    localGet: async ({ key }) => (store.local[key] ?? null) as never,
    localSet: async ({ key, value }) => {
      store.local[key] = value;
      return null;
    },
    settingsGet: async () => ({ ...store.settings }) as never,
    settingsSet: async ({ key, value }) => {
      store.settings[key] = value;
      return null;
    },
    ...o.answers,
  });
  const events = createEventsMock();
  const api: Api = { commands: mock.commands, events, pickFolder: async () => null, assetUrl: (p) => p };
  const fake: Fake = { previews: [], commits: [], flushes: new Set(), set: () => {} };
  const r = render(
    <ApiContext.Provider value={api}>
      <AppProvider>
        <HelpProvider>
          <Boot>
            <FakeEdit fake={fake} doc={o.doc ?? { v: 2 }}>
              <Panel />
              <HelpLine fallback="" />
            </FakeEdit>
          </Boot>
        </HelpProvider>
      </AppProvider>
    </ApiContext.Provider>,
  );
  await screen.findByRole("region", { name: "Light" });
  await act(async () => {}); // let the start's writes settle
  return {
    ...r,
    fake,
    store,
    calls: mock.calls,
    events,
    named: (name) => mock.calls.filter((c) => c.name === name),
    line: () => document.querySelector("[aria-live=polite]")?.textContent ?? "",
  };
}

/** A preview frame of S09 §3.6 (kind `explain`), one colour all over. */
export function frameBytes(session: number, requestId: number, w: number, h: number, rgb: [number, number, number]): ArrayBuffer {
  const buf = new ArrayBuffer(32 + w * h * 4);
  const v = new DataView(buf);
  v.setBigUint64(0, BigInt(requestId), true);
  v.setBigUint64(8, BigInt(session), true);
  v.setUint32(16, w, true);
  v.setUint32(20, h, true);
  v.setUint8(24, 2);
  v.setUint8(25, 1);
  const px = new Uint8Array(buf, 32);
  for (let i = 0; i < w * h; i++) px.set([rgb[0], rgb[1], rgb[2], 255], i * 4);
  return buf;
}

/** An explain answer: a frame of the size asked for, coloured by what `colour` makes of the document. */
export function explainAnswer(colour: (doc: EditDoc) => [number, number, number]) {
  return async (req: PreviewExplainReq): Promise<ArrayBuffer> => {
    const size = "fit" in req.view ? req.view.fit : req.view.crop1to1;
    return frameBytes(req.session, req.request_id, size.w, size.h, colour(JSON.parse(req.doc_json) as EditDoc));
  };
}

export const explainDocs = (m: Mounted): EditDoc[] => m.named("previewExplain").map((c) => JSON.parse((c.args[0] as PreviewExplainReq).doc_json) as EditDoc);
export const explainViews = (m: Mounted) => m.named("previewExplain").map((c) => (c.args[0] as PreviewExplainReq).view);
