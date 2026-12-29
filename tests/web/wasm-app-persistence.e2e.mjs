// SPDX-License-Identifier: MIT
// Browser WASM E2E tests for IndexedDB snapshot recovery/quarantine, Backups, PIN lock,
// multi-tab takeover, and failed snapshot save notices.
import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  CORE_DESTINATIONS,
  SNAPSHOT_DB_NAME,
  SNAPSHOT_KEY,
  SNAPSHOT_STORE_NAME,
  attachErrorCollectors,
  navigateViaChrome,
  readPersistedSnapshot,
  scrollCenter,
  startWasmSiteServer,
  waitForWasmAppBoot,
  wasmRpc,
} from './lib/wasm-app-helpers.mjs';

let siteServer;
let baseUrl;

test.beforeAll(async () => {
  siteServer = await startWasmSiteServer();
  baseUrl = siteServer.baseUrl;
});

test.afterAll(async () => {
  await siteServer?.close();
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
