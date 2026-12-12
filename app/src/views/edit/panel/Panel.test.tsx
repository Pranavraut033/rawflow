// SPDX-License-Identifier: GPL-3.0-or-later
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { EditDoc } from "../../../bindings/EditDoc";
import type { Histogram } from "../../../bindings/Histogram";
import { CONTROLS } from "../../../controls";
import { helpLine, text } from "../../../text";
import { NUDGE_QUIET_MS } from "./Slider";
import { getField, setField } from "./fields";
import { explainAnswer, explainDocs, explainViews, makeStore, mountPanel, photo, type Mounted } from "./testkit";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const slider = (name: string) => screen.getByRole("slider", { name });
const valueBox = (name: string) => screen.getByRole("textbox", { name: `${name} value` });
const region = (name: string) => screen.getByRole("region", { name });
const row = (id: string) => document.querySelector(`[data-control="${id}"]`) as HTMLElement;
const ids = (group: string) => [...region(group).querySelectorAll("[data-control]")].map((e) => e.getAttribute("data-control"));
const more = (group: string) => fireEvent.click(within(region(group)).getByRole("button", { name: "More" }));
/** Lets queued promises (settings writes, command answers) finish; works under fake timers too. */
const settle = () =>
  act(async () => {
    for (let i = 0; i < 20; i++) await Promise.resolve();
  });
const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
const layoutOf = (m: Mounted) => m.store.settings.panel_layout as { pinned: string[]; hidden: string[]; promoted: string[]; reset_gen: number };
const counts = (m: Mounted) => m.store.local.control_usage as Record<string, number>;
const usageWrites = (m: Mounted) => m.named("localSet").filter((c) => (c.args[0] as { key: string }).key === "control_usage");
const layout = (l: Partial<{ pinned: string[]; hidden: string[]; promoted: string[]; reset_gen: number }>) => ({
  pinned: [],
  hidden: [],
  promoted: [],
  reset_gen: 0,
  ...l,
});

const LIGHT_FRONT = ["auto", "basic.exposure_ev", "basic.contrast", "basic.highlights", "basic.shadows"];

/** Typed value, Enter: one commit of `name` to `v`. */
function type(name: string, v: string) {
  fireEvent.change(valueBox(name), { target: { value: v } });
  fireEvent.keyDown(valueBox(name), { key: "Enter" });
}

function hist(set: Record<number, number>, n = 20000): Histogram {
  const luma = new Array<number>(256).fill(0);
  let used = 0;
  for (const [bin, c] of Object.entries(set)) {
    luma[Number(bin)] = c;
    used += c;
  }
  luma[128] += n - used;
  return { r: [], g: [], b: [], luma };
}
const NEUTRAL = hist({});
const DARK = hist({ 10: 10001 });
const CLIPPED = hist({ 255: 101 });

// ---- S05: how a control commits ---------------------------------------------------------------------------

it("S05-A1 a drag previews on every move and commits once on release", async () => {
  const m = await mountPanel();
  const s = slider("Contrast");
  fireEvent.pointerDown(s);
  const path = [...Array.from({ length: 35 }, (_, i) => i + 1), 34, 33, 32, 31, 30];
  for (const v of path) fireEvent.change(s, { target: { value: String(v) } });
  expect(path).toHaveLength(40);
  expect(m.fake.previews).toHaveLength(40);
  expect(m.fake.commits).toHaveLength(0);
  fireEvent.pointerUp(s);
  expect(m.fake.commits).toHaveLength(1);
  expect(m.fake.commits[0]?.origin).toBe("edit");
  expect(getField(m.fake.commits[0]?.doc as EditDoc, "basic.contrast")).toBe(30);
  fireEvent.blur(s); // the blur that follows a release is not a second gesture
  expect(m.fake.commits).toHaveLength(1);
});

it("S05-A2 a drag that ends where it began commits nothing", async () => {
  const m = await mountPanel({ doc: setField({ v: 2 }, "basic.contrast", 10) });
  const s = slider("Contrast");
  fireEvent.pointerDown(s);
  const path = [...Array.from({ length: 30 }, (_, i) => 11 + i), ...Array.from({ length: 30 }, (_, i) => 39 - i)];
  expect(path.at(-1)).toBe(10);
  for (const v of path) fireEvent.change(s, { target: { value: String(v) } });
  fireEvent.pointerUp(s);
  expect(m.fake.commits).toHaveLength(0);
  expect(getField(m.fake.previews.at(-1) as EditDoc, "basic.contrast")).toBe(10); // the committed look is back on screen
});

it("S05-A3 arrow presses commit once after 600 ms of quiet", async () => {
  const m = await mountPanel();
  vi.useFakeTimers();
  const s = slider("Exposure");
  for (let i = 0; i < 3; i++) {
    fireEvent.keyDown(s, { key: "ArrowRight" });
    await advance(200);
  }
  expect(m.fake.commits).toHaveLength(0);
  expect(m.fake.flushes.size).toBe(1); // a pending nudge is registered with Edit's flush
  await advance(NUDGE_QUIET_MS - 200 - 1);
  expect(m.fake.commits).toHaveLength(0);
  await advance(1);
  expect(m.fake.commits).toHaveLength(1);
  expect(getField(m.fake.commits[0]?.doc as EditDoc, "basic.exposure_ev")).toBe(0.15);
  expect(m.fake.flushes.size).toBe(0);
  // a second press 500 ms after the first is not a separate commit
  fireEvent.keyDown(s, { key: "ArrowRight" });
  await advance(500);
  fireEvent.keyDown(s, { key: "ArrowRight" });
  await advance(NUDGE_QUIET_MS);
  expect(m.fake.commits).toHaveLength(2);
  expect(getField(m.fake.commits[1]?.doc as EditDoc, "basic.exposure_ev")).toBe(0.25);
});

