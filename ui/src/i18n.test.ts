import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { bestOf, LANGUAGES, translate } from "./i18n.ts";

const { answers } = LANGUAGES.ja, toJapanese = (s: string) => translate(s, answers);

test("messages of the program are translated, with their values", () => {
  assert.equal(toJapanese("Wrong password."), "パスワードが違います。");
  assert.equal(toJapanese("cannot open /a (b)/c.zip: the book is encrypted"), "/a (b)/c.zip を開けません：本が暗号化されています");
  assert.equal(toJapanese("the page file is too large"), "ページのファイルが大きすぎます");
  assert.equal(toJapanese("No space left on device (os error 28)"), "No space left on device (os error 28)");
});

test("the first language that the screens have is used", () => {
  const cases = { ja: "ja", "ja-JP": "ja", "de-AT": "de", "fr-CA": "fr", "es-419": "es", "ko-KR": "ko", "en-GB": "en", zh: "zh-Hans", "zh-CN": "zh-Hans", "zh-SG": "zh-Hans",
    "zh-TW": "zh-Hant", "zh-HK": "zh-Hant", "zh-Hant-TW": "zh-Hant", "zh-Hans-HK": "zh-Hans", nl: "en", constructor: "en" };
  for (const [wanted, language] of Object.entries(cases)) assert.equal(bestOf([wanted]), language, wanted);
  assert.equal(bestOf(["nl-NL", "fr", "en"]), "fr");
  assert.equal(bestOf([]), "en");
});

test("all languages have the same values", () => {
  const values = (s: string) => [...s.matchAll(/\{\w+\}/g)].map((m) => m[0]).sort();
  for (const [name, l] of Object.entries(LANGUAGES)) {
    for (const [english, own] of Object.entries({ ...l.texts, ...l.answers })) assert.deepEqual(values(own), values(english), `${name}: ${english}`);
  }
});

test("every translated message still exists in the program", () => {
  const crates = join(import.meta.dirname, "../../crates");
  const source = readdirSync(crates, { recursive: true, encoding: "utf8" }).filter((f) => f.endsWith(".rs"))
    .map((f) => readFileSync(join(crates, f), "utf8")).join("\n").replace(/\\\n\s*/g, "").replaceAll('\\"', '"');
  for (const english of Object.keys(answers)) {
    for (const part of english.split(/\{\w+\}/)) assert.ok(source.includes(part), `“${part}” of “${english}”`);
  }
});
