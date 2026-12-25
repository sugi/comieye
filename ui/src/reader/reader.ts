import { get, send, stream, type Fit, type Opened, type Placed } from "../api.ts";
import { bench } from "../bench.ts";
import { el } from "../dom.ts";
import { answer, t } from "../i18n.ts";
import { Decoder } from "./decoder.ts";
import { Pace } from "./hold.ts";
import { finder } from "./keys.ts";
import { FrameReader } from "./frames.ts";
import { Loader, type Ready } from "./loader.ts";
import { isBrowserFullScreen, leaveFullScreen, toggleFullScreen } from "./full-screen.ts";
import { isLoopback, Network } from "./network.ts";
import { parts, type ReaderPart } from "./parts.ts";
import { Retry } from "./retry.ts";
import { advance, clamp, offsetAt, partOf, place, start, type Offset, type Size } from "./scroll.ts";
import { Toolbar } from "./toolbar.ts";

export interface ViewSettings {
  fit: Fit;
  upscale: boolean;
  spread: boolean;
  shift: boolean;
  rtl: boolean;
  pagesPerSecond: number;
}

const HOLD_MS = 300;
const NONE: Size = { w: 0, h: 0 };
/** The reader rests on a page after this time. */
const REST_MS = 300;

export class Reader {
  settings: ViewSettings;
  book: Opened;
  /** A page of the unit that is on screen, or will be once it is ready. Only a move changes it, not another pairing. */
  page = 0;

  element: HTMLElement;
  #canvas = el("canvas");
  #context = this.#canvas.getContext("bitmaprenderer")!;
  #stage = el("div", { className: "stage" }, this.#canvas);
  /** On screen exactly while something that the reader waits for could not be loaded. */
  #notice = el("p", { className: "notice", hidden: true });
  #retry = new Retry(() => this.#load());
  #toolbar: Toolbar;
  #decoder = new Decoder();
  #loader: Loader;
  #network: Network | null = null;
  /** Ends the loading of a better image for the page on screen. */
  #sharper: AbortController | null = null;
  #ended = new AbortController();

  #units: number[][] = [];
  #complete = false;
  /** Key presses that wait for the next part of the list of units. `null` when nothing waits for it. */
  #queued: (() => void)[] | null = [];
  /** `null` when the list is complete, and after a failure. */
  #listing: AbortController | null = null;
  /** The unit on screen, and the one that will be on screen once it is ready. */
  #shown = -1;
  #target = 0;
  #forward = true;
  #enterAtEnd = false;
  /** Quarter turns to the right by page. They end with the reader. */
  #turned = new Map<number, number>();
  /** The unit is prepared again and keeps this place, given as parts of the way through the page. */
  #kept: Offset | null = null;

  #view: Size = NONE;
  #size: Size = NONE;
  #offset: Offset = { x: 0, y: 0 };
  #wheel = 0;
  #hold: { key: string; timer: number; frame: number } | null = null;
  #actionOf: ReturnType<typeof finder>;
  #waiting = new Set<() => void>();
  #parts: ReaderPart[] = [];

