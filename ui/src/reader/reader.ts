import { get, send, stream, type Fit, type Opened, type Placed } from "../api.ts";
import { bench } from "../bench.ts";
import { el } from "../dom.ts";
import { Decoder } from "./decoder.ts";
import { Pace } from "./hold.ts";
import { FrameReader } from "./frames.ts";
import { Loader, type Ready } from "./loader.ts";
import { isLoopback, Network } from "./network.ts";
import { parts, type ReaderPart } from "./parts.ts";
import { advance, clamp, place, start, type Offset, type Size } from "./scroll.ts";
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
const FITS: Fit[] = ["both", "width", "height", "original"];
const NONE: Size = { w: 0, h: 0 };
/** The reader rests on a page after this time. */
const REST_MS = 300;

export class Reader {
  settings: ViewSettings;
  book: Opened;
  /** First page of the unit that is on screen, or will be once it is ready. */
  page = 0;

  element: HTMLElement;
  #canvas = el("canvas");
  #context = this.#canvas.getContext("bitmaprenderer")!;
  #stage = el("div", { className: "stage" }, this.#canvas);
  #notice = el("p", { className: "notice", hidden: true });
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
  #listing = new AbortController();
  /** The unit on screen, and the one that will be on screen once it is ready. */
  #shown = -1;
  #target = 0;
  #forward = true;
  #enterAtEnd = false;
  /** The unit is prepared again and stays where it was scrolled to. */
  #stay = false;

  #view: Size = NONE;
  #size: Size = NONE;
  #offset: Offset = { x: 0, y: 0 };
  #wheel = 0;
  #hold: { key: string; timer: number; frame: number } | null = null;
  #waiting = new Set<() => void>();
  #parts: ReaderPart[] = [];

