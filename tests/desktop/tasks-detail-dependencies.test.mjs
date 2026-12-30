// The Tasks view in the default window (1200×800; 1024 px wide on the displays of CI's macOS and
// Windows runners) with the page tree and the inspector open, and a task's dependencies
// (web/src/views/TasksView.tsx, useTaskDependencies.ts, docs/TAURI.md "Desktop end-to-end tests"):
// - the centre column is 360–540 px wide, so the selected task's detail card cannot stand beside the
//   list (a container query of the workspace, not the window's width): it docks to the bottom of the
//   window over the end of the list, as wide as the column — tasks-card-and-dialog-layout.test.mjs
//   checks that it is in the window after a click anywhere in a long list —, the list keeps its
//   width and a row's text and its actions never overlap;
// - the status menu's "Dependencies…" shows how many tasks block the task and opens
//   TaskDependencyDialog on it, in place; adding and removing a blocker is written into the task's
//   line (`🆔` / `⛔`), and closing the dialog gives the focus back to the task's checkbox.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const NOTE = 'Zależności QA';
const SUBJECT = 'Przygotować raport — łódź';
const BODY = [
  `# ${NOTE}`,
  '',
  '- [ ] Zażółcić gęślą jaźń 🆔 zazolc',
  `- [ ] ${SUBJECT} ⛔ zazolc,zolw 📅 2099-12-30 #raport`,
  '- [ ] Odebrać żółwia z Łodzi 🆔 zolw',
  '- [ ] Wysłać paczkę do Gdańska',
  '',
].join('\n');

/** The box of an item: `geometry` is `{x, y, width, height}` in CSS pixels of the window. */
const box = (item) => ({
  left: item.geometry.x,
  top: item.geometry.y,
  right: item.geometry.x + item.geometry.width,
  bottom: item.geometry.y + item.geometry.height,
});

const overlap = (a, b) =>
  Math.min(a.right, b.right) - Math.max(a.left, b.left) > 0.5 &&
  Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0.5;

async function openTasks(app) {
  const file = path.join(await app.vault(), `${NOTE}.md`);
  fs.writeFileSync(file, BODY);
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await until(
    async () => (await app.find({ type: 'checkbox', text: SUBJECT, within: await app.handleOf('tasks-view') })).length > 0,
    'the watcher indexes the note and the Tasks view lists its tasks',
    30_000,
  );
  await app.idle();
  return file;
}

const subjectCheckbox = async (app) => {
  const [checkbox] = await app.find({
    type: 'checkbox',
    text: SUBJECT,
    within: await app.handleOf('tasks-view'),
  });
  return checkbox;
};

test('the default window with the tree and the inspector open: the detail card docks over the end of the list, in the window, and no row overlaps its own actions', async () => {
  const app = await session.app();
  const { window: win } = await app.state();
  // 1200 px, or the whole display where that is narrower.
  assert.ok(win.width >= 1000 && win.width <= 1202, `expected the default window, got ${JSON.stringify(win)}`);
  await openTasks(app);
  assert.ok(await app.exists({ objectName: 'inspector' }), 'the inspector is open');

  // Select the task: its row's text and its actions, and the card beside (or below) the list.
  // A row's text is a `div`, its actions a `role="presentation"` one, drawn at no opacity until the
  // row is hovered or selected (hidden for `find`, but laid out).
  const withinView = async () => {
    const view = await app.handleOf('tasks-view');
    return [
      ...(await app.find({ type: 'div', within: view, limit: 1000, visibleOnly: false })),
      ...(await app.find({ type: 'presentation', within: view, limit: 1000, visibleOnly: false })),
    ];
  };
  const rowText = (await withinView()).find(
    // The task's id is `<page>#L<its line>`: the header, a blank line, a task, then this one.
    (item) => item.objectName.startsWith('task-row-text-') && item.objectName.endsWith('#L3'),
  );
  assert.ok(rowText, 'the task has a row');
  await app.click({ handle: rowText.handle });
  await app.waitFor({ objectName: 'task-detail-card' });
  await app.idle();

  const [host] = await app.find({ objectName: 'tasks-workspace-host' });
  const [card] = await app.find({ objectName: 'task-detail-card' });
  assert.ok(host.geometry.width < 760, `the centre column is narrow here: ${host.geometry.width} px`);

  const items = await withinView();
  const texts = items.filter((item) => item.objectName.startsWith('task-row-text-'));
  const actions = items.filter((item) => item.objectName.startsWith('task-row-actions-'));
  assert.ok(texts.length >= 4 && actions.length >= 4, 'every task has a text and actions');
  for (const text of texts) {
    const id = text.objectName.slice('task-row-text-'.length);
    const mine = actions.find((item) => item.objectName === `task-row-actions-${id}`);
    assert.ok(mine, `row ${id} has its actions`);
    assert.ok(!overlap(box(text), box(mine)), `text and actions of ${id} overlap`);
    // The list is not crushed: the text has room for words, not for a letter a line.
    assert.ok(text.geometry.width >= 150, `the text of ${id} is ${text.geometry.width} px wide`);
  }

  // One column, the card docked: in the window and as wide as the column, so the list keeps all
  // its width (the rows above did not narrow).
  assert.equal(card.onScreen, true, `the card ${JSON.stringify(card.geometry)} is in the window`);
  assert.ok(card.geometry.y >= 0 && card.geometry.y + card.geometry.height <= win.height + 1, JSON.stringify(card.geometry));
  assert.ok(
    Math.abs(card.geometry.width - host.geometry.width) <= 1 && Math.abs(card.geometry.x - host.geometry.x) <= 1,
    `the card (${JSON.stringify(card.geometry)}) takes the whole column (${JSON.stringify(host.geometry)})`,
  );
  await app.assertNoJsErrors();
});

