// Headless Chromium E2E tests (Desktop + Mobile viewports) for the standalone Rust+WASM
// React/Vite browser edition (`src-wasm/` + `web/`, built via `scripts/wasm-web-pack.sh`).
// Kept 100% isolated from the legacy Qt 6.12 Emscripten specs (`*.spec.mjs` in playwright.config.mjs)
// and from `clipper.e2e.mjs` / `publish.e2e.mjs`.
//
// Run (after `scripts/wasm-web-pack.sh`):
//   (cd tests/web && BRULION_WASM_SITE="$PWD/../../dist-wasm-web/site" npx playwright test -c wasm-app.config.mjs)
// Override worker count with `BRULION_WEB_WORKERS=4` or `--workers=4` (defaults to 1 locally to
// protect constrained hosts like the Raspberry Pi 4, and 4 on CI runners).
import { defineConfig } from '@playwright/test';
import { resolveWasmAppWorkers } from './lib/wasm-app-config.mjs';

export default defineConfig({
  testDir: '.',
  testMatch: 'wasm-app*.e2e.mjs',
  // Each spec file binds its own ephemeral 127.0.0.1:0 static HTTP server and each test runs in
  // an isolated Chromium context/IndexedDB, so workers share zero mutable state.
  workers: resolveWasmAppWorkers(process.env),
  fullyParallel: true,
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
