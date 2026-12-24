import type { Fit } from "../api.ts";
import { el } from "../dom.ts";
import type { Reader } from "./reader.ts";

const FIT_NAMES: Record<Fit, string> = { both: "Whole page", width: "Fit width", height: "Fit height", original: "Original size" };
const HIDE_MS = 2000;

/** Shown while the mouse moves. Every button also has a key. */
export class Toolbar {
  element: HTMLElement;
  #reader: Reader;
  #title = el("span", { className: "title" });
  #count = el("output");
  #slider = el("input", { type: "range", min: "1", ariaLabel: "Page" });
  #fit: HTMLButtonElement;
  #flags: [HTMLButtonElement, () => boolean][];
  #timer = 0;

  constructor(reader: Reader) {
    this.#reader = reader;
    const button = (label: string, key: string, act: () => void) => {
      const b = el("button", { type: "button", title: `${label} (${key})` }, label);
      b.addEventListener("click", () => { act(); b.blur(); });
      return b;
    };
    const flag = (label: string, key: string, name: "upscale" | "spread" | "shift" | "rtl"): [HTMLButtonElement, () => boolean] =>
      [button(label, key, () => reader.change({ [name]: !reader.settings[name] })), () => reader.settings[name]];
    this.#fit = button("Whole page", "F", () => reader.nextFit());
    this.#fit.title = "Change the size on screen (F)";
    this.#flags = [flag("Enlarge", "U", "upscale"), flag("Spread", "S", "spread"), flag("Shift pages", "X", "shift"),
      flag("Right to left", "D", "rtl")];
    this.#slider.addEventListener("input", () => this.#showCount(+this.#slider.value));
    this.#slider.addEventListener("change", () => { reader.goTo(+this.#slider.value - 1); this.#slider.blur(); });
    this.element = el("div", { className: "toolbar" },
      el("div", { className: "bar top" }, this.#title, this.#fit, ...this.#flags.map((f) => f[0])),
      el("div", { className: "bar bottom" }, this.#slider, this.#count));
    let last = "";
    addEventListener("mousemove", (e) => {
      const at = `${e.screenX},${e.screenY}`;
      if (at !== last && this.element.isConnected) this.#wake();
      last = at;
    });
    this.update();
  }

  #wake() {
    this.element.parentElement!.classList.add("active");
    clearTimeout(this.#timer);
    this.#timer = window.setTimeout(() => {
      if (this.element.querySelector(".bar:hover, :focus-visible")) return this.#wake();
      this.element.parentElement?.classList.remove("active");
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
    for (const [b, on] of this.#flags) b.ariaPressed = String(on());
  }
}
