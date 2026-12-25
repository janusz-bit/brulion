// SPDX-License-Identifier: MIT
//
// The reactions of the notebook's extensions (`brulion.on`, docs/EXTENSIONS.md "Hooks") in the
// real desktop app: an approved page writes a line for each event it hears, and the test reads
// them from the file — what was typed, ticked, changed by another program and shown, the end of a
// timer, the notebook opened; none in Restricted mode, none of the page's own writes, and none
// once it is switched off.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const ID = 'page:Rozszerzenia/Słuchacz.md';
const HEARD = 'Zdarzenia.md';
const PAGE = `---
tags: [extension]
permissions: [write]
---

Zapisuje, co się dzieje.

\`\`\`luau
local function told(e)
    local fields = {}
    for key, value in e do
        table.insert(fields, key .. "=" .. (if type(value) == "table" then table.concat(value, "+") else tostring(value)))
    end
    table.sort(fields)
    return table.concat(fields, "; ")
end

for _, event in { "save", "change", "task", "journal", "open", "timer", "route" } do
    brulion.on(event, function(e)
        brulion.appendToPage("Zdarzenia", "- " .. event .. ": " .. told(e))
    end)
end

brulion.on("task", function(e)
    if e.task == "x" and e.source == "app" then
        brulion.appendToPage("Zrobione", "- " .. e.plain)
    end
end)

brulion.command("minutnik", function() brulion.timer(1, { label = "Sesja żółwia" }) end)
\`\`\`
`;

/** The lines written down so far. */
async function heard(app) {
  return (await app.read(HEARD)).split('\n').filter(Boolean);
}

/** Waits for a line of `event` with every one of `fields`. */
async function hears(app, event, ...fields) {
  const holds = (line) =>
    line.startsWith(`- ${event}: `) && fields.every((field) => line.includes(field));
  try {
    await until(async () => (await heard(app)).some(holds), `"${event}" with ${fields.join(', ')}`);
  } catch (err) {
    err.message += `\nheard: ${JSON.stringify(await heard(app), null, 1)}`;
    throw err;
  }
}

