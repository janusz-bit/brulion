// The Tasks view's detail card and the dependency dialog, in the real app, at the sizes users have
// (web/src/views/TasksView.tsx, TaskDependencyDialog.tsx, docs/TAURI.md "Desktop end-to-end tests"):
// - after a click on the first, a middle and the last of 60 tasks the detail card is in the window —
//   1200×800 with the page tree and the inspector open (the list's column is narrower than 760 px,
//   so the card cannot stand beside it), 820×1024 and the phone's 412×915 —, and the row that was
//   clicked is still there, above the card, not moved further than the card needs; on the phone the
//   card ends above the pill;
// - the same with the filters open above the list, at 1200×800 and 412×915: the list starts lower,
//   and the card still ends in the window;
// - opening the filters while a task's card is already open leaves the filters where they can be
//   used, at 1200×800 and 412×915: beside the picked row the list moves up for the card, but only
//   until "Filters" reaches the top of the pane; with the picked row far below, the list stays where
//   the user has it, also while a search is typed;
// - with a pane split top and bottom at 1200×800 the card is shorter than its pane and stays inside
//   its pane;
// - a `⛔` chip leads to a row wholly below the docked card and to one above the pane, and brings
//   either into view above the card;
// - on a phone on its side (844×390) the list and the card stay beside each other and the card, taller
//   than what is left of the window, ends above the pill and scrolls inside itself to its buttons;
// - Esc in a date field of the card closes the popover and gives the focus back to its button, and
//   Esc again closes the card and gives it back to the task's checkbox;
// - the dependency dialog keeps its footer ("Done") in the window with ten blockers, at 1200×800,
//   412×915 and 844×390;
// - the filter chips of the Tasks view are all inside the window and the count does not wrap onto a
//   line of its own, in Polish, German and English at 1200×800;
// - a task's `⛔` chips follow the blocker: marked done on disk (a sync, another editor), the chip of
//   the task that waited turns "closed" with no reload, and back.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const LIST_NOTE = 'Lista QA';
const COUNT = 60;
const LIST_BODY = [
  `# ${LIST_NOTE}`,
  '',
  ...Array.from({ length: COUNT }, (_, i) => `- [ ] Zadanie numer ${String(i + 1).padStart(2, '0')} — zażółć gęślą jaźń`),
  '',
].join('\n');
/** The task's id in the list: `<page>#L<0-based line>`. */
const taskId = (n) => `${LIST_NOTE}.md#L${n + 2}`;

const DEPS_NOTE = 'Zależności i okno';
const DEPS_SUBJECT = 'Zadanie zależne od dziesięciu';
const depsBody = () =>
  [
    `# ${DEPS_NOTE}`,
    '',
    `- [ ] ${DEPS_SUBJECT} ⛔ ${Array.from({ length: 10 }, (_, i) => `b${i + 1}`).join(',')}`,
    ...Array.from({ length: 10 }, (_, i) => `- [ ] Blokujące zadanie ${i + 1} 🆔 b${i + 1}`),
    '',
  ].join('\n');

const sizeOf = async (app) => (await app.state()).window;

/**
 * The layout meant is the one on screen. The exact size is not asked about: a desktop window may
 * come out smaller than asked for (a CI Mac's screen gives 1024×656 for 1200×800), and what these
 * tests are about — the card, the footer, the chips inside the window — holds at the size it has.
 */
async function assertShell(app, shell) {
  const pill = await app.exists({ objectName: 'mobile-pill' });
  const win = await sizeOf(app);
  assert.equal(
    pill ? 'phone' : 'desktop',
    shell,
    `the ${shell} shell was meant, in a window of ${win.width}×${win.height}`,
  );
}

async function openTasks(app, text, ready) {
  fs.writeFileSync(path.join(await app.vault(), `${text.note}.md`), text.body);
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  await until(async () => (await ready()).length > 0, 'the watcher indexes the note and Tasks lists it', 30_000);
  await app.idle();
}

/**
 * The app started anew in a notebook without the notes of the tests before: the list is sorted by
 * date and then by text, so their tasks (hundreds) would stand above those of `note`. So would the
 * task of the first journal in English ("Write your first note…"), which the app puts into the
 * language that is chosen.
 */
async function restartWithOnly(note, args) {
  const vault = await (await session.app()).vault();
  for (const folder of [vault, path.join(vault, 'journals')]) {
    for (const name of fs.existsSync(folder) ? fs.readdirSync(folder) : []) {
      if (name.endsWith('.md') && name !== `${note}.md`) fs.rmSync(path.join(folder, name));
    }
  }
  return session.restart(args);
}

