import * as de from "./languages/de.ts";
import * as es from "./languages/es.ts";
import * as fr from "./languages/fr.ts";
import * as ja from "./languages/ja.ts";
import * as ko from "./languages/ko.ts";
import * as zhHans from "./languages/zh-Hans.ts";
import * as zhHant from "./languages/zh-Hant.ts";

export type Text = keyof typeof ja.texts;
export type Texts = Record<Text, string>;
export type Answers = Record<keyof typeof ja.answers, string>;
type Values = Record<string, string | number>;

/** The languages other than English, with the names that their readers use. */
export const LANGUAGES = {
  de: { name: "Deutsch", ...de },
  es: { name: "Español", ...es },
  fr: { name: "Français", ...fr },
  ja: { name: "日本語", ...ja },
  ko: { name: "한국어", ...ko },
  "zh-Hans": { name: "简体中文", ...zhHans },
  "zh-Hant": { name: "繁體中文", ...zhHant },
} satisfies Record<string, { name: string; texts: Texts; answers: Answers }>;
export type Language = "en" | keyof typeof LANGUAGES;

const known = (l: string | undefined): l is Language => l === "en" || (l !== undefined && Object.hasOwn(LANGUAGES, l));

/** The first of these languages that the screens have. */
export function bestOf(wanted: readonly string[]): Language {
  for (const w of wanted) {
    const l = w.toLowerCase(), short = l.split("-")[0];
    if (short === "zh") return /-hant\b/.test(l) || (!/-hans\b/.test(l) && /-(tw|hk|mo)\b/.test(l)) ? "zh-Hant" : "zh-Hans";
    if (known(short)) return short;
  }
  return "en";
}

const stored = /(?:^|; )comieye-language=([\w-]+)/.exec(globalThis.document?.cookie ?? "")?.[1];
/** The language chosen for this window. `null` follows the browser or the desktop. A cookie, for the reason given in `order.ts`. */
export const chosen: Language | null = known(stored) ? stored : null;
// Unit tests run without a document, and give the same result on every computer.
export const language: Language = chosen ?? (globalThis.document ? bestOf(navigator.languages) : "en");
/** For dates. Without a choice, they follow the region of the browser. */
export const locale = chosen ?? undefined;

if (globalThis.document) document.documentElement.lang = language;

export function choose(l: Language | null) {
  document.cookie = `comieye-language=${l ?? ""}; path=/; max-age=${l ? 400 * 24 * 60 * 60 : 0}; samesite=strict`;
}

const fill = (text: string, values: Values) => text.replace(/\{(\w+)\}/g, (all, name: string) => String(values[name] ?? all));

/** A text of the screens. The English one is its name. `{name}` stands for a value. */
export const t = (text: Text, values: Values = {}) => fill(language === "en" ? text : LANGUAGES[language].texts[text], values);

export const number = (n: number) => n.toLocaleString(language);

const plurals = new Intl.PluralRules(language);

/** A text with the number `{n}`. */
export const counted = (n: number, one: Text, many: Text, values: Values = {}) =>
  t(n === 1 || plurals.select(n) === "one" ? one : many, { ...values, n: number(n) });

const patterns = Object.keys(ja.answers).map((english) => {
  const names = [...english.matchAll(/\{(\w+)\}/g)].map((m) => m[1]!);
  const parts = english.split(/\{\w+\}/).map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return { names, english: english as keyof Answers, pattern: new RegExp(`^${parts.join("([^]*?)")}$`) };
});

export function translate(message: string, answers: Answers): string {
  for (const { names, english, pattern } of patterns) {
    const found = pattern.exec(message);
    // A message can hold another one as its reason.
    if (found) return fill(answers[english], Object.fromEntries(names.map((n, i) => [n, translate(found[i + 1]!, answers)])));
  }
  return message;
}

/** A message of the program. One without a translation, such as a detail from the system, stays as it is. */
export const answer = (message: string) => (language === "en" ? message : translate(message, LANGUAGES[language].answers));
