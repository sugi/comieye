/**
 * Lowers size and quality of the pages when the network is slower than the reader, and raises them again.
 *
 * Only waiting inside a page is measured. Waiting for its first bytes can also mean that the server is preparing it.
 */

export interface Level { scale: number; quality: number }

/** `share` is the size in bytes compared with full quality, measured with the pages of `testbooks bench`. */
const LEVELS: (Level & { share: number })[] = [
  { scale: 1, quality: 90, share: 1 },
  { scale: 1, quality: 75, share: 0.67 },
  { scale: 0.75, quality: 70, share: 0.36 },
  { scale: 0.5, quality: 65, share: 0.15 },
  { scale: 0.35, quality: 60, share: 0.07 },
];

/** Bytes that arrived, and the time in ms spent waiting for them. */
export interface Transfer { bytes: number; ms: number }

/** Pages looked back at, and the waiting time in them that is needed for a decision. */
const PAGES = 10, ENOUGH_MS = 150;
/** The rest of a page is not awaited when it would take longer than this. */
const LONG_REST_MS = 300;
/** Until some pages were turned, the reader is expected to take this long for each. */
const FIRST_PACE_MS = 1000, TURNS = 4;
/** A better level must fit with this much room, so that it does not switch back and forth. */
const ROOM = 0.7;

export const isLoopback = (host: string) => host === "localhost" || host === "[::1]" || host.startsWith("127.");

export interface NetworkOptions {
  /** The shortest time in which units are turned, in ms. */
  shortest(): number;
  /** Called after the level has changed. */
  changed(): void;
  now?(): number;
}

export class Network {
  /** The next book starts with the level of the last one. */
  static kept = 0;
  #o: NetworkOptions;
  #level = Network.kept;
  #page: Transfer = { bytes: 0, ms: 0 };
  #pages: (Transfer & { size: number })[] = [];
  #turns: number[];

  constructor(options: NetworkOptions) {
    this.#o = options;
    this.#turns = Array.from({ length: TURNS }, (_, i) => this.#now() - (TURNS - i) * FIRST_PACE_MS);
  }

  /** What to ask the server for. */
  get level(): Level {
    const { scale, quality } = LEVELS[this.#level]!;
    return { scale, quality };
  }

  turned() {
    this.#turns.push(this.#now());
    this.#turns.shift();
  }

  /** A part arrived that is not the first one of its page. `left` bytes of the page are missing. */
  received(bytes: number, ms: number, left: number) {
    const p = this.#page;
    p.bytes += bytes;
    p.ms += ms;
    const speed = p.bytes / p.ms;
    if (p.ms >= ENOUGH_MS && left / speed > LONG_REST_MS) this.#lowerIfLate(p.bytes + left, speed);
  }

  /** A page of `size` bytes is complete. */
  finished(size: number) {
    this.#pages = [...this.#pages, { ...this.#page, size }].slice(-PAGES);
    this.#page = { bytes: 0, ms: 0 };
    const sum = (f: (t: Transfer & { size: number }) => number) => this.#pages.reduce((a, p) => a + f(p), 0);
    const ms = sum((p) => p.ms);
    if (ms >= ENOUGH_MS) this.#lowerIfLate(sum((p) => p.size) / this.#pages.length, sum((p) => p.bytes) / ms);
  }

  /** The page on screen was loaded once more in full quality. Goes up by one level at most. */
  sharpened(size: number, t: Transfer) {
    const better = LEVELS[this.#level - 1];
    if (better && size * better.share * t.ms <= ROOM * this.#time() * t.bytes) this.#set(this.#level - 1);
  }

  #now() {
    return this.#o.now?.() ?? performance.now();
  }

  /** Time in ms that one unit may take. Half of the usual time between turns leaves room for the look-ahead. */
  #time() {
    return Math.max((this.#now() - this.#turns[0]!) / TURNS / 2, this.#o.shortest());
  }

  #lowerIfLate(size: number, speed: number) {
    const full = size / LEVELS[this.#level]!.share, time = this.#time();
    if (size / speed <= time || this.#level === LEVELS.length - 1) return;
    const fits = LEVELS.findIndex((l, i) => i > this.#level && full * l.share / speed <= time);
    this.#set(fits < 0 ? LEVELS.length - 1 : fits);
  }

  #set(level: number) {
    this.#level = Network.kept = level;
    this.#pages = [];
    this.#page = { bytes: 0, ms: 0 };
    this.#o.changed();
  }
}
