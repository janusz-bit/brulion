// Headless Chromium E2E tests for Brulion's standalone React/Vite + Rust `brulion_wasm` browser
// edition across Desktop (1280x800) and Mobile (390x844) viewports.
//
// Serves the built static site from `$BRULION_WASM_SITE` (default `../../dist-wasm-web/site`) on
// an ephemeral local HTTP server (`127.0.0.1:0`) and verifies:
//   1. Real `brulion_wasm` auto-boot (`window.__BRULION_WASM__`), seeded notebook rendering,
//      zero `[object Object]` / boot errors, zero console/page errors, and zero mobile horizontal
//      overflow.
//   2. Full interactive navigation across every core view via Desktop Rail and Mobile Pill/Drawer.
//   3. Interactive Journal capture, task creation & completion toggling, live Nocny 2 -> Papier 2
//      theme switching, Polish -> English language switching, IndexedDB debounced snapshot
//      persistence (`brulion-wasm` / `vault-snapshots` / `brulion:wasm:snapshot:v1`), and survival
//      across a full `page.reload()`.
import { test, expect } from '@playwright/test';
import {
  cpSync,
  existsSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, extname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { jpegFrame, jpegsInPdf } from '../desktop/lib/jpeg.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const siteDir = resolve(process.env.BRULION_WASM_SITE || resolve(here, '../../dist-wasm-web/site'));

// Constants mirrored from `web/src/rpc/wasmPersistence.ts` (debounceMs = 500).
const SNAPSHOT_DB_NAME = 'brulion-wasm';
const SNAPSHOT_STORE_NAME = 'vault-snapshots';
const SNAPSHOT_KEY = 'brulion:wasm:snapshot:v1';

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.ttf': 'font/ttf',
  '.otf': 'font/otf',
  '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
  '.map': 'application/json; charset=utf-8',
};

const REQUIRED_SITE_FILES = [
  'index.html',
  join('wasm', 'brulion_wasm.js'),
  join('wasm', 'brulion_wasm_bg.wasm'),
];

const CORE_DESTINATIONS = [
  { id: 'tasks', label: 'Zadania', viewTestId: 'tasks-view', mobileVia: 'pill' },
  { id: 'calendar', label: 'Kalendarz', viewTestId: 'calendar-view', mobileVia: 'drawer' },
  { id: 'search', label: 'Szukaj', viewTestId: 'search-view', mobileVia: 'pill' },
  { id: 'habits', label: 'Nawyki', viewTestId: 'habits-view', mobileVia: 'drawer' },
  { id: 'flashcards', label: 'Fiszki', viewTestId: 'flashcards-view', mobileVia: 'drawer' },
  { id: 'gym', label: 'Siłownia', viewTestId: 'gym-view', mobileVia: 'drawer' },
  { id: 'canvas', label: 'Tablica', viewTestId: 'canvas-view', mobileVia: 'drawer' },
  { id: 'bases', label: 'Bazy', viewTestId: 'bases-view', mobileVia: 'drawer' },
  { id: 'allPages', label: 'Wszystkie strony', viewTestId: 'all-pages-view', mobileVia: 'drawer' },
  { id: 'tags', label: 'Tagi', viewTestId: 'tags-view', mobileVia: 'drawer' },
  { id: 'graph', label: 'Graf', viewTestId: 'graph-view', mobileVia: 'drawer' },
  { id: 'attachments', label: 'Załączniki', viewTestId: 'attachments-view', mobileVia: 'drawer' },
  { id: 'agents', label: 'Agenci', viewTestId: 'agents-view', mobileVia: 'pill' },
  { id: 'code', label: 'Projekty', viewTestId: 'agents-diff-panel', via: 'agentsCode' },
  { id: 'extensions', label: 'Rozszerzenia', viewTestId: 'extensions-view', mobileVia: 'drawer' },
  { id: 'backups', label: 'Kopie zapasowe', viewTestId: 'backups-view', via: 'maintenanceModal' },
  { id: 'settings', label: 'Ustawienia', viewTestId: 'settings-view', mobileVia: 'drawerFooter' },
  { id: 'journal', label: 'Dziennik', viewTestId: 'journal-view', mobileVia: 'pill' },
];

let server;
let baseUrl;

function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function assertBuiltSitePresent(dir) {
  const missing = REQUIRED_SITE_FILES.filter((rel) => {
    const full = join(dir, rel);
    return !existsSync(full) || !statSync(full).isFile() || statSync(full).size === 0;
  });

  if (missing.length > 0) {
    throw new Error(
      `Missing required Brulion WASM site file(s) in ${dir}: ${missing.join(', ')}.\n` +
        `Build the browser WASM bundle with \`bash scripts/wasm-web-pack.sh\` or set ` +
        `BRULION_WASM_SITE to a staged site/ directory.`,
    );
  }
}

function createStaticSiteServer(rootDir) {
  const normalizedRoot = resolve(rootDir);
  const indexHtmlPath = join(normalizedRoot, 'index.html');

  return http.createServer((req, res) => {
    const method = req.method || 'GET';
    if (method !== 'GET' && method !== 'HEAD') {
      res.writeHead(405, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Method Not Allowed');
      return;
    }

    let pathname;
    try {
      pathname = decodeURIComponent(new URL(req.url || '/', 'http://127.0.0.1').pathname);
    } catch {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Bad Request');
      return;
    }

    let filePath = normalize(join(normalizedRoot, pathname));
    if (!filePath.startsWith(normalizedRoot + sep) && filePath !== normalizedRoot) {
      res.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Forbidden');
      return;
    }

    let servedPath = null;
    if (existsSync(filePath)) {
      const st = statSync(filePath);
      if (st.isDirectory()) {
        const dirIndex = join(filePath, 'index.html');
        if (existsSync(dirIndex) && statSync(dirIndex).isFile()) {
          servedPath = dirIndex;
        }
      } else if (st.isFile()) {
        servedPath = filePath;
      }
    }

    if (!servedPath) {
      if (pathname === '/favicon.ico') {
        res.writeHead(204, { Connection: 'close' });
        res.end();
        return;
      }
      // SPA fallback for extensionless client routes; missing assets (.js, .wasm, .css) return 404.
      if (!extname(pathname)) {
        servedPath = indexHtmlPath;
      } else {
        res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
        res.end('Not Found');
        return;
      }
    }

    try {
      const data = readFileSync(servedPath);
      const contentType = MIME_TYPES[extname(servedPath).toLowerCase()] || 'application/octet-stream';
      res.writeHead(200, {
        'Content-Type': contentType,
        'Content-Length': data.byteLength,
        'Cache-Control': 'no-store',
        Connection: 'close',
      });
      if (method === 'HEAD') {
        res.end();
      } else {
        res.end(data);
      }
    } catch {
      res.writeHead(500, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Internal Server Error');
    }
  });
}

function attachErrorCollectors(page) {
  const pageErrors = [];
  const consoleErrors = [];

  page.on('pageerror', (err) => {
    pageErrors.push(err?.stack || String(err));
  });
  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      consoleErrors.push(msg.text());
    }
  });

  return {
    /** `allowedConsole`: patterns of console errors a test causes on purpose (a refused request). */
    assertClean(allowedConsole = []) {
      const unexpected = consoleErrors.filter((text) => !allowedConsole.some((re) => re.test(text)));
      expect(pageErrors, `Unexpected uncaught pageerror(s):\n${pageErrors.join('\n')}`).toEqual([]);
      expect(unexpected, `Unexpected console.error message(s):\n${unexpected.join('\n')}`).toEqual([]);
    },
  };
}

async function waitForWasmAppBoot(page) {
  await expect(page.getByTestId('app-shell')).toBeVisible();
  await expect(page.getByTestId('journal-view')).toBeVisible();
  await expect(page.getByTestId('app-shell-error')).toHaveCount(0);
  await expect(page.getByTestId('boot-error')).toHaveCount(0);

  const bridgeInfo = await page.evaluate(() => ({
    present: Boolean(window.__BRULION_WASM__),
    hasRpc: typeof window.__BRULION_WASM__?.rpc === 'function',
    hasExportSnapshot: typeof window.__BRULION_WASM__?.exportSnapshot === 'function',
  }));
  expect(
    bridgeInfo,
    'Expected the real Rust brulion_wasm bridge on window.__BRULION_WASM__ (not mock fallback)',
  ).toEqual({
    present: true,
    hasRpc: true,
    hasExportSnapshot: true,
  });
}

async function assertNoObjectObjectText(page) {
  const bodyText = await page.evaluate(() => document.body.innerText);
  expect(bodyText).not.toContain('[object Object]');
}

async function assertNoMobileHorizontalOverflow(page, contextLabel) {
  await expect(async () => {
    const metrics = await page.evaluate(() => {
      const innerWidth = window.innerWidth;
      const docScrollWidth = document.documentElement.scrollWidth;
      const bodyScrollWidth = document.body.scrollWidth;
      const viewOffenders = [];
      const views = Array.from(document.querySelectorAll('[data-testid$="-view"]'));

      for (const view of views) {
        const viewStyle = getComputedStyle(view);
        if (viewStyle.display === 'none' || viewStyle.visibility === 'hidden') continue;
        const viewRect = view.getBoundingClientRect();
        if (viewRect.width === 0 && viewRect.height === 0) continue;
        const viewTestId = view.getAttribute('data-testid') || '';

        const checkElement = (el, role) => {
          const style = getComputedStyle(el);
          if (style.display === 'none' || style.visibility === 'hidden') return;
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 && rect.height === 0) return;
          // Visually-hidden screen-reader live regions (1x1px clipped sr-only boxes) never
          // contribute to visual horizontal overflow.
          if (
            rect.width <= 1 &&
            rect.height <= 1 &&
            (style.overflow === 'hidden' || style.overflowX === 'hidden')
          ) {
            return;
          }
          const scrollWidth = Math.round(el.scrollWidth);
          const clientWidth = Math.round(el.clientWidth);
          const right = Math.round(rect.right);
          const testId = el.getAttribute('data-testid') || null;
          // Intentional horizontally scrollable strips/tables or pan-zoom canvas worlds keep
          // their own box inside the viewport (`right <= innerWidth + 1`), while exposing wider
          // inner content (`scrollWidth > clientWidth`).
          const isIntentionalInnerScroller =
            role === 'direct-child' &&
            (style.overflowX === 'auto' || style.overflowX === 'scroll') &&
            right <= innerWidth + 1;
          const isPanZoomCanvas =
            role === 'direct-child' &&
            testId === 'canvas-board' &&
            style.overflowX === 'hidden' &&
            right <= innerWidth + 1;
          const hasScrollOverflow =
            !isIntentionalInnerScroller && !isPanZoomCanvas && scrollWidth > innerWidth + 1;
          const hasVisualOverflow = right > innerWidth + 1;
          if (hasScrollOverflow || hasVisualOverflow) {
            viewOffenders.push({
              viewTestId,
              role,
              tag: el.tagName.toLowerCase(),
              testId,
              className: typeof el.className === 'string' ? el.className.slice(0, 80) : '',
              scrollWidth,
              clientWidth,
              right,
              innerWidth,
              overflowX: style.overflowX,
            });
          }
        };

        checkElement(view, 'view-root');
        for (const child of Array.from(view.children)) {
          checkElement(child, 'direct-child');
        }
      }

      return {
        innerWidth,
        docScrollWidth,
        bodyScrollWidth,
        viewCount: views.length,
        viewOffenders,
      };
    });

    expect(
      metrics.viewCount,
      `[${contextLabel}] Expected at least one mounted [data-testid$="-view"] element`,
    ).toBeGreaterThan(0);
    expect(
      metrics.docScrollWidth,
      `[${contextLabel}] Mobile document horizontal overflow: scrollWidth=${metrics.docScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
    expect(
      metrics.bodyScrollWidth,
      `[${contextLabel}] Mobile body horizontal overflow: scrollWidth=${metrics.bodyScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
    expect(
      metrics.viewOffenders,
      `[${contextLabel}] Mobile view/direct-child horizontal overflow at ${metrics.innerWidth}px:\n${JSON.stringify(metrics.viewOffenders, null, 2)}`,
    ).toEqual([]);
  }).toPass({ timeout: 5_000 });
}

async function waitForRailWidthStable(rail, predicate) {
  let prevWidth = null;
  await expect
    .poll(
      async () => {
        const box = await rail.boundingBox();
        if (!box) return false;
        const matches = predicate(box.width);
        const settled = prevWidth !== null && Math.abs(box.width - prevWidth) < 0.5;
        prevWidth = box.width;
        return matches && settled;
      },
      { timeout: 5_000, intervals: [50, 75, 100] },
    )
    .toBe(true);
}

async function scrollCenter(locator, inline = 'nearest') {
  await locator.evaluate(
    (el, inlineMode) => {
      el.scrollIntoView({ block: 'center', inline: inlineMode });
    },
    inline,
  );
}

async function navigateViaChrome(page, isMobile, dest) {
  // Close Vault Maintenance Modal (Backups) if it is currently open before navigating elsewhere.
  const maintenanceModal = page.getByTestId('vault-maintenance-modal');
  if (dest.via !== 'maintenanceModal' && (await maintenanceModal.count()) > 0) {
    await page.keyboard.press('Escape');
    await expect(maintenanceModal).toHaveCount(0);
  }

  if (dest.via === 'maintenanceModal') {
    if ((await page.getByTestId(dest.viewTestId).count()) === 0) {
      await page.keyboard.press('Control+k');
      const paletteInput = page.locator('input.palette-input');
      await expect(paletteInput).toBeVisible();
      await paletteInput.fill(dest.label);
      const option = page
        .locator('.palette-list [role="option"]')
        .filter({ hasText: dest.label })
        .first();
      await expect(option).toBeVisible();
      await option.click();
    }
    await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
    return;
  }

  if (dest.via === 'agentsCode') {
    if ((await page.getByTestId('agents-view').count()) === 0) {
      const agentsDest = CORE_DESTINATIONS.find((d) => d.id === 'agents');
      await navigateViaChrome(page, isMobile, agentsDest);
    }
    if ((await page.getByTestId('agents-diff-panel').count()) === 0) {
      if (isMobile) {
        await page.getByTestId('agents-mobile-diff-btn').click();
      } else {
        await page.getByTestId('agents-open-code-btn').click();
      }
    }
    await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
    return;
  }

  if (!isMobile) {
    const railSlot = page.getByTestId('desktop-rail-slot');
    const railFolded = (await railSlot.getAttribute('data-folded')) === 'true';
    if (railFolded) {
      if (dest.id === 'agents') {
        await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
        return;
      }
      await page.getByTestId('agents-destination-switcher').click();
      const menu = page.getByTestId('agents-destination-menu');
      await expect(menu).toBeVisible();
      await menu.getByTestId(`agents-destination-${dest.id}`).click();
      await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
      return;
    }

    const rail = page.getByTestId('desktop-rail');
    const navBtn = rail.getByRole('button', { name: dest.label, exact: true });
    await navBtn.scrollIntoViewIfNeeded();
    await navBtn.click();
    await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
    return;
  }

  if (dest.mobileVia === 'pill') {
    const pill = page.getByTestId('mobile-pill');
    if ((await pill.count()) > 0) {
      await pill.getByRole('button', { name: dest.label, exact: true }).click();
      await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
      return;
    }
    // No pill (e.g. a soft keyboard is up, or the destination is not one of its tabs): use the drawer.
  }

  const appbar = page.getByTestId('mobile-appbar');
  const directMenuBtn = appbar.getByRole('button', { name: 'Otwórz menu nawigacji' });
  if ((await directMenuBtn.count()) > 0) {
    await directMenuBtn.click();
  } else {
    // Deep screens replace the leading avatar with a Back arrow; drawer stays 1 tap away in overflow menu.
    await appbar.getByTestId('mobile-overflow-btn').click();
    await page
      .getByTestId('mobile-overflow-menu')
      .getByRole('menuitem', { name: 'Otwórz menu nawigacji' })
      .click();
  }
  const drawer = page.getByTestId('mobile-drawer');
  await expect(drawer).toBeVisible();

  if (dest.mobileVia === 'drawerFooter') {
    const footerBtn = drawer.locator('.mobile-drawer__footer').getByRole('button', {
      name: dest.label,
      exact: true,
    });
    await footerBtn.click();
  } else {
    // Some drawer entries (e.g. Flashcards) may render a trailing due-count badge inside the button.
    const labelWithOptionalCount = new RegExp(`^\\s*${escapeRegExp(dest.label)}(?:\\s*\\d+)?\\s*$`);
    const placeBtn = drawer.locator('button.mobile-drawer__place').filter({
      hasText: labelWithOptionalCount,
    }).first();
    await placeBtn.scrollIntoViewIfNeeded();
    await placeBtn.click();
  }

  await expect(drawer).toHaveCount(0);
  await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
}

async function readPersistedSnapshot(page) {
  return page.evaluate(
    ({ dbName, storeName, key }) =>
      new Promise((resolvePromise, rejectPromise) => {
        const req = indexedDB.open(dbName, 1);
        req.onupgradeneeded = () => {
          const db = req.result;
          if (!db.objectStoreNames.contains(storeName)) {
            db.createObjectStore(storeName);
          }
        };
        req.onerror = () => rejectPromise(req.error || new Error(`Failed to open IndexedDB ${dbName}`));
        req.onsuccess = () => {
          const db = req.result;
          try {
            const tx = db.transaction(storeName, 'readonly');
            const getReq = tx.objectStore(storeName).get(key);
            getReq.onerror = () => {
              db.close();
              rejectPromise(getReq.error || new Error(`Failed to read IndexedDB key ${key}`));
            };
            getReq.onsuccess = () => {
              const value = typeof getReq.result === 'string' ? getReq.result : null;
              db.close();
              resolvePromise(value);
            };
          } catch (err) {
            db.close();
            rejectPromise(err);
          }
        };
      }),
    {
      dbName: SNAPSHOT_DB_NAME,
      storeName: SNAPSHOT_STORE_NAME,
      key: SNAPSHOT_KEY,
    },
  );
}

test.beforeAll(async () => {
  assertBuiltSitePresent(siteDir);
  server = createStaticSiteServer(siteDir);
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const { port } = server.address();
  baseUrl = `http://127.0.0.1:${port}`;
});

test.afterAll(async () => {
  if (server) {
    await new Promise((ok) => server.close(ok));
  }
});

test('boots real brulion_wasm module with seeded Journal content and zero crash regression', async ({ page }, testInfo) => {
  const errors = attachErrorCollectors(page);
  const isMobile = testInfo.project.name === 'mobile';

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await assertNoObjectObjectText(page);

  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');

  // Seeded starter notes from `src-wasm/src/demo.rs` prove the live Rust WASM vault mounted.
  const journal = page.getByTestId('journal-view');
  await expect(journal).toContainText('Witaj w Brulionie');
  await expect(journal).toContainText('Architektura WASM');
  // The stream as in v0.38: "N days with notes" + "Go to day…" above the days, nothing between
  // a day's date and its blocks.
  await expect(page.getByTestId('journal-stream-meta')).toBeVisible();
  await expect(journal.locator('.journal-day--today .day-heading')).toBeVisible();
  await expect(page.getByTestId('today-summary-strip')).toHaveCount(0);
  await expect(journal.locator('form.quick-capture')).toHaveCount(0);

  const shell = page.getByTestId('app-shell');
  if (isMobile) {
    await expect(shell).toHaveAttribute('data-viewport', 'phone');
    await expect(page.getByTestId('mobile-appbar')).toBeVisible();
    await expect(page.getByTestId('mobile-pill')).toBeVisible();
    await expect(page.getByTestId('desktop-rail')).toHaveCount(0);

    const metrics = await page.evaluate(() => ({
      docScrollWidth: document.documentElement.scrollWidth,
      bodyScrollWidth: document.body.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    expect(
      metrics.docScrollWidth,
      `Mobile document horizontal overflow: scrollWidth=${metrics.docScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
    expect(
      metrics.bodyScrollWidth,
      `Mobile body horizontal overflow: scrollWidth=${metrics.bodyScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
  } else {
    await expect(shell).toHaveAttribute('data-viewport', 'desktop');
    await expect(page.getByTestId('desktop-rail')).toBeVisible();
    await expect(page.getByTestId('page-tree')).toBeVisible();
    await expect(page.getByTestId('status-bar')).toBeVisible();
    await expect(page.getByTestId('mobile-pill')).toHaveCount(0);
  }

  errors.assertClean();
});

// A finger's click comes once it is up, to what is under it by then. Neither a mouse nor events made by
// script show that.
test('a tap that selects a shape on a phone presses no button of the bar that comes up under it', async ({ page, context }, testInfo) => {
  test.skip(testInfo.project.name !== 'mobile', 'a touch screen');
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await page.keyboard.press('Control+k');
  await page.locator('input.palette-input').fill('Rysun');
  await page.locator('.palette-list [role="option"]').filter({ hasText: /rysun/i }).first().click();
  const canvas = page.getByTestId('drawing-svg-canvas');
  await expect(canvas).toBeVisible();
  const shapes = canvas.locator('[data-element-id]');
  // Chromium takes touches that follow one another at once for a double tap, and drops a click.
  const rest = () => page.waitForTimeout(400);
  const choose = async (tool) => {
    await rest();
    await page.getByTestId(`drawing-tool-${tool}`).tap();
    await expect(page.getByTestId(`drawing-tool-${tool}`)).toHaveAttribute('aria-pressed', 'true');
  };
  const cdp = await context.newCDPSession(page);
  const touch = (type, ...touchPoints) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints });

  // One tap at each part of a shape that is nearly as large as what is free of the canvas.
  for (const [across, down] of [[0.15, 0.2], [0.35, 0.2], [0.5, 0.5], [0.65, 0.8], [0.85, 0.2], [0.85, 0.8]]) {
    await choose('rect');
    await rest();
    const from = await canvas.boundingBox();
    const tools = await page.getByTestId('drawing-tool-dock').boundingBox();
    const shape = { x: from.x + 40, y: tools.y + tools.height + 60, width: 220, height: 130 };
    const { x, y, width, height } = shape;
    await touch('touchStart', { x, y });
    await touch('touchMove', { x: x + width / 2, y: y + height / 2 });
    await touch('touchMove', { x: x + width, y: y + height });
    await touch('touchEnd');
    await expect(shapes).toHaveCount(1);
    await choose('select');
    // (The canvas may have moved with the row of the tool.)
    const moved = (await canvas.boundingBox()).y - from.y;
    await page.touchscreen.tap(x + width * across, y + moved + height * down);
    await expect(page.getByTestId('drawing-selection-bar')).toBeVisible();
    await rest();
    await expect(shapes, `a tap at ${across}, ${down}`).toHaveCount(1);
    // Its own buttons work.
    await page.getByTestId('drawing-delete-selection-btn').tap();
    await expect(shapes).toHaveCount(0);
  }
});

test('navigates cleanly across all core views via Desktop and Mobile chrome with zero mobile horizontal overflow', async ({ page }, testInfo) => {
  const errors = attachErrorCollectors(page);
  const isMobile = testInfo.project.name === 'mobile';

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  for (const dest of CORE_DESTINATIONS) {
    await navigateViaChrome(page, isMobile, dest);
    await assertNoObjectObjectText(page);
    if (isMobile) {
      await assertNoMobileHorizontalOverflow(page, dest.id);
    }
  }

  // Also cover opening an actual note page (`page-view`) in the mobile overflow sweep.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  await expect(page.getByTestId('page-view')).toBeVisible();
  await assertNoObjectObjectText(page);
  if (isMobile) {
    await assertNoMobileHorizontalOverflow(page, 'page');
  }

  errors.assertClean();
});

test('captures notes/tasks, toggles completion, switches theme & language, and persists via IndexedDB across reload', async ({ page }, testInfo) => {
  const errors = attachErrorCollectors(page);
  const isMobile = testInfo.project.name === 'mobile';

  const CAPTURED_NOTE = 'E2E Persist Smoke 98765';
  const CAPTURED_TASK = 'E2E Persist Task 98765';

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // 1. Quick-capture a unique note into today's Journal (the palette's "Szybka notatka") and
  //    verify immediate rendering.
  const journal = page.getByTestId('journal-view');
  await page.keyboard.press('Control+k');
  const palette = page.getByLabel('Wpisz polecenie lub nazwę strony…');
  await palette.fill('Szybka notatka');
  await palette.press('Enter');
  const captureTextarea = page.getByTestId('capture-textarea');
  await captureTextarea.fill(CAPTURED_NOTE);
  await page.getByTestId('capture-save-btn').click();
  await expect(page.getByTestId('quick-capture')).toHaveCount(0);
  await expect(journal).toContainText(CAPTURED_NOTE);

  // 2. Navigate to Tasks, add a unique task, toggle it complete, and verify it moves to Done.
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS[0]);
  const tasksView = page.getByTestId('tasks-view');
  const taskInput = tasksView.locator('form.task-add-bar input[type="text"]');
  await taskInput.fill(CAPTURED_TASK);
  await taskInput.press('Enter');
  await expect(taskInput).toHaveValue('');
  await expect(tasksView).toContainText(CAPTURED_TASK);

  const openTaskCheckbox = tasksView.getByRole('checkbox', { name: CAPTURED_TASK });
  await expect(openTaskCheckbox).toBeVisible();
  await expect(openTaskCheckbox).toHaveAttribute('aria-checked', 'false');
  await scrollCenter(openTaskCheckbox);
  await openTaskCheckbox.click();
  await expect(openTaskCheckbox).toHaveCount(0);

  const doneFilterChip = tasksView.locator('.filter-row button', { hasText: 'Ukończone' });
  await scrollCenter(doneFilterChip, 'center');
  await doneFilterChip.click();
  const doneTaskCheckbox = tasksView.getByRole('checkbox', { name: CAPTURED_TASK });
  await expect(doneTaskCheckbox).toBeVisible();
  await expect(doneTaskCheckbox).toHaveAttribute('aria-checked', 'true');

  // 3. Navigate to Settings, verify mobile Settings rows never clip horizontally,
  //    then switch Dark (Nocny 2) -> Light (Papier 2), and Polish -> English.
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');

  if (isMobile) {
    for (const secId of ['security', 'vault', 'sync', 'backups']) {
      const navBtn = settingsView.getByTestId(`settings-nav-${secId}`);
      await scrollCenter(navBtn);
      await navBtn.click();
      const clipped = await page.evaluate(() => {
        const pane = document.querySelector('[data-testid="settings-content-pane"]');
        if (!pane) return [];
        const vw = window.innerWidth;
        const paneRight = pane.getBoundingClientRect().right;
        const items = pane.querySelectorAll(
          '.sheet-row, .sheet-row button, .sheet-row .b-chip, .settings-code-meta, .settings-conflicts-actions, .settings-vault-actions',
        );
        const bad = [];
        for (const el of items) {
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 || rect.height === 0) continue;
          if (rect.right > vw + 1 || rect.right > paneRight + 2) {
            bad.push({
              cls: String(el.className || ''),
              text: (el.textContent || '').trim().slice(0, 50),
              right: Math.round(rect.right),
              vw,
              paneRight: Math.round(paneRight),
            });
          }
        }
        return bad;
      });
      expect(
        clipped,
        `Mobile Settings section "${secId}" clipped elements past viewport/pane edge`,
      ).toEqual([]);
      await page.getByTestId('mobile-back-btn').click();
    }
    const appearanceNavBtn = settingsView.getByTestId('settings-nav-appearance');
    await scrollCenter(appearanceNavBtn);
    await appearanceNavBtn.click();
  }

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  const darkBg = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--brulion-bg').trim(),
  );
  expect(darkBg.length).toBeGreaterThan(0);

  const lightThemeRadio = settingsView.getByRole('radio', { name: 'Jasny', exact: true });
  await scrollCenter(lightThemeRadio);
  await lightThemeRadio.click();

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(lightThemeRadio).toHaveAttribute('aria-checked', 'true');
  const lightBg = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--brulion-bg').trim(),
  );
  expect(lightBg.length).toBeGreaterThan(0);
  expect(lightBg).not.toBe(darkBg);

  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const languageNavBtn = settingsView.locator('.settings-nav').getByRole('button', {
    name: 'Język',
    exact: true,
  });
  await scrollCenter(languageNavBtn);
  await languageNavBtn.click();

  const englishBtn = settingsView.getByRole('button', { name: /English/ });
  await scrollCenter(englishBtn);
  await englishBtn.click();

  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await expect(settingsView).toContainText('Interface language');

  // 4. Wait past `wasmPersistence.ts`'s 500ms debounce and confirm the IndexedDB snapshot saved
  //    both vault mutations and updated settings (Light theme + English UI language).
  await expect
    .poll(
      async () => {
        const raw = await readPersistedSnapshot(page);
        if (!raw) return null;
        const parsed = JSON.parse(raw);
        return {
          version: parsed.version,
          vaultPath: parsed.vaultPath,
          hasCapturedNote: raw.includes(CAPTURED_NOTE),
          hasCompletedTask: new RegExp(`\\[x\\]\\s+${escapeRegExp(CAPTURED_TASK)}`, 'i').test(raw),
          settingsDark: parsed.settings?.dark ?? null,
          settingsLanguage: parsed.settings?.language ?? null,
        };
      },
      { timeout: 10_000, intervals: [200, 300, 500] },
    )
    .toEqual({
      version: 1,
      vaultPath: '/brulion-web',
      hasCapturedNote: true,
      hasCompletedTask: true,
      settingsDark: false,
      settingsLanguage: 'en',
    });

  // 5. Full page reload: verify real WASM boots again and restores persisted notes, task state,
  //    Light theme (Papier 2), and English UI language.
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await assertNoObjectObjectText(page);

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  const reloadedBg = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--brulion-bg').trim(),
  );
  expect(reloadedBg).toBe(lightBg);

  const reloadedJournal = page.getByTestId('journal-view');
  await expect(reloadedJournal).toContainText(CAPTURED_NOTE);
  await expect(reloadedJournal).toContainText(CAPTURED_TASK);

  await navigateViaChrome(page, isMobile, {
    id: 'tasks',
    label: 'Tasks',
    viewTestId: 'tasks-view',
    mobileVia: 'pill',
  });
  const reloadedTasksView = page.getByTestId('tasks-view');
  const reloadedDoneChip = reloadedTasksView.locator('.filter-row button', { hasText: 'Done' });
  await scrollCenter(reloadedDoneChip, 'center');
  await reloadedDoneChip.click();

  const reloadedDoneCheckbox = reloadedTasksView.getByRole('checkbox', { name: CAPTURED_TASK });
  await expect(reloadedDoneCheckbox).toBeVisible();
  await expect(reloadedDoneCheckbox).toHaveAttribute('aria-checked', 'true');

  errors.assertClean();
});

