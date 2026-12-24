/** When the next page of a held key is due. The app sets the pace and ignores the key repeat of the system. */
export class Pace {
  #due: number;
  #ms: number;

  constructor(now: number, pagesPerSecond: number) {
    this.#due = now;
    this.#ms = 1000 / pagesPerSecond;
  }

  isDue(now: number) {
    return now >= this.#due;
  }

  /** `pages` were just shown. A short delay is made up for, a long one is not. */
  shown(now: number, pages: number) {
    this.#due = Math.max(this.#due + pages * this.#ms, now - 100);
  }
}
