// End-to-end verification in the real Tauri desktop app that sending a message from a thread's
// composer routes through ACP (both when started via `chatStart --project` / `app chat start
// --project`, when bound to an active project ACP session, and when auto-starting an isolated
// ACP session for a Notes thread with notes access), never falling back to `agents.send` ("no
// external AI provider configured" / "brak zewnętrznego dostawcy AI").
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { App, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const benchDir = path.resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  '../../scripts/ux-bench',
);

function configDir(profile) {
  switch (process.platform) {
    case 'win32':
      return path.join(process.env.APPDATA ?? '', IDENTIFIER);
    case 'darwin':
      return path.join(profile.home, 'Library', 'Application Support', IDENTIFIER);
    default:
      return path.join(profile.home, '.config', IDENTIFIER);
  }
}

function initGitRepo(repoDir) {
  fs.cpSync(path.join(benchDir, 'sample-repo'), repoDir, { recursive: true });
  const gitEnv = {
    ...process.env,
    GIT_AUTHOR_NAME: 'Brulion E2E',
    GIT_AUTHOR_EMAIL: 'e2e@brulion.invalid',
    GIT_COMMITTER_NAME: 'Brulion E2E',
    GIT_COMMITTER_EMAIL: 'e2e@brulion.invalid',
  };
  const git = (...args) =>
    execFileSync('git', args, { cwd: repoDir, env: gitEnv, stdio: 'pipe', encoding: 'utf8' });
  git('init');
  git('config', 'user.name', 'Brulion E2E');
  git('config', 'user.email', 'e2e@brulion.invalid');
  git('add', '-A');
  git('commit', '-m', 'Initial pantry repo');
}

let profile;
let app;
let repoDir;

afterEach(async (t) => {
  const folder = process.env.BRULION_E2E_ARTIFACTS;
  if (!folder || t.passed !== false || !app) {
    return;
  }
  fs.mkdirSync(folder, { recursive: true });
  const name = `agents-thread-composer-acp-${t.name}`.replace(/[^\p{L}\p{N}]+/gu, '-');
  fs.writeFileSync(path.join(folder, `${name}.log`), app.log());
  try {
    fs.writeFileSync(
      path.join(folder, `${name}.state.json`),
      JSON.stringify(await app.state(), null, 2),
    );
    const live = await app.control.call('chatLive', {}).catch(() => null);
    if (live) {
      fs.writeFileSync(path.join(folder, `${name}.chatLive.json`), JSON.stringify(live, null, 2));
    }
    const acpDiag = {};
    for (const objectName of [
      'acp-session-error',
      'acp-start-session-btn',
      'acp-stop-session-btn',
      'acp-working-dir-input',
      'acp-prompt-input',
    ]) {
      acpDiag[objectName] = await app.find({ objectName }).catch(() => []);
    }
    fs.writeFileSync(path.join(folder, `${name}.acp.json`), JSON.stringify(acpDiag, null, 2));
    await app.screenshot(path.join(path.resolve(folder), `${name}.png`));
  } catch {
    // Ignore screenshot failures if the app exited.
  }
});

after(async () => {
  await app?.stop();
  profile?.remove();
});

async function ensureApp() {
  if (app) return app;
  profile = new Profile({
    env: {
      UXB_AGENT_DELAY_MS: '20',
    },
  });
  repoDir = path.join(profile.base, 'pantry');
  initGitRepo(repoDir);

  const cfgDir = configDir(profile);
  fs.mkdirSync(cfgDir, { recursive: true });
  fs.writeFileSync(
    path.join(cfgDir, 'shell-state.json'),
    JSON.stringify(
      {
        codeProjects: [
          {
            id: 'pantry',
            name: 'pantry',
            rootPath: repoDir,
            addedAt: '2026-12-15 03:00',
          },
        ],
        acpAgents: [
          {
            id: 'bench',
            name: 'Bench Agent',
            command: `"${process.execPath}" "${path.join(benchDir, 'fake-agent.mjs')}"`,
            args: [],
          },
        ],
      },
      null,
      2,
    ),
    'utf8',
  );

  app = await App.start(profile);
  await app.finishSetup();
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
  await app.waitFor({ objectName: 'agents-unified-project-pantry' }, 20_000);
  return app;
}

