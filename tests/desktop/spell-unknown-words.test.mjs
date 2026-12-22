// A note full of words the dictionaries do not know must not freeze the app. `spell.check` used to
// compute up to five corrections for every misspelled word it marked, repeats included (Hunspell's
// search: about 0.8 s a word in a debug build, 150 ms in a release one), while every other request
// waited behind it: opening a note with 49 copies of one unknown word took 38.7 s in a debug build,
// and the remote control's `open` gave up after 30 s. Now the check only looks words up, and the
// corrections of one word are asked for (`spell.suggest`) when its popover opens.
//
// The app uses only the dictionaries it carries (BRULION_SPELL_BUNDLED_ONLY=1); the first-run
// setup chose Polish, so Polish and English are checked.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, env: { BRULION_SPELL_BUNDLED_ONLY: '1' } });

const UNKNOWN = 'ąćęłńóśźż';
// Forty different words no dictionary knows (names, jargon, a language without a dictionary):
// remembering repeats alone would not help with these.
const VARIED = Array.from(
  { length: 40 },
  (_, i) => `Qwyrtz${String.fromCharCode(97 + Math.floor(i / 26))}${String.fromCharCode(97 + (i % 26))}`,
);
const NOTE = [
  `- ${Array(49).fill(UNKNOWN).join(' ')}`,
  `- ${VARIED.join(' ')}`,
  '- Zażółć gęślą jaźń — pójdźże, kiń, tę chmurność w głąb flaszy.',
  '- Wczoraj napisałem bląd w notatce, a dziś bląd w liście.',
  '',
].join('\n');

/** Every underline on the page (also those scrolled out of sight). */
async function marks(app) {
  return app.find({ objectName: 'spell-mark', visibleOnly: false, limit: 1000 });
}

/** The distinct words underlined on the page, once `expected` are among them. */
async function underlined(app, expected) {
  let words = [];
  try {
    await until(
      async () => {
        words = [...new Set((await marks(app)).map((m) => m.text))];
        return expected.every((w) => words.includes(w));
      },
      `${expected.length} words are underlined`,
      30_000,
    );
  } catch (err) {
    throw new Error(`${err.message} (so far: ${JSON.stringify(words)})`);
  }
  return words;
}

test('a note full of unknown words opens at once, and the popover corrects a word on demand', async () => {
  const app = await session.app();
  await app.writeNote('Literówki.md', NOTE);

  const started = Date.now();
  await app.control.call('open', { ref: 'Literówki' });
  await app.waitFor({ route: { view: 'page', path: 'Literówki.md' } });
  await app.idle();
  // The marks come with the checks, which used to hold every request for tens of seconds.
  const words = await underlined(app, [UNKNOWN, 'bląd', ...VARIED]);
  const tookMs = Date.now() - started;
  // Lookups only: well within the remote control's limits (it gave up after 30 s before).
  assert.ok(tookMs < 15_000, `opening and checking the note took ${tookMs} ms`);
  for (const right of ['Zażółć', 'gęślą', 'jaźń', 'chmurność', 'Wczoraj', 'napisałem']) {
    assert.ok(!words.includes(right), `${right} is not underlined (${JSON.stringify(words)})`);
  }
  const copies = (await marks(app)).filter((m) => m.text === UNKNOWN);
  assert.equal(copies.length, 49, 'every copy is underlined');
  // The app answers at once while its page is open.
  const asked = Date.now();
  await app.state();
  assert.ok(Date.now() - asked < 5_000, `state answered after ${Date.now() - asked} ms`);

  // The popover of one mark asks for its corrections and offers "błąd".
  const [typo, second] = (await marks(app)).filter((m) => m.text === 'bląd');
  assert.ok(typo && second, 'both copies of the misspelled word are on the screen');
  await app.click({ handle: typo.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'spell-popover' });
  let suggestion;
  await until(
    async () => {
      for (let i = 0; i < 5 && !suggestion; i += 1) {
        const [item] = await app.find({ objectName: `spell-suggestion-${i}` });
        // The button reads the suggestion and its digit shortcut ("błąd 1").
        if (item && /^błąd\s*\d?$/u.test(item.text.trim())) {
          suggestion = item;
        }
      }
      return Boolean(suggestion);
    },
    'the popover offers “błąd”',
    20_000,
  );
  await app.click({ objectName: suggestion.objectName });
  await app.waitFor({ objectName: 'spell-popover', gone: true });
  await until(
    async () => (await app.read('Literówki.md')).includes('- Wczoraj napisałem błąd w notatce, a dziś bląd w liście.\n'),
    'the word that was clicked is corrected in the note, the other copy is not',
  );
  const saved = await app.read('Literówki.md');
  assert.ok(saved.startsWith(`- ${Array(49).fill(UNKNOWN).join(' ')}\n`), 'the other blocks stay as they were');
});
