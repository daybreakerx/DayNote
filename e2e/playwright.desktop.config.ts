import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./desktop",
  outputDir: "./test-results/desktop",
  timeout: 120_000,
  expect: {
    timeout: 15_000,
  },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: [
    ["list"],
    ["json", { outputFile: "test-results/desktop-report.json" }],
    ["html", { outputFolder: "playwright-report/desktop", open: "never" }],
  ],
  use: {
    screenshot: "only-on-failure",
    trace: "retain-on-failure",
  },
});