test('creates & deletes notebooks and opens offline Brulion Documentation in real WASM', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  const assertNoMobileOverflow = async () => {
    if (!isMobile) return;
    const metrics = await page.evaluate(() => ({
      docScrollWidth: document.documentElement.scrollWidth,
      bodyScrollWidth: document.body.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    expect(
      metrics.docScrollWidth,
      `Mobile document horizontal overflow: scrollWidth=${metrics.docScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
    expect(
      metrics.bodyScrollWidth,
      `Mobile body horizontal overflow: scrollWidth=${metrics.bodyScrollWidth} > innerWidth=${metrics.innerWidth}`,
    ).toBeLessThanOrEqual(metrics.innerWidth + 1);
  };

  await page.goto(baseUrl, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const openVaultSwitcher = async () => {
    if (isMobile) {
      await page.getByTestId('mobile-avatar-btn').click();
      const drawer = page.getByTestId('mobile-drawer');
      await expect(drawer).toBeVisible();
      await drawer.getByTestId('mobile-vault-btn').click();
    } else {
      await page.getByTestId('rail-vault-btn').click();
    }
    const modal = page.getByTestId('vault-switcher-modal');
    await expect(modal).toBeVisible();
    return modal;
  };

  // 1. Create a second notebook in browser WASM and verify it activates.
  const switcher = await openVaultSwitcher();
  const nameInput = switcher.getByLabel('Nazwa brulionu');
  await scrollCenter(nameInput);
  await nameInput.fill('Notatki E2E');
  const createBtn = switcher.getByTestId('vault-create-form').locator('button[type="submit"]');
  await scrollCenter(createBtn);
  await createBtn.click();
  await expect(switcher).toHaveCount(0);
  await expect(page.getByTestId('journal-view')).toBeVisible();

  // 2. Open built-in offline Documentation from Vault Switcher, verify guide renders, and return.
  const switcherWithTwo = await openVaultSwitcher();
  await expect(switcherWithTwo.getByTestId('vault-docs-section')).toBeVisible();
  const openDocsBtn = switcherWithTwo.getByTestId('vault-open-docs-btn');
  await scrollCenter(openDocsBtn);
  await openDocsBtn.click();

  const docsBanner = page.getByTestId('docs-vault-banner');
  await expect(docsBanner).toBeVisible();
  await expect(docsBanner).toContainText('Dokumentacja Brulionu');
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  await expect(pageView).toContainText('Pierwsze kroki');
  await assertNoObjectObjectText(page);
  await assertNoMobileOverflow();

  // Return to user's notebook via banner button.
  await docsBanner.getByTestId('docs-back-to-vault-btn').click();
  await expect(docsBanner).toHaveCount(0);
  await expect(page.getByTestId('journal-view')).toBeVisible();

  // 3. Delete the newly created notebook -> switches back cleanly to the starter notebook.
  const switcherForDelete = await openVaultSwitcher();
  const deleteBtn = switcherForDelete.getByTestId('vault-delete-btn-/brulion-notebooks/notatki-e2e');
  await expect(deleteBtn).toBeVisible();
  await scrollCenter(deleteBtn);
  await deleteBtn.click();

  const confirmBox = switcherForDelete.getByTestId('vault-delete-confirm');
  await expect(confirmBox).toBeVisible();
  const confirmDeleteBtn = confirmBox.getByTestId('vault-delete-files-btn');
  await scrollCenter(confirmDeleteBtn);
  await confirmDeleteBtn.click();

  await expect(
    switcherForDelete.getByTestId('vault-row-/brulion-notebooks/notatki-e2e'),
  ).toHaveCount(0);
  await expect(switcherForDelete.getByTestId('vault-row-/brulion-web')).toBeVisible();

  // Close modal and verify zero runtime/layout errors.
  await page.keyboard.press('Escape');
  await expect(switcherForDelete).toHaveCount(0);
  await assertNoMobileOverflow();

  errors.assertClean();
});

test('PR1 regressions: Source mode auto-save on mode switch (B1), Import/Export clean load (B2), visible switch tracks in Light theme (M7)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // B1: Open an existing page via All Pages, edit in Source mode with Polish diacritics,
  //     and switch directly to Outline & Reading without clicking Save.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  const firstPageBtn = allPagesView.getByRole('listbox').getByRole('button').first();
  await expect(firstPageBtn).toBeVisible();
  await firstPageBtn.click();

  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const sourceTextarea = pageView.locator('textarea.page-source-editor');
  await expect(sourceTextarea).toBeVisible();

  const markerOutline = 'Zażółć gęślą jaźń — autozapis konspekt';
  const markerReading = 'Druga linia ąćęłńóśźż — czytanie';
  await sourceTextarea.fill(`- ${markerOutline}`);
  // Switch directly to Outline WITHOUT clicking Save
  await switchPageMode('Konspekt');
  await expect(pageView).toContainText(markerOutline);

  // Switch back to Source, append another line, switch directly to Reading WITHOUT clicking Save
  await switchPageMode('Źródło');
  await expect(sourceTextarea).toBeVisible();
  await sourceTextarea.fill(`- ${markerOutline}\n- ${markerReading}`);
  await switchPageMode('Czytanie');
  await expect(page.getByTestId('page-reading-view')).toContainText(markerReading);

  // B2: Open Settings -> Import / export and verify no uncaught pageerror (`Unknown export format`)
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');

  const ioNavBtn = settingsView.getByTestId('settings-nav-io');
  await scrollCenter(ioNavBtn);
  await ioNavBtn.click();
  await expect(settingsView.getByTestId('settings-content-pane')).toBeVisible();
  await expect(settingsView.getByTestId('settings-io-section')).toBeVisible();
  await expect
    .poll(async () => settingsView.getByTestId('io-importer-select').locator('option').count())
    .toBeGreaterThan(0);

  // M7: Switch to Light theme (Papier 2), open Editor settings, and verify .b-switch__track is visible
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const appearanceNavBtn = settingsView.getByTestId('settings-nav-appearance');
  await scrollCenter(appearanceNavBtn);
  await appearanceNavBtn.click();
  const lightThemeRadio = settingsView.getByRole('radio', { name: 'Jasny', exact: true });
  await scrollCenter(lightThemeRadio);
  await lightThemeRadio.click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');

  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const editorNavBtn = settingsView.getByTestId('settings-nav-editor');
  await scrollCenter(editorNavBtn);
  await editorNavBtn.click();

  const tracks = settingsView.locator('.b-switch .b-switch__track');
  await expect(tracks.first()).toBeVisible();
  const trackMetrics = await tracks.first().evaluate((el) => {
    const rect = el.getBoundingClientRect();
    const cs = getComputedStyle(el);
    return {
      width: Math.round(rect.width),
      height: Math.round(rect.height),
      bg: cs.backgroundColor,
    };
  });
  expect(trackMetrics.width).toBeGreaterThanOrEqual(30);
  expect(trackMetrics.height).toBeGreaterThanOrEqual(16);
  expect(trackMetrics.bg).not.toBe('rgba(0, 0, 0, 0)');
  expect(trackMetrics.bg).not.toBe('rgb(255, 255, 255)');

  errors.assertClean();
});

test('PR2 regressions: query blocks render (M4), Calendar refreshes on new task (M8), Extensions Live View renders (M11), empty vault resets state (M1)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // M8: Add a new task due today in Tasks and verify Calendar reflects it immediately.
  const newTaskTitle = 'Raport kwartalny ąćęłńóśźż';
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS[0]);
  const tasksView = page.getByTestId('tasks-view');
  const taskInput = tasksView.locator('form.task-add-bar input[type="text"]');
  await taskInput.fill(newTaskTitle);
  await taskInput.press('Enter');
  await expect(tasksView).toContainText(newTaskTitle);

  const calendarDest = CORE_DESTINATIONS.find((d) => d.id === 'calendar');
  await navigateViaChrome(page, isMobile, calendarDest);
  const calendarView = page.getByTestId('calendar-view');
  await expect(calendarView).toContainText(newTaskTitle);

  // M4: Embedded ```query block renders results in Outline mode instead of hanging on "Renderowanie…".
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  await allPagesView.getByRole('listbox').getByRole('button').first().click();

  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const sourceTextarea = pageView.locator('textarea.page-source-editor');
  await sourceTextarea.fill('```query\ntype:tasks status:open\n```');
  await switchPageMode('Konspekt');
  await expect(pageView).toContainText(newTaskTitle);
  await expect(pageView).not.toContainText('Renderowanie…');

  // M11: Extensions -> Live View renders visible UI nodes for built-in WASM plugins (not blank).
  const extensionsDest = CORE_DESTINATIONS.find((d) => d.id === 'extensions');
  if (!isMobile) {
    // Hover rail first so layout stabilizes before clicking lower destination (M2 fixed separately).
    const rail = page.getByTestId('desktop-rail');
    await rail.hover();
    await expect(rail).toHaveAttribute('data-expanded', 'true');
    await waitForRailWidthStable(rail, (w) => w >= 160);
  }
  await navigateViaChrome(page, isMobile, extensionsDest);
  const extView = page.getByTestId('extensions-view');
  const liveTab = extView.getByRole('tab', { name: 'Widok na żywo', exact: true });
  await scrollCenter(liveTab);
  await liveTab.click();
  await expect(extView.locator('.ext-live-surface, .ext-view-renderer').first()).toBeVisible();
  const liveTextLen = await extView
    .locator('.ext-live-surface, .ext-view-renderer')
    .first()
    .evaluate((el) => (el.innerText || '').trim().length);
  expect(liveTextLen).toBeGreaterThan(15);

  // M1: Creating a new empty notebook clears previous notebook's tasks, day plan, and notification count.
  if (isMobile) {
    const appbar = page.getByTestId('mobile-appbar');
    const directMenuBtn = appbar.getByRole('button', { name: 'Otwórz menu nawigacji' });
    if ((await directMenuBtn.count()) > 0) {
      await directMenuBtn.click();
    } else {
      await appbar.getByTestId('mobile-overflow-btn').click();
      await page
        .getByTestId('mobile-overflow-menu')
        .getByRole('menuitem', { name: 'Otwórz menu nawigacji' })
        .click();
    }
    const drawer = page.getByTestId('mobile-drawer');
    await expect(drawer).toBeVisible();
    await drawer.getByTestId('mobile-vault-btn').click();
  } else {
    await page.getByTestId('rail-vault-btn').click();
  }
  const switcher = page.getByTestId('vault-switcher-modal');
  await expect(switcher).toBeVisible();
  const nameInput = switcher.getByLabel('Nazwa brulionu');
  await scrollCenter(nameInput);
  await nameInput.fill('Pusty Brulion ąćęłńóśźż');
  const createBtn = switcher.getByTestId('vault-create-form').locator('button[type="submit"]');
  await scrollCenter(createBtn);
  await createBtn.click();
  await expect(switcher).toHaveCount(0);

  const emptyJournal = page.getByTestId('journal-view');
  await expect(emptyJournal).toBeVisible();
  await expect(emptyJournal).not.toContainText(newTaskTitle);
  await expect(emptyJournal).not.toContainText('18:00');

  errors.assertClean();
});

test('PR3 regressions: Reading mode rich blocks (M3), core keyboard shortcuts (M9), and folders + PageTree move (M10)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // M3: Open a page, fill rich Markdown (callout, table, fenced code, query, doing task),
  //     and verify Reading mode renders every construct cleanly (no raw fences/pipes/[!note]).
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('listbox').getByRole('button').first().click();

  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const richMd = [
    '> [!note] Ważna uwaga',
    '> Treść calloutu ąćęłńóśźż',
    '',
    '| Produkt | Cena |',
    '|---|---:|',
    '| **Chleb** | 12 |',
    '',
    '```typescript',
    'const wynik = 42;',
    '```',
    '',
    '```query',
    'type:tasks status:open',
    '```',
    '',
    '- [/] Zadanie w trakcie ąćęłńóśźż',
  ].join('\n');
  await pageView.locator('textarea.page-source-editor').fill(richMd);
  await switchPageMode('Czytanie');

  const readingView = page.getByTestId('page-reading-view');
  await expect(readingView).toBeVisible();
  await expect(readingView.locator('.ofm-callout')).toContainText('Ważna uwaga');
  await expect(readingView.locator('.ofm-callout')).toContainText('Treść calloutu ąćęłńóśźż');
  await expect(readingView).not.toContainText('[!note]');
  await expect(readingView.locator('table')).toContainText('Chleb');
  await expect(readingView).not.toContainText('|---|---:|');
  await expect(readingView.locator('pre, code').filter({ hasText: 'const wynik = 42;' }).first()).toBeVisible();
  await expect(readingView).not.toContainText('```typescript');
  await expect(readingView).not.toContainText('```query');
  await expect(readingView).toContainText('Zadanie w trakcie ąćęłńóśźż');

  if (!isMobile) {
    // M9: Verify Ctrl+E, Ctrl+/, Ctrl+,, and Ctrl+N with immediate title focus & selection.
    await page.keyboard.press('Control+e');
    await expect(pageView.locator('textarea.page-source-editor')).toBeVisible();
    await page.keyboard.press('Control+e');
    await expect(pageView.locator('textarea.page-source-editor')).toHaveCount(0);

    await page.keyboard.press('Control+/');
    await expect(page.getByTestId('shortcuts-modal')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('shortcuts-modal')).toHaveCount(0);

    await page.keyboard.press('Control+,');
    await expect(page.getByTestId('settings-view')).toBeVisible();

    await page.keyboard.press('Control+n');
    await expect(page.getByTestId('page-view')).toBeVisible();
    await expect
      .poll(async () => page.evaluate(() => document.activeElement?.tagName))
      .toBe('INPUT');
    await page.keyboard.type('Notatka ze skrótu ąćęłńóśźż');
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('page-tree')).toContainText('Notatka ze skrótu ąćęłńóśźż');

    // M10: Create a folder via PageTree button and move the newly created page into it via right-click context menu.
    const pageTree = page.getByTestId('page-tree');
    await pageTree.getByTestId('pagetree-new-folder-btn').click();
    const createModal = page.getByTestId('folder-create-modal');
    await expect(createModal).toBeVisible();
    await createModal.getByTestId('folder-name-input').fill('Projekty ąćęłńóśźż');
    await createModal.getByTestId('folder-modal-submit').click();
    await expect(createModal).toHaveCount(0);
    await expect(pageTree).toContainText('Projekty ąćęłńóśźż');

    const pageRowBtn = pageTree.getByRole('button', { name: /Notatka ze skrótu ąćęłńóśźż/ }).first();
    await scrollCenter(pageRowBtn);
    await pageRowBtn.click({ button: 'right' });
    const ctxMenu = page.getByTestId('pagetree-context-menu');
    await expect(ctxMenu).toBeVisible();
    await ctxMenu.getByTestId('pagetree-ctx-move').click();

    const moveModal = page.getByTestId('page-move-modal');
    await expect(moveModal).toBeVisible();
    await moveModal
      .getByTestId('page-move-folder-list')
      .getByRole('option', { name: /Projekty ąćęłńóśźż/ })
      .click();
    await moveModal.getByTestId('folder-modal-submit').click();
    await expect(moveModal).toHaveCount(0);
    await expect(pageTree).toContainText('Notatka ze skrótu ąćęłńóśźż');
  }

  errors.assertClean();
});

test('PR4 regressions: Rail hover 0px shift (M2), Sketch toolbar non-overlapping (M5), Phone block edit wraps (M12), TabStrip scrolls active tab (M13), Phone drawer has Bases (M14)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  if (!isMobile) {
    // M2: Hovering Desktop Rail causes 0px vertical shift on lower destinations.
    const rail = page.getByTestId('desktop-rail');
    await page.mouse.move(640, 400);
    await expect(rail).toHaveAttribute('data-expanded', 'false');
    await waitForRailWidthStable(rail, (w) => w <= 80);
    const searchBtn = rail.getByRole('button', { name: 'Szukaj', exact: true });
    const extBtn = rail.getByRole('button', { name: 'Rozszerzenia', exact: true });
    const beforeSearchY = (await searchBtn.boundingBox()).y;
    const beforeExtY = (await extBtn.boundingBox()).y;

    await rail.hover();
    await expect(rail).toHaveAttribute('data-expanded', 'true');
    await waitForRailWidthStable(rail, (w) => w >= 160);
    const afterSearchY = (await searchBtn.boundingBox()).y;
    const afterExtY = (await extBtn.boundingBox()).y;
    expect(Math.abs(afterSearchY - beforeSearchY)).toBeLessThanOrEqual(1);
    expect(Math.abs(afterExtY - beforeExtY)).toBeLessThanOrEqual(1);

    // M13: Open 6 destinations to overflow TabStrip; active tab stays visible inside scroller and never overlaps tools.
    for (const label of ['Kalendarz', 'Zadania', 'Nawyki', 'Fiszki', 'Siłownia', 'Tablica']) {
      await rail.getByRole('button', { name: label, exact: true }).click();
    }
    await expect(page.getByTestId('canvas-view')).toBeVisible();
    await expect(async () => {
      const tabMetrics = await page.evaluate(() => {
        const strip = document.querySelector('[data-testid="tab-strip"]');
        const active = strip?.querySelector('.shell-tab--active');
        const tools = strip?.querySelector('.shell-tabs__tools');
        if (!strip || !active || !tools) return null;
        const a = active.getBoundingClientRect();
        const t = tools.getBoundingClientRect();
        return {
          activeRight: a.right,
          activeLeft: a.left,
          toolsLeft: t.left,
          stripLeft: strip.getBoundingClientRect().left,
        };
      });
      expect(tabMetrics).not.toBeNull();
      expect(tabMetrics.activeRight).toBeLessThanOrEqual(tabMetrics.toolsLeft + 1);
      expect(tabMetrics.activeLeft).toBeGreaterThanOrEqual(tabMetrics.stripLeft - 1);
    }).toPass({ timeout: 5_000 });
  } else {
    // M14: Phone navigation drawer includes Bases (`Bazy`) and opens bases-view.
    await page.getByTestId('mobile-avatar-btn').click();
    const drawer = page.getByTestId('mobile-drawer');
    await expect(drawer).toBeVisible();
    const basesBtn = drawer.locator('button.mobile-drawer__place').filter({ hasText: /^Bazy$/ }).first();
    await expect(basesBtn).toBeVisible();
    await basesBtn.click();
    await expect(page.getByTestId('bases-view')).toBeVisible();

    // M12: Tapping a wrapped multi-line block on Phone expands textarea height (> 1 line) instead of clipping to 1 line.
    const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
    await navigateViaChrome(page, isMobile, allPagesDest);
    await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/ }).first().click();
    const pageView = page.getByTestId('page-view');
    await expect(pageView).toBeVisible();
    const longBlock = pageView.locator('.block-row').filter({ hasText: /przeglądarce|offline/i }).first();
    await scrollCenter(longBlock);
    await longBlock.click();
    const textarea = pageView.locator('textarea.block-input').first();
    await expect(textarea).toBeVisible();
    const box = await textarea.boundingBox();
    expect(box.height).toBeGreaterThan(42);
  }

  // M5: Canvas -> Sketch / drawing toolbar sits below header with zero vertical overlap, and zoom pill is within viewport.
  const canvasDest = CORE_DESTINATIONS.find((d) => d.id === 'canvas');
  await navigateViaChrome(page, isMobile, canvasDest);
  const canvasView = page.getByTestId('canvas-view');
  const sketchTab = canvasView.getByRole('tab', { name: /Szkic|Sketch/i }).first();
  await scrollCenter(sketchTab);
  await sketchTab.click();
  await expect(sketchTab).toHaveAttribute('aria-selected', 'true');

  await expect(async () => {
    const sketchMetrics = await page.evaluate(() => {
      const view = document.querySelector('[data-testid="canvas-view"]');
      const title = view?.querySelector('.view-title');
      const toolbar = view?.querySelector('.drawing-board__toolbar, .ink-dock');
      const zoom = view?.querySelector('.ink-zoom');
      if (!title || !toolbar) return null;
      const tr = title.getBoundingClientRect();
      const tb = toolbar.getBoundingClientRect();
      const zr = zoom?.getBoundingClientRect();
      return {
        titleBottom: Math.round(tr.bottom),
        toolbarTop: Math.round(tb.top),
        zoomBottom: zr ? Math.round(zr.bottom) : null,
        vh: window.innerHeight,
        scrollWidth: document.documentElement.scrollWidth,
        vw: window.innerWidth,
      };
    });
    expect(sketchMetrics).not.toBeNull();
    expect(sketchMetrics.toolbarTop).toBeGreaterThanOrEqual(sketchMetrics.titleBottom - 2);
    if (sketchMetrics.zoomBottom !== null) {
      expect(sketchMetrics.zoomBottom).toBeLessThanOrEqual(sketchMetrics.vh);
    }
    if (isMobile) {
      expect(sketchMetrics.scrollWidth).toBeLessThanOrEqual(sketchMetrics.vw + 1);
    }
  }).toPass({ timeout: 5_000 });

  errors.assertClean();
});

test('PR5 regressions: spellcheck (m1), live language switch (m2), tags counts/highlight (m4), security lock (m5), toast dedup/dismiss (m6), MemFs date (m7), inspector links (m8), WASM backup download & snapshot (m14)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // m7: All Pages seeded timestamps use current browser clock, never hardcoded 2026-10-14 / Oct 14.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  await expect(allPagesView).toBeVisible();
  await expect(allPagesView).not.toContainText('2026-10-14');
  await expect(allPagesView).not.toContainText('14 paź');
  await expect(allPagesView).not.toContainText('Oct 14');

  // m1: Starter page has zero false-positive spellcheck underlines.
  await allPagesView.getByRole('button', { name: /Witaj w Brulionie/ }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  await expect(pageView.locator('.block-row').first()).toBeVisible();
  await expect
    .poll(async () =>
      page.evaluate(() => {
        const cfg = JSON.parse(window.__BRULION_WASM__.rpc('spell.getConfig', '{}'));
        const blocks = Array.from(document.querySelectorAll('[data-testid="page-view"] .block-row'))
          .map((el) => (el.textContent || '').trim())
          .filter(Boolean);
        const totalMarks = blocks.reduce((sum, text) => {
          const res = JSON.parse(
            window.__BRULION_WASM__.rpc(
              'spell.check',
              JSON.stringify({ text, languages: cfg.languages || ['pl'] }),
            ),
          );
          return sum + (Array.isArray(res.marks) ? res.marks.length : 0);
        }, 0);
        return {
          hasBlocks: blocks.length > 0,
          totalMarks,
          badgeCount: document.querySelectorAll(
            '[data-testid="page-view"] [data-testid="page-spellcheck-count"]',
          ).length,
        };
      }),
    )
    .toEqual({ hasBlocks: true, totalMarks: 0, badgeCount: 0 });
  await expect(pageView.locator('[data-testid="page-spellcheck-count"]')).toHaveCount(0);

  // m8 (Desktop): Inspector clears page-specific Links when navigating away to Tasks.
  if (!isMobile) {
    const inspector = page.getByTestId('inspector');
    if (await inspector.isVisible()) {
      await inspector.getByRole('tab', { name: /Linki|Links/i }).click();
    }
    await navigateViaChrome(page, isMobile, CORE_DESTINATIONS[0]);
    if (await inspector.isVisible()) {
      await expect(inspector).not.toContainText('Witaj w Brulionie');
    }
  }

  // m4: Tags view parent count >= child count and highlighted <mark> matches selected tag cleanly.
  const tagsDest = CORE_DESTINATIONS.find((d) => d.id === 'tags');
  await navigateViaChrome(page, isMobile, tagsDest);
  const tagsView = page.getByTestId('tags-view');
  await expect(tagsView).toBeVisible();
  const parentCountText = await tagsView.getByTestId('tags-node-count-brulion').innerText();
  const childCountText = await tagsView.getByTestId('tags-node-count-brulion__wasm').innerText();
  expect(Number(parentCountText.trim())).toBeGreaterThanOrEqual(Number(childCountText.trim()));
  await tagsView.getByTestId('tags-node-brulion__wasm').click();
  const firstMark = tagsView.locator('.tg-snippet mark.tg-snippet__tag').first();
  await expect(firstMark).toBeVisible();
  await expect(firstMark).toContainText('#brulion/wasm');

  // m5: Settings -> Security shows PIN inactive and disables Lock now when no PIN is set.
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');
  const secNav = settingsView.getByTestId('settings-nav-security');
  await scrollCenter(secNav);
  await secNav.click();
  const lockNowBtn = settingsView.getByTestId('settings-security-lock-now-btn');
  await expect(lockNowBtn).toBeVisible();
  await expect(lockNowBtn).toBeDisabled();

  // m6 + m14: Settings -> Backups creates a backup with 1 deduplicated toast that auto-dismisses,
  //           exposes Download ZIP backed by real ZIP bytes, and shows Browser Snapshot Export/Import.
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const backupsNav = settingsView.getByTestId('settings-nav-backups');
  await scrollCenter(backupsNav);
  await backupsNav.click();
  await expect(settingsView.getByTestId('settings-browser-snapshot-card')).toBeVisible();
  await expect(settingsView.getByTestId('settings-snapshot-export-btn')).toBeVisible();
  await expect(settingsView.getByTestId('settings-snapshot-import-btn')).toBeVisible();

  const createBackupBtn = settingsView
    .locator('[data-testid="settings-content-pane"] button')
    .filter({ hasText: /Utwórz kopię|Create backup/i })
    .first();
  await scrollCenter(createBackupBtn);
  await createBackupBtn.click();

  const downloadBtn = settingsView.locator('[data-testid^="backup-download-"]').first();
  await expect(downloadBtn).toBeVisible();
  const backupTestId = await downloadBtn.getAttribute('data-testid');
  const backupName = backupTestId.replace(/^backup-download-/, '');
  const zipHeader = await page.evaluate((name) => {
    const bytes = window.__BRULION_WASM__?.readBackupBytes?.(name);
    return bytes ? Array.from(bytes.slice(0, 4)) : null;
  }, backupName);
  expect(zipHeader).toEqual([0x50, 0x4b, 0x03, 0x04]);

  // m6: Only 1 toast for backup creation (no duplicate), and it auto-dismisses within 6s.
  await expect(page.locator('.b-toast-stack .b-toast')).toHaveCount(1);
  await expect(page.locator('.b-toast-stack .b-toast')).toHaveCount(0, { timeout: 6500 });

  // m2: Live language switch PL -> DE updates the Journal stream ("Tage mit Notizen", "Heute") & PageTree ("Seiten") without reload.
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
  }
  const langNav = settingsView.getByTestId('settings-nav-language');
  await scrollCenter(langNav);
  await langNav.click();
  const deBtn = settingsView.getByRole('button', { name: /Deutsch/i });
  await scrollCenter(deBtn);
  await deBtn.click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');

  if (!isMobile) {
    await page.getByTestId('desktop-rail').getByRole('button', { name: 'Tagebuch', exact: true }).click();
    await expect(page.getByTestId('page-tree')).toContainText('Seiten');
  } else {
    await page.getByTestId('mobile-back-btn').click();
    await page.getByTestId('mobile-pill').getByRole('button', { name: 'Tagebuch', exact: true }).click();
  }
  const journalView = page.getByTestId('journal-view');
  await expect(journalView).toBeVisible();
  // The stream's own words and the days' dates follow the language at once.
  await expect(journalView.getByTestId('journal-stream-meta')).toContainText('Tage mit Notizen');
  await expect(journalView.getByTestId('journal-stream-meta')).toContainText('Zu Tag springen…');
  await expect(journalView.locator('.journal-day--today')).toContainText('Heute');
  await expect(journalView).not.toContainText('days with notes');
  await expect(journalView).not.toContainText('Today');

  errors.assertClean();
});

test('PR6 regressions: Search chips & mobile replace (m11), Settings Android hidden on web & Layout i18n (m3/m14), AllPages tasks:ignore (m13#6), Math/Calc/Table (m9), Outliner task metadata & StatusBar count (m10)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // m11: Search view renders distinct spaced operator chips and exposes Search & Replace on Mobile too.
  const searchDest = CORE_DESTINATIONS.find((d) => d.id === 'search');
  await navigateViaChrome(page, isMobile, searchDest);
  const searchView = page.getByTestId('search-view');
  await expect(searchView).toBeVisible();
  const opChips = searchView.locator('.search-operator-chip, .search-ops button, .search-operators button');
  if ((await opChips.count()) >= 2) {
    const gapOk = await opChips.evaluateAll((els) => {
      const a = els[0].getBoundingClientRect();
      const b = els[1].getBoundingClientRect();
      return b.left - a.right >= 3 || b.top >= a.bottom;
    });
    expect(gapOk).toBe(true);
  }
  await expect(
    searchView.getByRole('button', { name: /Szukaj i zamień|Search & replace|Suchen & Ersetzen/i }).first(),
  ).toBeVisible();

  // m13#6: All Pages does not count `Daily Template` (`tasks: ignore`) as having open tasks.
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  const allPagesView = page.getByTestId('all-pages-view');
  const templateRow = allPagesView.getByRole('button', { name: /Szablon|Daily Template/i }).first();
  await expect(templateRow).toBeVisible();
  await expect(templateRow.locator('.all-pages-task-badge, [data-testid*="open-tasks"]')).toHaveCount(0);

  // m9 & m10: Open a page, write math \sum, inline `= 52 * 7`, bold table cell `**Suma**`, and a task with due/alarm metadata.
  await allPagesView.getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  const md = [
    '$$\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$$',
    '',
    'Wynik działania `= 52 * 7` dni.',
    '',
    '| Pole | Wartość |',
    '|---|---:|',
    '| **Suma** | 364 |',
    '',
    '- [ ] Zadanie z metadanymi ąćęłńóśźż 📅 2026-12-10 ⏰! 2026-12-10 18:00 ⏫',
  ].join('\n');
  await pageView.locator('textarea.page-source-editor').fill(md);
  await switchPageMode('Konspekt');

  // m9: stacked math limits, inline calc 364, and bold table cell without raw **
  await expect(pageView.locator('.brulion-math__op-stack')).toBeVisible();
  await expect(pageView).toContainText('364');
  await expect(pageView.locator('table strong').filter({ hasText: 'Suma' }).first()).toBeVisible();

  // m10: task row does not duplicate raw emoji date/alarm text alongside rendered chips
  const taskBlock = pageView.locator('.block-row').filter({ hasText: 'Zadanie z metadanymi' }).first();
  await expect(taskBlock).toBeVisible();
  await expect(taskBlock).not.toContainText('📅 2026-12-10');
  await expect(taskBlock).not.toContainText('⏰! 2026-12-10');

  // m10 (Desktop): Page stat pill and StatusBar word count agree (and StatusBar is localized).
  if (!isMobile) {
    const statPillText = await pageView.getByTestId('page-stats-pill').first().innerText();
    const statusWordCount = await page.getByTestId('statusbar-word-count').innerText();
    const pillWords = statPillText.match(/(\d+)\s*(?:słów|words|Wörter|słowa|słowo)/i)?.[1];
    const statusWords = statusWordCount.match(/(\d+)\s*(?:słów|words|Wörter|słowa|słowo)/i)?.[1];
    expect(pillWords).toBeTruthy();
    expect(statusWords).toBe(pillWords);
  }

  // m14 & m3: Settings hides Android section in browser WASM (even at 390px) and translates Layout More menu.
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');
  await expect(settingsView.getByTestId('settings-nav-android')).toHaveCount(0);

  const layoutNav = settingsView.getByTestId('settings-nav-layout');
  await scrollCenter(layoutNav);
  await layoutNav.click();
  await expect(settingsView).not.toContainText('newTab');
  await expect(settingsView).not.toContainText('qrCode');

  // m13#7 (Mobile): Tags Expand/Collapse controls stack above the tree (never beside it).
  if (isMobile) {
    await page.getByTestId('mobile-back-btn').click();
    const tagsDest = CORE_DESTINATIONS.find((d) => d.id === 'tags');
    await navigateViaChrome(page, isMobile, tagsDest);
    const tagsView = page.getByTestId('tags-view');
    const toolsBox = await tagsView.locator('.tg-tree-tools').boundingBox();
    const treeBox = await tagsView.getByTestId('tags-tree').boundingBox();
    expect(toolsBox).not.toBeNull();
    expect(treeBox).not.toBeNull();
    expect(treeBox.y).toBeGreaterThanOrEqual(toolsBox.y + toolsBox.height - 2);
  }

  errors.assertClean();
});

