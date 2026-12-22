import { defineConfig, devices } from "@playwright/test";

// Browser tests for the public site: a real Chromium against this app.
//
//   npm run e2e          (starts `next dev`, or reuses one already on :3000)
//
// CI builds first and runs the production server, which is what people get.

const ci = !!process.env.CI;

export default defineConfig({
  testDir: "./e2e",
  testMatch: "**/*.spec.ts",
  fullyParallel: true,
  // No retries: a test that passes on its second try is reported as the flake it is.
  retries: 0,
  reporter: ci ? [["list"], ["html", { open: "never" }]] : "list",
  timeout: 30_000,
  expect: { timeout: 10_000 },
  use: {
    baseURL: "http://localhost:3000",
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    command: ci ? "npm run start" : "npm run dev",
    url: "http://localhost:3000/",
    timeout: 120_000,
    reuseExistingServer: !ci,
  },
});
