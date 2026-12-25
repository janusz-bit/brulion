// SPDX-License-Identifier: MIT
//
// End-to-end tests of the real Brulion Android app on an emulator (docs/TAURI.md "Android
// end-to-end tests"): the BRULION_ANDROID_E2E=1 APK, driven through adb and its WebView's Chrome
// DevTools Protocol. The tests run in order and share one device: each builds on the state the
// previous one left (a fresh install's first run, then a notebook with entries).
//
//   BRULION_E2E_APK=dist-android-tauri/brulion-<ver>-x86_64-e2e.apk \
//   BRULION_E2E_SERIAL=emulator-5554 node --test --test-concurrency=1 'tests/android/*.test.mjs'
//
// Environment:
//   BRULION_E2E_SERIAL (or ANDROID_SERIAL)  device to drive (default: the only running emulator)
//   BRULION_E2E_APK      APK to install first (default: drive the installed app)
//   BRULION_E2E_OUT      screenshots and logs (default: dist-android-e2e/)
//   BRULION_E2E_PORT     local port for the forwarded DevTools socket (default: random 9300–9799)
//   BRULION_E2E_WINDOW_CHANGES  how often the window is made anew by the loop that does nothing
//                        else (default: 40; the nightly run: 500)

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Adb, PACKAGE, resolveSerial, sleep } from './lib/adb.mjs';
import { BrulionApp, tid, waitUntil } from './lib/app.mjs';
import { listTargets } from './lib/cdp.mjs';
import {
  buildPrivateFileProbe,
  findStartupIndexInDiagLogs,
  findStartupIndexInLogcat,
  formatColdStartDiagnostic,
  parsePrivateFileProbe,
  resolvePrivateShell,
  shellQuote,
} from './lib/index-cache.mjs';
import { grayBlocks, jpegsInPdf } from '../desktop/lib/jpeg.mjs';
import { navigateMobileDestination, runAndroidQaSweep } from './lib/sweep.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const OUT = path.resolve(process.env.BRULION_E2E_OUT || path.join(ROOT, 'dist-android-e2e'));

// Polish text with diacritics in everything typed or shared.
const ENTRY = 'Zażółć gęślą jaźń — notatka z emulatora';
const SHARED = 'Udostępniono: źdźbło, łódź i ćma nad Wisłą';

/** @type {BrulionApp} */
let app;
/** @type {Adb} */
let adb;

before(async () => {
  adb = new Adb(await resolveSerial());
  await adb.waitForBoot();
  app = new BrulionApp({
    adb,
    artifactsDir: OUT,
    port: process.env.BRULION_E2E_PORT ? Number(process.env.BRULION_E2E_PORT) : undefined,
  });
  await mkdir(OUT, { recursive: true });
  // Keep the screen on and portrait, and let animations not slow the checks down.
  await adb.shell('svc power stayon true');
  await adb.setRotation(0);
  await adb.shell('input keyevent KEYCODE_WAKEUP');
  await adb.shell('wm dismiss-keyguard').catch(() => {});
  if (process.env.BRULION_E2E_APK) {
    await app.install(path.resolve(process.env.BRULION_E2E_APK));
  }
  await adb.clearLogcat();
});

after(async () => {
  if (!adb) return;
  await app?.disconnect();
  const log = await adb.logcat().catch((e) => `logcat failed: ${e.message}`);
  await writeFile(path.join(OUT, 'logcat.txt'), log).catch(() => {});
  await adb.shell('wm size reset').catch(() => {});
  await adb.setRotation(0).catch(() => {});
});

/** A test that saves logcat and a device screenshot when it fails. */
function e2e(name, fn) {
  test(name, async (t) => {
    try {
      await fn(t);
    } catch (err) {
      await app?.saveFailureArtifacts(name).catch(() => {});
      throw err;
    }
  });
}

/** Today's journal page through the app's RPC (`journal.list` + `page.read`). */
async function todayPage() {
  const journal = await app.rpc('journal.list', { limit: 3 });
  const today = journal.days.find((d) => d.isToday);
  assert.ok(today, `journal.list has no day marked today: ${JSON.stringify(journal.days.map((d) => d.date))}`);
  return app.rpc('page.read', { pageId: today.pageId });
}

/**
 * Opens the "add a block" editor at the end of today's journal with a tap (on the "Add a block"
 * row, or on the editor when it is already open) and returns its selector.
 */
async function openAppendInput() {
  const today = tid('journal-day-today');
  await app.waitForSelector(today);
  const input = `${today} ${tid('outliner-append-input')}`;
  const trigger = `${today} ${tid('outliner-append-trigger')}`;
  await app.tap((await app.exists(trigger)) ? trigger : input);
  await app.waitForSelector(input);
  return input;
}

/** Types one block into today's journal with real input events and commits it with Enter. */
async function typeJournalBlock(text) {
  const input = await openAppendInput();
  await app.waitFor((sel) => document.activeElement === document.querySelector(sel), {
    args: [input],
    message: 'the new block to take focus',
  });
  await app.insertText(text);
  assert.equal(
    await app.evaluate((sel) => document.querySelector(sel)?.value, input),
    text,
    'the block editor holds what was typed',
  );
  await app.press('Enter');
}

/**
 * Reminder alarms the system's AlarmManager holds for the app (`dumpsys alarm`): those firing
 * ReminderReceiver's `…android.action.FIRE` (AlarmScheduler.kt), not e.g. the widgets' midnight
 * refresh. Each as `{ when }` (epoch ms the alarm was set for).
 */
async function reminderAlarms() {
  const lines = (await adb.shell('dumpsys alarm')).split('\n').map((line) => line.trim());
  const alarms = [];
  lines.forEach((line, i) => {
    const head = /^\w+ #\d+: Alarm\{\S+ type \d+ origWhen (\d+) .* (\S+)\}$/.exec(line);
    if (!head || head[2] !== PACKAGE) return;
    const tag = lines[i + 1] ?? '';
    if (new RegExp(`^tag=\\*w?alarm\\*:${PACKAGE.replaceAll('.', '\\.')}\\.android\\.action\\.FIRE$`).test(tag)) {
      alarms.push({ when: Number(head[1]), alarm: line, tag });
    }
  });
  return alarms;
}

function hasNoHorizontalOverflow() {
  return app.evaluate(() => {
    const el = document.documentElement;
    return { scrollWidth: el.scrollWidth, clientWidth: el.clientWidth, innerWidth: window.innerWidth };
  });
}

function readWebViewMarks() {
  return app.evaluate(() =>
    Object.fromEntries(
      ['boot', 'runtime', 'interactive'].map((name) => [
        name,
        Math.round(performance.getEntriesByName(`brulion:${name}`, 'mark')[0]?.startTime ?? -1),
      ]),
    ),
  );
}

/**
 * Reads the current start's `startup: index: …` line from logcat (scoped to `pid`), falling back
 * to the app's diagnostics log (`diag_get_logs`) through the WebView if the line did not reach
 * logcat.
 */
async function readStartupIndex(pid) {
  return waitUntil(
    async () => {
      const logcat = await adb.logcat().catch(() => '');
      const fromLogcat = findStartupIndexInLogcat(logcat, pid);
      if (fromLogcat) return { ...fromLogcat, source: 'logcat' };
      const diag = await app
        .evaluate(() =>
          window.__TAURI_INTERNALS__.invoke('diag_get_logs', {
            request: { search: 'startup: index:', limit: 20 },
          }),
        )
        .catch(() => null);
      const fromDiag = findStartupIndexInDiagLogs(diag);
      return fromDiag ? { ...fromDiag, source: 'diagnostics' } : null;
    },
    { timeoutMs: 15_000, message: `startup: index: line for pid ${pid}` },
  );
}

async function readAppDataDir() {
  const logs = await app.evaluate(() =>
    window.__TAURI_INTERNALS__.invoke('diag_get_logs', { request: { limit: 1 } }),
  );
  assert.ok(logs?.logDir, `diag_get_logs returned logDir: ${JSON.stringify(logs)}`);
  return path.posix.dirname(logs.logDir);
}

async function readDeviceStateLog() {
  const logs = await app.evaluate(() =>
    window.__TAURI_INTERNALS__.invoke('diag_get_logs', {
      request: { search: 'device state:', limit: 20 },
    }),
  );
  assert.ok(logs?.logDir, `diag_get_logs returned logDir: ${JSON.stringify(logs)}`);
  const appDataDir = path.posix.dirname(logs.logDir);
  const stateEntry = logs.entries?.findLast((e) => !e.earlier && e.message?.startsWith('device state: '));
  assert.ok(stateEntry, `expected "device state:" startup log entry in ${JSON.stringify(logs.entries)}`);
  return {
    appDataDir,
    resolvedStateDir: stateEntry.message.slice('device state: '.length),
  };
}

async function sendToBackground() {
  await adb.shell('input keyevent KEYCODE_HOME');
  await waitUntil(async () => !(await app.isForeground()), {
    timeoutMs: 15_000,
    message: 'KEYCODE_HOME to send the app to the background',
  });
}

async function measureColdStart(t, label, { emitDiagnostic = true } = {}) {
  await app.forceStop();
  assert.equal(await adb.pidOf(), null, 'the process is gone');
  const startedAt = Date.now();
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
  const journalMs = Date.now() - startedAt;
  const marks = await readWebViewMarks();
  assert.ok(marks.interactive >= 0, 'the WebView marks itself interactive');
  const index = await readStartupIndex(app.pid);
  const timing = formatColdStartDiagnostic({ label, journalMs, marks, index });
  if (emitDiagnostic) t.diagnostic(timing);
  console.log(`${timing} [source=${index.source}]`);
  return { journalMs, marks, index };
}

