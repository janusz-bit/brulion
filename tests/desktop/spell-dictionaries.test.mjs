// Spell checking with the dictionaries the desktop packages carry (src-tauri/resources/
// dictionaries, bundled by tauri.conf.json's `bundle.resources`; brulion-spell's
// bundled_dictionary_dirs): the app is placed with its `dictionaries` folder — as `cargo build`
// leaves them, the layout of Windows packages — in a folder named with Polish letters, started
// from there with BRULION_SPELL_BUNDLED_ONLY=1 (the machine's own dictionaries are not looked at),
// and misspellings in English, Polish and German notes are underlined, correct words are not.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { appBinary, until, useApp } from './lib/app.mjs';

const DICTIONARIES = ['en_US', 'pl_PL', 'de_DE'];

/**
 * A copy of the built app and the dictionaries beside it in a new folder whose name holds every
 * Polish letter; the copy's path.
 */
function copyAppToPolishFolder() {
  const binary = appBinary();
  const from = path.dirname(binary);
  const dictionaries = path.join(from, 'dictionaries');
  for (const name of DICTIONARIES) {
    for (const ext of ['aff', 'dic']) {
      const file = path.join(dictionaries, `${name}.${ext}`);
      assert.ok(
        fs.existsSync(file),
        `${file} is missing: the build puts src-tauri/resources/dictionaries next to the app`,
      );
    }
  }
  // Beside the build (a debug binary is large: on the same disk it is linked, not copied).
  const base = fs.mkdtempSync(path.join(path.dirname(from), 'e2e-spell-'));
  const folder = path.join(base, 'Programy ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ');
  fs.mkdirSync(folder);
  const place = (file) => {
    const target = path.join(folder, path.basename(file));
    try {
      fs.linkSync(file, target);
    } catch {
      fs.copyFileSync(file, target);
    }
    return target;
  };
  const copy = place(binary);
  // Windows: libraries the binary may load from its own folder.
  for (const entry of fs.readdirSync(from)) {
    if (entry.toLowerCase().endsWith('.dll')) {
      place(path.join(from, entry));
    }
  }
  // File by file, and checked: Node 22's fs.cpSync copies a folder in C++ (std::filesystem), and
  // on Windows its copy into this folder named with Polish letters left the app's `dictionaries`
  // without dictionaries (the app said so: no dictionaries in the folder it looked in).
  const copiedDictionaries = path.join(folder, 'dictionaries');
  fs.mkdirSync(copiedDictionaries);
  for (const entry of fs.readdirSync(dictionaries, { withFileTypes: true })) {
    if (entry.isFile()) {
      fs.copyFileSync(path.join(dictionaries, entry.name), path.join(copiedDictionaries, entry.name));
    }
  }
  for (const name of DICTIONARIES) {
    for (const ext of ['aff', 'dic']) {
      const file = path.join(copiedDictionaries, `${name}.${ext}`);
      assert.ok(
        fs.statSync(file, { throwIfNoEntry: false })?.size > 0,
        `${file} was not copied next to the app`,
      );
    }
  }
  return { base, copy };
}

const copied = copyAppToPolishFolder();
process.env.BRULION_APP = copied.copy;

const session = useApp({ after, afterEach }, { setup: true, env: { BRULION_SPELL_BUNDLED_ONLY: '1' } });
// After useApp's own `after`, which stops the app (Windows keeps a running binary's file).
after(() => {
  try {
    fs.rmSync(copied.base, { recursive: true, force: true, maxRetries: 5 });
  } catch {
    // Left in the temporary folder.
  }
});

/**
 * What the app says about its spell checking, for a failure's message: the page's spell-check
 * button (pressed = on with a dictionary), the number of misspellings it counts, every
 * underline on the page (also hidden ones), and the app's own lines about its dictionaries.
 */
async function spellDiagnostics(app) {
  const facts = {};
  try {
    const [button] = await app.find({ objectName: 'page-spellcheck-btn', visibleOnly: false });
    facts.button = button ? { pressed: button.checked, visible: button.visible } : 'none';
    const [count] = await app.find({ objectName: 'page-spellcheck-count', visibleOnly: false });
    facts.counted = count ? count.text : 'none';
    const marks = await app.find({ objectName: 'spell-mark', visibleOnly: false });
    facts.marks = marks.map((m) => ({ text: m.text, visible: m.visible, geometry: m.geometry }));
  } catch (err) {
    facts.error = err.message;
  }
  facts.log = app
    .log()
    .split(/\r?\n/)
    .filter((line) => line.includes('spell'));
  return JSON.stringify(facts, null, 2);
}

/** The words underlined on the page, once there are `count` of them. */
async function underlined(app, count, what) {
  let words = [];
  try {
    await until(
      async () => {
        const marks = (await app.find({ objectName: 'spell-mark' })).filter((m) => m.visible);
        words = [...new Set(marks.map((m) => m.text))].sort();
        return words.length >= count;
      },
      `${what} (underlined so far: ${JSON.stringify(words)})`,
      30_000,
    );
  } catch (err) {
    throw new Error(`${err.message}\n--- spell checking in the app ---\n${await spellDiagnostics(app)}`);
  }
  // Nothing else turns up a moment later.
  await app.idle();
  const marks = (await app.find({ objectName: 'spell-mark' })).filter((m) => m.visible);
  return [...new Set(marks.map((m) => m.text))].sort();
}

async function openNote(app, name, text) {
  await app.writeNote(`${name}.md`, text);
  await app.control.call('open', { ref: name });
  await app.waitFor({ route: { view: 'page', path: `${name}.md` } });
}

test('The bundled Polish and English dictionaries underline misspellings in a Polish notebook', async () => {
  const app = await session.app();
  // The first-run setup chose Polish: Polish first, English beside it.
  await openNote(
    app,
    'Pisownia',
    [
      '- Zażółć gęślą jaźń, źdźbło trawy i pszczółka z Łodzi.',
      '- The quick brown fox jumps over the lazy dog.',
      '- Błąd: zażułć, pszczułka i recieve.',
      '',
    ].join('\n'),
  );
  assert.deepEqual(await underlined(app, 3, 'the misspellings are underlined'), [
    'pszczułka',
    'recieve',
    'zażułć',
  ]);
});

test('The bundled German dictionary underlines misspellings once the app speaks German', async () => {
  const app = await session.app();
  await app.control.call('set', { key: 'language', value: 'de' });
  await openNote(
    app,
    'Rechtschreibung',
    [
      '- Grüße aus der Straße, übermäßig schön.',
      '- Das Fahrrrad und der Schmetterlinng.',
      '- The quick brown fox, zażółć.',
      '',
    ].join('\n'),
  );
  // German first, English beside it; Polish is no longer checked.
  assert.deepEqual(await underlined(app, 3, 'the misspellings are underlined'), [
    'Fahrrrad',
    'Schmetterlinng',
    'zażółć',
  ]);
});
