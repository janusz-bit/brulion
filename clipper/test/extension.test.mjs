// The extension as a whole: the manifest (its fixed ids and the host's name match the host's:
// rust/crates/brulion-clipper/src/nativehost.rs), the translations (English, Polish and German have
// the same keys and substitutions, every key used exists, the letters of each language are there), the
// page reader's pure helpers (content/extract.js in a VM). Run: node --test clipper/test/*.test.mjs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';
import { LANGUAGES } from '../lib/api.js';
import { HOST_NAME } from '../lib/host.js';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const read = (path) => readFileSync(join(root, path), 'utf8');
const manifest = JSON.parse(read('manifest.json'));
const LOCALES = ['de', 'en', 'pl'];
const locales = Object.fromEntries(LOCALES.map((l) => [l, JSON.parse(read(`_locales/${l}/messages.json`))]));
const translations = LOCALES.filter((l) => l !== 'en');
/** Every text of a language, one per line. */
const textOf = (language) => Object.values(locales[language]).map((m) => m.message).join('\n');

/** The string a function of nativehost.rs returns: `pub fn name() -> &'static str { "…" }`. */
function hostConstant(source, name) {
  const found = new RegExp(`pub fn ${name}\\(\\) -> &'static str \\{\\s*"([^"]*)"\\s*\\}`).exec(source);
  assert.ok(found, `nativehost.rs has pub fn ${name}() -> &'static str`);
  return found[1];
}

test('the manifest key gives the Chromium id the host allows', () => {
  const id = createHash('sha256').update(Buffer.from(manifest.key, 'base64')).digest('hex').slice(0, 32)
    .replace(/[0-9a-f]/g, (c) => 'abcdefghijklmnop'[parseInt(c, 16)]);
  assert.equal(id, 'calcbkckojhmdfecpcohaangneahmkgg');
  const host = readFileSync(join(root, '../rust/crates/brulion-clipper/src/nativehost.rs'), 'utf8');
  assert.equal(hostConstant(host, 'chrome_extension_id'), id, 'nativehost.rs names the same Chromium id');
  assert.equal(hostConstant(host, 'firefox_extension_id'), manifest.browser_specific_settings.gecko.id, 'and the same Firefox id');
  assert.equal(hostConstant(host, 'host_name'), HOST_NAME, 'and the host the extension asks for');
});

test('the manifest asks only for what the clipper needs', () => {
  assert.equal(manifest.manifest_version, 3);
  assert.deepEqual([...manifest.permissions].sort(), ['activeTab', 'contextMenus', 'nativeMessaging', 'notifications', 'scripting', 'storage']);
  assert.equal(manifest.host_permissions, undefined, 'no host permissions: pages are read only after a click (activeTab)');
  assert.equal(manifest.content_scripts, undefined, 'nothing runs in pages by itself');
  for (const file of [manifest.background.service_worker, manifest.action.default_popup, manifest.options_ui.page, ...Object.values(manifest.icons)])
    assert.doesNotThrow(() => read(file), file);
});

test('the translations are English (the default), Polish and German', () => {
  assert.deepEqual(readdirSync(join(root, '_locales')).sort(), LOCALES);
  assert.deepEqual([...LANGUAGES].sort(), LOCALES, 'lib/api.js names the same languages');
  assert.equal(manifest.default_locale, 'en');
  for (const language of LOCALES) assert.deepEqual(readdirSync(join(root, '_locales', language)), ['messages.json'], language);
});

