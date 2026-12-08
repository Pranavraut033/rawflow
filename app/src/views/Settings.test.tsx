// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { App } from "../App";
import type { Commands } from "../bindings/commands";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";

beforeEach(() => {
  localStorage.clear();
  document.documentElement.className = "";
});
afterEach(cleanup);

function setup(answers: Partial<Commands>, stored: Record<string, unknown> = {}) {
  const events = createEventsMock();
  const state = { stored };
  const mock = createCommandsMock({
    libraryQuery: async () => [],
    libraryFolders: async () => [],
    libraryMigrateV1: async () => {
      setTimeout(
        () =>
          events.emit("job_done", {
            kind: "migrate",
            job: 1,
            result: { kind: "migrate", value: { shoots: 0, photos: 0, skipped: [], unreadable: [] } },
          }),
        0,
      );
      return 1;
    },
    localGet: async () => null,
    localSet: async () => null,
    settingsGet: async () => state.stored as never,
    settingsSet: async () => null,
    appPaths: async () => ({ data_dir: "/data/rawflow", cache_dir: "/cache/rawflow", log_dir: "/log/rawflow" }),
    ...answers,
  });
  const api: Api = { commands: mock.commands, events, pickFolder: async () => null, assetUrl: (p) => p };
  render(
    <ApiContext.Provider value={api}>
      <App />
    </ApiContext.Provider>,
  );
  const named = (name: keyof Commands) => mock.calls.filter((c) => c.name === name);
  return { ...mock, events, state, named };
}

async function openSettings() {
  fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
  return screen.findByRole("heading", { name: "Settings" });
}

const html = () => document.documentElement.classList;

it("S10-A19 choosing Dark calls settings_set for theme, applies at once and updates the localStorage copy", async () => {
  const t = setup({}, { theme: "light" });
  await openSettings();
  await waitFor(() => expect(html().contains("theme-light")).toBe(true));
  expect(screen.getByRole("radio", { name: "Light" })).toBeChecked();
  fireEvent.click(screen.getByRole("radio", { name: "Dark" }));
  await waitFor(() => expect(html().contains("theme-dark")).toBe(true));
  expect(html().contains("theme-light")).toBe(false);
  expect(t.named("settingsSet").at(-1)?.args).toEqual([{ key: "theme", value: "dark" }]);
  expect(localStorage.getItem("rawflow.theme")).toBe("dark");
  expect(screen.getByRole("radio", { name: "Dark" })).toBeChecked();
});

it("S10-A19 a settings_changed for theme updates the localStorage copy", async () => {
  const t = setup({}, { theme: "dark" });
  await openSettings();
  await waitFor(() => expect(localStorage.getItem("rawflow.theme")).toBe("dark"));
  t.state.stored = { theme: "high-contrast" };
  act(() => t.events.emit("settings_changed", { keys: ["theme"] }));
  await waitFor(() => expect(localStorage.getItem("rawflow.theme")).toBe("high-contrast"));
  expect(html().contains("theme-high-contrast")).toBe(true);
  expect(screen.getByRole("radio", { name: "High contrast" })).toBeChecked();
});

it("S10-A19 an invalid value shows E_ARG inline and keeps the old theme", async () => {
  const bad = { code: "E_ARG", message: "theme: not one of system, light, dark, high-contrast.", detail: null } as const;
  setup({ settingsSet: async () => Promise.reject(bad) }, { theme: "light" });
  await openSettings();
  await waitFor(() => expect(localStorage.getItem("rawflow.theme")).toBe("light"));
  fireEvent.click(screen.getByRole("radio", { name: "Dark" }));
  expect(await screen.findByText(`⚠ ${bad.message}`)).toBeInTheDocument();
  expect(html().contains("theme-light")).toBe(true);
  expect(html().contains("theme-dark")).toBe(false);
  expect(localStorage.getItem("rawflow.theme")).toBe("light");
  expect(screen.getByRole("radio", { name: "Light" })).toBeChecked();
});

it("S10 settings: learning mode, paired JPEGs, author name with inline E_ARG, paths", async () => {
  const bad = { code: "E_ARG", message: "author_name: must be 1 to 80 characters.", detail: null } as const;
  const t = setup(
    { settingsSet: async ({ key }) => (key === "author_name" ? Promise.reject(bad) : null) },
    { learning_mode: true, show_paired_jpegs: false, author_name: "Me" },
  );
  await openSettings();
  expect(await screen.findByText("/data/rawflow")).toBeInTheDocument();
  expect(screen.getByText("/cache/rawflow")).toBeInTheDocument();
  expect(screen.getByText("/log/rawflow")).toBeInTheDocument();
  const learning = screen.getByRole("switch", { name: /explains each control/ });
  expect(learning).toBeChecked();
  fireEvent.click(learning);
  await waitFor(() => expect(learning).not.toBeChecked());
  expect(t.named("settingsSet").at(-1)?.args).toEqual([{ key: "learning_mode", value: false }]);
  fireEvent.click(screen.getByRole("switch", { name: /camera JPEGs/ }));
  await waitFor(() => expect(t.named("settingsSet").at(-1)?.args).toEqual([{ key: "show_paired_jpegs", value: true }]));
  const name = screen.getByLabelText("Your name on presets you share");
  fireEvent.change(name, { target: { value: "" } });
  fireEvent.blur(name);
  expect(await screen.findByText(`⚠ ${bad.message}`)).toBeInTheDocument();
  expect(name).toHaveValue("Me");
  // Reset layout runs the panel's step and offers Undo in the app toast
  fireEvent.click(screen.getByRole("button", { name: "Reset layout" }));
  expect(await screen.findByText("The panel is back to its default layout.")).toBeInTheDocument();
  expect(t.named("settingsSet").some((c) => (c.args[0] as { key: string }).key === "panel_layout")).toBe(true);
  expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
});
