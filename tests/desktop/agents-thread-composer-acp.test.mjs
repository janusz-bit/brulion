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
import { App, appAfterEach, pathWithoutAgents, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const AGENT_PROGRAM =
  /^(agy|antigravity|claude|claude-agent-acp|claude-code-acp|codex|codex-acp|gemini|opencode)(\.(exe|cmd|bat))?$/;

/**
 * Builds an isolated PATH that strips host agent binaries (including `claude`) while preserving
 * non-agent tools (e.g. `git`, `sh`, `node`) that may share a directory with an agent binary.
 */
function buildAgentlessPath(baseDir) {
  const safeBin = path.join(baseDir, 'safe-bin');
  const folders = (process.env.PATH ?? '').split(path.delimiter).filter(Boolean);
  const kept = [];
  const linked = new Set();
  let safeBinInserted = false;
  for (const folder of folders) {
    let entries;
    try {
      entries = fs.readdirSync(folder);
    } catch {
      continue;
    }
    if (!entries.some((name) => AGENT_PROGRAM.test(name))) {
      kept.push(folder);
      continue;
    }
    fs.mkdirSync(safeBin, { recursive: true });
    for (const name of entries) {
      if (AGENT_PROGRAM.test(name) || linked.has(name)) continue;
      linked.add(name);
      try {
        fs.symlinkSync(path.join(folder, name), path.join(safeBin, name));
      } catch {
        // Ignore un-symlinkable entries (e.g. Windows without symlink privilege).
      }
    }
    if (!safeBinInserted) {
      kept.push(safeBin);
      safeBinInserted = true;
    }
  }
  return kept.join(path.delimiter);
}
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

afterEach(
  appAfterEach(() => app, {
    async extraArtifacts(runningApp, folder, name) {
      const live = await runningApp.control.call('chatLive', {}).catch(() => null);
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
        acpDiag[objectName] = await runningApp.find({ objectName }).catch(() => []);
      }
      fs.writeFileSync(path.join(folder, `${name}.acp.json`), JSON.stringify(acpDiag, null, 2));
    },
  }),
);

after(async () => {
  try {
    await app?.stop();
  } finally {
    profile?.remove();
  }
});

async function ensureApp() {
  if (app) return app;
  // Fail fast if a real agent sits in a hardcoded directory that acp_agents.rs searches regardless of PATH.
  pathWithoutAgents();
  profile = new Profile({
    env: {
      UXB_AGENT_DELAY_MS: '20',
    },
  });
  profile.extraEnv.PATH = buildAgentlessPath(profile.base);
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

  // Create a fresh project thread directly in the unified Agents view and send a prompt in its composer
  // (Variant A retires the separate manual ACP Agents tab: project threads auto-start their ACP session).
  await runningApp.waitFor({ objectName: 'agents-new-project-thread-btn' }, 15_000);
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

test('messages sent right after another, and one sent after a stopped turn, are each answered and saved once', async () => {
  const runningApp = await ensureApp();
  const chats = path.join(await runningApp.vault(), '.brulion', 'chats');
  /** The saved messages of the thread that begins with `first`: `[role, text]`. */
  const savedAfter = (first) => {
    for (const file of fs.existsSync(chats) ? fs.readdirSync(chats) : []) {
      const { messages } = JSON.parse(fs.readFileSync(path.join(chats, file), 'utf8'));
      if (messages[0]?.text === first) return messages.map((msg) => [msg.role, msg.text]);
    }
    return [];
  };
  const answer = 'I can add a unit (try “add tablespoons”) or explain the converter.';
  const prompts = ['Pierwsza — zażółć', 'Druga — gęślą', 'Trzecia — jaźń'];

  // 1. The agent still starts for the first message while the next ones are written. The field is
  // clicked once: it keeps the keyboard when the conversation takes the place of the thread's start.
  const write = async (prompt) => {
    const { focusedItem } = await runningApp.state();
    assert.equal(focusedItem?.objectName, 'chat-composer-input', `the keyboard's place before “${prompt}”`);
    await runningApp.type(prompt);
    await runningApp.key('Return');
  };
  await runningApp.click({ objectName: 'agents-new-project-thread-btn' });
  await runningApp.waitFor({ objectName: 'agents-draft-hero' });
  await runningApp.click({ objectName: 'chat-composer-input' });
  await write(prompts[0]);
  await write(prompts[1]);
  await runningApp.waitFor({ objectName: 'agents-draft-hero', gone: true });
  await write(prompts[2]);
  const answered = prompts.flatMap((prompt) => [
    ['user', prompt],
    ['assistant', answer],
  ]);
  await until(
    () => {
      const saved = savedAfter(prompts[0]);
      if (saved.length < answered.length) {
        throw new Error(`the thread holds ${JSON.stringify(saved)}`);
      }
      return true;
    },
    'three answers saved',
    45_000,
  );
  assert.deepEqual(savedAfter(prompts[0]), answered);

  // 2. A turn stopped while its question waits: the next message is answered, and saved after it.
  await clickComposerAndSend(runningApp, 'Dodaj łyżkę stołową — add tablespoons');
  await runningApp.waitFor({ objectName: 'acp-approval-card' }, 30_000);
  await waitForUnobscured(runningApp, 'chat-stop', { enabled: true });
  await runningApp.click({ objectName: 'chat-stop' });
  await until(
    async () => !(await runningApp.exists({ objectName: 'acp-approval-card' })),
    'the question is gone with its turn',
  );
  const next = 'Jednak nie — co potrafisz zrobić?';
  await clickComposerAndSend(runningApp, next);
  await until(
    () => savedAfter(prompts[0]).filter(([, text]) => text === answer).length === 4,
    'the answer after the stopped turn is saved',
    45_000,
  );
  assert.deepEqual(savedAfter(prompts[0]).slice(-2), [
    ['user', next],
    ['assistant', answer],
  ]);
});
