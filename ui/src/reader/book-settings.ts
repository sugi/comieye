import { get, setForBook, type Applied, type BookHistory } from "../api.ts";
import { el } from "../dom.ts";
import { counted, t } from "../i18n.ts";
import { dateTime, duration } from "../history/format.ts";
import type { Panel, ReaderPart } from "./parts.ts";
import type { Reader, ViewSettings } from "./reader.ts";
import { FIT_NAMES } from "./toolbar.ts";

type Value = string | boolean;
interface Row { label: string; options: [Value, string][] }

const ON_OFF: Row["options"] = [[true, t("On")], [false, t("Off")]];
export const ROWS: Record<string, Row> = {
  "view.fit": { label: t("Size on screen"), options: Object.entries(FIT_NAMES) },
  "view.allow_upscale": { label: t("Enlarge"), options: ON_OFF },
  "view.spread": { label: t("Spread"), options: ON_OFF },
  "view.shift": { label: t("Shift the pairs"), options: ON_OFF },
  "view.direction": { label: t("Direction"), options: [["rtl", t("Right to left")], ["ltr", t("Left to right")]] },
  "reading.open_at": { label: t("Open at"), options: [["resume", t("Last position")], ["start", t("First page")]] },
};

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

const valueOf = (a: Applied, key: string) => {
  const [section, name] = key.split(".") as [string, string];
  return (a.settings as unknown as Record<string, Record<string, Value>>)[section]![name]!;
};

/** Stores what is changed in the reader for this book, and shows it in a panel. */
export class BookSettingsPart implements ReaderPart {
  panel: Panel;
  #reader: Reader;
  #applied: Applied;
  /** Values that are not stored yet. `undefined` goes back to the global value. */
  #waiting = new Map<string, Value | undefined>();
  #storing = false;
  #resetting = false;
  #closed = false;
  #rows = new Map<string, { select: HTMLSelectElement; global: HTMLElement; reset: HTMLButtonElement }>();
  #error = el("p", { className: "error", hidden: true });
  #history = el("div", { className: "sessions" });

  constructor(reader: Reader) {
    this.#reader = reader;
    this.#applied = reader.book;
    const table = el("table", { className: "values" });
    for (const [key, { label, options }] of Object.entries(ROWS)) {
      const select = el("select", { ariaLabel: label }, ...options.map(([v, text]) => el("option", { value: String(v) }, text)));
      select.addEventListener("change", () => {
        const [value] = options.find(([v]) => String(v) === select.value)!;
        if (key.startsWith("view.")) reader.change(forReader(key, value));
        else this.#store(key, value);
        select.blur();
      });
      const global = el("span", { className: "quiet" }, t("global"));
      const reset = el("button", { type: "button", ariaLabel: t("Use the global value: {name}", { name: label }) }, t("Use global"));
      reset.addEventListener("click", () => { this.#store(key, undefined); reset.blur(); });
      this.#rows.set(key, { select, global, reset });
      table.append(el("tr", {}, el("th", { scope: "row" }, label), el("td", {}, select), el("td", {}, global, reset)));
    }
    const element = el("div", { className: "book-settings" }, table, this.#error, this.#history);
    new MutationObserver(() => { if (!element.hidden) void this.#loadHistory(); })
      .observe(element, { attributeFilter: ["hidden"] });
    this.panel = { label: t("Book settings"), action: "book_settings", element };
    this.#update();
  }

  changed(settings: Partial<ViewSettings>) {
    if (!this.#resetting) for (const [key, value] of Object.entries(byKey(settings))) this.#store(key, value);
    this.#update();
  }

  close() {
    this.#closed = true;
  }

  /** One value at a time, so that the last of several quick changes is also the last one stored. */
  async #store(key: string, value: Value | undefined) {
    this.#waiting.set(key, value);
    if (this.#storing) return;
    this.#storing = true;
    for (let next; (next = this.#waiting.entries().next().value);) {
      const [k, v] = next;
      this.#waiting.delete(k);
      try {
        this.#applied = await setForBook(this.#reader.book.id, k, v);
        this.#error.hidden = true;
        if (v === undefined && !this.#closed && !this.#waiting.has(k)) this.#show(k);
      } catch (e) {
        this.#error.textContent = t("Not stored: {why}", { why: (e as Error).message });
        this.#error.hidden = false;
      }
      this.#update();
    }
    this.#storing = false;
  }

  #show(key: string) {
    this.#resetting = true;
    const change = forReader(key, valueOf(this.#applied, key));
    if (Object.keys(change).length) this.#reader.change(change);
    this.#resetting = false;
  }

  #update() {
    const now = byKey(this.#reader.settings);
    for (const [key, { select, global, reset }] of this.#rows) {
      select.value = String(now[key] ?? valueOf(this.#applied, key));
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
