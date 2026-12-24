const READ_MS = 1000;
/** Without input for this long, nobody is reading. */
const IDLE_MS = 3 * 60_000;

/** Adds up what was read in one session. Every call passes the time, and `held` while a held key turns pages. */
export class Tally {
  readonly pages = new Set<number>();
  activeMs = 0;
  /** The pages on screen, and since when. */
  #screen = new Map<number, number>();
  #counted: number;
  #input: number;
  #visible = true;

  constructor(now: number) {
    this.#counted = this.#input = now;
  }

  /** Counts the time up to `now`. */
  advance(now: number, held = false) {
    if (this.#visible) {
      this.activeMs += Math.max(0, Math.min(now, this.#input + IDLE_MS) - this.#counted);
      if (!held) for (const [page, since] of this.#screen) if (now - since >= READ_MS) this.pages.add(page);
    }
    this.#counted = now;
  }

  input(now: number, held = false) {
    this.advance(now, held);
    this.#input = now;
  }

  show(pages: number[], now: number, held = false) {
    this.advance(now, held);
    this.#screen = new Map(pages.map((p) => [p, this.#screen.get(p) ?? now]));
  }

  setVisible(visible: boolean, now: number) {
    this.advance(now);
    this.#visible = visible;
    if (!visible) return;
    this.#input = now;
    for (const p of this.#screen.keys()) this.#screen.set(p, now);
  }
}