async function waitForUnobscured(runningApp, objectName, { enabled = false, timeoutMs = 15_000 } = {}) {
  return until(
    async () => {
      const [item] = await runningApp.find({ objectName });
      if (!item?.visible || item.obscured) return null;
      if (enabled && !item.enabled) return null;
      return item;
    },
    `${objectName} is ${enabled ? 'enabled and ' : ''}unobscured`,
    timeoutMs,
  );
}

async function clickComposerAndSend(runningApp, prompt) {
  await runningApp.waitFor({ objectName: 'chat-composer-input' }, 15_000);
  // Wait for transient status toasts at the bottom-right to clear if they overlap the composer.
  await waitForUnobscured(runningApp, 'chat-composer-input');
  await runningApp.click({ objectName: 'chat-composer-input' });
  await runningApp.key('Ctrl+A');
  await runningApp.key('Backspace');
  await runningApp.type(prompt);
  const [inputAfter] = await runningApp.find({ objectName: 'chat-composer-input' });
  assert.equal(inputAfter?.text, prompt, 'composer input should receive typed prompt');
  await waitForUnobscured(runningApp, 'chat-send', { enabled: true });
  await runningApp.click({ objectName: 'chat-send' });
}

test('follow-up typed in a chatStart project thread composer routes to its linked live ACP session (Polish + approval)', async () => {
  const runningApp = await ensureApp();

  // Start a project conversation linked to Bench Agent via `chatStart` (same path as `app chat start --project`).
  const started = await runningApp.control.call(
    'chatStart',
    {
      text: 'Explain the converter',
      project: 'pantry',
      partner: 'acp:bench',
    },
    30_000,
  );
  assert.ok(started.path, `chatStart returned no path: ${JSON.stringify(started)}`);
  const conversationPath = started.path;

  // Select the newly created project thread in the Agents sidebar and wait for the initial reply.
  const sidebar = await runningApp.handleOf('agents-unified-sidebar');
  const threadRow = () => runningApp.find({ text: 'Explain the converter', within: sidebar });
  await until(async () => (await threadRow()).length > 0, 'thread appears in Agents sidebar', 15_000);
  await runningApp.click({ handle: (await threadRow())[0].handle });
  await runningApp.waitFor({ text: 'rounds to two decimals' }, 30_000);

  // 1. Send a Polish follow-up through the thread's composer -> must hit Bench Agent, NOT offline fallback.
  const polishFollowUp = 'Zażółć gęślą jaźń — co potrafisz zrobić?';
  await clickComposerAndSend(runningApp, polishFollowUp);
  await runningApp.waitFor({ text: 'I can add a unit' }, 30_000);
  assert.equal(
    await runningApp.exists({ text: 'brak zewnętrznego dostawcy AI' }),
    false,
    'must not show Polish offline fallback reply',
  );
  assert.equal(
    await runningApp.exists({ text: 'no external AI provider configured' }),
    false,
    'must not show English offline fallback reply',
  );

  // 2. Send a coding follow-up that triggers a tool-permission approval card right inside the Chat tab.
  const codingFollowUp = 'Dodaj łyżkę stołową — add tablespoons and run the tests';
  await clickComposerAndSend(runningApp, codingFollowUp);
  await runningApp.waitFor({ objectName: 'acp-approval-card' }, 30_000);
  await runningApp.click({ objectName: 'acp-approval-approve-btn' });
  await runningApp.waitFor({ text: 'Tablespoons added' }, 45_000);
  await runningApp.waitFor({ text: 'All tests pass.' }, 30_000);
  assert.equal(
    await runningApp.exists({ text: 'brak zewnętrznego dostawcy AI' }),
    false,
    'must not fall back to agents.send after approval turn',
  );

  // Verify the mirrored conversation transcript keeps both Polish prompts and real ACP replies.
  const read = await runningApp.control.call('chatRead', { path: conversationPath });
  assert.match(read.text, /Zażółć gęślą jaźń/);
  assert.match(read.text, /I can add a unit/);
  assert.match(read.text, /Dodaj łyżkę stołową/);
  assert.match(read.text, /Tablespoons added/);
  assert.doesNotMatch(read.text, /brak zewnętrznego dostawcy AI|no external AI provider configured/i);
});

