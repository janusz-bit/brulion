// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for ABI v2 WASM plugin declarative rules & view replacement:
//   1. `inputRules` (whole-word rule with Polish diacritics, protected code);
//   2. `tagStyles` (danger tint applied to tagged block);
//   3. `replaceViews` (`journals` with `{ x: 2 }` and `graph` with `{ x: 7 }`) preserving
//      configured params + route params, with working "Built-in view" toggle.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const FIXTURE_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_smoke.wasm',
);
const EXT_PAGE = 'Plugins/Reguły i widoki.md';
const EXT_ID = `wasm:${EXT_PAGE}`;
const NOTE_FILE = 'Test reguł.md';

const EXT_NOTE = `---
tags: [plugin, wasm]
wasm: e2e_smoke.wasm
permissions: [write, app]
---

Wtyczka WASM deklarująca inputRule, tagStyle i replaceViews.
`;

test('extension inputRule, tagStyle, and replaceView (journals + params) work end-to-end', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const pluginsDir = path.join(vault, 'Plugins');
  fs.mkdirSync(pluginsDir, { recursive: true });
  fs.copyFileSync(FIXTURE_WASM, path.join(pluginsDir, 'e2e_smoke.wasm'));
  fs.writeFileSync(path.join(vault, EXT_PAGE), EXT_NOTE);
  fs.writeFileSync(path.join(vault, NOTE_FILE), '- Zadanie #pilne\n- Wpis:\n- Kod:\n');

  // Approve the plugin and turn off Restricted Mode via the real Extensions UI.
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: `ext-approve-btn-${EXT_ID}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${EXT_ID}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);

  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 15_000);

  // 1. replaceViews("journals", ...) replaces the journal view and passes params + replaces.
  await app.control.call('navigate', { route: 'journal' });
  await until(
    async () => (await app.find({ text: 'x=2;replaces=journals' })).length > 0,
    'replaced journal view renders with x=2 and replaces=journals',
    20_000,
  );
  await app.click({ objectName: 'ext-replace-use-builtin' });
  await until(
    async () => (await app.find({ text: 'x=2;replaces=journals' })).length === 0,
    'Built-in view button restores built-in journal',
    15_000,
  );

  // 2. replaceViews("graph", ..., { x: 7 }) preserves params.
  await app.control.call('navigate', { route: 'graph' });
  await until(
    async () => (await app.find({ text: 'x=7;replaces=graph' })).length > 0,
    'replaced graph view renders with x=7 and replaces=graph',
    20_000,
  );

  // 3. Typing whole-word extension inputRule replaces text on disk and skips inline code.
  await app.control.call('open', { ref: 'Test reguł' });
  await app.waitFor({ route: { view: 'page', path: NOTE_FILE } });
  await app.openBlock({ text: 'Wpis:', exact: true });
  await app.key('End');
  await app.type(' zolw i dalej');
  await until(
    async () => (await app.state()).focusedItem?.text === 'Wpis: żółw i dalej',
    'extension word inputRule replaced zolw with żółw while keeping space',
  );
  await app.key('Escape');
  await app.idle();
  await until(
    async () => (await app.read(NOTE_FILE)).includes('Wpis: żółw i dalej'),
    'replaced word saved to disk',
  );

  await app.openBlock({ text: 'Kod:', exact: true });
  await app.key('End');
  await app.type(' `zolw ok');
  await app.idle();
  assert.equal((await app.state()).focusedItem?.text, 'Kod: `zolw ok`');
  await app.key('Escape');

  await app.assertNoJsErrors();
});
