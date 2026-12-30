// SPDX-License-Identifier: MIT
//
// The built-in macros are named in the interface language. The Macros window opened right after a
// change of the language must already show them in the new one (it used to keep the previous
// language on its first opening, because the list was loaded only when the notebook opened).
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

async function macroDescription(app) {
  await app.control.call('command', { id: 'manage-macros' });
  let found = '';
  await until(async () => {
    const fields = await app.find({ type: 'textbox', limit: 20 });
    found = fields.map((f) => f.text ?? '').find((text) => /ISO/.test(text)) ?? '';
    return found !== '';
  }, 'the Macros window shows the date macro');
  return found;
}

async function closeMacros(app) {
  await app.key('Escape');
  await until(async () => (await app.state()).openPopups.length === 0, 'the Macros window closes');
}

test('Macros opened right after a language change shows the built-in macros in the new language', async () => {
  const app = await session.app(); // the setup chose Polish
  for (const [language, expected] of [
    ['en', 'Inserts the current ISO date (YYYY-MM-DD)'],
    ['pl', 'Wstawia bieżącą datę ISO (RRRR-MM-DD)'],
    ['en', 'Inserts the current ISO date (YYYY-MM-DD)'],
  ]) {
    await app.control.call('set', { key: 'language', value: language });
    await sleep(250);
    await app.idle();
    assert.equal(await macroDescription(app), expected, `first opening after switching to ${language}`);
    await closeMacros(app);
  }
});
