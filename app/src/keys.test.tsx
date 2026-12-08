// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { Dialog } from "./components/Dialog";
import { ApiContext, type Api } from "./ipc/client";
import { createCommandsMock, createEventsMock } from "./ipc/mock";
import { useAction, useKeyRouter } from "./keys";

afterEach(cleanup);

const calls: Record<string, ReturnType<typeof vi.fn>> = {};
const spy = (name: string) => (calls[name] ??= vi.fn());
const ACTIONS = [
  "photo.pick",
  "photo.reject",
  "photo.rate",
  "photo.prev",
  "view.library",
  "view.edit",
  "view.zoom_toggle",
  "edit.undo",
  "go.export",
  "photo.open",
  "edit.reset_control",
];

function Host() {
  useKeyRouter();
  const [dialog, setDialog] = useState(false);
  for (const a of ACTIONS) useAction(a, spy(a)); // eslint-disable-line react-hooks/rules-of-hooks -- fixed list
  return (
    <div>
      <input aria-label="search" type="text" />
      <input aria-label="slider" type="range" />
      <button type="button" onClick={() => setDialog(true)}>
        open dialog
      </button>
      {dialog && (
        <Dialog title="Sure?" onClose={() => setDialog(false)}>
          <button type="button">OK</button>
        </Dialog>
      )}
    </div>
  );
}

function mount() {
  for (const k of Object.keys(calls)) delete calls[k];
  const events = createEventsMock();
  const api: Api = { commands: createCommandsMock().commands, events, pickFolder: async () => null, assetUrl: (p) => p };
  render(
    <ApiContext.Provider value={api}>
      <Host />
    </ApiContext.Provider>,
  );
  return events;
}

it("S10-A32 typing in a text field adds characters and runs no action; ⌘Z stays with the field", () => {
  mount();
  const field = screen.getByLabelText("search");
  field.focus();
  for (const key of ["p", "x", "e", "g", "z", "3"]) fireEvent.keyDown(field, { key });
  expect(ACTIONS.filter((a) => spy(a).mock.calls.length > 0)).toEqual([]);
  // The field keeps ⌘Z: the event is not cancelled and no edit is undone.
  expect(fireEvent.keyDown(field, { key: "z", metaKey: true })).toBe(true);
  expect(spy("edit.undo")).not.toHaveBeenCalled();
  // Another ⌘ shortcut still works from the field.
  fireEvent.keyDown(field, { key: "e", metaKey: true });
  expect(spy("go.export")).toHaveBeenCalledTimes(1);
});

it("outside a field the keys run their action and ⌘Z is taken (decision 73)", () => {
  mount();
  expect(fireEvent.keyDown(document.body, { key: "z", metaKey: true })).toBe(false);
  expect(spy("edit.undo")).toHaveBeenCalledTimes(1);
  fireEvent.keyDown(document.body, { key: "3" });
  expect(spy("photo.rate")).toHaveBeenCalledWith("3");
  expect(fireEvent.keyDown(document.body, { key: "q" })).toBe(true); // no action: not cancelled
});

it("S10-A48 a dialog open over the photo: X, 3 and ← do nothing; after it closes X acts", () => {
  mount();
  fireEvent.click(screen.getByRole("button", { name: "open dialog" }));
  const dlg = screen.getByRole("dialog");
  for (const key of ["x", "3", "ArrowLeft"]) fireEvent.keyDown(dlg, { key });
  fireEvent.keyDown(document.body, { key: "x" });
  expect(spy("photo.reject")).not.toHaveBeenCalled();
  expect(spy("photo.rate")).not.toHaveBeenCalled();
  expect(spy("photo.prev")).not.toHaveBeenCalled();
  fireEvent.keyDown(dlg, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.keyDown(document.body, { key: "x" });
  expect(spy("photo.reject")).toHaveBeenCalledTimes(1);
});

it("a menu event runs the same handler; one press by both paths runs once; a modal blocks it", () => {
  const events = mount();
  vi.useFakeTimers();
  vi.setSystemTime(10_000);
  act(() => events.emit("menu", { action: "go.export" }));
  expect(spy("go.export")).toHaveBeenCalledTimes(1);
  expect(spy("go.export")).toHaveBeenLastCalledWith(null);
  vi.setSystemTime(10_500);
  fireEvent.keyDown(document.body, { key: "e", metaKey: true });
  act(() => events.emit("menu", { action: "go.export" })); // the same press, second path
  expect(spy("go.export")).toHaveBeenCalledTimes(2);
  vi.setSystemTime(11_000);
  act(() => events.emit("menu", { action: "go.export" })); // a new press
  expect(spy("go.export")).toHaveBeenCalledTimes(3);
  vi.useRealTimers();
  fireEvent.click(screen.getByRole("button", { name: "open dialog" }));
  act(() => events.emit("menu", { action: "photo.pick" }));
  expect(spy("photo.pick")).not.toHaveBeenCalled();
});

it("Enter on a button presses it and a slider keeps its arrows", () => {
  mount();
  const b = screen.getByRole("button", { name: "open dialog" });
  b.focus();
  fireEvent.keyDown(b, { key: "Enter" });
  expect(spy("photo.open")).not.toHaveBeenCalled();
  const slider = screen.getByLabelText("slider");
  fireEvent.keyDown(slider, { key: "ArrowLeft" });
  expect(spy("photo.prev")).not.toHaveBeenCalled();
  fireEvent.keyDown(slider, { key: "Backspace" });
  expect(spy("edit.reset_control")).toHaveBeenCalledTimes(1);
});
