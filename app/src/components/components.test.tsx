// SPDX-License-Identifier: GPL-3.0-or-later
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { Banner } from "./Banner";
import { Dialog, isModalOpen } from "./Dialog";
import { Toast } from "./Toast";

afterEach(cleanup);

function Host({ initialFocus }: { initialFocus?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button type="button" onClick={() => setOpen(true)}>
        opener
      </button>
      {open && (
        <Dialog title="Delete?" role="alertdialog" initialFocus={initialFocus} onClose={() => setOpen(false)}>
          <button type="button">Delete</button>
          <button type="button" data-cancel onClick={() => setOpen(false)}>
            Cancel
          </button>
        </Dialog>
      )}
    </div>
  );
}

it("a dialog traps focus, Esc closes it, focus returns to the opener, the modal flag follows", () => {
  render(<Host />);
  const opener = screen.getByRole("button", { name: "opener" });
  opener.focus();
  fireEvent.click(opener);
  const dlg = screen.getByRole("alertdialog", { name: "Delete?" });
  expect(isModalOpen()).toBe(true);
  expect(screen.getByRole("button", { name: "Delete" })).toHaveFocus(); // the first tab stop
  screen.getByRole("button", { name: "Cancel" }).focus(); // the browser moved focus to the last stop
  fireEvent.keyDown(document.activeElement as Element, { key: "Tab" }); // wraps
  expect(screen.getByRole("button", { name: "Delete" })).toHaveFocus();
  fireEvent.keyDown(document.activeElement as Element, { key: "Tab", shiftKey: true }); // wraps back
  expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  opener.focus(); // focus that escaped comes back in on Tab
  fireEvent.keyDown(opener, { key: "Tab" });
  expect(dlg.contains(document.activeElement)).toBe(true);
  fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(isModalOpen()).toBe(false);
  expect(opener).toHaveFocus();
});

it("a destructive dialog puts first focus on Cancel", () => {
  render(<Host initialFocus="[data-cancel]" />);
  fireEvent.click(screen.getByRole("button", { name: "opener" }));
  expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
});

it("two dialogs keep the modal flag until both are closed", () => {
  const { unmount } = render(<Host />);
  fireEvent.click(screen.getByRole("button", { name: "opener" }));
  const second = render(
    <Dialog title="Over" onClose={() => {}}>
      <button type="button">x</button>
    </Dialog>,
  );
  second.unmount();
  expect(isModalOpen()).toBe(true);
  unmount();
  expect(isModalOpen()).toBe(false);
});

it("a toast is a status with an action and a close button; a banner is an alert", () => {
  const undo = vi.fn();
  const close = vi.fn();
  render(
    <>
      <Toast text="Pasted onto 3 photos." action={{ label: "Undo", onClick: undo }} onClose={close} />
      <Banner text="This photo cannot be read." action={{ label: "Show details", onClick: () => {} }} />
    </>,
  );
  expect(screen.getByRole("status")).toHaveTextContent("Pasted onto 3 photos.");
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(undo).toHaveBeenCalledTimes(1);
  expect(close).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("alert")).toHaveTextContent("This photo cannot be read.");
  expect(screen.getByRole("button", { name: "Show details" })).toBeInTheDocument();
});