const rowItems = async (app) =>
  (await app.find({ type: 'div', limit: 1000, visibleOnly: false }))
    .filter((item) => item.objectName.startsWith(`task-row-text-${LIST_NOTE}.md#L`))
    .sort((a, b) => a.geometry.y - b.geometry.y);

/** In the phone's shell the card ends above the pill (a window without one has nothing to clear). */
async function assertAbovePill(app, card, label) {
  const [pill] = await app.find({ objectName: 'mobile-pill' });
  if (!pill) return;
  assert.ok(
    card.geometry.y + card.geometry.height <= pill.geometry.y + 1,
    `${label}: the card ${JSON.stringify(card.geometry)} goes under the pill ${JSON.stringify(pill.geometry)}`,
  );
}

/**
 * Clicks the task `n`'s row, and checks that its card is in the window and the row too, above it.
 * The row may move only as far as it takes to clear the card, and to bring up a card that cannot
 * stand in the window because the list starts too low.
 */
async function pickAndCheck(app, n, label) {
  const [list] = await app.find({ objectName: 'tasks-workspace-host', visibleOnly: false });
  const [row] = await app.find({ objectName: `task-row-text-${taskId(n)}`, visibleOnly: false });
  assert.ok(row, `${label}: the row of task ${n} exists`);
  // The whole row, with what stands under its text.
  const [rowBox] = await app.find({ objectName: `task-row-${taskId(n)}`, visibleOnly: false });
  const below =
    rowBox.geometry.y + rowBox.geometry.height - (row.geometry.y + row.geometry.height / 2);
  const clicked = await app.click({ handle: row.handle });
  await app.waitFor({ objectName: 'task-detail-card' });
  await app.idle();
  const win = await sizeOf(app);
  const [card] = await app.find({ objectName: 'task-detail-card' });
  assert.ok(card, `${label}: the card opens`);
  assert.equal(card.onScreen, true, `${label}: the card is in the window ${JSON.stringify(card.geometry)} in ${win.width}×${win.height}`);
  assert.ok(
    card.geometry.y >= 0 && card.geometry.y + card.geometry.height <= win.height + 1,
    `${label}: the whole card is inside the window: ${JSON.stringify(card.geometry)} in ${win.width}×${win.height}`,
  );
  await assertAbovePill(app, card, label);
  const [after] = await app.find({ objectName: `task-row-text-${taskId(n)}`, visibleOnly: false });
  assert.equal(after.onScreen, true, `${label}: the clicked row is still in the window`);
  const middle = after.geometry.y + after.geometry.height / 2;
  assert.ok(
    middle <= card.geometry.y + 1,
    `${label}: the row (middle ${middle}) is not under the card (top ${card.geometry.y})`,
  );
  // The row moves up by what the card would cover of it and a gap of 8 px, and no further: one that
  // the card does not reach stays where it was clicked.
  // The card's place ends 8 px above the window's lower edge or the pill.
  const [pill] = await app.find({ objectName: 'mobile-pill' });
  const lowest = (pill ? pill.geometry.y : win.height) - 8;
  const lacked = Math.max(0, list.geometry.y + card.geometry.height - lowest);
  const covered = Math.max(0, clicked.y + below + 8 - card.geometry.y) + lacked;
  const moved = clicked.y - middle;
  assert.ok(
    moved >= -8 && moved <= covered + 8,
    `${label}: the row went from ${clicked.y} to ${middle}, the card covered ${covered} px of it`,
  );
  await app.click({ objectName: 'task-detail-close' });
  await app.waitFor({ objectName: 'task-detail-card', gone: true });
  return card;
}

async function checkCardAtThreePlaces(app, name, shell) {
  await assertShell(app, shell);
  await openTasks(app, { note: LIST_NOTE, body: LIST_BODY }, () =>
    app.find({ objectName: `task-row-text-${taskId(COUNT - 1)}`, visibleOnly: false }),
  );
  const rows = await rowItems(app);
  assert.ok(rows.length >= COUNT, `${name}: ${rows.length} rows listed`);
  // First, a middle one and the last, by their place in the list.
  const pick = [rows[0], rows[Math.floor(rows.length / 2)], rows[rows.length - 1]].map((row) =>
    Number(row.objectName.slice(`task-row-text-${LIST_NOTE}.md#L`.length)) - 2,
  );
  for (const n of pick) {
    await pickAndCheck(app, n, `${name}, task ${n + 1}`);
  }
  await app.assertNoJsErrors();
}

