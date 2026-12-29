// SPDX-License-Identifier: MIT
// Shared helpers for the sharded Rust+WASM headless Chromium E2E specs (`tests/web/wasm-app*.e2e.mjs`).
// Each spec file binds its own ephemeral `127.0.0.1:0` read-only static HTTP server via
// `useWasmSiteServer(test)` so parallel workers share zero mutable state.
import { expect } from '@playwright/test';
import { existsSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import { dirname, extname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const libDir = dirname(fileURLToPath(import.meta.url));
export const testsWebDir = resolve(libDir, '..');
export const siteDir = resolve(
  process.env.BRULION_WASM_SITE || resolve(testsWebDir, '../../dist-wasm-web/site'),
);

// Constants mirrored from `web/src/rpc/wasmPersistence.ts` (debounceMs = 500).
export const SNAPSHOT_DB_NAME = 'brulion-wasm';
export const SNAPSHOT_STORE_NAME = 'vault-snapshots';
export const SNAPSHOT_KEY = 'brulion:wasm:snapshot:v1';

export const MIME_TYPES = {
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

export const REQUIRED_SITE_FILES = [
  'index.html',
  join('wasm', 'brulion_wasm.js'),
  join('wasm', 'brulion_wasm_bg.wasm'),
];

export const CORE_DESTINATIONS = [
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

export function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function assertBuiltSitePresent(dir) {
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

export function createStaticSiteServer(rootDir) {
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

    const filePath = normalize(join(normalizedRoot, pathname));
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

/**
 * Starts a read-only static HTTP server for the built WASM site on an ephemeral `127.0.0.1:0` port.
 */
export async function startWasmSiteServer(dir = siteDir) {
  assertBuiltSitePresent(dir);
  const server = createStaticSiteServer(dir);
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const { port } = server.address();
  return {
    baseUrl: `http://127.0.0.1:${port}`,
    close: () => new Promise((ok) => server.close(ok)),
  };
}

/**
 * Registers per-worker `beforeAll`/`afterAll` hooks serving the read-only WASM site on an
 * ephemeral `127.0.0.1:0` port and returns an accessor `getBaseUrl()`.
 */
export function useWasmSiteServer(test) {
  let siteServer;

  test.beforeAll(async () => {
    siteServer = await startWasmSiteServer();
  });

  test.afterAll(async () => {
    await siteServer?.close();
  });

  return () => siteServer?.baseUrl ?? '';
}

export function attachErrorCollectors(page) {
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

export async function waitForWasmAppBoot(page) {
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

export async function assertNoObjectObjectText(page) {
  const bodyText = await page.evaluate(() => document.body.innerText);
  expect(bodyText).not.toContain('[object Object]');
}

export async function assertNoMobileHorizontalOverflow(page, contextLabel) {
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

export async function waitForRailWidthStable(rail, predicate) {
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

export async function scrollCenter(locator, inline = 'nearest') {
  await locator.evaluate(
    (el, inlineMode) => {
      el.scrollIntoView({ block: 'center', inline: inlineMode });
    },
    inline,
  );
}

export async function navigateViaChrome(page, isMobile, dest) {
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
    const placeBtn = drawer
      .locator('button.mobile-drawer__place')
      .filter({
        hasText: labelWithOptionalCount,
      })
      .first();
    await placeBtn.scrollIntoViewIfNeeded();
    await placeBtn.click();
  }

  await expect(drawer).toHaveCount(0);
  await expect(page.getByTestId(dest.viewTestId)).toBeVisible();
}

export async function readPersistedSnapshot(page) {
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

/** Calls the real Rust shell (`window.__BRULION_WASM__.rpc`) and returns its parsed answer. */
export async function wasmRpc(page, method, params = {}) {
  return page.evaluate(
    async ({ m, p }) => JSON.parse(await window.__BRULION_WASM__.rpc(m, JSON.stringify(p))),
    { m: method, p: params },
  );
}

/** One file of the persisted snapshot, as stored (`null` when the snapshot has no such file). */
export async function persistedSnapshotFile(page, relPath) {
  const raw = await readPersistedSnapshot(page);
  if (!raw) return null;
  const entry = JSON.parse(raw).files?.[relPath];
  return entry ? JSON.stringify(entry) : null;
}

/** The bytes of a file of the open notebook (`MemFs`), as an array of numbers. */
export async function vaultFileBytes(page, relPath) {
  return page.evaluate((p) => {
    const bytes = window.__BRULION_WASM__.readVaultFile(p);
    return bytes ? Array.from(bytes) : null;
  }, relPath);
}

export async function openPageFromAllPages(page, isMobile, title) {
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