it("S05-A4 a typed value commits once on Enter, the blur after it and an equal value commit nothing", async () => {
  const m = await mountPanel();
  const box = valueBox("Exposure");
  fireEvent.change(box, { target: { value: "0.5" } });
  expect(m.fake.flushes.size).toBe(1); // typed, not yet committed: Edit can flush it
  fireEvent.keyDown(box, { key: "Enter" });
  expect(m.fake.commits).toHaveLength(1);
  expect(getField(m.fake.commits[0]?.doc as EditDoc, "basic.exposure_ev")).toBe(0.5);
  fireEvent.blur(box);
  expect(m.fake.commits).toHaveLength(1);
  type("Exposure", "0.50");
  expect(m.fake.commits).toHaveLength(1);
});

it("a flush commits a pending typed value and a pending nudge (S05 item 1)", async () => {
  const m = await mountPanel();
  fireEvent.change(valueBox("Contrast"), { target: { value: "12" } });
  fireEvent.keyDown(slider("Exposure"), { key: "ArrowRight" });
  expect(m.fake.flushes.size).toBe(2);
  act(() => m.fake.flushes.forEach((f) => f()));
  expect(m.fake.commits).toHaveLength(2);
  expect(m.fake.flushes.size).toBe(0);
});

it("S05-A8 double-click resets to the default in one commit; a second one commits nothing", async () => {
  const m = await mountPanel({ doc: setField({ v: 2 }, "basic.contrast", 25) });
  fireEvent.doubleClick(slider("Contrast"));
  expect(m.fake.commits).toHaveLength(1);
  expect(m.fake.commits[0]?.origin).toBe("edit");
  expect(getField(m.fake.commits[0]?.doc as EditDoc, "basic.contrast")).toBeUndefined();
  expect(m.fake.commits[0]?.doc).toEqual({ v: 2 });
  fireEvent.doubleClick(slider("Contrast"));
  expect(m.fake.commits).toHaveLength(1);
});

it("S10-A38 arrows step 0.05 EV and Shift-arrows 10 steps without committing; Backspace and double-click reset", async () => {
  const m = await mountPanel();
  vi.useFakeTimers();
  const s = slider("Exposure");
  fireEvent.keyDown(s, { key: "ArrowRight" });
  expect(getField(m.fake.previews.at(-1) as EditDoc, "basic.exposure_ev")).toBe(0.05);
  fireEvent.keyDown(s, { key: "ArrowRight", shiftKey: true });
  expect(getField(m.fake.previews.at(-1) as EditDoc, "basic.exposure_ev")).toBe(0.55); // +0.5 EV
  expect(m.fake.commits).toHaveLength(0);
  await advance(NUDGE_QUIET_MS);
  expect(m.fake.commits).toHaveLength(1);
  fireEvent.keyDown(s, { key: "Backspace" });
  expect(m.fake.commits).toHaveLength(2);
  expect(m.fake.commits[1]?.origin).toBe("edit");
  expect(m.fake.commits[1]?.doc).toEqual({ v: 2 });
  fireEvent.keyDown(s, { key: "Backspace" });
  expect(m.fake.commits).toHaveLength(2);
  fireEvent.keyDown(s, { key: "ArrowRight" });
  await advance(NUDGE_QUIET_MS);
  fireEvent.doubleClick(s);
  expect(m.fake.commits.at(-1)?.doc).toEqual({ v: 2 });
});

it("S10-A38 distortion correction resets to on", async () => {
  const m = await mountPanel({ doc: setField({ v: 2 }, "optics.distortion", false) });
  more("Optics");
  const sw = screen.getByRole("switch", { name: "Distortion correction" });
  expect(sw).not.toBeChecked();
  fireEvent.keyDown(sw, { key: "Backspace" });
  expect(m.fake.commits).toHaveLength(1);
  expect(m.fake.commits[0]?.doc).toEqual({ v: 2 }); // absent means on (S01 §3.2)
  expect(sw).toBeChecked();
  fireEvent.keyDown(sw, { key: "Backspace" });
  expect(m.fake.commits).toHaveLength(1);
});

it("controls are off while Edit says why", async () => {
  await mountPanel();
  expect(slider("Exposure")).toBeEnabled();
  cleanup();
  const m = await mountPanel();
  act(() => m.fake.set({ disabled: "This photo's edits are from a newer version." }));
  expect(slider("Exposure")).toBeDisabled();
  expect(valueBox("Exposure")).toBeDisabled();
  expect(screen.getByRole("button", { name: "Auto" })).toBeDisabled();
  expect(screen.getByText("This photo's edits are from a newer version.")).toBeInTheDocument();
});

it("composite controls commit and count under their own id", async () => {
  const m = await mountPanel();
  more("Colour");
  fireEvent.click(screen.getByRole("tab", { name: "Saturation" }));
  type("Blue saturation", "30");
  expect(getField(m.fake.commits[0]?.doc as EditDoc, "basic.hsl.blue.s")).toBe(30);
  type("Shadow hue", "200");
  expect(getField(m.fake.commits[1]?.doc as EditDoc, "basic.split_tone.shadow_hue")).toBe(200);
  fireEvent.change(screen.getByRole("combobox", { name: "White balance" }), { target: { value: "tungsten" } });
  expect(getField(m.fake.commits[2]?.doc as EditDoc, "basic.wb_preset")).toBe("tungsten");
  fireEvent.click(screen.getByRole("switch", { name: "Black and white" }));
  expect(getField(m.fake.commits[3]?.doc as EditDoc, "basic.monochrome")).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Rotate right" }));
  expect(getField(m.fake.commits[4]?.doc as EditDoc, "geometry.rotate")).toBe(90);
  more("Light");
  fireEvent.click(screen.getByRole("button", { name: "Add point" }));
  expect(getField(m.fake.commits[5]?.doc as EditDoc, "curve.luma")).toEqual([
    [0, 0],
    [0.5, 0.5],
    [1, 1],
  ]);
  expect(Object.keys(counts(m)).sort()).toEqual(["basic.hsl", "basic.monochrome", "basic.split_tone", "basic.wb_preset", "curve", "geometry.rotate"]);
});