test('PR7 regressions: c1 Option A compact Desktop Page header + grouped More menu + calm Reading mode, and c2 empty title revert, unresolved wiki-link, pluralization & Calendar journal badge', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // c2: Journal Plan for the day uses proper singular form (never "1 items" / "1 Einträge")
  const journalView = page.getByTestId('journal-view');
  await expect(journalView).not.toContainText('1 items');
  await expect(journalView).not.toContainText('1 Einträge');

  // Open Welcome page
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  if (!isMobile) {
    // c1 Option A: Compact Desktop header (~95-145px vs old ~320px), grouped More menu, collapsible Properties
    const moreBtn = pageView.getByTestId('page-desktop-more-btn');
    await expect(moreBtn).toBeVisible();
    await expect(pageView.getByTestId('page-properties-toggle')).toBeVisible();

    const headerHeight = await pageView.evaluate((root) => {
      const title = root.querySelector('.page-title-input, input[aria-label]');
      const firstBlock = root.querySelector('.block-outliner, .block-row');
      if (!title || !firstBlock) return null;
      return Math.round(firstBlock.getBoundingClientRect().top - title.getBoundingClientRect().top);
    });
    expect(headerHeight).not.toBeNull();
    expect(headerHeight).toBeLessThan(200);

    await moreBtn.click();
    const moreMenu = pageView.getByTestId('page-desktop-more-menu');
    await expect(moreMenu).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(moreMenu).toHaveCount(0);

    // c2: Empty page title reverts to previous title on Enter
    const titleInput = pageView.locator('input.page-title-input').first();
    const originalTitle = await titleInput.inputValue();
    await titleInput.fill('');
    await titleInput.press('Enter');
    await expect(titleInput).toHaveValue(originalTitle);
  }

  // c2: Unresolved [[wiki-link]] gets data-unresolved="true" while resolved link does not
  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  await switchPageMode('Źródło');
  await pageView
    .locator('textarea.page-source-editor')
    .fill('- Zobacz [[Architektura WASM]] oraz [[Nowa Strona Z Linku ąćęłńóśźż]]');
  await switchPageMode('Czytanie');

  const readingView = page.getByTestId('page-reading-view');
  await expect(readingView).toBeVisible();
  const unresolvedLink = readingView.locator('[data-unresolved="true"]').filter({
    hasText: 'Nowa Strona Z Linku ąćęłńóśźż',
  });
  await expect(unresolvedLink).toBeVisible();
  const resolvedLink = readingView.getByRole('button', { name: 'Architektura WASM' }).first();
  await expect(resolvedLink).toBeVisible();
  await expect(resolvedLink).not.toHaveAttribute('data-unresolved', 'true');

  if (!isMobile) {
    // c1 Reading mode: hides editing undo/redo/find/spellcheck buttons
    await expect(pageView.getByTestId('page-spellcheck-btn')).toHaveCount(0);
  }

  errors.assertClean();
});

test('a click on a [[wiki-link]] to a page that does not exist opens a new empty page', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: /Witaj w Brulionie/i }).first().click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();

  const switchPageMode = async (label) => {
    if (isMobile) {
      await pageView.getByTestId('page-mobile-actions-btn').click();
      const menu = page.getByTestId('page-mobile-menu');
      await expect(menu).toBeVisible();
      await menu.getByRole('tab', { name: label, exact: true }).click();
      return;
    }
    const tab = pageView.getByRole('tab', { name: label, exact: true }).first();
    await scrollCenter(tab);
    await tab.click();
  };

  const missing = 'Pusta Strona Z Linku żółw';
  await switchPageMode('Źródło');
  await pageView
    .locator('textarea.page-source-editor')
    .fill(`- Do zrobienia: [[${missing}#Plan|nowa strona]]`);
  await switchPageMode('Czytanie');

  const readingView = page.getByTestId('page-reading-view');
  const link = readingView.locator('[data-unresolved="true"]').filter({ hasText: 'nowa strona' });
  await expect(link).toBeVisible();
  await link.click();

  // The new page opens, named as the link names it, with nothing in it.
  await expect(pageView).not.toContainText('Do zrobienia');
  const titleInput = pageView.locator('input.page-title-input');
  if ((await titleInput.count()) > 0) {
    await expect(titleInput.first()).toHaveValue(missing);
  } else {
    await expect(pageView.locator('h1.page-reading-title').first()).toHaveText(missing);
  }

  // It is a page of the notebook now: listed in All pages.
  await navigateViaChrome(page, isMobile, allPagesDest);
  await expect(
    page.getByTestId('all-pages-view').getByRole('button', { name: new RegExp(escapeRegExp(missing)) }).first(),
  ).toBeVisible();

  errors.assertClean();
});

test('a board saves itself: a card is there again after the journal, a card written into the file is merged in, and both survive a reload', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);
  const canvasDest = CORE_DESTINATIONS.find((d) => d.id === 'canvas');
  const journalDest = CORE_DESTINATIONS.find((d) => d.id === 'journal');
  const card = (id, text, x) => ({ id, kind: 'text', x, y: 20, width: 220, height: 100, text });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const canvas = { id: 'Ogród.canvas', title: 'Ogród', nodes: [card('zolw', 'Żółw', 20)], edges: [] };
  await wasmRpc(page, 'canvas.save', { canvas });
  await navigateViaChrome(page, isMobile, canvasDest);
  const board = page.getByTestId('canvas-board');
  await expect(board).toContainText('Żółw');

  await page.getByRole('button', { name: 'Dodaj kartę' }).click();
  await expect(board).toContainText('Nowa karta');
  await navigateViaChrome(page, isMobile, journalDest);
  await navigateViaChrome(page, isMobile, canvasDest);
  await expect(board).toContainText('Nowa karta');

  // Somebody else writes the file (made from the board without the new card) while it is open.
  const other = { ...canvas, nodes: [...canvas.nodes, card('telefon', 'Z telefonu: ćma', 300)] };
  await wasmRpc(page, 'canvas.save', { canvas: other, base: canvas });
  await page.getByRole('button', { name: 'Dodaj kartę' }).click();
  await expect(board).toContainText('Z telefonu: ćma');
  const saved = async () => {
    const { nodes } = await wasmRpc(page, 'canvas.read', { canvasId: canvas.id });
    return nodes.map((n) => n.text).sort();
  };
  const expected = ['Nowa karta', 'Nowa karta', 'Z telefonu: ćma', 'Żółw'];
  await expect.poll(saved).toEqual(expected);
  const isStored = async () => {
    const file = Buffer.from(await vaultFileBytes(page, canvas.id)).toString('utf8');
    const stored = await persistedSnapshotFile(page, canvas.id);
    return stored !== null && stored.includes(JSON.stringify(file).slice(1, -1));
  };
  await expect.poll(isStored).toBe(true);

  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  expect(await saved()).toEqual(expected);
  errors.assertClean();
});

test('the first press on a cell of a table opens it: what comes up above the table does not move it away before the click', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const title = 'Żółta tabela';
  const pageId = await page.evaluate(async (name) => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const created = await rpc('page.create', { title: name });
    await rpc('page.write', {
      pageId: created.id,
      content: '- | Rzecz | Ile |\n  | --- | --- |\n  | Kawa | 12 |\n',
    });
    return created.id;
  }, title);
  const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  await navigateViaChrome(page, isMobile, allPagesDest);
  await page.getByTestId('all-pages-view').getByRole('button', { name: new RegExp(title) }).first().click();

  const cell = page.getByTestId('itable-cell-0-1');
  await expect(cell).toBeVisible();
  if (isMobile) await cell.tap();
  else await cell.click();
  const field = page.getByTestId('itable-cell-input');
  await expect(field).toBeFocused();
  await field.fill('15 łyżek');
  await field.press('Enter');
  await expect
    .poll(() =>
      page.evaluate(
        async (id) =>
          JSON.parse(await window.__BRULION_WASM__.rpc('page.read', JSON.stringify({ pageId: id }))).content,
        pageId,
      ),
    )
    .toContain('15 łyżek');

  errors.assertClean();
});

test('deep audit regressions: editor skipBlurCommit + normalized Ctrl+Z, Focus Mode Escape, Settings scroll, Inspector Overdue, Bases mobile tabs', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  if (!isMobile) {
    // 1. Inspector Day tab places overdue tasks under Overdue (never under Tomorrow).
    const dayTab = page.locator('.shell-inspector button, [data-testid="inspector"] button').filter({ hasText: 'Dzień' }).first();
    await dayTab.click();
    await expect(page.getByTestId('inspector-day-overdue')).toContainText('Dopisać przykładową notatkę roboczą');
    await expect(page.getByTestId('inspector-day-tomorrow')).not.toContainText('Dopisać przykładową notatkę roboczą');

    // 2. Editor: ArrowUp boundary at block 0 keeps typed leading-space text on blur,
    //    and subsequent edit + Ctrl+Z reverts cleanly without false conflict toast.
    await page.keyboard.press('Control+n');
    await expect(page.getByTestId('page-view')).toBeVisible();
    await page.getByTestId('outliner-append-trigger').first().click();
    const appendInput = page.getByTestId('outliner-append-input').first();
    await appendInput.fill('Blok pierwszy');
    await appendInput.press('Enter');
    await page.locator('main.shell-sheet').getByText('Blok pierwszy').first().click();
    const ta = page.locator('main.shell-sheet textarea.block-input').first();
    await expect(ta).toBeVisible();
    await ta.press('Home');
    await ta.press('ArrowUp');
    await ta.type(' — DOPISANO');
    await page.getByTestId('desktop-rail').click({ position: { x: 10, y: 10 } });
    await expect(page.locator('main.shell-sheet')).toContainText('DOPISANO');

    // Now edit again and press Ctrl+Z: must revert cleanly and NEVER show conflict toast.
    await page.locator('main.shell-sheet').getByText('Blok pierwszy').first().click();
    const ta2 = page.locator('main.shell-sheet textarea.block-input').first();
    await expect(ta2).toBeVisible();
    await ta2.type(' ZMIANA_DO_COFNIECIA');
    await ta2.press('Control+z');
    await expect(ta2).not.toHaveValue(/ZMIANA_DO_COFNIECIA/);
    await expect(page.locator('.b-toast', { hasText: 'Ten blok zmienił się w pliku' })).toHaveCount(0);

    // 3. Focus Mode: Escape blurs editor without exiting Focus Mode.
    await page.keyboard.press('Escape');
    await page.keyboard.press('F8');
    await expect(page.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'true');
    await page.getByTestId('outliner-append-trigger').first().click();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'true');
    await page.keyboard.press('F8');
    await expect(page.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'false');

    // 4. Settings independent scroll: clicking Publish at bottom of nav keeps right detail visible in viewport.
    await page.keyboard.press('Control+,');
    const settingsView = page.getByTestId('settings-view');
    await expect(settingsView).toBeVisible();
    const pubNav = settingsView.getByTestId('settings-nav-publish');
    await pubNav.scrollIntoViewIfNeeded();
    await pubNav.click();
    const detailHeading = settingsView.getByTestId('settings-content-pane').locator('h1.settings-section-title').first();
    await expect(detailHeading).toBeVisible();
    const box = await detailHeading.boundingBox();
    expect(box).toBeTruthy();
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.y).toBeLessThan(300);
  } else {
    // Mobile: Bases view renders localized Polish controls with zero horizontal overflow at phone width.
    await page.getByTestId('mobile-avatar-btn').click();
    const drawer = page.getByTestId('mobile-drawer');
    await expect(drawer).toBeVisible();
    await drawer.locator('button.mobile-drawer__place').filter({ hasText: /^Bazy$/ }).first().click();
    const basesView = page.getByTestId('bases-view');
    await expect(basesView).toBeVisible();
    await expect(basesView).toContainText('Wszystkie notatki');
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow).toBeLessThanOrEqual(2);
  }

  errors.assertClean();
});

test('Bases table is a keyboard grid: cell cursor, Shift+Arrow range, TSV copy and paste, Delete, and one Undo per step', async ({
  page,
  context,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the keyboard grid is driven with a hardware keyboard');
  const errors = attachErrorCollectors(page);
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // Three notes with two properties each, and a base that lists exactly them.
  await page.evaluate(async () => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const rows = [
      ['Siatka A', 'W trakcie', 'Wysoki'],
      ['Siatka B', 'Gotowe', 'Średni'],
      ['Siatka C', 'Wstrzymane — żółć', 'Niski'],
    ];
    for (const [title, status, priority] of rows) {
      const created = await rpc('page.create', { title });
      await rpc('page.setProperty', {
        pageId: created.id,
        key: 'tags',
        value: 'siatka',
        valueType: 'tags',
      });
      await rpc('bases.save', { rowPageId: created.id, property: 'status', value: status });
      await rpc('bases.save', { rowPageId: created.id, property: 'priorytet', value: priority });
    }
    await rpc('bases.save', {
      path: 'Siatka.base',
      yaml: [
        'filters:',
        '  and:',
        '    - file.hasTag("siatka")',
        'views:',
        '  - type: table',
        '    name: Tabela',
        '    order:',
        '      - file.name',
        '      - note.status',
        '      - note.priorytet',
        '',
      ].join('\n'),
    });
  });

  await page.locator('[data-testid="desktop-rail"] [data-destination="bases"]').click();
  const basesView = page.getByTestId('bases-view');
  await expect(basesView).toBeVisible();
  await basesView.locator('select.bases-select').selectOption('Siatka.base');
  const grid = basesView.getByRole('grid');
  await expect(grid).toBeVisible();
  await basesView.getByTestId('base-sort-select').selectOption('0');
  await expect(grid.locator('tbody tr[data-testid^="base-table-row-"]')).toHaveCount(3);

  const cellAt = (row, col) => grid.locator(`[data-grid-row="${row}"][data-grid-col="${col}"]`);
  const selected = grid.locator('[role="gridcell"][aria-selected="true"]');
  const rowTexts = async () =>
    grid.locator('tbody tr[data-testid^="base-table-row-"]').evaluateAll((trs) =>
      trs.map((tr) => Array.from(tr.querySelectorAll('td')).map((td) => td.textContent.trim())),
    );
  const original = [
    ['Siatka A', 'W trakcie', 'Wysoki'],
    ['Siatka B', 'Gotowe', 'Średni'],
    ['Siatka C', 'Wstrzymane — żółć', 'Niski'],
  ];
  expect(await rowTexts()).toEqual(original);

  // ARIA grid with one tab stop; the arrows move the cursor, and the focus with it.
  await expect(grid.getByRole('columnheader')).toHaveCount(3);
  await expect(grid.locator('[role="gridcell"][tabindex="0"]')).toHaveCount(1);
  await cellAt(0, 0).focus();
  await expect(cellAt(0, 0)).toHaveAttribute('data-cursor', 'true');
  await page.keyboard.press('ArrowRight');
  await expect(cellAt(0, 1)).toBeFocused();
  await expect(cellAt(0, 1)).toHaveAttribute('tabindex', '0');
  await page.keyboard.press('End');
  await expect(cellAt(0, 2)).toBeFocused();
  // Tab wraps to the next row; Shift+Tab comes back.
  await page.keyboard.press('Tab');
  await expect(cellAt(1, 0)).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(cellAt(0, 2)).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await expect(cellAt(0, 1)).toBeFocused();

  // Shift+Arrow selects a rectangle, drawn with the Nocny 2 selection colour.
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowDown');
  await expect(selected).toHaveCount(4);
  await expect(cellAt(1, 2)).toBeFocused();
  await expect(cellAt(0, 1)).toHaveClass(/bv-grid-cell--selected/);
  const colours = await page.evaluate(() => {
    const probe = document.createElement('div');
    probe.style.background = 'var(--brulion-selection)';
    probe.style.outlineColor = 'var(--brulion-focus)';
    document.body.append(probe);
    const want = getComputedStyle(probe);
    const expected = { fill: want.backgroundColor, ring: want.outlineColor };
    probe.remove();
    const picked = document.querySelector('.base-table td.bv-grid-cell--selected');
    const focused = document.activeElement;
    return {
      expected,
      fill: getComputedStyle(picked).backgroundColor,
      ring: getComputedStyle(focused).outlineColor,
      ringStyle: getComputedStyle(focused).outlineStyle,
      ringWidth: getComputedStyle(focused).outlineWidth,
    };
  });
  expect(colours.fill).toBe(colours.expected.fill);
  expect(colours.ring).toBe(colours.expected.ring);
  expect(colours.ringStyle).toBe('solid');
  expect(colours.ringWidth).toBe('2px');

  // Ctrl+C puts the rectangle on the clipboard as tab-separated text.
  await page.keyboard.press('Control+c');
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe('W trakcie\tWysoki\nGotowe\tŚredni');

  // Ctrl+V one row lower writes four cells; the name column is never touched.
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowUp');
  await expect(cellAt(1, 1)).toBeFocused();
  await expect(selected).toHaveCount(1);
  await page.keyboard.press('Control+v');
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Siatka A', 'W trakcie', 'Wysoki'],
      ['Siatka B', 'W trakcie', 'Wysoki'],
      ['Siatka C', 'Gotowe', 'Średni'],
    ]);
  await expect(selected).toHaveCount(4);
  await expect(page.locator('.b-toast', { hasText: 'Wklejone komórki: 4' })).toBeVisible();
  // The notes themselves hold the pasted values.
  const pastedInVault = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc(
      'bases.evaluate',
      JSON.stringify({ path: 'Siatka.base', viewIndex: 0 }),
    );
    return JSON.parse(raw)
      .result.rows.map((row) => row.cells.map((c) => c.text).join('|'))
      .sort();
  });
  expect(pastedInVault).toEqual([
    'Siatka A|W trakcie|Wysoki',
    'Siatka B|W trakcie|Wysoki',
    'Siatka C|Gotowe|Średni',
  ]);

  // One Ctrl+Z takes the whole paste back; Ctrl+Shift+Z brings it again; Ctrl+Z once more.
  await expect(cellAt(1, 1)).toBeFocused();
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);
  await page.keyboard.press('Control+Shift+z');
  await expect.poll(async () => (await rowTexts())[2]).toEqual(['Siatka C', 'Gotowe', 'Średni']);
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);

  // Delete empties the selected editable cells in one step, and one undo restores them.
  await page.keyboard.press('Control+a');
  await expect(selected).toHaveCount(9);
  await page.keyboard.press('Delete');
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Siatka A', '—', '—'],
      ['Siatka B', '—', '—'],
      ['Siatka C', '—', '—'],
    ]);
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);

  // Enter opens the cell, Escape closes it with nothing saved and the cursor still there.
  await page.keyboard.press('Control+Home');
  await page.keyboard.press('ArrowRight');
  await expect(cellAt(0, 1)).toBeFocused();
  await page.keyboard.press('Enter');
  const editor = grid.getByTestId('base-cell-input');
  await expect(editor).toBeFocused();
  await expect(editor).toHaveValue('W trakcie');
  await page.keyboard.type(' — porzucone');
  await page.keyboard.press('Escape');
  await expect(editor).toHaveCount(0);
  await expect(cellAt(0, 1)).toBeFocused();
  expect(await rowTexts()).toEqual(original);
  // F2 opens it too; typing a character opens it with that character. (The first one is a key
  // press; Playwright inserts letters outside its US keyboard as text, with no key event.)
  await page.keyboard.press('F2');
  await expect(editor).toHaveValue('W trakcie');
  await page.keyboard.press('Escape');
  await page.keyboard.press('N');
  await expect(editor).toHaveValue('N');
  await page.keyboard.type('owe źdźbło');
  await page.keyboard.press('Enter');
  await expect(editor).toHaveCount(0);
  await expect
    .poll(async () => (await rowTexts())[0])
    .toEqual(['Siatka A', 'Nowe źdźbło', 'Wysoki']);
  await expect(cellAt(0, 1)).toBeFocused();
  await page.keyboard.press('Control+z');
  await expect.poll(rowTexts).toEqual(original);

  errors.assertClean();
});

test('Bases table on touch: long-press range, corner handles, and the Copy / Paste / Clear bar as undoable steps', async ({
  page,
  context,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'mobile', 'touch range selection is driven with a finger');
  const errors = attachErrorCollectors(page);
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const ids = await page.evaluate(async () => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const rows = [
      ['Dotyk A', 'W trakcie', 'Wysoki'],
      ['Dotyk B', 'Gotowe', 'Średni'],
      ['Dotyk C', 'Wstrzymane — żółć', 'Niski'],
    ];
    const created = [];
    for (const [title, status, priority] of rows) {
      const page = await rpc('page.create', { title });
      created.push(page.id);
      await rpc('page.setProperty', { pageId: page.id, key: 'tags', value: 'dotyk', valueType: 'tags' });
      await rpc('bases.save', { rowPageId: page.id, property: 'status', value: status });
      await rpc('bases.save', { rowPageId: page.id, property: 'priorytet', value: priority });
    }
    await rpc('bases.save', {
      path: 'Dotyk.base',
      yaml: [
        'filters:',
        '  and:',
        '    - file.hasTag("dotyk")',
        'views:',
        '  - type: table',
        '    name: Tabela',
        '    order:',
        '      - file.name',
        '      - note.status',
        '      - note.priorytet',
        '',
      ].join('\n'),
    });
    return created;
  });

  await navigateViaChrome(page, true, {
    id: 'bases',
    label: 'Bazy',
    viewTestId: 'bases-view',
    mobileVia: 'drawer',
  });
  const basesView = page.getByTestId('bases-view');
  await basesView.locator('select.bases-select').selectOption('Dotyk.base');
  const grid = basesView.getByRole('grid');
  await expect(grid).toBeVisible();
  await basesView.getByTestId('base-sort-select').selectOption('0');
  await expect(grid.locator('tbody tr[data-testid^="base-table-row-"]')).toHaveCount(3);

  const cellAt = (row, col) => grid.locator(`[data-grid-row="${row}"][data-grid-col="${col}"]`);
  const selected = grid.locator('[role="gridcell"][aria-selected="true"]');
  const bar = page.getByTestId('base-grid-bar');
  const rowTexts = async () =>
    grid.locator('tbody tr[data-testid^="base-table-row-"]').evaluateAll((trs) =>
      trs.map((tr) => Array.from(tr.querySelectorAll('td')).map((td) => td.textContent.trim())),
    );
  const original = [
    ['Dotyk A', 'W trakcie', 'Wysoki'],
    ['Dotyk B', 'Gotowe', 'Średni'],
    ['Dotyk C', 'Wstrzymane — żółć', 'Niski'],
  ];
  expect(await rowTexts()).toEqual(original);
  const centerOf = async (locator) => {
    const box = await locator.boundingBox();
    expect(box).not.toBeNull();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  const readNote = (id) =>
    page.evaluate(async (pageId) => {
      const res = JSON.parse(
        await window.__BRULION_WASM__.rpc('page.read', JSON.stringify({ pageId })),
      );
      return res.content;
    }, id);
  const pickRange = async (from, to) => {
    await scrollCenter(grid);
    await pointerDragBetween(page, true, await centerOf(cellAt(...from)), await centerOf(cellAt(...to)));
  };

  // A quick swipe is a scroll: nothing is selected and no bar comes.
  const swipeFrom = await centerOf(cellAt(1, 1));
  const cdp = await page.context().newCDPSession(page);
  try {
    await cdp.send('Input.dispatchTouchEvent', {
      type: 'touchStart',
      touchPoints: [{ x: swipeFrom.x, y: swipeFrom.y, radiusX: 6, radiusY: 6, force: 1, id: 3 }],
    });
    await page.waitForTimeout(40);
    await cdp.send('Input.dispatchTouchEvent', {
      type: 'touchMove',
      touchPoints: [{ x: swipeFrom.x, y: swipeFrom.y - 40, radiusX: 6, radiusY: 6, force: 1, id: 3 }],
    });
    await page.waitForTimeout(420);
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  } finally {
    await cdp.detach();
  }
  await expect(bar).toHaveCount(0);
  await expect(grid.getByTestId('base-grid-handle-start')).toHaveCount(0);

  // A long press on Status of A, dragged to Priority of B: a 2 × 2 range with its handles and
  // the bar at the top of the phone's screen; the release opens no editor.
  await pickRange([0, 1], [1, 2]);
  await expect(selected).toHaveCount(4);
  await expect(bar).toBeVisible();
  await expect(page.getByTestId('base-grid-bar-count')).toHaveText('Zaznaczono: 4');
  await expect(cellAt(0, 1).getByTestId('base-grid-handle-start')).toBeVisible();
  await expect(cellAt(1, 2).getByTestId('base-grid-handle-end')).toBeVisible();
  await expect(grid.getByTestId('base-cell-input')).toHaveCount(0);
  const barBox = await bar.boundingBox();
  expect(barBox.y).toBeLessThan(page.viewportSize().height / 2);

  // The end handle answers the finger at once: dragged down a row, the range takes all three.
  const endHandle = await centerOf(cellAt(1, 2).getByTestId('base-grid-handle-end'));
  await pointerDragBetween(page, true, endHandle, await centerOf(cellAt(2, 2)), { holdMs: 60 });
  await expect(selected).toHaveCount(6);
  await expect(page.getByTestId('base-grid-bar-count')).toHaveText('Zaznaczono: 6');

  // Copy puts the range on the clipboard as tab-separated text.
  await page.getByTestId('base-grid-bar-copy').tap();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe('W trakcie\tWysoki\nGotowe\tŚredni\nWstrzymane — żółć\tNiski');

  // Clear empties the six cells in one step, and the toast's Undo brings all of them back.
  await page.getByTestId('base-grid-bar-clear').tap();
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Dotyk A', '—', '—'],
      ['Dotyk B', '—', '—'],
      ['Dotyk C', '—', '—'],
    ]);
  await expect.poll(() => readNote(ids[1])).not.toContain('Gotowe');
  const undo = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undo).toBeVisible();
  await undo.tap();
  await expect.poll(rowTexts).toEqual(original);
  await expect.poll(() => readNote(ids[1])).toContain('Gotowe');

  // Paste from the bar writes the clipboard's block from the range's top-left cell.
  await page.evaluate(() => navigator.clipboard.writeText('Nowy\tPilny\r\nŚwieży\tŻaden\r\n'));
  await pickRange([0, 1], [1, 2]);
  await expect(bar).toBeVisible();
  await page.getByTestId('base-grid-bar-paste').tap();
  await expect
    .poll(rowTexts)
    .toEqual([
      ['Dotyk A', 'Nowy', 'Pilny'],
      ['Dotyk B', 'Świeży', 'Żaden'],
      ['Dotyk C', 'Wstrzymane — żółć', 'Niski'],
    ]);
  await expect.poll(() => readNote(ids[0])).toContain('Pilny');

  // Done ends the selection: the bar and the handles go.
  await page.getByTestId('base-grid-bar-done').tap();
  await expect(bar).toHaveCount(0);
  await expect(grid.getByTestId('base-grid-handle-start')).toHaveCount(0);

  // A quick tap still edits the cell.
  await cellAt(2, 1).locator('button').tap();
  await expect(grid.getByTestId('base-cell-input')).toHaveValue('Wstrzymane — żółć');

  errors.assertClean();
});

async function pointerDragBetween(page, isMobile, fromPoint, toPoint, { holdMs = 420 } = {}) {
  if (isMobile) {
    const cdp = await page.context().newCDPSession(page);
    try {
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchStart',
        touchPoints: [{ x: fromPoint.x, y: fromPoint.y, radiusX: 6, radiusY: 6, force: 1, id: 1 }],
      });
      await page.waitForTimeout(holdMs);
      const steps = 10;
      for (let i = 1; i <= steps; i += 1) {
        const ratio = i / steps;
        const x = fromPoint.x + (toPoint.x - fromPoint.x) * ratio;
        const y = fromPoint.y + (toPoint.y - fromPoint.y) * ratio;
        await cdp.send('Input.dispatchTouchEvent', {
          type: 'touchMove',
          touchPoints: [{ x, y, radiusX: 6, radiusY: 6, force: 1, id: 1 }],
        });
        await page.waitForTimeout(18);
      }
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchEnd',
        touchPoints: [],
      });
    } finally {
      await cdp.detach();
    }
    return;
  }

  await page.mouse.move(fromPoint.x, fromPoint.y);
  await page.mouse.down();
  await page.mouse.move(toPoint.x, toPoint.y, { steps: 10 });
  await page.mouse.up();
}

