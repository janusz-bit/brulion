// The window comes back after the process that draws its page was ended from outside — a crash,
// as far as the app can tell (src-tauri/src/webview_recovery.rs). Linux only: there the page's
// process is a child of the app, which a test can find and end without touching anything else.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const skip = process.platform !== 'linux' && 'the page is loaded again on Linux only';
const session = useApp({ after, afterEach }, { setup: true });

/** The PIDs of the WebKit web processes among the descendants of the process `root`. */
function webProcesses(root) {
  const parents = new Map();
  const names = new Map();
  for (const entry of fs.readdirSync('/proc')) {
    if (!/^\d+$/.test(entry)) {
      continue;
    }
    try {
      // "pid (name) state ppid …": the name may hold spaces and brackets, so it ends at the last ')'.
      const stat = fs.readFileSync(`/proc/${entry}/stat`, 'utf8');
      const end = stat.lastIndexOf(')');
      names.set(Number(entry), stat.slice(stat.indexOf('(') + 1, end));
      parents.set(Number(entry), Number(stat.slice(end + 2).split(' ')[1]));
    } catch {
      // Gone since the folder was listed.
    }
  }
  const below = (pid) => {
    for (let at = parents.get(pid); at && at !== 1; at = parents.get(at)) {
      if (at === root) {
        return true;
      }
    }
    return false;
  };
  return [...names].filter(([pid, name]) => name.startsWith('WebKitWebProces') && below(pid)).map(([pid]) => pid);
}

/** The page's one process, once there is one that is not `not`. */
function pageProcess(app, not = 0, ms = 30_000) {
  return until(
    () => {
      const pids = webProcesses(app.child.pid).filter((pid) => pid !== not);
      return pids.length === 1 ? pids[0] : null;
    },
    'a process draws the page',
    ms,
  );
}

/** Ends the page's process `pid` and waits until the page another process draws answers. */
async function loadedAgain(app, pid) {
  process.kill(pid, 'SIGKILL');
  const next = await pageProcess(app, pid);
  // (`state` asks the page briefly and says what it knows without it; a request for the page
  // itself that arrives while the page loads is lost and waits out its time.)
  await until(async () => (await app.state()).window, 'the window answers again', 30_000);
  return next;
}

/** The tab strip's selected tab: its name. */
async function selectedTab(app) {
  const tabs = await app.find({ type: 'tab', within: await app.handleOf('tab-strip') });
  const selected = tabs.filter((tab) => tab.checked);
  assert.equal(selected.length, 1, `one tab is selected: ${JSON.stringify(tabs)}`);
  return selected[0].text;
}

async function writeLine(app, text) {
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type(text);
  await app.key('Return');
  await app.key('Escape');
  await app.idle();
}