it("the drawn curve: arrow nudges commit once on blur, Delete removes a point, Reset restores the line", async () => {
  const m = await mountPanel();
  more("Light");
  fireEvent.click(screen.getByRole("button", { name: "Add point" }));
  const pt = screen.getByRole("slider", { name: "Luma point 2" });
  fireEvent.focus(pt);
  expect(screen.getByText("Input 128 · Output 128")).toBeInTheDocument();
  fireEvent.keyDown(pt, { key: "ArrowUp", shiftKey: true });
  fireEvent.keyDown(pt, { key: "ArrowUp" });
  expect(m.fake.commits).toHaveLength(1);
  fireEvent.blur(pt);
  expect(m.fake.commits).toHaveLength(2);
  expect(getField(m.fake.commits[1]?.doc as EditDoc, "curve.luma")).toEqual([
    [0, 0],
    [0.5, 0.5431],
    [1, 1],
  ]);
  fireEvent.keyDown(screen.getByRole("slider", { name: "Luma point 2" }), { key: "Delete" });
  expect(getField(m.fake.commits[2]?.doc as EditDoc, "curve.luma")).toBeUndefined();
  fireEvent.click(screen.getByRole("tab", { name: "Red" }));
  fireEvent.click(screen.getByRole("button", { name: "Add point" }));
  fireEvent.click(screen.getByRole("button", { name: "Reset Red curve" }));
  expect(getField(m.fake.commits[4]?.doc as EditDoc, "curve.r")).toBeUndefined();
});

/** The curve graph laid out as 256 px square at the origin, so client px are viewBox units. */
function curveGraph(name = "Luma curve") {
  const g = screen.getByRole("group", { name });
  g.getBoundingClientRect = () => ({ left: 0, top: 0, width: 256, height: 256, right: 256, bottom: 256, x: 0, y: 0, toJSON: () => ({}) });
  return g;
}

it("the drawn curve: press on the graph adds a point there, a drag shapes it, release commits once", async () => {
  const m = await mountPanel();
  more("Light");
  const g = curveGraph();
  fireEvent.pointerDown(g, { button: 0, pointerId: 1, clientX: 64, clientY: 128 });
  fireEvent.pointerMove(g, { pointerId: 1, clientX: 64, clientY: 96 });
  fireEvent.pointerMove(g, { pointerId: 1, clientX: 64, clientY: 64 });
  expect(m.fake.commits).toHaveLength(0);
  fireEvent.pointerUp(g, { pointerId: 1, clientX: 64, clientY: 64 });
  expect(m.fake.commits).toHaveLength(1);
  expect(getField(m.fake.commits[0]?.doc as EditDoc, "curve.luma")).toEqual([
    [0, 0],
    [0.25, 0.75],
    [1, 1],
  ]);
  expect(screen.getByRole("slider", { name: "Luma point 2" })).toHaveFocus();
  expect(screen.getByText("Input 64 · Output 191")).toBeInTheDocument();
});

it("the drawn curve: two quick presses on an inner point remove it; an end point stays", async () => {
  const m = await mountPanel();
  more("Light");
  fireEvent.click(screen.getByRole("button", { name: "Add point" }));
  const pt = screen.getByRole("slider", { name: "Luma point 2" });
  fireEvent.pointerDown(pt, { button: 0, pointerId: 1 });
  fireEvent.pointerUp(curveGraph(), { pointerId: 1 });
  fireEvent.pointerDown(pt, { button: 0, pointerId: 1 });
  fireEvent.pointerUp(curveGraph(), { pointerId: 1 });
  expect(m.fake.commits).toHaveLength(2);
  expect(getField(m.fake.commits[1]?.doc as EditDoc, "curve.luma")).toBeUndefined();
  const end = screen.getByRole("slider", { name: "Luma point 1" });
  fireEvent.pointerDown(end, { button: 0, pointerId: 1 });
  fireEvent.pointerDown(end, { button: 0, pointerId: 1 });
  expect(m.fake.commits).toHaveLength(2);
});

it("the drawn curve: an arrow nudge commits after the quiet time; Add point stops at 16 points", async () => {
  const m = await mountPanel();
  more("Light");
  fireEvent.click(screen.getByRole("button", { name: "Add point" }));
  vi.useFakeTimers();
  fireEvent.keyDown(screen.getByRole("slider", { name: "Luma point 2" }), { key: "ArrowRight" });
  expect(m.fake.commits).toHaveLength(1);
  act(() => void vi.advanceTimersByTime(NUDGE_QUIET_MS));
  expect(m.fake.commits).toHaveLength(2);
  vi.useRealTimers();
  const add = screen.getByRole("button", { name: "Add point" });
  for (let n = 3; n < 16; n++) fireEvent.click(add);
  expect(screen.getAllByRole("slider", { name: /^Luma point / })).toHaveLength(16);
  expect(add).toBeDisabled();
});