test('Pointer Events drag-and-drop works on Bases board, Bases calendar, and Calendar Month/Week views (mouse + mobile touch long-press + Undo)', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // Seed Polish notes, a .base with Board + Calendar views, and Calendar tasks in the current month/week.
  const seeded = await page.evaluate(async () => {
    const rpc = async (method, params) =>
      JSON.parse(await window.__BRULION_WASM__.rpc(method, JSON.stringify(params)));
    const pad2 = (n) => String(n).padStart(2, '0');
    const calCheck = await rpc('calendar.range', {
      start: '2020-01-01',
      end: '2020-01-02',
    });
    const todayIso = calCheck.today;
    const [year, month, day] = todayIso.split('-').map(Number);
    const monthPrefix = `${year}-${pad2(month)}`;
    const baseDayA = `${monthPrefix}-10`;
    const baseDayB = `${monthPrefix}-12`;
    const baseTargetDay = `${monthPrefix}-14`;
    const monthTaskFrom = `${monthPrefix}-${pad2(day <= 15 ? 10 : 12)}`;
    const monthTaskTo = `${monthPrefix}-${pad2(day <= 15 ? 12 : 14)}`;

    const noteA = await rpc('page.create', { title: 'Zażółć gęślą jaźń' });
    await rpc('page.setProperty', { pageId: noteA.id, key: 'tags', value: 'dndbaza', valueType: 'tags' });
    await rpc('bases.save', { rowPageId: noteA.id, property: 'status', value: 'Do zrobienia' });
    await rpc('bases.save', {
      rowPageId: noteA.id,
      property: 'termin',
      value: `${baseDayA} 14:30`,
      valueType: 'datetime',
    });

    const noteB = await rpc('page.create', { title: 'Łódź podwodna' });
    await rpc('page.setProperty', { pageId: noteB.id, key: 'tags', value: 'dndbaza', valueType: 'tags' });
    await rpc('bases.save', { rowPageId: noteB.id, property: 'status', value: 'W trakcie' });
    await rpc('bases.save', {
      rowPageId: noteB.id,
      property: 'termin',
      value: baseDayB,
      valueType: 'date',
    });

    await rpc('bases.save', {
      path: 'TablicaDnd.base',
      yaml: [
        'filters:',
        '  and:',
        '    - file.hasTag("dndbaza")',
        'views:',
        '  - type: kanban',
        '    name: Tablica',
        '    groupBy: status',
        '    groupOrder:',
        '      - Do zrobienia',
        '      - W trakcie',
        '    order:',
        '      - file.name',
        '      - note.status',
        '      - note.termin',
        '  - type: calendar',
        '    name: Kalendarz',
        '    groupBy: termin',
        '    order:',
        '      - file.name',
        '      - note.termin',
        '      - note.status',
        '',
      ].join('\n'),
    });

    await rpc('tasks.add', {
      text: 'Raport żółć i ćma',
      due: monthTaskFrom,
      journalDate: monthTaskFrom,
    });
    await rpc('tasks.add', {
      text: 'Tygodniowy przegląd łąki',
      due: todayIso,
      reminder: `${todayIso} 10:00`,
      journalDate: todayIso,
    });

    return {
      noteAId: noteA.id,
      todayIso,
      baseDayA,
      baseTargetDay,
      monthTaskFrom,
      monthTaskTo,
    };
  });

  // 1. Navigate to Bases and select TablicaDnd.base
  await navigateViaChrome(page, isMobile, {
    id: 'bases',
    label: 'Bazy',
    viewTestId: 'bases-view',
    mobileVia: 'drawer',
  });
  const basesView = page.getByTestId('bases-view');
  await basesView.locator('select.bases-select').selectOption('TablicaDnd.base');
  await expect(basesView.getByTestId('base-board-view')).toBeVisible();

  const colTodo = basesView.getByTestId('base-board-col-Do zrobienia');
  const colDoing = basesView.getByTestId('base-board-col-W trakcie');
  const cardA = basesView.getByTestId(`base-board-card-${seeded.noteAId}`);
  await expect(cardA).toBeVisible();
  await expect(cardA).not.toHaveAttribute('draggable', 'true');

  // Mobile: verify quick touch scroll (> 15px before 350ms) cancels long-press without lifting card.
  if (isMobile) {
    const boxA = await cardA.boundingBox();
    expect(boxA).not.toBeNull();
    const cdp = await page.context().newCDPSession(page);
    try {
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchStart',
        touchPoints: [{ x: boxA.x + 30, y: boxA.y + 20, radiusX: 6, radiusY: 6, force: 1, id: 2 }],
      });
      await page.waitForTimeout(40);
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchMove',
        touchPoints: [{ x: boxA.x + 30, y: boxA.y + 52, radiusX: 6, radiusY: 6, force: 1, id: 2 }],
      });
      await page.waitForTimeout(380);
      await expect(page.getByTestId('pointer-drag-ghost')).toHaveCount(0);
      await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    } finally {
      await cdp.detach();
    }
    await expect(colTodo.getByTestId(`base-board-card-${seeded.noteAId}`)).toBeVisible();
  }

  // Drag card A from "Do zrobienia" to "W trakcie"
  await scrollCenter(cardA);
  const boardBox = await basesView.getByTestId('base-board-view').boundingBox();
  const cardABox = await cardA.boundingBox();
  const colDoingBox = await colDoing.boundingBox();
  const vp = page.viewportSize();
  expect(boardBox && cardABox && colDoingBox && vp).toBeTruthy();

  const maxVisibleBoardX = Math.min(boardBox.x + boardBox.width - 12, vp.width - 12);
  const fromBoard = { x: cardABox.x + cardABox.width / 2, y: cardABox.y + Math.min(28, cardABox.height / 2) };
  const toBoard = {
    x: Math.max(colDoingBox.x + 12, Math.min(colDoingBox.x + colDoingBox.width / 2, maxVisibleBoardX)),
    y: Math.max(boardBox.y + 16, Math.min(colDoingBox.y + 80, vp.height - 80)),
  };
  await pointerDragBetween(page, isMobile, fromBoard, toBoard);

  await expect(colDoing.getByTestId(`base-board-card-${seeded.noteAId}`)).toBeVisible();

  // Undo restores card A back to "Do zrobienia"
  const undoBtn1 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn1).toBeVisible();
  await undoBtn1.click();
  await expect(colTodo.getByTestId(`base-board-card-${seeded.noteAId}`)).toBeVisible();

  // 2. Switch to Bases Calendar view and drag item from day 10 to day 14 (preserving 14:30 time)
  await basesView.getByTestId('base-view-tab-calendar').click();
  await expect(basesView.getByTestId('base-calendar-view')).toBeVisible();

  const calItemA = basesView.getByTestId(`base-cal-item-${seeded.noteAId}`);
  const targetCalDay = basesView.getByTestId(`base-cal-day-${seeded.baseTargetDay}`);
  await scrollCenter(calItemA);
  const calItemBox = await calItemA.boundingBox();
  const targetCalDayBox = await targetCalDay.boundingBox();
  expect(calItemBox && targetCalDayBox).toBeTruthy();

  await pointerDragBetween(
    page,
    isMobile,
    { x: calItemBox.x + calItemBox.width / 2, y: calItemBox.y + calItemBox.height / 2 },
    { x: targetCalDayBox.x + targetCalDayBox.width / 2, y: targetCalDayBox.y + targetCalDayBox.height / 2 },
  );

  await expect(targetCalDay.getByTestId(`base-cal-item-${seeded.noteAId}`)).toBeVisible();
  const savedAfterCalDrag = await page.evaluate(async (id) => {
    const res = JSON.parse(await window.__BRULION_WASM__.rpc('page.read', JSON.stringify({ pageId: id })));
    return res.content;
  }, seeded.noteAId);
  expect(savedAfterCalDrag).toContain(`${seeded.baseTargetDay}`);
  expect(savedAfterCalDrag).toContain('14:30');

  // Undo Bases calendar reschedule
  const undoBtn2 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn2).toBeVisible();
  await undoBtn2.click();
  await expect(
    basesView.getByTestId(`base-cal-day-${seeded.baseDayA}`).getByTestId(`base-cal-item-${seeded.noteAId}`),
  ).toBeVisible();

  // 3. Navigate to Calendar view: Month grid drag-to-reschedule + Undo
  await navigateViaChrome(page, isMobile, {
    id: 'calendar',
    label: 'Kalendarz',
    viewTestId: 'calendar-view',
    mobileVia: 'drawer',
  });
  const calView = page.getByTestId('calendar-view');
  const monthGrid = calView.getByTestId('calendar-grid');
  await expect(monthGrid).toBeVisible();

  const fromCell = monthGrid.locator(`.calendar-cell[data-date="${seeded.monthTaskFrom}"]`);
  const toCell = monthGrid.locator(`.calendar-cell[data-date="${seeded.monthTaskTo}"]`);
  await fromCell.click();

  const sourceMonthLocator = isMobile
    ? calView.getByTestId('calendar-day-panel').locator('button.sheet-row', { hasText: 'Raport żółć i ćma' })
    : fromCell.locator('.calendar-pill', { hasText: 'Raport żółć i ćma' });
  await expect(sourceMonthLocator).toBeVisible();

  await monthGrid.evaluate((el) => el.scrollIntoView({ block: 'start' }));
  const srcMonthBox = await sourceMonthLocator.boundingBox();
  const dstMonthBox = await toCell.boundingBox();
  expect(srcMonthBox && dstMonthBox).toBeTruthy();

  await pointerDragBetween(
    page,
    isMobile,
    { x: srcMonthBox.x + srcMonthBox.width / 2, y: srcMonthBox.y + srcMonthBox.height / 2 },
    { x: dstMonthBox.x + dstMonthBox.width / 2, y: dstMonthBox.y + dstMonthBox.height / 2 },
  );

  // Verify the task moved to the destination day in real WASM calendar.range
  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Raport żółć i ćma'));
        },
        { date: seeded.monthTaskTo },
      ),
    )
    .toBe(true);

  // Undo restores the task back to monthTaskFrom
  const undoBtn3 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn3).toBeVisible();
  await undoBtn3.click();
  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Raport żółć i ćma'));
        },
        { date: seeded.monthTaskFrom },
      ),
    )
    .toBe(true);

  // 4. Calendar Week grid drag-to-reschedule across day columns + Undo
  await calView.getByTestId('calendar-today-btn').click();
  await calView.getByRole('tab', { name: 'Tydzień' }).click();
  const weekGrid = calView.getByTestId('calendar-week-grid');
  await expect(weekGrid).toBeVisible();

  const weekEntry = weekGrid.locator('[data-dnd-draggable="true"]', { hasText: 'Tygodniowy przegląd łąki' }).first();
  await expect(weekEntry).toBeVisible();

  // Pick a visible neighbor column different from todayIso.
  const targetWeekDay = await weekGrid.evaluate((root, today) => {
    const cols = Array.from(root.querySelectorAll('.calendar-timeline__col[data-dnd-week-day]'));
    const other = cols.find((c) => c.getAttribute('data-dnd-week-day') !== today);
    return other?.getAttribute('data-dnd-week-day') ?? null;
  }, seeded.todayIso);
  expect(targetWeekDay).toBeTruthy();

  const targetWeekCol = weekGrid.locator(`.calendar-timeline__col[data-dnd-week-day="${targetWeekDay}"]`);
  await scrollCenter(weekEntry);
  const weekEntryBox = await weekEntry.boundingBox();
  const targetWeekColBox = await targetWeekCol.boundingBox();
  expect(weekEntryBox && targetWeekColBox).toBeTruthy();

  await pointerDragBetween(
    page,
    isMobile,
    { x: weekEntryBox.x + weekEntryBox.width / 2, y: weekEntryBox.y + weekEntryBox.height / 2 },
    { x: targetWeekColBox.x + targetWeekColBox.width / 2, y: weekEntryBox.y + weekEntryBox.height / 2 },
  );

  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Tygodniowy przegląd łąki'));
        },
        { date: targetWeekDay },
      ),
    )
    .toBe(true);

  const undoBtn4 = page.locator('.b-toast-stack button', { hasText: 'Cofnij' }).last();
  await expect(undoBtn4).toBeVisible();
  await undoBtn4.click();
  await expect
    .poll(async () =>
      page.evaluate(
        async ({ date }) => {
          const res = JSON.parse(
            await window.__BRULION_WASM__.rpc('calendar.range', JSON.stringify({ start: date, end: date })),
          );
          return res.items.some((it) => it.title.includes('Tygodniowy przegląd łąki'));
        },
        { date: seeded.todayIso },
      ),
    )
    .toBe(true);

  if (isMobile) {
    const metrics = await page.evaluate(() => ({
      docScrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    expect(metrics.docScrollWidth).toBeLessThanOrEqual(metrics.innerWidth + 1);
  }

  errors.assertClean();
});

test('disabling extensions removes them from every navigation menu, blocks RPCs, and persists across page reload', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const extensionsDest = {
    id: 'extensions',
    label: 'Rozszerzenia',
    viewTestId: 'extensions-view',
    mobileVia: 'drawer',
  };
  const habitsDest = CORE_DESTINATIONS.find((d) => d.id === 'habits');

  const openMobileDrawer = async () => {
    const appbar = page.getByTestId('mobile-appbar');
    const directMenuBtn = appbar.getByRole('button', { name: 'Otwórz menu nawigacji' });
    if ((await directMenuBtn.count()) > 0) {
      await directMenuBtn.click();
    } else {
      await appbar.getByTestId('mobile-overflow-btn').click();
      await page
        .getByTestId('mobile-overflow-menu')
        .getByRole('menuitem', { name: 'Otwórz menu nawigacji' })
        .click();
    }
    const drawer = page.getByTestId('mobile-drawer');
    await expect(drawer).toBeVisible();
    return drawer;
  };

  if (!isMobile) {
    // Native desktop rail entries start visible before disabling, while the built-in
    // silownia sidebar contribution is intentionally deduplicated because [data-destination="gym"]
    // already renders the Gym entry on the desktop rail.
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="gym"]')).toBeVisible();
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="habits"]')).toBeVisible();
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="flashcards"]')).toBeVisible();
    await expect(page.getByTestId('ext-contrib-sidebar-quick-log-set')).toHaveCount(0);
  }

  // Built-in extension contributions are active in the WASM runtime before disabling.
  const contribsBefore = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc('extensions.contributions', '{}');
    return JSON.parse(raw).items.map((item) => `${item.extension}:${item.id}`);
  });
  expect(contribsBefore).toEqual(['silownia:quick-log-set', 'nawyki:quick-checkin']);

  // Navigate to Extensions and disable Siłownia, Nawyki, and Fiszki.
  await navigateViaChrome(page, isMobile, extensionsDest);
  const extView = page.getByTestId('extensions-view');
  for (const name of ['Siłownia', 'Nawyki', 'Fiszki']) {
    const sw = extView.getByRole('switch', { name: `Przełącz rozszerzenie ${name}` });
    await scrollCenter(sw);
    await expect(sw).toHaveAttribute('aria-checked', 'true');
    await sw.click();
    await expect(sw).toHaveAttribute('aria-checked', 'false');
  }

  if (!isMobile) {
    // Navigation rail entries disappear immediately without reload and no duplicate contribution renders!
    await expect(page.getByTestId('ext-contrib-sidebar-quick-log-set')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="gym"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="habits"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="flashcards"]')).toHaveCount(0);
  } else {
    const drawer = await openMobileDrawer();
    await expect(drawer.locator('[data-destination="gym"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="habits"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="flashcards"]')).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(drawer).toHaveCount(0);
  }

  // Disabled extensions' contributions are immediately removed from the WASM runtime.
  const contribsAfter = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc('extensions.contributions', '{}');
    return JSON.parse(raw).items.map((item) => `${item.extension}:${item.id}`);
  });
  expect(contribsAfter).toEqual([]);

  // Live View omits disabled extensions and shows only enabled Asystent AI.
  const liveTab = extView.getByRole('tab', { name: 'Widok na żywo', exact: true });
  await scrollCenter(liveTab);
  await liveTab.click();
  const livePanel = extView.getByTestId('extensions-live-panel');
  await expect(livePanel).toBeVisible();
  await expect(livePanel.getByRole('button', { name: 'Siłownia', exact: true })).toHaveCount(0);
  await expect(livePanel.getByRole('button', { name: 'Nawyki', exact: true })).toHaveCount(0);
  await expect(livePanel.getByRole('button', { name: 'Fiszki', exact: true })).toHaveCount(0);
  await expect(livePanel.getByRole('button', { name: /Asystent/ })).toBeVisible();

  // Luau Console omits disabled extensions from target selector.
  const consoleTab = extView.getByRole('tab', { name: 'Konsola Luau', exact: true });
  await scrollCenter(consoleTab);
  await consoleTab.click();
  const consoleSelectValues = await extView
    .getByTestId('luau-console-panel')
    .locator('select option')
    .evaluateAll((opts) => opts.map((o) => o.value));
  expect(consoleSelectValues).not.toContain('silownia');
  expect(consoleSelectValues).not.toContain('nawyki');
  expect(consoleSelectValues).not.toContain('fiszki');
  expect(consoleSelectValues).toContain('asystent');

  // Rust RPC layer refuses disabled domain RPCs structurally.
  const gatedError = await page.evaluate(() => {
    try {
      window.__BRULION_WASM__.rpc('habits.summary', '{}');
      return null;
    } catch (err) {
      return String(err);
    }
  });
  expect(gatedError).toMatch(/extension_disabled|disabled|wyłącz/i);

  // Wait for debounced IndexedDB snapshot save to capture extensionEnabled overrides.
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(page);
      if (!raw) return null;
      const parsed = JSON.parse(raw);
      return parsed.extensionEnabled ?? null;
    })
    .toMatchObject({
      silownia: false,
      nawyki: false,
      fiszki: false,
    });

  // Reload the entire browser page and confirm disabled extensions STAY hidden from frame 1!
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  if (!isMobile) {
    await expect(page.getByTestId('ext-contrib-sidebar-quick-log-set')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="gym"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="habits"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="desktop-rail"] [data-destination="flashcards"]')).toHaveCount(0);
  } else {
    const drawer = await openMobileDrawer();
    await expect(drawer.locator('[data-destination="gym"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="habits"]')).toHaveCount(0);
    await expect(drawer.locator('[data-destination="flashcards"]')).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(drawer).toHaveCount(0);
  }

  await navigateViaChrome(page, isMobile, extensionsDest);
  const reloadedExtView = page.getByTestId('extensions-view');
  for (const name of ['Siłownia', 'Nawyki', 'Fiszki']) {
    const sw = reloadedExtView.getByRole('switch', { name: `Przełącz rozszerzenie ${name}` });
    await scrollCenter(sw);
    await expect(sw).toHaveAttribute('aria-checked', 'false');
  }
  const asystentSwitch = reloadedExtView.getByRole('switch', { name: /Przełącz rozszerzenie Asystent/ });
  await expect(asystentSwitch).toHaveAttribute('aria-checked', 'true');

  // Re-enabling Nawyki immediately brings it back into menus and restores the Habits view cleanly.
  const nawykiSwitch = reloadedExtView.getByRole('switch', { name: 'Przełącz rozszerzenie Nawyki' });
  await scrollCenter(nawykiSwitch);
  await nawykiSwitch.click();
  await expect(nawykiSwitch).toHaveAttribute('aria-checked', 'true');

  await navigateViaChrome(page, isMobile, habitsDest);
  await expect(page.getByTestId('habits-plugin-disabled')).toHaveCount(0);
  await expect(page.getByTestId('habits-kpi-strip')).toBeVisible();

  errors.assertClean();
});

test('structural WASM persistence saves habit mutations across reload and opening Docs never wipes the user vault', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // Create a habit via RPC (not in any hardcoded persistence allowlist — relies on TrackingFs revision!).
  const createdName = 'Swarm Structural Persistence Habit';
  await page.evaluate((name) => {
    window.__BRULION_WASM__.rpc('habits.create', JSON.stringify({ name }));
  }, createdName);

  // Confirm the debounced IndexedDB snapshot captures `.brulion/habits.json`.
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(page);
      return raw && raw.includes(createdName);
    })
    .toBe(true);

  // Open the built-in Docs vault, then return to user vault — snapshot MUST preserve user notebook!
  await page.evaluate(() => {
    window.__BRULION_WASM__.rpc('vault.openDocs', '{}');
  });
  await page.evaluate(() => {
    window.__BRULION_WASM__.rpc('vault.close', '{}');
  });

  // Reload entire page and verify the habit persisted in the user notebook!
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const habitsDest = CORE_DESTINATIONS.find((d) => d.id === 'habits');
  await navigateViaChrome(page, isMobile, habitsDest);
  await expect(page.getByTestId('habits-view')).toContainText(createdName);

  errors.assertClean();
});



test('Gym catalog searches the full bundled exercise catalog (879 exercises, instructions, photos) in the browser build', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);
  // free-exercise-db frames: answered locally, so the test never reaches the network.
  const onePixelPng = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=',
    'base64',
  );
  await page.route('https://raw.githubusercontent.com/**', (route) =>
    route.fulfill({ status: 200, contentType: 'image/png', body: onePixelPng }),
  );

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // The shell inside brulion_wasm answers `gym.exercises` over the whole catalog.
  const direct = await page.evaluate(async () => {
    const raw = await window.__BRULION_WASM__.rpc(
      'gym.exercises',
      JSON.stringify({ query: 'wyciskanie lezac', locale: 'pl', limit: 5 }),
    );
    const all = JSON.parse(
      await window.__BRULION_WASM__.rpc('gym.exercises', JSON.stringify({ limit: 1 })),
    );
    return { found: JSON.parse(raw), total: all.total };
  });
  expect(direct.total).toBe(879);
  expect(direct.found.items[0].id).toBe('bench-press');
  expect(direct.found.items[0].name).toBe('Wyciskanie sztangi leżąc');

  await navigateViaChrome(page, isMobile, {
    id: 'gym',
    label: 'Siłownia',
    viewTestId: 'gym-view',
    mobileVia: 'drawer',
  });
  await page.getByTestId('gym-tab-catalog').click();
  const catalog = page.getByTestId('gym-catalog');
  await expect(catalog).toBeVisible();

  // More than the 16 built-in exercises: the first page of 50, and more to load.
  await expect(catalog.locator('.gym-catalog__row')).toHaveCount(50);
  await expect(page.getByTestId('gym-catalog-more')).toBeVisible();

  // A query without Polish diacritics finds the Polish name.
  const search = page.getByTestId('gym-catalog-search');
  await search.fill('wyciskanie lezac');
  await expect(catalog.locator('.gym-catalog__row').first()).toHaveAttribute(
    'data-testid',
    'gym-catalog-row-bench-press',
  );
  await expect(page.getByTestId('gym-catalog-row-bench-press')).toContainText(
    'Wyciskanie sztangi leżąc',
  );

  // An alias finds its exercise.
  await search.fill('Squats');
  await expect(catalog.locator('.gym-catalog__row').first()).toHaveAttribute(
    'data-testid',
    'gym-catalog-row-back-squat',
  );

  // An exercise of the full catalog only: its Polish instructions and its photos.
  await search.fill('Barbell Rear Delt Row');
  const rowBtn = page.getByTestId('gym-catalog-row-btn-barbell-rear-delt-row');
  await expect(rowBtn).toBeVisible();
  await rowBtn.click();
  const detail = page.getByTestId('gym-catalog-detail-barbell-rear-delt-row');
  await expect(detail).toBeVisible();
  await expect(detail.locator('.gym-catalog__steps li')).toHaveCount(5);
  await expect(page.getByTestId('gym-catalog-media-barbell-rear-delt-row')).toBeVisible();

  // Filters run in the shell: the calves chip (Polish label) narrows the whole catalog to 28.
  await search.fill('');
  const calves = page.getByTestId('gym-catalog-muscle-calves');
  await expect(calves).toHaveText('łydki');
  await scrollCenter(calves);
  await calves.click();
  await expect(calves).toHaveAttribute('aria-pressed', 'true');
  await expect(catalog.locator('.gym-catalog__row')).toHaveCount(28);
  await expect(page.getByTestId('gym-catalog-more')).toHaveCount(0);
  // Calf exercises on a machine: 6 of them.
  const machine = page.getByTestId('gym-catalog-equipment-machine');
  await scrollCenter(machine);
  await machine.click();
  await expect(catalog.locator('.gym-catalog__row')).toHaveCount(6);

  await assertNoObjectObjectText(page);
  errors.assertClean();
});

// ---- The stored snapshot is never written over unread, and only one tab saves ------------------

/** Every key of the snapshot object store with its value. */
async function readSnapshotStore(page) {
  return page.evaluate(
    ({ dbName, storeName }) =>
      new Promise((resolvePromise, rejectPromise) => {
        const req = indexedDB.open(dbName, 1);
        req.onupgradeneeded = () => {
          if (!req.result.objectStoreNames.contains(storeName)) {
            req.result.createObjectStore(storeName);
          }
        };
        req.onerror = () => rejectPromise(req.error || new Error(`Failed to open IndexedDB ${dbName}`));
        req.onsuccess = () => {
          const db = req.result;
          const entries = {};
          const tx = db.transaction(storeName, 'readonly');
          const cursorReq = tx.objectStore(storeName).openCursor();
          cursorReq.onerror = () => {
            db.close();
            rejectPromise(cursorReq.error || new Error('Failed to read the snapshot store'));
          };
          cursorReq.onsuccess = () => {
            const cursor = cursorReq.result;
            if (cursor) {
              entries[String(cursor.key)] = cursor.value;
              cursor.continue();
            } else {
              db.close();
              resolvePromise(entries);
            }
          };
        };
      }),
    { dbName: SNAPSHOT_DB_NAME, storeName: SNAPSHOT_STORE_NAME },
  );
}

/** Puts `entries` (key -> value) into the snapshot object store. */
async function writeSnapshotStore(page, entries) {
  await page.evaluate(
    ({ dbName, storeName, entries: toWrite }) =>
      new Promise((resolvePromise, rejectPromise) => {
        const req = indexedDB.open(dbName, 1);
        req.onupgradeneeded = () => {
          if (!req.result.objectStoreNames.contains(storeName)) {
            req.result.createObjectStore(storeName);
          }
        };
        req.onerror = () => rejectPromise(req.error || new Error(`Failed to open IndexedDB ${dbName}`));
        req.onsuccess = () => {
          const db = req.result;
          const tx = db.transaction(storeName, 'readwrite');
          tx.oncomplete = () => {
            db.close();
            resolvePromise();
          };
          tx.onerror = () => {
            db.close();
            rejectPromise(tx.error || new Error('Failed to write the snapshot store'));
          };
          for (const [key, value] of Object.entries(toWrite)) {
            tx.objectStore(storeName).put(value, key);
          }
        };
      }),
    { dbName: SNAPSHOT_DB_NAME, storeName: SNAPSHOT_STORE_NAME, entries },
  );
}

/**
 * Opens a page of the site's origin that does not start the app (the server answers 404 for a
 * missing file with an extension), so the browser's storage can be prepared before a start.
 */
async function openOriginWithoutApp(page) {
  await page.goto(`${baseUrl}/__no-such-file__.txt`, { waitUntil: 'domcontentloaded' });
}

/** A page made through the tab's own shell, the way an edit in that tab reaches it. */
async function createPageInTab(page, title) {
  await page.evaluate(async (pageTitle) => {
    await window.__BRULION_WASM__.rpc('page.create', JSON.stringify({ title: pageTitle }));
  }, title);
}

const QUARANTINE_PREFIX = `${SNAPSHOT_KEY}:quarantine:`;
const PAUSED_SAVE_WAIT_MS = 1500; // three debounces: a save that was going to happen has happened

test('an unsupported stored snapshot opens the recovery dialog and is never written over', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(err?.stack || String(err)));

  // What a newer Brulion could have stored: a snapshot version this build does not know.
  const stored = JSON.stringify({
    version: 99,
    vaultPath: '/brulion-web',
    files: {
      'Zażółć gęślą jaźń.md': { encoding: 'utf8', data: '- ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ — notatka z nowszej wersji\n' },
    },
  });
  await openOriginWithoutApp(page);
  await writeSnapshotStore(page, { [SNAPSHOT_KEY]: stored, [`${SNAPSHOT_KEY}:savedAt`]: Date.now() });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  const dialog = page.getByTestId('persistence-dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog).toHaveAttribute('data-kind', 'unrestorable');
  await expect(page.getByRole('alertdialog', { name: 'Zapisanego brulionu nie da się otworzyć' })).toBeVisible();
  await expect(page.getByTestId('persistence-error')).toContainText('Unsupported vault snapshot version: 99');
  await expect(dialog.getByRole('button')).toHaveText([
    'Pobierz zapisany brulion',
    'Zacznij od nowa',
    'Spróbuj ponownie',
  ]);
  if (isMobile) {
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, 'the dialog must not widen the phone page').toBeLessThanOrEqual(1);
  }
  // Escape chooses nothing.
  await page.keyboard.press('Escape');
  await expect(dialog).toBeVisible();

  // Edits in this tab, the page being hidden and a reload all leave the stored snapshot alone.
  await createPageInTab(page, 'Nie nadpisuj mnie');
  await page.evaluate(() => {
    window.dispatchEvent(new Event('pagehide'));
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await page.waitForTimeout(PAUSED_SAVE_WAIT_MS);
  expect(await readPersistedSnapshot(page)).toBe(stored);
  await page.reload({ waitUntil: 'domcontentloaded' });
  await expect(dialog).toBeVisible();
  expect(await readPersistedSnapshot(page)).toBe(stored);

  // "Download the stored notebook" hands over the stored text, byte for byte.
  const downloadPromise = page.waitForEvent('download');
  await page.getByTestId('persistence-download').click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toMatch(/^brulion-stored-notebook-\d{4}-\d{2}-\d{2}\.json$/);
  expect(readFileSync(await download.path(), 'utf8')).toBe(stored);

  // "Retry" reads it again; it still cannot be restored, so nothing changes.
  await page.getByTestId('persistence-retry').click();
  await expect(page.getByTestId('persistence-retry')).toBeEnabled();
  await expect(dialog).toBeVisible();
  expect(await readPersistedSnapshot(page)).toBe(stored);

  // "Start fresh" keeps it under a quarantine key, then this tab saves again.
  await page.getByTestId('persistence-start-fresh').click();
  await expect(dialog).toHaveCount(0);
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(page);
      return raw !== null && raw !== stored && JSON.parse(raw).version === 1;
    })
    .toBe(true);
  const afterFresh = await readSnapshotStore(page);
  const quarantined = Object.keys(afterFresh).filter((key) => key.startsWith(QUARANTINE_PREFIX));
  expect(quarantined).toHaveLength(1);
  expect(afterFresh[quarantined[0]]).toBe(stored);

  const AFTER = 'Po odzyskaniu ąćęłńóśźż';
  await createPageInTab(page, AFTER);
  await expect.poll(async () => (await readPersistedSnapshot(page))?.includes(AFTER) ?? false).toBe(true);
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await expect(dialog).toHaveCount(0);
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS.find((d) => d.id === 'allPages'));
  await expect(page.getByTestId('all-pages-view')).toContainText(AFTER);
  expect((await readSnapshotStore(page))[quarantined[0]]).toBe(stored);

  expect(pageErrors, `Unexpected uncaught pageerror(s):\n${pageErrors.join('\n')}`).toEqual([]);
});