test('nothing runs in Restricted mode, and what happened in it is not told later', async () => {
  const app = await session.app();
  const file = path.join(await app.vault(), 'Rozszerzenia', 'Słuchacz.md');
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, PAGE);
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: `ext-approve-btn-${ID}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${ID}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);

  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  await app.writeNote('W trybie ograniczonym.md', '- cisza\n');
  await sleep(2_500);
  assert.deepEqual(await heard(app), []);

  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true });
  const { extensions } = await app.control.call('extensions', {});
  const listed = extensions.find((e) => e.id === ID);
  assert.equal(listed.state, 'running');
  assert.equal(listed.kind, 'page');
  assert.deepEqual(listed.hooks, ['change', 'journal', 'open', 'route', 'save', 'task', 'timer']);
  // (What happened until the switch is dropped with the first round: the note comes after it.)
  await sleep(1_500);
  await app.writeNote('Zadania.md', '- [ ] Nakarmić żółwia\n');
  await hears(app, 'change', 'pages=Zadania;', 'paths=Zadania.md', 'sources=other', 'by=');
  assert.ok(!(await heard(app)).some((line) => line.includes('ograniczonym')));
  await app.assertNoJsErrors();
});

test('what is shown, typed and ticked comes with its fields, and the typing stays', async () => {
  const app = await session.app();
  await app.control.call('open', { ref: 'Zadania' });
  await app.waitFor({ route: 'page' }, 15_000);
  await hears(app, 'route', 'view=page', 'path=Zadania.md', 'page=Zadania', 'previous=extensions');

  await app.click({ objectName: 'outliner-append-trigger' });
  await app.type('Zażółć gęślą jaźń');
  await app.key('Return');
  await app.type('drugi wiersz');
  await app.key('Escape');
  await hears(app, 'save', 'page=Zadania', 'path=Zadania.md');
  await hears(app, 'change', 'paths=Zadania.md', 'sources=app');

  const [box] = await app.find({ type: 'checkbox', text: 'Nakarmić żółwia' });
  await app.click({ handle: box.handle });
  await hears(app, 'task', 'plain=Nakarmić żółwia', 'previous= ', 'task=x', 'source=app', 'page=Zadania');
  await until(async () => (await app.read('Zrobione.md')) === '- Nakarmić żółwia\n', 'the task is written down');
  assert.match(
    await app.read('Zadania.md'),
    /^- \[x\] Nakarmić żółwia ✅ \d{4}-\d\d-\d\d\n- Zażółć gęślą jaźń\n- drugi wiersz\n$/,
  );

  await app.control.call('navigate', { route: 'calendar' });
  await app.waitFor({ route: 'calendar' }, 15_000);
  await hears(app, 'route', 'view=calendar', `date=${await app.today()}`, 'previous=page');
  await app.assertNoJsErrors();
});

test('a daily note, the end of a timer and the notebook opened', async () => {
  let app = await session.app();
  const day = path.join(await app.vault(), 'journals', '2024-02-29.md');
  fs.writeFileSync(day, '- dzień przestępny\n');
  await hears(app, 'journal', 'date=2024-02-29', 'path=journals/2024-02-29.md', 'source=other');

  await app.control.call('command', { id: `ext.${ID}.minutnik` });
  await hears(app, 'timer', 'label=Sesja żółwia', 'late=false', 'seconds=1');

  // Restricted mode was off when the app was closed: it is off when it starts again.
  app = await session.restart();
  await hears(app, 'open', `date=${path.basename(await todaysFile(app), '.md')}`);
  assert.equal((await heard(app)).filter((line) => line.startsWith('- open:')).length, 1);
});

test('it heard none of its own writes, and hears nothing once it is switched off', async () => {
  const app = await session.app();
  const told = await heard(app);
  assert.ok(told.length > 5, JSON.stringify(told));
  assert.deepEqual(told.filter((line) => /paths?=(.*\+)?(Zdarzenia|Zrobione)\.md/.test(line)), []);

  await app.control.call('navigate', { route: 'extensions' });
  const [row] = await until(async () => {
    const found = await app.find({ type: 'switch', text: 'Słuchacz' });
    return found.length ? found : null;
  }, 'its row', 30_000);
  await app.click({ handle: row.handle });
  await until(
    async () => (await app.find({ type: 'switch', text: 'Słuchacz' }))[0]?.checked === false,
    'it is off',
  );
  // (The reaction to the view shown last may still be writing.)
  await sleep(1_500);
  const before = await heard(app);
  await app.writeNote('Po wyłączeniu.md', '- cisza\n');
  await sleep(2_500);
  assert.deepEqual(await heard(app), before);
  await app.assertNoJsErrors();
});

test('reactions that write too much are stopped, the page says why, and off and on brings them back', async () => {
  const app = await session.app();
  const id = 'page:Rozszerzenia/Kopie.md';
  const code = `brulion.on("change", function(e)
    for _, page in e.pages do
        if page == "Pamiętnik" then brulion.write("Duża", string.rep("x", 4000001)) end
        if page ~= "Kopie" then brulion.appendToPage("Kopie zmian", "- " .. page) end
    end
end)`;
  await app.writeNote(
    'Rozszerzenia/Kopie.md',
    `---\ntags: [extension]\npermissions: [write]\n---\n\n\`\`\`luau\n${code}\n\`\`\`\n`,
  );
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: `ext-approve-btn-${id}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${id}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);
  const listed = async () =>
    (await app.control.call('extensions', {})).extensions.find((e) => e.id === id);
  await until(async () => (await listed()).hooks.length === 1, 'it listens');
  const copies = async () => {
    const file = path.join(await app.vault(), 'Kopie zmian.md');
    return fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
  };

  await app.writeNote('Pamiętnik.md', '- żółw\n');
  await until(async () => (await listed()).reactionsStopped === 'writes', 'its reactions are off', 30_000);
  await app.waitFor({ text: 'Kopie: jego reakcje zapisały więcej, niż mogą w ciągu godziny.' }, 10_000);
  await app.writeNote('Cisza.md', '- cisza\n');
  await sleep(2_500);
  assert.ok(!(await copies()).includes('Cisza'));

  await app.control.call('navigate', { route: 'calendar' });
  await app.waitFor({ route: 'calendar' }, 15_000);
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: `ext-reactions-stopped-${id}` }, 30_000);
  for (const on of [false, true]) {
    const [row] = await app.find({ type: 'switch', text: 'Kopie' });
    await app.click({ handle: row.handle });
    await until(
      async () => (await app.find({ type: 'switch', text: 'Kopie' }))[0]?.checked === on,
      `the switch is ${on}`,
    );
  }
  await app.waitFor({ objectName: `ext-reactions-stopped-${id}`, gone: true }, 15_000);
  await app.writeNote('Znów.md', '- gęś\n');
  await until(async () => (await copies()).includes('- Znów'), 'it reacts again', 30_000);
  await app.assertNoJsErrors();
});

/** Today's journal file, among those of other days. */
async function todaysFile(app) {
  const folder = path.join(await app.vault(), 'journals');
  return fs.readdirSync(folder).sort().at(-1);
}