// ---- S10 §2.2 and §2.4: the layout ----------------------------------------------------------------------

it("S10-A20 on first run the front controls are the essentials; Detail, Effects and Optics show More only", async () => {
  await mountPanel();
  expect(ids("Light")).toEqual(LIGHT_FRONT);
  expect(ids("Colour")).toEqual(["basic.temp", "basic.vibrance"]);
  expect(ids("Geometry")).toEqual(["geometry.crop", "geometry.rotate"]);
  for (const g of ["Detail", "Effects", "Optics"]) {
    expect(ids(g)).toEqual([]);
    expect(within(region(g)).getByRole("heading", { name: g })).toBeInTheDocument();
    expect(within(region(g)).getByRole("button", { name: "More" })).toBeInTheDocument();
  }
  expect(within(region("Light")).getByRole("button", { name: "Auto" })).toBeInTheDocument();
});

it("S10-A21 More opens in place in table order, stays open while another group is used, and is closed after a restart", async () => {
  const m = await mountPanel();
  more("Light");
  expect(ids("Light")).toEqual([...LIGHT_FRONT, "basic.whites", "basic.blacks", "basic.skew", "curve"]);
  more("Colour");
  expect(ids("Light")).toHaveLength(9);
  expect(ids("Colour")).toHaveLength(2 + 7);
  m.unmount();
  await mountPanel({ store: m.store });
  expect(ids("Light")).toEqual(LIGHT_FRONT);
});

it("S10-A22 changing Whites ten times raises its count by one", async () => {
  const m = await mountPanel();
  more("Light");
  for (let i = 1; i <= 10; i++) type("Whites", String(i));
  expect(m.fake.commits).toHaveLength(10);
  await settle();
  expect(usageWrites(m)).toHaveLength(1);
  expect(counts(m)).toEqual({ "basic.whites": 1 });
});

it("S10-A22 a change made by a preset, Auto or paste is not counted", async () => {
  const m = await mountPanel();
  act(() => m.fake.set({ doc: setField({ v: 2 }, "basic.whites", 40) })); // Edit's own commits do not pass the panel
  await settle();
  expect(usageWrites(m)).toHaveLength(0);
});

it("S10-A23 a count of 3 promotes at the next start, a count of 2 does not", async () => {
  const m = await mountPanel({ store: makeStore({}, { control_usage: { "basic.whites": 2 } }) });
  more("Light");
  type("Whites", "5");
  await settle();
  expect(counts(m)).toEqual({ "basic.whites": 3 });
  m.unmount();
  const m2 = await mountPanel({ store: m.store });
  expect(layoutOf(m2).promoted).toEqual(["basic.whites"]);
  expect(layoutOf(m2).pinned.at(-1)).toBe("basic.whites");
  expect(ids("Light")).toEqual([...LIGHT_FRONT, "basic.whites"]); // the others keep their places
  m2.unmount();
  const m3 = await mountPanel({ store: makeStore({}, { control_usage: { "basic.whites": 2 } }) });
  expect(ids("Light")).toEqual(LIGHT_FRONT);
  expect(m3.store.settings.panel_layout).toBeUndefined();
  expect(m3.named("settingsSet")).toHaveLength(0);
});

