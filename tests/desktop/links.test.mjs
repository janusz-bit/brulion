// `brulion://` links given to the app while it runs: a second start of the app hands its link
// to the running one and ends (docs/TAURI.md "Deep links"). The running app acts on a link once,
// whatever happens in the notebook afterwards.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { appBinary, sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

/** Starts the app once more with `url`; that start ends once the running app has the link. */
async function openLink(url) {
  const child = spawn(appBinary(), [url], { env: session.profile().environment(), stdio: 'ignore' });
  const ended = new Promise((resolve) => child.once('exit', resolve));
  const inTime = await Promise.race([ended.then(() => true), sleep(30_000).then(() => false)]);
  if (!inTime) {
    child.kill();
    assert.fail(`the second start of the app did not end: ${url}`);
  }
}

/** The notebook's Markdown files whose name starts with `prefix`, as paths in the notebook. */
function filesStarting(vault, prefix) {
  const found = [];
  const walk = (folder) => {
    for (const entry of fs.readdirSync(path.join(vault, folder), { withFileTypes: true })) {
      const relative = path.posix.join(folder, entry.name);
      if (entry.isDirectory()) {
        if (!entry.name.startsWith('.')) {
          walk(relative);
        }
      } else if (entry.name.startsWith(prefix) && entry.name.endsWith('.md')) {
        found.push(relative);
      }
    }
  };
  walk('');
  return found.sort();
}

async function writeIntoJournal(app, text) {
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type(text);
  await app.key('Return');
  await app.key('Escape');
  await app.idle();
}

test('a link that makes a page makes one page, however the notebook changes afterwards', async () => {
  const app = await session.app();
  const vault = await app.vault();
  await openLink('brulion://new?title=Zakupy%20na%20sobot%C4%99&content=-%20mleko%0A-%20chleb%20%C5%BCytni');

  const [file] = await until(() => {
    const made = filesStarting(vault, 'Zakupy');
    return made.length > 0 ? made : null;
  }, 'the page\'s file is there');
  assert.equal(path.posix.basename(file), 'Zakupy na sobotę.md');
  await until(async () => (await app.read(file)).includes('- chleb żytni'), 'the link\'s text is in the page');
  await app.idle();

  // The notebook changes, as it does with every edit and every file another program writes.
  await writeIntoJournal(app, 'Po linku: pierwsza zmiana');
  fs.writeFileSync(path.join(vault, 'Z innego programu.md'), '- żółw\n');
  await app.waitFor({ text: 'Z innego programu', exact: true }, 20_000);
  await writeIntoJournal(app, 'Po linku: druga zmiana');

  assert.deepEqual(filesStarting(vault, 'Zakupy'), [file]);
  assert.match(await app.read(file), /^- mleko\n- chleb żytni\n?$/);
});

test('a link opens the page it names, and the view then stays where the user goes', async () => {
  const app = await session.app();
  // By its name in any letter case.
  await openLink('brulion://open?page=zakupy%20NA%20sobot%C4%99');
  await app.waitFor({ route: { view: 'page', path: 'Zakupy na sobotę.md' } }, 20_000);
  await app.waitFor({ text: 'chleb żytni', exact: true });

  // The user goes elsewhere and works there: the link is not acted on again.
  await writeIntoJournal(app, 'Po otwarciu strony z linku');
  fs.writeFileSync(path.join(await app.vault(), 'Jeszcze jedna.md'), '- gęś\n');
  await app.waitFor({ text: 'Jeszcze jedna', exact: true }, 20_000);
  await app.idle();
  assert.equal((await app.state()).currentRoute.view, 'journal');

  await openLink('brulion://today');
  await app.waitFor({ route: 'journal' });
});
