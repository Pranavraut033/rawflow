// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, expect, it } from "vitest";
import type { Item } from "../../bindings/Item";
import { ApiContext, type Api } from "../../ipc/client";
import { createCommandsMock, createEventsMock } from "../../ipc/mock";
import { Filmstrip, type FilmstripHandle } from "./Filmstrip";

afterEach(cleanup);

const item = (n: number): Item => ({
  key: { Hash: `h${n}` },
  path: `/p/${n}.arw`,
  name: `${n}.arw`,
  kind: "raw",
  captured_at: null,
  rating: 0,
  flag: "none",
  edited: false,
  export_state: "left",
  offline: false,
});

it("S10 §2.6 the filmstrip mounts the photos in view, the prefetch and the active one; focusAt mounts and focuses any photo", async () => {
  const mock = createCommandsMock({ libraryThumbnail: () => new Promise<string>(() => {}) });
  const api: Api = { commands: mock.commands, events: createEventsMock(), pickFolder: async () => null, assetUrl: (p) => p };
  const items = Array.from({ length: 500 }, (_, n) => item(n));
  const ref = createRef<FilmstripHandle>();
  render(
    <ApiContext.Provider value={api}>
      <Filmstrip ref={ref} items={items} activeId="/p/300.arw" selected={new Set(["/p/300.arw"])} onPick={() => {}} />
    </ApiContext.Provider>,
  );
  const options = screen.getAllByRole("option");
  // jsdom has no layout: a 1000 px fallback viewport shows 10 photos, plus 20 prefetched, plus the active one.
  expect(options).toHaveLength(31);
  expect(screen.getByRole("option", { name: "300.arw" })).toHaveAttribute("aria-posinset", "301");
  expect(screen.getByRole("option", { name: "300.arw" })).toHaveAttribute("tabindex", "0");
  expect(screen.queryByRole("option", { name: "200.arw" })).toBeNull();
  act(() => ref.current?.focusAt(200));
  expect(document.activeElement).toBe(screen.getByRole("option", { name: "200.arw" }));
  // Scrolled so the whole tile and the padding after it show at the right edge: 200 × 100 + 96 + 2 × 8 − 1000.
  expect(screen.getByRole("listbox").scrollLeft).toBe(19112);
  expect(screen.getAllByRole("option").length).toBeLessThan(60);
});