test('"Dependencies…" shows the real count, opens the dialog on the task, writes the edits into its line and gives the focus back', async () => {
  const app = await session.app();
  const file = await openTasks(app);
  await app.state(); // starts the focus tracker

  await app.click({ handle: (await subjectCheckbox(app)).handle }, { button: 'right' });
  await app.waitFor({ objectName: 'task-status-menu' });
  // Two tasks block it: the count is read from the note, not a 0 of the menu.
  await until(
    async () => {
      const [counted] = await app.find({ objectName: 'task-status-dependencies' });
      return counted?.text.includes('2');
    },
    'the menu shows 2 blockers',
  );
  assert.ok(await app.exists({ objectName: 'task-status-dependencies' }), 'the menu offers Dependencies');
  const routeBefore = (await app.state()).currentRoute;

  await app.click({ objectName: 'task-status-dependencies' });
  await app.waitFor({ objectName: 'task-deps-dialog' });
  // The Tasks view is still the route: the note was not opened.
  assert.deepEqual((await app.state()).currentRoute, routeBefore);
  const dialog = await app.handleOf('task-deps-dialog');
  const current = await app.handleOf('task-deps-current');
  assert.ok(await app.exists({ text: 'Zażółcić gęślą jaźń', within: current }), 'the first blocker is listed');
  assert.ok(await app.exists({ text: 'Odebrać żółwia z Łodzi', within: current }), 'the second blocker is listed');

  // Add a task that has no id yet: it gets one, and the task's line waits for it.
  const [option] = await app.find({ type: 'option', text: 'Wysłać paczkę do Gdańska', within: dialog });
  await app.click({ handle: option.handle });
  await until(() => {
    const lines = fs.readFileSync(file, 'utf8').split('\n');
    const subject = lines.find((l) => l.includes(SUBJECT)) ?? '';
    const parcel = lines.find((l) => l.includes('Wysłać paczkę do Gdańska')) ?? '';
    const generated = /🆔\s*([A-Za-z0-9_-]+)/.exec(parcel)?.[1];
    return Boolean(generated) && subject.includes(generated);
  }, 'the new blocker has an id and the task waits for it');

  // Remove one with its ×: the file loses it, the rest stays.
  await app.click({ objectName: 'task-deps-remove-zolw' });
  await until(() => {
    const subject = fs.readFileSync(file, 'utf8').split('\n').find((l) => l.includes(SUBJECT)) ?? '';
    return subject.includes('zazolc') && !subject.includes('zolw');
  }, 'the removed blocker is gone from the line');
  const subjectLine = fs.readFileSync(file, 'utf8').split('\n').find((l) => l.includes(SUBJECT));
  assert.ok(subjectLine.includes('📅 2099-12-30') && subjectLine.includes('#raport'), subjectLine);

  // Closing gives the focus back to the task's checkbox.
  await app.click({ objectName: 'task-deps-done' });
  await app.waitFor({ objectName: 'task-deps-dialog', gone: true });
  await until(async () => {
    const focused = (await app.state()).focusedItem;
    return focused?.type === 'checkbox' && focused.text.includes('Przygotować raport');
  }, 'the focus is on the task’s checkbox');
  await app.assertNoJsErrors();
});
