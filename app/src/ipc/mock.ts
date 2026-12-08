// SPDX-License-Identifier: GPL-3.0-or-later
// Typed mock of the generated wrapper layer (src/bindings/commands.ts) for Vitest component tests (S11 item 10).
// A command without an answer rejects, so a test never silently calls something it did not set up.
// A test that renders <App/> passes Start only if `libraryMigrateV1` answers and a `migrate` `job_done` follows
// (see the setup in App.test.tsx); without it Start shows its error card.
import type { Commands, EventMap } from "../bindings/commands";

export interface Call {
  name: keyof Commands;
  args: unknown[];
}

export interface CommandsMock {
  commands: Commands;
  calls: Call[];
}

type AnyAnswer = (...args: unknown[]) => Promise<unknown>;

export function createCommandsMock(answers: Partial<Commands> = {}): CommandsMock {
  const calls: Call[] = [];
  const commands = new Proxy(answers, {
    get(target, name) {
      if (typeof name !== "string") return undefined;
      return (...args: unknown[]) => {
        calls.push({ name: name as keyof Commands, args });
        const answer = (target as Record<string, AnyAnswer | undefined>)[name];
        return answer ? answer(...args) : Promise.reject(new Error(`mock: no answer set for ${name}`));
      };
    },
  }) as Commands;
  return { commands, calls };
}

type Handler<K extends keyof EventMap> = (payload: EventMap[K]) => void;

/** The events (S09 §3.5) as a plain emitter: `on` is what `listen` is in the app, `emit` is the core. */
export function createEventsMock() {
  const handlers = new Map<keyof EventMap, Set<Handler<keyof EventMap>>>();
  return {
    on<K extends keyof EventMap>(name: K, handler: Handler<K>): () => void {
      const set = handlers.get(name) ?? new Set();
      set.add(handler as Handler<keyof EventMap>);
      handlers.set(name, set);
      return () => set.delete(handler as Handler<keyof EventMap>);
    },
    emit<K extends keyof EventMap>(name: K, payload: EventMap[K]): void {
      handlers.get(name)?.forEach((h) => h(payload));
    },
  };
}
