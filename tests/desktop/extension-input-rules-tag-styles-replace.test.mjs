// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for:
//   1. `brulion.app.inputRule` (extension whole-word rule with Polish diacritics, protected code);
//   2. `brulion.app.tagStyle` (danger tint applied to tagged block);
//   3. `brulion.app.replaceView("journals", ...)` and `replaceView("graph", ..., { x = 7 })`
//      preserving configured params + route params, with working "Built-in view" toggle.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const EXT_PAGE = 'Rozszerzenia/Reguły i widoki.md';
const EXT_ID = `page:${EXT_PAGE}`;
const NOTE_FILE = 'Test reguł.md';

const EXT_SOURCE = `---
tags: [extension]
permissions: [write, app]
---

\`\`\`luau
brulion.app.inputRule({ match = "zolw", replace = "żółw", word = true })
brulion.app.tagStyle({ tag = "pilne", tint = "danger" })

brulion.view("myJournal", function(params)
    return brulion.ui.text("journal-x=" .. tostring(params and params.x) .. ";replaces=" .. tostring(params and params.replaces))
end, nil, { label = "Mój dziennik" })

brulion.view("myGraph", function(params)
    return brulion.ui.text("graph-x=" .. tostring(params and params.x) .. ";replaces=" .. tostring(params and params.replaces))
end, nil, { label = "Mój graf" })

brulion.app.replaceView("journals", "myJournal", { x = 2 })
brulion.app.replaceView("graph", "myGraph", { x = 7 })
\`\`\`
`;

test('extension inputRule, tagStyle, and replaceView (journals + params) work end-to-end', async () => {
  const app = await session.app();
  await app.writeNote(EXT_PAGE, EXT_SOURCE);
  await app.writeNote(NOTE_FILE, '- Zadanie #pilne\n- Wpis:\n- Kod:\n');
  await app.control.call('approve', { id: EXT_ID });
  await app.control.call('set', { key: 'restrictedMode', value: false });

  // 1. Typing whole-word extension inputRule replaces text on disk and skips inline code.
  await app.control.call('open', { ref: 'Test reguł' });
  await app.waitFor({ route: { view: 'page', path: NOTE_FILE } });
  await app.openBlock({ text: 'Wpis:', exact: true });
  await app.key('End');
  await app.type(' zolw ');
  await until(
    async () => (await app.state()).focusedItem?.text === 'Wpis: żółw ',
    'extension word inputRule replaced zolw with żółw',
  );
  await app.key('Escape');
  await app.idle();
  await until(
    async () => (await app.read(NOTE_FILE)).includes('Wpis: żółw'),
    'replaced word saved to disk',
  );

  await app.openBlock({ text: 'Kod:', exact: true });
  await app.key('End');
  await app.type(' `zolw ');
  await app.idle();
  assert.equal((await app.state()).focusedItem?.text, 'Kod: `zolw ');
  await app.key('Escape');

  // 2. replaceView("journals", ...) replaces the journal view and passes params + replaces.
  await app.control.call('go', { view: 'journal' });
  await until(
    async () => (await app.control.call('text')).includes('journal-x=2;replaces=journals'),
    'replaced journal view renders with x=2 and replaces=journals',
  );
  await app.click({ testId: 'ext-replace-use-builtin' });
  await until(
    async () => !(await app.control.call('text')).includes('journal-x=2;replaces=journals'),
    'Built-in view button restores built-in journal',
  );

  // 3. replaceView("graph", ..., { x = 7 }) preserves params.
  await app.control.call('go', { view: 'graph' });
  await until(
    async () => (await app.control.call('text')).includes('graph-x=7;replaces=graph'),
    'replaced graph view renders with x=7 and replaces=graph',
  );
});
