// Import and export as a user does them in the real desktop app (docs/TAURI.md "Desktop
// end-to-end tests"): an Obsidian vault with Polish folder and file names, CRLF line endings,
// YAML front matter, a [[wiki-link]] to a note one folder deeper, an embedded picture
// `![[zdjęcie ż.png]]` and an inline `<script>` payload (tests/data/import-export-polish/vault)
// is imported through Settings → Import / Export from its folder on disk; the note, its link, the
// link's backlink and the picture work in the window; the page's Export dialog then writes it as
// Markdown (a ZIP holding the note byte for byte) and as one HTML file with the payload escaped.
// Malformed input — an empty note, a Windows-1250 note, a ZIP that is no archive — never takes the
// app down: the old encoding is read as the Polish letters it holds, the broken archive is an
// error toast. (The browser edition's twin is in tests/web/wasm-app.e2e.mjs.)
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';
import { after, afterEach, test } from 'node:test';
import { App, Profile, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const FIXTURES = path.join(import.meta.dirname, '..', 'data', 'import-export-polish');
const TARGET = 'Import żółwia';
const ZOLW = 'Notatki/Żółw — łąka.md';
const CEL = 'Notatki/Głęboko/Cel — ćma.md';
const PICTURE = 'Załączniki/zdjęcie ż.png';
const XSS = '<script>alert("xss-żółć")</script>';

// Folders of this file's own: the copies imported from, the exports' destination.
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-io-'));
after(() => fs.rmSync(work, { recursive: true, force: true }));

/** Recursive copy without `fs.cpSync` (Node 22's C++ fast-path mishandles non-ASCII cross-drive paths on Windows). */
function copyTreeSync(src, dst) {
  fs.mkdirSync(dst, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const from = path.join(src, entry.name);
    const to = path.join(dst, entry.name);
    if (entry.isDirectory()) {
      copyTreeSync(from, to);
    } else {
      fs.copyFileSync(from, to);
    }
  }
}

/** A copy of a fixture folder at a path with Polish letters (a user's folder, not the repo's). */
function copyFixture(name, as) {
  const to = path.join(work, as);
  copyTreeSync(path.join(FIXTURES, name), to);
  return to;
}

/** The files of a ZIP by name (stored or deflated entries, UTF-8 names): enough for an export. */
function readZip(zip) {
  let end = zip.length - 22;
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) {
    end -= 1;
  }
  assert.ok(end >= 0, 'the export is a ZIP');
  const count = zip.readUInt16LE(end + 10);
  let at = zip.readUInt32LE(end + 16);
  const files = new Map();
  for (let i = 0; i < count; i += 1) {
    assert.equal(zip.readUInt32LE(at), 0x02014b50, 'a central directory entry');
    const method = zip.readUInt16LE(at + 10);
    const compressedSize = zip.readUInt32LE(at + 20);
    const nameLength = zip.readUInt16LE(at + 28);
    const extraLength = zip.readUInt16LE(at + 30);
    const commentLength = zip.readUInt16LE(at + 32);
    const local = zip.readUInt32LE(at + 42);
    const name = zip.subarray(at + 46, at + 46 + nameLength).toString('utf8');
    const dataAt = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const compressed = zip.subarray(dataAt, dataAt + compressedSize);
    assert.ok(method === 0 || method === 8, `${name}: stored or deflated (${method})`);
    files.set(name, method === 8 ? zlib.inflateRawSync(compressed) : Buffer.from(compressed));
    at += 46 + nameLength + extraLength + commentLength;
  }
  return files;
}

/** Shows Settings → Import / Export. */
async function openImportExport(app) {
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ objectName: 'settings-view' });
  await app.click({ objectName: 'settings-nav-io' });
  await app.waitFor({ objectName: 'io-import-card' });
  await app.waitFor({ objectName: 'io-import-run-btn' });
  await app.idle();
}

/** Puts `text` into the field named `objectName` as typed by the user (what it held replaced). */
async function fillField(app, objectName, text) {
  const seen = [];
  for (let attempt = 0; attempt < 3; attempt += 1) {
    await app.click({ objectName });
    await app.key('Ctrl+A');
    await app.key('Delete');
    if (text) {
      await app.type(text);
    }
    await app.idle();
    const [field] = await app.find({ objectName });
    const actual = field?.text ?? '';
    if (actual === text) {
      return;
    }
    seen.push(actual);
  }
  // Every attempt, not only the last: a field that rewrites the same character each time (the
  // platform's autocorrect) differs from one that loses a different keystroke each time.
  assert.deepEqual(seen, [text, text, text], `${objectName} holds ${text} after each attempt`);
}

