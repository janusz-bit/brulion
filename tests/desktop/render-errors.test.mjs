// A part of the window that fails to render is contained (docs/TAURI.md "When a view fails to
// render"): the view shows its error in place and the rail, the tabs, the palette and the
// remote control go on; the app failing as a whole shows the recovery screen, whose "Odśwież"
// loads the page again. Either way what was being typed is in the file.
//
// No view fails on request, so the tests make one fail: the remote control's `setProperty`
// writes `data-render-fault` with the name of a boundary, and that boundary's content throws
// while it renders until the attribute is written again (or the page is loaded again).
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

/** Makes the boundary called `name` fail to render; `null` ends the fault. */
async function fault(app, name) {
  const handle = await app.handleOf('app-shell');
  return app.control.call('setProperty', { handle, name: 'data-render-fault', value: name });
}

async function journalHas(app, journal, line) {
  await until(async () => (await app.read(journal)).includes(`${line}\n`), `the journal holds ${JSON.stringify(line)}`);
}

/**
 * Whether the app's event log (the palette's "Otwórz dziennik zdarzeń": what `diag_log_event`
 * wrote) has a line with `text`. Leaves the log's dialog closed.
 */
async function eventLogHas(app, text) {
  await app.key('Ctrl+K');
  await app.type('Otwórz dziennik zdarzeń');
  await app.waitFor({ type: 'option', text: 'Otwórz dziennik zdarzeń' });
  await app.key('Return');
  await app.waitFor({ objectName: 'logs-modal' });
  const list = await app.handleOf('logs-list');
  const found = await until(async () => (await app.exists({ text, within: list })) || null, `the event log has ${text}`).then(
    () => true,
    () => false,
  );
  await app.click({ objectName: 'logs-close-btn' });
  await app.waitFor({ objectName: 'logs-modal', gone: true });
  return found;
}

/** The tab strip's selected tab: its name. */
async function selectedTab(app) {
  const tabs = await app.find({ type: 'tab', within: await app.handleOf('tab-strip') });
  const selected = tabs.filter((tab) => tab.checked);
  assert.equal(selected.length, 1, `one tab is selected: ${JSON.stringify(tabs)}`);
  return selected[0].text;
}

/**
 * Waits for `recovery-screen` after injecting a `root` fault: `AppShell` unmounts its IPC UI
 * listener right as `RootRecoveryScreen` registers its replacement via async Tauri `listen()`, so
 * a single long `waitFor` sent during that handoff window can miss the listener and wait out its
 * entire timeout on slower WKWebView runners. Polling `find` with a short timeout rides cleanly
 * over the handoff.
 */
async function waitForRecoveryScreen(app) {
  await until(
    async () => {
      try {
        const found = await app.control.call('find', { objectName: 'recovery-screen' }, 5_000);
        return found.items.length > 0;
      } catch {
        return false;
      }
    },
    'the recovery screen is shown',
    30_000,
  );
}

/**
 * Clicks the recovery screen's "Odśwież" and waits until the page loaded after it shows the
 * app's window again (the click's own answer goes down with the old page).
 */
async function reload(app) {
  app.click({ objectName: 'recovery-reload' }).catch(() => {});
  await until(
    async () => {
      try {
        const found = await app.control.call('find', { objectName: 'app-shell' }, 5_000);
        return found.items.length > 0;
      } catch {
        // A request that arrives while the page loads is lost.
        return false;
      }
    },
    'the app\'s window is shown again',
    90_000,
  );
  await app.idle(30_000);
}

/** The rail's button for a destination, by its name. */
async function railButton(app, name) {
  const rail = await app.handleOf('desktop-rail');
  const [button] = await app.find({ type: 'button', text: name, exact: true, within: rail });
  assert.ok(button, `the rail has a button ${name}`);
  return button;
}