/** Whether the status bar over the app has the dark icons of a light window. */
async function lightBars() {
  const windows = (await adb.shell('dumpsys window windows')).split(/^ {2}Window #\d+ /m);
  const main = windows.find((w) => w.includes(`${PACKAGE}/${PACKAGE}.MainActivity}`) && !w.includes('EXITING'));
  assert.ok(main, 'dumpsys lists the app’s window');
  return /\bapr=.*LIGHT_STATUS_BARS/.test(main);
}

/** Taps "Allow" of Android's permission question, once it is up. */
async function tapAllow() {
  const button = await waitUntil(
    async () => {
      const dump = await adb.shell('uiautomator dump /sdcard/window.xml >/dev/null && cat /sdcard/window.xml');
      return /permission_allow_button"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/.exec(dump);
    },
    { timeoutMs: 30_000, message: 'Android’s question about notifications' },
  );
  const [left, top, right, bottom] = button.slice(1).map(Number);
  await adb.shell(`input tap ${Math.round((left + right) / 2)} ${Math.round((top + bottom) / 2)}`);
}

// --- tests ------------------------------------------------------------------------------------

e2e('first run: onboarding leads to a usable notebook', async () => {
  await app.clearData();
  await app.launch();

  // A fresh install opens the welcome wizard (web/src/views/IntroView.tsx).
  await app.waitForSelector(tid('intro-view'), { timeoutMs: 60_000 });
  await app.screenshot('intro-first-step');
  for (const step of ['language', 'look', 'permissions', 'notes']) {
    await app.waitForSelector(tid(`intro-step-${step}`));
    await app.tap(tid('intro-next-btn'));
  }
  await app.waitForGone(tid('intro-view'));

  // Then the start screen offers the default notebook folder (web/src/views/StartView.tsx).
  await app.waitForSelector(tid('start-view'));
  const folder = await app.evaluate((sel) => document.querySelector(sel)?.value, tid('start-folder-input'));
  assert.ok(folder, 'the start screen proposes a notebook folder');
  await app.screenshot('start-screen');
  await app.tap(tid('start-open-btn'));

  await app.waitForGone(tid('start-view'), { timeoutMs: 30_000 });
  await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 30_000 });
  const status = await app.rpc('vault.status');
  assert.equal(status.open, true, 'a notebook is open');
  assert.equal(status.path, folder, 'the notebook is the folder the start screen showed');
  await app.screenshot('journal-after-first-run');
});

e2e('a journal entry typed with real input shows and is saved to the notebook', async () => {
  await typeJournalBlock(ENTRY);
  await app.waitFor(
    (sel, text) => document.querySelector(sel)?.innerText.includes(text),
    { args: [tid('journal-day-today'), ENTRY], message: 'the entry in today’s journal' },
  );
  const page = await waitUntil(
    async () => {
      const p = await todayPage();
      return p.content.includes(ENTRY) ? p : null;
    },
    { timeoutMs: 15_000, message: 'the entry in today’s journal file' },
  );
  assert.match(page.content, new RegExp(`^- ${ENTRY}$`, 'm'), 'saved as one outliner block');
  await app.screenshot('journal-entry');
});

e2e('the entry survives a force-stop and relaunch', async (t) => {
  const before = await app.rpc('vault.status');
  await app.forceStop();
  assert.equal(await adb.pidOf(), null, 'the process is gone');
  const coldStart = Date.now();
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
  // Cold-start timing, recorded in the job log (docs/PERFORMANCE.md "Cold start"): from
  // `am start` to today's journal on screen, and the WebView's own marks (web/src/shell/startupTiming.ts).
  const journalMs = Date.now() - coldStart;
  const marks = await readWebViewMarks();
  const timing = formatColdStartDiagnostic({ journalMs, marks });
  t.diagnostic(timing);
  console.log(timing);
  assert.ok(marks.interactive >= 0, 'the WebView marks itself interactive');
  assert.equal(await app.exists(tid('intro-view')), false, 'no onboarding on the second launch');
  await app.waitFor((sel, text) => document.querySelector(sel)?.innerText.includes(text), {
    args: [tid('journal-day-today'), ENTRY],
    message: 'the entry after relaunch',
  });
  const after = await app.rpc('vault.status');
  assert.equal(after.path, before.path, 'the same notebook reopens');
  assert.ok((await todayPage()).content.includes(ENTRY), 'the file still holds the entry');
  await app.screenshot('entry-after-relaunch');
});

e2e('text shared into the app lands in today’s journal', async () => {
  await adb.shell(
    `am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT ${shellQuote(SHARED)} -n ${PACKAGE}/${PACKAGE}.android.ShareActivity`,
  );
  // ShareActivity hands the text to the running app, which shows its share sheet.
  await app.waitForSelector(tid('android-share-sheet'), { timeoutMs: 30_000 });
  const shown = await app.evaluate((sel) => {
    const el = document.querySelector(sel);
    return el ? (el.value ?? el.innerText) : null;
  }, tid('android-share-text'));
  assert.ok(shown?.includes(SHARED), `the share sheet shows the shared text (got ${JSON.stringify(shown)})`);
  await app.screenshot('share-sheet');
  await app.tap(tid('android-share-save'));
  await app.waitForGone(tid('android-share-sheet'));
  const page = await waitUntil(
    async () => {
      const p = await todayPage();
      return p.content.includes(SHARED) ? p : null;
    },
    { timeoutMs: 15_000, message: 'the shared text in today’s journal file' },
  );
  assert.ok(page.content.includes(ENTRY), 'the earlier entry is kept');
  await app.waitFor((sel, text) => document.querySelector(sel)?.innerText.includes(text), {
    args: [tid('journal-day-today'), SHARED],
    message: 'the shared text in today’s journal on screen',
  });
  await app.screenshot('shared-text-in-journal');
});

e2e('system Back closes an open sheet, then leaves the app from the root screen', async () => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  // Open a sheet: the share sheet with a second shared text.
  await adb.shell(
    `am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT ${shellQuote('Wstecz zamyka arkusz')} -n ${PACKAGE}/${PACKAGE}.android.ShareActivity`,
  );
  await app.waitForSelector(tid('android-share-sheet'), { timeoutMs: 30_000 });
  await app.screenshot('sheet-open-before-back');

  await app.systemBack();
  await app.waitForGone(tid('android-share-sheet'), { message: 'Back to close the share sheet' });
  assert.ok(await app.isForeground(), 'Back closed the sheet without leaving the app');
  assert.ok(await adb.pidOf(), 'the app is still running');
  assert.equal(
    (await todayPage()).content.includes('Wstecz zamyka arkusz'),
    false,
    'a dismissed share is not saved',
  );
  await app.screenshot('sheet-closed-by-back');

  // On the root screen (today's journal, nothing open) Back is the system's: the app goes away.
  await app.systemBack();
  await waitUntil(async () => !(await app.isForeground()), {
    timeoutMs: 10_000,
    message: 'Back on the root screen to leave the app',
  });
  await app.screenshot('after-back-from-root', { device: true });
  // Tauri's Android event loop exits after MainActivity finishes; wait briefly for teardown to
  // complete so the next test's launch does not race with a dying PID on API 34 emulators.
  await waitUntil(async () => (await adb.pidOf()) === null, {
    timeoutMs: 5_000,
    message: 'the exiting process to finish tearing down',
  }).catch(() => {});
});

e2e('a reminder typed into a block schedules a native alarm', async () => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  assert.deepEqual(await reminderAlarms(), [], 'no alarm is scheduled before the reminder exists');

  // A reminder an hour and a half ahead in the device's local time (docs/SYNTAX.md §6).
  const { when, at } = await app.evaluate(() => {
    const now = new Date();
    let d = new Date(now.getTime() + 90 * 60_000);
    if (d.getDate() !== now.getDate()) {
      d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 9, 0);
    }
    d.setSeconds(0, 0);
    const p = (n) => String(n).padStart(2, '0');
    return {
      when: `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`,
      at: d.getTime(),
    };
  });
  const reminder = `Zadzwonić do Łucji ⏰ ${when}`;
  await typeJournalBlock(reminder);
  await waitUntil(async () => (await todayPage()).content.includes(reminder), {
    timeoutMs: 15_000,
    message: 'the reminder block in the journal file',
  });
  const alarms = await waitUntil(
    async () => {
      const found = await reminderAlarms();
      return found.length > 0 ? found : null;
    },
    { timeoutMs: 30_000, message: `a reminder alarm (action.FIRE) of ${PACKAGE} in dumpsys alarm` },
  );
  await writeFile(path.join(OUT, 'dumpsys-alarm.txt'), JSON.stringify(alarms, null, 2));
  assert.ok(
    alarms.some((a) => a.when === at),
    `an alarm is set for ${when} (${at}); scheduled: ${alarms.map((a) => a.when).join(', ')}`,
  );
  await app.screenshot('reminder-scheduled');
});

e2e('browsing Calendar months keeps scheduled alarms, and Bases & Settings fit without overflow', async () => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  const alarmsBefore = await reminderAlarms();
  assert.ok(alarmsBefore.length > 0, 'the reminder alarm from the previous test is active');

  // Open Calendar from the mobile drawer and browse two months ahead.
  await app.tap(tid('mobile-avatar-btn'));
  await app.waitForSelector(tid('mobile-drawer'));
  await app.tap(`${tid('mobile-drawer')} [data-destination="calendar"]`);
  await app.waitForSelector(tid('calendar-view'));
  await app.tap(tid('calendar-next'));
  await sleep(300);
  await app.tap(tid('calendar-next'));
  await sleep(800);

  // Moving the Calendar view cursor must NEVER clear AlarmManager alarms for today's reminders.
  const alarmsAfter = await reminderAlarms();
  assert.ok(
    alarmsAfter.some((a) => alarmsBefore.some((b) => b.when === a.when)),
    `browsing Calendar months wiped scheduled alarms! before=${JSON.stringify(alarmsBefore)} after=${JSON.stringify(alarmsAfter)}`,
  );

  // Navigate to Bases and verify zero horizontal overflow on Android phone width.
  await app.tap(tid('mobile-back-btn'));
  await app.waitForSelector(tid('journal-day-today'));
  await app.tap(tid('mobile-avatar-btn'));
  await app.waitForSelector(tid('mobile-drawer'));
  await app.tap(`${tid('mobile-drawer')} [data-destination="bases"]`);
  await app.waitForSelector(tid('bases-view'));
  await sleep(300);
  const basesOverflow = await hasNoHorizontalOverflow();
  assert.ok(
    basesOverflow.scrollWidth <= basesOverflow.clientWidth,
    `Bases view overflows on Android: ${JSON.stringify(basesOverflow)}`,
  );
  await app.screenshot('bases-android');

  // Return cleanly to root Journal via Back so subsequent tests start on Journal.
  await app.systemBack();
  await app.waitForSelector(tid('journal-day-today'));
});

