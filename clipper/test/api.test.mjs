// The browser's API and the translations (clipper/lib/api.js): which translation a UI language
// gets, a text by its key, the texts of a page filled from the messages and its `lang`.
// Run: node --test clipper/test/*.test.mjs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');

// lib/api.js takes the browser's API when it is loaded: a Chromium of the language `uiLanguage`
// whose messages are the real ones of that translation.
let uiLanguage = 'en-US';
const messagesOf = (language) => JSON.parse(readFileSync(join(root, '_locales', language, 'messages.json'), 'utf8'));
const MESSAGES = { en: messagesOf('en'), pl: messagesOf('pl'), de: messagesOf('de') };
globalThis.chrome = {
  i18n: {
    getUILanguage: () => uiLanguage,
    getMessage(key, substitutions) {
      const { languageOf } = loaded;
      const text = (MESSAGES[languageOf(uiLanguage)][key] ?? MESSAGES.en[key])?.message ?? '';
      return text.replace(/\$(\d)/g, (_, n) => [substitutions].flat()[n - 1] ?? '');
    },
  },
};
const loaded = await import('../lib/api.js');
const { LANGUAGES, languageOf, localize, t, isFirefox } = loaded;

test('the translations named are the ones the extension ships, English first', () => {
  assert.deepEqual([...LANGUAGES].sort(), readdirSync(join(root, '_locales')).sort());
  assert.equal(LANGUAGES[0], JSON.parse(readFileSync(join(root, 'manifest.json'), 'utf8')).default_locale);
  assert.throws(() => LANGUAGES.push('fr'), TypeError);
});

test('languageOf: a UI language gets its translation, any other one English', () => {
  const rows = [
    ['en', 'en'], ['en-US', 'en'], ['en-GB', 'en'], ['en_AU', 'en'],
    ['pl', 'pl'], ['pl-PL', 'pl'], ['pl_PL', 'pl'], ['PL', 'pl'], ['Pl-pl', 'pl'],
    ['de', 'de'], ['de-DE', 'de'], ['de-AT', 'de'], ['de-CH', 'de'], ['de_LI', 'de'], ['DE-at', 'de'], [' de-AT ', 'de'],
    // No translation: English.
    ['fr', 'en'], ['fr-FR', 'en'], ['cs', 'en'], ['uk', 'en'], ['zh-CN', 'en'], ['pt-BR', 'en'],
    // Only the whole first subtag counts: Danish, Dutch, Low German and Pali are not German or Polish.
    ['da', 'en'], ['nl', 'en'], ['nds', 'en'], ['dsb', 'en'], ['den', 'en'], ['pli', 'en'], ['pla-PL', 'en'], ['enm', 'en'],
    // Malformed and missing values.
    ['', 'en'], ['-de', 'en'], ['_pl', 'en'], ['de.UTF-8', 'en'], ['żółć', 'en'], ['ü', 'en'],
    [undefined, 'en'], [null, 'en'], [42, 'en'], [{}, 'en'], [['de'], 'de'],
  ];
  for (const [given, expected] of rows) assert.equal(languageOf(given), expected, `languageOf(${JSON.stringify(given)})`);
});

test('t: the text in the browser\'s language, its substitutions, the key when there is no text', () => {
  uiLanguage = 'pl-PL';
  assert.equal(t('clipButton'), 'Wytnij');
  assert.equal(t('notConnectedTitle'), 'Brulion nie jest połączony');
  uiLanguage = 'de-AT';
  assert.equal(t('clipButton'), 'Speichern');
  assert.equal(t('loading'), 'Verbindung zu Brulion wird hergestellt…');
  assert.equal(t('savedTo', ['Ausschnitte/Größe.md']), 'Ausschnitte/Größe.md');
  uiLanguage = 'fr';
  assert.equal(t('clipButton'), 'Clip');
  assert.equal(t('noSuchMessage'), 'noSuchMessage');
});

/** A document of elements found by the attribute a selector names. */
function page(elements) {
  const attributes = {};
  return {
    attributes,
    documentElement: { setAttribute: (name, value) => { attributes[name] = value; } },
    querySelectorAll: (selector) => {
      const name = /^\[data-(i18n(?:-[a-z-]+)?)\]$/.exec(selector)[1].replace(/-([a-z])/g, (_, c) => c.toUpperCase());
      return elements.filter((e) => name in e.dataset);
    },
  };
}

function element(dataset) {
  return { dataset, attributes: {}, textContent: 'English', setAttribute(name, value) { this.attributes[name] = value; } };
}

test('localize: the texts, placeholders, titles and labels of a page, and its lang', () => {
  for (const [language, lang, clip, folder] of [
    ['en-US', 'en', 'Clip', 'Clippings'],
    ['pl', 'pl', 'Wytnij', 'Wycinki'],
    ['pl-PL', 'pl', 'Wytnij', 'Wycinki'],
    ['de', 'de', 'Speichern', 'Ausschnitte'],
    ['de-AT', 'de', 'Speichern', 'Ausschnitte'],
    ['fr-FR', 'en', 'Clip', 'Clippings'],
  ]) {
    uiLanguage = language;
    const button = element({ i18n: 'clipButton' });
    const input = element({ i18nPlaceholder: 'defaultFolder', i18nTitle: 'folderLabel' });
    const select = element({ i18nAriaLabel: 'notebookLabel' });
    const document = page([button, input, select]);
    localize(document);
    assert.equal(document.attributes.lang, lang, `the lang of a ${language} browser`);
    assert.equal(button.textContent, clip);
    assert.deepEqual(input.attributes, { placeholder: folder, title: MESSAGES[lang].folderLabel.message });
    assert.equal(input.textContent, 'English', 'an element without data-i18n keeps its text');
    assert.deepEqual(select.attributes, { 'aria-label': MESSAGES[lang].notebookLabel.message });
  }
});

test('localize: a part of a page has no lang to set', () => {
  uiLanguage = 'de';
  const button = element({ i18n: 'clipButton' });
  const part = page([button]);
  delete part.documentElement;
  assert.doesNotThrow(() => localize(part));
  assert.equal(button.textContent, 'Speichern');
});

test('isFirefox: Chromium has no `browser`', () => {
  assert.equal(isFirefox(), false);
});
