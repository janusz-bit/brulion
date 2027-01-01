// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for Plugin Kernel Stage 3 (typed UI slot tree, 5 cardinalities,
// declarative `builtinSlot` `<BuiltIn />` decoration, CSS boundaries, trap fallback, and
// Restricted Mode gating) using the ABI v2 WASM fixture (`e2e_smoke.wasm`):
//   1. `page.footer` `wrap` decorator wrapping `<BuiltIn />` (`ext-builtin-slot-page.footer`)
//      with Polish UTF-8 summary banner (`ąćęłńóśźż`) alongside `page.header` and `page.footer`
//      `list` contributions;
//   2. `keyed` `note.blockRenderer` for custom fenced language `smoke-card` (never hijacking
//      built-in `calc` blocks);
//   3. Dynamic `brulion.app.decorate` / `brulion.app.decorators` (`slot-decorators-inspect`,
//      `slot-trap-on`, `slot-trap-off`) proving a trapping decorator falls back cleanly to
//      rendering the unwrapped `<BuiltIn />` footer without JS errors;
//   4. Agents slots: `agents.composer.controls`, `agents.composer.below`, `keyed`
//      `agents.mentionProvider` (`@smoke`), and live `keyed` `agents.toolCard` (`read`) during a
//      scripted ACP turn;
//   5. DOM isolation attributes (`data-slot`, `data-plugin`, `data-plugin-gen`, `data-wrap-depth`,
//      `data-entry-key`) verified via `inspect`;
//   6. Restricted Mode suppresses all non-built-in Stage 3 slots and decorators while keeping
//      built-in UI visible.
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

const FIXTURE_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_smoke.wasm',
);
const BENCH_DIR = path.resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  '../../scripts/ux-bench',
);

const EXT_PAGE = 'Plugins/SlotTree.md';
const EXT_ID = `wasm:${EXT_PAGE}`;
const EXT_NOTE = `---
tags: [plugin, wasm]
wasm: e2e_smoke.wasm
permissions: [write, app]
---

Test drzewa slotów i dekoratorów Plugin Kernel Stage 3 (ąćęłńóśźż).
`;

const NOTE_FILE = 'Żółw.md';
const NOTE_CONTENT = `# Żółw

Zażółć gęślą jaźń — notatka z własnym blokiem kodu.

\`\`\`smoke-card
Zażółć gęślą jaźń — treść karty
\`\`\`

\`\`\`calc
2 + 3
\`\`\`
`;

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
  fs.cpSync(path.join(BENCH_DIR, 'sample-repo'), repoDir, { recursive: true });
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

async function inspectAttributes(app, objectName) {
  await app.waitFor({ objectName }, 20_000);
  const [item] = await app.find({ objectName });
  assert.ok(item?.handle, `expected element with objectName=${objectName}`);
  const inspected = await app.control.call('inspect', {
    handle: item.handle,
    depth: 1,
    properties: true,
  });
  return { item, attrs: inspected.root?.properties?.attributes ?? {} };
}

function assertPluginBoundary(attrs, expectedSlot, expectedPlugin) {
  assert.equal(attrs['data-slot'], expectedSlot, `data-slot mismatch: ${JSON.stringify(attrs)}`);
  assert.equal(
    attrs['data-plugin'],
    expectedPlugin,
    `data-plugin mismatch: ${JSON.stringify(attrs)}`,
  );
  const gen = Number(attrs['data-plugin-gen']);
  assert.ok(
    Number.isInteger(gen) && gen >= 0,
    `expected integer data-plugin-gen, got ${JSON.stringify(attrs['data-plugin-gen'])}`,
  );
}

