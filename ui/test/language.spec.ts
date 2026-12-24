import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, signIn, startProgram, test, testBook } from "./app.ts";
import { LANGUAGES, type Language } from "../src/i18n.ts";
import { library, serve } from "./web.ts";

test.use({ locale: "ja-JP", actionTimeout: 5000 });

// For looking at the screens: SCREENS=some/folder
const picture = async (page: Page, name: string) => {
  if (process.env.SCREENS) await page.screenshot({ path: join(process.env.SCREENS, `${name}.png`) });
};

/** Words in Latin letters on the screen, in tooltips and in names for screen readers, except names that stay as they are. */
const latin = (page: Page) => page.evaluate(() => {
  const texts = [document.title, document.body.innerText];
  for (const e of document.querySelectorAll("*")) for (const a of ["title", "aria-label", "placeholder"]) texts.push(e.getAttribute(a) ?? "");
  for (const e of document.querySelectorAll("option")) texts.push(e.textContent);
  const kept = /\/\S*|settings\.toml|comieye( serve)?|comics\.example\.org|English|Deutsch|Español|Français|Web|MiB|MB|pdf|zip|Ctrl|Alt|Shift|Esc|Enter|Space|Home|End|Page (Up|Down)/g;
  return [...new Set(texts.flatMap((t) => t.replace(kept, "").match(/[A-Za-z]{2,}[A-Za-z ]*/g) ?? []))];
});

test("every screen is in Japanese", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "comieye-ja-")), root = join(dir, "books");
  mkdirSync(join(root, "作者"), { recursive: true });
  copyFileSync(testBook("long.zip"), join(root, "作者/一巻.zip"));
  copyFileSync(testBook("png.zip"), join(root, "作者/二巻.zip"));
  copyFileSync(testBook("password.pdf"), join(root, "三巻.pdf"));
  writeFileSync(join(dir, "settings.toml"), `[library]\nroots = [${JSON.stringify(root)}]\n`);
  const s = await startProgram([], dir);
  const show = (hash: string) => page.goto(new URL(`/${hash}`, s.url).href);
  try {
    await signIn(page, s);
    await show("#/");
    await expect(page.locator(".count")).toHaveText("3 冊");
    await expect(page.locator("html")).toHaveAttribute("lang", "ja");
    await expect(page.getByText("本が暗号化されています")).toBeVisible();
    expect(await latin(page)).toEqual([]);
    await picture(page, "library");

    const tile = page.locator(".tile", { hasText: "一巻" });
    await tile.click({ button: "right" });
    await expect(page.getByRole("menuitem").last()).toHaveText("ゴミ箱へ移動…");
    expect(await latin(page)).toEqual([]);
    await page.getByRole("menuitem").last().click();
    await expect(page.locator("dialog.message")).toContainText("一巻.zip");
    expect(await latin(page)).toEqual([]);
    await picture(page, "trash");
    await page.keyboard.press("Escape");

    await tile.click();
    await page.waitForSelector(".stage[data-pages]");
    const reader = new URL(page.url()).hash;
    await page.mouse.move(300, 300);
    await page.mouse.move(310, 300);
    await expect(page.getByRole("button", { name: "ライブラリ" })).toBeVisible();
    expect(await latin(page)).toEqual([]);
    await picture(page, "reader");
    for (const name of ["画像補正", "本の設定"]) {
      await page.mouse.move(320, 300);
      await page.getByRole("button", { name }).first().click();
      await page.waitForTimeout(300);
      expect(await latin(page)).toEqual([]);
      await picture(page, name);
    }

    await page.keyboard.press("PageDown");
    await expect.poll(async () => (await (await page.request.get(new URL("/api/history", s.url).href)).json()).books.length).toBe(1);
    await show("#/history");
    await expect(page.getByRole("heading", { name: "読書履歴" })).toBeVisible();
    await expect(page.getByText("一巻")).toBeVisible();
    expect(await latin(page)).toEqual([]);
    await picture(page, "history");

    await show("#/settings");
    await expect(page.locator(".roots li span")).toHaveText([root]);
    expect(await latin(page)).toEqual([]);
    await picture(page, "settings");
    await page.getByLabel("フォルダのパス").fill("/no/such");
    await page.keyboard.press("Enter");
    await expect(page.locator(".settings header output")).toContainText("フォルダ /no/such はありません");

    await page.setViewportSize({ width: 390, height: 844 });
    for (const [name, hash] of [["library", "#/"], ["history", "#/history"], ["settings", "#/settings"], ["reader", reader]] as const) {
      await show(hash);
      await page.waitForTimeout(300);
      await page.mouse.move(100, 300);
      await page.mouse.move(110, 300);
      expect(await page.evaluate(() => document.documentElement.scrollWidth), name).toBeLessThanOrEqual(390);
      await picture(page, `phone-${name}`);
    }
  } finally {
    s.process.kill();
    rmSync(dir, { recursive: true, force: true });
  }
});

