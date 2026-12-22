// SPDX-License-Identifier: MIT
//
// The notebook's own Luau extensions in the real desktop app (docs/EXTENSIONS.md "Extensions in
// the notebook", "Commands", "AI", "Live code"):
//   1. "Run this version" approves and switches on the version that was shown, and nothing when
//      the file changed meanwhile;
//   2. its commands and labelled views are in the command palette, with its name, and run from
//      there; Restricted mode and a change since the approval leave them out;
//   3. `brulion.ai` answers through the provider of Settings → AI — here an OpenAI-compatible
//      server the test starts on the loopback, with no account — and the app goes on meanwhile;
//   4. the open Extensions page follows `app load` and `app unload`, and a loaded extension's row
//      takes it out;
//   5. every command the page offers of a built-in extension is one its plugin has.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, afterEach, before, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const PAGE = 'Rozszerzenia/Żółw.md';
const ID = `page:${PAGE}`;
const KEY = 'klucz-tylko-do-testu';
const ANSWER = 'Zażółć gęślą jaźń';

function code(greeting) {
  return `---
tags: [extension]
permissions: [write, ai]
---

Pozdrawia i pyta model.

\`\`\`luau
brulion.command("pozdrow", function(ctx)
    brulion.write("Powitanie", "${greeting} z: " .. ctx.page .. "\\n")
    return { message = "${greeting}", tone = "success" }
end, { label = "Pozdrów\\nżółwia" })

brulion.command("zapytaj", function()
    local answer = brulion.ai("Powiedz coś po polsku")
    brulion.write("Odpowiedź modelu", answer .. "\\n")
    return "Model: " .. answer
end, { label = "Zapytaj model" })

brulion.command("ukryte", function() end, { palette = false })

brulion.view("panel", function()
    return { brulion.ui.heading("Panel żółwia działa") }
end, {}, { label = "Panel żółwia" })
\`\`\`
`;
}

/** The loopback server, what it was asked, and the answers it holds back. */
let server;
let baseUrl;
const requests = [];
let holding = null;

before(async () => {
  server = http.createServer((req, res) => {
    const chunks = [];
    req.on('data', (chunk) => chunks.push(chunk));
    req.on('end', () => {
      requests.push({
        key: req.headers.authorization,
        body: JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}'),
      });
      const answer = () => {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(
          JSON.stringify({
            id: 'e2e',
            object: 'chat.completion',
            model: 'model-e2e',
            choices: [
              { index: 0, message: { role: 'assistant', content: ANSWER }, finish_reason: 'stop' },
            ],
            usage: { prompt_tokens: 3, completion_tokens: 5, total_tokens: 8 },
          }),
        );
      };
      if (holding) holding.push(answer);
      else answer();
    });
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  baseUrl = `http://127.0.0.1:${server.address().port}/v1`;
});

after(async () => {
  if (!server?.listening) return;
  server.closeAllConnections?.();
  await new Promise((resolve) => server.close(resolve));
});

async function extensionsPage(app) {
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'extensions-view' }, 30_000);
}

/** The row's switch: `checked`, or null without one. */
async function switchOf(app, name) {
  const items = await app.find({ type: 'switch', text: name });
  return items[0]?.checked ?? null;
}

/** Of the palette's options, those it says come from the extension `name`. */
function from(options, name) {
  return options.filter((text) => text.includes(`Rozszerzenie: ${name}`));
}

/** What the palette shows for `query`, its options' texts; it stays open. */
async function paletteFor(app, query) {
  await app.key('Ctrl+K');
  await until(
    async () => (await app.state()).openPopups.some((popup) => popup.type === 'dialog'),
    'the palette opens',
  );
  await app.type(query);
  await app.idle();
  return (await app.find({ type: 'option' })).map((item) => item.text);
}

async function closePalette(app) {
  await app.key('Escape');
  await until(async () => (await app.state()).openPopups.length === 0, 'the palette closes');
}

async function toastWith(app, text) {
  return until(
    async () => (await app.state()).lastToasts?.find((toast) => toast.text?.includes(text)) ?? null,
    `a message with "${text}"`,
    30_000,
  );
}

async function writeExtension(app, greeting) {
  const file = path.join(await app.vault(), ...PAGE.split('/'));
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, code(greeting));
  return file;
}