e2e('touch long-press drag moves a Bases board card and reschedules a Calendar task', async () => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));

  // Helper: trusted CDP touch long-press (> 350ms) and smooth drag between CSS viewport points.
  async function touchLongPressDrag(from, to) {
    await app.cdp.send('Input.dispatchTouchEvent', {
      type: 'touchStart',
      touchPoints: [{ x: from.x, y: from.y, radiusX: 6, radiusY: 6, force: 1, id: 1 }],
    });
    await sleep(430);
    const steps = 10;
    for (let i = 1; i <= steps; i += 1) {
      const ratio = i / steps;
      await app.cdp.send('Input.dispatchTouchEvent', {
        type: 'touchMove',
        touchPoints: [
          {
            x: from.x + (to.x - from.x) * ratio,
            y: from.y + (to.y - from.y) * ratio,
            radiusX: 6,
            radiusY: 6,
            force: 1,
            id: 1,
          },
        ],
      });
      await sleep(22);
    }
    await app.cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await sleep(200);
  }

  // Seed two Polish notes, a Kanban .base, and a task in the current month.
  const todayRes = await app.rpc('calendar.range', { start: '2020-01-01', end: '2020-01-02' });
  const [yr, mo, dy] = todayRes.today.split('-').map(Number);
  const pad2 = (n) => String(n).padStart(2, '0');
  const fromDate = `${yr}-${pad2(mo)}-${pad2(dy <= 15 ? 10 : 12)}`;
  const toDate = `${yr}-${pad2(mo)}-${pad2(dy <= 15 ? 12 : 14)}`;

  const cardNote = await app.rpc('page.create', { title: 'Zażółć karta' });
  await app.rpc('page.setProperty', {
    pageId: cardNote.id,
    key: 'tags',
    value: 'androiddnd',
    valueType: 'tags',
  });
  await app.rpc('bases.save', { rowPageId: cardNote.id, property: 'status', value: 'Do zrobienia' });

  const peerNote = await app.rpc('page.create', { title: 'Druga karta' });
  await app.rpc('page.setProperty', {
    pageId: peerNote.id,
    key: 'tags',
    value: 'androiddnd',
    valueType: 'tags',
  });
  await app.rpc('bases.save', { rowPageId: peerNote.id, property: 'status', value: 'W trakcie' });

  await app.rpc('bases.save', {
    path: 'AndroidDnd.base',
    yaml: [
      'filters:',
      '  and:',
      '    - file.hasTag("androiddnd")',
      'views:',
      '  - type: kanban',
      '    name: Tablica',
      '    groupBy: status',
      '    groupOrder:',
      '      - Do zrobienia',
      '      - W trakcie',
      '    order:',
      '      - file.name',
      '      - note.status',
      '',
    ].join('\n'),
  });

  await app.rpc('tasks.add', {
    text: 'Przenieść zadanie na Androidzie',
    due: fromDate,
    journalDate: fromDate,
  });

  // 1. Open Bases, select AndroidDnd.base, and touch-drag the card across columns.
  await app.tap(tid('mobile-avatar-btn'));
  await app.waitForSelector(tid('mobile-drawer'));
  await app.tap(`${tid('mobile-drawer')} [data-destination="bases"]`);
  await app.waitForSelector(tid('bases-view'));

  await app.evaluate(() => {
    const sel = document.querySelector('select.bases-select');
    if (sel) {
      sel.value = 'AndroidDnd.base';
      sel.dispatchEvent(new Event('change', { bubbles: true }));
    }
  });
  const cardSel = tid(`base-board-card-${cardNote.id}`);
  const colDoingSel = tid('base-board-col-W trakcie');
  await app.waitForSelector(cardSel);
  assert.equal(
    await app.evaluate((sel) => document.querySelector(sel)?.getAttribute('draggable'), cardSel),
    null,
    'Bases board card does not rely on HTML5 draggable',
  );

  const boardCoords = await app.evaluate((cSel, dSel) => {
    const board = document.querySelector('[data-testid="base-board-view"]');
    const card = document.querySelector(cSel);
    const col = document.querySelector(dSel);
    if (!board || !card || !col) return null;
    card.scrollIntoView({ block: 'center', inline: 'nearest' });
    const br = board.getBoundingClientRect();
    const cr = card.getBoundingClientRect();
    const dr = col.getBoundingClientRect();
    const maxVisibleBoardX = Math.min(br.right - 12, window.innerWidth - 12);
    return {
      from: { x: cr.left + cr.width / 2, y: cr.top + Math.min(28, cr.height / 2) },
      to: {
        x: Math.max(dr.left + 12, Math.min(dr.left + dr.width / 2, maxVisibleBoardX)),
        y: Math.max(br.top + 16, Math.min(dr.top + 80, window.innerHeight - 80)),
      },
    };
  }, cardSel, colDoingSel);
  assert.ok(boardCoords, 'resolved card and destination column boxes');

  await touchLongPressDrag(boardCoords.from, boardCoords.to);
  await app.waitFor(
    (dSel, cSel) => Boolean(document.querySelector(`${dSel} ${cSel}`)),
    { args: [colDoingSel, cardSel], message: 'card to move into W trakcie column via touch drag' },
  );
  await app.screenshot('bases-touch-dnd');

  // Undo restores card back into Do zrobienia and dismisses its toast.
  await app.tap('.b-toast-stack .b-toast:last-of-type button.b-btn--ghost');
  await app.waitFor(
    (tSel, cSel) => Boolean(document.querySelector(`${tSel} ${cSel}`)),
    {
      args: [tid('base-board-col-Do zrobienia'), cardSel],
      message: 'card to return to Do zrobienia after Undo',
    },
  );
  await app.waitFor(
    () => !document.querySelector('.b-toast-stack button.b-btn--ghost'),
    { message: 'Bases undo toast to dismiss after tapping Undo' },
  );

  // 2. Open Calendar and touch-drag task row from day panel onto another day cell in Month grid.
  await app.tap(tid('mobile-back-btn'));
  await app.waitForSelector(tid('journal-day-today'));
  await app.tap(tid('mobile-avatar-btn'));
  await app.waitForSelector(tid('mobile-drawer'));
  await app.tap(`${tid('mobile-drawer')} [data-destination="calendar"]`);
  await app.waitForSelector(tid('calendar-view'));
  // The Calendar opens on the day it was left on, and the test before this one left it two months
  // ahead: the task is in today's month.
  await app.tap(tid('calendar-today-btn'));

  await app.tap(`.calendar-cell[data-date="${fromDate}"]`);
  await app.waitFor(
    () => document.querySelector('[data-testid="calendar-day-panel"]')?.innerText.includes('Przenieść zadanie na Androidzie'),
    { message: 'seeded task visible in mobile calendar day panel' },
  );

  const calCoords = await app.evaluate((dstDate) => {
    const grid = document.querySelector('[data-testid="calendar-grid"]');
    grid?.scrollIntoView({ block: 'start' });
    const row = Array.from(document.querySelectorAll('[data-testid="calendar-day-panel"] button.sheet-row')).find(
      (el) => el.textContent?.includes('Przenieść zadanie na Androidzie'),
    );
    const dst = document.querySelector(`.calendar-cell[data-date="${dstDate}"]`);
    if (!row || !dst) return null;
    const rr = row.getBoundingClientRect();
    const dr = dst.getBoundingClientRect();
    return {
      from: { x: rr.left + rr.width / 2, y: rr.top + rr.height / 2 },
      to: { x: dr.left + dr.width / 2, y: dr.top + dr.height / 2 },
    };
  }, toDate);
  assert.ok(calCoords, 'resolved mobile day-panel row and target month cell');

  await touchLongPressDrag(calCoords.from, calCoords.to);
  await waitUntil(
    async () => {
      const range = await app.rpc('calendar.range', { start: toDate, end: toDate });
      return range.items.some((it) => it.title.includes('Przenieść zadanie na Androidzie'));
    },
    { timeoutMs: 15_000, message: `calendar task to reschedule to ${toDate}` },
  );
  await app.screenshot('calendar-touch-dnd');

  // Undo restores task to original date and dismisses its toast.
  await app.tap('.b-toast-stack .b-toast:last-of-type button.b-btn--ghost');
  await waitUntil(
    async () => {
      const range = await app.rpc('calendar.range', { start: fromDate, end: fromDate });
      return range.items.some((it) => it.title.includes('Przenieść zadanie na Androidzie'));
    },
    { timeoutMs: 15_000, message: `calendar task to restore to ${fromDate} after Undo` },
  );
  await app.waitFor(
    () => !document.querySelector('.b-toast-stack button.b-btn--ghost'),
    { message: 'Calendar undo toast to dismiss after tapping Undo' },
  );

  // Return cleanly to Journal for subsequent tests.
  await app.systemBack();
  await app.waitForSelector(tid('journal-day-today'));
});

e2e('rotation and window size changes keep the page usable', async () => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  // Leave the block editor (Escape), so no on-screen keyboard or editing toolbar takes the screen.
  if (await app.evaluate(() => document.activeElement?.tagName === 'TEXTAREA')) {
    await app.press('Escape');
    await app.waitFor(() => document.activeElement?.tagName !== 'TEXTAREA', {
      message: 'the block editor to close on Escape',
    });
  }
  const portrait = await hasNoHorizontalOverflow();
  assert.ok(portrait.scrollWidth <= portrait.clientWidth, `portrait overflows: ${JSON.stringify(portrait)}`);

  try {
    await adb.setRotation(1);
    await app.waitFor(() => window.innerWidth > window.innerHeight, {
      timeoutMs: 20_000,
      message: 'the page to turn to landscape',
    });
    await sleep(500);
    const landscape = await hasNoHorizontalOverflow();
    assert.ok(
      (await app.evaluate(() => window.innerHeight)) >= 250,
      'the landscape page keeps a usable height',
    );
    assert.ok(landscape.scrollWidth <= landscape.clientWidth, `landscape overflows: ${JSON.stringify(landscape)}`);
    await app.waitFor((sel, text) => document.querySelector(sel)?.innerText.includes(text), {
      args: [tid('journal-day-today'), ENTRY],
      message: 'the entry in landscape',
    });
    await app.screenshot('landscape');
  } finally {
    await adb.setRotation(0);
  }
  await app.waitFor(() => window.innerWidth < window.innerHeight, { message: 'portrait again' });

  for (const [name, size] of [
    ['narrow', '720x1600'],
    ['wide', '1800x1400'],
  ]) {
    try {
      const before = await app.evaluate(() => window.innerWidth);
      await adb.shell(`wm size ${size}`);
      await app.waitFor((w) => window.innerWidth !== w, {
        args: [before],
        timeoutMs: 20_000,
        message: `the page to follow wm size ${size}`,
      });
      await sleep(500);
      const metrics = await hasNoHorizontalOverflow();
      assert.ok(metrics.scrollWidth <= metrics.clientWidth, `${name} (${size}) overflows: ${JSON.stringify(metrics)}`);
      // Still usable: a tap still opens a new block for typing.
      await openAppendInput();
      await app.screenshot(`size-${name}`);
      await app.press('Escape');
    } finally {
      await adb.shell('wm size reset');
    }
  }
});