it("S10-A24 at most two are promoted, with the notice; the next start promotes the third", async () => {
  const m = await mountPanel({ store: makeStore({}, { control_usage: { "basic.whites": 5, "detail.clarity": 4, "basic.blacks": 3 } }) });
  expect(screen.getByText("Added Whites and Clarity to the panel because you use them often.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
  expect(layoutOf(m).promoted).toEqual(["basic.whites", "detail.clarity"]);
  expect(ids("Detail")).toEqual(["detail.clarity"]);
  m.unmount();
  const m2 = await mountPanel({ store: m.store });
  expect(screen.getByText("Added Blacks to the panel because you use it often.")).toBeInTheDocument();
  expect(layoutOf(m2).promoted).toEqual(["basic.whites", "detail.clarity", "basic.blacks"]);
});

it("S10-A25 equal counts are promoted in table order", async () => {
  const m = await mountPanel({ store: makeStore({}, { control_usage: { "basic.blacks": 3, "basic.whites": 3, "detail.clarity": 3 } }) });
  expect(layoutOf(m).promoted).toEqual(["basic.whites", "basic.blacks"]);
  expect(ids("Detail")).toEqual([]); // Clarity waits for the next start
});

it("S10-A26 Undo on the notice hides what was added and it is never promoted again", async () => {
  const m = await mountPanel({ store: makeStore({}, { control_usage: { "basic.whites": 5, "detail.clarity": 4 } }) });
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await settle();
  const l = layoutOf(m);
  expect(l.pinned).toEqual([]);
  expect(l.promoted).toEqual([]);
  expect(l.hidden).toEqual(["basic.whites", "detail.clarity"]);
  expect(screen.queryByRole("status")).toBeNull();
  expect(ids("Light")).toEqual(LIGHT_FRONT);
  more("Light");
  expect(ids("Light")).toContain("basic.whites"); // it shows under More
  m.unmount();
  m.store.local.control_usage = { "basic.whites": 9, "detail.clarity": 9 };
  const m2 = await mountPanel({ store: m.store });
  expect(layoutOf(m2).promoted).toEqual([]);
  expect(screen.queryByRole("status")).toBeNull();
});

it("S10-A27 the context menu pins and unpins", async () => {
  const m = await mountPanel();
  more("Colour");
  fireEvent.contextMenu(row("basic.tint"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Pin" }));
  await settle();
  expect(layoutOf(m).pinned).toEqual(["basic.tint"]);
  expect(ids("Colour").slice(0, 3)).toEqual(["basic.temp", "basic.vibrance", "basic.tint"]);
  expect(within(region("Colour")).getAllByRole("button", { name: "More" })).toHaveLength(1);
  fireEvent.contextMenu(row("basic.contrast"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Unpin" }));
  await settle();
  expect(layoutOf(m).hidden).toEqual(["basic.contrast"]);
  expect(ids("Light")).toEqual(["auto", "basic.exposure_ev", "basic.highlights", "basic.shadows"]);
  more("Light");
  expect(ids("Light")[4]).toBe("basic.contrast"); // under More, first in table order
  fireEvent.contextMenu(row("basic.contrast"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Pin" }));
  await settle();
  expect(layoutOf(m).hidden).toEqual([]);
  expect(ids("Light").slice(0, 5)).toEqual(LIGHT_FRONT);
});

it("S10-A28 Show everything pins all 34 group controls; Undo on the notice restores the old layout", async () => {
  const before = layout({ pinned: ["basic.tint"], hidden: ["basic.contrast"] });
  const m = await mountPanel({ store: makeStore({ panel_layout: before }) });
  fireEvent.click(screen.getByRole("button", { name: "Panel menu" }));
  fireEvent.click(screen.getByRole("button", { name: "Show everything" }));
  await settle();
  const groupIds = CONTROLS.filter((c) => c.group !== null).map((c) => c.id);
  expect(groupIds).toHaveLength(34);
  expect(layoutOf(m).pinned).toHaveLength(34);
  expect([...layoutOf(m).pinned].sort()).toEqual([...groupIds].sort());
  expect(layoutOf(m).pinned).not.toContain("strength");
  expect(layoutOf(m).hidden).toEqual([]);
  expect(ids("Light")).toEqual(CONTROLS.filter((c) => c.group === "light").map((c) => c.id));
  expect(within(region("Detail")).queryAllByRole("button", { name: "More" })).toHaveLength(1);
  expect(screen.getByRole("status")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await settle();
  expect(layoutOf(m).pinned).toEqual(["basic.tint"]);
  expect(layoutOf(m).hidden).toEqual(["basic.contrast"]);
  expect(ids("Light")).toEqual(["auto", "basic.exposure_ev", "basic.highlights", "basic.shadows"]);
});

it("S10-A29 Reset layout clears the layout and the counts in one step; Undo puts them back", async () => {
  const before = layout({ pinned: ["basic.tint"], hidden: ["basic.contrast"], promoted: ["basic.whites"] });
  const m = await mountPanel({ store: makeStore({ panel_layout: before }, { control_usage: { "basic.whites": 4 } }) });
  expect(ids("Colour")).toContain("basic.tint");
  fireEvent.click(screen.getByRole("button", { name: "Panel menu" }));
  fireEvent.click(screen.getByRole("button", { name: "Reset layout" }));
  await settle();
  expect(layoutOf(m)).toEqual({ pinned: [], hidden: [], promoted: [], reset_gen: 1 });
  expect(counts(m)).toEqual({});
  expect(m.store.local.control_usage_gen).toBe(1);
  expect(ids("Light")).toEqual(LIGHT_FRONT);
  expect(ids("Colour")).toEqual(["basic.temp", "basic.vibrance"]);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await settle();
  expect(layoutOf(m)).toEqual(before);
  expect(counts(m)).toEqual({ "basic.whites": 4 });
  expect(m.store.local.control_usage_gen).toBe(0);
  expect(ids("Colour")).toContain("basic.tint");
});

it("S10-A30 a layout reset on another device zeroes this device's counts at start", async () => {
  const m = await mountPanel({ store: makeStore({ panel_layout: layout({ reset_gen: 1 }) }, { control_usage: { "basic.whites": 5 }, control_usage_gen: 0 }) });
  expect(counts(m)).toEqual({});
  expect(m.store.local.control_usage_gen).toBe(1);
  expect(ids("Light")).toEqual(LIGHT_FRONT);
  expect(screen.queryByRole("status")).toBeNull();
});

it("S10-A31 a remote layout and a count that reach 3 mid-run change nothing until the next start", async () => {
  const m = await mountPanel();
  m.store.settings.panel_layout = layout({ pinned: ["basic.tint"] });
  m.store.local.control_usage = { "basic.whites": 3 };
  act(() => m.events.emit("settings_changed", { keys: ["panel_layout"] }));
  await settle();
  expect(ids("Colour")).toEqual(["basic.temp", "basic.vibrance"]);
  expect(ids("Light")).toEqual(LIGHT_FRONT);
  m.unmount();
  await mountPanel({ store: m.store });
  expect(ids("Colour")).toEqual(["basic.temp", "basic.vibrance", "basic.tint"]);
  expect(ids("Light")).toEqual([...LIGHT_FRONT, "basic.whites"]);
});

it("S10-A43 added controls come after the defaults and nothing visible moves", async () => {
  const m = await mountPanel({ store: makeStore({ panel_layout: layout({ pinned: ["basic.tint"] }) }, { control_usage: { "basic.whites": 3 } }) });
  expect(ids("Colour")).toEqual(["basic.temp", "basic.vibrance", "basic.tint"]);
  expect(ids("Light")).toEqual([...LIGHT_FRONT, "basic.whites"]);
  fireEvent.contextMenu(row("basic.contrast"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Unpin" }));
  await settle();
  expect(ids("Light")).toEqual(["auto", "basic.exposure_ev", "basic.highlights", "basic.shadows", "basic.whites"]);
  more("Light");
  fireEvent.contextMenu(row("basic.contrast"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Pin" }));
  await settle();
  expect(ids("Light").slice(0, 6)).toEqual([...LIGHT_FRONT, "basic.whites"]); // back in its default slot
  expect(layoutOf(m).hidden).toEqual([]);
});

it("S10-A44 an id this version does not know shows nothing and survives a hand change", async () => {
  const m = await mountPanel({ store: makeStore({ panel_layout: layout({ pinned: ["zz.future"] }) }) });
  expect(row("zz.future")).toBeNull();
  more("Colour");
  fireEvent.contextMenu(row("basic.tint"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Pin" }));
  await settle();
  expect(layoutOf(m).pinned).toEqual(["zz.future", "basic.tint"]);
  expect(m.named("settingsGet").length).toBeGreaterThan(1); // it re-read the settings before writing
});

it("S10-A45 a hand change is applied to the fresh stored layout; the remote additions show after a restart", async () => {
  const m = await mountPanel();
  m.store.settings.panel_layout = layout({ pinned: ["basic.skew"] });
  act(() => m.events.emit("settings_changed", { keys: ["panel_layout"] }));
  more("Colour");
  fireEvent.contextMenu(row("basic.tint"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Pin" }));
  await settle();
  expect(layoutOf(m).pinned).toEqual(["basic.skew", "basic.tint"]); // the remote one plus Tint
  expect(ids("Colour").slice(0, 3)).toEqual(["basic.temp", "basic.vibrance", "basic.tint"]);
  expect(row("basic.skew")).toBeNull(); // not before a restart
  m.unmount();
  await mountPanel({ store: m.store });
  expect(ids("Light")).toContain("basic.skew");
});

it("Customise lists every control and pins or unpins from the keyboard", async () => {
  const m = await mountPanel();
  fireEvent.click(screen.getByRole("button", { name: "Panel menu" }));
  fireEvent.click(screen.getByText("Customise"));
  expect(screen.getByRole("checkbox", { name: "Contrast" })).toBeChecked();
  expect(screen.getByRole("checkbox", { name: "Tint" })).not.toBeChecked();
  fireEvent.click(screen.getByRole("checkbox", { name: "Tint" }));
  await settle();
  expect(layoutOf(m).pinned).toEqual(["basic.tint"]);
  expect(ids("Colour")).toContain("basic.tint");
  fireEvent.click(screen.getByRole("checkbox", { name: "Contrast" }));
  await settle();
  expect(layoutOf(m).hidden).toEqual(["basic.contrast"]);
});

it("S10-A46 the notice shows the first time Edit opens in a run, and goes on Close, on Undo and at the next start", async () => {
  const store = makeStore({}, { control_usage: { "basic.whites": 3 } });
  const m = await mountPanel({ store });
  expect(screen.getByRole("status")).toHaveTextContent("Added Whites to the panel because you use it often.");
  m.unmount();
  await mountPanel({ store, restart: false }); // Edit opened again in the same run: not shown a second time
  expect(screen.queryByRole("status")).toBeNull();
  cleanup();
  const again = await mountPanel({ store: makeStore({}, { control_usage: { "basic.whites": 3 } }) });
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("status")).toBeNull();
  again.unmount();
  const next = await mountPanel({ store: again.store }); // the next start: Whites is already there, nothing to say
  expect(screen.queryByRole("status")).toBeNull();
  next.unmount();
  await mountPanel({ store: makeStore({}, { control_usage: { "basic.whites": 3 } }) });
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  expect(screen.queryByRole("status")).toBeNull();
});

it("S10-A56 a count raised after a reset is kept at the next start", async () => {
  const m = await mountPanel({ store: makeStore({ panel_layout: layout({ reset_gen: 1 }) }, { control_usage: { "basic.whites": 5 }, control_usage_gen: 0 }) });
  more("Light");
  type("Whites", "7");
  await settle();
  expect(counts(m)).toEqual({ "basic.whites": 1 });
  m.unmount();
  const m2 = await mountPanel({ store: m.store });
  expect(counts(m2)).toEqual({ "basic.whites": 1 }); // control_usage_gen already equals reset_gen
  expect(m2.store.local.control_usage_gen).toBe(1);
});

// ---- S12: learning mode ---------------------------------------------------------------------------------

it("learning mode: hovering a control puts its text in the help line", async () => {
  const m = await mountPanel();
  fireEvent.mouseEnter(row("basic.exposure_ev"));
  expect(m.line()).toBe(helpLine("basic.exposure_ev"));
  fireEvent.mouseLeave(row("basic.exposure_ev"));
  expect(m.line()).toBe("");
});

it("S12-A11 with learning mode off there is no control text, no ? and no tip evaluated", async () => {
  const m = await mountPanel({ store: makeStore({ learning_mode: false }) });
  fireEvent.mouseEnter(row("basic.exposure_ev"));
  expect(m.line()).toBe("");
  expect(screen.queryByRole("button", { name: /^Explain/ })).toBeNull();
  act(() => m.fake.set({ histogram: DARK }));
  await settle();
  expect(m.line()).toBe("");
  expect(m.named("libraryMetadata")).toHaveLength(0);
});

it("S12-A11 the Panel menu switch turns learning mode off through the settings", async () => {
  const m = await mountPanel();
  fireEvent.click(screen.getByRole("button", { name: "Panel menu" }));
  fireEvent.click(screen.getByRole("switch", { name: "Learning mode" }));
  await settle();
  expect(m.store.settings.learning_mode).toBe(false);
});

// ---- S12: tips ------------------------------------------------------------------------------------------

const tipText = (id: string) => text(id)?.text as string;

it("S12-A7 a photo that triggers two tips shows the first only, and none when reopened in the run", async () => {
  const m = await mountPanel();
  const both = hist({ 10: 10001, 255: 101 });
  act(() => m.fake.set({ histogram: both }));
  expect(m.line()).toContain(tipText("tip.highlights_clipped"));
  expect(m.line()).not.toContain(tipText("tip.dark_photo"));
  act(() => m.fake.set({ photo: photo("b.arw"), histogram: NEUTRAL }));
  expect(m.line()).toBe("");
  act(() => m.fake.set({ photo: photo("a.arw"), histogram: both }));
  expect(m.line()).toBe("");
});

it("S12-A8 tips show on the first three photos kept open, a photo left within 1 s does not count, a restart starts again", async () => {
  const m = await mountPanel();
  vi.useFakeTimers();
  const open = async (name: string, ms: number) => {
    act(() => m.fake.set({ photo: photo(name), histogram: hist({ 10: 10001 }) }));
    const shown = m.line().includes(tipText("tip.dark_photo"));
    await advance(ms);
    return shown;
  };
  expect(await open("p1.arw", 500)).toBe(true); // shown, but left before 1 s: not counted
  expect(await open("p2.arw", 2000)).toBe(true);
  expect(await open("p3.arw", 2000)).toBe(true);
  expect(await open("p4.arw", 2000)).toBe(true);
  expect(await open("p5.arw", 2000)).toBe(false); // three counted
  vi.useRealTimers();
  m.unmount();
  const m2 = await mountPanel({ store: m.store });
  act(() => m2.fake.set({ photo: photo("p1.arw"), histogram: hist({ 10: 10001 }) }));
  expect(m2.line()).toContain(tipText("tip.dark_photo"));
});

it("S12-A9 Don't show again is stored and holds after a restart for that tip only", async () => {
  const m = await mountPanel();
  act(() => m.fake.set({ histogram: DARK }));
  fireEvent.click(screen.getByRole("button", { name: "Don't show again" }));
  await settle();
  expect(m.store.local.tips_dismissed).toEqual(["tip.dark_photo"]);
  expect(m.line()).toBe("");
  m.unmount();
  const m2 = await mountPanel({ store: m.store });
  act(() => m2.fake.set({ histogram: DARK }));
  expect(m2.line()).toBe("");
  act(() => m2.fake.set({ photo: photo("b.arw"), histogram: CLIPPED }));
  expect(m2.line()).toContain(tipText("tip.highlights_clipped"));
});

it("S12-A10 a tip for a control behind a closed More says where it is and offers Show it", async () => {
  const meta = { iso: 3200 } as never;
  const m = await mountPanel({ answers: { libraryMetadata: async () => meta } });
  act(() => m.fake.set({ histogram: NEUTRAL }));
  await settle();
  expect(m.line()).toContain("Detail › More › Noise reduction, luminance");
  fireEvent.click(screen.getByRole("button", { name: "Show it" }));
  expect(screen.getByRole("slider", { name: "Noise reduction, luminance" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Show it" })).toBeNull();
  m.unmount();
  const m2 = await mountPanel({ store: m.store, answers: { libraryMetadata: async () => meta } });
  more("Detail");
  act(() => m2.fake.set({ histogram: NEUTRAL }));
  await settle();
  expect(m2.line()).toContain("Noise reduction, luminance");
  expect(screen.queryByRole("button", { name: "Show it" })).toBeNull();
});

// ---- S12: "?" -------------------------------------------------------------------------------------------

/** A colour that differs for every different document. */
const distinct = explainAnswer((d) => {
  let h = 0;
  for (const ch of JSON.stringify(d)) h = (h * 31 + ch.charCodeAt(0)) % 150;
  return [40 + h, 90, 90];
});
const frames = () => screen.queryAllByRole("img");

it("S12-A13 ? on Exposure renders two copies at -1.5 and +1.5 and commits nothing; Auto has no ?", async () => {
  const m = await mountPanel({ answers: { previewExplain: distinct } });
  expect(screen.queryByRole("button", { name: "Explain Auto" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Explain Exposure" }));
  await waitFor(() => expect(frames()).toHaveLength(2));
  expect(explainViews(m)).toEqual([{ fit: { w: 480, h: 320 } }, { fit: { w: 480, h: 320 } }]);
  expect(explainDocs(m).map((d) => getField(d, "basic.exposure_ev"))).toEqual([-1.5, 1.5]);
  expect(frames()[0]).toHaveAttribute("width", "480");
  expect(m.fake.commits).toHaveLength(0);
  expect(m.fake.previews).toHaveLength(0);
  expect(m.named("previewRender")).toHaveLength(0);
  expect(screen.getByRole("dialog", { name: "About Exposure" })).toHaveTextContent(helpLine("basic.exposure_ev") as string);
});

it("S12-A14 sharpening radius and grain size render 1:1 crops with their companion value", async () => {
  const m = await mountPanel({ answers: { previewExplain: distinct } });
  more("Detail");
  fireEvent.click(screen.getByRole("button", { name: "Explain Sharpening radius" }));
  await waitFor(() => expect(frames()).toHaveLength(2));
  expect(explainViews(m)).toEqual([{ crop1to1: { w: 240, h: 160 } }, { crop1to1: { w: 240, h: 160 } }]);
  expect(explainDocs(m).map((d) => [getField(d, "detail.sharpen.amount"), getField(d, "detail.sharpen.radius")])).toEqual([
    [80, 0.5],
    [80, 3],
  ]);
  cleanup();
  const g = await mountPanel({ answers: { previewExplain: distinct } });
  more("Effects");
  fireEvent.click(screen.getByRole("button", { name: "Explain Grain size" }));
  await waitFor(() => expect(frames()).toHaveLength(2));
  expect(explainDocs(g).map((d) => [getField(d, "effects.grain.amount"), getField(d, "effects.grain.size")])).toEqual([
    [60, 0.5],
    [60, 4],
  ]);
});

it("S12-A15 the white balance picker and the three HSL tabs render their pushes", async () => {
  const m = await mountPanel({ answers: { previewExplain: distinct } });
  more("Colour");
  fireEvent.click(screen.getByRole("button", { name: "Explain White balance picker" }));
  await waitFor(() => expect(frames()).toHaveLength(2));
  expect(explainDocs(m).map((d) => getField(d, "basic.wb_pick"))).toEqual([
    [0.8, 1.25],
    [1.25, 0.8],
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Explain White balance picker" })); // close it
  const hues = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta"];
  for (const [tab, field] of [
    ["Hue", "h"],
    ["Saturation", "s"],
    ["Luminance", "l"],
  ] as const) {
    fireEvent.click(screen.getByRole("tab", { name: tab }));
    const before = m.named("previewExplain").length;
    fireEvent.click(screen.getByRole("button", { name: "Explain HSL" }));
    await waitFor(() => expect(m.named("previewExplain")).toHaveLength(before + 2));
    const [lo, hi] = explainDocs(m).slice(-2) as [EditDoc, EditDoc];
    expect(hues.map((h) => getField(lo, `basic.hsl.${h}.${field}`))).toEqual(hues.map(() => -60));
    expect(hues.map((h) => getField(hi, `basic.hsl.${h}.${field}`))).toEqual(hues.map(() => 60));
    expect(screen.getByRole("dialog", { name: "About HSL" })).toHaveTextContent(helpLine(`basic.hsl.tab_${tab.toLowerCase()}`) as string);
    fireEvent.click(screen.getByRole("button", { name: "Explain HSL" })); // close it
  }
});

it("S12-A16 two renders within 2/255 show 'no visible change' and no renders; 3/255 shows both", async () => {
  let delta = 2;
  const answer = explainAnswer((d) => [100 + (((getField(d, "basic.exposure_ev") as number) ?? 0) > 0 ? delta : 0), 100, 100]);
  const m = await mountPanel({ answers: { previewExplain: answer } });
  fireEvent.click(screen.getByRole("button", { name: "Explain Exposure" }));
  await screen.findByText(tipText("help.no_change"));
  expect(frames()).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Explain Exposure" })); // close
  delta = 3;
  cleanup();
  await mountPanel({ answers: { previewExplain: answer } });
  fireEvent.click(screen.getByRole("button", { name: "Explain Exposure" }));
  await waitFor(() => expect(frames()).toHaveLength(2));
  expect(screen.queryByText(tipText("help.no_change"))).toBeNull();
  expect(m.fake.commits).toHaveLength(0);
});

it("S12-A16 a field the photo cannot show (white balance on a JPEG) shows 'no visible change'", async () => {
  await mountPanel({ answers: { previewExplain: explainAnswer(() => [90, 90, 90]) } });
  more("Colour");
  fireEvent.click(screen.getByRole("button", { name: "Explain White balance" }));
  await screen.findByText(tipText("help.no_change"));
  expect(frames()).toHaveLength(0);
});

it("S12-A17 a drag during the renders never draws a main frame, the panes say Updating and fill again after the drag", async () => {
  let resolveFirst: (b: ArrayBuffer) => void = () => {};
  let n = 0;
  const answer = async (req: Parameters<typeof distinct>[0]) =>
    ++n === 1 ? new Promise<ArrayBuffer>((r) => (resolveFirst = r)) : distinct(req);
  const m = await mountPanel({ answers: { previewExplain: answer } });
  vi.useFakeTimers();
  fireEvent.click(screen.getByRole("button", { name: "Explain Exposure" }));
  await advance(0); // the first render is asked for and stays in flight
  const s = slider("Exposure");
  fireEvent.pointerDown(s);
  for (let v = 1; v <= 30; v++) fireEvent.change(s, { target: { value: String(v / 20) } });
  expect(within(screen.getByRole("dialog", { name: "About Exposure" })).getAllByText(/Updating…/).length).toBeGreaterThan(0);
  fireEvent.pointerUp(s);
  await advance(EXPLAIN_QUIET + 1000);
  expect(frames()).toHaveLength(2);
  expect(screen.queryByText(/Updating…/)).toBeNull();
  expect(m.named("previewRender")).toHaveLength(0);
  resolveFirst(distinct({ session: 1, request_id: 1, doc_json: "{}", view: { fit: { w: 480, h: 320 } } }) as never); // a late answer is ignored
  await settle();
  expect(frames()).toHaveLength(2);
});

it("S12-A17 a superseded pane shows Updating and asks again once things are quiet", async () => {
  let n = 0;
  const answer = async (req: Parameters<typeof distinct>[0]) => {
    if (++n === 1) throw { code: "E_PREVIEW_SUPERSEDED", message: "" };
    return distinct(req);
  };
  await mountPanel({ answers: { previewExplain: answer } });
  vi.useFakeTimers();
  fireEvent.click(screen.getByRole("button", { name: "Explain Exposure" }));
  await advance(0);
  expect(screen.getAllByText(/Updating…/).length).toBeGreaterThan(0);
  expect(frames()).toHaveLength(0);
  await advance(EXPLAIN_QUIET + 1000);
  expect(frames()).toHaveLength(2);
});

const EXPLAIN_QUIET = 250;
