import { get, type Applied, type BookHistory } from "../api.ts";
import { BOOK_SETTINGS, choice, valueOf, type Control } from "../controls.ts";
import { el } from "../dom.ts";
import { counted, t } from "../i18n.ts";
import { dateTime, duration } from "../history/format.ts";
import { queue, type Queue } from "../queue.ts";
import type { Panel, ReaderPart } from "./parts.ts";
import type { Reader, ViewSettings } from "./reader.ts";

type Value = string | boolean;

/** The values the reader can change, by the names used in the settings file. */
function byKey(s: Partial<ViewSettings>): Record<string, Value> {
  const all = { "view.fit": s.fit, "view.allow_upscale": s.upscale, "view.spread": s.spread, "view.shift": s.shift,
    "view.direction": s.rtl === undefined ? undefined : s.rtl ? "rtl" : "ltr" };
  return Object.fromEntries(Object.entries(all).filter((e): e is [string, Value] => e[1] !== undefined));
}

function forReader(key: string, v: unknown): Partial<ViewSettings> {
  switch (key) {
    case "view.fit": return { fit: v as ViewSettings["fit"] };
    case "view.allow_upscale": return { upscale: v as boolean };
    case "view.spread": return { spread: v as boolean };
    case "view.shift": return { shift: v as boolean };
    case "view.direction": return { rtl: v === "rtl" };
    default: return {};
  }
}

/** Stores what is changed in the reader for this book, and shows it in a panel. */
export class BookSettingsPart implements ReaderPart {
  panel: Panel;
  #reader: Reader;
  #applied: Applied;
  #changes: Queue;
  #resetting = false;
  #rows = new Map<string, { control: Control; global: HTMLElement; reset: HTMLButtonElement }>();
  #error = el("p", { className: "error", hidden: true });
  #history = el("div", { className: "sessions" });

  constructor(reader: Reader) {
    this.#reader = reader;
    this.#applied = reader.book;
    this.#changes = queue<Applied>(`/books/${reader.book.id}/settings`, (answer, key, value) => {
      this.#applied = answer;
      if (value === undefined && !this.#changes.waiting.has(key)) this.#show(key);
      this.#update();
    }, (e) => {
      this.#error.textContent = e ? t("Not stored: {why}", { why: e.message }) : "";
      this.#error.hidden = !e;
      this.#update();
    });
    const table = el("table", { className: "values" });
    for (const [key, { label, options }] of Object.entries(BOOK_SETTINGS)) {
      const control = choice(options ?? [[true, t("On")], [false, t("Off")]])((value) => {
        if (key.startsWith("view.")) reader.change(forReader(key, value));
        else this.#changes.change(key, value);
        control.input.blur();
      });
      control.input.ariaLabel = label;
      const global = el("span", { className: "quiet" }, t("global"));
      const reset = el("button", { type: "button", ariaLabel: t("Use the global value: {name}", { name: label }) }, t("Use global"));
      reset.addEventListener("click", () => { this.#changes.change(key, undefined); reset.blur(); });
      this.#rows.set(key, { control, global, reset });
      table.append(el("tr", {}, el("th", { scope: "row" }, label), el("td", {}, control.element), el("td", {}, global, reset)));
    }
    const element = el("div", { className: "book-settings" }, table, this.#error, this.#history);
    new MutationObserver(() => { if (!element.hidden) void this.#loadHistory(); })
      .observe(element, { attributeFilter: ["hidden"] });
    this.panel = { label: t("Book settings"), action: "book_settings", element };
    this.#update();
  }

  changed(settings: Partial<ViewSettings>) {
    if (!this.#resetting) for (const [key, value] of Object.entries(byKey(settings))) this.#changes.change(key, value);
    this.#update();
  }

  close() {
    this.#changes.close();
  }

  #show(key: string) {
    this.#resetting = true;
    const change = forReader(key, valueOf(this.#applied.settings, key));
    if (Object.keys(change).length) this.#reader.change(change);
    this.#resetting = false;
  }

  #update() {
    const now = byKey(this.#reader.settings);
    for (const [key, { control, global, reset }] of this.#rows) {
      control.show(now[key] ?? valueOf(this.#applied.settings, key));
      reset.hidden = !(key in this.#applied.own);
      global.hidden = !reset.hidden;
    }
  }

  async #loadHistory() {
    const link = el("a", { href: "#/history" }, t("All reading history"));
    try {
      const { finished, sessions } = await get<BookHistory>(`/books/${this.#reader.book.id}/sessions`);
      this.#history.replaceChildren(
        el("h2", {}, t("Reading history")),
        el("p", {}, finished ? counted(finished, "Finished {n} time", "Finished {n} times") : t("Not finished yet")),
        el("ul", {}, ...sessions.map((s) => el("li", {}, el("time", {}, dateTime(s.started_at)),
          el("span", { className: "quiet" }, [duration(s.active_ms), counted(s.pages_read, "{n} page", "{n} pages"), ...(s.finished ? [t("finished")] : [])].join(", "))))),
        link);
    } catch (e) {
      this.#history.replaceChildren(el("p", { className: "error" }, (e as Error).message), link);
    }
  }
}