e2e('the page goes on through a change of font and display size, and works in a window made anew', async () => {
  // MainActivity handles the font and the display size itself. After another change, such as the
  // navigation mode, Android destroys it and makes a new one: the app goes on in the same process
  // with the page loaded in a new WebView.
  const threeButtons = 'com.android.internal.systemui.navbar.threebutton';
  const gestures = 'com.android.internal.systemui.navbar.gestural';
  const overlays = await adb.shell('cmd overlay list');
  const oldNavigation = overlays.includes(`[x] ${gestures}`) ? gestures : threeButtons;
  const newNavigation = oldNavigation === gestures ? threeButtons : gestures;
  const useNavigation = (overlay) => adb.shell(`cmd overlay enable-exclusive --category ${overlay}`);
  const density = Number(/density: (\d+)/.exec(await adb.shell('wm density'))[1]);
  const notifications = `${PACKAGE} android.permission.POST_NOTIFICATIONS`;

  /** The insets, once the page is laid out at the width of its window. */
  const insets = async () => {
    const all = await app.waitFor(
      () => {
        const now = window.__BRULION_ANDROID_INSETS__;
        return now && !now.imeAnimating && Math.abs(now.windowWidth - window.innerWidth) <= 1 ? now : null;
      },
      { message: 'the page to have the width of its window' },
    );
    const css = await app.evaluate(() => {
      const style = getComputedStyle(document.documentElement);
      return ['top', 'bottom'].map((side) => style.getPropertyValue(`--brulion-safe-${side}`).trim());
    });
    assert.deepEqual(css, [`${all.safeTop}px`, `${all.safeBottom}px`]);
    return all;
  };
  const checkBack = async () => {
    await adb.shell(
      `am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT ${shellQuote('Wstecz w nowym oknie')} -n ${PACKAGE}/${PACKAGE}.android.ShareActivity`,
    );
    await app.waitForSelector(tid('android-share-sheet'), { timeoutMs: 30_000 });
    await app.screenshot('new-window-share-sheet');
    await app.systemBack();
    await app.waitForGone(tid('android-share-sheet'), { message: 'Back to close the sheet in the new window' });
    assert.ok(await app.isForeground(), 'Back closed the sheet without leaving the app');
  };

  // Revoking a permission ends the process, so before the start; the flags make Android ask again.
  await app.disconnect();
  await adb.shell(`pm revoke ${notifications}`);
  await adb.shell(`pm clear-permission-flags ${notifications} user-set user-fixed`);
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  const pid = app.pid;
  const width = (await insets()).windowWidth;
  const journalBefore = await todayPage();
  // The dark theme on a light system: a new window starts with the system's light bars.
  const { themeMode } = await app.rpc('app.bootstrap');
  await app.rpc('theme.setAppearance', { themeMode: 'light', dark: false });
  await waitUntil(lightBars, { message: 'dark icons on the bars of the light theme' });
  await app.rpc('theme.setAppearance', { themeMode: 'dark', dark: true });
  await waitUntil(async () => !(await lightBars()), { message: 'light icons on the bars of the dark theme' });

  try {
    const typed = 'Wpisane przed zmianami — zażółć gęślą jaźń';
    const input = await openAppendInput();
    await app.waitFor((sel) => document.activeElement === document.querySelector(sel), { args: [input] });
    await app.insertText(typed);
    await app.evaluate(() => {
      window.__brulionOldWindow = true;
    });
    const stillTyping = () =>
      app.evaluate((sel) => {
        const editor = document.querySelector(sel);
        return {
          samePage: window.__brulionOldWindow === true,
          typed: editor?.value,
          focused: !!editor && document.activeElement === editor,
        };
      }, input);
    for (const [name, change, done] of [
      ['font-size', 'settings put system font_scale 1.15', (now) => now.fontScale === 1.15],
      ['larger-display', `wm density ${Math.round(density * 1.15)}`, (now) => now.windowWidth < width],
      ['smaller-display', `wm density ${Math.round(density * 0.85)}`, (now) => now.windowWidth > width],
    ]) {
      await adb.shell(change);
      const now = await waitUntil(
        async () => {
          const all = await insets();
          return done(all) ? all : null;
        },
        { message: `the page to follow the change (${name})` },
      );
      assert.ok(now.safeTop > 0, `the page keeps off the status bar: ${JSON.stringify(now)}`);
      assert.deepEqual(await stillTyping(), { samePage: true, typed, focused: true }, name);
      assert.equal(await lightBars(), false, 'the bars keep the colours of the dark theme');
      await app.screenshot(`same-window-${name}`, { device: true });
    }

    await useNavigation(newNavigation);
    await app.waitFor(() => !window.__brulionOldWindow && !!window.__TAURI_INTERNALS__, {
      timeoutMs: 30_000,
      message: 'a new window after a change of the navigation mode',
    });
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 30_000 });
    assert.equal(await adb.pidOf(), pid, 'the app went on in the same process');
    await app.waitFor((sel, text) => document.querySelector(sel)?.innerText.includes(text), {
      args: [tid('journal-day-today'), typed],
      message: 'what was typed before the change',
    });
    assert.ok((await todayPage()).content.includes(typed), 'what was typed is in the file');
    assert.equal(await lightBars(), false, 'the bars keep the colours of the dark theme');
    await checkBack();
    await app.screenshot('new-window', { device: true });
    await waitUntil(async () => (await listTargets(app.port)).filter((t) => t.type === 'page').length === 1, {
      message: 'the page of the old window to end',
    });

    // The plugin's background work goes on as well.
    await app.evaluate(() =>
      window.__TAURI_INTERNALS__.invoke('plugin:brulion-android|native_spell_check', {
        language: 'pl',
        text: 'zażółć',
      }),
    );

    // A permission question needs an activity on the screen, and its answer a page that waits.
    await app.evaluate(() => {
      window.__brulionAnswer = null;
      void window.__TAURI_INTERNALS__
        .invoke('plugin:brulion-android|request_notification_permission')
        .then((answer) => {
          window.__brulionAnswer = answer;
        });
    });
    await tapAllow();
    const answer = await app.waitFor(() => window.__brulionAnswer, { message: 'the answer to the question' });
    assert.deepEqual(answer, { granted: true });

    const madeAnew = await insets();
    assert.ok(madeAnew.safeTop > 0 && madeAnew.safeBottom > 0, `the page keeps off the bars: ${JSON.stringify(madeAnew)}`);
    await app.forceStop();
    await app.launch();
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
    assert.deepEqual(madeAnew, await insets(), 'the insets are those of a fresh start');

    // A cell of a table and the title of a page are kept as well, each through a change of its own.
    const table = await app.rpc('page.create', { title: 'Żółta tabela' });
    await app.rpc('page.write', {
      pageId: table.id,
      content: '- | Rzecz | Ile |\n  | --- | --- |\n  | Kawa | 12 |\n',
    });
    const typeAndChange = async (field, tapped, text, overlay) => {
      const opened = await navigateMobileDestination(
        app,
        { id: 'page', reach: 'drawer-page', testid: 'page-mobile-top-row' },
        { adb, seededPageTitle: 'Żółta tabela' },
      );
      assert.ok(opened, 'the note with the table is open');
      await app.waitFor((title) => document.querySelector('.page-title-input')?.value === title, {
        args: ['Żółta tabela'],
        message: 'the title of the note with the table',
      });
      await app.tap(tapped);
      await app.waitFor((sel) => document.activeElement === document.querySelector(sel), {
        args: [field],
        message: `${field} to take the focus`,
      });
      await app.insertText(text);
      const value = await app.evaluate((sel) => {
        window.__brulionOldWindow = true;
        return document.querySelector(sel).value;
      }, field);
      assert.ok(value.includes(text), `the field holds what was typed: ${value}`);
      await useNavigation(overlay);
      await app.waitFor(() => !window.__brulionOldWindow && !!window.__TAURI_INTERNALS__, {
        timeoutMs: 30_000,
        message: 'a new window after a change of the navigation mode',
      });
      return value;
    };
    const cellIsIn = (content, value) =>
      content.split('\n').some((line) => /\|\s*Kawa\s*\|\s*(.*?)\s*\|/.exec(line)?.[1] === value);
    const cell = await typeAndChange(
      tid('itable-cell-input'),
      tid('itable-cell-0-1'),
      'łyżek',
      oldNavigation,
    );
    await waitUntil(
      async () => cellIsIn((await app.rpc('page.read', { pageId: table.id })).content, cell),
      { message: `the cell typed before the change (${cell}) to be in the file` },
    );
    const title = await typeAndChange('.page-title-input', '.page-title-input', 'Zmiana', newNavigation);
    const renamed = await waitUntil(
      () => app.rpc('page.read', { pageId: table.id.replace('Żółta tabela', title) }),
      { message: `the title typed before the change (${title}) to be the name of the file` },
    );
    assert.ok(cellIsIn(renamed.content, cell), `the note under its new name is whole: ${renamed.content}`);
    await app.rpc('page.delete', { pageId: renamed.id });

    // Shared text meets a change: with the app in the background Android makes the window anew when
    // the share brings it back.
    await app.evaluate(() => {
      window.__brulionOldWindow = true;
    });
    await sendToBackground();
    await useNavigation(oldNavigation);
    await adb.shell(
      `am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT ${shellQuote(SHARED)} -n ${PACKAGE}/${PACKAGE}.android.ShareActivity`,
    );
    await app.waitFor((sel) => !window.__brulionOldWindow && !!document.querySelector(sel), {
      args: [tid('android-share-sheet')],
      timeoutMs: 30_000,
      message: 'the shared text in the new window',
    });
    await app.systemBack();
    await app.waitForGone(tid('android-share-sheet'));
  } finally {
    await app.forceStop();
    await adb.shell('settings put system font_scale 1.0');
    await adb.shell('wm density reset');
    await useNavigation(oldNavigation);
    await app.launch();
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
    // The sweep below counts the journal's blocks.
    await app.rpc('page.write', { pageId: journalBefore.id, content: journalBefore.content });
    await app.rpc('theme.setAppearance', { themeMode, dark: themeMode === 'dark' });
  }
});

