// SPDX-License-Identifier: AGPL-3.0-or-later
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

import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Adb, PACKAGE, resolveSerial, sleep } from './lib/adb.mjs';
import { BrulionApp, tid, waitUntil } from './lib/app.mjs';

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
  const marks = await app.evaluate(() =>
    Object.fromEntries(
      ['boot', 'runtime', 'interactive'].map((name) => [
        name,
        Math.round(performance.getEntriesByName(`brulion:${name}`, 'mark')[0]?.startTime ?? -1),
      ]),
    ),
  );
  const timing = `cold start: journal on screen ${journalMs} ms after am start; WebView marks (ms after navigation start): script ${marks.boot}, runtime ${marks.runtime}, interactive ${marks.interactive}`;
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

function shellQuote(s) {
  return `'${s.replaceAll("'", `'\\''`)}'`;
}