test('English, Polish and German have the same messages', () => {
  const keys = Object.keys(locales.en);
  // $1…$9 are the only substitutions used; a `$NAME$` would need a "placeholders" entry nobody reads.
  const dollars = (s) => (s.match(/\$\d/g) ?? []).sort().join();
  for (const language of LOCALES) {
    const messages = locales[language];
    assert.deepEqual(keys.filter((k) => !(k in messages)), [], `${language} lacks messages English has`);
    assert.deepEqual(Object.keys(messages).filter((k) => !(k in locales.en)), [], `${language} has messages English lacks`);
    assert.deepEqual(Object.keys(messages), keys, `${language} keeps the order of the English file`);
    for (const [key, value] of Object.entries(messages)) {
      assert.deepEqual(Object.keys(value), ['message'], `${language} ${key} is a message only`);
      assert.equal(typeof value.message, 'string', `${language} ${key} is a text`);
      assert.ok(value.message.trim(), `${language} ${key} is empty`);
      assert.equal(value.message, value.message.trim(), `${language} ${key} has spaces around it`);
      assert.equal(dollars(value.message), dollars(locales.en[key].message), `the substitutions of ${language} ${key}`);
      assert.doesNotMatch(value.message, /\$(?!\d)/, `${language} ${key} has a $ that is no substitution`);
    }
  }
});

test('Polish and German are translated: only names and shared words stay as in English', () => {
  // The same text in English on purpose: product names, the substitution alone, words both share.
  const same = {
    pl: ['extensionName', 'folderLabel', 'savedTo', 'template_joplin', 'template_obsidian'],
    de: ['extensionName', 'kindScreenshot', 'savedTo', 'tagsLabel', 'templateNameLabel', 'template_joplin', 'template_obsidian'],
  };
  assert.deepEqual(Object.keys(same).sort(), translations);
  for (const language of translations) {
    const untranslated = Object.keys(locales.en).filter((k) => locales[language][k].message === locales.en[k].message).sort();
    assert.deepEqual(untranslated, same[language], `${language} messages left in English`);
  }
  const other = Object.keys(locales.pl).filter((k) => locales.pl[k].message === locales.de[k].message).sort();
  assert.deepEqual(other, ['extensionName', 'savedTo', 'template_joplin', 'template_obsidian'], 'Polish and German differ');
});

test('each language is written with its own letters', () => {
  // English: ASCII and the typographic marks; no letter of another language slipped in.
  assert.deepEqual([...new Set(textOf('en').match(/[^\x20-\x7e\n]/gu) ?? [])].sort(), ['—', '“', '”', '…']);
  // Polish: every letter with a diacritic is in use, and nothing of German.
  for (const letter of 'ąćęłńóśźż') assert.ok(textOf('pl').includes(letter), `Polish without ${letter}`);
  assert.doesNotMatch(textOf('pl'), /[äöüßÄÖÜ]/u);
  assert.equal(locales.pl.notConnectedTitle.message, 'Brulion nie jest połączony');
  assert.equal(locales.pl.loading.message, 'Łączenie z Brulionem…');
  assert.equal(locales.pl.defaultFolder.message, 'Wycinki');
  // German: the umlauts and ß, nothing of Polish, and no umlaut spelled out (fuer, koennen, Groesse).
  for (const letter of 'äöüßÖÜ') assert.ok(textOf('de').includes(letter), `German without ${letter}`);
  assert.doesNotMatch(textOf('de'), /[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]/u);
  // "ue" after a, e, ä or q is no umlaut (neue, genaue, Quelle); the words listed are spelled so.
  const spelledOut = (textOf('de').match(/\p{L}+/gu) ?? [])
    .filter((word) => /ae|oe|(?<![aeäq])ue/i.test(word) && !/^(?:zuerst|aktuell|manuell|visuell|eventuell|individuell)/i.test(word));
  assert.deepEqual(spelledOut, [], 'German words with ae, oe or ue in place of an umlaut');
  assert.doesNotMatch(textOf('de'), /\b(?:gross|heiss|schliess|ausserhalb|strasse|fuss)/iu, 'ss in place of ß');
  assert.equal(locales.de.defaultFolder.message, 'Ausschnitte');
  assert.equal(locales.de.clipButton.message, 'Speichern');
  // No language holds UTF-8 that was read as Latin-1 or Windows-1252 ("Å‚" for ł, "Ã¼" for ü), a
  // replacement character or a byte order mark.
  const misread = /[ÃÅÄÂ][\u0080-\u00BF‚„…†‡ˆ‰Š‹Œ‘’“”•–—˜™š›œžŸ]|\uFFFD|\uFEFF/u;
  for (const language of LOCALES) {
    assert.doesNotMatch(read(`_locales/${language}/messages.json`), misread, `${language} is UTF-8 read as it is`);
    assert.equal(textOf(language), textOf(language).normalize('NFC'), `${language} is NFC`);
  }
});

