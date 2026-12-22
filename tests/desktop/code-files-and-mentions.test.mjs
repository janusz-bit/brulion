// The files of a project in the Agents view of the real desktop app, on a small git repository of
// the test's own:
// 1. an opened file's viewer and its buttons stand inside the dock, at 1200×800 and 820×1024;
// 2. "@" in the composer offers files and folders with Polish names, Enter in the list writes the
//    path without sending, and the agent gets the named file as a `resource_link`
//    (docs/CODE-FILES.md "@-mentions");
// 3. the dialogs "Clone and worktrees", "Pull request" and "Scripts" keep their fields and buttons
//    off their edge;
// 4. in the phone's shell Enter starts a new line and the button sends.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { App, appAfterEach, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const POLISH_FILE = 'docs/Zażółć gęślą.md';
const agent = path.resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  '../../scripts/ux-bench/fake-agent.mjs',
);

let profile;
let app;
let repo;
let agentLog;

afterEach(appAfterEach(() => app));
after(async () => {
  try {
    await app?.stop();
  } finally {
    profile?.remove();
  }
});

function configDir() {
  switch (process.platform) {
    case 'win32':
      return path.join(process.env.APPDATA ?? '', IDENTIFIER);
    case 'darwin':
      return path.join(profile.home, 'Library', 'Application Support', IDENTIFIER);
    default:
      return path.join(profile.home, '.config', IDENTIFIER);
  }
}

function makeRepo() {
  const files = {
    'README.md': '# Spiżarnia\n',
    '.gitignore': '.env\n',
    '.env': 'KLUCZ=1\n',
    [POLISH_FILE]: '# Jaźń\n',
    'src/main.py': Array.from({ length: 60 }, (_, i) => `print(${i})`).join('\n'),
  };
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(repo, name)), { recursive: true });
    fs.writeFileSync(path.join(repo, name), text);
  }
  const git = (...args) => execFileSync('git', args, { cwd: repo, stdio: 'pipe' });
  git('init');
  git('config', 'user.name', 'Brulion E2E');
  git('config', 'user.email', 'e2e@brulion.invalid');
  git('add', '-A');
  git('commit', '-m', 'Start');
}

/** The app at `size` with the project's Agents view open; the first call makes the profile. */
async function openAgents(size) {
  if (!profile) {
    profile = new Profile({ env: { UXB_AGENT_DELAY_MS: '10' } });
    repo = path.join(profile.base, 'spizarnia');
    agentLog = path.join(profile.base, 'agent.jsonl');
    profile.extraEnv.UXB_AGENT_LOG = agentLog;
    makeRepo();
    fs.mkdirSync(configDir(), { recursive: true });
    fs.writeFileSync(
      path.join(configDir(), 'shell-state.json'),
      JSON.stringify({
        codeProjects: [
          { id: 'spizarnia', name: 'spizarnia', rootPath: repo, addedAt: '2026-12-22 10:00' },
        ],
        acpAgents: [
          { id: 'bench', name: 'Bench Agent', command: `"${process.execPath}" "${agent}"`, args: [] },
        ],
      }),
    );
    app = await App.start(profile, ['--size', size]);
    await app.finishSetup();
  } else {
    const before = app;
    app = undefined;
    await before.stop();
    app = await App.start(profile, ['--size', size]);
  }
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'chat-composer-input' }, 20_000);
}

async function box(objectName) {
  const [item] = await app.find({ objectName });
  assert.ok(item, `${objectName} is on the page`);
  return item.geometry;
}

async function fieldText() {
  const [field] = await app.find({ objectName: 'chat-composer-input' });
  return field?.text ?? '';
}

function inside(inner, outer, what, margin = 0) {
  assert.ok(
    inner.x >= outer.x + margin &&
      inner.x + inner.width <= outer.x + outer.width - margin &&
      inner.y >= outer.y &&
      inner.y + inner.height <= outer.y + outer.height,
    `${what}: ${JSON.stringify(inner)} is not inside ${JSON.stringify(outer)}`,
  );
}

async function openDock() {
  await app.waitFor({ objectName: 'agents-unified-project-spizarnia' });
  await app.click({ objectName: 'agents-unified-project-spizarnia' });
  await app.idle();
  if (!(await app.exists({ objectName: 'agents-diff-panel' }))) {
    await app.click({ objectName: 'agents-toggle-diff' });
  }
  await app.waitFor({ objectName: 'agents-dock-project-toolbar' });
}

for (const size of ['1200x800', '820x1024']) {
  test(`${size}: an opened file and its buttons are inside the dock`, async () => {
    await openAgents(size);
    await openDock();
    await app.click({ objectName: 'agents-dock-tab-files' });
    for (const name of ['src/main.py', POLISH_FILE]) {
      await app.waitFor({ objectName: `code-file-row-${name}` });
      await app.click({ objectName: `code-file-row-${name}` });
      await app.waitFor({ objectName: 'code-file-source' });
      await until(async () => {
        const within = await app.handleOf('code-file-viewer');
        return (await app.find({ text: name, exact: true, within })).length > 0;
      }, `the viewer shows ${name}`);
      await app.idle();
      const dock = await box('agents-diff-panel');
      const viewer = await box('code-file-viewer');
      assert.ok(
        viewer.x >= dock.x && viewer.x + viewer.width <= dock.x + dock.width,
        `the viewer ${JSON.stringify(viewer)} is as wide as the dock ${JSON.stringify(dock)} lets it`,
      );
      for (const button of ['code-find-open-btn', 'code-copy-mention-btn']) {
        inside(await box(button), dock, `${name}: ${button}`);
      }
    }
    assert.equal((await app.state()).layoutHealth.overflow, false);
  });
}