test('1200×800 with the tree and the inspector: the card is in the window after a click on the first, a middle and the last task', async () => {
  const app = await session.app();
  assert.ok(await app.exists({ objectName: 'inspector' }), 'the inspector is open');
  await checkCardAtThreePlaces(app, '1200×800', 'desktop');
});

test('820×1024: the card is in the window after a click on the first, a middle and the last task', async () => {
  const app = await session.restart(['--size', '820x1024']);
  await checkCardAtThreePlaces(app, '820×1024', 'desktop');
});

test('844×390 (a phone on its side): the card beside the list ends above the pill and scrolls to its buttons', async () => {
  const app = await session.restart(['--size', '844x390']);
  await openTasks(app, { note: LIST_NOTE, body: LIST_BODY }, () =>
    app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false }),
  );
  const [row] = await app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false });
  await app.click({ handle: row.handle });
  await app.waitFor({ objectName: 'task-detail-card' });
  await app.idle();
  const [card] = await app.find({ objectName: 'task-detail-card' });
  const [after] = await app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false });
  assert.ok(after.geometry.x + after.geometry.width <= card.geometry.x, 'the card stands beside the list');
  const [pill] = await app.find({ objectName: 'mobile-pill' });
  assert.ok(pill, 'a phone on its side has the pill');
  assert.ok(card.geometry.y >= 0, JSON.stringify(card.geometry));
  await assertAbovePill(app, card, '844×390');
  // A date popover opens where it can be seen, not under the card's lower edge.
  await app.click({ objectName: 'task-detail-reminder-btn' });
  await app.waitFor({ objectName: 'task-date-popover' });
  await app.idle();
  const [popover] = await app.find({ objectName: 'task-date-popover' });
  const [around] = await app.find({ objectName: 'task-detail-card' });
  assert.equal(popover?.onScreen, true, `the popover ${JSON.stringify(popover?.geometry)} is out of sight in ${JSON.stringify(around.geometry)}`);
  await app.key('Escape');
  await app.waitFor({ objectName: 'task-date-popover', gone: true });
  // The last button of the card is reached inside it: clicking it opens the note.
  await app.click({ objectName: 'task-detail-open-note-btn' });
  await app.waitFor({ route: 'page' });
  await app.assertNoJsErrors();
});

test('Esc in a date field of the card closes the popover, then the card, and the focus comes back each time', async () => {
  const app = await session.restart(['--size', '1200x800']);
  await openTasks(app, { note: LIST_NOTE, body: LIST_BODY }, () =>
    app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false }),
  );
  await app.state(); // starts the focus tracker
  const [row] = await app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false });
  await app.click({ handle: row.handle });
  await app.waitFor({ objectName: 'task-detail-card' });
  await app.click({ objectName: 'task-detail-due-btn' });
  await app.waitFor({ objectName: 'task-date-popover' });
  await app.click({ objectName: 'task-date-input' });
  await app.key('Escape');
  await app.waitFor({ objectName: 'task-date-popover', gone: true });
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'task-detail-due-btn',
    'the focus is on the popover’s button',
  );
  assert.ok(await app.exists({ objectName: 'task-detail-card' }), 'the card stays');
  await app.key('Escape');
  await app.waitFor({ objectName: 'task-detail-card', gone: true });
  await until(async () => {
    const focused = (await app.state()).focusedItem;
    return focused?.type === 'checkbox' && focused.text.includes('Zadanie numer 01');
  }, 'the focus is on the task’s checkbox');
  await app.assertNoJsErrors();
});

test('with the filters open above the list the card is still in the window: 1200×800 and 412×915', async () => {
  for (const [size, name, shell] of [
    ['1200x800', '1200×800', 'desktop'],
    ['412x915', '412×915', 'phone'],
  ]) {
    const app = await session.restart(['--size', size]);
    await app.control.call('navigate', { route: 'tasks' });
    await app.waitFor({ objectName: 'tasks-filter-toggle' });
    await app.click({ objectName: 'tasks-filter-toggle' });
    await app.waitFor({ objectName: 'tasks-filter-search' });
    try {
      await checkCardAtThreePlaces(app, `${name}, filters open`, shell);
    } finally {
      // The app keeps them open: the other tests are about the list without them.
      await app.click({ objectName: 'tasks-filter-toggle' });
      await app.waitFor({ objectName: 'tasks-filter-search', gone: true });
    }
  }
});

test('412×915 (the phone): the card is in the window above the pill after a click on the first, a middle and the last task', async () => {
  const app = await session.restart(['--size', '412x915']);
  await checkCardAtThreePlaces(app, '412×915', 'phone');
});

