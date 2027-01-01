// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for persistent plugin timers (`brulion.timer` / `brulion.stopTimer`),
// the global `ShellTimerBanner` countdown/stop across views, timer reaction writes to disk, and
// real `brulion.notify` delivery (foreground toast + notification center) with Polish diacritics.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const FIXTURE_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_hooks.wasm',
);
const EXT_PAGE = 'Plugins/Minutnik i powiadomienia.md';
const EXT_ID = `wasm:${EXT_PAGE}`;
const TIMER_LOG = 'Minutnik-log.md';
const NOTIFY_LOG = 'Notify-log.md';
const TARGET_NOTE = 'Łódź.md';

const EXT_NOTE = `---
tags: [plugin, wasm]
wasm: e2e_hooks.wasm
permissions: [write]
---

Test minutnika i powiadomień wtyczek WASM w uruchomionej aplikacji.
`;

async function toastWith(app, text, ms = 15_000) {
  return until(
    async () => (await app.state()).lastToasts?.find((toast) => toast.text?.includes(text)) ?? null,
    `toast containing "${text}"`,
    ms,
  );
}

test('extension timer banner counts down across views, stops cleanly, completes to disk, and brulion.notify delivers', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const pluginsDir = path.join(vault, 'Plugins');
  fs.mkdirSync(pluginsDir, { recursive: true });
  fs.copyFileSync(FIXTURE_WASM, path.join(pluginsDir, 'e2e_hooks.wasm'));
  fs.writeFileSync(path.join(vault, EXT_PAGE), EXT_NOTE);
  fs.writeFileSync(path.join(vault, TARGET_NOTE), '# Łódź\n\n- Notatka docelowa ąćęłńóśźż\n');

  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: `ext-approve-btn-${EXT_ID}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${EXT_ID}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);

  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 15_000);

  // 1. Start a 30s timer and verify banner persists across non-Extensions views and counts down.
  await app.control.call('command', { id: `ext.${EXT_ID}.start-long` });
  await app.waitFor({ objectName: 'shell-timer-banner' }, 15_000);
  const label = await app.find({ objectName: 'shell-timer-label' });
  assert.ok(label[0]?.text?.includes('Herbata żółwia'), `unexpected label: ${JSON.stringify(label)}`);
  assert.equal(await app.exists({ objectName: 'shell-timer-pause-btn' }), false);
  assert.equal(await app.exists({ objectName: 'shell-timer-add30-btn' }), false);

  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' }, 15_000);
  assert.equal(await app.exists({ objectName: 'shell-timer-banner' }), true);

  const firstTime = (await app.find({ objectName: 'shell-timer-countdown' }))[0]?.text ?? '';
  assert.notEqual(firstTime, '', 'shell-timer-countdown text should be readable via DOM bridge');
  await until(
    async () => {
      const nextTime = (await app.find({ objectName: 'shell-timer-countdown' }))[0]?.text ?? '';
      return nextTime !== '' && nextTime !== firstTime;
    },
    `timer countdown to advance from "${firstTime}"`,
    10_000,
  );

  // Stop directly from banner and confirm it disappears without firing the timer hook.
  await app.click({ objectName: 'shell-timer-stop-btn' });
  await app.waitFor({ objectName: 'shell-timer-banner', gone: true }, 15_000);

  // 2. Start a 2s timer and confirm it ends, shows the completion toast, and writes the hook log.
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ route: 'settings' }, 15_000);
  await app.control.call('command', { id: `ext.${EXT_ID}.start-short` });
  await app.waitFor({ objectName: 'shell-timer-banner' }, 15_000);

  await until(
    async () => (await app.read(TIMER_LOG)).includes('- Sesja ąćęłńóśźż (2s, late=false)'),
    'timer reaction line written to Minutnik-log.md',
    20_000,
  );
  assert.equal((await app.read(TIMER_LOG)).includes('Herbata żółwia'), false);
  await toastWith(app, 'Czas na przerwę żółć', 15_000);
  await app.waitFor({ objectName: 'shell-timer-banner', gone: true }, 15_000);

  // 3. `brulion.notify` genuinely delivers, records in notification center, and on headless
  // Linux (no OS notification daemon) displays a foreground toast with Polish diacritics.
  await app.control.call('command', { id: `ext.${EXT_ID}.send-notify` });
  await until(
    async () => (await app.read(NOTIFY_LOG)).includes('- ok=true why=nil'),
    'notify ok=true written to Notify-log.md',
    15_000,
  );
  if (process.platform === 'linux') {
    await toastWith(app, 'Treść powiadomienia ąćęłńóśźż', 15_000);
  }
  await app.click({ objectName: 'statusbar-notifications-btn' });
  await until(
    async () => (await app.find({ text: 'Treść powiadomienia ąćęłńóśźż' })).length > 0,
    'notification center entry with Polish diacritics',
    15_000,
  );

  await app.assertNoJsErrors();
});
