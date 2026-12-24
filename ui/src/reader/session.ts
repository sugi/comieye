import { send, type Session } from "../api.ts";
import type { ReaderPart } from "./parts.ts";
import type { Reader } from "./reader.ts";
import { Tally } from "./tally.ts";

const TICK_MS = 250;
/** Reported once no page was turned for `QUIET_MS`, or after `LONGEST_MS` of turning without such a pause. */
const QUIET_MS = 1000, LONGEST_MS = 5000;
const RETRY_MS = 5000;
/** Active time alone is reported in steps of this size, and in smaller ones when the reader closes. */
const ACTIVE_STEP_MS = 30_000, LAST_STEP_MS = 1000;
/** The first page turned after this long without input starts a new session. */
const BREAK_MS = 30 * 60_000;

const INPUTS = ["keydown", "pointerdown", "pointermove", "wheel"];

/** The totals of a session. A late or repeated report does no harm. */
interface Report {
  started_at: number;
  page: number;
  turned_ms: number;
  pages_read: number;
  active_ms: number;
  finished: boolean;
}

/** Reports the position and what was read. */
export class SessionPart implements ReaderPart {
  #reader: Reader;
  #session: Session;
  #opened = Date.now();
  #tally = new Tally(this.#opened);
  #page: number;
  #turnedMs = 0;
  #shownAt = 0;
  #unsentSince = 0;
  #sent: Report;
  #retryAt = 0;
  #lastInput = this.#opened;
  #returned = false;
  #ended = new AbortController();

  constructor(reader: Reader) {
    this.#reader = reader;
    this.#session = reader.book.session;
    this.#page = reader.book.start;
    this.#sent = this.#report();
    if (document.hidden) this.#tally.setVisible(false, this.#opened);

    const { signal } = this.#ended;
    // Before the reader acts on a key, so that the page that was on screen until then still counts.
    for (const type of INPUTS) addEventListener(type, () => this.#onInput(), { signal, capture: true, passive: true });
    document.addEventListener("visibilitychange", () => {
      this.#tally.setVisible(!document.hidden, Date.now());
      if (document.hidden) this.#send(LAST_STEP_MS);
    }, { signal });
    addEventListener("pagehide", () => this.#finish(), { signal });
    const timer = setInterval(() => this.#tick(), TICK_MS);
    signal.addEventListener("abort", () => clearInterval(timer));
  }

  shown(pages: number[]) {
    const now = Date.now(), last = this.#reader.book.pages - 1;
    const page = pages.includes(last) ? last : Math.min(...pages);
    if (this.#returned && page !== this.#page) this.#beginAnother(now);
    this.#tally.show(pages, now, this.#reader.holding);
    this.#shownAt = now;
    if (page === this.#page) return;
    if (this.#page === this.#sent.page) this.#unsentSince = now;
    this.#page = page;
    this.#turnedMs = Math.max(this.#turnedMs, now - this.#opened);
  }

  close() {
    this.#finish();
    this.#ended.abort();
  }

  #onInput() {
    const now = Date.now();
    this.#returned ||= now - this.#lastInput > BREAK_MS;
    this.#lastInput = now;
    this.#tally.input(now, this.#reader.holding);
  }

  #tick() {
    const now = Date.now();
    this.#tally.advance(now, this.#reader.holding);
    const turning = now - this.#shownAt < QUIET_MS && now - this.#unsentSince < LONGEST_MS;
    if (!turning && now >= this.#retryAt) this.#send(ACTIVE_STEP_MS);
  }

  #finish() {
    this.#tally.advance(Date.now(), this.#reader.holding);
    this.#send(LAST_STEP_MS);
  }

  #beginAnother(now: number) {
    this.#finish();
    // The server made the first id at random, so the numbers after it are free.
    this.#session = { id: this.#session.id + 1, started_at: this.#session.started_at + now - this.#opened };
    this.#opened = now;
    this.#tally = new Tally(now);
    this.#turnedMs = 0;
    this.#returned = false;
    this.#sent = this.#report();
  }

  #report(): Report {
    const { pages, activeMs } = this.#tally;
    return { started_at: this.#session.started_at, page: this.#page, turned_ms: this.#turnedMs, pages_read: pages.size,
      active_ms: activeMs, finished: pages.has(this.#reader.book.pages - 1) };
  }

  #send(step: number) {
    const before = this.#sent, session = this.#session, r = this.#report();
    if (r.page === before.page && r.pages_read === before.pages_read && r.active_ms - before.active_ms < step) return;
    this.#sent = r;
    send("PUT", `/books/${this.#reader.book.id}/sessions/${session.id}`, r).catch(() => {
      if (this.#session === session) this.#sent = before;
      this.#retryAt = Date.now() + RETRY_MS;
    });
  }
}
