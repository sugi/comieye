import type { Fit } from "../api.ts";
import { el } from "../dom.ts";
import { t } from "../i18n.ts";
import { isBrowserFullScreen, toggleFullScreen } from "./full-screen.ts";
import { shown, type Action } from "./keys.ts";
import type { Panel } from "./parts.ts";
import type { Reader } from "./reader.ts";

export const FIT_NAMES: Record<Fit, string> = { both: t("Whole page"), width: t("Fit width"), height: t("Fit height"), original: t("Original size") };
const HIDE_MS = 2000;
/** Older browsers do not tell whether a list is open. */
const TELLS_OPEN = CSS.supports("selector(:open)");

const withKeys = (text: string, keys: string[]) => keys.length ? `${text} (${keys.map(shown).join(", ")})` : text;

function button(label: string, keys: string[], act: () => void, title = label) {
  const b = el("button", { type: "button", title: withKeys(title, keys) }, label);
  b.addEventListener("click", () => { act(); b.blur(); });
  return b;
}

/** Shown while the mouse moves. Every button can also have keys. */
export class Toolbar {
  element: HTMLElement;
  #reader: Reader;
  #title = el("span", { className: "title" });
  #count = el("output");
  #slider = el("input", { type: "range", min: "1", ariaLabel: t("Page") });
  #fit = el("select", { ariaLabel: t("Size on screen") }, ...Object.entries(FIT_NAMES).map(([value, name]) => el("option", { value }, name)));
  #flags: [HTMLButtonElement, () => boolean][];
  #full: HTMLButtonElement;
  #timer = 0;
  #pinned = false;
  #panels = new Map<Action, HTMLButtonElement>();

  constructor(reader: Reader, ended: AbortSignal) {
    this.#reader = reader;
    const { keys } = reader.book;
    const flag = (label: string, action: Action, name: "upscale" | "spread" | "shift" | "rtl"): [HTMLButtonElement, () => boolean] =>
      [button(label, keys[action], () => reader.change({ [name]: !reader.settings[name] })), () => reader.settings[name]];
    this.#fit.title = Object.entries(FIT_NAMES).map(([fit, name]) => withKeys(name, keys[`fit_${fit as Fit}`])).join("\n");
    this.#fit.addEventListener("change", () => { reader.setFit(this.#fit.value as Fit); this.#fit.blur(); });
    this.#full = button(t("Full screen"), keys.full_screen, () => toggleFullScreen());
    this.#flags = [flag(t("Enlarge"), "enlarge", "upscale"), flag(t("Spread"), "spread", "spread"), flag(t("Shift pages"), "shift_pairs", "shift"),
      flag(t("Right to left"), "direction", "rtl")];
    this.#slider.addEventListener("input", () => this.#showCount(+this.#slider.value));
    this.#slider.addEventListener("change", () => { reader.goTo(+this.#slider.value - 1); this.#slider.blur(); });
    this.element = el("div", { className: "toolbar" },
      el("div", { className: "bar top" }, button(t("Library"), keys.library, () => { location.hash = "#/"; }), this.#title, this.#fit, this.#full, ...this.#flags.map((f) => f[0]),
        button(t("Rotate"), keys.rotate, () => reader.rotate(), t("Turn this page to the right until the book is closed"))),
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
  addPanel({ label, action, element }: Panel) {
    element.classList.add("panel");
    element.hidden = true;
    // The reader turns pages with the wheel.
    element.addEventListener("wheel", (e) => e.stopPropagation());
    const b = button(label, this.#reader.book.keys[action], () => {
      const open = element.hidden;
      for (const p of this.element.querySelectorAll<HTMLElement>(".panel")) p.hidden = true;
      for (const other of this.#panels.values()) other.ariaPressed = "false";
      element.hidden = !open;
      b.ariaPressed = String(open);
      this.#wake();
    });
    b.ariaPressed = "false";
    this.#panels.set(action, b);
    this.element.querySelector(".bar.top")!.append(b);
    this.element.append(element);
  }

  /** Opens or closes a panel. */
  openPanel(action: Action) {
    this.#panels.get(action)?.click();
  }

  /** A list in the bar keeps the focus after it closes without a choice. Keys are for the reader again then. */
  isClosedList(e: HTMLElement) {
    return e === this.#fit && TELLS_OPEN && !e.matches(":open");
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
      if (this.element.querySelector(`.bar:hover, ${TELLS_OPEN ? ":open, " : ""}:focus-visible, .panel:not([hidden])`)) return this.#wake();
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
    this.#fit.value = settings.fit;
    // An iPhone cannot do it.
    this.#full.hidden = !document.fullscreenEnabled || isBrowserFullScreen();
    this.#full.ariaPressed = String(!!document.fullscreenElement);
    for (const [b, on] of this.#flags) b.ariaPressed = String(on());
  }
}
