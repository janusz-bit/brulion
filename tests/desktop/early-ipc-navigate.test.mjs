// The shell's `navigate` and `open` sent while the app starts — the page listening, its notebook
// not loaded yet — are not lost: the shell answers them at once, and the page, which was already
// listening, acts on them once the notebook is open (web/src/shell/useNativeAppEvents.ts).
// `brulion-cli app open <page>` right after starting the app used to leave it on the journal.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { App, appBinary, sleep, usesPort, useApp } from './lib/app.mjs';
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
      child.kill();
      throw new Error(`the app did not listen for control requests\n${output.join('')}`);
    }
    await sleep(10);
  }
}

/**
 * The moment the app has answered the page's first `app.bootstrap` — which it logs: the page is
 * listening by then (it subscribes before it asks for its notebook) and still loading the rest of
 * the notebook, so `ready` is not set yet.
 */
function bootstrapAnswered(app) {
  const line = 'startup: first app.bootstrap answered';
  if (app.log().includes(line)) {
    return Promise.resolve();
  }
  return new Promise((resolve, reject) => {
    const check = () => {
      if (app.log().includes(line)) {
        stop();
        resolve();
      }
    };
    const gone = () => {
      stop();
      reject(new Error(`the app exited\n${app.log()}`));
    };
    const stop = () => {
      app.child.stdout.off('data', check);
      app.child.stderr.off('data', check);
      app.child.off('exit', gone);
    };
    // After the handlers that keep the output: those were added first.
    app.child.stdout.on('data', check);
    app.child.stderr.on('data', check);
    app.child.once('exit', gone);
  });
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

test('a `navigate` sent while the page loads the notebook is acted on once it is open', async () => {
  const first = await session.app();
  fs.writeFileSync(path.join(await first.vault(), `${PAGE}.md`), '- Kaczeńce i źdźbła traw\n');

  const app = await restartWithoutWaiting();
  await bootstrapAnswered(app);
  const answer = await app.control.call('navigate', { route: 'tasks' });
  assert.equal(answer.destination, 'tasks');

  await app.idle(60_000);
  await app.waitFor({ route: 'tasks' }, 20_000);
  assert.equal((await app.state()).currentRoute.view, 'tasks');
});

test('`navigate` and `open` sent while the page loads lead, in order, to a Polish page', async () => {
  const app = await restartWithoutWaiting();
  await bootstrapAnswered(app);
  const navigated = app.control.call('navigate', { route: 'calendar' });
  const opened = app.control.call('open', { ref: PAGE });
  assert.equal((await navigated).destination, 'calendar');
  const { path: pagePath } = await opened;
  assert.match(pagePath, /Żółta łąka nad rzeką\.md$/);

  await app.idle(60_000);
  await app.waitFor({ route: { view: 'page', path: pagePath } }, 20_000);
  assert.equal((await app.state()).currentRoute.view, 'page');
  // Acted on once: the page stays where it was told to go.
  await sleep(1_000);
  assert.deepEqual((await app.state()).currentRoute, { view: 'page', path: pagePath });
});
