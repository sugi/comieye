import { get, type Applied, type BookHistory } from "../api.ts";
import { BOOK_SETTINGS, choice, valueOf, type Control } from "../controls.ts";
import { el } from "../dom.ts";
import { counted, t } from "../i18n.ts";
import { dateTime, duration } from "../history/format.ts";
import { queue, type Queue } from "../queue.ts";
import type { Panel, ReaderPart } from "./parts.ts";
import type { Reader, ViewSettings } from "./reader.ts";

/** The values that the reader itself shows. */
const isView = (key: string) => key.startsWith("view.");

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
      if (value === undefined && isView(key) && !this.#changes.waiting.has(key)) {
        this.#resetting = true;
        this.#show(key, valueOf(answer.settings, key));
        this.#resetting = false;
      }
      this.#update();
    }, (e) => {
      this.#error.textContent = e ? t("Not stored: {why}", { why: e.message }) : "";
      this.#error.hidden = !e;
      this.#update();
    });
    const table = el("table", { className: "values" });
    for (const [key, { label, options }] of Object.entries(BOOK_SETTINGS)) {
      const control = choice(options ?? [[true, t("On")], [false, t("Off")]])((value) => {
        if (isView(key)) this.#show(key, value);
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
    if (!this.#resetting) for (const [name, value] of Object.entries(settings)) this.#changes.change(`view.${name}`, value);
    this.#update();
  }

  close() {
    this.#changes.close();
  }

  #show(key: string, value: unknown) {
    this.#reader.change({ [key.split(".")[1]!]: value });
  }

  #update() {
    const now = { ...this.#applied.settings, view: this.#reader.settings };
    for (const [key, { control, global, reset }] of this.#rows) {
      control.show(valueOf(now, key));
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