test('project thread composer routes to a live ACP session while Notes threads auto-start their own isolated ACP session', async () => {
  const runningApp = await ensureApp();

  // Start a fresh Bench Agent session in the ACP Agents tab (from the sidebar utility footer)
  // pointed at the pantry project repo.
  await runningApp.waitFor({ objectName: 'agents-utility-tab-acp' }, 15_000);
  await runningApp.click({ objectName: 'agents-utility-tab-acp' });
  await runningApp.waitFor({ objectName: 'acp-agents-panel' }, 15_000);
  // Wait for initial ACP discovery to settle into either the active-session bar or the agent tiles.
  await until(
    async () =>
      (await runningApp.exists({ objectName: 'acp-stop-session-btn' })) ||
      (await runningApp.exists({ objectName: 'acp-agent-tile-bench' })),
    'ACP panel finishes initial discovery',
    15_000,
  );
  // Stop any previously discovered active session first so this session is unlinked in AcpThreadLinks.
  if (await runningApp.exists({ objectName: 'acp-stop-session-btn' })) {
    await runningApp.click({ objectName: 'acp-stop-session-btn' });
    await runningApp.waitFor({ objectName: 'acp-start-session-btn' }, 15_000);
  }
  await runningApp.waitFor({ objectName: 'acp-agent-tile-bench' }, 15_000);
  await waitForUnobscured(runningApp, 'acp-agent-tile-bench');
  await runningApp.click({ objectName: 'acp-agent-tile-bench' });
  await waitForUnobscured(runningApp, 'acp-working-dir-input');
  await runningApp.click({ objectName: 'acp-working-dir-input' });
  await runningApp.key('Ctrl+A');
  await runningApp.key('Backspace');
  await runningApp.type(repoDir);
  const [workingDirAfter] = await runningApp.find({ objectName: 'acp-working-dir-input' });
  assert.equal(workingDirAfter?.text, repoDir, 'working dir input should hold repoDir');
  // Wait for the "Stopped ACP session..." bottom-right toast to clear before clicking Start so it
  // cannot intercept the click on shorter desktop viewports (e.g. Windows CI 1028x749), even when
  // scrolling brings the Start button into the bottom-right corner.
  await runningApp.waitFor({ text: 'Zatrzymano sesję ACP', gone: true }, 15_000);
  await waitForUnobscured(runningApp, 'acp-start-session-btn', { enabled: true });
  await runningApp.click({ objectName: 'acp-start-session-btn' });
  await runningApp.waitFor({ objectName: 'acp-prompt-input' }, 30_000);

  // Create a fresh project thread in Chat tab and type a prompt in its composer.
  await runningApp.click({ objectName: 'agents-new-project-thread-btn' });
  await clickComposerAndSend(runningApp, 'Proszę wyjaśnić — explain the converter');
  await runningApp.waitFor({ text: 'keeps every unit as its size in millilitres' }, 30_000);
  await runningApp.waitFor({ text: 'rounds to two decimals' }, 30_000);
  assert.equal(
    await runningApp.exists({ text: 'brak zewnętrznego dostawcy AI' }),
    false,
    'project thread linked to active ACP session must not fall back to local offline shell',
  );
  const liveAfterProject = await runningApp.control.call('chatLive', {});
  const projectPaths = new Set((liveAfterProject.chats ?? []).map((c) => c.path));

  // A new Notes thread must auto-start its own isolated ACP session (never hijacking the pantry
  // project's session and never falling back to the local offline shell).
  await runningApp.click({ objectName: 'agents-new-note-thread-btn' });
  await clickComposerAndSend(runningApp, 'Notatka przez ACP — explain');
  await runningApp.waitFor({ text: 'keeps every unit as its size in millilitres' }, 30_000);
  assert.equal(
    await runningApp.exists({ text: 'brak zewnętrznego dostawcy AI' }),
    false,
    'ACP-first Notes thread must auto-start ACP instead of falling back to local offline shell',
  );
  const liveAfterNotes = await runningApp.control.call('chatLive', {});
  const notesOnlyPaths = (liveAfterNotes.chats ?? [])
    .map((c) => c.path)
    .filter((p) => !projectPaths.has(p));
  assert.ok(
    notesOnlyPaths.length >= 1,
    `Notes thread should start its own distinct ACP session (before=${JSON.stringify([...projectPaths])}, after=${JSON.stringify((liveAfterNotes.chats ?? []).map((c) => c.path))})`,
  );
});