async function openDependencyDialog(app) {
  await openTasks(app, { note: DEPS_NOTE, body: depsBody() }, async () =>
    app.find({ type: 'checkbox', text: DEPS_SUBJECT, within: await app.handleOf('tasks-view') }),
  );
  const [subject] = await app.find({
    type: 'checkbox',
    text: DEPS_SUBJECT,
    within: await app.handleOf('tasks-view'),
  });
  await app.click({ handle: subject.handle }, { button: 'right' });
  await app.waitFor({ objectName: 'task-status-menu' });
  await app.click({ objectName: 'task-status-dependencies' });
  await app.waitFor({ objectName: 'task-deps-dialog' });
  await app.idle();
}

async function checkFooter(app, name, shell) {
  await assertShell(app, shell);
  await openDependencyDialog(app);
  const win = await sizeOf(app);
  if (shell === 'phone') {
    // Both have the pill: the phone on its side is the one with no height to give away.
    const onItsSide = name === '844×390';
    assert.equal(win.width > win.height, onItsSide, `${name}: the window is ${win.width}×${win.height}`);
    if (onItsSide) assert.ok(win.height <= 500, `${name}: the window is ${win.height} px high`);
  }
  const current = await app.handleOf('task-deps-current');
  // All ten blockers are listed; they need not all be in view.
  const listed = await app.find({ text: 'Blokujące zadanie', within: current, limit: 50, visibleOnly: false });
  assert.ok(listed.length >= 10, `${name}: ${listed.length} blockers listed`);
  const [done] = await app.find({ objectName: 'task-deps-done' });
  assert.ok(done, `${name}: "Done" is there`);
  assert.equal(done.onScreen, true, `${name}: "Done" is in the window ${JSON.stringify(done.geometry)} in ${win.width}×${win.height}`);
  assert.ok(
    done.geometry.y >= 0 && done.geometry.y + done.geometry.height <= win.height,
    `${name}: "Done" ends inside the window: ${JSON.stringify(done.geometry)} in ${win.width}×${win.height}`,
  );
  const [box] = await app.find({ objectName: 'task-deps-dialog' });
  assert.ok(box.geometry.y + box.geometry.height <= win.height, `${name}: the dialog ends inside the window: ${JSON.stringify(box.geometry)}`);
  // It can be pressed, not only seen.
  await app.click({ handle: done.handle });
  await app.waitFor({ objectName: 'task-deps-dialog', gone: true });
  await app.assertNoJsErrors();
}

test('the dependency dialog keeps "Done" in the window with ten blockers: 1200×800', async () => {
  const app = await session.restart(['--size', '1200x800']);
  await checkFooter(app, '1200×800', 'desktop');
});

test('the dependency dialog keeps "Done" in the window with ten blockers: 412×915', async () => {
  const app = await session.restart(['--size', '412x915']);
  await checkFooter(app, '412×915', 'phone');
});

test('the dependency dialog keeps "Done" in the window with ten blockers: 844×390', async () => {
  const app = await session.restart(['--size', '844x390']);
  await checkFooter(app, '844×390', 'phone');
});

