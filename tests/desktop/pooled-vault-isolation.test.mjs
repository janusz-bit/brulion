// SPDX-License-Identifier: MIT
//
// The warm-process pool, with the real app (lib/pool.mjs, lib/app.mjs `acquirePooledApp`): the one
// running app is lent to suite after suite, and what a suite leaves in it must not reach the next.
// "Test A" and "test B" here are two suites that each fill the app with their own traces — a
// notebook file named `Żółć.md`, an open tab, a toast, a dialog, a draft in the page, a search, a
// setting, what the page keeps in its `localStorage` — and are given the app in the order A, B, B, A
// (B, A, A, B for a reversed run: `scripts/desktop-test.sh --reverse`), so that each is once the
// one before and once the one after the other. Each is handed an app that is — in every part this
// looks at — what the first suite found it in, and holds nothing of the other. All of it in one
// process of the app.
//
// Not a pooled suite itself: it asks the pool for its leases (that is what it tests), so it runs
// in a process of its own, pooled run or not.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, test } from 'node:test';
import { acquirePooledApp, pool, shutdownPool, until } from './lib/app.mjs';
import { reverseRequested } from './lib/pool.mjs';

after(() => shutdownPool());

/** What each of the two suites leaves behind: its name for the note, the toast, and so on. */
const SUITES = {
  A: {
    note: 'Żółć',
    text: 'Zażółć gęślą jaźń A 🙂',
    draft: 'szkic A, nie dodany',
    search: 'gęślą A',
    dark: true,
  },
  B: {
    note: 'Źdźbło',
    text: 'Źdźbło trawy B ☘',
    draft: 'szkic B, nie dodany',
    search: 'trawy B',
    dark: false,
  },
};

/** What of the app a suite could have changed and the next must not find changed. */
async function snapshot(app) {
  const state = await app.state();
  const notes = [];
  const walk = (folder, prefix = '') => {
    for (const entry of fs.readdirSync(folder, { withFileTypes: true })) {
      if (entry.name.startsWith('.')) {
        continue;
      }
      const relative = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        walk(path.join(folder, entry.name), relative);
      } else {
        notes.push(relative.replace(/\d{4}-\d{2}-\d{2}/, '<today>'));
      }
    }
  };
  walk(await app.vault());
  const settings = await app.control.call('settings');
  return {
    route: state.currentRoute,
    popups: state.openPopups,
    toasts: (state.lastToasts ?? []).map((toast) => toast.text),
    files: notes.sort(),
    dark: settings.dark ?? settings.settings?.dark,
    tabs: (await app.find({ type: 'tab' })).map((tab) => tab.text),
    // The page's own storage, as a user sees it: whether the filters of Tasks are open.
    filters: await filtersOpen(app),
  };
}

async function filtersOpen(app) {
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-filter-toggle' });
  await app.idle();
  const open = await app.exists({ objectName: 'tasks-filter-search' });
  await app.control.call('navigate', { route: 'journal' });
  await app.idle();
  return open;
}

