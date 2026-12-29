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

afterEach(appAfterEach(() => app));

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
      // Speed up scripted streaming chunks so the full ACP coding turn finishes quickly.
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

  // Start a new project thread under `pantry` directly in the unified Agents view (Variant A).
  await runningApp.waitFor({ objectName: 'agents-new-project-thread-btn' }, 15_000);
  await runningApp.click({ objectName: 'agents-new-project-thread-btn' });

  // Wait for Bench Agent to be selected in the model picker (the only agent registered in this profile).
  await until(
    async () => {
      const [picker] = await runningApp.find({ objectName: 'agents-model-picker-btn' });
      return picker?.text?.includes('Bench Agent') ? picker : null;
    },
    'model picker selects Bench Agent',
    15_000,
  );

  // Send the scripted coding prompt that edits `pantry/units.py` to add tablespoons.
  await runningApp.waitFor({ objectName: 'chat-composer-input' }, 15_000);
  await runningApp.click({ objectName: 'chat-composer-input' });
  await runningApp.key('Ctrl+A');
  await runningApp.key('Backspace');
  await runningApp.type('Add tablespoons to the unit converter and run the tests');
  await runningApp.click({ objectName: 'chat-send' });

  // Approve the scripted agent's test command permission request inline in the thread canvas.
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

  // Per DESIGN.md, completing a turn with file edits auto-opens Changes on desktop (or opens on click).
  if (!(await runningApp.exists({ objectName: 'agents-diff-panel' }))) {
    await runningApp.click({ objectName: 'agents-toggle-diff' });
  }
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
