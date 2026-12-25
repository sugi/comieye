import type { Applied } from "../api.ts";
import { ADJUSTMENTS, valueOf } from "../controls.ts";
import { el } from "../dom.ts";
import { t } from "../i18n.ts";
import { queue } from "../queue.ts";
import type { ReaderPart } from "./parts.ts";
import type { Reader } from "./reader.ts";

/** The image adjustments of this book. Each one replaces the global value until it is reset. */
export function adjustPanel(reader: Reader): ReaderPart {
  const book = reader.book;
  const problem = el("p", { className: "problem", hidden: true });
  let toRefresh = false;
  const changes = queue<Applied>(`/books/${book.id}/settings`, ({ settings, own }) => {
    Object.assign(book, { settings, own });
    toRefresh = true;
  }, (e) => {
    problem.textContent = e?.message ?? "";
    problem.hidden = !e;
    show();
    if (toRefresh) reader.refresh();
    toRefresh = false;
  });
  const resetAll = el("button", { type: "button" }, t("Reset all"));
  const rows = ADJUSTMENTS.map(({ key, label, kind }) => {
    const control = kind((value, pause) => changes.change(key, value, pause)), id = `adjust-${key}`;
    control.input.id = id;
    const reset = el("button", { type: "button", ariaLabel: t("Reset {name}", { name: label }), title: t("Back to the global value") }, "\u21ba");
    reset.addEventListener("click", () => changes.change(key, undefined));
    const row = el("div", { className: "row" }, el("label", { htmlFor: id }, label), control.element, reset);
    const show = () => {
      if (changes.waiting.has(key)) return;
      control.show(valueOf(book.settings, key));
      row.classList.toggle("own", key in book.own);
      reset.hidden = !(key in book.own);
    };
    return { row, show };
  });
  const element = el("div", { className: "adjust" },
    el("p", {}, t("For this book only. Bold values replace the global ones.")), ...rows.map((r) => r.row), problem, resetAll);
  resetAll.addEventListener("click", () => {
    for (const { key } of ADJUSTMENTS) if (key in book.own || changes.waiting.has(key)) changes.change(key, undefined);
  });

  function show() {
    for (const r of rows) r.show();
    resetAll.disabled = !ADJUSTMENTS.some(({ key }) => key in book.own);
  }

  // Keys work on a control that was reached with the Tab key. After a click they turn pages again.
  let byPointer = false;
  element.addEventListener("pointerdown", () => { byPointer = true; });
  element.addEventListener("keydown", (e) => {
    byPointer = false;
    const used = e.target instanceof HTMLButtonElement ? /^( |Enter)$/ : /^(Arrow|Page|Home|End)/;
    if (used.test(e.key)) e.stopPropagation();
  });
  for (const type of ["change", "click"]) element.addEventListener(type, (e) => {
    if (byPointer) (e.target as HTMLElement).blur();
  });

  show();
  return {
    panel: { label: t("Image adjustments"), action: "image_adjustments", element },
    close: changes.close,
  };
}