/** Fills the app with what suite `name` leaves in it. */
async function leaveTraces(app, name) {
  const mine = SUITES[name];
  // A file of the notebook, with Polish letters in its name, shown in the page tree and opened
  // in a tab of its own.
  await app.writeNote(`${mine.note}.md`, `- ${mine.text}\n`);
  await app.control.call('open', { ref: mine.note });
  await app.waitFor({ text: mine.text }, 20_000);
  assert.ok((await app.find({ type: 'tab' })).length > 0, 'a tab is open');
  // A setting.
  await app.control.call('set', { key: 'dark', value: mine.dark });
  // What the page keeps in `localStorage`.
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-filter-toggle' });
  await app.click({ objectName: 'tasks-filter-toggle' });
  await app.waitFor({ objectName: 'tasks-filter-search' });
  await app.control.call('navigate', { route: 'journal' });
  await app.idle();
  // A toast: creating a folder through the app's modal emits "Utworzono folder „Folder …"".
  await app.control.call('command', { id: 'new-folder' });
  await app.waitFor({ objectName: 'folder-create-modal' });
  await app.click({ objectName: 'folder-name-input' });
  await app.type(`Folder ${mine.note}`);
  await app.key('Return');
  await app.waitFor({ objectName: 'folder-create-modal', gone: true });
  await until(
    async () =>
      ((await app.state()).lastToasts ?? []).some((toast) => toast.text.includes(mine.note)),
    'a toast is shown',
  );
  // An unsaved draft in today's journal append input.
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.waitFor({ objectName: 'outliner-append-input' });
  await app.type(mine.draft);
  // A dialog left open: the quick switcher (Ctrl+O), with a half-typed query.
  await app.key('Ctrl+O');
  const open = await until(async () => {
    const now = await app.state();
    return now.openPopups.some((popup) => popup.type === 'dialog') ? now : null;
  }, 'the switcher opens');
  assert.equal(open.focusedItem?.tag, 'input', JSON.stringify(open.focusedItem));
  await app.type(mine.search);
  assert.ok((await app.state()).openPopups.length > 0, 'a dialog is left open');
}

/** What of suite `other` is found in the app: its note, its text, its draft. */
async function tracesOf(app, other) {
  const theirs = SUITES[other];
  const found = [];
  if (fs.existsSync(path.join(await app.vault(), `${theirs.note}.md`))) {
    found.push('its note file');
  }
  for (const text of [theirs.note, theirs.text, theirs.draft, theirs.search]) {
    if ((await app.find({ text })).length > 0) {
      found.push(`the text ${JSON.stringify(text)} in the window`);
    }
  }
  const toasts = ((await app.state()).lastToasts ?? []).map((toast) => toast.text).join('|');
  if (toasts.includes(theirs.note)) {
    found.push('its toast');
  }
  return found;
}

test('the notes, tabs, toasts, dialogs, drafts and settings of one suite never reach the next, in either order', async () => {
  const order = reverseRequested() ? ['B', 'A', 'A', 'B'] : ['A', 'B', 'B', 'A'];
  let fresh;
  let pid;
  let previous = null;
  const vaults = new Set();

  for (const [step, name] of order.entries()) {
    const other = name === 'A' ? 'B' : 'A';
    const lease = await acquirePooledApp({ setup: true });
    try {
      const { app } = lease;
      pid ??= app.child.pid;
      assert.equal(app.child.pid, pid, `step ${step + 1}: the same process of the app`);

      // The notebook is a new, empty one, and the one the last suite had is gone.
      const vault = await app.vault();
      const canonicalVault = path.resolve(vault);
      assert.ok(!vaults.has(canonicalVault), `step ${step + 1}: ${vault} was a notebook before`);
      vaults.add(canonicalVault);
      assert.equal(
        canonicalVault,
        path.resolve(lease.profile.vault),
        'the pool and the app name the same notebook',
      );
      if (previous) {
        assert.ok(!fs.existsSync(previous.vault), `${previous.vault} is deleted`);
      }

      // The app is as a first start leaves it, whoever had it before.
      const shown = await snapshot(app);
      fresh ??= shown;
      assert.deepEqual(shown, fresh, `step ${step + 1} (${name}): the app is as it was at first`);
      assert.deepEqual(await tracesOf(app, other), [], `step ${step + 1} (${name}): nothing of ${other}`);
      assert.deepEqual(await tracesOf(app, name), [], `step ${step + 1} (${name}): nothing of itself`);
      await app.assertNoJsErrors();

      await leaveTraces(app, name);
      assert.deepEqual(
        (await snapshot(app)).files.filter((file) => file.includes(SUITES[name].note)),
        [`${SUITES[name].note}.md`],
        'the traces are really there',
      );
      previous = { vault };
    } finally {
      await lease.release();
    }
  }

  assert.deepEqual(
    { ...pool().stats },
    { starts: 1, resets: order.length, discards: 0, takenOver: 0 },
    'one app, reset once for each suite',
  );
});
