import type { Fit } from "../api.ts";
import { el } from "../dom.ts";
import { isBrowserFullScreen, toggleFullScreen } from "./full-screen.ts";
import type { Panel } from "./parts.ts";
import type { Reader } from "./reader.ts";

export const FIT_NAMES: Record<Fit, string> = { both: "Whole page", width: "Fit width", height: "Fit height", original: "Original size" };
const HIDE_MS = 2000;

function button(label: string, key: string, act: () => void) {
  const b = el("button", { type: "button", title: `${label} (${key})` }, label);
  b.addEventListener("click", () => { act(); b.blur(); });
  return b;
}

/** Shown while the mouse moves. Every button also has a key. */
export class Toolbar {
  element: HTMLElement;
  #reader: Reader;
  #title = el("span", { className: "title" });
  #count = el("output");
  #slider = el("input", { type: "range", min: "1", ariaLabel: "Page" });
  #fit: HTMLButtonElement;
  #flags: [HTMLButtonElement, () => boolean][];
  #full = button("Full screen", "F11", () => toggleFullScreen());
  #timer = 0;
  #pinned = false;
  #panels = new Map<string, HTMLButtonElement>();

  constructor(reader: Reader, ended: AbortSignal) {
    this.#reader = reader;
    const flag = (label: string, key: string, name: "upscale" | "spread" | "shift" | "rtl"): [HTMLButtonElement, () => boolean] =>
      [button(label, key, () => reader.change({ [name]: !reader.settings[name] })), () => reader.settings[name]];
    this.#fit = button("Whole page", "F", () => reader.nextFit());
    this.#fit.title = "Change the size on screen (F)";
    this.#flags = [flag("Enlarge", "U", "upscale"), flag("Spread", "S", "spread"), flag("Shift pages", "X", "shift"),
      flag("Right to left", "D", "rtl")];
    this.#slider.addEventListener("input", () => this.#showCount(+this.#slider.value));
    this.#slider.addEventListener("change", () => { reader.goTo(+this.#slider.value - 1); this.#slider.blur(); });
    this.element = el("div", { className: "toolbar" },
      el("div", { className: "bar top" }, button("Library", "Esc", () => { location.hash = "#/"; }), this.#title, this.#fit, this.#full, ...this.#flags.map((f) => f[0])),
      el("div", { className: "bar bottom" }, this.#slider, this.#count));
    document.addEventListener("fullscreenchange", () => this.update(), { signal: ended });
    matchMedia("(display-mode: fullscreen)").addEventListener("change", () => this.update(), { signal: ended });
    let last = "";
    addEventListener("mousemove", (e) => {
      const at = `${e.screenX},${e.screenY}`;
      if (at !== last) this.#wake();
      last = at;
    }, { signal: ended });
    ended.addEventListener("abort", () => clearTimeout(this.#timer));
    this.update();
  }

  /** Adds a button that opens a panel below the top bar. One panel is open at a time. */
  addPanel({ label, key, element }: Panel) {
    element.classList.add("panel");
    element.hidden = true;
    // The reader turns pages with the wheel.
    element.addEventListener("wheel", (e) => e.stopPropagation());
    const b = button(label, key.toUpperCase(), () => {
      const open = element.hidden;
      for (const p of this.element.querySelectorAll<HTMLElement>(".panel")) p.hidden = true;
      for (const other of this.#panels.values()) other.ariaPressed = "false";
      element.hidden = !open;
      b.ariaPressed = String(open);
      this.#wake();
    });
    b.ariaPressed = "false";
    this.#panels.set(key, b);
    this.element.querySelector(".bar.top")!.append(b);
    this.element.append(element);
  }

  /** Opens or closes the panel with this key. Returns false when there is none. */
  openPanel(key: string) {
    this.#panels.get(key)?.click();
    return this.#panels.has(key);
  }

  /** For touch screens, where no mouse keeps it on screen. */
  toggle() {
    this.#pinned = !this.#pinned;
    clearTimeout(this.#timer);
    this.#reader.element.classList.toggle("active", this.#pinned);
  }

  #wake() {
    if (this.#pinned) return;
    this.#reader.element.classList.add("active");
    clearTimeout(this.#timer);
    this.#timer = window.setTimeout(() => {
      if (this.element.querySelector(".bar:hover, :focus-visible, .panel:not([hidden])")) return this.#wake();
      this.#reader.element.classList.remove("active");
    }, HIDE_MS);
  }

  #showCount(page: number) {
    this.#count.textContent = `${page} / ${this.#reader.book.pages}`;
  }

  update() {
    const { book, page, settings } = this.#reader;
    this.#title.textContent = book.title;
    this.#slider.max = String(book.pages);
    this.#slider.value = String(page + 1);
    this.#slider.dir = settings.rtl ? "rtl" : "ltr";
    this.#showCount(page + 1);
    this.#fit.textContent = FIT_NAMES[settings.fit];
    // An iPhone cannot do it.
    this.#full.hidden = !document.fullscreenEnabled || isBrowserFullScreen();
    this.#full.ariaPressed = String(!!document.fullscreenElement);
    for (const [b, on] of this.#flags) b.ariaPressed = String(on());
  }
}