for (const [locale, language] of [["de-DE", "de"], ["es-MX", "es"], ["fr-FR", "fr"], ["ko-KR", "ko"], ["zh-CN", "zh-Hans"], ["zh-TW", "zh-Hant"]] as [string, Exclude<Language, "en">][]) {
  test.describe(language, () => {
    test.use({ locale, viewport: { width: 390, height: 844 } });

    test("the screens fit on a phone", async ({ start, signIn, page }) => {
      const { texts } = LANGUAGES[language], s = await start(testBook("jpeg-grey.zip"));
      const fits = async (name: string) => {
        await picture(page, `${language}-${name}`);
        const outside = await page.evaluate(() => [...document.querySelectorAll("button, a, h1, h2, select, label, input")]
          .filter((e) => e.checkVisibility({ visibilityProperty: true }) && e.getBoundingClientRect().right > innerWidth + 1).map((e) => e.textContent));
        expect(outside, name).toEqual([]);
      };
      await signIn(s);
      await page.goto(s.url);
      await page.waitForSelector(".stage[data-pages]");
      await expect(page.locator("html")).toHaveAttribute("lang", language);
      for (const text of [texts["Image adjustments"], texts["Book settings"]]) {
        await page.mouse.move(100, 300);
        await page.mouse.move(110, 300);
        await page.getByRole("button", { name: text }).first().click();
        await page.waitForTimeout(300);
        await fits(text);
      }
      for (const [hash, text] of [["#/", texts["Scan now"]], ["#/history", texts["Reading history"]], ["#/settings", texts["Library folders"]]] as const) {
        await page.goto(new URL(`/${hash}`, s.url).href);
        await expect(page.getByText(text, { exact: true }).first()).toBeVisible();
        await fits(text);
      }
    });
  });
}

test("the language can be chosen, and returns to the one of the system", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  await signIn(s);
  await page.goto(new URL("/#/settings", s.url).href);
  const heading = page.getByRole("heading", { level: 1 });
  await expect(heading).toHaveText("設定");
  // A change that is still on its way is stored before the screen starts again.
  await page.getByLabel("見開き", { exact: true }).click();
  await page.locator("#set-language").selectOption("English");
  await expect(heading).toHaveText("Settings");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  expect(readFileSync(join(s.data, "settings.toml"), "utf8")).toContain("spread");
  await expect(page.locator("#set-language")).toHaveValue("en");
  await page.locator("#set-language").selectOption("");
  await expect(heading).toHaveText("設定");
});

test("the login is in Japanese", async ({ page }) => {
  const data = library({}), s = await serve(data);
  try {
    await page.goto(s.url);
    await page.getByLabel("パスワード").fill("wrong");
    await page.getByRole("button", { name: "ログイン" }).click();
    await expect(page.getByRole("alert")).toHaveText("パスワードが違います。");
    expect(await latin(page)).toEqual([]);
    await picture(page, "login");
  } finally {
    s.process.kill();
    rmSync(data, { recursive: true, force: true });
  }
});
