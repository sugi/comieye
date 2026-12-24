const FIRST_MS = 500;

/** Repeats something that failed, after a delay that doubles each time. */
export class Retry {
  #act: () => void;
  #ms = FIRST_MS;
  /** 0 while nothing waits to be repeated. */
  #timer = 0;

  constructor(act: () => void) {
    this.#act = act;
  }

  failed() {
    clearTimeout(this.#timer);
    this.#timer = window.setTimeout(() => { this.#timer = 0; this.#act(); }, this.#ms);
    this.#ms *= 2;
  }

  /** Ends the delay, if there is one. */
  now() {
    if (!this.#timer) return;
    this.reset();
    this.#act();
  }

  reset() {
    clearTimeout(this.#timer);
    this.#timer = 0;
    this.#ms = FIRST_MS;
  }
}