  constructor(root: HTMLElement, book: Opened) {
    this.element = root;
    this.book = book;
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
    this.#loader = new Loader({
      open: (unit, forward, signal) => stream(this.#streamPath(unit, forward, this.#network?.level), signal),
      decode: (image) => this.#decoder.decode(image),
      changed: (e) => (e ? this.#fail(e) : this.#showIfReady()),
      ahead: 4,
      keep: 64 << 20,
      idle: 10_000,
      ...(this.#network && { network: this.#network }),
    });
    this.#toolbar = new Toolbar(this);
    root.classList.add("reader");
    root.append(this.#stage, this.#notice, this.#toolbar.element);

    const { signal } = this.#ended;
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
    this.#listing.abort();
    this.#sharper?.abort();
    this.#loader.reset();
    this.#decoder.close();
    this.element.classList.remove("reader");
  }

  /** A key is held down to turn pages. */
  get holding() {
    return this.#hold !== null;
  }

  /** Changes how pages are shown and keeps the current page on screen. */
  change(settings: Partial<ViewSettings>) {
    Object.assign(this.settings, settings);
    this.#toolbar.update();
    this.#prepareAgain("spread" in settings || "shift" in settings);
    for (const p of this.#parts) p.changed?.(settings);
  }

  /** Prepares the pages again after something changed that the server applies, such as brightness. */
  refresh() {
    this.#prepareAgain(false);
    this.#stay = true;
  }

  nextFit() {
    this.change({ fit: FITS[(FITS.indexOf(this.settings.fit) + 1) % FITS.length]! });
  }

  goTo(page: number) {
    const unit = this.#unitOf(Math.min(Math.max(page, 0), this.book.pages - 1));
    // A jump replaces what was waiting.
    this.#queued = unit < 0 ? [() => this.goTo(page)] : null;
    if (unit >= 0) this.#move(unit, true, false);
  }

  /** Shows the next part of a page that is larger than the window, and turns the page at its end. */
  step(forward: boolean) {
    if (this.#queued) return void this.#queued.push(() => this.step(forward));
    const moved = this.#target === this.#shown
      ? advance(this.#offset, this.#size, this.#view, this.settings.rtl, forward) : null;
    if (moved) this.#scroll(moved);
    else this.turn(forward, !forward);
  }

  turn(forward: boolean, enterAtEnd = false) {
    if (this.#queued) return void this.#queued.push(() => this.turn(forward, enterAtEnd));
    const next = this.#target + (forward ? 1 : -1);
    if (next >= 0 && next < this.#units.length) this.#move(next, forward, enterAtEnd);
    else if (forward && !this.#complete) this.#queued = [() => this.turn(forward, enterAtEnd)];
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

  #move(unit: number, forward: boolean, enterAtEnd: boolean) {
    this.#sharper?.abort();
    this.#target = unit;
    this.page = this.#units[unit]![0]!;
    this.#forward = forward;
    this.#enterAtEnd = enterAtEnd;
    this.#stay = false;
    this.#loader.move(unit, forward, this.#units.length);
    this.#showIfReady();
  }

  #unitOf(page: number) {
    return this.#units.findIndex((u) => u.includes(page));
  }

  #streamPath(unit: number, forward: boolean, more: object = {}) {
    const { fit, upscale, spread, shift, rtl } = this.settings, { w, h } = this.#view;
    const q = { w, h, fit, upscale, spread, shift, rtl, unit, forward, ...more };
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
      this.#view = view;
      this.#draw();
      clearTimeout(timer);
      timer = window.setTimeout(() => this.#prepareAgain(first), first ? 0 : 150);
    });
    observer.observe(this.element, { box: isExact ? "device-pixel-content-box" : "content-box" });
    this.#ended.signal.addEventListener("abort", () => { observer.disconnect(); clearTimeout(timer); });
  }

  #prepareAgain(pairing: boolean) {
    if (this.#view === NONE) return;
    this.#sharper?.abort();
    this.#loader.reset();
    this.#shown = -1;
    if (pairing || this.#queued) return void this.#list().catch((e: Error) => this.#fail(e));
    this.#move(this.#unitOf(this.page), true, false);
  }

  /** Loads the list of units. While a solid archive is unpacked, the list arrives in parts. */
  async #list() {
    this.#listing.abort();
    const { signal } = (this.#listing = new AbortController());
    const { spread, shift } = this.settings;
    this.#units = [];
    this.#complete = false;
    this.#queued ??= [];
    try {
      while (!this.#complete) {
        const have = this.#units.length;
        const l = await get<{ units: number[][]; complete: boolean }>(
          `/books/${this.book.id}/units?spread=${spread}&shift=${shift}&have=${have}`, signal);
        this.#units = l.units;
        this.#complete = l.complete;
        const unit = this.#unitOf(this.page);
        if (!this.#queued) this.#loader.move(this.#target, this.#forward, this.#units.length);
        else if (unit >= 0) {
          const actions = this.#queued;
          this.#queued = null;
          this.#move(unit, true, false);
          for (const act of actions) act();
        }
      }
    } catch (e) {
      if (!signal.aborted) throw e;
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
    this.#notice.hidden = true;
    if (!this.#stay) this.#offset = start(this.#size, this.#view, this.settings.rtl, !this.#enterAtEnd);
    this.#stay = false;
    this.#stage.querySelectorAll(".broken").forEach((e) => e.remove());
    this.#stage.append(...header.pages.filter((p) => p.error).map((p) => this.#broken(p)));
    this.#stage.dataset.pages = header.pages.map((p) => p.page).join(" ");
    this.#draw();
    this.#toolbar.update();
    for (const p of this.#parts) p.shown?.(header.pages.map((q) => q.page));
    this.#loader.move(this.#target, this.#forward, this.#units.length);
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
    const e = el("div", { className: "broken" }, el("strong", {}, `Page ${p.page + 1}`), el("span", {}, p.error!));
    const px = (v: number) => `${v / devicePixelRatio}px`;
    Object.assign(e.style, { left: px(p.x), top: px(p.y), width: px(p.w), height: px(p.h) });
    return e;
  }

  #scroll(o: Offset) {
    this.#offset = o;
    this.#draw();
  }

  /** Whole screen pixels keep a page in original size sharp. */
  #draw() {
    this.#offset = clamp(this.#offset, this.#size, this.#view);
    const at = place(this.#offset, this.#size, this.#view), r = devicePixelRatio;
    this.#stage.style.transform = `translate(${at.x / r}px, ${at.y / r}px)`;
    this.#canvas.style.width = `${this.#size.w / r}px`;
    this.#canvas.style.height = `${this.#size.h / r}px`;
  }

  #fail(e: Error) {
    this.#notice.textContent = e.message;
    this.#notice.hidden = false;
  }

  #keyDown(e: KeyboardEvent) {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.target instanceof HTMLElement && e.target.closest("input:not([type=range]), select, textarea")) return;
    const { rtl, upscale, spread, shift } = this.settings;
    const line = Math.round(this.#view.h / 10);
    const press = (forward: boolean, once: () => void) => {
      if (e.repeat || this.#hold?.key === e.code) return;
      once();
      this.#startHold(e.code, forward);
    };
    const once = (f: () => void) => { if (!e.repeat) f(); };
    switch (e.key) {
      case " ": press(!e.shiftKey, () => this.step(!e.shiftKey)); break;
      case "ArrowLeft": press(rtl, () => this.turn(rtl)); break;
      case "ArrowRight": press(!rtl, () => this.turn(!rtl)); break;
      case "PageDown": press(true, () => this.turn(true)); break;
      case "PageUp": press(false, () => this.turn(false)); break;
      case "ArrowDown": this.#scroll({ ...this.#offset, y: this.#offset.y + line }); break;
      case "ArrowUp": this.#scroll({ ...this.#offset, y: this.#offset.y - line }); break;
      case "Home": once(() => this.goTo(0)); break;
      case "End": once(() => this.goTo(this.book.pages - 1)); break;
      case "f": once(() => this.nextFit()); break;
      case "u": once(() => this.change({ upscale: !upscale })); break;
      case "s": once(() => this.change({ spread: !spread })); break;
      case "x": once(() => this.change({ shift: !shift })); break;
      case "d": once(() => this.change({ rtl: !rtl })); break;
      case "Escape": once(() => { location.hash = "#/"; }); break;
      default:
        if (e.repeat || !this.#toolbar.openPanel(e.key)) return;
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
        const now = performance.now(), next = this.#target + (forward ? 1 : -1);
        if (this.#target !== this.#shown || !pace.isDue(now) || !this.#loader.has(next)) return;
        this.turn(forward);
        pace.shown(now, this.#units[next]!.length);
      };
      frame();
    }, HOLD_MS);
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
    // `bench/run --spread` asks for spreads in the address.
    if (new URLSearchParams(location.search).has("spread")) book.settings.view.spread = true;
    removeEventListener("keydown", escape);
    reader = new Reader(root, book);
  }).catch((e: Error) => {
    if (left) return;
    root.append(el("p", { className: "notice" }, e.message, el("br"), el("a", { href: "#/" }, "Library (Esc)")));
  });
  return () => {
    left = true;
    removeEventListener("keydown", escape);
    document.title = "comieye";
    reader?.close();
  };
}
