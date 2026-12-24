import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { toJapanese } from "./i18n.ts";
import { answers, texts } from "./ja.ts";

test("messages of the program are translated, with their values", () => {
  assert.equal(toJapanese("Wrong password."), "パスワードが違います。");
  assert.equal(toJapanese("cannot open /a (b)/c.zip: the book is encrypted"), "/a (b)/c.zip を開けません：本が暗号化されています");
  assert.equal(toJapanese("the page file is too large"), "ページのファイルが大きすぎます");
  assert.equal(toJapanese("No space left on device (os error 28)"), "No space left on device (os error 28)");
});

test("both languages have the same values", () => {
  const values = (s: string) => [...s.matchAll(/\{\w+\}/g)].map((m) => m[0]).sort();
  for (const [english, japanese] of Object.entries({ ...texts, ...answers })) {
    // Japanese needs no separate text for one, and may leave the number out.
    assert.deepEqual(values(japanese).filter((v) => v !== "{n}"), values(english).filter((v) => v !== "{n}"), english);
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
