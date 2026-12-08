// SPDX-License-Identifier: GPL-3.0-or-later
import type { IpcError } from "../bindings/IpcError";
import type { JobDone } from "../bindings/JobDone";
import type { JobFailed } from "../bindings/JobFailed";

type Outcome = JobDone | JobFailed;

/** Rejects with the signal's reason when it aborts; passes `p` through without a signal. */
export function abortable<T>(p: Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) return p;
  return new Promise((resolve, reject) => {
    if (signal.aborted) return reject(signal.reason);
    signal.addEventListener("abort", () => reject(signal.reason), { once: true });
    p.then(resolve, reject);
  });
}

/**
 * Lets a caller await one job's end. The event can arrive before the command that started the job
 * has answered with its id, so finished jobs are kept until someone asks (the newest 64).
 */
export class JobWatch {
  private finished = new Map<number, Outcome>();
  private waiters = new Map<number, Array<(o: Outcome) => void>>();
  private anyDone: Array<() => void> = [];
  private ended = 0;

  /** How many jobs have ended so far; take it before a command, hand it to `nextDone`. */
  get count(): number {
    return this.ended;
  }

  done(d: JobDone) {
    this.settle(d.job, d);
  }

  failed(f: JobFailed) {
    this.settle(f.job, f);
  }

  /** Resolves with the result, rejects with the job's `IpcError`. */
  wait(job: number): Promise<JobDone> {
    return new Promise((resolve, reject) => {
      const take = (o: Outcome) => ("error" in o ? reject(o.error satisfies IpcError) : resolve(o));
      const known = this.finished.get(job);
      if (known) {
        this.finished.delete(job);
        take(known);
      } else {
        this.waiters.set(job, [...(this.waiters.get(job) ?? []), take]);
      }
    });
  }

  /** Resolves when a job has ended since `since` (E_JOB_BUSY: wait, then try again). */
  nextDone(since: number = this.ended): Promise<void> {
    if (this.ended > since) return Promise.resolve();
    return new Promise((resolve) => this.anyDone.push(resolve));
  }

  private settle(job: number, o: Outcome) {
    this.ended++;
    const ws = this.waiters.get(job);
    if (ws) {
      this.waiters.delete(job);
      ws.forEach((w) => w(o));
    } else {
      this.finished.set(job, o);
      if (this.finished.size > 64) this.finished.delete(this.finished.keys().next().value as number);
    }
    const any = this.anyDone;
    this.anyDone = [];
    any.forEach((f) => f());
  }
}