  constructor(root: HTMLElement, book: Opened) {
    this.element = root;
    this.book = book;
    this.#actionOf = finder(book.keys);
    this.page = Math.min(book.start, book.pages - 1);
    const { view, reading } = book.settings;
    this.settings = { fit: view.fit, upscale: view.allow_upscale, spread: view.spread, shift: view.shift,
      rtl: view.direction === "rtl", pagesPerSecond: reading.pages_per_second };
    if (!isLoopback(location.hostname)) {
      this.#network = new Network({
        shortest: () => 1000 * (this.#units[this.#target]?.length ?? 1) / this.settings.pagesPerSecond,
        changed: () => this.#loader.restart(),
      });
    }
    const prepared = reading.prepared_mb * 2 ** 20;
    this.#loader = new Loader({
      open: (unit, forward, signal) => stream(this.#streamPath(unit, forward, this.#network?.level), signal),
      decode: (image) => this.#decoder.decode(image),
      changed: (e) => (e ? this.#fail(e) : this.#showIfReady()),
      ahead: 4,
      keep: prepared / 4,
      decoded: prepared * 3 / 4,
      idle: 10_000,
      ...(this.#network && { network: this.#network }),
    });
    const { signal } = this.#ended;
    this.#toolbar = new Toolbar(this, signal);
    root.classList.add("reader");
    root.append(this.#stage, this.#notice, this.#toolbar.element);

    addEventListener("keydown", (e) => this.#keyDown(e), { signal });
    addEventListener("keyup", (e) => { if (e.code === this.#hold?.key) this.#release(); }, { signal });
    addEventListener("blur", () => this.#release(), { signal });
    root.addEventListener("wheel", (e) => this.#onWheel(e), { signal, passive: false });
    this.#parts = parts.map((make) => make(this));
    for (const p of this.#parts) if (p.panel) this.#toolbar.addPanel(p.panel);
    this.#watchSize();
  }

  close() {
    for (const p of this.#parts) p.close?.();
    this.#release();
    this.#ended.abort();
    this.#retry.reset();
    this.#listing?.abort();
    this.#sharper?.abort();
    this.#loader.reset();
    this.#decoder.close();
    this.element.classList.remove("reader", "active");
    leaveFullScreen();
  }

  /** A key is held down to turn pages. */
  get holding() {
    return this.#hold !== null;
  }

  /** Changes how pages are shown and keeps the current page on screen. */
  change(settings: Partial<ViewSettings>) {
    Object.assign(this.settings, settings);
    this.#toolbar.update();
    this.#kept = null;
    this.#prepareAgain("spread" in settings || "shift" in settings);
    for (const p of this.#parts) p.changed?.(settings);
  }

  /** Prepares the pages again after something changed that the server applies, such as image adjustments. */
  refresh() {
    this.#keepPlace();
    this.#prepareAgain(false);
  }

  setFit(fit: Fit) {
    if (fit !== this.settings.fit) this.change({ fit });
  }

  /** Turns what is on screen to the right. A spread turns as one. */
  rotate() {
    const pages = this.#units[this.#target];
    if (!pages || this.#queued) return;
    const turns = ((pages.map((p) => this.#turned.get(p)).find(Boolean) ?? 0) + 1) % 4;
    for (const p of pages) this.#turned.delete(p);
    if (turns) this.#turned.set(pages[0]!, turns);
    this.#kept = null;
    this.#prepareAgain(false);
  }

  goTo(page: number) {
    const to = Math.min(Math.max(page, 0), this.book.pages - 1), unit = this.#unitOf(to);
    // A jump replaces what was waiting.
    this.#queued = unit < 0 ? [() => this.goTo(page)] : null;
    if (unit >= 0) this.#move(unit, to, true, false);
    else this.#load();
  }

  /** Shows the next part of a page that is larger than the window, and turns the page at its end. */
  step(forward: boolean) {
    if (this.#queued && !this.#hasFailed) return void this.#queued.push(() => this.step(forward));
    const moved = this.#target === this.#shown
      ? advance(this.#offset, this.#size, this.#view, this.settings.rtl, forward) : null;
    if (moved) this.#scroll(moved);
    else this.turn(forward, !forward);
  }

  turn(forward: boolean, enterAtEnd = false) {
    // Otherwise the page that could not be loaded would be skipped.
    if (this.#hasFailed && (this.#queued || forward === this.#forward)) return this.#retry.now();
    if (this.#queued) return void this.#queued.push(() => this.turn(forward, enterAtEnd));
    const next = this.#target + (forward ? 1 : -1);
    if (next >= 0 && next < this.#units.length) this.#move(next, this.#units[next]![0]!, forward, enterAtEnd);
    else if (forward && !this.#complete) {
      this.#queued = [() => this.turn(forward, enterAtEnd)];
      this.#load();
    }
  }

  /** Whether the page goes on to the left (below 0) or right, outside the window. */
  canScroll(dx: number) {
    return clamp({ x: this.#offset.x + Math.sign(dx), y: 0 }, this.#size, this.#view).x !== this.#offset.x;
  }

  /** In screen pixels. */
  scrollBy(dx: number, dy: number) {
    this.#scroll({ x: this.#offset.x + dx, y: this.#offset.y + dy });
  }

  toggleToolbar() {
    this.#toolbar.toggle();
  }

  #move(unit: number, page: number, forward: boolean, enterAtEnd: boolean) {
    this.page = page;
    this.#kept = null;
    this.#aim(unit, forward, enterAtEnd);
  }

  /** Shows a unit as soon as it is ready. */
  #aim(unit: number, forward: boolean, enterAtEnd: boolean) {
    this.#sharper?.abort();
    this.#target = unit;
    this.#enterAtEnd = enterAtEnd;
    this.#endFailure();
    this.#look(forward);
    this.#showIfReady();
  }

  /** Loads the pages from the present one on, in one direction. */
  #look(forward: boolean) {
    this.#forward = forward;
    this.#loader.move(this.#target, forward, this.#units.length);
  }

  #unitOf(page: number) {
    return this.#units.findIndex((u) => u.includes(page));
  }

  #streamPath(unit: number, forward: boolean, more: object = {}) {
    const { fit, upscale, spread, shift, rtl } = this.settings, { w, h } = this.#view;
    const q = { w, h, fit, upscale, spread, shift, rtl, unit, forward,
      ...(this.#turned.size && { turned: [...this.#turned].map(([page, turns]) => `${page}:${turns}`).join() }), ...more };
    return `/books/${this.book.id}/stream?${new URLSearchParams(Object.entries(q).map(([k, v]) => [k, String(v)]))}`;
  }

  #watchSize() {
    let timer = 0;
    // Exact also on scaled desktops, where the window size in CSS pixels is rounded. Safari does not have it.
    const isExact = "devicePixelContentBoxSize" in ResizeObserverEntry.prototype;
    const observer = new ResizeObserver(([e]) => {
      const box = (isExact ? e!.devicePixelContentBoxSize : e!.contentBoxSize)[0]!, r = isExact ? 1 : devicePixelRatio;
      const view = { w: Math.round(box.inlineSize * r), h: Math.round(box.blockSize * r) };
      if (!view.w || !view.h || (view.w === this.#view.w && view.h === this.#view.h)) return;
      const first = this.#view === NONE;
      this.#keepPlace();
      this.#view = view;
      this.#draw();
      clearTimeout(timer);
      timer = window.setTimeout(() => { this.#keepPlace(); this.#prepareAgain(first); }, first ? 0 : 150);
    });
    observer.observe(this.element, { box: isExact ? "device-pixel-content-box" : "content-box" });
    this.#ended.signal.addEventListener("abort", () => { observer.disconnect(); clearTimeout(timer); });
  }

  #prepareAgain(pairing: boolean) {
    if (this.#view === NONE) return;
    this.#sharper?.abort();
    this.#loader.reset();
    this.#shown = -1;
    if (!pairing && !this.#queued) return this.#aim(this.#unitOf(this.page), true, false);
    this.#listing?.abort();
    this.#listing = null;
    this.#units = [];
    this.#complete = false;
    this.#queued ??= [];
    this.#endFailure();
    this.#load();
  }

  /** Loads what is missing. Does nothing where loading goes on already. */
  #load() {
    if (!this.#complete && !this.#listing) void this.#list();
    if (!this.#queued) this.#look(this.#forward);
  }

  /** Loads the rest of the list of units. While a solid archive is unpacked, the list arrives in parts. */
  async #list() {
    const listing = (this.#listing = new AbortController()), { spread, shift } = this.settings;
    try {
      while (!this.#complete) {
        const have = this.#units.length;
        const l = await get<{ units: number[][]; complete: boolean }>(
          `/books/${this.book.id}/units?spread=${spread}&shift=${shift}&have=${have}`, listing.signal);
        this.#units = l.units;
        this.#complete = l.complete;
        const unit = this.#unitOf(this.page);
        if (!this.#queued) this.#look(this.#forward);
        else if (unit >= 0) {
          const actions = this.#queued;
          this.#queued = null;
          this.#aim(unit, true, false);
          for (const act of actions) act();
        } else this.#endFailure();
      }
      this.#listing = null;
    } catch (e) {
      if (listing.signal.aborted) return;
      this.#listing = null;
      if (this.#queued) this.#fail(e as Error);
    }
  }

  #showIfReady() {
    for (const wake of this.#waiting) wake();
    if (this.#shown === this.#target) return;
    const r = this.#loader.take(this.#target);
    if (!r) return;
    const { header } = r;
    const first = this.#shown < 0;
    this.#shown = this.#target;
    this.#size = { w: header.w, h: header.h };
    this.#put(r);
    this.#endFailure();
    this.#offset = this.#kept ? offsetAt(this.#kept, this.#size, this.#view)
      : start(this.#size, this.#view, this.settings.rtl, !this.#enterAtEnd);
    this.#kept = null;
    this.#stage.querySelectorAll(".broken").forEach((e) => e.remove());
    this.#stage.append(...header.pages.filter((p) => p.error).map((p) => this.#broken(p)));
    this.#stage.dataset.pages = header.pages.map((p) => p.page).join(" ");
    this.#draw();
    this.#toolbar.update();
    for (const p of this.#parts) p.shown?.(header.pages.map((q) => q.page));
    this.#look(this.#forward);
    if (header.reduced) void this.#sharpen().catch(() => {});
    if (!bench) return;
    bench.onShown(this.#shown, header.pages, this.#canvas);
    if (first && this.#complete) this.#attachBench();
  }

  #put({ header, bitmap }: Ready) {
    const { width, height } = bitmap ?? { width: header.w, height: header.h };
    if (this.#canvas.width !== width || this.#canvas.height !== height) Object.assign(this.#canvas, { width, height });
    if (this.#network) this.#canvas.style.imageRendering = width === header.w ? "" : "auto";
    this.#context.transferFromImageBitmap(bitmap);
  }

  /** Loads the page on screen in full quality once the reader rests on it and the next pages are here. */
  async #sharpen() {
    const { signal } = (this.#sharper = new AbortController()), unit = this.#shown, t = { bytes: 0, ms: 0 };
    do await new Promise((ok) => setTimeout(ok, REST_MS));
    while (!signal.aborted && !this.#loader.isComplete);
    if (signal.aborted) return;
    const frames = new FrameReader(await stream(this.#streamPath(unit, true, { count: 1 }), signal),
      (bytes, ms) => { t.bytes += bytes; t.ms += ms; });
    const f = await frames.next();
    const bitmap = f && await this.#decoder.decode(f.image);
    if (!bitmap || signal.aborted) return bitmap?.close();
    this.#put({ header: f.header, bitmap });
    this.#loader.keep(f);
    this.#network?.sharpened(f.image.length, t);
  }

  #broken(p: Placed) {
    const e = el("div", { className: "broken" }, el("strong", {}, t("Page {page}", { page: p.page + 1 })), el("span", {}, answer(p.error!)));
    const px = (v: number) => `${v / devicePixelRatio}px`;
    Object.assign(e.style, { left: px(p.x), top: px(p.y), width: px(p.w), height: px(p.h) });
    return e;
  }

  #scroll(o: Offset) {
    this.#offset = o;
    this.#draw();
    if (this.#kept) this.#kept = this.#part();
  }

  #part() {
    return partOf(this.#offset, this.#size, this.#view, this.settings.rtl);
  }

  /** For the page on screen, before it is prepared in another way. */
  #keepPlace() {
    if (this.#shown === this.#target) this.#kept ??= this.#part();
  }

  /** Whole screen pixels keep a page in original size sharp. */
  #draw() {
    this.#offset = clamp(this.#offset, this.#size, this.#view);
    const at = place(this.#offset, this.#size, this.#view), r = devicePixelRatio;
    this.#stage.style.transform = `translate(${at.x / r}px, ${at.y / r}px)`;
    this.#canvas.style.width = `${this.#size.w / r}px`;
    this.#canvas.style.height = `${this.#size.h / r}px`;
  }

  /** Something that the reader waits for could not be loaded. */
  #fail(e: Error) {
    this.#notice.replaceChildren(e.message, el("br"), t("Trying again…"));
    this.#notice.hidden = false;
    this.#retry.failed();
  }

  get #hasFailed() {
    return !this.#notice.hidden;
  }

  #endFailure() {
    this.#notice.hidden = true;
    this.#retry.reset();
  }

  #keyDown(e: KeyboardEvent) {
    if (e.target instanceof HTMLElement && e.target.closest("input:not([type=range]), select, textarea") && !this.#toolbar.isClosedList(e.target)) return;
    const action = this.#actionOf(e);
    if (!action) return;
    const { rtl, upscale, spread, shift } = this.settings;
    const line = Math.round(this.#view.h / 10);
    const press = (forward: boolean, once: () => void) => {
      if (e.repeat || this.#hold?.key === e.code) return;
      once();
      this.#startHold(e.code, forward);
    };
    const once = (f: () => void) => { if (!e.repeat) f(); };
    switch (action) {
      case "forward": press(true, () => this.step(true)); break;
      case "back": press(false, () => this.step(false)); break;
      case "left": press(rtl, () => this.turn(rtl)); break;
      case "right": press(!rtl, () => this.turn(!rtl)); break;
      case "next_page": press(true, () => this.turn(true)); break;
      case "previous_page": press(false, () => this.turn(false)); break;
      case "scroll_down": this.#scroll({ ...this.#offset, y: this.#offset.y + line }); break;
      case "scroll_up": this.#scroll({ ...this.#offset, y: this.#offset.y - line }); break;
      case "first_page": once(() => this.goTo(0)); break;
      case "last_page": once(() => this.goTo(this.book.pages - 1)); break;
      case "fit_both": once(() => this.setFit("both")); break;
      case "fit_width": once(() => this.setFit("width")); break;
      case "fit_height": once(() => this.setFit("height")); break;
      case "fit_original": once(() => this.setFit("original")); break;
      case "enlarge": once(() => this.change({ upscale: !upscale })); break;
      case "spread": once(() => this.change({ spread: !spread })); break;
      case "shift_pairs": once(() => this.change({ shift: !shift })); break;
      case "direction": once(() => this.change({ rtl: !rtl })); break;
      case "rotate": once(() => this.rotate()); break;
      case "image_adjustments": case "book_settings": once(() => this.#toolbar.openPanel(action)); break;
      case "full_screen":
        if (!document.fullscreenEnabled || isBrowserFullScreen()) return;
        once(toggleFullScreen);
        break;
      case "library": once(() => { if (document.fullscreenElement) leaveFullScreen(); else location.hash = "#/"; }); break;
    }
    e.preventDefault();
  }

  #startHold(key: string, forward: boolean) {
    this.#release();
    const hold = { key, frame: 0, timer: 0 };
    this.#hold = hold;
    hold.timer = window.setTimeout(() => {
      const pace = new Pace(performance.now(), this.settings.pagesPerSecond);
      const frame = () => {
        hold.frame = requestAnimationFrame(frame);
        if (this.#queued) return;
        // The press may only have scrolled, and another change may have turned the look-ahead round.
        if (this.#forward !== forward) this.#look(forward);
        const now = performance.now(), next = this.#target + (forward ? 1 : -1);
        if (this.#target !== this.#shown || !pace.isDue(now) || !(this.#loader.has(next) || this.#isStuckBefore(next))) return;
        this.turn(forward);
        pace.shown(now, this.#units[next]?.length ?? 1);
      };
      frame();
    }, HOLD_MS);
  }

  /** Loading ended before this unit after a failure. It goes on once the reader waits for the unit. */
  #isStuckBefore(unit: number) {
    return unit < this.#units.length ? this.#loader.isStuckBefore(unit) : !this.#complete && !this.#listing;
  }

  #release() {
    if (!this.#hold) return;
    clearTimeout(this.#hold.timer);
    cancelAnimationFrame(this.#hold.frame);
    this.#hold = null;
  }

  #onWheel(e: WheelEvent) {
    if (e.ctrlKey) return;
    e.preventDefault();
    const notch = "wheelDeltaY" in e && (e.wheelDeltaY as number) % 120 === 0;
    const delta = e.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? e.deltaY : e.deltaY * 33;
    const moved = clamp({ x: this.#offset.x, y: this.#offset.y + delta * devicePixelRatio }, this.#size, this.#view);
    if (moved.y !== this.#offset.y) {
      this.#wheel = 0;
      return this.#scroll(moved);
    }
    this.#wheel += notch ? Math.sign(delta) * 100 : delta;
    if (Math.abs(this.#wheel) < 100) return;
    const forward = this.#wheel > 0;
    this.#wheel = 0;
    this.turn(forward, !forward);
  }

  #attachBench() {
    bench!.attach({
      units: this.#units,
      reset: () => this.#loader.reset(),
      prepare: async (unit) => {
        this.#loader.move(unit, true, this.#units.length);
        while (!this.#loader.has(unit)) await new Promise<void>((ok) => { this.#waiting.clear(); this.#waiting.add(ok); });
        this.#loader.take(unit)!.bitmap?.close();
        this.#loader.move(unit + 1, true, this.#units.length);
      },
    });
  }
}

export function readerScreen(root: HTMLElement, id: number): () => void {
  let reader: Reader | null = null, left = false;
  // The way back while there is no reader yet, and when the book cannot be opened.
  const escape = (e: KeyboardEvent) => { if (e.key === "Escape") location.hash = "#/"; };
  addEventListener("keydown", escape);
  send<Opened>("POST", `/books/${id}/open`).then((book) => {
    if (left) return;
    document.title = book.title;
    // The options of `bench/run` are in the address.
    const asked = new URLSearchParams(location.search), { view } = book.settings;
    if (asked.has("spread")) view.spread = true;
    if (asked.has("fit")) view.fit = asked.get("fit") as Fit;
    if (asked.has("enlarge")) view.allow_upscale = true;
    removeEventListener("keydown", escape);
    reader = new Reader(root, book);
  }).catch((e: Error) => {
    if (left) return;
    root.append(el("p", { className: "notice" }, e.message, el("br"), el("a", { href: "#/" }, t("Library (Esc)"))));
  });
  return () => {
    left = true;
    removeEventListener("keydown", escape);
    document.title = "comieye";
    reader?.close();
  };
}