test('the filter chips are all in the window and the count does not wrap onto a line of its own: de, en, pl at 1200×800', async () => {
  const app = await session.restart(['--size', '1200x800']);
  // Three-digit counts make every chip wider ("Wszystkie 712"), as in a notebook of hundreds of tasks.
  const many = [
    ...Array.from({ length: 650 }, (_, i) => `- [ ] Dużo ${i + 1}`),
    ...Array.from({ length: 12 }, (_, i) => `- [x] Zrobione ${i + 1} ✅ 2026-12-01`),
  ];
  fs.writeFileSync(path.join(await app.vault(), 'Dużo zadań.md'), `# Dużo zadań\n\n${many.join('\n')}\n`);
  await openTasks(app, { note: LIST_NOTE, body: LIST_BODY }, () =>
    app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false }),
  );
  await until(
    async () => (await app.find({ type: 'button', text: '7', limit: 100 })).some((b) => /\b7\d\d$/.test(b.text ?? '')),
    'the long note is indexed (the chip "Wszystkie" counts over 700)',
    60_000,
  );
  // (Polish last: the tests after this one read the texts `finishSetup` chose.)
  for (const language of ['de', 'en', 'pl']) {
    await app.control.call('set', { key: 'language', value: language });
    await sleep(250);
    await app.idle();
    const win = await sizeOf(app);
    const view = await app.handleOf('tasks-view');
    const [host] = await app.find({ objectName: 'tasks-workspace-host' });
    const buttons = await app.find({ type: 'button', within: view, limit: 200 });
    const chips = buttons.filter(
      (item) => item.geometry.y < 330 && item.geometry.height < 40 && /\d$/.test((item.text ?? '').trim()),
    );
    assert.ok(
      chips.length >= 5,
      `${language}: the filter chips are there (${chips.length} of ${JSON.stringify(buttons.slice(0, 15).map((b) => [b.text, b.geometry.y, b.geometry.height]))})`,
    );
    for (const chip of chips) {
      assert.ok(
        chip.geometry.x >= host.geometry.x - 1 &&
          chip.geometry.x + chip.geometry.width <= host.geometry.x + host.geometry.width + 1,
        `${language}: the chip "${chip.text}" ${JSON.stringify(chip.geometry)} sticks out of the column ${JSON.stringify(host.geometry)}`,
      );
    }
    // The count of open tasks (a number in the header's own line, beside the title) does not wrap
    // onto a line of its own under the buttons.
    const open = /(\d+)$/.exec((chips[0].text ?? '').trim())?.[1];
    const numbers = (await app.find({ text: open, exact: true, within: view, limit: 50 })).filter(
      (item) => item.geometry.y < 110,
    );
    const [count] = numbers.sort((a, b) => a.geometry.x - b.geometry.x);
    assert.ok(count, `${language}: the count is shown in the header`);
    assert.ok(count.geometry.x + count.geometry.width <= win.width, `${language}: the count is in the window`);
  }
  await app.assertNoJsErrors();
});

const CHAIN_NOTE = 'Łańcuch zależności';
const chain = (first, second) =>
  [
    `# ${CHAIN_NOTE}`,
    '',
    `- ${first} Wylać fundament 🆔 fund`,
    `- ${second} Postawić ściany ⛔ fund`,
    '- [ ] Dach ⛔ fund,brak 📅 2099-12-30',
    '- [ ] Kura 🆔 kura ⛔ jajko',
    '- [ ] Jajko 🆔 jajko ⛔ kura',
    '',
  ].join('\n');

test('a task\'s ⛔ chips follow the blocker when it is done on disk, with no reload; missing ids and a cycle are shown', async () => {
  // Drop Dużo zadań.md (662 tasks) left by the filter-chips test so virtualization does not unmount
  // Łańcuch zależności.md off-screen past row 660.
  const app = await restartWithOnly(CHAIN_NOTE, ['--size', '1200x800']);
  const file = path.join(await app.vault(), `${CHAIN_NOTE}.md`);
  fs.writeFileSync(file, chain('[ ]', '[ ]'));
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' });
  const id = (line) => `${CHAIN_NOTE}.md#L${line}`;
  const has = async (objectName) => (await app.find({ objectName, visibleOnly: false })).length > 0;
  await until(() => has(`task-dep-open-${id(3)}-fund`), 'the walls wait for the foundation (red chip)', 30_000);
  assert.ok(await has(`task-dep-open-${id(4)}-fund`), 'the roof waits for it, too');
  assert.ok(await has(`task-dep-missing-${id(4)}-brak`), 'an id no task has is the chip `brak?`');
  assert.ok(await has(`task-dep-cycle-${id(5)}`) && (await has(`task-dep-cycle-${id(6)}`)), 'both ends of the cycle are flagged');
  assert.ok(!(await has(`task-dep-cycle-${id(4)}`)), 'the roof is on no cycle');

  // A sync marks the foundation done in the file: the chips follow.
  fs.writeFileSync(file, chain('[x]', '[ ]').replace('🆔 fund', '🆔 fund ✅ 2099-01-01'));
  await until(() => has(`task-dep-closed-${id(3)}-fund`), 'the chip of the walls turns finished', 30_000);
  assert.ok(await has(`task-dep-closed-${id(4)}-fund`), 'so does the roof\'s');
  assert.ok(!(await has(`task-dep-open-${id(3)}-fund`)), 'no red chip is left');

  // Reopened on disk: waiting again.
  fs.writeFileSync(file, chain('[ ]', '[ ]'));
  await until(() => has(`task-dep-open-${id(3)}-fund`), 'the chip is red again', 30_000);
  await app.assertNoJsErrors();
});

