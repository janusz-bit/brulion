// The shell's `navigate` and `open` sent while the app starts — as soon as its control socket
// answers, before the page listens or has its notebook open — are not lost: the shell answers them
// at once and keeps them (`ipc_take_pending_actions`, src-tauri/src/ipc_server.rs), and the page
// acts on them, in order and once, when its notebook is open (web/src/shell/useNativeAppEvents.ts).
// `brulion-cli app open <page>` right after starting the app used to leave it on the journal.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { App, appBinary, endProcess, sleep, until, usesPort, useApp } from './lib/app.mjs';
import { Control } from './lib/control.mjs';

/** The apps these tests started themselves: stopped before the session removes the profile. */
const started = [];
after(async () => {
  for (const app of started) await app.stop();
});
const session = useApp({ after, afterEach }, { setup: true });

const PAGE = 'Żółta łąka nad rzeką';

/**
 * Starts the app with `profile` and gives it as soon as its control socket answers — unlike
 * `App.start`, without waiting for the window or the notebook.
 */
async function startWithoutWaiting(profile) {
  const output = [];
  const child = spawn(appBinary(), ['--remote-control'], {
    env: profile.environment(),
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  const endWithTests = () => child.kill();
  process.once('exit', endWithTests);
  child.once('exit', () => process.removeListener('exit', endWithTests));
  child.stdout.on('data', (chunk) => output.push(chunk.toString()));
  child.stderr.on('data', (chunk) => output.push(chunk.toString()));
  let exited = null;
  child.once('exit', (code, signal) => {
    exited = { code, signal };
  });
  const deadline = Date.now() + 90_000;
  for (;;) {
    if (exited) {
      await endProcess(child);
      throw new Error(`the app exited (${JSON.stringify(exited)})\n${output.join('')}`);
    }
    try {
      if (usesPort && fs.existsSync(profile.portFile)) {
        const { port, token } = JSON.parse(fs.readFileSync(profile.portFile, 'utf8'));
        return new App(profile, child, await Control.connect({ port, token }), output);
      }
      if (!usesPort && fs.existsSync(profile.socket)) {
        return new App(profile, child, await Control.connect({ path: profile.socket }), output);
      }
    } catch {
      // The socket is there but not listening yet.
    }
    if (Date.now() >= deadline) {
      await endProcess(child);
      throw new Error(`the app did not listen for control requests\n${output.join('')}`);
    }
    await sleep(10);
  }
}

/**
 * Waits until the page has loaded its notebook. The window's requests (`state`'s `window`,
 * `waitFor`) are asked only once the actions were sent: one emitted before the page listens for
 * them is not kept, so the window is first asked what it shows until it answers.
 */
async function pageLoaded(app) {
  await until(async () => (await app.state()).window, 'the window answers', 60_000);
  await app.idle(60_000);
}

/** Starts the app again with the same profile and notebook, without waiting for it. */
async function restartWithoutWaiting() {
  const profile = session.profile();
  await (await session.app()).stop();
  while (started.length > 0) await started.pop().stop();
  const app = await startWithoutWaiting(profile);
  started.push(app);
  return app;
}

test('a `navigate` sent as soon as the app listens is acted on once the notebook is open', async () => {
  const first = await session.app();
  fs.writeFileSync(path.join(await first.vault(), `${PAGE}.md`), '- Kaczeńce i źdźbła traw\n');

  // At once: the page is not listening yet.
  const app = await restartWithoutWaiting();
  const answer = await app.control.call('navigate', { route: 'tasks' });
  assert.equal(answer.destination, 'tasks');

  await pageLoaded(app);
  await app.waitFor({ route: 'tasks' }, 20_000);
  assert.equal((await app.state()).currentRoute.view, 'tasks');
});

test('`navigate` and `open` sent as soon as the app listens lead, in order, to a Polish page', async () => {
  const app = await restartWithoutWaiting();
  const navigated = app.control.call('navigate', { route: 'calendar' });
  const opened = app.control.call('open', { ref: PAGE });
  assert.equal((await navigated).destination, 'calendar');
  const { path: pagePath } = await opened;
  assert.match(pagePath, /Żółta łąka nad rzeką\.md$/);

  await pageLoaded(app);
  await app.waitFor({ route: { view: 'page', path: pagePath } }, 20_000);
  assert.equal((await app.state()).currentRoute.view, 'page');
  // Acted on once: the page stays where it was told to go.
  await sleep(1_000);
  assert.deepEqual((await app.state()).currentRoute, { view: 'page', path: pagePath });
});
