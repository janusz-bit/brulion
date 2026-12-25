// SPDX-License-Identifier: MIT
//
// The two examples of docs/EXTENSIONS.md "Hooks" in the real desktop app, word for word: a page
// that keeps an index of the pages tagged #project in step, and one that writes a line into the
// day's journal for each task done. Also a sync's worth of files at once, and that nothing runs
// while the app is locked.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { sleep, until, useApp } from './lib/app.mjs';
import { X11Client } from './lib/x11.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const REFERENCE = fileURLToPath(new URL('../../docs/EXTENSIONS.md', import.meta.url));
const INDEX = 'Project index.md';

const PIN = ['4', '8', '2', '9'];
/** A locked app takes no key from the remote control: the lock screen gets the display's. */
const noKeys = process.platform !== 'linux' && 'the PIN is typed on the X11 display';

/** The example of the reference's "Hooks" that begins with `comment`. */
function example(comment) {
  const text = fs.readFileSync(REFERENCE, 'utf8');
  const hooks = text.slice(text.indexOf('\n## Hooks\n'), text.indexOf('\n## Questions\n'));
  const blocks = [...hooks.matchAll(/```luau\n([\s\S]*?)```/g)].map((match) => match[1]);
  const found = blocks.filter((code) => code.startsWith(comment));
  assert.equal(found.length, 1, `one example begins with "${comment}"`);
  return found[0];
}

async function approve(app, name, code) {
  const id = `page:Rozszerzenia/${name}.md`;
  const file = path.join(await app.vault(), 'Rozszerzenia', `${name}.md`);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(
    file,
    `---\ntags: [extension]\npermissions: [write]\n---\n\n\`\`\`luau\n${code}\`\`\`\n`,
  );
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: `ext-approve-btn-${id}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${id}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);
}

/** The index page's lines about the notebook's projects. */
async function index(app) {
  return (await app.read(INDEX)).split('\n').filter((line) => line.startsWith('- '));
}

async function indexIs(app, lines, what) {
  try {
    await until(async () => JSON.stringify(await index(app)) === JSON.stringify(lines), what, 30_000);
  } catch (err) {
    err.message += `\nthe index: ${JSON.stringify(await index(app), null, 1)}`;
    throw err;
  }
}

test('the index page follows what other programs write and what is ticked in the app', async () => {
  const app = await session.app();
  await approve(app, 'Indeks', example('-- Keeps the page "Project index"'));
  await approve(app, 'Dziennik', example('-- Every task done on this device'));
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true });

  await app.writeNote('Łódka.md', '---\ntags: [project]\n---\n\n- [ ] Zażółcić żagiel\n- [ ] Kupić wiosło\n');
  await indexIs(app, ['- [[Łódka]] — open tasks: 2'], 'the index has the page');
  // The text of the reference: the page as a whole is the extension's.
  assert.equal(
    await app.read(INDEX),
    'Written by the extension; changes here are replaced.\n\n- [[Łódka]] — open tasks: 2\n',
  );

  // The first start writes today's page: without it the line of the example makes the day.
  const journal = `journals/${await app.today()}.md`;
  fs.rmSync(path.join(await app.vault(), journal));
  await app.control.call('open', { ref: 'Łódka' });
  await app.waitFor({ route: 'page' }, 15_000);
  const [box] = await until(async () => {
    const found = await app.find({ type: 'checkbox', text: 'Zażółcić żagiel' });
    return found.length ? found : null;
  }, 'the task is on screen');
  await app.click({ handle: box.handle });
  await indexIs(app, ['- [[Łódka]] — open tasks: 1'], 'the index follows the tick');

  const line = '- Done: Zażółcić żagiel ([[Łódka]])';
  await until(async () => (await app.read(journal)).includes(line), 'the journal has its line');
  // The day was made by that line: its own extension hears nothing of it.
  await sleep(2_500);
  assert.ok(!(await app.read(journal)).includes('Three things for today'));
  await app.assertNoJsErrors();
});

test('a task done on another device is no line in the journal, and 500 notes at once are followed', async () => {
  const app = await session.app();
  const vault = await app.vault();
  const journal = `journals/${await app.today()}.md`;
  const before = await app.read(journal);
  fs.mkdirSync(path.join(vault, 'Zsynchronizowane'), { recursive: true });
  for (let n = 0; n < 500; n += 1) {
    const tags = n < 3 ? '---\ntags: [project]\n---\n\n' : '';
    fs.writeFileSync(
      path.join(vault, 'Zsynchronizowane', `Notatka ${n}.md`),
      `${tags}- [ ] Zadanie ${n}: gęś\n`,
    );
  }
  const projects = [0, 1, 2].map((n) => `- [[Notatka ${n}]] — open tasks: 1`);
  const boat = '- [[Łódka]] — open tasks: 1';
  await until(async () => (await index(app)).length === 4, 'the index has the new pages', 30_000);
  assert.deepEqual((await index(app)).sort(), [...projects, boat].sort());

  await app.writeNote('Zsynchronizowane/Notatka 0.md', '---\ntags: [project]\n---\n\n- [x] Zadanie 0: gęś\n');
  await until(
    async () => (await index(app)).includes('- [[Notatka 0]] — open tasks: 0'),
    'the index follows',
    30_000,
  );
  await sleep(2_500);
  assert.equal(await app.read(journal), before, "the other device's own extension writes that line");
  await app.assertNoJsErrors();
});

test('nothing runs while the app is locked, and it catches up after the unlock', { skip: noKeys }, async () => {
  const app = await session.app();
  await app.control.call('command', { id: 'open-applock' });
  await app.waitFor({ objectName: 'applock-modal' });
  for (const field of ['applock-new-input', 'applock-confirm-input']) {
    await app.click({ objectName: field });
    await app.type(PIN.join(''));
  }
  await app.click({ objectName: 'applock-save-btn' });
  await app.waitFor({ objectName: 'applock-remove-btn' });
  await app.key('Escape');
  await app.waitFor({ objectName: 'applock-modal', gone: true });

  const vault = await app.vault();
  const before = await app.read(INDEX);
  await app.control.call('command', { id: 'lock-vault' });
  await until(async () => (await app.state()).locked, 'the app is locked');
  fs.writeFileSync(
    path.join(vault, 'Wyspa.md'),
    '---\ntags: [project]\n---\n\n- [ ] Opłynąć wyspę\n',
  );
  await sleep(3_500);
  assert.equal(fs.readFileSync(path.join(vault, INDEX), 'utf8'), before, 'nothing ran');

  const x11 = await X11Client.connect(process.env.DISPLAY);
  try {
    await until(async () => {
      await x11.warpPointer(5, 5);
      await x11.pressKeys('Control+a', ...PIN, 'Enter');
      return until(async () => !(await app.state()).locked, 'the lock screen goes', 12_000);
    }, 'the PIN opens the app', 60_000);
  } finally {
    // Beside every window again: the next file looks at the first picture of one.
    await x11.warpPointer(x11.width - 1, x11.height - 1);
    x11.close();
  }
  await until(
    async () => (await index(app)).includes('- [[Wyspa]] — open tasks: 1'),
    'the index follows after the unlock',
    30_000,
  );
});