async function review(app) {
  await app.waitFor({ objectName: `ext-approve-btn-${ID}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${ID}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
}

test('"Run this version" runs the version shown, and none that came after it', async () => {
  const app = await session.app();
  await writeExtension(app, 'Dzień dobry');
  await extensionsPage(app);
  await review(app);

  // Another program changes the file while it is being read.
  await writeExtension(app, 'Podmienione');
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval-stale' }, 20_000);
  const { extensions } = await app.control.call('extensions');
  const listed = extensions.find((ext) => ext.id === ID);
  assert.equal(listed.enabled, false);
  assert.equal(listed.trusted, false);

  await app.click({ objectName: 'ext-approval-refresh' });
  await app.waitFor({ text: 'Podmienione' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);
  await until(
    async () => ((await switchOf(app, 'Żółw')) === true ? true : null),
    "the row's switch is on",
    20_000,
  );
  await app.assertNoJsErrors();
});

test('its commands and views are in the palette, with its name, and run from there', async () => {
  const app = await session.app();
  // A new profile starts in Restricted mode: nothing of the notebook's, and the page says so.
  await extensionsPage(app);
  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  assert.deepEqual(from(await paletteFor(app, 'żółw'), 'Żółw'), []);
  await closePalette(app);
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 10_000);

  await app.writeNote('Staw.md', '- woda\n');
  await app.control.call('open', { ref: 'Staw' });
  await app.waitFor({ route: 'page' }, 15_000);
  const offered = await paletteFor(app, 'żółw');
  const mine = from(offered, 'Żółw');
  assert.equal(mine.length, 3, JSON.stringify(offered));
  assert.ok(
    mine.some((text) => text.includes('Pozdrów żółwia')),
    `a label is one line: ${JSON.stringify(mine)}`,
  );
  assert.ok(mine.some((text) => text.includes('Panel żółwia')));
  assert.ok(!offered.some((text) => text.includes('ukryte')));

  await app.click({ text: 'Pozdrów żółwia', type: 'option' });
  await toastWith(app, 'Podmienione');
  await until(
    async () => ((await app.read('Powitanie.md')) === 'Podmienione z: Staw\n' ? true : null),
    'the command wrote its note',
  );

  await paletteFor(app, 'panel żółwia');
  await app.key('Return');
  await app.waitFor({ objectName: 'extension-host-view' }, 20_000);
  await app.waitFor({ text: 'Panel żółwia działa' }, 20_000);

  // The remote control has them too, by the ids the documentation gives them.
  const { commands } = await app.control.call('commands');
  const ids = commands.map((command) => command.id);
  assert.ok(ids.includes(`ext.${ID}.pozdrow`), JSON.stringify(ids.slice(-12)));
  assert.ok(ids.includes(`extview.${ID}.panel`));
  assert.ok(!ids.includes(`ext.${ID}.ukryte`));
  fs.rmSync(path.join(await app.vault(), 'Powitanie.md'));
  await app.control.call('command', { id: `ext.${ID}.pozdrow` });
  await until(
    async () => ((await app.read('Powitanie.md')).startsWith('Podmienione') ? true : null),
    'the command run by the remote control wrote its note',
  );
  await app.assertNoJsErrors();
});

test('brulion.ai answers through the provider of Settings, and the app goes on meanwhile', async () => {
  const app = await session.app();
  // Without a provider: a clean error, and nothing is sent.
  await paletteFor(app, 'zapytaj model');
  await app.key('Return');
  await toastWith(app, 'no AI provider is set up');
  assert.equal(requests.length, 0);

  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ objectName: 'settings-nav-ai' }, 20_000);
  await app.click({ objectName: 'settings-nav-ai' });
  await app.waitFor({ objectName: 'settings-ai-provider-openai' }, 20_000);
  await app.click({ objectName: 'settings-ai-provider-openai' });
  await app.waitFor({ objectName: 'ai-base-url-input' }, 20_000);
  for (const [field, value] of [
    ['ai-base-url-input', baseUrl],
    ['ai-model-input', 'model-e2e'],
    ['ai-api-key-input', KEY],
  ]) {
    await app.click({ objectName: field });
    await app.type(value);
  }
  await app.click({ objectName: 'ai-save-btn' });
  await app.waitFor({ objectName: 'ai-clear-api-key-btn' }, 20_000);

  holding = [];
  await paletteFor(app, 'zapytaj model');
  await app.key('Return');
  await until(() => (requests.length === 1 ? true : null), 'the model is asked', 20_000);
  await toastWith(app, 'wciąż pracuje');
  // The model is still writing: another command of the VM runs, and the window goes on.
  await app.control.call('command', { id: `extview.${ID}.panel` });
  await app.waitFor({ text: 'Panel żółwia działa' }, 20_000);
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ route: 'tasks' }, 15_000);
  assert.equal(await app.read('Odpowiedź modelu.md'), '');

  for (const answer of holding) answer();
  holding = null;
  await toastWith(app, `Model: ${ANSWER}`);
  await until(
    async () => ((await app.read('Odpowiedź modelu.md')) === `${ANSWER}\n` ? true : null),
    'the answer is in the note',
  );
  assert.equal(requests[0].key, `Bearer ${KEY}`);
  assert.equal(requests[0].body.model, 'model-e2e');
  assert.match(JSON.stringify(requests[0].body.messages), /Powiedz coś po polsku/);
  assert.ok(!app.log().includes(KEY), 'the key is not in the output');
  await app.assertNoJsErrors();
});

test('after a restart they are there without a visit to the Extensions page', async () => {
  const app = await session.restart();
  await until(
    async () => {
      const { commands } = await app.control.call('commands');
      return commands.some((command) => command.id === `ext.${ID}.pozdrow`) ? true : null;
    },
    "the VM runs the page's code",
    30_000,
  );
  const offered = await paletteFor(app, 'pozdrów żółwia');
  assert.equal(from(offered, 'Żółw').length, 1, JSON.stringify(offered));
  await app.click({ text: 'Pozdrów żółwia', type: 'option' });
  await toastWith(app, 'Podmienione');
  await app.assertNoJsErrors();
});

test('a page changed since its approval offers nothing until it is approved again', async () => {
  const app = await session.app();
  await writeExtension(app, 'Po zmianie');
  await until(
    async () => {
      const { extensions } = await app.control.call('extensions');
      return extensions.find((ext) => ext.id === ID)?.trusted === false ? true : null;
    },
    'the approval is out of date',
    20_000,
  );
  const offered = await paletteFor(app, 'żółw');
  assert.deepEqual(from(offered, 'Żółw'), []);
  await closePalette(app);
  const refused = await app.control
    .call('command', { id: `ext.${ID}.pozdrow` })
    .then(() => null, (err) => err);
  assert.match(String(refused?.message ?? ''), /No extension offers/);
  await app.assertNoJsErrors();
});

test('the open Extensions page follows app load and app unload', async () => {
  const app = await session.app();
  await extensionsPage(app);
  assert.equal(await app.exists({ text: 'Licznik na żywo', exact: true }), false);

  const load = {
    id: 'licznik-live',
    title: 'Licznik na żywo',
    source: 'brulion.command("policz", function() return "Policzone: 7" end, { label = "Policz na żywo" })',
  };
  await app.control.call('load', load);
  await app.waitFor({ text: 'Licznik na żywo', exact: true }, 20_000);
  assert.equal(await switchOf(app, 'Licznik na żywo'), null, 'no switch that cannot work');
  await app.waitFor({ objectName: 'ext-live-remove-licznik-live' }, 10_000);

  // Its command is on offer, and runs.
  const offered = await paletteFor(app, 'policz na żywo');
  assert.equal(from(offered, 'Licznik na żywo').length, 1, JSON.stringify(offered));
  await app.click({ text: 'Policz na żywo', type: 'option' });
  await toastWith(app, 'Policzone: 7');

  await app.control.call('unload', { id: 'licznik-live' });
  await app.waitFor({ text: 'Licznik na żywo', exact: true, gone: true }, 20_000);

  // Loaded again, and taken out by its row.
  await app.control.call('load', load);
  await app.waitFor({ objectName: 'ext-live-remove-licznik-live' }, 20_000);
  await app.click({ objectName: 'ext-live-remove-licznik-live' });
  await app.waitFor({ objectName: 'ext-live-remove-licznik-live', gone: true }, 20_000);
  assert.deepEqual((await app.control.call('extensions')).live, []);
  await app.assertNoJsErrors();
});

test('a built-in card offers commands its plugin has', async () => {
  const app = await session.app();
  await extensionsPage(app);
  const { extensions } = await app.control.call('extensions');
  const commands = extensions
    .filter((ext) => ext.builtIn)
    .flatMap((ext) => ext.commands.map((command) => command.title));
  assert.ok(commands.length >= 5, JSON.stringify(commands));
  // (`lastToasts` holds the newest ten: the time of the last one tells a new one.)
  const lastToast = async () => (await app.state()).lastToasts?.at(-1);
  const said = [];
  for (const title of commands) {
    const before = (await lastToast())?.at;
    await app.click({ text: title, exact: true });
    // It answers with a message or asks a question; "no command …" would be a message too.
    await until(
      async () => {
        if (await app.exists({ objectName: 'ext-question' })) return true;
        const toast = await lastToast();
        if (!toast || toast.at === before) return null;
        said.push(toast.text);
        return true;
      },
      `"${title}" does something`,
      20_000,
    );
    if (await app.exists({ objectName: 'ext-question' })) {
      await app.key('Escape');
      await app.waitFor({ objectName: 'ext-question', gone: true }, 10_000);
    }
  }
  assert.ok(!said.some((text) => /no command|not found/i.test(text ?? '')), JSON.stringify(said));
  await app.assertNoJsErrors();
});