e2e('a window made anew again and again while the page keeps asking never hangs the app', async (t) => {
  // wry hands the answers to the page's calls to Android's main thread, and making or ending a
  // window hands over more, from the main thread itself: with wry's own queue of eight messages it
  // could wait for itself for good (docs/ANDROID.md "The copy of wry"). MainActivity takes a change
  // of the font and the display size in by itself; after a change of the weight of all text
  // (Android's "Bold text") Android makes the window anew.
  const pairs = Math.ceil(Number(process.env.BRULION_E2E_WINDOW_CHANGES || 40) / 2);
  assert.ok(pairs > 0, 'BRULION_E2E_WINDOW_CHANGES is a number of changes');
  const weights = [100, 200, 300];
  const weigh = (n) => `settings put secure font_weight_adjustment ${weights[n % weights.length]}`;
  /** Leaves twelve questions in the air until the page goes. */
  const keepAsking = () =>
    app.evaluate(() => {
      window.__brulionOldWindow = true;
      const ask = () => {
        const again = () => setTimeout(ask, 0);
        window.__TAURI_INTERNALS__.invoke('rpc', { method: 'app.bootstrap', params: {} }).then(again, again);
      };
      for (let i = 0; i < 12; i += 1) ask();
    });

  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  const pid = app.pid;
  const started = Date.now();
  let slowest = 0;
  try {
    for (let pair = 0; pair < pairs; pair += 1) {
      await keepAsking();
      const changed = Date.now();
      // The second change meets the window the first one is making.
      await adb.shell(`${weigh(2 * pair)}; sleep 0.${pair % 5}; ${weigh(2 * pair + 1)}`);
      await app.waitFor(
        async () =>
          !window.__brulionOldWindow &&
          !!window.__TAURI_INTERNALS__ &&
          !!(await window.__TAURI_INTERNALS__.invoke('rpc', { method: 'app.bootstrap', params: {} })),
        { timeoutMs: 45_000, message: `an answer in the new window after ${2 * (pair + 1)} changes` },
      );
      slowest = Math.max(slowest, Date.now() - changed);
    }
    assert.equal(await adb.pidOf(), pid, 'the app went on in the same process');
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 30_000 });
    t.diagnostic(
      `${2 * pairs} changes in ${Math.round((Date.now() - started) / 1000)} s; the slowest answer after ${slowest} ms`,
    );
  } finally {
    await app.forceStop();
    await adb.shell('settings delete secure font_weight_adjustment');
    await app.launch();
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
  }
});

e2e("every cold start has Android's font size, and the zoom set in Brulion multiplies it", async () => {
  // Both go into the root font size, the plugin's part and the page's, in either order at a start.
  const rootSize = () =>
    app.evaluate(() => Number(Number.parseFloat(getComputedStyle(document.documentElement).fontSize).toFixed(2)));
  const coldStart = async () => {
    await app.forceStop();
    await app.launch();
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
    await app.waitFor(() => window.__BRULION_ANDROID_INSETS__?.fontScale === 1.15, {
      message: "the plugin's report of the font size 1.15",
    });
    return rootSize();
  };
  const sizeWithKeyboard = async () => {
    await openAppendInput();
    await app.waitFor(
      () => {
        const now = window.__BRULION_ANDROID_INSETS__;
        return now.imeVisible && !now.imeAnimating;
      },
      { message: 'the keyboard to be up' },
    );
    const size = await rootSize();
    await app.press('Escape');
    return size;
  };

  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  const { themeMode } = await app.rpc('app.bootstrap');
  // The emulator has a hardware keyboard: Android shows its own beside it only when told to.
  const withHardKeyboard = 'secure show_ime_with_hard_keyboard';
  const shownBefore = (await adb.shell(`settings get ${withHardKeyboard}`)).trim();
  try {
    await adb.shell(`settings put ${withHardKeyboard} 1`);
    await adb.shell('settings put system font_scale 1.15');
    const starts = [];
    for (let start = 0; start < 12; start += 1) {
      starts.push(await coldStart());
    }
    assert.deepEqual(starts, Array(12).fill(18.4), 'the root font size (px) of 12 cold starts');
    assert.equal(await sizeWithKeyboard(), 18.4, 'the keyboard leaves it as it is');
    await app.screenshot('font-size-115');

    await navigateMobileDestination(
      app,
      { id: 'settings', reach: 'drawer-settings', testid: 'settings-view' },
      { adb },
    );
    await app.tap(tid('settings-nav-appearance'));
    await app.tapSlider(tid('settings-font-scale-slider'), 1.1);
    const zoomedAt = Date.now();
    assert.equal(await rootSize(), 20.24, 'the zoom of 110% times 1.15');
    await app.screenshot('font-size-115-zoom-110');
    for (const mode of ['light', 'dark']) {
      await app.rpc('theme.setAppearance', { themeMode: mode, dark: mode === 'dark' });
      await waitUntil(async () => (await lightBars()) === (mode === 'light'), {
        message: `the bars of the ${mode} theme`,
      });
      assert.equal(await rootSize(), 20.24, `the zoom in the ${mode} theme`);
    }

    // Chromium writes localStorage to the disk 5 s after a change, and about once a minute at most.
    await sleep(Math.max(0, zoomedAt + 75_000 - Date.now()));
    assert.equal(await coldStart(), 20.24, 'the zoom after a restart');
    assert.equal(await sizeWithKeyboard(), 20.24, 'the zoom with the keyboard up');
  } finally {
    await adb.shell('settings put system font_scale 1.0');
    await adb.shell(
      /^\d+$/.test(shownBefore)
        ? `settings put ${withHardKeyboard} ${shownBefore}`
        : `settings delete ${withHardKeyboard}`,
    );
    await app.removeStored('brulion.fontScale');
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
    await app.rpc('theme.setAppearance', { themeMode, dark: themeMode === 'dark' });
  }
});

e2e('what is typed is in the note when the app is left with Home, and its field stays open', async (t) => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  const journalBefore = await todayPage();
  const file = `${(await app.rpc('vault.status')).path}/${journalBefore.id}`;
  // The file is read past the app, which is in the background or gone. (`adb root`, where that is
  // the only way to the notebook, drops the forwarded port: no session is open while it is tried.)
  await app.disconnect();
  const files = await resolvePrivateShell(adb, path.posix.dirname(file));
  const linesWith = async (text) =>
    (await files.run(`cat ${shellQuote(file)}`)).split('\n').filter((line) => line.includes(text));
  const waitForLine = async (text, expected) => {
    let lines = [];
    await waitUntil(
      async () => {
        lines = await linesWith(text);
        return lines.join('\n') === expected;
      },
      { timeoutMs: 15_000, message: `"${expected}" once in ${file}` },
    ).catch((err) => {
      throw new Error(`${err.message}; there is ${JSON.stringify(lines)}`, { cause: err });
    });
  };

  try {
    await app.launch();
    const input = await openAppendInput();
    await app.waitFor((sel) => document.activeElement === document.querySelector(sel), { args: [input] });
    // (The note reads it without "TODO": typed on, the mark must not be there twice.)
    const typed = 'TODO Wpisane przed wyjściem — zażółć gęślą jaźń!';
    // Android's keyboard takes hold of the word the caret touches, and text put in by DevTools then
    // takes that word's place. So the caret stands in no word: before the dash, and after the "!".
    const caret = typed.indexOf('—');
    const type = async (text, whole) => {
      await app.insertText(text);
      assert.equal(await app.evaluate((sel) => document.querySelector(sel)?.value, input), whole);
    };
    await type(typed, typed);
    await app.evaluate((sel, at) => {
      document.querySelector(sel).setSelectionRange(at, at);
      const seen = (window.__brulionHome = []);
      const note = (name) => seen.push(`${name} (${document.visibilityState})`);
      window.addEventListener('blur', () => note('window blur'));
      document.addEventListener('focusout', () => note('focusout'), true);
      document.addEventListener('visibilitychange', () => note('visibilitychange'));
    }, input, caret);

    await sendToBackground();
    await waitForLine('Wpisane przed wyjściem', `- ${typed}`);
    await app.launch();
    const back = await app.waitFor(
      (sel) => {
        if (document.visibilityState !== 'visible') return null;
        const field = document.querySelector(sel);
        return {
          events: window.__brulionHome ?? 'another page',
          text: field?.value,
          focused: !!field && document.activeElement === field,
          caret: [field?.selectionStart, field?.selectionEnd],
        };
      },
      { args: [input], message: 'the page to be on the screen again' },
    );
    // Whether Home sends `blur` and `visibilitychange` is Android's and the WebView's choice.
    const events = `Home and back: ${JSON.stringify(back.events)}`;
    t.diagnostic(events);
    console.log(events);
    await app.screenshot('field-after-home');
    assert.deepEqual(
      { text: back.text, focused: back.focused, caret: back.caret },
      { text: typed, focused: true, caret: [caret, caret] },
      `the field is open as it was left (${events})`,
    );

    // Typed on: the same block, and Android ends the app before it is opened again.
    const more = `${typed} i źdźbło`;
    await app.evaluate((sel) => {
      const field = document.querySelector(sel);
      field.setSelectionRange(field.value.length, field.value.length);
    }, input);
    await type(' i źdźbło', more);
    await sendToBackground();
    await waitForLine('Wpisane przed wyjściem', `- ${more}`);
    await app.disconnect();
    // (`am kill` ends only an app Android counts as being in the background, a moment after Home.)
    await waitUntil(
      async () => {
        await adb.shell(`am kill ${PACKAGE}`);
        return (await adb.pidOf()) === null;
      },
      { timeoutMs: 60_000, intervalMs: 1_000, message: 'am kill to end the app in the background' },
    );
    await app.launch();
    await app.waitFor((sel, text) => document.querySelector(sel)?.innerText.includes(text), {
      args: [tid('journal-day-today'), more.replace('TODO ', '')],
      timeoutMs: 60_000,
      message: 'the text typed before the app was ended',
    });
    assert.deepEqual(await linesWith('Wpisane przed wyjściem'), [`- ${more}`], 'the text is there once');
    await app.screenshot('text-after-home-and-kill');
  } finally {
    // The sweep below counts the journal's blocks.
    await app.forceStop();
    await app.launch();
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
    await app.rpc('page.write', { pageId: journalBefore.id, content: journalBefore.content });
    await app.disconnect();
    await files.cleanup();
  }
});