async function approveExtension(app, id) {
  await app.waitFor({ objectName: `ext-approve-btn-${id}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${id}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);
}

async function toastWith(app, text) {
  return until(
    async () => (await app.state()).lastToasts?.find((toast) => toast.text?.includes(text)) ?? null,
    `a message with "${text}"`,
    30_000,
  );
}

let profile;
let app;
let repoDir;
let prepared = false;

afterEach(appAfterEach(() => app));
after(async () => {
  try {
    await app?.stop();
  } finally {
    profile?.remove();
  }
});

async function ensurePreparedApp() {
  if (!app) {
    pathWithoutAgents();
    profile = new Profile({
      env: { UXB_AGENT_DELAY_MS: '20' },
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
              command: `"${process.execPath}" "${path.join(BENCH_DIR, 'fake-agent.mjs')}"`,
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
  }

  if (!prepared) {
    const vault = await app.vault();
    await app.writeNote(NOTE_FILE, NOTE_CONTENT);
    const pluginsDir = path.join(vault, 'Plugins');
    fs.mkdirSync(pluginsDir, { recursive: true });
    fs.copyFileSync(FIXTURE_WASM, path.join(pluginsDir, 'e2e_smoke.wasm'));
    fs.writeFileSync(path.join(vault, ...EXT_PAGE.split('/')), EXT_NOTE);

    await app.control.call('navigate', { route: 'extensions' });
    await app.waitFor({ objectName: 'extensions-view' }, 30_000);
    await approveExtension(app, EXT_ID);

    // Disable Restricted Mode so the approved notebook plugin activates its Stage 3 slots.
    await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
    await app.click({ objectName: 'extensions-restricted-mode-toggle' });
    await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 20_000);

    await until(
      async () => {
        const { items } = await app.control.call('contributions');
        return items.some((i) => i.extension === EXT_ID && i.id === 'smoke-page-header')
          ? true
          : null;
      },
      'Stage 3 contributions registered',
      30_000,
    );
    prepared = true;
  }

  return app;
}

test('page.header, page.footer wrap with builtinSlot, note.blockRenderer, and trap fallback work in the running app', async () => {
  const runningApp = await ensurePreparedApp();

  await runningApp.control.call('open', { ref: 'Żółw' });
  await runningApp.waitFor({ route: 'page' }, 20_000);
  await runningApp.waitFor({ text: 'Zażółć gęślą jaźń' }, 20_000);

  // 1. `page.header` list contribution emits data-slot / data-plugin / data-plugin-gen.
  const headerItem = await inspectAttributes(
    runningApp,
    'ext-contrib-page.header-smoke-page-header',
  );
  assertPluginBoundary(headerItem.attrs, 'page.header', EXT_ID);

  // 2. `page.footer` wrap decorator renders Polish UTF-8 banner AND preserves `<BuiltIn />`.
  const footerWrap = await inspectAttributes(runningApp, 'ext-wrap-page.footer-smoke-footer-wrap');
  assertPluginBoundary(footerWrap.attrs, 'page.footer', EXT_ID);
  assert.equal(footerWrap.attrs['data-wrap-depth'], '0');
  await runningApp.waitFor({ text: 'Podsumowanie stopki ąćęłńóśźż' }, 20_000);

  const builtinFooter = await inspectAttributes(runningApp, 'ext-builtin-slot-page.footer');
  assert.equal(builtinFooter.attrs['data-builtin-slot'], 'page.footer');
  await runningApp.waitFor({ objectName: 'page-footer-bar' }, 20_000);

  const footerListItem = await inspectAttributes(
    runningApp,
    'ext-contrib-page.footer-smoke-page-footer-item',
  );
  assertPluginBoundary(footerListItem.attrs, 'page.footer', EXT_ID);

  // 3. `keyed` `note.blockRenderer` renders custom `smoke-card` fence without hijacking `calc`.
  const blockRenderer = await inspectAttributes(
    runningApp,
    'ext-keyed-note.blockRenderer-smoke-block-renderer',
  );
  assertPluginBoundary(blockRenderer.attrs, 'note.blockRenderer', EXT_ID);
  assert.equal(blockRenderer.attrs['data-entry-key'], 'smoke-card');
  await runningApp.waitFor({ text: 'Karta bloku ąćęłńóśźż (smoke-card)' }, 20_000);
  await runningApp.waitFor({ text: 'Treść: Zażółć gęślą jaźń — treść karty' }, 20_000);
  await runningApp.waitFor({ objectName: 'rich-calc-block-0' }, 20_000);
  const [calcCard] = await runningApp.find({ objectName: 'rich-calc-block-0' });
  assert.ok(calcCard?.handle, 'expected rich-calc-block-0 handle');
  const calcTree = await runningApp.control.call('inspect', {
    handle: calcCard.handle,
    depth: 5,
  });
  const calcTexts = [];
  const collectTexts = (node) => {
    if (!node) return;
    if (typeof node.text === 'string' && node.text.trim()) calcTexts.push(node.text.trim());
    for (const child of node.children ?? []) collectTexts(child);
  };
  collectTexts(calcTree.root);
  const calcJoined = calcTexts.join(' | ');
  assert.ok(
    calcJoined.includes('2 + 3') && calcTexts.some((t) => t === '5' || t.includes('5')),
    `expected built-in calc block to evaluate 2 + 3 -> 5, got ${JSON.stringify(calcTexts)}`,
  );

  // 4. Dynamic `brulion.app.decorators` (`slot-decorators-inspect`) & `brulion.app.decorate`
  //    (`slot-trap-on`) triggered by clicking the real `page.header` and `page.footer` buttons,
  //    proving a trapping wrap decorator falls back cleanly to `<BuiltIn />`.
  await runningApp.click({ objectName: 'ext-contrib-page.header-smoke-page-header' });
  await toastWith(runningApp, 'Dekoratory zapisane');
  const decReport = await until(
    async () => (await runningApp.read('Dekoratory.md')) || null,
    'Dekoratory.md written',
    20_000,
  );
  for (const id of [
    'smoke-footer-wrap',
    'smoke-tool-card',
    'smoke-block-renderer',
    'smoke-mention-provider',
  ]) {
    assert.ok(decReport.includes(id), `expected decorator ${id} in ${decReport}`);
  }

  await runningApp.click({ objectName: 'ext-contrib-page.footer-smoke-page-footer-item' });
  await toastWith(runningApp, 'Pułapka stopki włączona');
  const trapReport = await until(
    async () => (await runningApp.read('DekoratoryTrap.md')) || null,
    'DekoratoryTrap.md written',
    20_000,
  );
  assert.match(trapReport, /^footer_decorators=2$/m);

  // Reload page view so the priority-50 trapping wrap decorator executes and falls back to `<BuiltIn />`.
  await runningApp.control.call('navigate', { route: 'extensions' });
  await runningApp.waitFor({ objectName: 'extensions-view' }, 20_000);
  await runningApp.control.call('open', { ref: 'Żółw' });
  await runningApp.waitFor({ route: 'page' }, 20_000);
  await runningApp.waitFor({ objectName: 'page-footer-bar' }, 20_000);
  await runningApp.waitFor({ objectName: 'ext-contrib-page.footer-smoke-page-footer-item' }, 20_000);
  await runningApp.waitFor(
    { objectName: 'ext-wrap-page.footer-smoke-footer-trap', gone: true },
    15_000,
  );

  // Click the footer button again to toggle the trapping decorator off cleanly.
  await runningApp.click({ objectName: 'ext-contrib-page.footer-smoke-page-footer-item' });
  await toastWith(runningApp, 'Pułapka stopki wyłączona');

  await runningApp.assertNoJsErrors();
});

test('Agents composer slots, keyed mentionProvider, and keyed toolCard render and Restricted Mode hides all plugin slots', async () => {
  const runningApp = await ensurePreparedApp();

  await runningApp.control.call('navigate', { route: 'agents' });
  await runningApp.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
  await runningApp.waitFor({ objectName: 'agents-unified-project-pantry' }, 20_000);

  await runningApp.waitFor({ objectName: 'agents-new-project-thread-btn' }, 15_000);
  await runningApp.click({ objectName: 'agents-new-project-thread-btn' });
  await runningApp.waitFor({ objectName: 'chat-composer-input' }, 20_000);

  // 1. `agents.composer.controls` & `agents.composer.below` list contributions.
  const composerCtrl = await inspectAttributes(
    runningApp,
    'ext-contrib-agents.composer.controls-smoke-composer-ctrl',
  );
  assertPluginBoundary(composerCtrl.attrs, 'agents.composer.controls', EXT_ID);

  const composerBelow = await inspectAttributes(
    runningApp,
    'ext-contrib-agents.composer.below-smoke-composer-below',
  );
  assertPluginBoundary(composerBelow.attrs, 'agents.composer.below', EXT_ID);

  // 2. `keyed` `agents.mentionProvider` surfaces Polish `@smoke` candidate with slot attributes.
  await runningApp.click({ objectName: 'chat-composer-input' });
  await runningApp.type('@smoke');
  const mentionRow = await inspectAttributes(runningApp, `agents-mention-plugin-${EXT_ID}-0`);
  assertPluginBoundary(mentionRow.attrs, 'agents.mentionProvider', EXT_ID);
  assert.ok(
    mentionRow.item.text?.includes('Żółw dymny (ąćęłńóśźż)'),
    `expected Polish mention candidate, got ${JSON.stringify(mentionRow.item.text)}`,
  );
  await runningApp.key('Escape');

  // 3. Live `keyed` `agents.toolCard` renders for the scripted ACP `read` tool call.
  await until(
    async () => {
      const [picker] = await runningApp.find({ objectName: 'agents-model-picker-btn' });
      return picker?.text?.includes('Bench Agent') ? picker : null;
    },
    'model picker selects Bench Agent',
    15_000,
  );
  await runningApp.click({ objectName: 'chat-composer-input' });
  await runningApp.key('Ctrl+A');
  await runningApp.key('Backspace');
  await runningApp.type('Add tablespoons to the unit converter and run the tests');
  await runningApp.click({ objectName: 'chat-send' });

  await runningApp.waitFor({ objectName: 'acp-approval-card' }, 30_000);
  const toolCard = await inspectAttributes(
    runningApp,
    'ext-keyed-agents.toolCard-smoke-tool-card',
  );
  assertPluginBoundary(toolCard.attrs, 'agents.toolCard', EXT_ID);
  assert.equal(toolCard.attrs['data-entry-key'], 'read');
  await runningApp.waitFor({ text: 'Karta narzędzia ąćęłńóśźż: Read pantry/units.py' }, 20_000);

  await runningApp.click({ objectName: 'acp-approval-approve-btn' });
  await runningApp.waitFor({ text: 'Tablespoons added' }, 60_000);

  // 4. Restricted Mode hides all non-built-in Stage 3 slots and decorators.
  await runningApp.control.call('navigate', { route: 'extensions' });
  await runningApp.waitFor({ objectName: 'extensions-view' }, 20_000);
  await runningApp.click({ objectName: 'extensions-restricted-mode-toggle' });
  await runningApp.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);

  await runningApp.control.call('open', { ref: 'Żółw' });
  await runningApp.waitFor({ route: 'page' }, 20_000);
  await runningApp.waitFor({ objectName: 'page-footer-bar' }, 20_000);
  await runningApp.waitFor({ objectName: 'ext-wrap-page.footer-smoke-footer-wrap', gone: true }, 15_000);
  await runningApp.waitFor({ objectName: 'ext-contrib-page.header-smoke-page-header', gone: true }, 15_000);
  await runningApp.waitFor({ objectName: 'ext-contrib-page.footer-smoke-page-footer-item', gone: true }, 15_000);
  await runningApp.waitFor(
    { objectName: 'ext-keyed-note.blockRenderer-smoke-block-renderer', gone: true },
    15_000,
  );

  await runningApp.control.call('navigate', { route: 'agents' });
  await runningApp.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
  await runningApp.waitFor(
    { objectName: 'ext-contrib-agents.composer.controls-smoke-composer-ctrl', gone: true },
    15_000,
  );
  await runningApp.waitFor(
    { objectName: 'ext-contrib-agents.composer.below-smoke-composer-below', gone: true },
    15_000,
  );

  await runningApp.assertNoJsErrors();
});
