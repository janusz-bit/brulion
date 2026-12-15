// End-to-end verification of Agents view Changes panel git-status reload in the real Tauri desktop app:
// 1. Modifying files in an already-open git project while the Changes panel is closed, then opening
//    the Changes panel, reloads git status immediately (including Polish diacritics) instead of
//    showing a stale "Working tree is clean" state.
// 2. Running a scripted ACP coding agent ("Bench Agent", scripts/ux-bench/fake-agent.mjs) that edits
//    `pantry/units.py` automatically refreshes git status and the header Changes badge count when
//    the agent turn ends, and opening Changes shows `pantry/units.py` and its `+ "tbsp": 14.79` diff
//    without switching projects or reloading the app.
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
  const name = `agents-changes-reload-${t.name}`.replace(/[^\p{L}\p{N}]+/gu, '-');
  fs.writeFileSync(path.join(folder, `${name}.log`), app.log());
  try {
    fs.writeFileSync(
      path.join(folder, `${name}.state.json`),
      JSON.stringify(await app.state(), null, 2),
    );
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
      // Speed up scripted streaming chunks so the full ACP coding turn finishes quickly.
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

async function diffToggleText(runningApp) {
  const items = await runningApp.find({ objectName: 'agents-toggle-diff' });
  return items[0]?.text ?? '';
}

test('opening Changes panel reloads git status when files change while the project is already open', async () => {
  const runningApp = await ensureApp();

  // Open Changes panel while clean -> confirms initial clean state.
  await runningApp.click({ objectName: 'agents-toggle-diff' });
  await runningApp.waitFor({ objectName: 'agents-diff-panel' }, 15_000);
  await runningApp.waitFor({ objectName: 'code-clean-msg' }, 15_000);

  // Close Changes panel.
  await runningApp.click({ objectName: 'agents-toggle-diff' });
  await runningApp.waitFor({ objectName: 'agents-diff-panel', gone: true }, 10_000);

  // Create an untracked file with Polish diacritics while the project stays open.
  const untrackedName = 'notatki_zażółć.txt';
  const untrackedPath = path.join(repoDir, untrackedName);
  fs.writeFileSync(untrackedPath, 'Zażółć gęślą jaźń\n', 'utf8');

  // Reopen Changes panel -> must reload git status and show the new file (not "clean").
  await runningApp.click({ objectName: 'agents-toggle-diff' });
  await runningApp.waitFor({ objectName: 'agents-diff-panel' }, 15_000);
  await runningApp.waitFor({ objectName: `code-change-row-untracked-${untrackedName}` }, 15_000);
  assert.equal(
    await runningApp.exists({ objectName: 'code-clean-msg' }),
    false,
    'Changes panel must not show clean message after a file is added',
  );
  await until(
    async () => /\b1\b/.test(await diffToggleText(runningApp)),
    'header Changes toggle badge updates to 1',
    10_000,
  );

  // Clean up the untracked file, toggle closed and open again -> returns to clean state.
  await runningApp.click({ objectName: 'agents-toggle-diff' });
  await runningApp.waitFor({ objectName: 'agents-diff-panel', gone: true }, 10_000);
  fs.unlinkSync(untrackedPath);

  await runningApp.click({ objectName: 'agents-toggle-diff' });
  await runningApp.waitFor({ objectName: 'code-clean-msg' }, 15_000);
  await runningApp.click({ objectName: 'agents-toggle-diff' });
  await runningApp.waitFor({ objectName: 'agents-diff-panel', gone: true }, 10_000);
  await until(
    async () => !/\b1\b/.test(await diffToggleText(runningApp)),
    'header Changes toggle badge clears once working tree is clean again',
    10_000,
  );
});

test('completing a scripted ACP agent turn reloads git status, header badge, and Changes diff', async () => {
  const runningApp = await ensureApp();

  // Switch to the ACP Agents tab and explicitly select Bench Agent (never a host-installed CLI).
  await runningApp.click({ text: 'Agenci ACP', exact: true });
  await runningApp.waitFor({ objectName: 'acp-agents-panel' }, 15_000);
  await runningApp.waitFor({ objectName: 'acp-agent-tile-bench' }, 15_000);
  await runningApp.click({ objectName: 'acp-agent-tile-bench' });

  // Point the ACP session working directory at the pantry git repository.
  await runningApp.click({ objectName: 'acp-working-dir-input' });
  await runningApp.key('Ctrl+A');
  await runningApp.key('Backspace');
  await runningApp.type(repoDir);

  // Start the scripted ACP session and verify it started Bench Agent in `repoDir`.
  await runningApp.click({ objectName: 'acp-start-session-btn' });
  await runningApp.waitFor({ objectName: 'acp-prompt-input' }, 30_000);
  const sessionBar = await runningApp.handleOf('acp-active-session-bar');
  await until(
    async () => (await runningApp.find({ text: 'Bench Agent', within: sessionBar })).length > 0,
    'active ACP session bar shows Bench Agent',
    10_000,
  );

  // Send the scripted coding prompt that edits `pantry/units.py` to add tablespoons.
  await runningApp.click({ objectName: 'acp-prompt-input' });
  await runningApp.type('Add tablespoons to the unit converter and run the tests');
  await runningApp.click({ objectName: 'acp-send-prompt-btn' });

  // Approve the scripted agent's test command permission request.
  await runningApp.waitFor({ objectName: 'acp-approval-card' }, 30_000);
  await runningApp.click({ objectName: 'acp-approval-approve-btn' });

  // Wait for the turn's streamed response to arrive.
  await runningApp.waitFor({ text: 'Tablespoons added' }, 60_000);

  // Even BEFORE clicking Changes, finishing the ACP turn must refresh git status and update
  // the header Changes button badge count to 1.
  await until(
    async () => /\b1\b/.test(await diffToggleText(runningApp)),
    'header Changes badge updates to 1 automatically when the ACP turn ends',
    15_000,
  );

  // Open the Changes panel -> must show `pantry/units.py` instead of "Working tree is clean".
  await runningApp.click({ objectName: 'agents-toggle-diff' });
  await runningApp.waitFor({ objectName: 'agents-diff-panel' }, 15_000);
  await runningApp.waitFor({ objectName: 'code-change-row-unstaged-pantry/units.py' }, 15_000);
  assert.equal(
    await runningApp.exists({ objectName: 'code-clean-msg' }),
    false,
    'Changes panel must not show clean message after agent edited pantry/units.py',
  );

  // Click `pantry/units.py` and verify the diff pane displays the added tablespoon entry.
  await runningApp.click({ objectName: 'code-diff-open-unstaged-pantry/units.py' });
  const diffViewer = await runningApp.handleOf('code-diff-viewer');
  await until(
    async () => (await runningApp.find({ text: '14.79', within: diffViewer })).length > 0,
    'diff viewer displays the added tablespoon entry (14.79)',
    15_000,
  );
});