/** 64-bit FNV-1a lowercase hex digest (matches `brulion_text::fnv1a64_hex`). */
function fnv1a64Hex(text) {
  let hash = 0xcbf29ce484222325n;
  for (const b of Buffer.from(text, 'utf8')) {
    hash ^= BigInt(b);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return hash.toString(16).padStart(16, '0');
}

e2e('opening a notebook adopts legacy .brulion/state into private app storage', async () => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'));
  const prevStatus = await app.rpc('vault.status');
  const prevVault = prevStatus.path;

  const legacyVault = '/storage/emulated/0/BrulionLegacyStateE2E';
  const legacyStateDir = `${legacyVault}/.brulion/state`;
  const noteName = 'Żółw.md';
  const legacySnapshotText = '- Poprzednia wersja: zażółć gęślą jaźń ąćęłńóśźż\n';
  const currentNoteText = '- Bieżąca wersja: źdźbło i łąka ąćęłńóśźż\n';
  const updatedNoteText = '- Trzecia wersja: zapisana na Androidzie ąćęłńóśźż\n';
  const snapshotTime = Date.now() - 3_600_000;
  const snapshotId = `${snapshotTime.toString(36)}-0001abcd`;
  const indexSha1 = createHash('sha1').update(noteName, 'utf8').digest('hex');
  const legacyIndexJson = JSON.stringify({
    entries: [
      {
        hash: fnv1a64Hex(legacySnapshotText),
        id: snapshotId,
        reason: 'edit',
        size: Buffer.byteLength(legacySnapshotText, 'utf8'),
        time: snapshotTime,
      },
    ],
    path: noteName,
  });
  const legacyStoreJson = JSON.stringify({ legacyKey: 'zażółć gęślą jaźń ąćęłńóśźż' });

  const localTmp = await mkdtemp(path.join(os.tmpdir(), 'brulion-android-state-'));
  try {
    // Stop before changing MANAGE_EXTERNAL_STORAGE so the relaunched process gets a fresh FUSE
    // storage mount namespace on Android 14 (API 34).
    await app.forceStop();
    await adb.shell(`appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE allow`);

    await adb.shell(`rm -rf ${shellQuote(legacyVault)}`);
    await adb.shell(
      `mkdir -p ${shellQuote(`${legacyStateDir}/history/index`)} ${shellQuote(`${legacyStateDir}/history/objects`)}`,
    );

    const localConfig = path.join(localTmp, 'config.json');
    const localNote = path.join(localTmp, 'note.md');
    const localStore = path.join(localTmp, 'store.json');
    const localIndex = path.join(localTmp, 'index.json');
    const localObject = path.join(localTmp, 'object.txt');
    await writeFile(localConfig, '{}\n', 'utf8');
    await writeFile(localNote, currentNoteText, 'utf8');
    await writeFile(localStore, legacyStoreJson, 'utf8');
    await writeFile(localIndex, legacyIndexJson, 'utf8');
    await writeFile(localObject, legacySnapshotText, 'utf8');

    await adb.run(['push', localConfig, `${legacyVault}/.brulion/config.json`]);
    await adb.run(['push', localNote, `${legacyVault}/${noteName}`]);
    await adb.run(['push', localStore, `${legacyStateDir}/store.json`]);
    await adb.run(['push', localIndex, `${legacyStateDir}/history/index/${indexSha1}.json`]);
    await adb.run(['push', localObject, `${legacyStateDir}/history/objects/${snapshotId}.txt`]);

    const beforeState = (
      await adb.shell(`if [ -d ${shellQuote(legacyStateDir)} ]; then echo present; else echo absent; fi`)
    ).trim();
    assert.equal(beforeState, 'present', 'legacy .brulion/state was seeded on shared storage');

    await app.launch();
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 30_000 });
    const access = await app.evaluate(() =>
      window.__TAURI_INTERNALS__.invoke('plugin:brulion-android|has_all_files_access'),
    );
    assert.equal(access?.granted, true, `expected MANAGE_EXTERNAL_STORAGE grant, got ${JSON.stringify(access)}`);

    // Open the shared-storage notebook: Brulion adopts .brulion/state into private app storage.
    const opened = await app.rpc('vault.open', { path: legacyVault });
    assert.equal(opened.open, true, 'legacy shared-storage notebook opened');
    assert.equal(opened.path, legacyVault);

    const afterOpenState = (
      await adb.shell(`if [ -e ${shellQuote(legacyStateDir)} ]; then echo present; else echo absent; fi`)
    ).trim();
    assert.equal(
      afterOpenState,
      'absent',
      'legacy .brulion/state must be moved out of the synced notebook folder on open',
    );
    const configKept = (
      await adb.shell(
        `if [ -f ${shellQuote(`${legacyVault}/.brulion/config.json`)} ]; then echo present; else echo absent; fi`,
      )
    ).trim();
    assert.equal(configKept, 'present', '.brulion/config.json stays in the notebook');

    // Adopted version history (with Polish diacritics) is readable through the app's RPC.
    const adoptedHistory = await app.rpc('history.list', { pageId: noteName });
    assert.ok(
      adoptedHistory.entries.some((e) => e.id === snapshotId),
      `expected adopted snapshot ${snapshotId} in ${JSON.stringify(adoptedHistory)}`,
    );
    const adoptedRead = await app.rpc('history.read', { pageId: noteName, snapshotId });
    assert.equal(adoptedRead.content, legacySnapshotText, 'adopted Polish history text matches byte for byte');

    // Writing a new edit and configuring App Lock must keep all new device state out of the notebook.
    await app.rpc('page.write', { pageId: noteName, content: updatedNoteText });
    const lockCfg = await app.rpc('lock.configure', {
      newPassphrase: '4829',
      hint: 'Cztery cyfry',
    });
    assert.equal(lockCfg.pinConfigured, true, 'App Lock configured');

    const afterWritesState = (
      await adb.shell(`if [ -e ${shellQuote(legacyStateDir)} ]; then echo present; else echo absent; fi`)
    ).trim();
    assert.equal(
      afterWritesState,
      'absent',
      'new history snapshots and applock.json must not be written into <notebook>/.brulion/state',
    );

    // Force-stop and relaunch: startup logs the private device-state path under <app data>/vaults/<id>,
    // App Lock starts locked from private storage, and both legacy + new history survive.
    await app.forceStop();
    await app.launch();

    const lockBeforeUnlock = await app.rpc('lock.status');
    assert.equal(lockBeforeUnlock.pinConfigured, true, 'App Lock persisted in private app storage');
    assert.equal(lockBeforeUnlock.locked, true, 'App starts locked from private applock.json');
    assert.equal(lockBeforeUnlock.hint, 'Cztery cyfry');

    const unlocked = await app.rpc('lock.unlock', { passphrase: '4829' });
    assert.equal(unlocked.unlocked, true, 'App Lock unlocks with configured PIN');

    const logs = await app.evaluate(() =>
      window.__TAURI_INTERNALS__.invoke('diag_get_logs', {
        request: { search: 'device state:', limit: 20 },
      }),
    );
    assert.ok(logs?.logDir, `diag_get_logs returned logDir: ${JSON.stringify(logs)}`);
    const appDataDir = path.posix.dirname(logs.logDir);
    const stateEntry = logs.entries?.find((e) => e.message?.startsWith('device state: '));
    assert.ok(stateEntry, `expected "device state:" startup log entry in ${JSON.stringify(logs.entries)}`);
    const resolvedStateDir = stateEntry.message.slice('device state: '.length);
    assert.ok(
      resolvedStateDir.startsWith(`${appDataDir}/vaults/`),
      `expected device state under ${appDataDir}/vaults/, got ${resolvedStateDir}`,
    );
    assert.match(
      resolvedStateDir,
      /\/vaults\/[0-9a-f]{16}$/,
      `expected 16-hex vault id suffix, got ${resolvedStateDir}`,
    );
    assert.ok(
      !resolvedStateDir.startsWith(legacyVault),
      `device state must live outside the synced notebook folder: ${resolvedStateDir}`,
    );

    const persistedHistory = await app.rpc('history.list', { pageId: noteName });
    assert.ok(
      persistedHistory.entries.length >= 2 && persistedHistory.entries.some((e) => e.id === snapshotId),
      `expected adopted + new snapshots after relaunch: ${JSON.stringify(persistedHistory)}`,
    );
    const persistedRead = await app.rpc('history.read', { pageId: noteName, snapshotId });
    assert.equal(persistedRead.content, legacySnapshotText);

    const finalState = (
      await adb.shell(`if [ -e ${shellQuote(legacyStateDir)} ]; then echo present; else echo absent; fi`)
    ).trim();
    assert.equal(finalState, 'absent', 'no .brulion/state reappeared in the synced notebook');
    await app.screenshot('private-device-state-adopted');
  } finally {
    await app.rpc('lock.unlock', { passphrase: '4829' }).catch(() => {});
    await app.rpc('lock.configure', { currentPassphrase: '4829', removePin: true }).catch(() => {});
    if (prevVault) {
      await app.rpc('vault.open', { path: prevVault }).catch(() => {});
    }
    await adb.shell(`rm -rf ${shellQuote(legacyVault)}`).catch(() => {});
    await adb.shell(`appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE default`).catch(() => {});
    await rm(localTmp, { recursive: true, force: true }).catch(() => {});
  }
});