test('every message the extension uses exists', () => {
  const used = new Set();
  for (const m of JSON.stringify(manifest).matchAll(/__MSG_(\w+)__/g)) used.add(m[1]);
  const files = ['popup.html', 'options.html', 'popup.js', 'options.js', 'background.js', ...readdirSync(join(root, 'lib')).map((f) => `lib/${f}`)];
  for (const file of files) {
    const text = read(file);
    for (const m of text.matchAll(/data-i18n(?:-[a-z-]+)?="(\w+)"/g)) used.add(m[1]);
    for (const m of text.matchAll(/\bt\('(\w+)'/g)) used.add(m[1]);
    for (const m of text.matchAll(/title: '(menu\w+)'/g)) used.add(m[1]);
    for (const m of text.matchAll(/return '(error\w+)'/g)) used.add(m[1]);
  }
  for (const id of ['brulion', 'obsidian', 'joplin', 'link']) used.add(`template_${id}`);
  for (const group of ['builtin', 'notebook', 'custom']) used.add(`templateGroup_${group}`);
  assert.ok(used.size > 100, 'the messages in use were found');
  for (const language of LOCALES)
    for (const key of used) assert.ok(locales[language][key]?.message, `no ${language} message ${key}`);
});

test('the page reader picks the largest srcset candidate', () => {
  const context = { document: {}, window: {}, Node: {} };
  vm.createContext(context);
  vm.runInContext(read('content/extract.js'), context);
  const { largestSrcset } = context.brulionClipperHelpers;
  assert.equal(largestSrcset('a.jpg 640w, b.jpg 1280w, c.jpg 320w'), 'b.jpg');
  assert.equal(largestSrcset('a.jpg, b.jpg 2x, c.jpg 1.5x'), 'b.jpg');
  assert.equal(largestSrcset('https://cdn.example/w_300,h_200/zdjęcie.jpg 300w, https://cdn.example/w_900,h_600/zdjęcie.jpg 900w'), 'https://cdn.example/w_900,h_600/zdjęcie.jpg');
  assert.equal(largestSrcset(''), '');
  assert.equal(largestSrcset(undefined), '');
  assert.equal(largestSrcset(',,, ,'), '');
});

test('the page reader keeps the TeX scripts of MathJax 2 as elements of the copy', () => {
  const context = { document: {}, window: {}, Node: {} };
  vm.createContext(context);
  vm.runInContext(read('content/extract.js'), context);
  const { keepMathSources } = context.brulionClipperHelpers;
  const made = [];
  const element = (type, text) => ({
    getAttribute: (name) => (name === 'type' ? type : null),
    textContent: text,
    attributes: {},
    setAttribute(name, value) { this.attributes[name] = value; },
    replaceWith(other) { this.replacedBy = other; },
  });
  const scripts = [element('math/tex', 'x_{\\alpha} < 1'), element('math/tex; mode=display', '\\frac{1}{2}')];
  const root = {
    ownerDocument: { createElement: (name) => { const e = element(null, ''); e.name = name; made.push(e); return e; } },
    querySelectorAll: (selector) => { assert.equal(selector, 'script[type^="math/"]'); return scripts; },
  };
  keepMathSources(root);
  assert.deepEqual(made.map((e) => [e.name, e.attributes.type, e.textContent]),
    [['brulion-math-source', 'math/tex', 'x_{\\alpha} < 1'], ['brulion-math-source', 'math/tex; mode=display', '\\frac{1}{2}']]);
  assert.ok(scripts.every((s, i) => s.replacedBy === made[i]));
});
