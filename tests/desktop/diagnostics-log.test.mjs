// The event log is written to disk from the start of a run (src-tauri/src/diagnostics.rs): the
// profile's data folder holds `logs/brulion.log` with the session's start line and what is
// logged later, whatever the app logged before it knew that folder; and "Szczegółowy dziennik"
// chosen in the log's dialog is on again after a restart.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const session = useApp({ after, afterEach }, { setup: true });

/**
 * The profile's `logs` folder: Tauri's `app_data_dir`. Linux and macOS read it from the
 * profile's environment (`XDG_DATA_HOME`, `HOME`); Windows from the account's roaming AppData.
 */
function logDir(profile) {
  switch (process.platform) {
    case 'win32':
      return path.join(process.env.APPDATA ?? '', IDENTIFIER, 'logs');
    case 'darwin':
      return path.join(profile.home, 'Library', 'Application Support', IDENTIFIER, 'logs');
    default:
      return path.join(profile.home, '.local', 'share', IDENTIFIER, 'logs');
  }
}

function readLog(profile) {
  const file = path.join(logDir(profile), 'brulion.log');
  return fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
}

/** Waits until `brulion.log` holds `text`; the file's text. */
function logHas(profile, text, what = JSON.stringify(text)) {
  return until(
    () => {
      const log = readLog(profile);
      return log.includes(text) ? log : null;
    },
    `brulion.log holds ${what} (it has: ${JSON.stringify(readLog(profile).slice(-2000))})`,
  );
}

/** Opens the event log's dialog through the palette. */
async function openLogs(app) {
  await app.key('Ctrl+K');
  await app.type('Otwórz dziennik zdarzeń');
  await app.waitFor({ type: 'option', text: 'Otwórz dziennik zdarzeń' });
  await app.key('Return');
  await app.waitFor({ objectName: 'logs-modal' });
}

async function closeLogs(app) {
  await app.click({ objectName: 'logs-close-btn' });
  await app.waitFor({ objectName: 'logs-modal', gone: true });
}

async function detailedSwitch(app) {
  const [item] = await app.find({ objectName: 'logs-detailed-switch' });
  return item;
}

function sessionStarts(log) {
  return log.split('\n').filter((line) => line.includes('=== session start: Brulion'));
}

test('brulion.log holds the start of the session and what is logged later', async () => {
  const app = await session.app();
  const profile = session.profile();

  // The start line names this run's process, and the folder is the one the dialog opens.
  const log = await logHas(profile, `pid ${app.child.pid}`, "this run's session start line");
  assert.equal(sessionStarts(log).length, 1, `one session start line:\n${log}`);
  assert.match(log, /=== session start: Brulion \d+\.\d+\.\d+/);

  // An event of the running app — a view that fails to render — reaches the file.
  const shell = await app.handleOf('app-shell');
  await app.control.call('setProperty', { handle: shell, name: 'data-render-fault', value: 'view:journal' });
  await app.waitFor({ objectName: 'render-error' });
  await logHas(profile, 'render error (caught) in view:journal: Error: Render fault injected');
  await app.control.call('setProperty', { handle: shell, name: 'data-render-fault', value: null });
  await app.click({ objectName: 'render-error-retry' });
  await app.waitFor({ objectName: 'journal-view' });

  // The dialog knows the folder ("Otwórz folder" is shown only then).
  await openLogs(app);
  assert.ok(await app.exists({ objectName: 'logs-open-folder-btn' }), 'the dialog offers the log folder');
  await closeLogs(app);
});

test('"Szczegółowy dziennik" chosen in the dialog is on after a restart, in the same file', async () => {
  let app = await session.app();
  const profile = session.profile();
  await openLogs(app);
  assert.equal((await detailedSwitch(app)).checked, false, 'a new profile logs in normal detail');
  await app.click({ objectName: 'logs-detailed-switch' });
  await until(async () => (await detailedSwitch(app))?.checked === true, 'the switch shows detailed logging on');
  await closeLogs(app);

  // The next run reads the choice from shell-state.json before anything shows the dialog.
  app = await session.restart();
  await openLogs(app);
  assert.equal((await detailedSwitch(app)).checked, true, 'detailed logging is on at start');
  await closeLogs(app);

  // Both runs went into the one file: the second appends its start line after the first's lines.
  const log = await logHas(profile, `pid ${app.child.pid}`, "the second run's session start line");
  assert.equal(sessionStarts(log).length, 2, `two session start lines:\n${log}`);
  assert.ok(
    log.indexOf('Detailed event logging enabled') < log.lastIndexOf('=== session start'),
    `the first run's lines come before the second's start:\n${log}`,
  );
});
