import { send } from "./api.ts";

export type Queue = ReturnType<typeof queue>;

/**
 * Stores changed values one after another, so that the last of several quick changes is also the last one stored.
 * `stored` gets every answer. `done` is called when nothing waits any more, with the last problem since then.
 */
export function queue<Answer extends object>(
  path: string, stored: (answer: Answer, key: string, value: unknown) => void, done: (problem?: Error) => void,
) {
  /** Changes without an answer yet. `undefined` goes back to the default, or for a book to the global value. */
  const waiting = new Map<string, unknown>();
  let timer: ReturnType<typeof setTimeout> | undefined, storing = Promise.resolve(), problem: Error | undefined, closed = false;

  async function store() {
    if (!waiting.size) return;
    // Also visits what is added meanwhile. A value that changes while it is sent waits for the next turn.
    for (const [key, value] of waiting) {
      const to = `${path}/${key}`;
      const answer = await (value === undefined ? send<Answer>("DELETE", to) : send<Answer>("PUT", to, value))
        .catch((e: Error) => { problem = e; });
      if (waiting.get(key) === value) waiting.delete(key);
      if (answer && !closed) stored(answer, key, value);
    }
    if (waiting.size || closed) return;
    done(problem);
    problem = undefined;
  }

  function flush() {
    clearTimeout(timer);
    return (storing = storing.then(store));
  }

  return {
    waiting: waiting as ReadonlyMap<string, unknown>,
    /** `pause` is the time without a further change before it is stored, in ms. */
    change(key: string, value: unknown, pause = 0) {
      waiting.set(key, value);
      clearTimeout(timer);
      timer = setTimeout(flush, pause);
    },
    flush,
    /** Stores what still waits, without a word to a screen that is gone. */
    close() {
      closed = true;
      void flush();
    },
  };
}
