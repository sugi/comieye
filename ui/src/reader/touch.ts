import type { ReaderPart } from "./parts.ts";
import type { Reader } from "./reader.ts";

/** A finger that moves less than this is a tap, in CSS pixels. */
const STILL = 10;
const SWIPE = 40;
/** A longer press does nothing. */
const TAP_MS = 500;

interface Gesture { x: number; y: number; startX: number; at: number; kind: "tap" | "swipe" | "scroll" }

/** Taps and swipes. A tap on the left or right third moves on in that direction, a tap between them shows the toolbar. */
export class TouchPart implements ReaderPart {
  #reader: Reader;
  #gesture: Gesture | null = null;
  #ended = new AbortController();

  constructor(reader: Reader) {
    this.#reader = reader;
    const root = reader.element, options = { signal: this.#ended.signal, passive: false };
    root.addEventListener("touchstart", (e) => this.#start(e), options);
    root.addEventListener("touchmove", (e) => this.#move(e), options);
    root.addEventListener("touchend", (e) => this.#end(e), options);
    root.addEventListener("touchcancel", () => { this.#gesture = null; }, options);
    root.addEventListener("contextmenu", (e) => { if ((e as PointerEvent).pointerType === "touch") e.preventDefault(); }, options);
  }

  close() {
    this.#ended.abort();
  }

  #start(e: TouchEvent) {
    this.#gesture = null;
    if (e.touches.length > 1 || (e.target as Element).closest(".bar, .panel, a")) return;
    const { clientX: x, clientY: y } = e.touches[0]!;
    this.#gesture = { x, y, startX: x, at: e.timeStamp, kind: "tap" };
  }

  #move(e: TouchEvent) {
    const g = this.#gesture;
    if (!g) return;
    if (e.cancelable) e.preventDefault();
    const { clientX: x, clientY: y } = e.touches[0]!, dx = g.x - x, dy = g.y - y, r = devicePixelRatio;
    if (g.kind === "tap") {
      if (Math.hypot(dx, dy) < STILL) return;
      g.kind = Math.abs(dx) > Math.abs(dy) && !this.#reader.canScroll(dx * r) ? "swipe" : "scroll";
    }
    if (g.kind === "swipe") return;
    this.#reader.scrollBy(dx * r, dy * r);
    Object.assign(g, { x, y });
  }

  #end(e: TouchEvent) {
    const g = this.#gesture;
    this.#gesture = null;
    if (!g) return;
    // Otherwise the browser also sends mouse events, which would show the toolbar.
    if (e.cancelable) e.preventDefault();
    const { rtl } = this.#reader.settings;
    if (g.kind === "swipe") {
      const moved = e.changedTouches[0]!.clientX - g.startX;
      // The next page of a right-to-left book lies on the left, and is pulled in to the right.
      if (Math.abs(moved) >= SWIPE) this.#reader.turn(moved > 0 === rtl);
    } else if (g.kind === "tap" && e.timeStamp - g.at < TAP_MS) {
      const box = this.#reader.element.getBoundingClientRect(), third = Math.floor((g.x - box.left) / box.width * 3);
      if (third === 1) this.#reader.toggleToolbar();
      else this.#reader.step(third < 1 === rtl);
    }
  }
}
