import { setForBook, type Applied, type BookSettings } from "../api.ts";
import { el } from "../dom.ts";
import { t } from "../i18n.ts";
import type { ReaderPart } from "./parts.ts";
import type { Reader } from "./reader.ts";

type Enhance = BookSettings["enhance"];
type Name = keyof Enhance;
/** A switch, or a slider with its lowest value, highest value and step. */
type Control = [name: Name, label: string, slider?: [number, number, number]];

export const CONTROLS: Control[] = [
  ["enabled", t("Adjust images")],
  ["auto_level", t("Match paper and ink")],
  ["color_pages", t("Also match colour pages")],
  ["target_white", t("Paper white"), [128, 255, 1]],
  ["target_black", t("Ink black"), [0, 127, 1]],
  ["page_adapt", t("Follow each page"), [0, 1, 0.05]],
  ["gamma", t("Gamma"), [0.3, 3, 0.05]],
  ["brightness", t("Brightness"), [0.3, 2, 0.05]],
  ["contrast", t("Contrast"), [0.3, 3, 0.05]],
  ["saturation", t("Saturation"), [0, 3, 0.05]],
  ["sharpness", t("Sharpness"), [0, 5, 0.1]],
];

/** Time without a further change before the pages are prepared again, in ms. */
const PAUSE = 200;
const key = (name: Name) => `enhance.${name}`;

/** The image adjustments of this book. Each one replaces the global value until it is reset. */
export function adjustPanel(reader: Reader): ReaderPart {
  const book = reader.book;
  /** Values on their way to the server. `undefined` goes back to the global value. */
  const waiting = new Map<Name, unknown>();
  let timer = 0, saving = Promise.resolve(), closed = false;

  const problem = el("p", { className: "problem", hidden: true });
  const resetAll = el("button", { type: "button" }, t("Reset all"));
  const rows = CONTROLS.map(([name, label, slider]) => {
    const input = el("input", { type: slider ? "range" : "checkbox", id: `adjust-${name}` });
    const value = el("output");
    const reset = el("button", { type: "button", ariaLabel: t("Reset {name}", { name: label }), title: t("Back to the global value") }, "\u21ba");
    const read = () => (slider ? input.valueAsNumber : input.checked);
    const show = () => {
      const now = book.settings.enhance[name], own = key(name) in book.own;
      if (typeof now === "boolean") input.checked = now;
      else {
        // The settings file may hold a value outside the usual range.
        const [low, high, step] = slider!;
        Object.assign(input, { min: Math.min(low, now), max: Math.max(high, now), step, value: now });
        value.textContent = String(+now.toFixed(2));
      }
      row.classList.toggle("own", own);
      reset.hidden = !own;
    };
    input.addEventListener("input", () => {
      if (slider) value.textContent = String(read());
      change([[name, read()]], slider ? PAUSE : 0);
    });
    reset.addEventListener("click", () => change([[name, undefined]], 0));
    const row = el("div", { className: slider ? "row" : "row switch" }, el("label", { htmlFor: input.id }, label), input, value, reset);
    return { name, row, show };
  });
  const element = el("div", { className: "adjust" },
    el("p", {}, t("For this book only. Bold values replace the global ones.")), ...rows.map((r) => r.row), problem, resetAll);
  resetAll.addEventListener("click", () => {
    const own = CONTROLS.filter(([name]) => key(name) in book.own || waiting.has(name));
    change(own.map(([name]) => [name, undefined]), 0);
  });

  function show() {
    for (const r of rows) if (!waiting.has(r.name)) r.show();
    resetAll.disabled = !CONTROLS.some(([name]) => key(name) in book.own);
  }

  function change(values: [Name, unknown][], pause: number) {
    for (const [name, value] of values) waiting.set(name, value);
    clearTimeout(timer);
    timer = window.setTimeout(() => { saving = saving.then(save); }, pause);
  }

  async function save() {
    const values = [...waiting];
    waiting.clear();
    problem.hidden = true;
    let applied: Applied | undefined;
    try {
      for (const [name, value] of values) applied = await setForBook(book.id, key(name), value);
    } catch (e) {
      problem.textContent = (e as Error).message;
      problem.hidden = false;
    }
    if (applied) Object.assign(book, { settings: applied.settings, own: applied.own });
    if (closed) return;
    show();
    if (applied) reader.refresh();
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
    close() {
      closed = true;
      clearTimeout(timer);
      if (waiting.size) saving = saving.then(save);
    },
  };
}