test('a damaged stored snapshot is kept; Retry restores the notebook once the storage holds a good one', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const damaged = '{"version":1,"vaultPath":"/brulion-web","files":{"Zażółć gęślą jaźń.md":{"encoding":"utf8","da';
  await openOriginWithoutApp(page);
  await writeSnapshotStore(page, { [SNAPSHOT_KEY]: damaged });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  const dialog = page.getByTestId('persistence-dialog');
  await expect(dialog).toHaveAttribute('data-kind', 'unrestorable');
  await createPageInTab(page, 'Nie nadpisuj mnie');
  await page.waitForTimeout(PAUSED_SAVE_WAIT_MS);
  expect(await readPersistedSnapshot(page)).toBe(damaged);

  // The stored value becomes a good snapshot (here: this tab's own notebook with one more note).
  const RESTORED = 'Odzyskana notatka żółć';
  const repaired = await page.evaluate((title) => {
    const snapshot = JSON.parse(window.__BRULION_WASM__.exportSnapshot());
    delete snapshot.files['Nie nadpisuj mnie.md'];
    snapshot.files[`${title}.md`] = { encoding: 'utf8', data: '- pchnąć w tę łódź jeża\n' };
    return JSON.stringify(snapshot);
  }, RESTORED);
  await writeSnapshotStore(page, { [SNAPSHOT_KEY]: repaired });

  await page.getByTestId('persistence-retry').click();
  await expect(dialog).toHaveCount(0);
  // The view shows the restored notebook, not the one the tab started with.
  await waitForWasmAppBoot(page);
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS.find((d) => d.id === 'allPages'));
  await expect(page.getByTestId('all-pages-view')).toContainText(RESTORED);
  await expect(page.getByTestId('all-pages-view')).not.toContainText('Nie nadpisuj mnie');

  // Saving works again and nothing was quarantined: the user did not start fresh.
  const AFTER = 'Dopisane po ponowieniu';
  await createPageInTab(page, AFTER);
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(page);
      return Boolean(raw && raw.includes(AFTER) && raw.includes(RESTORED));
    })
    .toBe(true);
  const keys = Object.keys(await readSnapshotStore(page));
  expect(keys.filter((key) => key.startsWith(QUARANTINE_PREFIX))).toEqual([]);
});

test('Backups lists the notebook "Start fresh" set aside: download, a refused restore, delete', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(err?.stack || String(err)));

  // A whole notebook this build cannot open, as a newer Brulion could have stored it.
  const stored = JSON.stringify({
    version: 99,
    vaultPath: '/brulion-web',
    files: {
      'Zażółć gęślą jaźń.md': { encoding: 'utf8', data: '- ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ — notatka z nowszej wersji 🦔\n' },
    },
  });
  await openOriginWithoutApp(page);
  await writeSnapshotStore(page, { [SNAPSHOT_KEY]: stored, [`${SNAPSHOT_KEY}:savedAt`]: Date.now() });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  const recovery = page.getByTestId('persistence-dialog');
  await expect(recovery).toHaveAttribute('data-kind', 'unrestorable');
  // The dialog names the place where the notebook set aside is found afterwards.
  await expect(recovery).toContainText('Ustawienia → Kopie zapasowe');
  await page.getByTestId('persistence-start-fresh').click();
  await expect(recovery).toHaveCount(0);
  const KEPT = 'Po nowym początku ąćęłńóśźż';
  await createPageInTab(page, KEPT);
  await expect.poll(async () => (await readPersistedSnapshot(page))?.includes(KEPT) ?? false).toBe(true);

  const quarantineKeys = async () =>
    Object.keys(await readSnapshotStore(page)).filter((key) => key.startsWith(QUARANTINE_PREFIX));
  const [quarantineKey, ...others] = await quarantineKeys();
  expect(others).toEqual([]);
  const quarantinedAt = quarantineKey.slice(QUARANTINE_PREFIX.length);

  const openBackups = async () => {
    await navigateViaChrome(page, isMobile, CORE_DESTINATIONS.find((d) => d.id === 'settings'));
    const backupsNav = page.getByTestId('settings-view').getByTestId('settings-nav-backups');
    await scrollCenter(backupsNav);
    await backupsNav.click();
    await expect(page.getByTestId('settings-browser-snapshot-card')).toBeVisible();
  };

  // Settings → Backups shows it with the time it was set aside and its size as a file.
  await openBackups();
  const section = page.getByTestId('quarantined-snapshots');
  await scrollCenter(section);
  await expect(section).toBeVisible();
  await expect(section).toContainText('Bruliony odłożone przez „Zacznij od nowa”');
  const row = section.getByTestId('quarantined-snapshot-row');
  await expect(row).toHaveCount(1);
  await expect(row).toHaveAttribute('data-key', quarantineKey);
  await expect(row).toHaveAttribute('data-store', 'indexedDb');
  const dateLabel = await page.evaluate(
    (iso) => new Date(iso).toLocaleString('pl', { dateStyle: 'medium', timeStyle: 'short' }),
    quarantinedAt,
  );
  await expect(row.getByTestId('quarantined-snapshot-date')).toHaveText(dateLabel);
  const storedBytes = Buffer.byteLength(stored, 'utf8');
  expect(storedBytes).toBeLessThan(1024);
  await expect(row.getByTestId('quarantined-snapshot-size')).toHaveText(`${storedBytes} B`);
  if (isMobile) {
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, 'the list must not widen the phone page').toBeLessThanOrEqual(1);
    // At phone width the actions are icons, so the whole date is on screen.
    const cut = await row
      .getByTestId('quarantined-snapshot-date')
      .evaluate((el) => el.scrollWidth - el.clientWidth);
    expect(cut, 'the date must not be cut short').toBeLessThanOrEqual(0);
  }

  // "Download" hands over the stored text, byte for byte, and chooses nothing.
  const downloadPromise = page.waitForEvent('download');
  await row.getByTestId('quarantined-snapshot-download').click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe(
    `brulion-stored-notebook-${quarantinedAt.replace(/[:.]/g, '-')}.json`,
  );
  expect(readFileSync(await download.path(), 'utf8')).toBe(stored);
  expect(await quarantineKeys()).toEqual([quarantineKey]);

  // "Restore" goes through the snapshot import: this build rejects the copy, so the notebook in
  // use stays, on screen and in the storage.
  const confirm = page.getByTestId('quarantined-snapshot-confirm');
  await row.getByTestId('quarantined-snapshot-restore').click();
  await expect(page.getByRole('alertdialog', { name: 'Przywrócić ten brulion?' })).toBeVisible();
  await expect(confirm).toContainText(dateLabel);
  await confirm.getByTestId('quarantined-snapshot-confirm-ok').click();
  await expect(confirm).toHaveCount(0);
  await expect(
    page.locator('.b-toast', { hasText: 'Unsupported vault snapshot version: 99' }),
  ).toBeVisible();
  await page.waitForTimeout(PAUSED_SAVE_WAIT_MS);
  const afterRefusal = await readPersistedSnapshot(page);
  expect(JSON.parse(afterRefusal).version).toBe(1);
  expect(afterRefusal).toContain(KEPT);
  await expect(row).toHaveCount(1);
  expect((await readSnapshotStore(page))[quarantineKey]).toBe(stored);

  // "Delete" asks first; "Cancel" and Escape remove nothing.
  await row.getByTestId('quarantined-snapshot-delete').click();
  await expect(page.getByRole('alertdialog', { name: 'Usunąć ten brulion na stałe?' })).toBeVisible();
  await expect(confirm).toContainText(`${storedBytes} B`);
  // The keyboard's first answer is the one that removes nothing.
  await expect(confirm.getByTestId('quarantined-snapshot-confirm-cancel')).toBeFocused();
  if (isMobile) {
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, 'the confirmation must not widen the phone page').toBeLessThanOrEqual(1);
  }
  await confirm.getByTestId('quarantined-snapshot-confirm-cancel').click();
  await expect(confirm).toHaveCount(0);
  await row.getByTestId('quarantined-snapshot-delete').click();
  await expect(confirm).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(confirm).toHaveCount(0);
  expect(await quarantineKeys()).toEqual([quarantineKey]);

  await row.getByTestId('quarantined-snapshot-delete').click();
  await confirm.getByTestId('quarantined-snapshot-confirm-ok').click();
  await expect(confirm).toHaveCount(0);
  // The last copy takes the whole section with it, and the storage no longer holds the notebook.
  await expect(section).toHaveCount(0);
  expect(await quarantineKeys()).toEqual([]);
  const afterDelete = await readPersistedSnapshot(page);
  expect(JSON.parse(afterDelete).version).toBe(1);
  expect(afterDelete).toContain(KEPT);

  // A reload starts the notebook in use, with no dialog and nothing left to list.
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await expect(recovery).toHaveCount(0);
  await openBackups();
  await expect(section).toHaveCount(0);
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS.find((d) => d.id === 'allPages'));
  await expect(page.getByTestId('all-pages-view')).toContainText(KEPT);

  expect(pageErrors, `Unexpected uncaught pageerror(s):\n${pageErrors.join('\n')}`).toEqual([]);
});

test('a notebook with a PIN opens at the lock screen after a reload, and is back after the PIN', async ({ page }) => {
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const note = 'Zażółć gęślą jaźń za blokadą';
  const { todayPageId } = await wasmRpc(page, 'journal.list', { limit: 1 }).then((journal) => ({
    todayPageId: journal.days.find((day) => day.isToday).pageId,
  }));
  await wasmRpc(page, 'page.write', { pageId: todayPageId, content: `- ${note}\n` });
  await wasmRpc(page, 'settings.set', { patch: { language: 'de' } });
  await wasmRpc(page, 'lock.configure', { newPassphrase: '4829' });
  await expect
    .poll(async () => JSON.stringify(await readPersistedSnapshot(page)).includes('applock.json'), {
      timeout: 15_000,
    })
    .toBe(true);

  await page.reload();
  const lock = page.getByTestId('lock-screen-overlay');
  await expect(lock).toBeVisible();
  await expect(page.getByTestId('app-shell-error')).toHaveCount(0);
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');
  await expect(page.getByText(note)).toHaveCount(0);

  await lock.locator('input').fill('0000');
  await lock.locator('input').press('Enter');
  await expect(page.getByTestId('lock-error')).toBeVisible();

  await lock.locator('input').fill('4829');
  await lock.locator('input').press('Enter');
  await expect(lock).toHaveCount(0);
  await waitForWasmAppBoot(page);
  await expect(page.getByTestId('journal-view').getByText(note)).toBeVisible();
});

test('two tabs: the second is paused, takes over, and both notes survive a reload', async ({
  context,
  page: tabA,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const allPages = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  const errorsA = attachErrorCollectors(tabA);
  const NOTE_A = 'Notatka karty A — zażółć gęślą jaźń';
  const NOTE_B = 'Notatka karty B — pchnąć w tę łódź jeża';

  await tabA.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(tabA);
  await expect(tabA.getByTestId('persistence-dialog')).toHaveCount(0);

  // The first tab writes into today's journal (the palette's "Szybka notatka").
  await tabA.keyboard.press('Control+k');
  const palette = tabA.getByLabel('Wpisz polecenie lub nazwę strony…');
  await palette.fill('Szybka notatka');
  await palette.press('Enter');
  await tabA.getByTestId('capture-textarea').fill(NOTE_A);
  await tabA.getByTestId('capture-save-btn').click();
  await expect(tabA.getByTestId('journal-view')).toContainText(NOTE_A);

  // A second tab of the same browser is paused and says why.
  const tabB = await context.newPage();
  const errorsB = attachErrorCollectors(tabB);
  await tabB.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  const dialogB = tabB.getByTestId('persistence-dialog');
  await expect(dialogB).toHaveAttribute('data-kind', 'other_tab');
  await expect(tabB.getByRole('alertdialog', { name: 'Brulion jest otwarty w innej karcie' })).toBeVisible();
  await expect(dialogB.getByRole('button')).toHaveText(['Używaj tutaj']);
  await expect(tabA.getByTestId('persistence-dialog')).toHaveCount(0);

  // What the paused tab changes in its own memory is never saved.
  await createPageInTab(tabB, 'Zgubiona w wstrzymanej karcie');
  await tabB.waitForTimeout(PAUSED_SAVE_WAIT_MS);
  expect(await readPersistedSnapshot(tabB)).not.toContain('Zgubiona w wstrzymanej karcie');

  // "Use it here": the first tab saves and pauses, the second loads the stored notebook.
  await tabB.getByTestId('persistence-take-over').click();
  await expect(dialogB).toHaveCount(0);
  await waitForWasmAppBoot(tabB);
  await expect(tabB.getByTestId('journal-view')).toContainText(NOTE_A);
  const dialogA = tabA.getByTestId('persistence-dialog');
  await expect(dialogA).toHaveAttribute('data-kind', 'other_tab');

  // The second tab edits another note; the stored notebook now holds both.
  await createPageInTab(tabB, NOTE_B);
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(tabB);
      return Boolean(raw && raw.includes(NOTE_A) && raw.includes(NOTE_B));
    })
    .toBe(true);

  // The first tab, paused, cannot write its older notebook over it.
  await createPageInTab(tabA, 'Stara karta po przejęciu');
  await tabA.evaluate(() => window.dispatchEvent(new Event('pagehide')));
  await tabA.waitForTimeout(PAUSED_SAVE_WAIT_MS);
  const stored = await readPersistedSnapshot(tabA);
  expect(stored).toContain(NOTE_A);
  expect(stored).toContain(NOTE_B);
  expect(stored).not.toContain('Stara karta po przejęciu');
  expect(stored).not.toContain('Zgubiona w wstrzymanej karcie');

  // The second tab reloads: the first becomes the writer by itself and shows both edits.
  await tabB.reload({ waitUntil: 'domcontentloaded' });
  await expect(dialogA).toHaveCount(0);
  await expect(dialogB).toHaveAttribute('data-kind', 'other_tab');
  await waitForWasmAppBoot(tabA);
  await expect(tabA.getByTestId('journal-view')).toContainText(NOTE_A);
  await navigateViaChrome(tabA, isMobile, allPages);
  await expect(tabA.getByTestId('all-pages-view')).toContainText(NOTE_B);
  await expect(tabA.getByTestId('all-pages-view')).not.toContainText('Stara karta po przejęciu');

  // The first tab closes: the reloaded second one takes its place and shows both edits too.
  await tabA.close();
  await expect(dialogB).toHaveCount(0);
  await waitForWasmAppBoot(tabB);
  await expect(tabB.getByTestId('journal-view')).toContainText(NOTE_A);
  await navigateViaChrome(tabB, isMobile, allPages);
  await expect(tabB.getByTestId('all-pages-view')).toContainText(NOTE_B);

  errorsA.assertClean();
  errorsB.assertClean();
});

test('failed browser snapshot save shows non-blocking notice, exports valid JSON, and retries cleanly after unblocking', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const allPages = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
  const errors = attachErrorCollectors(page);
  const UNSAVED_NOTE = 'Zapis nieudany — zażółć gęślą jaźń ąćęłńóśźż';

  // Fail IndexedDB puts (and the snapshot localStorage fallback) with QuotaExceededError until
  // the test flips `window.__BRULION_FAIL_SNAPSHOT_SAVE__ = false`.
  await page.addInitScript((snapshotKey) => {
    window.__BRULION_FAIL_SNAPSHOT_SAVE__ = true;

    const origPut = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (...args) {
      if (window.__BRULION_FAIL_SNAPSHOT_SAVE__) {
        throw new DOMException('The quota has been exceeded.', 'QuotaExceededError');
      }
      return origPut.apply(this, args);
    };

    const origSetItem = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key, value) {
      if (
        window.__BRULION_FAIL_SNAPSHOT_SAVE__ &&
        this === window.localStorage &&
        (key === snapshotKey ||
          key === `${snapshotKey}:savedAt` ||
          key === `${snapshotKey}:revision`)
      ) {
        throw new DOMException('The quota has been exceeded.', 'QuotaExceededError');
      }
      return origSetItem.apply(this, [key, value]);
    };
  }, SNAPSHOT_KEY);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await expect(page.getByTestId('persistence-save-error')).toHaveCount(0);

  // Create a note; the debounced snapshot save rejects and shows the non-blocking banner.
  await createPageInTab(page, UNSAVED_NOTE);
  const banner = page.getByTestId('persistence-save-error');
  await expect(banner).toBeVisible({ timeout: 5_000 });
  await expect(banner).toHaveAttribute('role', 'alert');
  await expect(page.getByTestId('persistence-dialog')).toHaveCount(0);
  await expect(banner).toContainText('Nie udało się zapisać brulionu w tej przeglądarce');
  await expect(page.getByTestId('persistence-save-error-detail')).toContainText(
    'The quota has been exceeded.',
  );

  if (isMobile) {
    const metrics = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="persistence-save-error"]');
      const rect = el ? el.getBoundingClientRect() : null;
      return {
        docScrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        bannerLeft: rect ? Math.round(rect.left) : -1,
        bannerRight: rect ? Math.round(rect.right) : 9999,
      };
    });
    expect(metrics.docScrollWidth).toBeLessThanOrEqual(metrics.innerWidth + 1);
    expect(metrics.bannerLeft).toBeGreaterThanOrEqual(0);
    expect(metrics.bannerRight).toBeLessThanOrEqual(metrics.innerWidth + 1);
  }

  // The notice is non-blocking: the user can still navigate and inspect their in-memory note.
  await navigateViaChrome(page, isMobile, allPages);
  await expect(page.getByTestId('all-pages-view')).toContainText(UNSAVED_NOTE);
  await expect(banner).toBeVisible();

  // "Export snapshot (JSON)" downloads a valid JSON snapshot containing the unsaved note.
  const downloadPromise = page.waitForEvent('download');
  await page.getByTestId('persistence-save-export').click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toMatch(/^brulion-snapshot-\d{4}-\d{2}-\d{2}\.json$/);
  const exportedRaw = readFileSync(await download.path(), 'utf8');
  const exportedJson = JSON.parse(exportedRaw);
  expect(exportedJson.version).toBe(1);
  expect(exportedJson.vaultPath).toBe('/brulion-web');
  expect(exportedRaw).toContain(UNSAVED_NOTE);
  await expect(banner).toBeVisible();

  // Clicking Retry while storage still refuses leaves the notice visible and writes nothing.
  await page.getByTestId('persistence-save-retry').click();
  await expect(page.getByTestId('persistence-save-retry')).toBeEnabled();
  await expect(banner).toBeVisible();
  expect(await readPersistedSnapshot(page)).toBeNull();

  // Unblock storage atomically on Retry click so a background backoff timer cannot race the click.
  await page.evaluate(() => {
    const btn = document.querySelector('[data-testid="persistence-save-retry"]');
    if (!btn) throw new Error('Expected persistence-save-retry button');
    btn.addEventListener(
      'click',
      () => {
        window.__BRULION_FAIL_SNAPSHOT_SAVE__ = false;
      },
      { capture: true, once: true },
    );
  });
  await page.getByTestId('persistence-save-retry').click();

  // Retry saves the pending snapshot immediately and clears the notice.
  await expect(banner).toHaveCount(0);
  await expect
    .poll(async () => (await readPersistedSnapshot(page))?.includes(UNSAVED_NOTE) ?? false)
    .toBe(true);

  // Reloading restores the retried note with no save-error notice.
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await expect(page.getByTestId('persistence-save-error')).toHaveCount(0);
  await navigateViaChrome(page, isMobile, allPages);
  await expect(page.getByTestId('all-pages-view')).toContainText(UNSAVED_NOTE);

  errors.assertClean();
});

function createWebdavFixtureServer(basePath = '/dav/Brulion') {
  const normBase = basePath.replace(/\/+$/, '');
  const files = new Map();
  const dirs = new Set(['']);
  const requests = [];
  let etagSeq = 1;

  const nextEtag = () => `e2e-etag-${etagSeq++}`;
  const ensureParents = (relPath) => {
    const segs = relPath.split('/').filter(Boolean);
    let acc = '';
    for (let i = 0; i < segs.length - 1; i += 1) {
      acc = acc ? `${acc}/${segs[i]}` : segs[i];
      dirs.add(acc);
    }
  };
  const putFile = (relPath, data, contentType = 'text/markdown; charset=utf-8') => {
    const clean = relPath.replace(/^\/+|\/+$/g, '');
    ensureParents(clean);
    const bytes = Buffer.isBuffer(data)
      ? Buffer.from(data)
      : data instanceof Uint8Array
        ? Buffer.from(data)
        : Buffer.from(String(data), 'utf8');
    const etag = nextEtag();
    files.set(clean, {
      bytes,
      etag,
      lastModified: new Date(1_760_000_000_000 + etagSeq * 1000).toUTCString(),
      contentType,
    });
    return etag;
  };
  const encodeHref = (relPath, isDir) => {
    if (!relPath) return `${normBase}/`;
    const enc = relPath
      .split('/')
      .filter(Boolean)
      .map((s) => encodeURIComponent(s))
      .join('/');
    return isDir ? `${normBase}/${enc}/` : `${normBase}/${enc}`;
  };
  const escXml = (s) =>
    s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  const stripEtag = (raw) =>
    String(raw || '')
      .trim()
      .replace(/^W\//i, '')
      .replace(/^"(.*)"$/, '$1');

  const corsHeaders = {
    'Access-Control-Allow-Origin': '*',
    'Access-Control-Allow-Methods': 'OPTIONS, PROPFIND, GET, HEAD, PUT, MKCOL, DELETE',
    'Access-Control-Allow-Headers': 'Authorization, Content-Type, Depth, If-Match, If-None-Match',
    'Access-Control-Expose-Headers': 'ETag, Last-Modified, Content-Length',
  };

  const davServer = http.createServer((req, res) => {
    const method = (req.method || 'GET').toUpperCase();
    if (method === 'OPTIONS') {
      res.writeHead(204, corsHeaders);
      res.end();
      return;
    }

    const parsed = new URL(req.url || '/', 'http://127.0.0.1');
    const decodedPath = parsed.pathname
      .split('/')
      .map((seg) => decodeURIComponent(seg))
      .join('/')
      .replace(/\/+$/, '');
    let relPath = null;
    if (decodedPath === normBase) {
      relPath = '';
    } else if (decodedPath.startsWith(`${normBase}/`)) {
      relPath = decodedPath.slice(normBase.length + 1);
    }
    if (relPath === null) {
      res.writeHead(404, corsHeaders);
      res.end('Not Found');
      return;
    }

    requests.push({
      method,
      path: relPath,
      ifMatch: req.headers['if-match'] || null,
      ifNoneMatch: req.headers['if-none-match'] || null,
    });

    const chunks = [];
    req.on('data', (chunk) => chunks.push(chunk));
    req.on('end', () => {
      const body = Buffer.concat(chunks);

      if (method === 'PROPFIND') {
        if (!dirs.has(relPath)) {
          res.writeHead(404, corsHeaders);
          res.end('Not Found');
          return;
        }
        const depth = String(req.headers.depth ?? '1');
        const blocks = [
          `<d:response><d:href>${escXml(encodeHref(relPath, true))}</d:href>` +
            `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>` +
            `<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
        ];
        if (depth !== '0') {
          const prefix = relPath ? `${relPath}/` : '';
          for (const dir of dirs) {
            if (!dir || dir === relPath || !dir.startsWith(prefix)) continue;
            if (dir.slice(prefix.length).includes('/')) continue;
            blocks.push(
              `<d:response><d:href>${escXml(encodeHref(dir, true))}</d:href>` +
                `<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>` +
                `<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
            );
          }
          for (const [fPath, file] of files) {
            if (!fPath.startsWith(prefix)) continue;
            if (fPath.slice(prefix.length).includes('/')) continue;
            blocks.push(
              `<d:response><d:href>${escXml(encodeHref(fPath, false))}</d:href>` +
                `<d:propstat><d:prop><d:resourcetype/>` +
                `<d:getetag>&quot;${escXml(file.etag)}&quot;</d:getetag>` +
                `<d:getlastmodified>${escXml(file.lastModified)}</d:getlastmodified>` +
                `<d:getcontentlength>${file.bytes.length}</d:getcontentlength>` +
                `</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`,
            );
          }
        }
        res.writeHead(207, {
          ...corsHeaders,
          'Content-Type': 'application/xml; charset=utf-8',
        });
        res.end(
          `<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">${blocks.join('')}</d:multistatus>`,
        );
        return;
      }

      if (method === 'MKCOL') {
        if (dirs.has(relPath)) {
          res.writeHead(405, corsHeaders);
          res.end();
          return;
        }
        const parent = relPath.includes('/') ? relPath.slice(0, relPath.lastIndexOf('/')) : '';
        if (!dirs.has(parent)) {
          res.writeHead(409, corsHeaders);
          res.end();
          return;
        }
        dirs.add(relPath);
        res.writeHead(201, corsHeaders);
        res.end();
        return;
      }

      if (method === 'GET' || method === 'HEAD') {
        const entry = files.get(relPath);
        if (!entry) {
          res.writeHead(404, corsHeaders);
          res.end('Not Found');
          return;
        }
        res.writeHead(200, {
          ...corsHeaders,
          'Content-Type': entry.contentType,
          ETag: `"${entry.etag}"`,
          'Last-Modified': entry.lastModified,
          'Content-Length': String(entry.bytes.length),
        });
        res.end(method === 'HEAD' ? undefined : entry.bytes);
        return;
      }

      if (method === 'PUT') {
        const existing = files.get(relPath);
        if (req.headers['if-none-match'] === '*' && existing) {
          res.writeHead(412, corsHeaders);
          res.end('Precondition Failed');
          return;
        }
        if (req.headers['if-match']) {
          const expected = stripEtag(req.headers['if-match']);
          if (!existing || existing.etag !== expected) {
            res.writeHead(412, corsHeaders);
            res.end('Precondition Failed');
            return;
          }
        }
        const parent = relPath.includes('/') ? relPath.slice(0, relPath.lastIndexOf('/')) : '';
        if (!dirs.has(parent)) {
          res.writeHead(409, corsHeaders);
          res.end('Conflict');
          return;
        }
        const etag = nextEtag();
        const lastModified = new Date(1_760_000_000_000 + etagSeq * 1000).toUTCString();
        files.set(relPath, {
          bytes: body,
          etag,
          lastModified,
          contentType: String(req.headers['content-type'] || 'application/octet-stream'),
        });
        res.writeHead(existing ? 204 : 201, {
          ...corsHeaders,
          ETag: `"${etag}"`,
          'Last-Modified': lastModified,
        });
        res.end();
        return;
      }

      if (method === 'DELETE') {
        const existing = files.get(relPath);
        if (!existing) {
          res.writeHead(404, corsHeaders);
          res.end('Not Found');
          return;
        }
        if (req.headers['if-match']) {
          const expected = stripEtag(req.headers['if-match']);
          if (existing.etag !== expected) {
            res.writeHead(412, corsHeaders);
            res.end('Precondition Failed');
            return;
          }
        }
        files.delete(relPath);
        res.writeHead(204, corsHeaders);
        res.end();
        return;
      }

      res.writeHead(405, corsHeaders);
      res.end();
    });
  });

  return { server: davServer, files, dirs, requests, putFile };
}

test('browser WebDAV sync keeps nested Polish folders and binary attachments, is idempotent on run 2, and propagates remote deletion', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  const fixture = createWebdavFixtureServer('/dav/Brulion');
  const pngBytes = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x01, 0xfe]);
  fixture.putFile('Projekty/Plan.md', '# Plan projektu\n- Zadanie z serwera\n');
  fixture.putFile(
    'Projekty/2026/Żółć i Łódź.md',
    '# Zażółć gęślą jaźń\n- Wielopoziomowy folder\n',
  );
  fixture.putFile('assets/schemat-łódź.png', pngBytes, 'image/png');

  await new Promise((resolveListen) => fixture.server.listen(0, '127.0.0.1', resolveListen));
  const davAddress = fixture.server.address();
  const davServerUrl = `http://127.0.0.1:${davAddress.port}/dav`;

  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
    await navigateViaChrome(page, isMobile, settingsDest);
    const settingsView = page.getByTestId('settings-view');
    const syncNav = settingsView.getByTestId('settings-nav-sync');
    if (await syncNav.isVisible()) {
      await syncNav.click();
    }
    const syncSection = settingsView.getByTestId('settings-sync-section');
    await expect(syncSection).toBeVisible();

    // Configure WebDAV pointing to our local fixture server and save.
    await syncSection.getByRole('tab', { name: 'WebDAV', exact: true }).click();
    await syncSection.getByTestId('sync-server-url-input').fill(davServerUrl);
    await syncSection.getByTestId('sync-remote-folder-input').fill('Brulion');
    await syncSection.getByTestId('sync-save-btn').click();

    const syncNowBtn = syncSection.getByRole('button', { name: 'Synchronizuj teraz' });
    await expect(syncNowBtn).toBeVisible();

    // Run #1: download nested Polish notes + binary attachment and upload starter vault notes.
    await syncNowBtn.click();
    await expect
      .poll(async () => {
        const tree = await page.evaluate(() =>
          JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}')),
        );
        const ids = tree.folders.flatMap((f) => f.pages.map((p) => p.id));
        return ids.includes('Projekty/Plan.md') && ids.includes('Projekty/2026/Żółć i Łódź.md');
      })
      .toBe(true);

    const afterRun1 = await page.evaluate(() => {
      const tree = JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}'));
      const ids = tree.folders.flatMap((f) => f.pages.map((p) => p.id)).sort();
      const attachments = JSON.parse(window.__BRULION_WASM__.rpc('attachments.list', '{}'));
      const attBytes = Array.from(window.__BRULION_WASM__.readVaultFile('assets/schemat-łódź.png') ?? []);
      return { ids, attachmentPaths: attachments.items.map((a) => a.path), attBytes };
    });

    expect(afterRun1.ids).toContain('Projekty/Plan.md');
    expect(afterRun1.ids).toContain('Projekty/2026/Żółć i Łódź.md');
    // Must never duplicate nested notes at vault root!
    expect(afterRun1.ids).not.toContain('Plan.md');
    expect(afterRun1.ids).not.toContain('Żółć i Łódź.md');
    // Binary attachment arrived byte-for-byte.
    expect(afterRun1.attachmentPaths).toContain('assets/schemat-łódź.png');
    expect(afterRun1.attBytes).toEqual(Array.from(pngBytes));
    // Starter notes were uploaded with If-None-Match: *.
    expect(fixture.files.has('Witaj w Brulionie.md')).toBe(true);
    const welcomePut = fixture.requests.find(
      (r) => r.method === 'PUT' && r.path === 'Witaj w Brulionie.md',
    );
    expect(welcomePut?.ifNoneMatch).toBe('*');

    // Run #2: consecutive run with no changes must transfer nothing and create zero duplicates.
    fixture.requests.length = 0;
    await syncNowBtn.click();
    await expect
      .poll(() => fixture.requests.some((r) => r.method === 'PROPFIND'))
      .toBe(true);
    await expect(syncNowBtn).toBeEnabled();
    // Wait briefly for the sync pass to finish settling.
    await expect
      .poll(() => page.locator('.b-toast').filter({ hasText: /aktualny|up to date/i }).count())
      .toBeGreaterThan(0);

    const run2Mutations = fixture.requests.filter((r) =>
      ['PUT', 'DELETE', 'GET'].includes(r.method),
    );
    expect(run2Mutations).toEqual([]);
    const idsAfterRun2 = await page.evaluate(() => {
      const tree = JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}'));
      return tree.folders.flatMap((f) => f.pages.map((p) => p.id)).sort();
    });
    expect(idsAfterRun2).toEqual(afterRun1.ids);

    // Run #3: delete `Projekty/Plan.md` on the remote WebDAV server -> removed locally!
    fixture.files.delete('Projekty/Plan.md');
    fixture.requests.length = 0;
    await syncNowBtn.click();
    await expect
      .poll(async () => {
        const tree = await page.evaluate(() =>
          JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}')),
        );
        const ids = tree.folders.flatMap((f) => f.pages.map((p) => p.id));
        return !ids.includes('Projekty/Plan.md');
      })
      .toBe(true);

    // Deleted note must not be re-uploaded; sibling nested note and attachment stay intact.
    expect(fixture.files.has('Projekty/Plan.md')).toBe(false);
    const idsAfterRun3 = await page.evaluate(() => {
      const tree = JSON.parse(window.__BRULION_WASM__.rpc('tree.list', '{}'));
      return tree.folders.flatMap((f) => f.pages.map((p) => p.id)).sort();
    });
    expect(idsAfterRun3).toContain('Projekty/2026/Żółć i Łódź.md');
    expect(idsAfterRun3).not.toContain('Projekty/Plan.md');

    // Verify the live UI reflects the synced nested Polish note and removed remote-deleted note.
    const allPagesDest = CORE_DESTINATIONS.find((d) => d.id === 'allPages');
    await navigateViaChrome(page, isMobile, allPagesDest);
    const allPagesView = page.getByTestId('all-pages-view');
    await expect(allPagesView).toContainText('Żółć i Łódź');
    await expect(allPagesView).not.toContainText('Projekty/Plan.md');

    errors.assertClean();
  } finally {
    await new Promise((resolveClose) => fixture.server.close(resolveClose));
  }
});