/** "Filters" and the search field, both in the pane; `label` says when. */
async function assertFiltersInPane(app, label) {
  const [pane] = await app.find({ type: 'main' });
  const [toggle] = await app.find({ objectName: 'tasks-filter-toggle', visibleOnly: false });
  const [search] = await app.find({ objectName: 'tasks-filter-search', visibleOnly: false });
  for (const [what, item] of [['"Filters"', toggle], ['the search field', search]]) {
    assert.equal(
      item?.onScreen,
      true,
      `${label}: ${what} is on screen, at ${JSON.stringify(item?.geometry)} in the pane ${JSON.stringify(pane.geometry)}`,
    );
  }
  return { pane, toggle };
}

test('opening the filters while a task card is open keeps the filters in the pane: 1200×800 and 412×915', async () => {
  for (const [size, name, shell] of [
    ['1200x800', '1200×800', 'desktop'],
    ['412x915', '412×915', 'phone'],
  ]) {
    const app = await restartWithOnly(LIST_NOTE, ['--size', size]);
    await assertShell(app, shell);
    await openTasks(app, { note: LIST_NOTE, body: LIST_BODY }, () =>
      app.find({ objectName: `task-row-text-${taskId(COUNT - 1)}`, visibleOnly: false }),
    );
    const closeFilters = async () => {
      if (await app.exists({ objectName: 'tasks-filter-search' })) {
        await app.click({ objectName: 'tasks-filter-toggle' });
        await app.waitFor({ objectName: 'tasks-filter-search', gone: true });
        await app.idle();
      }
    };
    const pick = async (n) => {
      const [row] = await app.find({ objectName: `task-row-text-${taskId(n)}`, visibleOnly: false });
      assert.ok(row, `${name}: the row of task ${n + 1} exists`);
      await app.click({ handle: row.handle });
      await app.waitFor({ objectName: 'task-detail-card' });
      await app.idle();
      const [card] = await app.find({ objectName: 'task-detail-card' });
      const [after] = await app.find({ objectName: `task-row-text-${taskId(n)}`, visibleOnly: false });
      assert.ok(
        after.onScreen && after.geometry.y + after.geometry.height / 2 <= card.geometry.y + 1,
        `${name}: the picked row ${JSON.stringify(after.geometry)} is above the card ${JSON.stringify(card.geometry)}`,
      );
    };
    // The top of the view: it moves with a scroll only, not with what opens or wraps under it.
    const viewTop = async () =>
      (await app.find({ objectName: 'tasks-view', visibleOnly: false }))[0].geometry.y;
    await closeFilters();
    try {
      // The first row, with the user at it: the list moves up for the card, and the filters win
      // where the two do not both fit (a phone; the lower window of a CI Mac).
      await pick(0);
      const [before] = await app.find({ objectName: 'tasks-filter-toggle', visibleOnly: false });
      assert.equal(before.onScreen, true, `${name}: "Filters" can be clicked without a scroll`);
      await app.click({ objectName: 'tasks-filter-toggle' });
      await app.waitFor({ objectName: 'tasks-filter-search' });
      await app.idle();
      const { pane, toggle } = await assertFiltersInPane(app, `${name}, opened beside the picked row`);
      const [card] = await app.find({ objectName: 'task-detail-card', visibleOnly: false });
      const [pill] = await app.find({ objectName: 'mobile-pill' });
      const lowest = pill ? pill.geometry.y : pane.geometry.y + pane.geometry.height;
      const whole = card.geometry.y + card.geometry.height <= lowest + 1;
      // 8 px under the pane's top, where it stops.
      const atTop = toggle.geometry.y - pane.geometry.y <= 10;
      assert.ok(
        whole || atTop,
        `${name}: the card ${JSON.stringify(card.geometry)} is cut off, and the list could still move up: "Filters" ${JSON.stringify(toggle.geometry)} in the pane ${JSON.stringify(pane.geometry)}`,
      );
      await app.click({ objectName: 'task-detail-close' });
      await app.waitFor({ objectName: 'task-detail-card', gone: true });
      await closeFilters();

      // A row far down, with the user back at the top of the list: nothing moves.
      await pick(40);
      await app.control.call('scroll', {
        x: Math.round(pane.geometry.x + pane.geometry.width / 2),
        y: pane.geometry.y + 40,
        dy: -99_000,
      });
      await app.idle();
      const top = await viewTop();
      assert.ok(top >= pane.geometry.y - 1, `${name}: the list is at its top (${top})`);
      await app.click({ objectName: 'tasks-filter-toggle' });
      await app.waitFor({ objectName: 'tasks-filter-search' });
      await app.idle();
      await assertFiltersInPane(app, `${name}, opened far from the picked row`);
      assert.equal(await viewTop(), top, `${name}: opening the filters does not scroll the list`);
      await app.click({ objectName: 'tasks-filter-search' });
      await app.type('zadanie');
      await app.waitFor({ objectName: 'tasks-active-filter-search' });
      await app.idle();
      await assertFiltersInPane(app, `${name}, a search typed`);
      assert.equal(await viewTop(), top, `${name}: typing a search does not scroll the list`);
    } finally {
      if (await app.exists({ objectName: 'tasks-filters-reset' })) {
        await app.click({ objectName: 'tasks-filters-reset' });
        await app.waitFor({ objectName: 'tasks-filters-reset', gone: true });
      }
      if (await app.exists({ objectName: 'task-detail-close' })) {
        await app.click({ objectName: 'task-detail-close' });
        await app.waitFor({ objectName: 'task-detail-card', gone: true });
      }
      await closeFilters();
    }
    await app.assertNoJsErrors();
  }
});