/** The toasts shown since `since` (an index into `lastToasts` is not stable: by time). */
async function toastsSince(app, since) {
  return ((await app.state()).lastToasts ?? []).filter((toast) => Date.parse(toast.at) >= since);
}

/** Runs the import of `source` (a folder or a file) into `target` with the importer shown. */
async function runImport(app, source, target) {
  await openImportExport(app);
  const [importer] = await app.find({ objectName: 'io-importer-select' });
  assert.match(importer?.text ?? '', /obsidian/i, `the Obsidian importer is chosen: ${JSON.stringify(importer)}`);
  await fillField(app, 'io-import-source-input', source);
  await fillField(app, 'io-import-target-input', target);
  const since = Date.now() - 1000;
  await app.click({ objectName: 'io-import-run-btn' });
  return since;
}

async function openNote(app, ref, text) {
  await app.control.call('open', { ref });
  await app.waitFor({ text, exact: false }, 20_000);
}

test('import: a Polish Obsidian vault from its folder keeps its bytes, links, backlinks and picture', async () => {
  const app = await session.app();
  const source = copyFixture('vault', 'Skarbiec żółwia');
  const zolw = fs.readFileSync(path.join(source, ...ZOLW.split('/')));
  // A checkout that turned CRLF into LF would make the byte checks below prove nothing.
  assert.ok(zolw.toString('utf8').startsWith('---\r\n'), 'the fixture note starts with front matter, CRLF');
  assert.doesNotMatch(zolw.toString('utf8').replace(/\r\n/g, ''), /\n/, 'every line break of the fixture is CRLF');

  const since = await runImport(app, source, TARGET);
  await app.waitFor({ objectName: 'io-import-result' }, 30_000);
  await app.waitFor({ text: 'Zaimportowano 2 stron i 1 załączników' });
  const toasts = await until(async () => {
    const shown = await toastsSince(app, since);
    return shown.some((toast) => toast.text.includes('Import zakończony: 2 stron, 1 załączników')) ? shown : null;
  }, 'the success toast');
  assert.deepEqual(
    toasts.filter((toast) => toast.kind === 'danger' || toast.kind === 'error'),
    [],
    'no error toast',
  );
  assert.equal(await app.exists({ objectName: 'io-import-error' }), false, 'no error banner');

  // On disk: the Polish folders and names kept under the target, the note byte for byte (CRLF,
  // front matter, letters, links and payload as they were), the picture as an attachment.
  const vault = await app.vault();
  const imported = path.join(vault, TARGET, ...ZOLW.split('/'));
  assert.ok(fs.readFileSync(imported).equals(zolw), 'the imported note is the source byte for byte');
  assert.match(fs.readFileSync(path.join(vault, TARGET, ...CEL.split('/')), 'utf8'), /Ćma siadła na źdźble trawy nad łąką/);
  const picture = fs.readFileSync(path.join(source, ...PICTURE.split('/')));
  const pictures = fs
    .readdirSync(vault, { recursive: true })
    .map((rel) => String(rel).split(path.sep).join('/'))
    .filter((rel) => rel.endsWith('zdjęcie ż.png'));
  assert.equal(pictures.length, 1, `one copy of the picture: ${JSON.stringify(pictures)}`);
  assert.ok(fs.readFileSync(path.join(vault, ...pictures[0].split('/'))).equals(picture), 'the picture is the source byte for byte');

  // The Attachments view lists the picture. (The import has read the app's list of attachments
  // anew already, by which a bare `![[name]]` is placed: the test at the end.)
  await app.control.call('navigate', { route: 'attachments' });
  await app.waitFor({ objectName: 'attachments-view' });
  await app.waitFor({ text: 'zdjęcie ż.png' });

  // In the window: the note's text, the payload as text, the picture drawn (its real pixels:
  // an <img> the WebView could not read is replaced by an error line, and has no size).
  await openNote(app, `${TARGET}/Notatki/Żółw — łąka`, 'Zażółć gęślą jaźń: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ');
  await app.waitFor({ text: XSS });
  const embed = await until(async () => (await app.find({ objectName: 'ofm-embed-image' }))[0], 'the picture is embedded');
  const image = await until(async () => {
    const [img] = await app.find({ type: 'img', within: embed.handle });
    return img && img.geometry.width > 0 && img.geometry.height > 0 ? img : null;
  }, 'the picture is drawn', 20_000);
  assert.equal(image.geometry.width / image.geometry.height, 4 / 3, `the 4×3 picture: ${JSON.stringify(image.geometry)}`);
  assert.equal(await app.exists({ text: 'Nie udało się wczytać obrazu' }), false);
  assert.equal(await app.exists({ objectName: 'ofm-embed-image-placeholder' }), false);

  // The link opens the note one folder deeper, whose backlinks name the note.
  // (The link in the note, not the page tree's row of the same name.)
  const [link] = await app.find({ text: 'Cel — ćma', exact: true, within: await app.handleOf('page-view') });
  assert.ok(link, 'the link is in the note');
  await app.click({ handle: link.handle });
  await app.waitFor({ text: 'Ćma siadła na źdźble trawy nad łąką' });
  assert.equal((await app.state()).currentRoute?.path, `${TARGET}/${CEL}`);
  await app.waitFor({ objectName: 'in-doc-backlinks' });
  const backlinks = await app.handleOf('in-doc-backlinks');
  const [toggle] = await app.find({ text: 'Linki zwrotne (1)', within: backlinks });
  assert.ok(toggle, 'the backlinks say one note links here');
  await app.click({ handle: toggle.handle });
  await until(async () => (await app.find({ text: 'Żółw — łąka', within: backlinks })).length > 0, 'the backlink names the note');
});

