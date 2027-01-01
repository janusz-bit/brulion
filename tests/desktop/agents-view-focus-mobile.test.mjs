// SPDX-License-Identifier: MIT
//
// AgentsView in the real desktop app (desktop 1200×800 and phone width 412×915):
// - a new thread focuses its composer; "+ New project thread" with no project registered makes no
//   thread under a pseudo-project "Notes" (the add-project flow opens instead);
// - the inline rename of a thread selects the old title, so typing replaces it (Polish text);
// - the phone's threads sheet takes the focus when it opens, gives it back to its opener on Escape
//   and on its close button (0 `focus-lost` findings), and every control inside it meets the
//   44 px touch target (0 `target-size` findings), without horizontal overflow.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const TITLE = 'Zażółć gęślą jaźń';

async function openAgents(app) {
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ route: 'agents' }, 20_000);
  await app.idle();
}

async function threadRows(app) {
  const items = await app.find({ type: 'button' });
  return items.filter((item) => item.objectName.startsWith('agents-thread-row-'));
}

async function focusedName(app) {
  return (await app.state()).focusedItem?.objectName ?? null;
}

async function untilFocused(app, objectName) {
  await until(
    async () => ((await focusedName(app)) === objectName ? true : null),
    `the focus is on ${objectName}`,
    8_000,
  );
}

function findingsOf(state, kind) {
  return state.layoutHealth.findings.filter((f) => f.kind === kind);
}

async function assertNoProjectThread(app) {
  assert.deepEqual(
    (await threadRows(app)).map((row) => row.objectName),
    [],
    'no thread was made under a pseudo-project "Notes"',
  );
  assert.ok(
    await app.exists({ objectName: 'agents-projects-empty' }),
    'the sidebar still says no project is registered',
  );
}

test('desktop 1200×800: + New project thread without a project makes no pseudo-project thread', async () => {
  let app = await session.app();
  await openAgents(app);
  await assertNoProjectThread(app);

  // No project is registered: the click opens the system's folder dialog and makes no thread.
  const click = app.click({ objectName: 'agents-new-project-thread-btn' });
  // On macOS 26 the page stands still once that dialog covers the window, at times before it has
  // answered the click. There the answer is given 5 s and no more; an error in them fails the test.
  await (process.platform === 'darwin'
    ? Promise.race([click, new Promise((resolve) => setTimeout(resolve, 5_000))])
    : click);
  await new Promise((resolve) => setTimeout(resolve, 800));
  if (process.platform !== 'darwin') {
    await app.idle();
    await assertNoProjectThread(app);
    await app.assertNoJsErrors();
  }

  // The dialog is the system's, nothing here can close it: it ends with the app.
  await app.kill();
  app = await session.restart();
  await openAgents(app);
  await assertNoProjectThread(app);
});

test('desktop 1200×800: a new thread focuses its composer and its rename replaces the title', async () => {
  const app = await session.app();
  await openAgents(app);

  // A Notes thread: the composer has the focus at once.
  await app.click({ objectName: 'agents-sidebar-new-thread-btn' });
  const [row] = await until(async () => {
    const rows = await threadRows(app);
    return rows.length === 1 ? rows : null;
  }, 'the new thread appears in the sidebar');
  await untilFocused(app, 'chat-composer-input');

  // Clicking "New thread" again (sidebar header and Notes section) must not spawn duplicate empty threads.
  await app.click({ objectName: 'agents-sidebar-new-thread-btn' });
  await app.click({ objectName: 'agents-new-note-thread-btn' });
  await app.idle();
  const rowsAfterRepeat = await threadRows(app);
  assert.equal(
    rowsAfterRepeat.length,
    1,
    `repeated "New thread" clicks must reuse the empty thread instead of creating duplicates: ${JSON.stringify(rowsAfterRepeat.map((r) => r.objectName))}`,
  );
  assert.equal(rowsAfterRepeat[0]?.objectName, row.objectName);
  await untilFocused(app, 'chat-composer-input');

  // Rename: the field opens with the title selected, so typing replaces it.
  await app.click({ objectName: row.objectName });
  await app.key('F2');
  await app.waitFor({ objectName: 'thread-rename-input' });
  await app.type(TITLE);
  await app.key('Return');
  await app.waitFor({ objectName: 'thread-rename-input', gone: true });
  const [renamed] = await app.find({ objectName: row.objectName });
  assert.ok(renamed, 'the row is still there');
  assert.ok(
    renamed.text.startsWith(`${TITLE} `) || renamed.text === TITLE,
    `typing replaced the whole old title (it was not appended to): ${renamed.text}`,
  );
});