test('a view that fails to render shows its error in place; the rest of the window goes on', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('Pierwszy wpis: żółw');
  await app.key('Return');
  await app.type('pisane w chwili awarii: gęślą jaźń');
  assert.equal((await app.state()).focusedItem.text, 'pisane w chwili awarii: gęślą jaźń');

  // The journal fails to render with the caret still in the block.
  assert.deepEqual(await fault(app, 'view:journal'), {
    handle: await app.handleOf('app-shell'),
    name: 'data-render-fault',
    before: null,
    after: 'view:journal',
  });
  await app.waitFor({ objectName: 'render-error' });
  const [panel] = await app.find({ objectName: 'render-error' });
  assert.match(panel.text, /Nie udało się pokazać tego widoku/);
  assert.match(panel.text, /Render fault injected by the remote control into "view:journal"/);
  assert.equal(await app.exists({ objectName: 'journal-view' }), false);
  assert.equal(await app.exists({ objectName: 'recovery-screen' }), false);

  // What was typed reached the file although nothing left the block.
  await journalHas(app, journal, '- Pierwszy wpis: żółw');
  await journalHas(app, journal, '- pisane w chwili awarii: gęślą jaźń');

  // The window around the failed view answers: the remote control, the rail, the tabs, the palette.
  let state = await app.state();
  assert.equal(state.status, 'ready');
  assert.equal(state.currentRoute.view, 'journal');
  assert.ok(state.window);
  assert.ok(await app.exists({ objectName: 'tab-strip' }));
  assert.ok(await app.exists({ objectName: 'page-tree' }));
  await app.click({ handle: (await railButton(app, 'Zadania')).handle });
  await app.waitFor({ route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  assert.equal(await app.exists({ objectName: 'render-error' }), false);
  // The palette opens and runs a command — the event log, which has the error, once.
  assert.ok(
    await eventLogHas(app, 'render error (caught) in view:journal: Error: Render fault injected'),
    'the event log names the render error',
  );

  // Back in the journal it fails again, and "Spróbuj ponownie" cannot help while the fault lasts.
  await app.click({ handle: (await railButton(app, 'Dziennik')).handle });
  await app.waitFor({ route: 'journal' });
  await app.waitFor({ objectName: 'render-error' });
  await app.click({ objectName: 'render-error-retry' });
  await app.idle();
  assert.ok(await app.exists({ objectName: 'render-error' }));

  // The fault is over: "Spróbuj ponownie" shows the journal with what was typed, and it works.
  assert.equal((await fault(app, null)).after, null);
  assert.ok(await app.exists({ objectName: 'render-error' }), 'the error stays until asked to try again');
  const [retry] = await app.find({ objectName: 'render-error-retry' });
  assert.equal(retry.text, 'Spróbuj ponownie');
  await app.click({ handle: retry.handle });
  await app.waitFor({ objectName: 'journal-view' });
  await app.waitFor({ objectName: 'render-error', gone: true });
  await app.waitFor({ text: 'pisane w chwili awarii: gęślą jaźń', exact: true });
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('po awarii widoku: działa');
  await app.key('Return');
  await app.key('Escape');
  await journalHas(app, journal, '- po awarii widoku: działa');
  state = await app.state();
  assert.deepEqual(state.lastToasts, []);
});

test('the side panel failing leaves the editor as it was', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await app.openBlock({ text: 'Pierwszy wpis: żółw', exact: true });
  await app.key('End');
  await app.type(' — dopisane');

  await fault(app, 'inspector');
  await app.waitFor({ objectName: 'render-error' });
  const [panel] = await app.find({ objectName: 'render-error' });
  assert.match(panel.text, /Nie udało się pokazać tego panelu/);
  // The block is still the one edited, with the caret in it, and takes more text.
  assert.equal((await app.state()).focusedItem.text, 'Pierwszy wpis: żółw — dopisane');
  await journalHas(app, journal, '- Pierwszy wpis: żółw — dopisane');
  await app.type(' i dalej');
  assert.equal((await app.state()).focusedItem.text, 'Pierwszy wpis: żółw — dopisane i dalej');
  await app.key('Escape');
  await journalHas(app, journal, '- Pierwszy wpis: żółw — dopisane i dalej');

  await fault(app, null);
  await app.click({ objectName: 'render-error-retry' });
  await app.waitFor({ objectName: 'inspector' });
  assert.equal(await app.exists({ objectName: 'render-error' }), false);
});