test('the page is loaded again after its process was ended, says so once, and works', { skip }, async () => {
  const app = await session.app();
  await writeLine(app, 'Przed awarią: zażółć gęślą jaźń');
  const file = await app.journalFile();
  await until(async () => (await app.read(file)).includes('- Przed awarią: zażółć gęślą jaźń'), 'the line is in the file');

  // Another process draws the page, and the page is the app again: the note that was written,
  // and a word about what happened.
  const first = await pageProcess(app);
  const second = await loadedAgain(app, first);
  assert.notEqual(second, first);
  await app.waitFor({ text: 'Przed awarią: zażółć gęślą jaźń', exact: true });
  const notice = 'Widok przestał działać i został wczytany ponownie';
  await until(() => app.exists({ text: notice }), 'the page says it was loaded again');
  assert.match(app.log(), /the page's process ended \(Crashed\); the page is loaded again/);
  const state = await app.state();
  assert.equal(state.status, 'ready');
  assert.equal(state.currentRoute.view, 'journal');
  assert.equal(await selectedTab(app), 'Dziennik');

  // It works as before: what is typed reaches the file, after what was there.
  await writeLine(app, 'Po awarii: działa dalej');
  const text = await until(async () => {
    const now = await app.read(file);
    return now.includes('- Po awarii: działa dalej') ? now : null;
  }, 'the new line is in the file');
  assert.ok(text.indexOf('- Przed awarią') < text.indexOf('- Po awarii'), text);

  // The notice stays until it is dismissed, and is the toast's own.
  const [toast] = await app.find({ type: 'status', text: notice });
  assert.ok(toast, 'the notice is a toast');
  const [close] = await app.find({ type: 'button', within: toast.handle });
  assert.equal(close.text, 'Zamknij');
  await app.click({ handle: close.handle });
  await app.waitFor({ text: notice, gone: true });
});

test('the page loaded again shows the view of the selected tab, not the journal under it', { skip }, async () => {
  // A new start of the app: its count of reloads begins at nothing.
  const app = await session.restart();
  assert.equal((await app.state()).currentRoute.view, 'journal');
  assert.equal(await selectedTab(app), 'Dziennik');

  // Tasks, as a user gets there; the tab is theirs.
  const [tasks] = await app.find({ type: 'button', text: 'Zadania', exact: true, within: await app.handleOf('desktop-rail') });
  await app.click({ handle: tasks.handle });
  await app.waitFor({ route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  assert.equal(await selectedTab(app), 'Zadania');

  let page = await loadedAgain(app, await pageProcess(app));
  await app.waitFor({ objectName: 'tasks-view' });
  assert.deepEqual((await app.state()).currentRoute, { view: 'tasks' });
  assert.equal(await selectedTab(app), 'Zadania');
  assert.equal(await app.exists({ objectName: 'journal-view' }), false);
  // Nothing leads back from it: the journal was not shown on the way.
  assert.equal((await app.state()).canGoBack, false);

  // A page, its name and folder with Polish letters: read again, not only named by its tab.
  await app.writeNote('Zażółć/Gęślą jaźń.md', '# Gęślą jaźń\n\n- Pchnąć w tę łódź jeża\n');
  await app.control.call('open', { ref: 'Zażółć/Gęślą jaźń' });
  await app.waitFor({ text: 'Pchnąć w tę łódź jeża', exact: true });
  const route = { view: 'page', path: 'Zażółć/Gęślą jaźń.md' };
  assert.deepEqual((await app.state()).currentRoute, route);
  assert.equal(await selectedTab(app), 'Gęślą jaźń');

  page = await loadedAgain(app, page);
  await app.waitFor({ text: 'Pchnąć w tę łódź jeża', exact: true });
  assert.deepEqual((await app.state()).currentRoute, route);
  assert.equal(await selectedTab(app), 'Gęślą jaźń');
  assert.equal(await app.exists({ objectName: 'journal-view' }), false);

  // The page is the one the app edits: what is typed reaches its file.
  await app.openBlock({ text: 'Pchnąć w tę łódź jeża', exact: true });
  await app.key('End');
  await app.type(' i ósmy skrzyń fig');
  await app.key('Escape');
  await until(
    async () => (await app.read('Zażółć/Gęślą jaźń.md')).includes('- Pchnąć w tę łódź jeża i ósmy skrzyń fig\n'),
    'the edit reaches the page\'s file',
  );
  assert.equal(await pageProcess(app), page, 'the page was loaded twice, not more');
});

test('a page that keeps dying is left alone after three reloads, and the app still quits', { skip }, async () => {
  // A new start of the app: its count of reloads begins at nothing.
  const app = await session.restart();
  let reloads = 0;
  let last = await pageProcess(app);
  for (;;) {
    // Ended as soon as it is there, loaded or not: a page that dies while it loads.
    process.kill(last, 'SIGKILL');
    let next = 0;
    try {
      next = await pageProcess(app, last, 6_000);
    } catch {
      break;
    }
    reloads += 1;
    assert.ok(reloads <= 3, `loaded again ${reloads} times in a row`);
    last = next;
  }
  assert.equal(reloads, 3);
  assert.deepEqual(webProcesses(app.child.pid), []);
  assert.match(app.log(), /more than 3 times in 60 s: the window is left as it is/);

  // The rest of the app is there: it answers, and quits when asked.
  await sleep(300);
  assert.equal(app.running, true);
  const state = await app.state();
  assert.equal(state.vault.name, 'Brulion');
  const quit = await app.control.call('quit');
  assert.equal(quit.quitting, true);
  await until(() => !app.running, 'the app\'s process ends', 15_000);
});
