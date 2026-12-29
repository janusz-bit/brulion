// SPDX-License-Identifier: MIT
// Browser WASM E2E tests for encrypted notes/inline passages and Polish Obsidian ZIP
// import/export round trips, malformed file imports, and imported image rendering.
import { test, expect } from '@playwright/test';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, normalize, resolve } from 'node:path';
import {
  CORE_DESTINATIONS,
  SNAPSHOT_DB_NAME,
  SNAPSHOT_STORE_NAME,
  assertNoObjectObjectText,
  attachErrorCollectors,
  navigateViaChrome,
  openPageFromAllPages,
  persistedSnapshotFile,
  readPersistedSnapshot,
  scrollCenter,
  startWasmSiteServer,
  testsWebDir,
  vaultFileBytes,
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

const IMPORT_FIXTURES = resolve(testsWebDir, '../data/import-export-polish');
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
