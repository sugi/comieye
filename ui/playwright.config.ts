import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "test",
  fullyParallel: true,
  preserveOutput: "failures-only",
  workers: 6,
  timeout: 30_000,
  // Holding a key through 200 pages takes over 4 s. Speed limits are checked by bench/run, not here.
  expect: { timeout: 15_000 },
  reporter: "line",
  use: { browserName: "chromium", viewport: { width: 1200, height: 900 } },
});