function readSiteBuildId(dir) {
  const html = readFileSync(join(dir, 'index.html'), 'utf8');
  const match = html.match(/<meta\s+name="brulion-build-id"\s+content="([^"]+)"/i);
  return match ? match[1].trim() : '';
}

function deriveAlternateBuildId(sourceId) {
  const chars = Array.from(sourceId);
  const flipCount = Math.min(6, chars.length);
  for (let i = chars.length - flipCount; i < chars.length; i += 1) {
    const ch = chars[i];
    if (ch >= '0' && ch <= '9') {
      chars[i] = ch === '0' ? '1' : '0';
    } else if (ch >= 'a' && ch <= 'z') {
      chars[i] = ch === 'a' ? 'b' : 'a';
    } else if (ch >= 'A' && ch <= 'Z') {
      chars[i] = ch === 'A' ? 'B' : 'A';
    }
  }
  const alt = chars.join('');
  if (alt === sourceId) {
    throw new Error(`Failed to derive a distinct same-length build id from "${sourceId}"`);
  }
  return alt;
}

function replaceExactBytes(buffer, needleStr, replacementStr) {
  const needle = Buffer.from(needleStr, 'utf8');
  const replacement = Buffer.from(replacementStr, 'utf8');
  if (needle.length !== replacement.length) {
    throw new Error(
      `Exact-length byte replacement requires equal lengths (${needle.length} vs ${replacement.length})`,
    );
  }
  const copy = Buffer.from(buffer);
  let offset = 0;
  let count = 0;
  while (offset <= copy.length - needle.length) {
    const idx = copy.indexOf(needle, offset);
    if (idx === -1) break;
    replacement.copy(copy, idx);
    count += 1;
    offset = idx + needle.length;
  }
  return { buffer: copy, count };
}

function cloneSiteWithBuildId(srcDir, destDir, sourceBuildId, targetBuildId) {
  cpSync(srcDir, destDir, { recursive: true });

  const replaceTextFile = (filePath) => {
    if (!existsSync(filePath)) return false;
    const raw = readFileSync(filePath, 'utf8');
    if (raw.includes(sourceBuildId)) {
      writeFileSync(filePath, raw.replaceAll(sourceBuildId, targetBuildId), 'utf8');
      return true;
    }
    return false;
  };

  replaceTextFile(join(destDir, 'index.html'));
  replaceTextFile(join(destDir, '404.html'));
  replaceTextFile(join(destDir, 'sw.js'));
  replaceTextFile(join(destDir, 'wasm', 'brulion_wasm.js'));

  const assetsDir = join(destDir, 'assets');
  const jsFiles = readdirSync(assetsDir).filter((name) => name.endsWith('.js'));
  const renames = new Map();
  // Vite/Rollup base64url chunk hashes may contain or end with `-` (e.g. `index-BwX4Y9s-.js`).
  // Appending `-buildA00` before `.js` guarantees a distinct, 1-to-1 Build A filename for every chunk.
  const buildAChunkName = (name) => {
    const renamed = name.replace(/\.js$/, '-buildA00.js');
    if (renamed === name) {
      throw new Error(`Expected .js asset name to produce a distinct Build A name: "${name}"`);
    }
    return renamed;
  };

  for (const name of jsFiles) {
    const full = join(assetsDir, name);
    const modified = replaceTextFile(full);
    if (modified) {
      renames.set(name, buildAChunkName(name));
    }
  }

  // Keep Vite's content-addressing invariant: any chunk whose contents change (including chunks
  // importing a renamed chunk) gets its own Build A filename hash, so Build A's SW cache never
  // serves a mutated chunk under Build B's filename.
  let expanded = true;
  while (expanded) {
    expanded = false;
    for (const name of jsFiles) {
      if (renames.has(name)) continue;
      const src = readFileSync(join(assetsDir, name), 'utf8');
      for (const oldName of renames.keys()) {
        if (src.includes(oldName)) {
          renames.set(name, buildAChunkName(name));
          expanded = true;
          break;
        }
      }
    }
  }

  for (const [oldName, newName] of renames) {
    if (oldName !== newName) {
      renameSync(join(assetsDir, oldName), join(assetsDir, newName));
    }
  }

  const orderedRenames = [...renames.entries()].sort((a, b) => b[0].length - a[0].length);
  const applyRenames = (filePath) => {
    if (!existsSync(filePath)) return;
    let src = readFileSync(filePath, 'utf8');
    let changed = false;
    for (const [oldName, newName] of orderedRenames) {
      if (oldName !== newName && src.includes(oldName)) {
        src = src.replaceAll(oldName, newName);
        changed = true;
      }
    }
    if (changed) {
      writeFileSync(filePath, src, 'utf8');
    }
  };

  applyRenames(join(destDir, 'index.html'));
  applyRenames(join(destDir, '404.html'));
  applyRenames(join(destDir, 'sw.js'));
  for (const name of readdirSync(assetsDir)) {
    if (name.endsWith('.js')) {
      applyRenames(join(assetsDir, name));
    }
  }

  const wasmBinPath = join(destDir, 'wasm', 'brulion_wasm_bg.wasm');
  const { buffer: patchedWasm, count } = replaceExactBytes(
    readFileSync(wasmBinPath),
    sourceBuildId,
    targetBuildId,
  );
  if (count < 1) {
    throw new Error(
      `Expected build id "${sourceBuildId}" to be embedded inside ${wasmBinPath} (found 0 occurrences)`,
    );
  }
  writeFileSync(wasmBinPath, patchedWasm);
}