test('1200×800 with a pane split top and bottom: the card is shorter than its pane and stays inside it', async () => {
  const app = await restartWithOnly(LIST_NOTE, ['--size', '1200x800']);
  await openTasks(app, { note: LIST_NOTE, body: LIST_BODY }, () =>
    app.find({ objectName: `task-row-text-${taskId(COUNT - 1)}`, visibleOnly: false }),
  );
  await app.control.call('command', { id: 'toggle-split' });
  await app.waitFor({ objectName: 'split-orientation-btn' });
  try {
    const win = await sizeOf(app);
    const [initialSplit] = await app.find({ objectName: 'split-view-pane', visibleOnly: false });
    assert.ok(initialSplit, 'split view opened alongside Tasks');
    if (initialSplit.geometry.y <= win.height * 0.3) {
      await app.click({ objectName: 'split-orientation-btn' });
    }
    const splitPane = await until(async () => {
      const [sp] = await app.find({ objectName: 'split-view-pane', visibleOnly: false });
      return sp && sp.geometry.y > win.height * 0.3 ? sp : null;
    }, 'split pane sits below Tasks pane');
    const [row] = await app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false });
    assert.ok(row, 'first task row exists');
    await app.click({ handle: row.handle });
    await app.waitFor({ objectName: 'task-detail-card' });
    await app.idle();
    const [tabstripBtn] = await app.find({ objectName: 'tabstrip-split-dir-btn' });
    assert.ok(tabstripBtn, 'tabstrip split orientation button exists');
    const [card] = await app.find({ objectName: 'task-detail-card' });
    assert.ok(card, 'task detail card opened');
    const topPaneTop = tabstripBtn.geometry.y + tabstripBtn.geometry.height;
    const topPaneHeight = splitPane.geometry.y - topPaneTop;
    assert.equal(
      card.onScreen,
      true,
      `card is on screen in top split pane ${JSON.stringify(card.geometry)}`,
    );
    assert.ok(
      card.geometry.height < topPaneHeight,
      `card height ${card.geometry.height} is shorter than top pane height ${topPaneHeight}`,
    );
    assert.ok(
      card.geometry.y >= topPaneTop - 2 && card.geometry.y + card.geometry.height <= splitPane.geometry.y + 2,
      `card ${JSON.stringify(card.geometry)} stays inside top pane [${topPaneTop}, ${splitPane.geometry.y}]`,
    );
    const [after] = await app.find({ objectName: `task-row-text-${taskId(0)}`, visibleOnly: false });
    assert.equal(after?.onScreen, true, 'picked row is on screen inside the top pane');
    const middle = after.geometry.y + after.geometry.height / 2;
    assert.ok(
      middle <= card.geometry.y + 1,
      `picked row (middle ${middle}) is above the card (top ${card.geometry.y})`,
    );
  } finally {
    if (await app.exists({ objectName: 'task-detail-close' })) {
      await app.click({ objectName: 'task-detail-close' });
      await app.waitFor({ objectName: 'task-detail-card', gone: true });
    }
    if (await app.exists({ objectName: 'split-view-pane' })) {
      await app.control.call('command', { id: 'toggle-split' });
      await app.waitFor({ objectName: 'split-view-pane', gone: true });
    }
  }
  await app.assertNoJsErrors();
});