test('the app failing as a whole shows the recovery screen, and "Odśwież" loads it again', async () => {
  const app = await session.app();
  const journal = await app.journalFile();
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('przed awarią całego okna: źdźbło');

  await fault(app, 'root');
  await waitForRecoveryScreen(app);
  const [screen] = await app.find({ objectName: 'recovery-screen' });
  assert.match(screen.text, /Brulion napotkał błąd/);
  assert.match(screen.text, /Notatki są zapisane na dysku/);
  assert.equal((await app.find({ objectName: 'recovery-reload' }))[0].text, 'Odśwież');
  assert.equal((await app.find({ objectName: 'recovery-copy' }))[0].text, 'Kopiuj szczegóły');
  assert.equal(await app.exists({ objectName: 'app-shell' }), false);

  // The recovery screen answers the remote control, and the typing is in the file.
  assert.ok((await app.state()).window);
  await journalHas(app, journal, '- przed awarią całego okna: źdźbło');

  // "Odśwież" loads the page again, on the view it failed on.
  await reload(app);
  await app.waitFor({ objectName: 'journal-view' });
  assert.equal(await app.exists({ objectName: 'recovery-screen' }), false);
  assert.equal((await app.state()).currentRoute.view, 'journal');
  assert.equal(await selectedTab(app), 'Dziennik');
  await app.waitFor({ text: 'przed awarią całego okna: źdźbło', exact: true });
  await app.waitFor({ text: 'Pierwszy wpis: żółw — dopisane i dalej', exact: true });

  // The new page knows nothing of the fault, and writes as before.
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('po odświeżeniu: działa');
  await app.key('Return');
  await app.key('Escape');
  await journalHas(app, journal, '- po odświeżeniu: działa');
  assert.equal((await app.state()).status, 'ready');
  assert.ok(
    await eventLogHas(app, 'render error (caught) in root: Error: Render fault injected'),
    'the event log names the render error',
  );
});

test('"Odśwież" comes back to the view of the selected tab, not to the journal under it', async () => {
  const app = await session.app();
  await app.click({ handle: (await railButton(app, 'Zadania')).handle });
  await app.waitFor({ route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  assert.equal(await selectedTab(app), 'Zadania');

  await fault(app, 'root');
  await waitForRecoveryScreen(app);
  await reload(app);
  await app.waitFor({ objectName: 'tasks-view' });
  assert.equal(await app.exists({ objectName: 'recovery-screen' }), false);
  let state = await app.state();
  assert.equal(state.status, 'ready');
  assert.deepEqual(state.currentRoute, { view: 'tasks' });
  assert.equal(await selectedTab(app), 'Zadania');
  assert.equal(await app.exists({ objectName: 'journal-view' }), false);

  // A page with Polish letters in its name: read again, with its text, under its own tab.
  await app.writeNote('Notatki/Żółta łódź.md', '# Żółta łódź\n\n- Wiosła: sześć, żagiel: jeden\n');
  await app.control.call('open', { ref: 'Notatki/Żółta łódź' });
  await app.waitFor({ text: 'Wiosła: sześć, żagiel: jeden', exact: true });
  assert.equal(await selectedTab(app), 'Żółta łódź');

  await fault(app, 'root');
  await waitForRecoveryScreen(app);
  await reload(app);
  await app.waitFor({ text: 'Wiosła: sześć, żagiel: jeden', exact: true });
  state = await app.state();
  assert.deepEqual(state.currentRoute, { view: 'page', path: 'Notatki/Żółta łódź.md' });
  assert.equal(await selectedTab(app), 'Żółta łódź');

  // The journal is one click away and as it was left.
  await app.click({ handle: (await railButton(app, 'Dziennik')).handle });
  await app.waitFor({ route: 'journal' });
  await app.waitFor({ text: 'po odświeżeniu: działa', exact: true });
  assert.equal(await selectedTab(app), 'Dziennik');
});
