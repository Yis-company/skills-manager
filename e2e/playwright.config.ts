import { defineConfig, devices } from "@playwright/test";

const rawPort = process.env.E2E_PORT ?? "1421";

const port = Number(rawPort);

if (!/^\d+$/.test(rawPort) || port < 1 || port > 65535 || port === 1420) {
  throw new Error("E2E_PORT must be 1–65535 in decimal digits. Port 1420 is reserved for Tauri.");
}

const baseURL = `http://127.0.0.1:${port}`;

const CI = !!process.env.CI;

export default defineConfig({
  testDir: "./specs",
  outputDir: "./test-results",
  fullyParallel: true,
  forbidOnly: CI,
  retries: 0,
  reporter: CI
    ? [["list"], ["html", { open: "never", outputFolder: "./playwright-report" }]]
    : "list",
  use: {
    baseURL,
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    command: `bunx vite --mode e2e --port ${port}`,
    cwd: "..",
    url: baseURL,
    reuseExistingServer: false,
  },
});
