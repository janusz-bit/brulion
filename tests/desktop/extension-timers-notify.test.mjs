// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for persistent extension timers (`brulion.timer` / `brulion.stopTimer`),
// the global `ShellTimerBanner` countdown/stop across views, timer reaction writes to disk, and
// real `brulion.notify` delivery (foreground toast + notification center) with Polish diacritics.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const EXT_PAGE = 'Rozszerzenia/Minutnik i powiadomienia.md';
const EXT_ID = `page:${EXT_PAGE}`;
const TIMER_LOG = 'Minutnik-log.md';
const NOTIFY_LOG = 'Notify-log.md';
const TARGET_NOTE = 'Łódź.md';

const EXT_SOURCE = `---
tags: [extension]
permissions: [write]
---

Test minutnika i powiadomień rozszerzeń w uruchomionej aplikacji.

\`\`\`luau
brulion.on("timer", function(e)
    brulion.appendToPage("Minutnik-log", "- " .. e.label .. " (" .. tostring(e.seconds) .. "s, late=" .. tostring(e.late) .. ")")
end)

brulion.command("start-long", function()
    brulion.timer(30, { label = "Herbata żółwia", message = "Gotowa ąćęłńóśźż" })
    return "Start 30s"
end, { label = "Uruchom długi minutnik" })

brulion.command("stop-timer", function()
    brulion.stopTimer()
    return "Zatrzymano"
end, { label = "Zatrzymaj minutnik" })

brulion.command("start-short", function()
    brulion.timer(2, { label = "Sesja ąćęłńóśźż", message = "Czas na przerwę żółć" })
    return "Start 2s"
end, { label = "Uruchom krótki minutnik" })

brulion.command("notify-page", function()
    local ok, why = brulion.notify("Treść powiadomienia ąćęłńóśźż", { title = "Temat żółć", page = "Łódź" })
    brulion.appendToPage("Notify-log", "- ok=" .. tostring(ok) .. " why=" .. tostring(why))
    return if ok then "Wysłano" else "Odmowa: " .. tostring(why)
end, { label = "Wyślij powiadomienie" })
\`\`\`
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
  const extFile = path.join(vault, EXT_PAGE);
  fs.mkdirSync(path.dirname(extFile), { recursive: true });
  fs.writeFileSync(extFile, EXT_SOURCE);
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
  await app.control.call('command', { id: `ext.${EXT_ID}.notify-page` });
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