test('1200×800: a ⛔ chip brings the row it leads to into view above the card, from far below and from far above', async () => {
  const deepNote = 'Głęboka zależność';
  // In the order of the list: the one with a date first, the others by their text (ż after z).
  const deepBody = [
    `# ${deepNote}`,
    '',
    '- [ ] Pierwsze zadanie z zależnością ⛔ dolne 📅 2020-01-01',
    '- [ ] Aż na górze listy — łąka 🆔 gorne',
    ...Array.from({ length: 54 }, (_, i) => `- [ ] Zadanie wypełniające ${String(i + 1).padStart(2, '0')}`),
    '- [ ] Żadne nie stoi niżej — zażółć gęślą jaźń 🆔 dolne ⛔ gorne',
    '',
  ].join('\n');
  const topId = `${deepNote}.md#L2`;
  const upperId = `${deepNote}.md#L3`;
  const bottomId = `${deepNote}.md#L58`;
  const app = await restartWithOnly(deepNote, ['--size', '1200x800']);
  await openTasks(app, { note: deepNote, body: deepBody }, async () => {
    const top = await app.find({ objectName: `task-row-text-${topId}`, visibleOnly: false });
    const bottom = await app.find({ objectName: `task-row-text-${bottomId}`, visibleOnly: false });
    return top.length > 0 && bottom.length > 0 ? bottom : [];
  });
  const [topRow] = await app.find({ objectName: `task-row-text-${topId}`, visibleOnly: false });
  await app.click({ handle: topRow.handle });
  await app.waitFor({ objectName: 'task-detail-card' });
  await app.idle();
  const [initialCard] = await app.find({ objectName: 'task-detail-card' });
  const [targetBefore] = await app.find({ objectName: `task-row-text-${bottomId}`, visibleOnly: false });
  assert.ok(
    targetBefore.geometry.y >= initialCard.geometry.y + initialCard.geometry.height,
    `target row ${JSON.stringify(targetBefore.geometry)} starts wholly below the card ${JSON.stringify(initialCard.geometry)}`,
  );
  const [chip] = await app.find({
    objectName: `task-dep-open-${topId}-dolne`,
    within: initialCard.handle,
    visibleOnly: false,
  });
  assert.ok(chip, 'dependency chip is present inside the detail card');
  await app.click({ handle: chip.handle });
  await until(async () => {
    const [detailText] = await app.find({ objectName: 'task-detail-text' });
    return detailText?.text?.includes('Żadne nie stoi niżej') ? detailText : null;
  }, 'detail card switched to the bottom blocking task');
  await app.idle();
  const [cardAfter] = await app.find({ objectName: 'task-detail-card' });
  const [targetAfter] = await app.find({ objectName: `task-row-text-${bottomId}`, visibleOnly: false });
  assert.equal(targetAfter?.onScreen, true, 'jumped-to row is on screen');
  const middle = targetAfter.geometry.y + targetAfter.geometry.height / 2;
  assert.ok(
    middle <= cardAfter.geometry.y + 1,
    `jumped-to row (middle ${middle}) scrolled above the card (top ${cardAfter.geometry.y})`,
  );

  // And back up: that task waits for one whose row is above the pane now.
  const [pane] = await app.find({ type: 'main' });
  const [upperBefore] = await app.find({ objectName: `task-row-text-${upperId}`, visibleOnly: false });
  assert.ok(
    upperBefore.geometry.y + upperBefore.geometry.height <= pane.geometry.y,
    `the upper row ${JSON.stringify(upperBefore.geometry)} is wholly above the pane ${JSON.stringify(pane.geometry)}`,
  );
  const [chipUp] = await app.find({
    objectName: `task-dep-open-${bottomId}-gorne`,
    within: cardAfter.handle,
    visibleOnly: false,
  });
  assert.ok(chipUp, 'the lower task has a dependency chip, too');
  await app.click({ handle: chipUp.handle });
  await until(async () => {
    const [detailText] = await app.find({ objectName: 'task-detail-text' });
    return detailText?.text?.includes('Aż na górze listy') ? detailText : null;
  }, 'detail card switched to the upper blocking task');
  await app.idle();
  const [cardUp] = await app.find({ objectName: 'task-detail-card' });
  const [upperAfter] = await app.find({ objectName: `task-row-text-${upperId}`, visibleOnly: false });
  assert.equal(upperAfter?.onScreen, true, `the upper row ${JSON.stringify(upperAfter?.geometry)} is on screen`);
  assert.ok(
    upperAfter.geometry.y + upperAfter.geometry.height / 2 <= cardUp.geometry.y + 1,
    `the upper row ${JSON.stringify(upperAfter.geometry)} is above the card ${JSON.stringify(cardUp.geometry)}`,
  );
  await app.click({ objectName: 'task-detail-close' });
  await app.waitFor({ objectName: 'task-detail-card', gone: true });
  await app.assertNoJsErrors();
});
