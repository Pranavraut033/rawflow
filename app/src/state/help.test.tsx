// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { HelpLine } from "../components/HelpLine";
import { ApiContext, type Api } from "../ipc/client";
import { createCommandsMock, createEventsMock } from "../ipc/mock";
import { AppProvider, useApp } from "./app";
import { HelpProvider, useHelp, type Help } from "./help";

let help: Help;

function Probe() {
  help = useHelp();
  const { openLibrary } = useApp();
  return (
    <button type="button" onClick={() => void openLibrary()}>
      open
    </button>
  );
}

async function mount(settings: Record<string, unknown>) {
  const mock = createCommandsMock({
    libraryQuery: async () => [],
    libraryFolders: async () => [],
    localGet: async () => null,
    settingsGet: async () => settings as never,
  });
  const api: Api = { commands: mock.commands, events: createEventsMock(), pickFolder: async () => null, assetUrl: (p) => p };
  render(
    <ApiContext.Provider value={api}>
      <AppProvider>
        <HelpProvider>
          <Probe />
          <HelpLine fallback="default line" />
        </HelpProvider>
      </AppProvider>
    </ApiContext.Provider>,
  );
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "open" })));
}

const line = () => document.querySelector("[aria-live=polite]")?.textContent;

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

it("S12-A12 Auto reason, hover, 8 s expiry, pending tip and error priority", async () => {
  await mount({ learning_mode: true });
  expect(line()).toBe("default line");
  act(() => help.tip("A tip"));
  expect(line()).toBe("A tip");

  act(() => help.auto("Warmer because of the shade"));
  expect(line()).toBe("Warmer because of the shade");
  act(() => help.hover("basic.exposure_ev", "Exposure: how bright"));
  expect(line()).toBe("Exposure: how bright"); // a hover within 8 s replaces the reason
  act(() => help.hover(null, ""));
  expect(line()).toBe("A tip");

  act(() => help.auto("Second reason"));
  act(() => vi.advanceTimersByTime(7999));
  expect(line()).toBe("Second reason");
  act(() => vi.advanceTimersByTime(1));
  expect(line()).toBe("A tip"); // with no hover it leaves after 8 s and the pending tip shows

  act(() => help.auto("Third reason"));
  act(() => help.error("That spot is too bright to pick."));
  expect(line()).toBe("That spot is too bright to pick.");
  act(() => help.clear());
  expect(line()).toBe("default line");
});

it("S12-A11 learning mode off ignores hover and tips; Auto and errors still show", async () => {
  await mount({ learning_mode: false });
  act(() => help.hover("basic.exposure_ev", "Exposure: how bright"));
  act(() => help.tip("A tip"));
  expect(line()).toBe("default line");
  act(() => help.auto("Warmer because of the shade"));
  expect(line()).toBe("Warmer because of the shade");
  act(() => help.hover("basic.exposure_ev", "Exposure: how bright")); // does not replace the reason either
  expect(line()).toBe("Warmer because of the shade");
  act(() => help.error("That spot is too bright to pick."));
  expect(line()).toBe("That spot is too bright to pick.");
});