e2e('the index cache is written on background and used by the next cold start', async (t) => {
  // The cache is kept for notebooks of 200 notes or more (docs/TAURI.md "The index cache").
  const NOTES = 220;
  const folder = 'Archiwum';
  const cacheVault = '/storage/emulated/0/BrulionIndexCacheE2E';
  const vaultStateDir = `${cacheVault}/.brulion/state`;

  await app.launch();
  await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 30_000 });
  const prevVault = (await app.rpc('vault.status')).path;
  const appDataDir = await readAppDataDir();

  const localTmp = await mkdtemp(path.join(os.tmpdir(), 'brulion-android-index-cache-'));
  let privateShell = null;
  let resolvedStateDir = null;

  try {
    // Stop before changing MANAGE_EXTERNAL_STORAGE so the relaunched process gets a fresh FUSE
    // storage mount namespace on Android 14 (API 34).
    await app.forceStop();
    await adb.shell(`appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE allow`);
    await adb.shell(`rm -rf ${shellQuote(cacheVault)} && mkdir -p ${shellQuote(`${cacheVault}/.brulion`)}`);
    const localConfig = path.join(localTmp, 'config.json');
    await writeFile(localConfig, '{}\n', 'utf8');
    await adb.run(['push', localConfig, `${cacheVault}/.brulion/config.json`]);

    // Open the empty notebook once so `shell-state.json` persists it as `lastVault` without
    // creating an index cache (< 200 notes), then stop and seed 220 notes before the cold start.
    await app.launch();
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 30_000 });
    const access = await app.evaluate(() =>
      window.__TAURI_INTERNALS__.invoke('plugin:brulion-android|has_all_files_access'),
    );
    assert.equal(access?.granted, true, `expected MANAGE_EXTERNAL_STORAGE grant, got ${JSON.stringify(access)}`);
    const opened = await app.rpc('vault.open', { path: cacheVault });
    assert.equal(opened.open, true, 'index-cache test notebook opened');
    assert.equal(opened.path, cacheVault);

    await app.forceStop();
    const localNotesDir = path.join(localTmp, folder);
    await mkdir(localNotesDir, { recursive: true });
    for (let i = 0; i < NOTES; i += 1) {
      await writeFile(
        path.join(localNotesDir, `Notatka ${i} zażółć.md`),
        `- TODO Wpis numer ${i} o gęślej jaźni #pilne\n- słowo-klucz-${i}-kaczeńce [[Notatka ${(i + 1) % NOTES} zażółć]]\n`,
        'utf8',
      );
    }
    await adb.run(['push', localNotesDir, cacheVault]);
    const seededCount = Number(
      (
        await adb.shell(
          `find ${shellQuote(`${cacheVault}/${folder}`)} -maxdepth 1 -type f -name '*.md' | wc -l`,
        )
      ).trim(),
    );
    assert.equal(seededCount, NOTES, `expected ${NOTES} seeded notes in ${cacheVault}/${folder}`);

    privateShell = await resolvePrivateShell(adb, appDataDir);
    await privateShell.run(`rm -f ${shellQuote(`${appDataDir}/vaults`)}/*/index-cache.bin`);

    // 1. Cold start without a cache: every note is parsed (`cache absent`).
    const cold = await measureColdStart(t, 'index cache absent');
    assert.ok(cold.index.notes >= NOTES, `expected at least ${NOTES} notes, got ${JSON.stringify(cold.index)}`);
    assert.deepEqual(
      { fromCache: cold.index.fromCache, parsed: cold.index.parsed, cache: cold.index.cache },
      { fromCache: 0, parsed: cold.index.notes, cache: 'absent' },
      cold.index.raw,
    );

    const stateLog = await readDeviceStateLog();
    resolvedStateDir = stateLog.resolvedStateDir;
    assert.ok(
      resolvedStateDir.startsWith(`${appDataDir}/vaults/`),
      `expected device state under ${appDataDir}/vaults/, got ${resolvedStateDir}`,
    );
    assert.match(
      resolvedStateDir,
      /\/vaults\/[0-9a-f]{16}$/,
      `expected 16-hex vault id suffix, got ${resolvedStateDir}`,
    );
    assert.ok(
      !resolvedStateDir.startsWith(cacheVault),
      `device state must live outside the synced notebook folder: ${resolvedStateDir}`,
    );

    // Query search once so all pending full-text documents are flushed synchronously before
    // pausing, guaranteeing the background snapshot carries the complete full-text index.
    const coldSearch = await app.rpc('search.query', { query: 'słowo-klucz-137-kaczeńce' });
    assert.ok(
      coldSearch.results.some((hit) => hit.pageId === `${folder}/Notatka 137 zażółć.md`),
      `expected search hit on cold start, got ${JSON.stringify(coldSearch)}`,
    );

    // 2. Send the app to the background (`KEYCODE_HOME`): `WindowEvent::Suspended` saves
    // `index-cache.bin` into private `<app data>/vaults/<id>` (never into `.brulion/state`).
    const cacheFile = `${resolvedStateDir}/index-cache.bin`;
    await sendToBackground();
    const savedCache = await waitUntil(
      async () => {
        const info = parsePrivateFileProbe(await privateShell.run(buildPrivateFileProbe(cacheFile)));
        return info && info.size > 0 ? info : null;
      },
      {
        timeoutMs: 20_000,
        message: `index-cache.bin in private device state (${cacheFile}, via ${privateShell.method})`,
      },
    );
    assert.ok(savedCache.size > 0, `expected non-empty ${cacheFile}`);

    const vaultLocalCache = (
      await adb.shell(
        `if [ -e ${shellQuote(`${vaultStateDir}/index-cache.bin`)} ]; then echo present; else echo absent; fi`,
      )
    ).trim();
    assert.equal(vaultLocalCache, 'absent', 'index-cache.bin must not be written inside <notebook>/.brulion/state');

    // 3. Force-stop and relaunch: every note and the full-text index come from the cache.
    const warm = await measureColdStart(t, 'index cache used');
    assert.ok(
      warm.index.raw.includes('from the index cache, 0 parsed (cache used'),
      `expected cached startup line, got: ${warm.index.raw}`,
    );
    assert.deepEqual(
      {
        notes: warm.index.notes,
        fromCache: warm.index.fromCache,
        parsed: warm.index.parsed,
        cache: warm.index.cache,
        fullText: warm.index.fullText,
      },
      {
        notes: cold.index.notes,
        fromCache: cold.index.notes,
        parsed: 0,
        cache: 'used',
        fullText: 'from the cache',
      },
      warm.index.raw,
    );

    const warmSearch = await app.rpc('search.query', { query: 'słowo-klucz-137-kaczeńce' });
    assert.ok(
      warmSearch.results.some((hit) => hit.pageId === `${folder}/Notatka 137 zażółć.md`),
      `expected cached search hit, got ${JSON.stringify(warmSearch)}`,
    );
    await app.screenshot('index-cache-warm-start');

    // 4. Edit one note on the clean cached start (which schedules the periodic save 10 minutes
    // ahead) and press Home: only `WindowEvent::Suspended` -> `index_cache::save_now` can rewrite
    // `index-cache.bin` immediately, keeping the following cold start at 0 parsed.
    const editedPageId = `${folder}/Notatka 5 zażółć.md`;
    const editedMarker = 'zmiana-w-tle-zażółć-gęślą-jaźń';
    await app.rpc('page.write', {
      pageId: editedPageId,
      content: `- Edycja przed przejściem w tło: ${editedMarker}\n`,
    });
    await sendToBackground();
    const updatedCache = await waitUntil(
      async () => {
        const info = parsePrivateFileProbe(await privateShell.run(buildPrivateFileProbe(cacheFile)));
        return info && info.size > 0 && (info.digest !== savedCache.digest || info.inode !== savedCache.inode)
          ? info
          : null;
      },
      {
        timeoutMs: 15_000,
        message: `WindowEvent::Suspended to rewrite ${cacheFile} after page.write`,
      },
    );
    assert.ok(updatedCache.size > 0);

    const afterEdit = await measureColdStart(t, 'index cache after background edit', { emitDiagnostic: false });
    assert.deepEqual(
      {
        notes: afterEdit.index.notes,
        fromCache: afterEdit.index.fromCache,
        parsed: afterEdit.index.parsed,
        cache: afterEdit.index.cache,
      },
      {
        notes: cold.index.notes,
        fromCache: cold.index.notes,
        parsed: 0,
        cache: 'used',
      },
      afterEdit.index.raw,
    );
    const editSearch = await app.rpc('search.query', { query: editedMarker });
    assert.ok(
      editSearch.results.some((hit) => hit.pageId === editedPageId),
      `expected edited note in cached search after background save, got ${JSON.stringify(editSearch)}`,
    );
  } finally {
    if (prevVault) {
      if (!app.cdp || app.cdp.closed) {
        await app.launch().catch(() => {});
      }
      await app.rpc('vault.open', { path: prevVault }).catch(() => {});
    }
    await app.forceStop().catch(() => {});
    await adb.shell(`rm -rf ${shellQuote(cacheVault)}`).catch(() => {});
    if (privateShell && resolvedStateDir) {
      await privateShell.run(`rm -rf ${shellQuote(resolvedStateDir)}`).catch(() => {});
    }
    await adb.shell(`appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE default`).catch(() => {});
    if (privateShell) {
      await privateShell.cleanup().catch(() => {});
    }
    await rm(localTmp, { recursive: true, force: true }).catch(() => {});
  }
});

e2e('Settings shows live Android battery optimisation status and refreshes on focus', async () => {
  await app.launch();
  try {
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });

    const initialNative = await app.evaluate(() =>
      window.__TAURI_INTERNALS__.invoke('plugin:brulion-android|is_ignoring_battery_optimizations'),
    );
    assert.equal(
      typeof initialNative?.granted,
      'boolean',
      `is_ignoring_battery_optimizations returned { granted: boolean }, got ${JSON.stringify(initialNative)}`,
    );
    const initialState = initialNative.granted ? 'exempt' : 'optimized';

    // Open Settings -> section list (backing out if Settings opens directly on a section).
    await app.tap(tid('mobile-avatar-btn'));
    await app.waitForSelector(tid('mobile-drawer'));
    await app.tap(tid('mobile-drawer-settings-btn'));
    await app.waitForGone(tid('mobile-drawer'), { timeoutMs: 10_000 }).catch(() => {});
    await app.waitForSelector(tid('settings-view'), { timeoutMs: 15_000 });
    if (!(await app.exists(tid('settings-nav-reminders')))) {
      if (await app.exists(tid('mobile-back-btn'))) {
        await app.tap(tid('mobile-back-btn'));
      } else if (await app.exists(tid('mobile-settings-back-crumb'))) {
        await app.tap(tid('mobile-settings-back-crumb'));
      }
      await app.waitForSelector(tid('settings-nav-reminders'), { timeoutMs: 15_000 });
    }
    await app.tap(tid('settings-nav-reminders'));
    await app.waitForSelector(tid('settings-reminders-battery'), { timeoutMs: 15_000 });

    await app.waitFor(
      (sel, expected) => document.querySelector(sel)?.getAttribute('data-battery-state') === expected,
      {
        args: [tid('settings-reminders-battery'), initialState],
        timeoutMs: 15_000,
        message: `reminders battery optimisation row to settle to ${initialState}`,
      },
    );
    const chipText = await app.evaluate(
      (sel) => (document.querySelector(sel)?.textContent ?? '').trim(),
      tid('settings-reminders-battery-status'),
    );
    assert.ok(chipText.length > 0, 'battery optimisation status chip renders non-empty text');
    const btnDisabled = await app.evaluate(
      (sel) => Boolean(document.querySelector(sel)?.hasAttribute('disabled')),
      tid('settings-reminders-battery-btn'),
    );
    assert.equal(btnDisabled, false, 'battery optimisation settings button is enabled');
    const remOverflow = await hasNoHorizontalOverflow();
    assert.ok(
      remOverflow.scrollWidth <= remOverflow.clientWidth,
      `Settings -> Reminders overflows with battery row: ${JSON.stringify(remOverflow)}`,
    );
    await app.screenshot('settings-reminders-battery');

    // Toggle Doze whitelist via adb and assert live refresh on focus.
    const toggledTarget = !initialNative.granted;
    const toggleFlag = toggledTarget ? `+${PACKAGE}` : `-${PACKAGE}`;
    const restoreFlag = initialNative.granted ? `+${PACKAGE}` : `-${PACKAGE}`;
    try {
      await adb.shell(`dumpsys deviceidle whitelist ${toggleFlag}`);
      const afterNative = await app.evaluate(() =>
        window.__TAURI_INTERNALS__.invoke('plugin:brulion-android|is_ignoring_battery_optimizations'),
      );
      assert.equal(
        afterNative?.granted,
        toggledTarget,
        `dumpsys deviceidle whitelist ${toggleFlag} must flip PowerManager.isIgnoringBatteryOptimizations to ${toggledTarget} (got ${JSON.stringify(afterNative)})`,
      );
      await app.evaluate(() => window.dispatchEvent(new Event('focus')));
      await app.waitFor(
        (sel, expected) =>
          document.querySelector(sel)?.getAttribute('data-battery-state') === expected,
        {
          args: [tid('settings-reminders-battery'), toggledTarget ? 'exempt' : 'optimized'],
          timeoutMs: 15_000,
          message: `reminders battery row to refresh to ${toggledTarget ? 'exempt' : 'optimized'} on focus`,
        },
      );
      await app.screenshot('settings-reminders-battery-toggled');
    } finally {
      await adb.shell(`dumpsys deviceidle whitelist ${restoreFlag}`).catch(() => {});
    }

    // Also check Settings -> Android -> Background services shows the matching live row.
    await app.tap(tid('mobile-back-btn'));
    await app.waitForSelector(tid('settings-nav-android'), { timeoutMs: 15_000 });
    await app.tap(tid('settings-nav-android'));
    await app.waitForSelector(tid('settings-android-battery'), { timeoutMs: 15_000 });
    await app.waitFor(
      (sel, expected) => document.querySelector(sel)?.getAttribute('data-battery-state') === expected,
      {
        args: [tid('settings-android-battery'), initialState],
        timeoutMs: 15_000,
        message: `Android section battery row to settle to ${initialState}`,
      },
    );
    const androidOverflow = await hasNoHorizontalOverflow();
    assert.ok(
      androidOverflow.scrollWidth <= androidOverflow.clientWidth,
      `Settings -> Android overflows with battery row: ${JSON.stringify(androidOverflow)}`,
    );

    // Return cleanly to root Journal for subsequent tests.
    await app.tap(tid('mobile-back-btn'));
    await app.waitForSelector(tid('settings-nav-reminders'), { timeoutMs: 15_000 });
    await app.tap(tid('mobile-back-btn'));
    await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 15_000 });
  } finally {
    await app.forceStop().catch(() => {});
  }
});

