import type { BookSettings, Fit } from "./api.ts";
import { el } from "./dom.ts";
import { t } from "./i18n.ts";

export interface Control { element: HTMLElement; input: HTMLInputElement | HTMLSelectElement; show(value: unknown): void }
/** `pause` is the time without a further change before the value is worth storing, in ms. */
export type Kind = (changed: (value: unknown, pause?: number) => void) => Control;
/** `key` is the name in the settings file. */
export interface Setting { key: string; label: string; kind: Kind }
type Options = [string | boolean, string][];

export const onOff: Kind = (changed) => {
  const input = el("input", { type: "checkbox" });
  input.addEventListener("change", () => changed(input.checked));
  return { element: input, input, show: (v) => { input.checked = v as boolean; } };
};

const slider = (low: number, high: number, step: number): Kind => (changed) => {
  const input = el("input", { type: "range" }), output = el("output");
  const text = (v: number) => { output.textContent = String(+v.toFixed(2)); };
  input.addEventListener("input", () => { text(input.valueAsNumber); changed(input.valueAsNumber, 200); });
  return {
    element: el("div", { className: "slider" }, input, output), input,
    show(v) {
      const now = v as number;
      // The file may hold a value outside the usual range.
      Object.assign(input, { min: Math.min(low, now), max: Math.max(high, now), step, value: now });
      text(now);
    },
  };
};

export const choice = (options: Options): Kind => (changed) => {
  const input = el("select", {}, ...options.map(([v, text]) => el("option", { value: String(v) }, text)));
  input.addEventListener("change", () => changed(options[input.selectedIndex]![0]));
  return { element: input, input, show: (v) => { input.value = String(v); } };
};

export const FIT_NAMES: Record<Fit, string> = { both: t("Whole page"), width: t("Fit width"), height: t("Fit height"), original: t("Original size") };

/** Without options it is on or off. */
export const BOOK_SETTINGS: Record<string, { label: string; options?: Options }> = {
  "view.fit": { label: t("Size on screen"), options: Object.entries(FIT_NAMES) },
  "view.allow_upscale": { label: t("Enlarge") },
  "view.spread": { label: t("Spread") },
  "view.shift": { label: t("Shift the pairs") },
  "view.direction": { label: t("Direction"), options: [["rtl", t("Right to left")], ["ltr", t("Left to right")]] },
  "reading.open_at": { label: t("Open at"), options: [["resume", t("Last position")], ["start", t("First page")]] },
};

export const ADJUSTMENTS: (Setting & { key: `enhance.${keyof BookSettings["enhance"]}` })[] = [
  { key: "enhance.enabled", label: t("Adjust images"), kind: onOff },
  { key: "enhance.auto_level", label: t("Match paper and ink"), kind: onOff },
  { key: "enhance.color_pages", label: t("Also match colour pages"), kind: onOff },
  { key: "enhance.target_white", label: t("Paper white"), kind: slider(128, 255, 1) },
  { key: "enhance.target_black", label: t("Ink black"), kind: slider(0, 127, 1) },
  { key: "enhance.page_adapt", label: t("Follow each page"), kind: slider(0, 1, 0.05) },
  { key: "enhance.gamma", label: t("Gamma"), kind: slider(0.3, 3, 0.05) },
  { key: "enhance.brightness", label: t("Brightness"), kind: slider(0.3, 2, 0.05) },
  { key: "enhance.contrast", label: t("Contrast"), kind: slider(0.3, 3, 0.05) },
  { key: "enhance.saturation", label: t("Saturation"), kind: slider(0, 3, 0.05) },
  { key: "enhance.sharpness", label: t("Sharpness"), kind: slider(0, 5, 0.1) },
];

/** The value with a name such as `view.fit`. */
export function valueOf(settings: object, key: string): unknown {
  const [section, name] = key.split(".") as [string, string];
  return (settings as Record<string, Record<string, unknown>>)[section]![name];
}
