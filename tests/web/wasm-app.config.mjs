// Headless Chromium E2E tests (Desktop + Mobile viewports) for the standalone Rust+WASM
// React/Vite browser edition (`src-wasm/` + `web/`, built via `scripts/wasm-web-pack.sh`).
// Kept 100% isolated from the legacy Qt 6.12 Emscripten specs (`*.spec.mjs` in playwright.config.mjs).
//
// Run (after `scripts/wasm-web-pack.sh`):
//   (cd tests/web && BRULION_WASM_SITE="$PWD/../../dist-wasm-web/site" npx playwright test -c wasm-app.config.mjs)
import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  testMatch: 'wasm-app.e2e.mjs',
  // Each project binds an ephemeral 127.0.0.1:0 HTTP server and isolated Chromium context,
  // so Desktop and Mobile run concurrently on 4-vCPU CI runners.
  workers: process.env.CI ? 2 : 1,
  fullyParallel: false,
  timeout: 60_000,
  expect: { timeout: 15_000 },
  retries: process.env.CI ? 1 : 0,
  forbidOnly: !!process.env.CI,
  outputDir: 'test-results-wasm-app',
  reporter: [['list'], ['html', { open: 'never', outputFolder: 'playwright-report-wasm-app' }]],
  projects: [
    {
      name: 'desktop',
      use: {
        browserName: 'chromium',
        viewport: { width: 1280, height: 800 },
        locale: 'pl-PL',
        colorScheme: 'dark',
        trace: 'retain-on-failure',
        screenshot: 'only-on-failure',
      },
    },
    {
      name: 'mobile',
      use: {
        browserName: 'chromium',
        viewport: { width: 390, height: 844 },
        hasTouch: true,
        isMobile: true,
        locale: 'pl-PL',
        colorScheme: 'dark',
        trace: 'retain-on-failure',
        screenshot: 'only-on-failure',
      },
    },
  ],
});
