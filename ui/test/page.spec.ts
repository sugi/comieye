import { expect, test } from "@playwright/test";

test("the built page loads", async ({ page }) => {
  await page.goto(`file://${import.meta.dirname}/../dist/index.html`);
  await expect(page).toHaveTitle("comieye");
});
