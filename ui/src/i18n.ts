import { answers, texts } from "./ja.ts";

export type Text = keyof typeof texts;
type Values = Record<string, string | number>;
export type Language = "en" | "ja";

/** The language chosen for this window. `null` follows the browser or the desktop. A cookie, for the reason given in `order.ts`. */
export const chosen = (/(?:^|; )comieye-language=(en|ja)(?:;|$)/.exec(globalThis.document?.cookie ?? "")?.[1] ?? null) as Language | null;
// Unit tests run without a document, and give the same result on every computer.
const system = globalThis.document ? navigator.language : "en";
export const language: Language = chosen ?? (/^ja\b/i.test(system) ? "ja" : "en");
/** For dates. Without a choice, they follow the region of the browser. */
export const locale = chosen ?? undefined;

if (globalThis.document) document.documentElement.lang = language;

export function choose(l: Language | null) {
  document.cookie = `comieye-language=${l ?? ""}; path=/; max-age=${l ? 400 * 24 * 60 * 60 : 0}; samesite=strict`;
}

const fill = (text: string, values: Values) => text.replace(/\{(\w+)\}/g, (all, name: string) => String(values[name] ?? all));

/** A text of the screens. The English one is its name. `{name}` stands for a value. */
export const t = (text: Text, values: Values = {}) => fill(language === "ja" ? texts[text] : text, values);

/** A text with the number `{n}`. */
export const counted = (n: number, one: Text, many: Text, values: Values = {}) =>
  t(n === 1 ? one : many, { ...values, n: n.toLocaleString("en") });

const patterns = Object.entries(answers).map(([english, japanese]) => {
  const names = [...english.matchAll(/\{(\w+)\}/g)].map((m) => m[1]!);
  const parts = english.split(/\{\w+\}/).map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return { names, japanese, pattern: new RegExp(`^${parts.join("([^]*?)")}$`) };
});

export function toJapanese(message: string): string {
  for (const { names, japanese, pattern } of patterns) {
    const found = pattern.exec(message);
    // A message can hold another one as its reason.
    if (found) return fill(japanese, Object.fromEntries(names.map((n, i) => [n, toJapanese(found[i + 1]!)])));
  }
  return message;
}

/** A message of the program. One without a translation, such as a detail from the system, stays as it is. */
export const answer = (message: string) => (language === "ja" ? toJapanese(message) : message);