e2e('a scan of large photos is saved straightened, in its look and in order', async (t) => {
  // (Whatever happens, the next test does not find the scanner open.)
  t.after(() => app.forceStop().catch(() => {}));
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });
  await navigateMobileDestination(app, { id: 'attachments', reach: 'drawer', testid: 'attachments-view' }, { adb });
  await app.tap(tid('attachments-scan-camera-btn'));
  await app.waitForSelector(tid('scan-dropzone'));

  // The title first: while the keyboard comes up, or goes, the buttons move from under a tap.
  await app.tap(tid('scan-title-input'));
  await app.insertText('Umowa żółć');
  await app.evaluate(() => document.activeElement.blur());

  // Two photos of 12 megapixels of a yellow sheet lying askew on a dark desk, a red mark at its top
  // left; the second one taken upside down. (The system's picker is not the app's: its answer, the
  // files, is given to the app's field.)
  await app.evaluate(async (field) => {
    const files = new DataTransfer();
    for (const [name, upsideDown] of [['pierwsza żółta.jpg', false], ['druga źrebię.jpg', true]]) {
      const canvas = document.createElement('canvas');
      canvas.width = 3000;
      canvas.height = 4000;
      const ctx = canvas.getContext('2d');
      if (upsideDown) ctx.setTransform(-1, 0, 0, -1, 3000, 4000);
      ctx.fillStyle = 'rgb(70, 40, 25)';
      ctx.fillRect(0, 0, 3000, 4000);
      ctx.fillStyle = 'rgb(238, 214, 120)';
      ctx.beginPath();
      for (const [x, y] of [[780, 490], [2580, 830], [2220, 3460], [360, 3090]]) ctx.lineTo(x, y);
      ctx.fill();
      ctx.fillStyle = 'rgb(120, 10, 10)';
      ctx.beginPath();
      ctx.arc(1040, 850, 60, 0, 2 * Math.PI);
      ctx.fill();
      const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/jpeg', 0.92));
      files.items.add(new File([blob], name, { type: 'image/jpeg' }));
    }
    const input = document.querySelector(field);
    input.files = files.files;
    input.dispatchEvent(new Event('change', { bubbles: true }));
  }, tid('scan-file-input'));

  await app.waitForSelector(tid('scan-thumb-1'), { timeoutMs: 60_000 });
  for (const page of [0, 1]) {
    await app.tap(tid(`scan-thumb-btn-${page}`));
    // The core has found the sheet: the corner stands off its first place, at 6 %.
    await app.waitFor((handle) => Math.abs(parseFloat(document.querySelector(handle)?.style.left) - 6) > 2, {
      args: [tid('scan-handle-tl')],
      timeoutMs: 60_000,
      message: `the corners of page ${page + 1} to be found`,
    });
    await app.tap(tid('scan-look-bw'));
    await app.waitFor((look) => document.querySelector(look)?.getAttribute('aria-selected') === 'true', {
      args: [tid('scan-look-bw')],
      message: `page ${page + 1} to be black and white`,
    });
  }
  await app.screenshot('scan-pages');
  const started = Date.now();
  await app.tap(tid('scan-save-btn'));
  await app.waitForGone(tid('scan-view'), { timeoutMs: 120_000, message: 'the scan to be saved' }).catch(async (err) => {
    const said = await app.evaluate((view) => document.querySelector(view)?.innerText, tid('scan-view'));
    throw new Error(`${err.message}; the scanner says ${JSON.stringify(said)}`, { cause: err });
  });
  t.diagnostic(`two pages of 12 megapixels were saved in ${Date.now() - started} ms`);

  const file = `${(await app.rpc('vault.status')).path}/assets/Umowa żółć.pdf`;
  await app.disconnect();
  const files = await resolvePrivateShell(adb, path.posix.dirname(file));
  try {
    const pages = jpegsInPdf(Buffer.from(await files.run(`base64 ${shellQuote(file)}`), 'base64')).map(grayBlocks);
    assert.equal(pages.length, 2);
    // The mark tells which page is which; were the desk still there, it would be dark at its edge.
    for (const [page, [x, y]] of [[pages[0], [0.16, 0.11]], [pages[1], [0.84, 0.89]]]) {
      assert.ok(Math.abs(page.width / page.height - 0.7) < 0.04, `the page is ${page.width}x${page.height}`);
      assert.ok(Math.max(page.width, page.height) > 2400, `the page is sharp: ${page.width}x${page.height}`);
      const columns = Math.ceil(page.width / 8);
      const dark = page.means.flatMap((mean, i) => {
        const at = [((i % columns) * 8 + 4) / page.width, (Math.floor(i / columns) * 8 + 4) / page.height];
        return mean < 128 && Math.min(...at, 1 - at[0], 1 - at[1]) > 0.02 ? [at] : [];
      });
      assert.ok(dark.length > 20, 'the mark is on the page');
      const stray = dark.filter(([atX, atY]) => Math.hypot(atX - x, atY - y) > 0.08);
      assert.deepEqual(stray, [], `only the mark at ${x},${y} is dark`);
    }
  } finally {
    await files.run(`rm ${shellQuote(file)}`).catch(() => {});
    await files.cleanup();
  }
});

e2e('mobile QA sweep covers all reachable views, all 20 Android Settings sections, and pairwise options', async (t) => {
  await app.launch();
  await app.waitForSelector(tid('journal-day-today'), { timeoutMs: 60_000 });

  const { report } = await runAndroidQaSweep(app, adb, {
    outDir: OUT,
    seed: true,
    includeMatrix: true,
    screenshots: true,
  });

  t.diagnostic(
    `mobile QA sweep: ${report.totals.passed}/${report.totals.total} surfaces passed, ` +
      `auto missing=${report.totals.autoMissing}, bugs=${report.totals.bugs}, ` +
      `pairwise=${report.pairwise.coveredPairs}/${report.pairwise.totalPairs}`,
  );

  // Every Android Settings section (all 20, including Android) must be visited without errors or overflow.
  assert.equal(
    report.buckets.settingsSections.total,
    20,
    'Android manifest includes all 20 Settings sections',
  );
  assert.equal(
    report.buckets.settingsSections.passed,
    20,
    `expected all 20 Android Settings sections to pass: ${JSON.stringify(
      report.buckets.settingsSections.entries.filter((e) => e.status !== 'PASS'),
    )}`,
  );

  // Every automated destination, chrome surface, and automated modal must pass cleanly.
  const destFails = report.buckets.destinations.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(destFails, [], `automated destinations failed or missed: ${JSON.stringify(destFails)}`);

  const surfaceFails = report.buckets.surfaces.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(surfaceFails, [], `mobile chrome surfaces failed: ${JSON.stringify(surfaceFails)}`);

  const menuFails = report.buckets.menus.entries.filter(
    (e) => e.automated === 'auto' && e.status !== 'PASS',
  );
  assert.deepEqual(
    menuFails,
    [],
    `automated mobile menus/sheets/popovers failed or missed: ${JSON.stringify(menuFails)}`,
  );

  // DESIGN.md's rules (contrast, 44 px targets, focus return, hover-only controls, placeholders):
  // every finding is in the reviewed allow-list (tests/android/layout-health-allow.json), and
  // every entry of it still matches something.
  assert.deepEqual(
    report.layout.newFindings,
    [],
    `layout findings no allow-list entry excuses: ${JSON.stringify(report.layout.newFindings)}`,
  );
  assert.deepEqual(
    report.layout.staleAllowEntries,
    [],
    `stale layout allow-list entries (delete them): ${JSON.stringify(report.layout.staleAllowEntries)}`,
  );

  // Pairwise option matrix (theme x language x density x borderlessSheet x editorMode x viewport)
  // must achieve 100% 2-way coverage with zero runtime or layout anomalies.
  assert.equal(
    report.pairwise.ok,
    true,
    `incomplete pairwise option coverage: ${JSON.stringify(report.pairwise)}`,
  );
  assert.deepEqual(
    report.anomalies,
    [],
    `mobile QA sweep found anomalies: ${JSON.stringify(report.anomalies)}`,
  );
});
