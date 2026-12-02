import { defineConfig } from "@playwright/test";

const baseURL = process.env.RIP_TEST_WEB_BASE || "http://127.0.0.1:15173";
const outputDir = process.env.RIP_TEST_OUTPUT_DIR || "/tmp/rip3-p6-playwright-results";

export default defineConfig({
  testDir: "./qa/rip3",
  testMatch: "**/*.spec.ts",
  timeout: 45_000,
  workers: 1,
  retries: 0,
  reporter: [["list"]],
  outputDir,
  use: {
    baseURL,
    headless: true,
    launchOptions: {
      executablePath: process.env.PW_CHROMIUM || "/usr/bin/chromium",
      args: ["--no-sandbox", "--disable-dev-shm-usage"],
    },
    trace: "retain-on-failure",
  },
});