function createSwappableStaticSiteServer(initialRootDir, options = {}) {
  let currentRoot = resolve(initialRootDir);
  const requests = [];

  const srv = http.createServer((req, res) => {
    const method = req.method || 'GET';
    if (method !== 'GET' && method !== 'HEAD') {
      res.writeHead(405, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Method Not Allowed');
      return;
    }

    const parsed = new URL(req.url || '/', 'http://127.0.0.1');
    let pathname;
    try {
      pathname = decodeURIComponent(parsed.pathname);
    } catch {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Bad Request');
      return;
    }

    requests.push({
      pathname,
      search: parsed.search,
      url: req.url || '/',
      isNavigate:
        req.headers['sec-fetch-mode'] === 'navigate' ||
        req.headers['sec-fetch-dest'] === 'document',
    });

    const override = options.resolveOverride?.(pathname, parsed.searchParams, req) ?? null;
    const rootForReq = override?.rootDir ? resolve(override.rootDir) : currentRoot;
    const indexHtmlPath = join(rootForReq, 'index.html');

    let filePath = normalize(join(rootForReq, pathname));
    if (!filePath.startsWith(rootForReq + sep) && filePath !== rootForReq) {
      res.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Forbidden');
      return;
    }

    let servedPath = null;
    if (existsSync(filePath)) {
      const st = statSync(filePath);
      if (st.isDirectory()) {
        const dirIndex = join(filePath, 'index.html');
        if (existsSync(dirIndex) && statSync(dirIndex).isFile()) {
          servedPath = dirIndex;
        }
      } else if (st.isFile()) {
        servedPath = filePath;
      }
    }

    if (!servedPath) {
      if (pathname === '/favicon.ico') {
        res.writeHead(204, { Connection: 'close' });
        res.end();
        return;
      }
      if (!extname(pathname)) {
        servedPath = indexHtmlPath;
      } else {
        res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
        res.end('Not Found');
        return;
      }
    }

    try {
      const data = readFileSync(servedPath);
      const contentType = MIME_TYPES[extname(servedPath).toLowerCase()] || 'application/octet-stream';
      res.writeHead(200, {
        'Content-Type': contentType,
        'Content-Length': data.byteLength,
        'Cache-Control': 'no-store',
        Connection: 'close',
      });
      if (method === 'HEAD') {
        res.end();
      } else {
        res.end(data);
      }
    } catch {
      res.writeHead(500, { 'Content-Type': 'text/plain; charset=utf-8', Connection: 'close' });
      res.end('Internal Server Error');
    }
  });

  return {
    server: srv,
    requests,
    setRootDir(nextDir) {
      currentRoot = resolve(nextDir);
    },
  };
}

test('PWA upgrade: swapping Build A to Build B serves matching WASM on first reload and offline reload still boots', async ({
  page,
}) => {
  const buildIdB = readSiteBuildId(siteDir);
  expect(
    buildIdB.length,
    'Expected dist-wasm-web/site/index.html to carry a non-empty <meta name="brulion-build-id">',
  ).toBeGreaterThan(0);

  const buildIdA = deriveAlternateBuildId(buildIdB);
  const workDir = mkdtempSync(join(tmpdir(), 'brulion-pwa-swap-'));
  const siteA = join(workDir, 'site-a');
  cloneSiteWithBuildId(siteDir, siteA, buildIdB, buildIdA);

  const swappable = createSwappableStaticSiteServer(siteA);
  await new Promise((ok) => swappable.server.listen(0, '127.0.0.1', ok));
  const { port } = swappable.server.address();
  const swapBaseUrl = `http://127.0.0.1:${port}`;

  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(err?.stack || String(err)));

  try {
    // 1. Load Build A and wait until its Service Worker activates and controls the page.
    await page.goto(`${swapBaseUrl}/`, { waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    await expect
      .poll(
        async () =>
          page.evaluate(async () => {
            if (!('serviceWorker' in navigator)) return null;
            const reg = await navigator.serviceWorker.ready;
            const keys = await caches.keys();
            return {
              controlled: Boolean(navigator.serviceWorker.controller),
              active: Boolean(reg.active),
              caches: keys,
            };
          }),
        { timeout: 15_000 },
      )
      .toEqual(
        expect.objectContaining({
          controlled: true,
          active: true,
          caches: expect.arrayContaining([`brulion-pwa-v${buildIdA}`]),
        }),
      );

    const buildInfoA = await page.evaluate(() => ({
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(buildInfoA.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdA,
        wasmBuildId: buildIdA,
        matched: true,
      }),
    );
    expect(buildInfoA.bridgeBuildId).toBe(buildIdA);
    expect(buildInfoA.status.open).toBe(true);

    // 2. Swap the served directory from Build A to Build B and reload ONCE.
    swappable.setRootDir(siteDir);
    await page.reload({ waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const buildInfoB = await page.evaluate(() => ({
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      datasetFrontend: document.documentElement.dataset.brulionFrontendBuildId ?? null,
      datasetWasm: document.documentElement.dataset.brulionWasmBuildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
      bootstrap: JSON.parse(window.__BRULION_WASM__.rpc('app.bootstrap', '{}')),
    }));

    expect(buildInfoB.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdB,
        wasmBuildId: buildIdB,
        matched: true,
      }),
    );
    expect(buildInfoB.bridgeBuildId).toBe(buildIdB);
    expect(buildInfoB.datasetFrontend).toBe(buildIdB);
    expect(buildInfoB.datasetWasm).toBe(buildIdB);
    expect(buildInfoB.status.open).toBe(true);
    expect(buildInfoB.status.pageCount).toBeGreaterThan(0);
    expect(buildInfoB.bootstrap.platform).toBe('web');

    // Wait until Build B's versioned WASM is present in Cache Storage so offline reload is deterministic.
    await expect
      .poll(
        async () =>
          page.evaluate(async (id) => {
            const match = await caches.match(`./wasm/brulion_wasm_bg.wasm?v=${encodeURIComponent(id)}`);
            return Boolean(match);
          }, buildIdB),
        { timeout: 15_000 },
      )
      .toBe(true);

    // 3. Go offline and reload: app must still boot cleanly from cache with matching Build B ids & working RPC.
    await page.context().setOffline(true);
    await page.reload({ waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const offlineInfo = await page.evaluate(() => ({
      onLine: navigator.onLine,
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(offlineInfo.onLine).toBe(false);
    expect(offlineInfo.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdB,
        wasmBuildId: buildIdB,
        matched: true,
      }),
    );
    expect(offlineInfo.bridgeBuildId).toBe(buildIdB);
    expect(offlineInfo.status.open).toBe(true);

    // 4. Go back online, activate Build B's waiting Service Worker so Build A's cache is pruned,
    //    then go offline again and verify Build B's own precache still boots cleanly.
    await page.context().setOffline(false);
    await page.evaluate(async () => {
      const reg = await navigator.serviceWorker.getRegistration();
      if (!reg) return;
      await reg.update().catch(() => {});
      const target = reg.waiting || reg.installing;
      if (target && target.state !== 'installed' && target.state !== 'activated') {
        await new Promise((done) => {
          const onChange = () => {
            if (target.state === 'installed' || target.state === 'activated' || target.state === 'redundant') {
              target.removeEventListener('statechange', onChange);
              done();
            }
          };
          target.addEventListener('statechange', onChange);
        });
      }
      if (reg.waiting) {
        const changed = new Promise((done) =>
          navigator.serviceWorker.addEventListener('controllerchange', () => done(), { once: true }),
        );
        reg.waiting.postMessage({ type: 'SKIP_WAITING' });
        await changed;
      }
    });

    await expect
      .poll(async () => page.evaluate(() => caches.keys()), { timeout: 15_000 })
      .toEqual([`brulion-pwa-v${buildIdB}`]);

    await page.context().setOffline(true);
    await page.reload({ waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(page);

    const postPruneOfflineInfo = await page.evaluate(() => ({
      onLine: navigator.onLine,
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(postPruneOfflineInfo.onLine).toBe(false);
    expect(postPruneOfflineInfo.handshake).toEqual(
      expect.objectContaining({
        frontendBuildId: buildIdB,
        wasmBuildId: buildIdB,
        matched: true,
      }),
    );
    expect(postPruneOfflineInfo.bridgeBuildId).toBe(buildIdB);
    expect(postPruneOfflineInfo.status.open).toBe(true);
    expect(pageErrors).toEqual([]);
  } finally {
    await page.context().setOffline(false).catch(() => {});
    await new Promise((ok) => swappable.server.close(ok));
    rmSync(workDir, { recursive: true, force: true });
  }
});

test('PWA mismatch handshake: stale WASM recovers via fresh fetch and one-shot reload never loops', async ({
  browser,
}, testInfo) => {
  const buildIdB = readSiteBuildId(siteDir);
  expect(buildIdB.length).toBeGreaterThan(0);

  const buildIdA = deriveAlternateBuildId(buildIdB);
  const workDir = mkdtempSync(join(tmpdir(), 'brulion-pwa-mismatch-'));
  const siteA = join(workDir, 'site-a');
  cloneSiteWithBuildId(siteDir, siteA, buildIdB, buildIdA);

  // Part A: stale WASM on initial ?v=B request, fresh WASM on ?v=B&fresh=... -> recovers without reload.
  const freshServer = createSwappableStaticSiteServer(siteDir, {
    resolveOverride(pathname, searchParams) {
      if (pathname.startsWith('/wasm/') && !searchParams.has('fresh')) {
        return { rootDir: siteA };
      }
      return null;
    },
  });
  await new Promise((ok) => freshServer.server.listen(0, '127.0.0.1', ok));
  const freshUrl = `http://127.0.0.1:${freshServer.server.address().port}`;

  // Part B: stubborn stale WASM on ALL requests -> activates waiting SW and reloads at most ONCE (no loop).
  const stuckServer = createSwappableStaticSiteServer(siteDir, {
    resolveOverride(pathname) {
      if (pathname.startsWith('/wasm/')) {
        return { rootDir: siteA };
      }
      return null;
    },
  });
  await new Promise((ok) => stuckServer.server.listen(0, '127.0.0.1', ok));
  const stuckUrl = `http://127.0.0.1:${stuckServer.server.address().port}`;

  const contextOpts = testInfo.project.use;
  const ctxA = await browser.newContext(contextOpts);
  const ctxB = await browser.newContext(contextOpts);

  try {
    // Part A check
    const pageA = await ctxA.newPage();
    const errorsA = attachErrorCollectors(pageA);
    await pageA.goto(`${freshUrl}/`, { waitUntil: 'domcontentloaded' });
    await waitForWasmAppBoot(pageA);

    const recovered = await pageA.evaluate(() => ({
      handshake: window.__BRULION_BUILD__,
      bridgeBuildId: window.__BRULION_WASM__?.buildId ?? null,
      status: JSON.parse(window.__BRULION_WASM__.rpc('vault.status', '{}')),
    }));
    expect(recovered.handshake).toEqual({
      frontendBuildId: buildIdB,
      wasmBuildId: buildIdB,
      matched: true,
      status: 'recovered_fresh',
    });
    expect(recovered.bridgeBuildId).toBe(buildIdB);
    expect(recovered.status.open).toBe(true);
    expect(
      freshServer.requests.some((r) => r.pathname === '/wasm/brulion_wasm.js' && r.search.includes('fresh=')),
    ).toBe(true);
    expect(freshServer.requests.filter((r) => r.pathname === '/' && r.isNavigate)).toHaveLength(1);
    errorsA.assertClean();

    // Part B check: must reload at most once and stop with boot-error (no infinite reload loop)
    const pageB = await ctxB.newPage();
    await pageB.goto(`${stuckUrl}/`, { waitUntil: 'domcontentloaded' });
    await expect(pageB.getByTestId('boot-error')).toBeVisible({ timeout: 20_000 });
    await pageB.waitForTimeout(500);

    const docNavigations = stuckServer.requests.filter((r) => r.pathname === '/' && r.isNavigate);
    expect(docNavigations.length).toBe(2);
    const guardVal = await pageB.evaluate(() => sessionStorage.getItem('brulion:wasm-build-reload'));
    expect(guardVal).toBe(buildIdB);
    await expect(pageB.getByTestId('boot-error')).toContainText(/mismatch/i);
  } finally {
    await ctxA.close().catch(() => {});
    await ctxB.close().catch(() => {});
    await new Promise((ok) => freshServer.server.close(ok));
    await new Promise((ok) => stuckServer.server.close(ok));
    rmSync(workDir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------------------------
// Encrypted notes (`.mdenc`) and inline encrypted passages (`%%🔐…🔐%%`) with Polish text and a
// Polish password: what the browser keeps (the IndexedDB snapshot store, localStorage and
// sessionStorage) never holds the plaintext while it is encrypted; a reload leaves the note
// locked; a wrong password changes nothing; the right one shows the exact text; search finds
// nothing in a locked note; permanent decryption brings the text back byte for byte.
// ---------------------------------------------------------------------------------------------

const ENC_PASSWORD = 'Źdźbło trawy';
const ENC_WRONG_PASSWORD = 'Zdzblo trawy';
const ENC_HINT = 'łąka za stodołą';
const ENC_SECRET_WORDS = ['Zażółć', 'gęślą', 'jaźń'];
const ENC_NOTE_TEXT = '- Zażółć gęślą jaźń\n- drugi blok: pchnąć w tę łódź jeża\n';
const ENC_WRONG_PASSWORD_MESSAGE = 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';

/** Calls the real Rust shell (`window.__BRULION_WASM__.rpc`) and returns its parsed answer. */
async function wasmRpc(page, method, params = {}) {
  return page.evaluate(
    async ({ m, p }) => JSON.parse(await window.__BRULION_WASM__.rpc(m, JSON.stringify(p))),
    { m: method, p: params },
  );
}

/**
 * Everything the browser keeps for the app, as text: every value of the snapshot store
 * (base64 file entries decoded as UTF-8, so an attachment or backup is read too), localStorage
 * and sessionStorage.
 */
async function readBrowserStorageText(page) {
  return page.evaluate(
    ({ dbName, storeName }) =>
      new Promise((resolvePromise, rejectPromise) => {
        const decodeBase64 = (data) => {
          try {
            const bin = atob(data);
            const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
            return new TextDecoder('utf-8', { fatal: false }).decode(bytes);
          } catch {
            return '';
          }
        };
        const expandSnapshot = (value) => {
          if (typeof value !== 'string') return JSON.stringify(value ?? null);
          const parts = [value];
          try {
            const parsed = JSON.parse(value);
            const visit = (node) => {
              if (!node || typeof node !== 'object') return;
              if (node.encoding === 'base64' && typeof node.data === 'string') {
                parts.push(decodeBase64(node.data));
              }
              Object.values(node).forEach(visit);
            };
            visit(parsed);
          } catch {
            // Not JSON: the raw text above is what there is.
          }
          return parts.join('\n');
        };
        const storage = (s) =>
          Array.from({ length: s.length }, (_, i) => `${s.key(i)}=${s.getItem(s.key(i))}`).join('\n');
        const req = indexedDB.open(dbName, 1);
        req.onupgradeneeded = () => {
          if (!req.result.objectStoreNames.contains(storeName)) {
            req.result.createObjectStore(storeName);
          }
        };
        req.onerror = () => rejectPromise(req.error);
        req.onsuccess = () => {
          const db = req.result;
          const tx = db.transaction(storeName, 'readonly');
          const all = tx.objectStore(storeName).getAll();
          all.onerror = () => {
            db.close();
            rejectPromise(all.error);
          };
          all.onsuccess = () => {
            db.close();
            resolvePromise(
              [
                ...all.result.map(expandSnapshot),
                storage(window.localStorage),
                storage(window.sessionStorage),
              ].join('\n'),
            );
          };
        };
      }),
    { dbName: SNAPSHOT_DB_NAME, storeName: SNAPSHOT_STORE_NAME },
  );
}

/** One file of the persisted snapshot, as stored (`null` when the snapshot has no such file). */
async function persistedSnapshotFile(page, relPath) {
  const raw = await readPersistedSnapshot(page);
  if (!raw) return null;
  const entry = JSON.parse(raw).files?.[relPath];
  return entry ? JSON.stringify(entry) : null;
}

/** The bytes of a file of the open notebook (`MemFs`), as an array of numbers. */
async function vaultFileBytes(page, relPath) {
  return page.evaluate((p) => {
    const bytes = window.__BRULION_WASM__.readVaultFile(p);
    return bytes ? Array.from(bytes) : null;
  }, relPath);
}

async function openPageFromAllPages(page, isMobile, title) {
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS.find((d) => d.id === 'allPages'));
  const row = page
    .getByTestId('all-pages-view')
    .getByRole('button', { name: new RegExp(`^\\s*${escapeRegExp(title)}\\b`) })
    .first();
  await expect(row).toBeVisible();
  await row.click();
  const pageView = page.getByTestId('page-view');
  await expect(pageView).toBeVisible();
  await expect(pageView.getByRole('textbox', { name: 'Tytuł strony' })).toHaveValue(title);
  return pageView;
}

async function openPageEncryptModal(page, isMobile) {
  const pageView = page.getByTestId('page-view');
  if (isMobile) {
    await pageView.getByTestId('page-mobile-actions-btn').click();
    await page.getByTestId('page-mobile-menu').getByTestId('page-encrypt-btn').click();
  } else {
    await pageView.getByTestId('page-desktop-more-btn').click();
    await page.getByTestId('page-desktop-more-menu').getByTestId('page-encrypt-btn').click();
  }
  const modal = page.getByTestId('note-encryption-modal');
  await expect(modal).toBeVisible();
  return modal;
}

/** No word of `words` appears anywhere in the browser's storage (polled: saves are debounced). */
async function expectStorageFreeOf(page, words, mustContain = []) {
  await expect
    .poll(async () => {
      const text = await readBrowserStorageText(page);
      return {
        leaked: words.filter((w) => text.includes(w) || text.includes(w.normalize('NFD'))),
        missing: mustContain.filter((w) => !text.includes(w)),
      };
    })
    .toEqual({ leaked: [], missing: [] });
}

async function searchHitsFor(page, query) {
  const res = await wasmRpc(page, 'search.query', { query, limit: 50 });
  return res.results.filter((r) => r.kind !== 'attachment').map((r) => r.pageId);
}

test('encrypted note: Polish text under a Polish password never reaches browser storage, stays locked across reload, refuses a wrong password, and decrypts permanently byte for byte', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const created = await wasmRpc(page, 'page.create', { title: 'Sejf' });
  await wasmRpc(page, 'page.write', { pageId: created.id, content: ENC_NOTE_TEXT });
  expect(created.id).toBe('Sejf.md');
  // A control: the scanner sees the plaintext while the note is plain, and search finds it.
  await expect
    .poll(async () => {
      const text = await readBrowserStorageText(page);
      return ENC_SECRET_WORDS.every((w) => text.includes(w));
    })
    .toBe(true);
  await expect.poll(() => searchHitsFor(page, 'gęślą')).toContain('Sejf.md');

  // Encrypt the whole note from the page's menu, with a hint.
  const pageView = await openPageFromAllPages(page, isMobile, 'Sejf');
  await expect(pageView).toContainText('Zażółć gęślą jaźń');
  const modal = await openPageEncryptModal(page, isMobile);
  await modal.getByTestId('enc-modal-password-input').fill(ENC_PASSWORD);
  await modal.getByTestId('enc-modal-confirm-input').fill(ENC_PASSWORD);
  await modal.getByTestId('enc-modal-hint-input').fill(ENC_HINT);
  await modal.getByTestId('enc-modal-submit-btn').click();
  await expect(modal).toHaveCount(0);
  await expect(pageView.getByTestId('encrypted-note-unlocked-banner')).toBeVisible();

  // The notebook now holds `Sejf.mdenc` only, and nothing the browser keeps holds the text.
  const files = await page.evaluate(() => window.__BRULION_WASM__.listVaultFiles());
  const paths = (typeof files === 'string' ? JSON.parse(files) : files).map((f) => f.path ?? f);
  expect(paths).toContain('Sejf.mdenc');
  expect(paths).not.toContain('Sejf.md');
  await expect.poll(() => persistedSnapshotFile(page, 'Sejf.mdenc')).not.toBeNull();
  await expectStorageFreeOf(page, ENC_SECRET_WORDS, [ENC_HINT]);
  const encrypted = await vaultFileBytes(page, 'Sejf.mdenc');
  const encryptedText = Buffer.from(encrypted).toString('utf8');
  for (const word of ENC_SECRET_WORDS) expect(encryptedText).not.toContain(word);

  // Lock: the text leaves the screen at once, and search finds nothing in the note.
  await pageView.getByTestId('page-lock-note-btn').click();
  await expect(pageView.getByTestId('encrypted-note-lock-card')).toBeVisible();
  await expect(pageView).not.toContainText('Zażółć');
  expect(await searchHitsFor(page, 'gęślą')).toEqual([]);
  expect(await searchHitsFor(page, 'Zażółć gęślą jaźń')).toEqual([]);

  // Reload: the note opens locked, behind its card with the hint.
  const storedBeforeReload = await persistedSnapshotFile(page, 'Sejf.mdenc');
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  expect(await searchHitsFor(page, 'gęślą')).toEqual([]);
  const reopened = await openPageFromAllPages(page, isMobile, 'Sejf');
  const lockCard = reopened.getByTestId('encrypted-note-lock-card');
  await expect(lockCard).toBeVisible();
  await expect(reopened.getByTestId('encrypted-note-hint')).toHaveText(`Podpowiedź: ${ENC_HINT}`);
  await expect(reopened).not.toContainText('Zażółć');
  await expect(reopened.getByTestId('encrypted-note-unlocked-banner')).toHaveCount(0);

  // A wrong password (the right one without its Polish letters) is refused; nothing is written.
  await lockCard.getByTestId('encrypted-note-unlock-input').fill(ENC_WRONG_PASSWORD);
  await lockCard.getByTestId('encrypted-note-unlock-btn').click();
  await expect(lockCard.getByTestId('encrypted-note-unlock-error')).toHaveText(ENC_WRONG_PASSWORD_MESSAGE);
  await expect(reopened).not.toContainText('Zażółć');
  expect(await vaultFileBytes(page, 'Sejf.mdenc')).toEqual(encrypted);
  expect(await persistedSnapshotFile(page, 'Sejf.mdenc')).toBe(storedBeforeReload);

  // The right password shows the exact text.
  await lockCard.getByTestId('encrypted-note-unlock-input').fill(ENC_PASSWORD);
  await lockCard.getByTestId('encrypted-note-unlock-btn').click();
  await expect(reopened.getByTestId('encrypted-note-unlocked-banner')).toBeVisible();
  await expect(reopened.getByText('Zażółć gęślą jaźń', { exact: true }).first()).toBeVisible();
  const unlocked = await wasmRpc(page, 'page.read', { pageId: 'Sejf.mdenc' });
  expect(unlocked.content).toBe(ENC_NOTE_TEXT);
  // Unlocking writes nothing: storage still holds no plaintext, the file is the same.
  expect(await vaultFileBytes(page, 'Sejf.mdenc')).toEqual(encrypted);
  await expectStorageFreeOf(page, ENC_SECRET_WORDS);

  // Permanent decryption: `Sejf.md` comes back with the original text, byte for byte.
  await reopened.getByTestId('page-decrypt-note-btn').click();
  const decryptModal = page.getByTestId('note-encryption-modal');
  await expect(decryptModal).toBeVisible();
  await decryptModal.getByTestId('enc-modal-password-input').fill(ENC_WRONG_PASSWORD);
  await decryptModal.getByTestId('enc-modal-submit-btn').click();
  await expect(decryptModal.getByTestId('enc-modal-error')).toHaveText(ENC_WRONG_PASSWORD_MESSAGE);
  expect(await vaultFileBytes(page, 'Sejf.mdenc')).toEqual(encrypted);
  await decryptModal.getByTestId('enc-modal-password-input').fill(ENC_PASSWORD);
  await decryptModal.getByTestId('enc-modal-submit-btn').click();
  await expect(decryptModal).toHaveCount(0);
  await expect(reopened.getByTestId('encrypted-note-unlocked-banner')).toHaveCount(0);
  expect(await vaultFileBytes(page, 'Sejf.mdenc')).toBeNull();
  expect(Buffer.from(await vaultFileBytes(page, 'Sejf.md')).toString('utf8')).toBe(ENC_NOTE_TEXT);
  await expect
    .poll(async () => {
      const raw = await readPersistedSnapshot(page);
      const snapshotFiles = raw ? JSON.parse(raw).files : {};
      return {
        plain: snapshotFiles['Sejf.md']?.data ?? null,
        encrypted: 'Sejf.mdenc' in snapshotFiles,
      };
    })
    .toEqual({ plain: ENC_NOTE_TEXT, encrypted: false });
  await expect.poll(() => searchHitsFor(page, 'gęślą')).toContain('Sejf.md');

  await assertNoObjectObjectText(page);
  errors.assertClean();
});

test('encrypted inline passage: hidden in the note and in browser storage, refuses a wrong password, reveals and then decrypts in place', async ({
  page,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);
  const SECRET = 'Kod do furtki: źrebię żółwia 4711';
  const SECRET_WORDS = ['źrebię', 'żółwia'];
  const NOTE = '- Notatka jawna: łąka\n';

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const created = await wasmRpc(page, 'page.create', { title: 'Furtka' });
  await wasmRpc(page, 'page.write', { pageId: created.id, content: NOTE });

  const pageView = await openPageFromAllPages(page, isMobile, 'Furtka');
  const modal = await openPageEncryptModal(page, isMobile);
  await modal.getByRole('tab', { name: /Fragment tekstu/ }).click();
  await modal.getByTestId('enc-inline-text-input').fill(SECRET);
  await modal.getByTestId('enc-modal-password-input').fill(ENC_PASSWORD);
  await modal.getByTestId('enc-modal-confirm-input').fill(ENC_PASSWORD);
  await modal.getByTestId('enc-modal-hint-input').fill(ENC_HINT);
  await modal.getByTestId('enc-modal-submit-btn').click();
  await expect(modal).toHaveCount(0);

  // The note keeps its plain text and gains a fragment; the secret is nowhere in storage.
  const card = pageView.getByTestId('inline-span-card-0');
  await expect(card).toBeVisible();
  const fileText = async () => Buffer.from(await vaultFileBytes(page, 'Furtka.md')).toString('utf8');
  const stored = await fileText();
  expect(stored.startsWith(NOTE)).toBe(true);
  expect(stored).toContain('%%🔐');
  for (const word of SECRET_WORDS) expect(stored).not.toContain(word);
  await expectStorageFreeOf(page, SECRET_WORDS, ['Notatka jawna: łąka']);

  // Reload: the passage is locked again and search does not find it.
  await page.reload({ waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  expect(await searchHitsFor(page, 'źrebię')).toEqual([]);
  const reopened = await openPageFromAllPages(page, isMobile, 'Furtka');
  const lockedCard = reopened.getByTestId('inline-span-card-0');
  await expect(lockedCard).toBeVisible();
  await expect(reopened).not.toContainText('źrebię');

  // A wrong password: an error, and the note is byte-identical.
  const before = await vaultFileBytes(page, 'Furtka.md');
  await lockedCard.getByTestId('inline-span-password-0').fill(ENC_WRONG_PASSWORD);
  await lockedCard.getByTestId('inline-span-reveal-0').click();
  await expect(lockedCard.getByTestId('inline-span-error-0')).toHaveText(ENC_WRONG_PASSWORD_MESSAGE);
  await lockedCard.getByTestId('inline-span-password-0').fill(ENC_WRONG_PASSWORD);
  await lockedCard.getByTestId('inline-span-permanent-0').click();
  await expect(lockedCard.getByTestId('inline-span-error-0')).toHaveText(ENC_WRONG_PASSWORD_MESSAGE);
  expect(await vaultFileBytes(page, 'Furtka.md')).toEqual(before);
  await expect(reopened).not.toContainText('źrebię');

  // The right password reveals the exact text, still without writing it anywhere.
  await lockedCard.getByTestId('inline-span-password-0').fill(ENC_PASSWORD);
  await lockedCard.getByTestId('inline-span-reveal-0').click();
  await expect(lockedCard.getByTestId('inline-span-revealed-0')).toHaveText(SECRET);
  expect(await vaultFileBytes(page, 'Furtka.md')).toEqual(before);
  await expectStorageFreeOf(page, SECRET_WORDS);

  // Decrypt in place: the passage becomes plain text in the note (and in storage) again.
  await lockedCard.getByTestId('inline-span-permanent-0').click();
  await expect(reopened.getByTestId('inline-encrypted-spans-panel')).toHaveCount(0);
  const after = await fileText();
  expect(after).toContain(SECRET);
  expect(after).not.toContain('🔐');
  expect(after.startsWith(NOTE)).toBe(true);
  await expect
    .poll(async () => (await persistedSnapshotFile(page, 'Furtka.md')) ?? '')
    .toContain('źrebię żółwia 4711');
  await expect.poll(() => searchHitsFor(page, 'źrebię')).toContain('Furtka.md');

  await assertNoObjectObjectText(page);
  errors.assertClean();
});

// ---- Import / export round trip (tests/data/import-export-polish) ------------------------------
//
// A small Obsidian vault with Polish folder and file names, CRLF line endings, YAML front matter,
// a [[wiki-link]] to a note one folder deeper, an embedded picture `![[zdjęcie ż.png]]` and an
// inline `<script>` payload goes in through Settings → Import as the ZIP a user would pick (the
// browser's file chooser takes `.md` and `.zip` for this importer, so a folder with a picture
// arrives zipped); the page then comes back out through the page's Export dialog (`io.exportPage`)
// as Markdown, byte for byte, and as one HTML file with the payload escaped.

const IMPORT_FIXTURES = resolve(here, '../data/import-export-polish');
const IMPORT_TARGET = 'Import żółwia';
const ZOLW_SOURCE = 'Notatki/Żółw — łąka.md';
const CEL_SOURCE = 'Notatki/Głęboko/Cel — ćma.md';
const PICTURE_SOURCE = 'Załączniki/zdjęcie ż.png';
const XSS_PAYLOAD = '<script>alert("xss-żółć")</script>';

const CRC32_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc = CRC32_TABLE[(crc ^ byte) & 0xff] ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** A ZIP (stored, UTF-8 names) of `entries` (`{ path, data }`), as an archiver would write it. */
function makeZip(entries) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const { path, data } of entries) {
    const name = Buffer.from(path, 'utf8');
    const crc = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4); // version needed
    local.writeUInt16LE(0x0800, 6); // UTF-8 names
    local.writeUInt16LE(0, 8); // stored
    local.writeUInt32LE(0, 10); // time, date
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(name.length, 26);
    local.writeUInt16LE(0, 28);
    locals.push(local, name, data);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(0, 10);
    central.writeUInt32LE(0, 12);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(data.length, 20);
    central.writeUInt32LE(data.length, 24);
    central.writeUInt16LE(name.length, 28);
    central.writeUInt32LE(offset, 42);
    centrals.push(central, name);
    offset += local.length + name.length + data.length;
  }
  const directory = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, directory, end]);
}

/** Every file under `dir` as `{ path, data }`, paths with `/`, sorted. */
function fixtureFiles(dir, prefix = '') {
  const out = [];
  for (const name of readdirSync(join(dir, prefix)).sort()) {
    const rel = prefix ? `${prefix}/${name}` : name;
    if (statSync(join(dir, rel)).isDirectory()) {
      out.push(...fixtureFiles(dir, rel));
    } else {
      out.push({ path: rel, data: readFileSync(join(dir, rel)) });
    }
  }
  return out;
}

/** The fixture's bytes, checked to be what the test is about (a checkout that turned CRLF into LF
 * would make the round trip prove nothing). */
function importFixtureSource() {
  const vaultDir = join(IMPORT_FIXTURES, 'vault');
  const zolw = readFileSync(join(vaultDir, ...ZOLW_SOURCE.split('/')));
  const text = zolw.toString('utf8');
  expect(text.startsWith('---\r\n'), 'the fixture note starts with YAML front matter (CRLF)').toBe(true);
  expect(text.replace(/\r\n/g, ''), 'every line break of the fixture note is CRLF').not.toContain('\n');
  expect(text).toContain(XSS_PAYLOAD);
  expect(text).toContain('ąćęłńóśźż');
  return { vaultDir, zolw, files: fixtureFiles(vaultDir) };
}

async function openImportSection(page, isMobile) {
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, isMobile, settingsDest);
  const settingsView = page.getByTestId('settings-view');
  const ioNavBtn = settingsView.getByTestId('settings-nav-io');
  await scrollCenter(ioNavBtn);
  await ioNavBtn.click();
  const card = settingsView.getByTestId('io-import-card');
  await expect(card).toBeVisible();
  await expect
    .poll(async () => card.getByTestId('io-importer-select').locator('option').count())
    .toBeGreaterThan(0);
  return card;
}

async function openExportDialog(page, isMobile) {
  const pageView = page.getByTestId('page-view');
  if (isMobile) {
    await pageView.getByTestId('page-mobile-actions-btn').click();
    await expect(page.getByTestId('page-mobile-menu')).toBeVisible();
  } else {
    await pageView.getByTestId('page-desktop-more-btn').click();
    await expect(page.getByTestId('page-desktop-more-menu')).toBeVisible();
  }
  await page.getByTestId('page-menu-export-btn').click();
  const dialog = page.getByTestId('content-export-dialog');
  await expect(dialog).toBeVisible();
  return dialog;
}

/** Runs the dialog's export in `format` and gives the downloaded file. */
async function exportAndDownload(page, dialog, format) {
  await dialog.getByTestId(`content-export-format-${format}`).click();
  await expect(dialog.getByTestId(`content-export-format-${format}`)).toHaveAttribute('aria-checked', 'true');
  const downloading = page.waitForEvent('download');
  await dialog.getByTestId('content-export-run-btn').click();
  const download = await downloading;
  await expect(dialog.getByTestId('content-export-result')).toContainText(download.suggestedFilename());
  const file = await download.path();
  return { name: download.suggestedFilename(), bytes: readFileSync(file) };
}

test('import/export round trip: a Polish Obsidian vault (CRLF, front matter, links, picture) imported from a ZIP, exported byte for byte as Markdown and escaped as HTML', async ({
  page,
  browser,
}, testInfo) => {
  const isMobile = testInfo.project.name === 'mobile';
  // (Page errors, console errors and any 404 fail it, as everywhere: the picture is drawn from the
  // notebook's own bytes, never asked of the web server.)
  const pageErrors = [];
  const consoleErrors = [];
  const notFound = [];
  page.on('pageerror', (err) => pageErrors.push(err?.stack || String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('response', (res) => {
    if (res.status() === 404) notFound.push(decodeURIComponent(new URL(res.url()).pathname));
  });
  const dialogs = [];
  page.on('dialog', (d) => {
    dialogs.push(d.message());
    void d.dismiss();
  });
  const { zolw, files } = importFixtureSource();
  const zip = makeZip(files);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  // Settings → Import: the Obsidian importer, a Polish target folder, the ZIP from the chooser.
  const card = await openImportSection(page, isMobile);
  await card.getByTestId('io-importer-select').selectOption('obsidian');
  await card.getByTestId('io-import-target-input').fill(IMPORT_TARGET);
  await card.getByTestId('io-import-file-input').setInputFiles({
    name: 'Skarbiec żółwia.zip',
    mimeType: 'application/zip',
    buffer: zip,
  });
  await expect(card.getByTestId('io-import-file-list')).toContainText('Skarbiec żółwia.zip');
  await card.getByTestId('io-import-run-btn').click();

  // Two pages and one picture, said in the card and in a success toast; no error.
  await expect(card.getByTestId('io-import-result')).toContainText('Zaimportowano: 2 strony i 1 załącznik');
  await expect(page.locator('.b-toast--success', { hasText: 'Import zakończony: 2 strony, 1 załącznik' })).toBeVisible();
  await expect(card.getByTestId('io-import-error')).toHaveCount(0);
  await expect(page.locator('.b-toast--danger')).toHaveCount(0);

  // The notes keep their Polish names and folders, and the note's bytes are the source's: CRLF,
  // front matter, letters, the links and the payload untouched.
  const zolwId = `${IMPORT_TARGET}/${ZOLW_SOURCE}`;
  const celId = `${IMPORT_TARGET}/${CEL_SOURCE}`;
  expect(Buffer.from(await vaultFileBytes(page, zolwId) ?? []).equals(zolw), 'the imported note is the source byte for byte').toBe(true);
  const target = await wasmRpc(page, 'page.read', { pageId: celId });
  expect(target.content).toContain('Ćma siadła na źdźble trawy nad łąką');
  const attachments = await wasmRpc(page, 'attachments.list', {});
  const picture = attachments.items.find((item) => JSON.stringify(item).includes('zdjęcie ż.png'));
  expect(picture, `the picture is an attachment: ${JSON.stringify(attachments.items)}`).toBeTruthy();
  const pictureSource = files.find((f) => f.path === PICTURE_SOURCE).data;
  expect(Buffer.from(await vaultFileBytes(page, picture.path) ?? []).equals(pictureSource), 'the picture is the source byte for byte').toBe(true);

  // The picture's bare name in the note resolves to the attachment: the index lists the note
  // as the one that embeds it.
  expect(picture.referencedBy.map((ref) => ref.pageId)).toEqual([zolwId]);

  // In the app: the note opens, the picture is an image embed of that attachment (its pixels are
  // the next test's), its link resolves to the note one folder deeper, and the payload is text —
  // nothing ran.
  const pageView = await openPageFromAllPages(page, isMobile, 'Żółw — łąka');
  await expect(pageView).toContainText('Zażółć gęślą jaźń: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ');
  await expect(pageView).toContainText(XSS_PAYLOAD);
  await expect(pageView.getByTestId('ofm-embed-image')).toHaveCount(1);
  await expect(pageView.getByTestId('ofm-embed-image-placeholder')).toHaveCount(0);

  const link = pageView.getByText('Cel — ćma', { exact: true }).first();
  await expect(link).toBeVisible();
  await link.click();
  await expect(pageView).toContainText('Ćma siadła na źdźble trawy nad łąką');
  // The target lists the note that links to it.
  const backlinks = pageView.getByTestId('in-doc-backlinks');
  await expect(backlinks).toContainText('(1)');
  await backlinks.locator('.in-doc-backlinks__toggle').click();
  await expect(backlinks).toContainText('Żółw — łąka');

  // Export → Markdown: the very bytes that were imported.
  await openPageFromAllPages(page, isMobile, 'Żółw — łąka');
  let dialog = await openExportDialog(page, isMobile);
  const markdown = await exportAndDownload(page, dialog, 'markdown');
  expect(markdown.name).toBe('Żółw — łąka.md');
  expect(markdown.bytes.equals(zolw), 'the Markdown export is the source byte for byte').toBe(true);
  await dialog.getByTestId('content-export-cancel-btn').click();
  await expect(dialog).toHaveCount(0);

  // Export → HTML: the text is there, the payload only as escaped text.
  dialog = await openExportDialog(page, isMobile);
  const html = await exportAndDownload(page, dialog, 'html-single');
  expect(html.name).toMatch(/\.html$/);
  const htmlText = html.bytes.toString('utf8');
  expect(htmlText).toContain('Zażółć gęślą jaźń: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ');
  expect(htmlText).not.toContain(XSS_PAYLOAD);
  expect(htmlText).not.toMatch(/<script[^>]*>\s*alert\(/);
  expect(htmlText).toContain('&lt;script&gt;');
  await dialog.getByTestId('content-export-cancel-btn').click();

  // Opened in a browser, the exported page shows the payload as text and runs nothing.
  const viewer = await browser.newPage();
  const viewerDialogs = [];
  viewer.on('dialog', (d) => {
    viewerDialogs.push(d.message());
    void d.dismiss();
  });
  await viewer.setContent(htmlText, { waitUntil: 'load' });
  await expect(viewer.locator('body')).toContainText(XSS_PAYLOAD);
  await expect(viewer.locator('body')).toContainText('Zażółć gęślą jaźń');
  expect(viewerDialogs).toEqual([]);
  await viewer.close();

  expect(dialogs, 'nothing in the note ran as script').toEqual([]);
  await assertNoObjectObjectText(page);
  expect(pageErrors).toEqual([]);
  expect(notFound, 'nothing the app asked for is missing').toEqual([]);
  expect(consoleErrors).toEqual([]);
});

test('import of malformed files: an empty note and a Windows-1250 note are taken without a crash, a broken ZIP is a warning', async ({
  page,
}, testInfo) => {
  // What the app does with them (brulion_io): a note's bytes that are no UTF-8 are read as
  // Windows-1250 (or -1252) — `brulion_text::decode_text`, never U+FFFD —, an empty note is an
  // empty page, and an archive that cannot be read is skipped with a warning in the result.
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);
  const malformed = join(IMPORT_FIXTURES, 'malformed');
  const empty = readFileSync(join(malformed, 'pusty.md'));
  const cp1250 = readFileSync(join(malformed, 'stary-cp1250.md'));
  expect(empty.length).toBe(0);
  expect(() => new TextDecoder('utf-8', { fatal: true }).decode(cp1250), 'the fixture is no UTF-8').toThrow();

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const card = await openImportSection(page, isMobile);
  await card.getByTestId('io-importer-select').selectOption('markdown');
  await card.getByTestId('io-import-target-input').fill('Uszkodzone');
  await card.getByTestId('io-import-file-input').setInputFiles([
    { name: 'pusty.md', mimeType: 'text/markdown', buffer: empty },
    { name: 'stary-cp1250.md', mimeType: 'text/markdown', buffer: cp1250 },
  ]);
  await expect(card.getByTestId('io-import-file-list')).toContainText('stary-cp1250.md');
  await card.getByTestId('io-import-run-btn').click();
  await expect(card.getByTestId('io-import-result')).toContainText('Zaimportowano: 2 strony i 0 załączników');
  await expect(page.locator('.b-toast--success', { hasText: 'Import zakończony: 2 strony, 0 załączników' })).toBeVisible();
  await expect(page.locator('.b-toast--danger')).toHaveCount(0);
  // The empty note is an empty page; the Windows-1250 bytes are the Polish letters they are.
  expect(await vaultFileBytes(page, 'Uszkodzone/pusty.md')).toEqual([]);
  const old = await wasmRpc(page, 'page.read', { pageId: 'Uszkodzone/stary-cp1250.md' });
  expect(old.content).toContain('Zażółć gęślą jaźń z Windows-1250');
  expect(old.content).not.toContain('�');

  // A ZIP that is no archive, alone: no page comes of it and the result says why.
  await card.getByTestId('io-import-file-remove-0').click();
  await card.getByTestId('io-import-file-remove-0').click();
  await expect(card.getByTestId('io-import-file-list')).toHaveCount(0);
  await card.getByTestId('io-importer-select').selectOption('obsidian');
  await card.getByTestId('io-import-file-input').setInputFiles({
    name: 'uszkodzony żółw.zip',
    mimeType: 'application/zip',
    buffer: Buffer.from('PK\u0003\u0004 to nie jest archiwum — żółć', 'utf8'),
  });
  await expect(card.getByTestId('io-import-file-list')).toContainText('uszkodzony żółw.zip');
  await card.getByTestId('io-import-run-btn').click();
  // (The file itself is kept as an attachment, with the warning.)
  await expect(card.getByTestId('io-import-result')).toContainText('Zaimportowano: 0 stron i 1 załącznik');
  await expect(card.getByTestId('io-import-warnings')).toContainText('The file is not a valid ZIP archive.');
  await expect(page.locator('.b-toast--danger')).toHaveCount(0);

  // Still answering: a page of the first import opens with its letters.
  await openPageFromAllPages(page, isMobile, 'stary-cp1250');
  await expect(page.getByTestId('page-view')).toContainText('Zażółć gęślą jaźń z Windows-1250');
  await assertNoObjectObjectText(page);
  errors.assertClean();
});

test('import: a picture of an imported vault is drawn in the browser edition', async ({ page }, testInfo) => {
  // The notebook lives in the WASM shell's memory, not on the web server: its pictures are drawn
  // from `blob:` URLs the transport makes of the files' bytes (web/src/rpc/wasmVaultAssets.ts) —
  // the listed ones as their `previewUrl`, one just saved by its path —, never from `/<vault path>`
  // on the site (a 404). The import reads the list of attachments anew, so the imported note's bare
  // `![[zdjęcie ż.png]]` is placed right away.
  const isMobile = testInfo.project.name === 'mobile';
  const errors = attachErrorCollectors(page);
  const notFound = [];
  page.on('response', (res) => {
    if (res.status() === 404) notFound.push(decodeURIComponent(res.url()));
  });
  page.on('requestfailed', (req) => notFound.push(`${req.failure()?.errorText}: ${decodeURIComponent(req.url())}`));
  const { files } = importFixtureSource();
  const pictureSource = files.find((f) => f.path === PICTURE_SOURCE).data;

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const card = await openImportSection(page, isMobile);
  await card.getByTestId('io-importer-select').selectOption('obsidian');
  await card.getByTestId('io-import-target-input').fill(IMPORT_TARGET);
  await card.getByTestId('io-import-file-input').setInputFiles({
    name: 'Skarbiec żółwia.zip',
    mimeType: 'application/zip',
    buffer: makeZip(files),
  });
  await card.getByTestId('io-import-run-btn').click();
  await expect(card.getByTestId('io-import-result')).toContainText('Zaimportowano: 2 strony i 1 załącznik');

  /** The `<img>`'s drawn size once it has loaded (`error` when it could not be). */
  const drawnSize = (image) =>
    image.evaluate((img) =>
      img.complete ? (img.naturalWidth ? `${img.naturalWidth}x${img.naturalHeight}` : 'error') : 'loading',
    );

  // The imported note: its bare `![[zdjęcie ż.png]]` drawn with its real pixels, from a blob: URL.
  let pageView = await openPageFromAllPages(page, isMobile, 'Żółw — łąka');
  const image = pageView.getByTestId('ofm-embed-image').locator('img');
  await expect(image).toHaveCount(1, { timeout: 5_000 });
  await scrollCenter(image);
  await expect.poll(() => drawnSize(image), { timeout: 5_000 }).toBe('4x3');
  expect(await image.getAttribute('src')).toMatch(/^blob:/);
  await expect(pageView.getByText('Nie udało się wczytać obrazu')).toHaveCount(0);

  // A picture saved into another note (as a paste does: `page.saveAttachment` writes the file and
  // appends `![[<its path>]]`), drawn although no list of attachments has named it yet.
  const pasted = await wasmRpc(page, 'page.saveAttachment', {
    base64Data: pictureSource.toString('base64'),
    filename: 'Wklejony obraz — łódź.png',
    pageId: `${IMPORT_TARGET}/${CEL_SOURCE}`,
  });
  expect(pasted.embedMarkdown).toBe(`![[${pasted.path}]]`);
  pageView = await openPageFromAllPages(page, isMobile, 'Cel — ćma');
  await expect(pageView).toContainText('Ćma siadła na źdźble trawy nad łąką');
  const pastedImage = pageView.getByTestId('ofm-embed-image').locator('img');
  await expect(pastedImage).toHaveCount(1, { timeout: 5_000 });
  await scrollCenter(pastedImage);
  await expect.poll(() => drawnSize(pastedImage), { timeout: 5_000 }).toBe('4x3');
  expect(await pastedImage.getAttribute('src')).toMatch(/^blob:/);

  // The Attachments view: each picture's card drawn from its `previewUrl`.
  await navigateViaChrome(page, isMobile, CORE_DESTINATIONS.find((d) => d.id === 'attachments'));
  const collection = page.getByTestId('attachments-collection');
  await expect(collection).toBeVisible();
  for (const name of ['zdjęcie ż.png', pasted.path.split('/').pop()]) {
    const cardImage = collection.locator(`img[alt="${name}"]`);
    await expect(cardImage, `the card of ${name}`).toHaveCount(1);
    await scrollCenter(cardImage);
    await expect.poll(() => drawnSize(cardImage), { timeout: 5_000 }).toBe('4x3');
    expect(await cardImage.getAttribute('src')).toMatch(/^blob:/);
  }

  expect(notFound, 'nothing the app asked for is missing').toEqual([]);
  await assertNoObjectObjectText(page);
  errors.assertClean();
});

test('rich-text paste: HTML from the clipboard becomes Markdown blocks, a javascript: link keeps only its label, Ctrl+Shift+V pastes plain text', async ({
  page,
  context,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the clipboard is driven with a hardware keyboard');
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const created = await wasmRpc(page, 'page.create', { title: 'Wklejanie' });
  await wasmRpc(page, 'page.write', { pageId: created.id, content: '- Początek\n' });
  const source = async () => (await wasmRpc(page, 'page.read', { pageId: created.id })).content;
  const writeClipboard = (html, text) =>
    page.evaluate(
      async ({ h, t }) => {
        await navigator.clipboard.write([
          new ClipboardItem({
            'text/html': new Blob([h], { type: 'text/html' }),
            'text/plain': new Blob([t], { type: 'text/plain' }),
          }),
        ]);
      },
      { h: html, t: text },
    );

  const pageView = await openPageFromAllPages(page, false, 'Wklejanie');
  await pageView.getByText('Początek').first().click();
  const editor = pageView.locator('textarea.block-input').first();
  await expect(editor).toBeVisible();
  await editor.press('End');
  await editor.press('Enter');

  // A real, trusted paste of a web list with a link: two blocks, no "- - ".
  await writeClipboard(
    '<ul><li><a href="https://example.pl/zolw">Zażółć</a></li><li>gęślą <b>jaźń</b></li></ul>',
    'Zażółć\ngęślą jaźń',
  );
  await page.keyboard.press('Control+v');
  await expect
    .poll(source)
    .toBe('- Początek\n- [Zażółć](https://example.pl/zolw)\n- gęślą **jaźń**\n');

  // A paste event with a javascript: link (what a hostile page could put on the clipboard): the
  // label stays, the address does not.
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.setData('text/html', ' <a href="javascript:alert(1)">kliknij</a> <b>tu</b>');
    data.setData('text/plain', ' kliknij tu');
    document.activeElement.dispatchEvent(
      new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }),
    );
  });
  const active = pageView.locator('textarea.block-input').first();
  await expect(active).toHaveValue('gęślą **jaźń** kliknij **tu**');
  await page.keyboard.press('Escape');
  await expect.poll(source).toContain('- gęślą **jaźń** kliknij **tu**\n');
  expect(await source()).not.toContain('javascript');

  // Ctrl+Shift+V: plain text, never converted.
  await pageView.getByText('Początek').first().click();
  await expect(editor).toBeVisible();
  await editor.press('End');
  await writeClipboard(' <b>gruby</b> <i>pochyły</i>', ' gruby pochyły');
  await page.keyboard.press('Control+Shift+v');
  await expect(pageView.locator('textarea.block-input').first()).toHaveValue(
    'Początek gruby pochyły',
  );
  await page.keyboard.press('Escape');
  await expect.poll(source).toContain('- Początek gruby pochyły\n');
  expect(await source()).not.toContain('**gruby**');

  errors.assertClean();
});

test('a list that opens under a resting pointer keeps its first row selected for Enter', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'a phone has no resting pointer');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const rows = page.locator('.palette-list [role="option"]');
  const underPointer = page.locator('.palette-row:hover');
  for (const shortcut of ['Control+k', 'Control+o']) {
    // Find where the third row is drawn, close the list and let the pointer rest there.
    await page.keyboard.press(shortcut);
    const box = await rows.nth(2).boundingBox();
    await page.keyboard.press('Escape');
    await expect(rows).toHaveCount(0);
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);

    await page.keyboard.press(shortcut);
    // The browser has told the row under the pointer about it, and the first one stays selected.
    await expect(underPointer).toHaveCount(1);
    await expect(rows.first()).toHaveAttribute('aria-selected', 'true');

    await page.mouse.move(box.x + box.width / 2 + 12, box.y + box.height / 2, { steps: 4 });
    await expect(rows.nth(2)).toHaveAttribute('aria-selected', 'true');
    await page.keyboard.press('Escape');
    await expect(rows).toHaveCount(0);
  }
  errors.assertClean();
});

test("the event log's search keeps its field when the phone's keyboard makes the window low", async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'mobile', 'only a phone has an on-screen keyboard');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  await page.keyboard.press('Control+k');
  const palette = page.locator('input.palette-input');
  await palette.fill('Otwórz dziennik zdarzeń');
  await palette.press('Enter');
  const search = page.getByTestId('logs-modal').locator('.logs-filters__search input');
  await search.tap();
  await expect(search).toBeFocused();

  // `interactive-widget=resizes-content`: the keyboard takes its height from the page.
  const { width } = page.viewportSize();
  await page.setViewportSize({ width, height: 500 });
  await expect(page.getByTestId('logs-filters-toggle')).toBeVisible();
  await expect(search).toBeVisible();
  await expect(search).toBeFocused();
  await page.keyboard.type('zolw');
  await expect(search).toHaveValue('zolw');
  errors.assertClean();
});

// A phone has no way to put a page on the inspector's stack (a Shift+click follows the link there),
// but a window that gets narrow — a foldable closed, a desktop window made small — brings its stack.
test("a window made narrow keeps the inspector's stack, and a finger can use every button on it", async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the pages are stacked in a wide window');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  for (const [title, content] of [
    ['Żaby', '---\ntags: [a, staw]\n---\n- Pierwsza żaba\n'],
    ['Gady', '- Sąsiedzi: [[Żaby]]\n'],
  ]) {
    const created = await wasmRpc(page, 'page.create', { title });
    await wasmRpc(page, 'page.write', { pageId: created.id, content });
  }
  await openPageFromAllPages(page, false, 'Gady');
  await page
    .getByTestId('page-view')
    .getByRole('button', { name: 'Żaby', exact: true })
    .click({ modifiers: ['Shift'] });
  const stack = page.getByTestId('inspector-stack-panel');
  await expect(stack).toContainText('Pierwsza żaba');

  await page.setViewportSize({ width: 412, height: 915 });
  await expect(stack).toHaveCount(0);
  await page.getByTestId('mobile-inspector-btn').click();
  await expect(stack).toContainText('Pierwsza żaba');

  // A button is 44 px large, or the whole 44 px square around its middle is its own.
  const missed = () =>
    stack.evaluate((panel) =>
      Array.from(panel.querySelectorAll('button'))
        .filter((button) => {
          button.scrollIntoView({ block: 'nearest' });
          const box = button.getBoundingClientRect();
          if (box.width >= 44 && box.height >= 44) return false;
          const x = box.left + box.width / 2;
          const y = box.top + box.height / 2;
          return [
            [x - 21, y - 21],
            [x + 21, y - 21],
            [x - 21, y + 21],
            [x + 21, y + 21],
          ].some(([left, top]) => !button.contains(document.elementFromPoint(left, top)));
        })
        .map((button) => button.getAttribute('aria-label') ?? button.textContent),
    );
  // (The drawer slides in: polled until it stands.)
  await expect.poll(missed).toEqual([]);

  await page.getByTestId('inspector-stack-clear').click();
  await expect(stack).not.toContainText('Pierwsza żaba');
  errors.assertClean();
});

