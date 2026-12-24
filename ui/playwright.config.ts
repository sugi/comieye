import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "test",
  fullyParallel: true,
  workers: 6,
  timeout: 30_000,
  reporter: "line",
  use: { browserName: "chromium", viewport: { width: 1200, height: 900 } },
});
