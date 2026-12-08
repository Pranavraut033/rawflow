// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, it } from "vitest";
import type { IpcError } from "../bindings/IpcError";
import type { JobDone } from "../bindings/JobDone";
import type { JobFailed } from "../bindings/JobFailed";
import { JobWatch } from "./jobs";

const done = (job: number) => ({ kind: "ensure_hashed", job, result: { kind: "ensure_hashed", value: `h${job}` } }) as JobDone;
const err: IpcError = { code: "E_FILE_UNREADABLE", message: "no", detail: null };
const failed = (job: number) => ({ kind: "ensure_hashed", job, error: err }) as JobFailed;

it("done before wait", async () => {
  const w = new JobWatch();
  w.done(done(1));
  expect((await w.wait(1)).job).toBe(1);
});

it("failed before wait rejects with the error", async () => {
  const w = new JobWatch();
  w.failed(failed(2));
  await expect(w.wait(2)).rejects.toBe(err);
});

it("wait before done", async () => {
  const w = new JobWatch();
  const p = w.wait(3);
  w.done(done(3));
  expect((await p).job).toBe(3);
});

it("S09-A39 job_done before the command answers is applied when the id arrives", async () => {
  const w = new JobWatch();
  w.done(done(9)); // the event comes first
  const id = await Promise.resolve(9); // then the command answers with the id
  expect((await w.wait(id)).job).toBe(9);
  // A job that ended is not kept for a second waiter.
  let again = false;
  void w.wait(9).then(() => (again = true));
  await Promise.resolve();
  expect(again).toBe(false);
});

it("keeps only the newest 64 finished jobs", async () => {
  const w = new JobWatch();
  for (let i = 0; i < 70; i++) w.done(done(i));
  const lost = w.wait(0);
  w.done(done(0)); // the oldest was dropped, so this wait is still open until now
  expect((await lost).job).toBe(0);
  expect((await w.wait(69)).job).toBe(69);
});

it("nextDone resolves on the next end, also one that already happened since the mark", async () => {
  const w = new JobWatch();
  const mark = w.count;
  const p = w.nextDone(mark);
  w.failed(failed(5));
  await p;
  await w.nextDone(mark); // an end since the mark: no hang
  let resolved = false;
  const later = w.nextDone().then(() => (resolved = true));
  await Promise.resolve();
  expect(resolved).toBe(false);
  w.done(done(6));
  await later;
});