// Intentionally omits attachErrorCollectors: this test raises a real uncaught error and unhandled
// rejection in Chromium to verify window.__BRULION_JS_ERRORS__.snapshot() captures both.
test('window.__BRULION_JS_ERRORS__ captures real uncaught errors and unhandled rejections', async ({
  page,
}) => {
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const before = await page.evaluate(() => window.__BRULION_JS_ERRORS__?.snapshot() ?? null);
  expect(before).not.toBeNull();
  expect(typeof before.since).toBe('string');
  expect(before.count, JSON.stringify(before.entries)).toBe(0);

  await page.evaluate(() => {
    setTimeout(() => {
      throw new TypeError('Zażółć gęślą jaźń');
    }, 0);
    void Promise.reject(new RangeError('odrzucona obietnica: żółw'));
  });

  await expect
    .poll(() => page.evaluate(() => window.__BRULION_JS_ERRORS__.snapshot().count), {
      timeout: 5_000,
    })
    .toBe(2);

  const after = await page.evaluate(() => window.__BRULION_JS_ERRORS__.snapshot());
  expect(after.entries).toHaveLength(2);
  const errEntry = after.entries.find((e) => e.kind === 'error');
  const rejEntry = after.entries.find((e) => e.kind === 'unhandledrejection');
  expect(errEntry).toBeDefined();
  expect(rejEntry).toBeDefined();
  expect(errEntry.message).toBe('TypeError: Zażółć gęślą jaźń');
  expect(rejEntry.message).toBe('RangeError: odrzucona obietnica: żółw');
  for (const entry of after.entries) {
    expect(entry.source).not.toMatch(/[/\\]/);
    expect(Number.isNaN(Date.parse(entry.at))).toBe(false);
  }
});

/** Settings → AI: an OpenAI-compatible provider on a host that exists only for `page.route`. */
async function configureWritingProvider(page) {
  await page.keyboard.press('Escape');
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, false, settingsDest);
  const settingsView = page.getByTestId('settings-view');
  await settingsView.getByTestId('settings-nav-ai').click();
  await page.getByTestId('settings-ai-provider-openai').click();
  await page.getByTestId('ai-base-url-input').fill('https://writer.e2e.test/v1');
  await page.getByTestId('ai-model-input').fill('writer-e2e');
  await page.getByTestId('ai-api-key-input').fill('sk-e2e-not-a-real-key');
  await page.getByTestId('ai-save-btn').click();
  await expect(page.getByTestId('ai-clear-api-key-btn')).toBeVisible();
}

/** A block of the seeded journal → its menu → the writing assistant. */
async function openWritingDialogOnJournalBlock(page) {
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+k');
  const palette = page.locator('input.palette-input');
  await palette.fill('Dziennik');
  await page.locator('.palette-list [role="option"]').filter({ hasText: 'Dziennik' }).first().click();
  const journal = page.getByTestId('journal-view');
  await expect(journal).toBeVisible();
  // The start of the block, away from the link at its end.
  await journal
    .getByText('Poranny przegląd notatnika w przeglądarce')
    .first()
    .click({ button: 'right', position: { x: 24, y: 8 } });
  await page.getByTestId('block-menu-ai-writing').click();
  await expect(page.getByTestId('writing-dialog')).toBeVisible();
  return journal;
}

test('writing help in the browser edition asks the AI provider with the prompt Rust builds, and shows its errors instead of making an answer up', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the block menu is opened by right click');
  const errors = attachErrorCollectors(page);
  const OWN = 'Użyj oficjalnego rejestru, zażółć';

  // A provider on a host that does not exist: the page's own `fetch` reaches this route alone.
  const requests = [];
  let failing = false;
  const cors = {
    'access-control-allow-origin': '*',
    'access-control-allow-headers': '*',
    'access-control-allow-methods': 'POST, OPTIONS',
  };
  await page.route('https://writer.e2e.test/**', async (route) => {
    const request = route.request();
    if (request.method() === 'OPTIONS') {
      await route.fulfill({ status: 204, headers: cors });
      return;
    }
    requests.push(JSON.parse(request.postData() ?? '{}'));
    if (failing) {
      await route.fulfill({
        status: 500,
        headers: { ...cors, 'content-type': 'application/json' },
        body: JSON.stringify({ error: { message: 'simulated outage' } }),
      });
      return;
    }
    await route.fulfill({
      status: 200,
      headers: { ...cors, 'content-type': 'application/json' },
      body: JSON.stringify({
        model: 'writer-e2e',
        choices: [{ message: { role: 'assistant', content: 'Willkommen bei Brulion — Zażółć gęślą jaźń.' } }],
        usage: { prompt_tokens: 10, completion_tokens: 8 },
      }),
    });
  });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  await configureWritingProvider(page);
  const journal = await openWritingDialogOnJournalBlock(page);
  const dialog = page.getByTestId('writing-dialog');

  // Translate into German, with the user's own words: the request holds both.
  await page.getByTestId('writing-preset-translate').click();
  await page.getByTestId('writing-translate-lang').selectOption('German');
  await page.getByTestId('writing-instruction').fill(OWN);
  await page.getByTestId('writing-generate').click();
  await expect(page.getByTestId('writing-replace')).toBeEnabled();
  expect(requests).toHaveLength(1);
  const sent = requests[0];
  expect(sent.model).toBe('writer-e2e');
  expect(sent.max_tokens).toBeGreaterThanOrEqual(1000);
  expect(sent.messages[0]).toMatchObject({ role: 'system' });
  expect(sent.messages[0].content).toContain('writing assistant of the notes app Brulion');
  const prompt = sent.messages[1].content;
  expect(prompt).toContain('Translate it into German.');
  expect(prompt).toContain(OWN);
  expect(prompt).toContain('<text>\nPoranny przegląd notatnika w przeglądarce');
  expect(prompt.indexOf(OWN)).toBeLessThan(prompt.indexOf('<text>'));
  await expect(dialog).toContainText('Willkommen bei Brulion');

  // The provider fails: an error, and no suggestion is made up beside the earlier one's place.
  failing = true;
  await page.getByTestId('writing-retry').click();
  await expect(page.getByTestId('writing-error')).toContainText('500');
  expect(requests).toHaveLength(2);
  await expect(page.getByTestId('writing-retry')).toBeFocused();
  failing = false;
  await page.keyboard.press('Enter');
  await expect.poll(() => requests.length).toBe(3);
  await expect(page.getByTestId('writing-error')).toHaveCount(0);
  await expect(page.getByTestId('writing-replace')).toBeEnabled();

  // Used: Replace writes it into the note and closes the dialog without a question.
  await page.getByTestId('writing-replace').click();
  await expect(dialog).toHaveCount(0);
  await expect(journal).toContainText('Willkommen bei Brulion');
  // The provider's 500 is logged by the browser as a failed resource: caused on purpose.
  errors.assertClean([/Failed to load resource.*500/]);
});

test('writing help in the browser edition: Esc stops the request at the provider, and the answer that comes later is dropped', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the block menu is opened by right click');
  const errors = attachErrorCollectors(page);
  const cors = {
    'access-control-allow-origin': '*',
    'access-control-allow-headers': '*',
    'access-control-allow-methods': 'POST, OPTIONS',
  };
  let release;
  const held = new Promise((resolve) => {
    release = resolve;
  });
  let started = 0;
  await page.route('https://writer.e2e.test/**', async (route) => {
    if (route.request().method() === 'OPTIONS') {
      await route.fulfill({ status: 204, headers: cors });
      return;
    }
    started += 1;
    await held;
    await route.fulfill({
      status: 200,
      headers: { ...cors, 'content-type': 'application/json' },
      body: JSON.stringify({ model: 'writer-e2e', choices: [{ message: { content: 'Spóźniona odpowiedź.' } }] }),
    }).catch(() => {});
  });
  // The page's own fetch ends when the request is aborted: the browser reports it as failed.
  const failed = [];
  page.on('requestfailed', (request) => {
    if (request.url().startsWith('https://writer.e2e.test/')) failed.push(request.failure()?.errorText ?? '');
  });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await configureWritingProvider(page);
  await openWritingDialogOnJournalBlock(page);

  try {
    await page.getByTestId('writing-preset-shorter').click();
    await expect.poll(() => started).toBe(1);
    await expect(page.getByTestId('writing-cancel')).toHaveText('Zatrzymaj');
    // Esc stops the answer that is coming and ends its request.
    await page.keyboard.press('Escape');
    await expect.poll(() => failed.length).toBeGreaterThan(0);
    expect(failed[0]).toMatch(/ABORTED/i);
    await expect(page.getByTestId('writing-cancel')).toHaveText('Anuluj');
    release();
    await page.waitForTimeout(300);
    await expect(page.getByTestId('writing-replace')).toBeDisabled();
    await expect(page.getByTestId('writing-dialog')).not.toContainText('Spóźniona odpowiedź.');
    errors.assertClean([/Failed to load resource|ERR_ABORTED/]);
  } finally {
    // The held route is let go whatever happened above, so the page can end.
    release();
  }
});

// ---- The scanner's stage -----------------------------------------------------------------------
//
// The corners are shares of the photo, and the outline and the handles are placed by shares of the
// frame around it: the frame has to be the photo as it is drawn, no less (the lower corners were cut
// off) and no more (every corner would be shifted).

/** Where the sheet lies on the drawn photo, in shares of the photo. */
const SHEET = { left: 0.2, right: 0.8, top: 0.3, bottom: 0.7 };
const SHEET_CORNERS = {
  tl: { x: SHEET.left, y: SHEET.top },
  tr: { x: SHEET.right, y: SHEET.top },
  br: { x: SHEET.right, y: SHEET.bottom },
  bl: { x: SHEET.left, y: SHEET.bottom },
};
/** A mark in each corner of the sheet, so that the saved page tells which way it was cut. */
const SHEET_MARKS = { tl: [224, 0, 0], tr: [0, 160, 0], br: [0, 0, 224], bl: [224, 176, 0] };

const SCAN_SHAPES = {
  upright: { width: 3000, height: 4000 },
  lying: { width: 4000, height: 3000 },
};

/** A sheet with a Polish word on a dark desk, drawn in the page: nothing real is photographed. */
async function drawnPhoto(page, { width, height }, marks = SHEET_MARKS) {
  const dataUrl = await page.evaluate(
    ({ width, height, sheet, marks }) => {
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext('2d');
      ctx.fillStyle = '#303030';
      ctx.fillRect(0, 0, width, height);
      const x = sheet.left * width;
      const y = sheet.top * height;
      const w = (sheet.right - sheet.left) * width;
      const h = (sheet.bottom - sheet.top) * height;
      ctx.fillStyle = '#ffffff';
      ctx.fillRect(x, y, w, h);
      const side = Math.min(w, h) * 0.12;
      const corners = { tl: [x, y], tr: [x + w - side, y], br: [x + w - side, y + h - side], bl: [x, y + h - side] };
      for (const [corner, [cx, cy]] of Object.entries(corners)) {
        if (!marks[corner]) continue;
        ctx.fillStyle = `rgb(${marks[corner].join(',')})`;
        ctx.fillRect(cx, cy, side, side);
      }
      ctx.fillStyle = '#000000';
      ctx.font = `bold ${Math.round(w / 8)}px sans-serif`;
      ctx.textAlign = 'center';
      ctx.fillText('ZAŻÓŁĆ', x + w / 2, y + h / 2);
      return canvas.toDataURL('image/png');
    },
    { width, height, sheet: SHEET, marks },
  );
  return {
    name: `zdjęcie-żółtej-kartki-${width}x${height}.png`,
    mimeType: 'image/png',
    buffer: Buffer.from(dataUrl.split(',')[1], 'base64'),
  };
}

async function openScanner(page) {
  await page.keyboard.press('Control+k');
  const input = page.locator('input.palette-input');
  await expect(input).toBeVisible();
  await input.fill('Zeskanuj dokument');
  await page.locator('.palette-list [role="option"]').filter({ hasText: 'Zeskanuj dokument' }).first().click();
  await expect(page.getByTestId('scan-view')).toBeVisible();
}

/** Where a point of the photo is drawn once the photo is turned clockwise by `turn` degrees. */
function turnedPoint({ x, y }, turn) {
  if (turn === 90) return { x: 1 - y, y: x };
  return { x, y };
}

/** The stage, the photo, its frame and the handles, as they are laid out. */
function scanStageLayout(page) {
  return page.evaluate(() => {
    const box = (el) => {
      const { left, top, right, bottom, width, height } = el.getBoundingClientRect();
      return { left, top, right, bottom, width, height };
    };
    const photo = document.querySelector('[data-testid="scan-photo"]');
    const stage = document.querySelector('[data-testid="scan-stage"]');
    const handles = {};
    for (const corner of ['tl', 'tr', 'br', 'bl']) {
      const handle = document.querySelector(`[data-testid="scan-handle-${corner}"]`);
      const rect = box(handle);
      const x = rect.left + rect.width / 2;
      const y = rect.top + rect.height / 2;
      handles[corner] = { ...rect, x, y, reachable: document.elementFromPoint(x, y) === handle };
    }
    return {
      stage: box(stage),
      frame: box(photo.parentElement),
      photo: box(photo),
      natural: { width: photo.naturalWidth, height: photo.naturalHeight },
      handles,
    };
  });
}

/** The whole photo is in the stage, the frame is exactly it, and the handles are inside. */
async function expectWholePhotoFramed(page, shape, turn, label) {
  const { width, height } = turn === 90 ? { width: shape.height, height: shape.width } : shape;
  let layout;
  await expect(async () => {
    layout = await scanStageLayout(page);
    const { stage, frame, photo, handles } = layout;
    for (const side of ['left', 'top', 'right', 'bottom']) {
      expect(Math.abs(photo[side] - frame[side]), `${label}: the frame's ${side} edge is the photo's`).toBeLessThanOrEqual(1);
    }
    expect(Math.abs(photo.width / photo.height / (width / height) - 1), `${label}: the drawn photo keeps its shape`).toBeLessThan(0.02);
    expect(Math.max(photo.width, photo.height), `${label}: the photo is large enough to work on`).toBeGreaterThan(120);
    for (const [corner, handle] of Object.entries(handles)) {
      for (const side of ['left', 'top']) {
        expect(handle[side], `${label}: handle ${corner} inside the stage's ${side} edge`).toBeGreaterThanOrEqual(stage[side]);
      }
      for (const side of ['right', 'bottom']) {
        expect(handle[side], `${label}: handle ${corner} inside the stage's ${side} edge`).toBeLessThanOrEqual(stage[side]);
      }
      expect(handle.reachable, `${label}: a press on handle ${corner} reaches it`).toBe(true);
    }
    expect(photo.left, `${label}: photo inside the stage`).toBeGreaterThanOrEqual(stage.left);
    expect(photo.top, `${label}: photo inside the stage`).toBeGreaterThanOrEqual(stage.top);
    expect(photo.right, `${label}: photo inside the stage`).toBeLessThanOrEqual(stage.right);
    expect(photo.bottom, `${label}: photo inside the stage`).toBeLessThanOrEqual(stage.bottom);
    // The photo itself, not a cut of it: the corners are shares of it.
    expect(layout.natural, `${label}: the picture in the stage is the photo`).toEqual(shape);
  }).toPass({ timeout: 5_000 });
  return layout;
}

/** While a handle is dragged the loupe is whole, and not under the finger. */
async function expectWholeLoupe(page, finger, label) {
  const loupe = page.getByTestId('scan-loupe');
  await expect(loupe).toBeVisible();
  const { box, stage, view } = await loupe.evaluate((el) => {
    const rect = (of) => {
      const { left, top, right, bottom } = of.getBoundingClientRect();
      return { left, top, right, bottom };
    };
    return {
      box: rect(el),
      stage: rect(document.querySelector('[data-testid="scan-stage"]')),
      view: { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight },
    };
  });
  for (const around of [stage, view]) {
    expect(box.left >= around.left && box.top >= around.top && box.right <= around.right && box.bottom <= around.bottom, `${label}: the loupe ${JSON.stringify(box)} is whole in ${JSON.stringify(around)}`).toBe(true);
  }
  const under = finger.x >= box.left && finger.x <= box.right && finger.y >= box.top && finger.y <= box.bottom;
  expect(under, `${label}: the finger is not on the loupe`).toBe(false);
}

/** Drags every handle onto the sheet's corner as the stage draws it. */
async function dragCornersOntoSheet(page, turn, label) {
  for (const corner of ['tl', 'tr', 'br', 'bl']) {
    const { frame, handles } = await scanStageLayout(page);
    const at = turnedPoint(SHEET_CORNERS[corner], turn);
    const target = { x: frame.left + at.x * frame.width, y: frame.top + at.y * frame.height };
    await page.mouse.move(handles[corner].x, handles[corner].y);
    await page.mouse.down();
    await page.mouse.move(target.x, target.y, { steps: 5 });
    await expectWholeLoupe(page, target, `${label}, handle ${corner}`);
    await page.mouse.up();
    const after = (await scanStageLayout(page)).handles[corner];
    expect(Math.hypot(after.x - target.x, after.y - target.y), `${label}: handle ${corner} is where it was dragged`).toBeLessThanOrEqual(1.5);
  }
}

/** Saves the scan and gives the pictures the downloaded PDF holds: its pages, as they are. */
async function savedScanJpegs(page) {
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.getByTestId('scan-save-btn').click(),
  ]);
  expect(download.suggestedFilename()).toMatch(/\.pdf$/);
  return jpegsInPdf(readFileSync(await download.path()));
}

/** Reads a page of the PDF back: its size and the colour just inside each of its corners. */
function scanPageColours(page, jpegBytes) {
  const jpeg = jpegBytes.toString('base64');
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/jpeg;base64,${data}`;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(image, 0, 0);
    const inset = Math.round(Math.min(canvas.width, canvas.height) * 0.05);
    const at = (x, y) => [...ctx.getImageData(x, y, 1, 1).data].slice(0, 3);
    return {
      width: canvas.width,
      height: canvas.height,
      tl: at(inset, inset),
      tr: at(canvas.width - inset, inset),
      br: at(canvas.width - inset, canvas.height - inset),
      bl: at(inset, canvas.height - inset),
    };
  }, jpeg);
}

/** Nothing of the scanner lies over anything else, and each of its controls can be brought up. */
async function expectScannerPartsApart(page, label) {
  const overlaps = await page.evaluate(() => {
    const found = [];
    const parts = [
      '.scan-view__head',
      '.scan-stage',
      '.scan-toolrow, .scan-capturebar',
      '.scan-side',
      '.scan-filmstrip',
      '.scan-view__foot',
    ]
      .map((selector) => [selector, document.querySelector(selector)])
      .filter(([, el]) => el);
    for (let i = 0; i < parts.length; i += 1) {
      for (let j = i + 1; j < parts.length; j += 1) {
        const a = parts[i][1].getBoundingClientRect();
        const b = parts[j][1].getBoundingClientRect();
        const x = Math.min(a.right, b.right) - Math.max(a.left, b.left);
        const y = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
        if (x > 1 && y > 1) found.push(`${parts[i][0]} over ${parts[j][0]} by ${Math.round(x)}x${Math.round(y)}`);
      }
    }
    return found;
  });
  expect(overlaps, `${label}: parts that lie over each other`).toEqual([]);
  for (const testId of ['scan-close-btn', 'scan-keep-page-btn', 'scan-auto-detect-btn', 'scan-rotate-right-btn', 'scan-add-page-btn', 'scan-save-btn']) {
    const control = page.getByTestId(testId);
    await control.scrollIntoViewIfNeeded();
    const reached = await control.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return el.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
    });
    expect(reached, `${label}: ${testId} can be reached`).toBe(true);
  }
  await page.getByTestId('scan-stage').scrollIntoViewIfNeeded();
}

const SCAN_WINDOWS = [
  { project: 'desktop', width: 1200, height: 800 },
  { project: 'desktop', width: 1024, height: 656 },
  { project: 'mobile', width: 412, height: 915 },
  { project: 'mobile', width: 360, height: 800 },
  { project: 'mobile', width: 844, height: 390 },
];

for (const size of SCAN_WINDOWS) {
  for (const [shapeName, shape] of Object.entries(SCAN_SHAPES)) {
    for (const turn of [0, 90]) {
      const label = `${size.width}x${size.height}, ${shapeName}, turned ${turn}°`;
      test(`scanner: ${label}: the whole photo is in its frame and a dragged corner is that share of it`, async ({ page }, testInfo) => {
        test.skip(testInfo.project.name !== size.project, `a ${size.project} window`);
        const errors = attachErrorCollectors(page);
        await page.setViewportSize({ width: size.width, height: size.height });
        await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
        await expect(page.getByTestId('app-shell')).toBeVisible();
        await openScanner(page);
        await page.getByTestId('scan-file-input').setInputFiles(await drawnPhoto(page, shape));
        await expect(page.getByTestId('scan-handle-br')).toBeVisible();
        // Before anything is pressed: in a low window the parts lay over each other.
        await expectScannerPartsApart(page, label);
        // The page's own look changes no colour, so the saved page can be read back.
        await page.getByTestId('scan-look-original').click();
        if (turn === 90) await page.getByTestId('scan-rotate-right-btn').click();
        // The page's straightened preview is made a moment later: the stage keeps the photo.
        await page.waitForTimeout(600);
        await page.getByTestId('scan-stage').scrollIntoViewIfNeeded();
        await expectWholePhotoFramed(page, shape, turn, label);
        // A handle is named after the corner of the picture it stands on.
        await expect(page.getByTestId('scan-handle-tl')).toHaveAttribute(
          'aria-label',
          turn === 90 ? 'Prawy górny narożnik' : 'Lewy górny narożnik',
        );
        await dragCornersOntoSheet(page, turn, label);

        const [jpeg, ...more] = await savedScanJpegs(page);
        expect(more).toHaveLength(0);
        const saved = await scanPageColours(page, jpeg);
        const cut = {
          width: (SHEET.right - SHEET.left) * shape.width,
          height: (SHEET.bottom - SHEET.top) * shape.height,
        };
        const expected = turn === 90 ? { width: cut.height, height: cut.width } : cut;
        // Two pixels of the screen, in pixels of the photo.
        const slack = 0.03 * Math.max(shape.width, shape.height);
        expect(Math.abs(saved.width - expected.width), `${label}: the saved page is ${saved.width}x${saved.height}`).toBeLessThan(slack);
        expect(Math.abs(saved.height - expected.height), `${label}: the saved page is ${saved.width}x${saved.height}`).toBeLessThan(slack);
        const marksAt = turn === 90 ? { tl: 'bl', tr: 'tl', br: 'tr', bl: 'br' } : { tl: 'tl', tr: 'tr', br: 'br', bl: 'bl' };
        for (const [where, mark] of Object.entries(marksAt)) {
          SHEET_MARKS[mark].forEach((channel, i) => {
            expect(Math.abs(saved[where][i] - channel), `${label}: the ${where} corner of the saved page is ${saved[where]}`).toBeLessThan(48);
          });
        }
        errors.assertClean();
      });
    }
  }

  test(`scanner: ${size.width}x${size.height}: the camera's picture is inside the stage`, async ({ page }, testInfo) => {
    test.skip(testInfo.project.name !== size.project, `a ${size.project} window`);
    // A camera that gives an upright picture, drawn here: the browser of a test has none.
    await page.addInitScript(() => {
      const canvas = document.createElement('canvas');
      canvas.width = 1500;
      canvas.height = 2000;
      const ctx = canvas.getContext('2d');
      const draw = () => {
        ctx.fillStyle = '#808080';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        requestAnimationFrame(draw);
      };
      draw();
      Object.defineProperty(navigator.mediaDevices, 'getUserMedia', { value: async () => canvas.captureStream() });
    });
    await page.setViewportSize({ width: size.width, height: size.height });
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await expect(page.getByTestId('app-shell')).toBeVisible();
    await openScanner(page);
    await expect(page.getByTestId('scan-shutter-btn')).toBeEnabled();
    const video = page.getByTestId('scan-video');
    await expect.poll(() => video.evaluate((el) => el.videoWidth)).toBe(1500);
    await expect(async () => {
      const inside = await video.evaluate((el) => {
        const v = el.getBoundingClientRect();
        const s = el.closest('[data-testid="scan-stage"]').getBoundingClientRect();
        return v.left >= s.left - 1 && v.top >= s.top - 1 && v.right <= s.right + 1 && v.bottom <= s.bottom + 1;
      });
      expect(inside, 'the whole of the camera picture is in the stage').toBe(true);
    }).toPass({ timeout: 5_000 });
  });
}

test('scanner: each thumbnail is the page’s result, however soon the page was left', async ({ page }, testInfo) => {
  test.skip(testInfo.project.name !== 'desktop', 'one window is enough');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('app-shell')).toBeVisible();
  await openScanner(page);
  const input = page.getByTestId('scan-file-input');
  // One light mark: the core takes a dark one at the sheet's corner for the desk.
  const photo = (shape) => drawnPhoto(page, shape, { tl: SHEET_MARKS.bl });
  const thumbSizes = () =>
    page.locator('.scan-thumb__img').evaluateAll((images) => images.map((i) => `${i.naturalWidth}x${i.naturalHeight}`));
  // The sheet the core finds is 1800×1600 and 2400×1200 of the photos; a preview's longer side is 1024.
  await input.setInputFiles([await photo(SCAN_SHAPES.upright), await photo(SCAN_SHAPES.lying)]);
  const near = ([width, height], at) => async () => {
    const [w, h] = ((await thumbSizes())[at] ?? '0x0').split('x').map(Number);
    return Math.max(Math.abs(w - width), Math.abs(h - height));
  };
  await expect.poll(near([1024, 910], 0)).toBeLessThan(16);
  await expect.poll(near([1024, 512], 1)).toBeLessThan(16);

  await page.getByTestId('scan-add-page-btn').click();
  await input.setInputFiles(await photo(SCAN_SHAPES.upright));
  await page.getByTestId('scan-rotate-right-btn').click();
  await page.getByTestId('scan-keep-page-btn').click();
  await expect.poll(near([910, 1024], 2)).toBeLessThan(16);

  // All three are in the PDF, in their order, as their thumbnails show them.
  await expect(page.getByTestId('scan-browser-note')).toHaveText('Przeglądarka pobierze PDF. Nie trafi on do notatnika.');
  const jpegs = await savedScanJpegs(page);
  expect(jpegs).toHaveLength(3);
  const shapes = jpegs.map((jpeg) => jpegFrame(jpeg)).map(({ width, height }) => width / height);
  [1800 / 1600, 2400 / 1200, 1600 / 1800].forEach((ratio, i) => expect(Math.abs(shapes[i] / ratio - 1), `page ${i + 1}`).toBeLessThan(0.03));
  const turned = await scanPageColours(page, jpegs[2]);
  // Turned to the right, the sheet's yellow corner is at the top right.
  expect(turned.tr[0] - turned.tr[2], `the top right corner is ${turned.tr}`).toBeGreaterThan(120);
  expect(turned.tl[0] - turned.tl[2], `the top left corner is ${turned.tl}`).toBeLessThan(30);
  errors.assertClean();
});

test('scanner: a picture the browser cannot read is said so by name and leaves no page', async ({ page }, testInfo) => {
  test.skip(testInfo.project.name !== 'desktop', 'one window is enough');
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('app-shell')).toBeVisible();
  await openScanner(page);
  const broken = { name: 'zdjęcie z telefonu.heic', mimeType: 'image/heic', buffer: Buffer.from('to nie jest obraz') };
  const said = page.getByText('Pominięto zdjęcie z telefonu.heic: nie udało się odczytać obrazu');
  const input = page.getByTestId('scan-file-input');
  await input.setInputFiles(broken);
  await expect(said).toBeVisible();
  await expect(page.getByTestId('scan-page-count')).toHaveText('Strony: 0');
  await expect(page.getByTestId('scan-photo')).toHaveCount(0);

  // Beside a good one, the good one stays.
  await input.setInputFiles([await drawnPhoto(page, SCAN_SHAPES.upright), broken]);
  await expect(page.getByTestId('scan-page-count')).toHaveText('Strony: 1');
  await expect(page.getByTestId('scan-handle-br')).toBeVisible();
});