test('export: the imported note as Markdown is its bytes, as HTML the payload is escaped text', async () => {
  const app = await session.app();
  const zolw = fs.readFileSync(path.join(FIXTURES, 'vault', ...ZOLW.split('/')));
  const destination = path.join(work, 'Eksport żółć');
  fs.mkdirSync(destination);

  await openNote(app, `${TARGET}/Notatki/Żółw — łąka`, 'Zażółć gęślą jaźń: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ');
  const openDialog = async () => {
    await app.click({ objectName: 'page-desktop-more-btn' });
    await app.click({ objectName: 'page-menu-export-btn' });
    await app.waitFor({ objectName: 'content-export-dialog' });
  };
  const exportAs = async (format) => {
    await app.click({ objectName: `content-export-format-${format}` });
    await until(async () => (await app.find({ objectName: `content-export-format-${format}` }))[0]?.checked === true, `${format} chosen`);
    await fillField(app, 'content-export-dest-input', destination);
    const before = new Set(fs.readdirSync(destination));
    await app.click({ objectName: 'content-export-run-btn' });
    await app.waitFor({ objectName: 'content-export-result' }, 30_000);
    const written = await until(() => fs.readdirSync(destination).filter((name) => !before.has(name)), `the ${format} file`);
    assert.equal(written.length, 1, `one new file: ${JSON.stringify(written)}`);
    await app.click({ objectName: 'content-export-cancel-btn' });
    await app.waitFor({ objectName: 'content-export-dialog', gone: true });
    return path.join(destination, written[0]);
  };

  // Markdown: a ZIP whose note is the imported bytes (CRLF, front matter, letters), its picture
  // with it.
  await openDialog();
  const zipFile = await exportAs('markdown');
  assert.match(zipFile, /\.zip$/);
  const entries = readZip(fs.readFileSync(zipFile));
  const names = [...entries.keys()];
  const note = names.find((name) => name.endsWith(`/${TARGET}/${ZOLW}`));
  assert.ok(note, `the note is in the archive: ${JSON.stringify(names)}`);
  assert.ok(entries.get(note).equals(zolw), 'the exported note is the source byte for byte');
  const picture = names.find((name) => name.endsWith('/zdjęcie ż.png'));
  assert.ok(picture, `the picture goes with it: ${JSON.stringify(names)}`);
  assert.ok(entries.get(picture).equals(fs.readFileSync(path.join(FIXTURES, 'vault', ...PICTURE.split('/')))));

  // HTML: the note's text, the payload only as escaped text.
  await openDialog();
  const htmlFile = await exportAs('html-single');
  assert.match(htmlFile, /\.html$/);
  const html = fs.readFileSync(htmlFile, 'utf8');
  assert.ok(html.includes('Zażółć gęślą jaźń: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ'), 'the note is in the HTML');
  assert.ok(!html.includes(XSS), 'no raw <script> from the note');
  assert.doesNotMatch(html, /<script[^>]*>\s*alert\(/);
  assert.ok(html.includes('&lt;script&gt;'), 'the payload is escaped text');
});

test('import of malformed files: an empty and a Windows-1250 note are taken, a broken ZIP is a warning, an empty folder an error toast', async () => {
  const app = await session.app();
  const source = copyFixture('malformed', 'Stare pliki ąę');
  const cp1250 = fs.readFileSync(path.join(source, 'stary-cp1250.md'));
  assert.equal(fs.statSync(path.join(source, 'pusty.md')).size, 0);
  assert.throws(() => new TextDecoder('utf-8', { fatal: true }).decode(cp1250), 'the fixture is no UTF-8');

  let since = await runImport(app, source, 'Uszkodzone');
  await app.waitFor({ objectName: 'io-import-result' }, 30_000);
  assert.deepEqual(
    (await toastsSince(app, since)).filter((toast) => toast.kind === 'danger' || toast.kind === 'error'),
    [],
  );
  // The Windows-1250 bytes become the Polish letters they are, not U+FFFD.
  const vault = await app.vault();
  const old = fs.readFileSync(path.join(vault, 'Uszkodzone', 'stary-cp1250.md'), 'utf8');
  assert.match(old, /Zażółć gęślą jaźń z Windows-1250/);
  assert.ok(!old.includes('�'));

  // A ZIP that is no archive: no page comes of it (the file is kept as an attachment) and the
  // result's warnings say why.
  const broken = path.join(work, 'uszkodzony żółw.zip');
  fs.writeFileSync(broken, 'PK\u0003\u0004 to nie jest archiwum — żółć');
  await runImport(app, broken, 'Uszkodzone');
  await app.waitFor({ text: 'Zaimportowano 0 stron i 1 załączników' }, 30_000);
  await app.waitFor({ objectName: 'io-import-warnings' });
  await app.waitFor({ text: 'The file is not a valid ZIP archive.' });

  // A folder with nothing to import is an error: the banner and an error toast.
  const nothing = path.join(work, 'Pusty folder źdźbło');
  fs.mkdirSync(nothing);
  since = await runImport(app, nothing, 'Uszkodzone');
  await app.waitFor({ objectName: 'io-import-error' }, 30_000);
  await app.waitFor({ text: 'No importable files found', exact: false });
  await until(
    async () => (await toastsSince(app, since)).some((toast) => toast.kind === 'danger' || toast.kind === 'error'),
    'an error toast',
  );
  assert.ok(app.running, 'the app is still running');
  await openNote(app, 'Uszkodzone/stary-cp1250', 'Zażółć gęślą jaźń z Windows-1250');
});

// Right after an import the page's picture is drawn: the import reads the app's list of
// attachments anew (web/src/views/SettingsView.tsx), by which `resolveNoteAssetUrl`
// (web/src/shell/assetUrls.ts) places a bare `![[zdjęcie ż.png]]` — without it, it asked the asset
// protocol for `<notebook>/zdjęcie ż.png`, which does not exist ("Nie udało się wczytać obrazu").
test(
  'import: the picture is drawn right after the import, before the Attachments view was shown',
  async () => {
    // A fresh app, whose list of attachments was read before the import: one app at a time
    // (a second launch only hands over to the first), so the file's own app goes first.
    if (session.profile()) {
      await (await session.app()).stop();
    }
    const profile = new Profile();
    let app;
    try {
      app = await App.start(profile);
      await app.finishSetup();
      await runImport(app, copyFixture('vault', 'Skarbiec żółwia 2'), TARGET);
      await app.waitFor({ text: 'Zaimportowano 2 stron i 1 załączników' }, 30_000);
      await openNote(app, `${TARGET}/Notatki/Żółw — łąka`, 'Zażółć gęślą jaźń: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ');
      const embed = await until(async () => (await app.find({ objectName: 'ofm-embed-image' }))[0], 'the picture is embedded');
      await until(async () => {
        const [img] = await app.find({ type: 'img', within: embed.handle });
        return img && img.geometry.width > 0 && img.geometry.height > 0;
      }, 'the picture is drawn', 10_000);
      assert.equal(await app.exists({ text: 'Nie udało się wczytać obrazu' }), false);
    } finally {
      await app?.stop();
      profile.remove();
    }
  },
);
