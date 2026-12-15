// `brulion-cli app chat start --project` against the real app, as the UX benchmark's agent
// scenarios use it (scripts/ux-bench/brulion.mjs, docs/UX-BENCHMARK.md): a Code project and the
// benchmark's scripted ACP agent (scripts/ux-bench/fake-agent.mjs) are in the profile, and a
// conversation started from the command line must be a thread of that project — in
// `app chat list` and in the Agents view's sidebar — with the agent's answer written into it.
// Needs a built brulion-cli (BRULION_CLI) and the app's socket, so Linux and macOS.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { until, useApp, usesPort } from './lib/app.mjs';

const cli = process.env.BRULION_CLI ?? '';
const skip =
  (usesPort && 'the command line speaks to the socket, not to the test port') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');

const bench = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../../scripts/ux-bench');
const session = skip ? null : useApp({ after, afterEach }, { setup: true });

/** Runs brulion-cli in the app's profile: its exit status and what it printed, parsed. */
function run(...args) {
  const done = spawnSync(cli, args, { env: session.profile().environment(), encoding: 'utf8' });
  let answer = null;
  try {
    answer = JSON.parse(done.stdout);
  } catch {
    // Not JSON: the test shows the raw output below.
  }
  return { status: done.status, answer, stdout: done.stdout, stderr: done.stderr };
}

/** The profile's `shell-state.json` (under its home on Linux and macOS). */
function shellStateFile(home) {
  const found = fs
    .readdirSync(home, { recursive: true })
    .map((entry) => String(entry))
    .find((entry) => path.basename(entry) === 'shell-state.json');
  assert.ok(found, `no shell-state.json under ${home}`);
  return path.join(home, found);
}

let prepared = null;
/**
 * The app restarted with the project "pantry" (a copy of the benchmark's sample repository) and
 * the scripted agent "Bench Agent" in its profile, as scripts/ux-bench/brulion.mjs puts them.
 */
function benchApp() {
  prepared ??= (async () => {
    await session.app();
    const home = session.profile().home;
    const repo = path.join(home, 'pantry');
    fs.cpSync(path.join(bench, 'sample-repo'), repo, { recursive: true });
    const app = await session.restart();
    // (Written while the app is down: it reads its projects at its start.)
    await app.stop();
    const file = shellStateFile(home);
    const state = JSON.parse(fs.readFileSync(file, 'utf8'));
    state.codeProjects = [{ id: 'pantry', name: 'pantry', rootPath: repo, addedAt: '2026-12-01 09:00' }];
    state.acpAgents = [
      { id: 'bench', name: 'Bench Agent', command: `"${process.execPath}" "${path.join(bench, 'fake-agent.mjs')}"`, args: [] },
    ];
    fs.writeFileSync(file, `${JSON.stringify(state, null, 2)}\n`);
    return session.restart();
  })();
  return prepared;
}

/** The conversations `app chat list` names: `{name, project, path}` each. */
function listed() {
  const list = run('app', 'chat', 'list');
  assert.equal(list.status, 0, list.stdout + list.stderr);
  return list.answer.result.conversations ?? [];
}

test('the project and the scripted agent are offered to `chat start`', { skip }, async () => {
  await benchApp();
  const partners = run('app', 'chat', 'partners');
  assert.equal(partners.status, 0, partners.stdout + partners.stderr);
  assert.ok(
    partners.answer.result.partners.some((p) => p.id === 'acp:bench'),
    `no acp:bench among ${JSON.stringify(partners.answer.result.partners)}`,
  );
  assert.ok(
    partners.answer.result.projects.some((p) => p.id === 'pantry' || p.name === 'pantry'),
    `no pantry among ${JSON.stringify(partners.answer.result.projects)}`,
  );
});

test('`chat start --project` makes a thread that `chat list` and the Agents view show', { skip }, async () => {
  const app = await benchApp();
  const started = run('app', 'chat', 'start', 'Explain the converter', '--project', 'pantry', '--partner', 'acp:bench');
  assert.equal(started.status, 0, started.stdout + started.stderr);
  assert.equal(started.answer.ok, true);
  const conversation = started.answer.result.path;
  assert.match(conversation, /^AI\/.+\.md$/);

  // The command line lists it, as a thread of the project.
  const mine = listed().filter((c) => c.name === 'Explain the converter');
  assert.equal(mine.length, 1, `listed once: ${JSON.stringify(listed())}`);
  assert.equal(mine[0].project, 'pantry');
  assert.equal(mine[0].path, conversation);

  // The Agents view shows it among the project's threads, without a restart or a reload.
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-unified-sidebar' });
  const sidebar = await app.handleOf('agents-unified-sidebar');
  const row = () => app.find({ text: 'Explain the converter', within: sidebar });
  await until(async () => (await row()).length > 0, 'the thread is in the sidebar of the Agents view');

  // `chat wait` waits for the agent's turn and gives its answer …
  const waited = run('app', 'chat', 'wait', conversation, '--timeout', '60000');
  assert.equal(waited.status, 0, waited.stdout + waited.stderr);
  assert.equal(waited.answer.result.state, 'idle');
  assert.match(waited.answer.result.answer, /keeps every unit as its size in millilitres/);

  // … which is written into the thread: the command line reads it and the view shows it.
  const read = await until(async () => {
    const page = run('app', 'chat', 'read', conversation);
    return page.status === 0 && /rounds to two decimals/.test(page.answer.result.text) ? page : null;
  }, "the agent's answer is in the conversation");
  assert.match(read.answer.result.text, /Explain the converter/);
  await app.click({ handle: (await row())[0].handle });
  await app.waitFor({ text: 'rounds to two decimals' }, 20_000);
});

test('`chat start --project --wait` returns when the turn has ended; Polish text is kept', { skip }, async () => {
  await benchApp();
  const text = 'Zażółć gęślą jaźń: dodaj łyżkę stołową';
  const started = run('app', 'chat', 'start', text, '--project', 'pantry', '--partner', 'acp:bench', '--wait', '--timeout', '60000');
  assert.equal(started.status, 0, started.stdout + started.stderr);
  assert.equal(started.answer.result.state, 'idle');
  // (The scripted agent knows two tasks; this is neither.)
  assert.match(started.answer.result.answer, /I can add a unit/);
  const mine = listed().filter((c) => c.name === text);
  assert.equal(mine.length, 1, `listed once: ${JSON.stringify(listed())}`);
  assert.equal(mine[0].project, 'pantry');
});

test('a project nobody registered is refused, and makes no thread', { skip }, async () => {
  await benchApp();
  const before = listed().length;
  const refused = run('app', 'chat', 'start', 'Explain the converter', '--project', 'no-such-project', '--partner', 'acp:bench');
  assert.equal(refused.status, 3, refused.stdout + refused.stderr);
  assert.equal(refused.answer.error.code, 'not_found');
  assert.equal(listed().length, before);
});