test('"@" offers the project\'s files; Enter in the list writes the path, the agent gets the file', async () => {
  await openAgents('1200x800');
  // A thread of the project with the test's agent (a new one would take the first agent installed).
  await app.control.call(
    'chatStart',
    { text: 'explain', project: 'spizarnia', partner: 'acp:bench' },
    30_000,
  );
  await until(async () => {
    const { chats } = await app.control.call('chatLive', {});
    return chats.some((c) => c.project === 'spizarnia' && c.state === 'idle');
  }, 'the first turn has ended', 45_000);
  const sidebar = await app.handleOf('agents-unified-sidebar');
  const [thread] = await until(async () => {
    const rows = await app.find({ text: 'explain', within: sidebar });
    return rows.length > 0 ? rows : null;
  }, 'the thread is in the sidebar');
  await app.click({ handle: thread.handle });
  await app.idle();

  // A folder, chosen with the arrows from what "doc" matches.
  await app.click({ objectName: 'chat-composer-input' });
  await app.type('explain @doc');
  await app.waitFor({ objectName: 'agents-file-mentions' });
  const offered = async () =>
    (await app.find({ type: 'option', within: await app.handleOf('agents-file-mentions') })).map(
      (o) => o.text,
    );
  assert.match((await offered())[0], /^docs\//, `folders are offered: ${await offered()}`);
  await app.key('Tab');
  await app.waitFor({ objectName: 'agents-file-mentions', gone: true });
  // (An item's text comes without the space at its end; the next word shows that it is there.)
  assert.equal(await fieldText(), 'explain @docs/');

  // A file with a Polish name, typed without its diacritics.
  await app.type('i @zazolc');
  await app.waitFor({ objectName: 'agents-file-mentions' });
  const list = await box('agents-file-mentions');
  const { window: win } = await app.state();
  inside(list, { x: 0, y: 0, width: win.width, height: win.height }, 'the list');
  await app.key('Return');
  await app.waitFor({ objectName: 'agents-file-mentions', gone: true });
  const message = `explain @docs/ i @"${POLISH_FILE}"`;
  assert.equal(await fieldText(), message, 'the path is in the field and nothing was sent');

  // A file git ignores is not offered, and naming it hands the agent nothing.
  await app.type('bez @.env');
  await app.idle();
  assert.equal(await app.exists({ objectName: 'agents-file-mentions' }), false);
  await app.key('Return');
  const blocks = await until(
    () =>
      fs
        .readFileSync(agentLog, 'utf8')
        .split('\n')
        .filter(Boolean)
        .map((line) => JSON.parse(line))
        .filter((m) => m.method === 'session/prompt')
        .map((m) => m.params.prompt)
        .find((prompt) => prompt.some((b) => b.type === 'text' && b.text.includes('@docs/'))),
    'the agent gets the message',
    45_000,
  );
  // (macOS makes the straight quotes typographic while the typing goes on.)
  const sent = blocks.find((b) => b.type === 'text').text.replace(/[„“”]/g, '"');
  assert.ok(sent.includes(message) && sent.includes('@.env'), sent);
  const links = blocks.filter((b) => b.type === 'resource_link');
  assert.deepEqual(
    links.map((b) => b.name),
    [path.posix.basename(POLISH_FILE)],
    'the file goes along, the folder and the ignored file do not',
  );
  assert.equal(
    fs.realpathSync(fileURLToPath(links[0].uri)),
    fs.realpathSync(fileURLToPath(pathToFileURL(path.join(repo, POLISH_FILE)))),
  );
});

test('the dialogs of Code mode keep their content off their edge', async () => {
  await openAgents('1200x800');
  await openDock();
  for (const [opener, dialog, items] of [
    ['code-clone-btn', 'code-clone-dialog', ['code-clone-url-input', 'code-clone-submit-btn']],
    ['code-pr-btn', 'code-pr-dialog', ['code-publish-name-input', 'code-publish-submit-btn']],
    ['code-scripts-btn', 'code-scripts-modal', ['code-script-add-btn', 'code-scripts-save-btn']],
  ]) {
    await app.click({ objectName: opener });
    await app.waitFor({ objectName: dialog });
    await app.idle();
    const frame = await box(dialog);
    for (const item of items) inside(await box(item), frame, `${dialog}: ${item}`, 12);
    const close = dialog.replace(/-(dialog|modal)$/, '-close');
    await app.click({ objectName: close });
    await app.waitFor({ objectName: dialog, gone: true });
  }
});

test('412x915: Enter starts a new line and the button sends', async () => {
  await openAgents('412x915');
  await app.click({ objectName: 'chat-composer-input' });
  await app.type('explain: pierwszy wiersz');
  await app.key('Return');
  await app.type('drugi wiersz');
  assert.match(await fieldText(), /^explain: pierwszy wiersz\s+drugi wiersz$/, 'Enter did not send');
  await app.click({ objectName: 'chat-send' });
  await until(async () => !(await fieldText()).includes('wiersz'), 'the button sends');
});