test('phone width 412×915: the threads sheet takes and returns the focus, and every control in it is a 44 px target', async () => {
  let app = await session.app();
  app = await session.restart(['--size', '412x915']);
  const { window: win } = await app.state();
  assert.ok(Math.abs(win.width - 412) <= 2, `expected ~412 px width, got ${JSON.stringify(win)}`);
  await openAgents(app);

  const trigger = 'agents-mobile-threads-btn';
  await app.waitFor({ objectName: trigger });
  await app.state(); // starts the focus tracker
  await app.click({ objectName: trigger });
  await app.waitFor({ objectName: 'agents-mobile-threads-sheet' });
  await app.idle();

  const opened = await app.state();
  assert.ok(
    opened.openPopups.some((p) => p.objectName === 'agents-mobile-threads-sheet'),
    `the sheet is an open popup: ${JSON.stringify(opened.openPopups)}`,
  );
  assert.equal(opened.layoutHealth.overflow, false, 'the sheet does not overflow the window');
  assert.equal(
    opened.focusedItem?.objectName,
    'agents-mobile-threads-sheet',
    `the focus moved into the sheet: ${JSON.stringify(opened.focusedItem)}`,
  );

  // Every control in the sheet: at least 44 px in both directions.
  const sheet = await app.handleOf('agents-mobile-threads-sheet');
  const controls = [
    ...(await app.find({ type: 'button', within: sheet })),
    ...(await app.find({ type: 'textbox', within: sheet })),
    ...(await app.find({ type: 'searchbox', within: sheet })),
  ];
  assert.ok(controls.length >= 5, `the sheet has its controls: ${controls.length}`);
  const small = controls.filter((c) => c.geometry.height < 43.5 || c.geometry.width < 43.5);
  assert.deepEqual(
    small.map((c) => `${c.objectName || c.name}: ${c.geometry.width}×${c.geometry.height}`),
    [],
    'controls of the sheet under 44 px',
  );
  const sizeFindings = findingsOf(opened, 'target-size').filter(
    (f) => f.objectName.startsWith('agents-mobile-') || f.objectName.includes('agents-unified-'),
  );
  assert.deepEqual(sizeFindings, [], `target-size findings in the sheet: ${JSON.stringify(sizeFindings)}`);

  // Escape: the sheet closes and the focus returns to its opener.
  await app.click({ objectName: 'agents-mobile-search' });
  const closesBefore = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.key('Escape');
  await app.waitFor({ objectName: 'agents-mobile-threads-sheet', gone: true });
  await untilFocused(app, trigger);
  let state = await app.state();
  assert.ok(state.layoutHealth.checks.focusReturn.closes > closesBefore, 'the tracker saw the sheet close');
  assert.deepEqual(findingsOf(state, 'focus-lost'), [], 'no focus-lost after Escape');

  // The close button does the same.
  await app.click({ objectName: trigger });
  await app.waitFor({ objectName: 'agents-mobile-threads-sheet' });
  await app.click({ objectName: 'agents-mobile-search' });
  await app.click({ objectName: 'agents-mobile-threads-close' });
  await app.waitFor({ objectName: 'agents-mobile-threads-sheet', gone: true });
  await untilFocused(app, trigger);
  state = await app.state();
  assert.deepEqual(findingsOf(state, 'focus-lost'), [], 'no focus-lost after the close button');

  // A thread made from the sheet: its composer has the focus.
  await app.click({ objectName: trigger });
  await app.waitFor({ objectName: 'agents-mobile-threads-sheet' });
  await app.click({ objectName: 'agents-mobile-new-scratch-thread-btn' });
  await app.waitFor({ objectName: 'agents-mobile-threads-sheet', gone: true });
  await untilFocused(app, 'chat-composer-input');
  state = await app.state();
  assert.deepEqual(findingsOf(state, 'focus-lost'), [], 'no focus-lost after a thread was made');
  assert.equal(state.layoutHealth.overflow, false);
});
