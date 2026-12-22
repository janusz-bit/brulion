// SPDX-License-Identifier: MIT
//
// The writing assistant's window in the real desktop app, against an OpenAI-compatible server the
// test starts on the loopback (no account, no key):
//   1. every style button can be pressed with the mouse, in Polish and German, at 1200×800 and at
//      412×915: the press lands on the button (`pressGrabbedBy` is empty or the button — it used to
//      be the row's scrollbar), no button is cut off or lies over another, and on the phone each is
//      a finger's target;
//   2. the style, the target language and the user's own instruction all reach the model;
//   3. after an error the focus is on "Retry", and Enter tries again;
//   4. a typed instruction or a suggestion not yet used is not thrown away without a question,
//      Esc in the question goes back to the work, and a window with nothing in it closes at once.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, before, afterEach, test } from 'node:test';
import { sleep, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const PRESETS = [
  ['shorter', /Make it shorter/],
  ['clearer', /Make it clearer/],
  ['grammar', /Fix its spelling, grammar and punctuation/],
  ['formal', /more formal/],
  ['casual', /more casual/],
];
const BLOCK = 'Zażółć gęślą jaźń: źdźbło, łąka i żółw nad jeziorem';
const OWN = 'Użyj oficjalnego rejestru, zażółć';

/** A loopback server that answers like an OpenAI-compatible one and keeps what it was asked. */
let server;
let baseUrl;
const requests = [];
let failing = false;

function promptOf(body) {
  return (body.messages ?? [])
    .map((m) => (typeof m.content === 'string' ? m.content : JSON.stringify(m.content)))
    .join('\n');
}

before(async () => {
  server = http.createServer((req, res) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      if (req.method === 'POST' && req.url?.endsWith('/chat/completions')) {
        let body = {};
        try {
          body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        } catch {
          // an unreadable request is answered below as any other
        }
        requests.push({ body, prompt: promptOf(body) });
        if (failing) {
          res.writeHead(500, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ error: { message: 'simulated outage' } }));
          return;
        }
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(
          JSON.stringify({
            id: 'chatcmpl-e2e',
            object: 'chat.completion',
            model: body.model ?? 'writer-e2e',
            choices: [
              {
                index: 0,
                message: {
                  role: 'assistant',
                  // A continuation answers with a fragment that starts with a comma: it must
                  // stick to the text, with no blank before it.
                  content: /Continue the text below/.test(requests.at(-1)?.prompt ?? '')
                    ? ', który śpi.'
                    : 'Zażółć gęślą jaźń — wynik próby.',
                },
                finish_reason: 'stop',
              },
            ],
            usage: { prompt_tokens: 10, completion_tokens: 8, total_tokens: 18 },
          }),
        );
        return;
      }
      res.writeHead(404, { 'Content-Type': 'application/json' });
      res.end('{}');
    });
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  baseUrl = `http://127.0.0.1:${server.address().port}/v1`;
});

after(async () => {
  // A keep-alive connection would hold close() forever; a `before` that failed left no server.
  if (!server?.listening) return;
  server.closeAllConnections?.();
  await new Promise((resolve) => server.close(resolve));
});

async function setLanguage(app, language) {
  await app.control.call('set', { key: 'language', value: language });
  await sleep(250);
  await app.idle();
}

/** Types into a field the way a user does: a click, then the keys. */
async function fill(app, objectName, text) {
  await app.click({ objectName });
  await app.type(text);
}

async function configureAi(app) {
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ objectName: 'settings-nav-ai' }, 20_000);
  await app.click({ objectName: 'settings-nav-ai' });
  await app.waitFor({ objectName: 'settings-ai-provider-openai' }, 20_000);
  await app.click({ objectName: 'settings-ai-provider-openai' });
  await app.waitFor({ objectName: 'ai-base-url-input' }, 20_000);
  await fill(app, 'ai-base-url-input', baseUrl);
  await fill(app, 'ai-model-input', 'writer-e2e');
  await fill(app, 'ai-api-key-input', 'sk-e2e-not-a-real-key');
  await app.click({ objectName: 'ai-save-btn' });
  // Saved: the key is kept now, so the field offers to clear it (it did not before).
  await app.waitFor({ objectName: 'ai-clear-api-key-btn' }, 20_000);
  await app.idle();
}

async function openWritingDialog(app) {
  await app.control.call('open', { ref: 'Pomoc w pisaniu' });
  await app.waitFor({ text: BLOCK, exact: true }, 20_000);
  await app.click({ text: BLOCK, exact: true }, { button: 'right' });
  await app.waitFor({ objectName: 'block-menu-ai-writing' }, 15_000);
  await app.click({ objectName: 'block-menu-ai-writing' });
  await app.waitFor({ objectName: 'writing-dialog' }, 15_000);
  await app.waitFor({ objectName: 'writing-presets' }, 15_000);
}

/** Esc; with work in the window (`work`) the question is answered with its own button. */
async function closeWritingDialog(app, { work }) {
  await app.key('Escape');
  if (work) {
    await app.waitFor({ objectName: 'writing-discard-confirm' }, 15_000);
    await app.click({ objectName: 'writing-discard' });
  }
  await app.waitFor({ objectName: 'writing-dialog', gone: true }, 15_000);
}

async function itemOf(app, objectName) {
  const [item] = await app.find({ objectName });
  assert.ok(item, `${objectName} is on the screen`);
  return item;
}

async function waitForRequests(count, what) {
  await until(() => (requests.length >= count ? true : null), what, 20_000);
}

/** The suggestion is shown: "Replace" is enabled. */
async function waitForSuggestion(app) {
  await until(
    async () => {
      const [replace] = await app.find({ objectName: 'writing-replace' });
      return replace?.enabled ? true : null;
    },
    'the suggestion is shown',
    20_000,
  );
}

function boxesOverlap(a, b, tol = 1) {
  return (
    a.x < b.x + b.width - tol &&
    a.x + a.width > b.x + tol &&
    a.y < b.y + b.height - tol &&
    a.y + a.height > b.y + tol
  );
}

/** Every style button is whole, inside the row and clear of the others; a finger's size on the phone. */
async function assertPresetGeometry(app, label, phone) {
  const row = await itemOf(app, 'writing-presets');
  const boxes = [];
  for (const id of [...PRESETS.map(([name]) => name), 'translate']) {
    const chip = await itemOf(app, `writing-preset-${id}`);
    const g = chip.geometry;
    assert.ok(chip.onScreen, `${label}: ${id} is on the screen`);
    assert.ok(
      g.x >= row.geometry.x - 1 && g.x + g.width <= row.geometry.x + row.geometry.width + 1,
      `${label}: ${id} lies inside its row (${JSON.stringify(g)} in ${JSON.stringify(row.geometry)})`,
    );
    if (phone) {
      assert.ok(g.height >= 43.5, `${label}: ${id} is ${g.height}px high on the phone`);
      assert.ok(g.width >= 43.5, `${label}: ${id} is ${g.width}px wide on the phone`);
    }
    boxes.push([id, g]);
  }
  for (let i = 0; i < boxes.length; i += 1) {
    for (let j = i + 1; j < boxes.length; j += 1) {
      assert.equal(
        boxesOverlap(boxes[i][1], boxes[j][1]),
        false,
        `${label}: ${boxes[i][0]} and ${boxes[j][0]} do not lie over each other`,
      );
    }
  }
  const state = await app.state();
  assert.deepEqual(
    state.layoutHealth.findings.filter((f) => /writing/.test(JSON.stringify(f))),
    [],
    `${label}: no layout finding in the writing window`,
  );
}

/** A mouse click on a style button lands on the button or its label, not on what lies over it. */
async function pressPreset(app, id, label) {
  const name = `writing-preset-${id}`;
  const [chip] = await app.find({ objectName: name });
  const answer = await app.click({ objectName: name });
  const grabbed = answer.pressGrabbedBy ?? {};
  let ours = Object.keys(grabbed).length === 0 || grabbed.objectName === name;
  if (!ours && chip) {
    const { root } = await app.control.call('inspect', { handle: chip.handle, depth: 3 });
    const handles = [];
    const walk = (node) => {
      handles.push(node.handle);
      (node.children ?? []).forEach(walk);
    };
    walk(root);
    ours = handles.includes(grabbed.handle);
  }
  assert.ok(ours, `${label}: the press on ${id} went to ${JSON.stringify(grabbed)}`);
  return answer;
}

async function exerciseDialog(app, language, size) {
  const label = `${language} ${size}`;
  const phone = size.startsWith('412');
  await setLanguage(app, language);
  await openWritingDialog(app);
  await assertPresetGeometry(app, label, phone);

  // Each style runs the model with its own sentence.
  for (const [id, sentence] of PRESETS) {
    const before = requests.length;
    await pressPreset(app, id, label);
    await waitForRequests(before + 1, `${label}: ${id} asks the model`);
    assert.match(requests.at(-1).prompt, sentence, `${label}: the request for ${id}`);
    await waitForSuggestion(app);
  }

  // "Translate" only chooses; with the language and the user's words it is what the model gets.
  await pressPreset(app, 'translate', label);
  await app.waitFor({ objectName: 'writing-translate-lang' }, 15_000);
  const lang = await itemOf(app, 'writing-translate-lang');
  await app.control.call('setProperty', { handle: lang.handle, name: 'value', value: 'German' });
  await fill(app, 'writing-instruction', OWN);
  const before = requests.length;
  await app.click({ objectName: 'writing-generate' });
  await waitForRequests(before + 1, `${label}: Generate asks the model`);
  const prompt = requests.at(-1).prompt;
  assert.match(prompt, /Translate it into German\./, `${label}: the language reaches the model`);
  assert.ok(prompt.includes(OWN), `${label}: the user's instruction reaches the model: ${prompt}`);
  assert.ok(
    prompt.indexOf(OWN) < prompt.indexOf('<text>'),
    `${label}: the instruction stays apart from the note's text`,
  );
  assert.ok(prompt.includes(BLOCK), `${label}: the note's text is sent in its tags`);
  await waitForSuggestion(app);
  if (process.env.BRULION_E2E_SHOTS) {
    await app.screenshot(
      path.join(process.env.BRULION_E2E_SHOTS, `writing-help-${language}-${size}.png`),
    );
  }
  await closeWritingDialog(app, { work: true });
}

test('the writing assistant is set up against a loopback server', async () => {
  const app = await session.app();
  await app.writeNote('Pomoc w pisaniu.md', `- ${BLOCK}\n`);
  await configureAi(app);
  assert.equal(requests.length, 0);
});

for (const size of ['1200x800', '412x915']) {
  test(`every style can be pressed, and style, language and instruction reach the model, at ${size} in pl and de`, async () => {
    const app = await session.restart(['--size', size]);
    await app.idle();
    for (const language of ['pl', 'de']) {
      await exerciseDialog(app, language, size);
    }
  });
}

test('after an error the focus is on Retry and Enter tries again', async () => {
  const app = await session.restart(['--size', '1200x800']);
  await setLanguage(app, 'pl');
  await openWritingDialog(app);
  failing = true;
  try {
    const before = requests.length;
    await pressPreset(app, 'shorter', 'error');
    await waitForRequests(before + 1, 'the request that fails');
    await app.waitFor({ objectName: 'writing-error' }, 15_000);
    await until(
      async () => ((await app.state()).focusedItem?.objectName === 'writing-retry' ? true : null),
      'the focus is on Retry after the error',
      15_000,
    );
    const [retry] = await app.find({ objectName: 'writing-retry' });
    assert.equal(retry.enabled, true);

    failing = false;
    await app.key('Enter');
    await waitForRequests(before + 2, 'Enter on Retry asks again');
    await app.waitFor({ objectName: 'writing-error', gone: true }, 15_000);
    await waitForSuggestion(app);
  } finally {
    failing = false;
  }
  await closeWritingDialog(app, { work: true });
});

test('work in the window is not thrown away without a question', async () => {
  const app = await session.restart(['--size', '1200x800']);
  await setLanguage(app, 'pl');

  // Nothing typed, nothing generated: Esc closes at once.
  await openWritingDialog(app);
  await app.key('Escape');
  await app.waitFor({ objectName: 'writing-dialog', gone: true }, 15_000);

  // A typed instruction: Esc asks, Esc in the question goes back, the button throws it away.
  await openWritingDialog(app);
  await fill(app, 'writing-instruction', OWN);
  await app.key('Escape');
  await app.waitFor({ objectName: 'writing-discard-confirm' }, 15_000);
  assert.equal(await app.exists({ objectName: 'writing-dialog' }), true);
  // Pressing the close button again does not get past the question.
  await app.click({ objectName: 'writing-close' });
  await app.click({ objectName: 'writing-close' });
  assert.equal(await app.exists({ objectName: 'writing-discard-confirm' }), true);
  assert.equal(await app.exists({ objectName: 'writing-dialog' }), true);
  await app.key('Escape');
  await app.waitFor({ objectName: 'writing-discard-confirm', gone: true }, 15_000);
  assert.equal(await app.exists({ objectName: 'writing-dialog' }), true);
  const [field] = await app.find({ objectName: 'writing-instruction' });
  assert.equal(field.text, OWN, 'the typed instruction is kept');
  await app.key('Escape');
  await app.waitFor({ objectName: 'writing-discard-confirm' }, 15_000);
  await app.click({ objectName: 'writing-discard' });
  await app.waitFor({ objectName: 'writing-dialog', gone: true }, 15_000);

  // A suggestion not yet used: the close button asks too, and "Keep editing" keeps it.
  await openWritingDialog(app);
  const before = requests.length;
  await pressPreset(app, 'shorter', 'question');
  await waitForRequests(before + 1, 'the suggestion is asked for');
  await waitForSuggestion(app);
  await app.click({ objectName: 'writing-close' });
  await app.waitFor({ objectName: 'writing-discard-confirm' }, 15_000);
  await app.click({ objectName: 'writing-keep-editing' });
  await app.waitFor({ objectName: 'writing-discard-confirm', gone: true }, 15_000);
  const [replace] = await app.find({ objectName: 'writing-replace' });
  assert.equal(replace.enabled, true, 'the suggestion is still there');

  // Used ("Replace"), it is no work to lose: the window closes at once and the note has it.
  await app.click({ objectName: 'writing-replace' });
  await app.waitFor({ objectName: 'writing-dialog', gone: true }, 15_000);
  await app.waitFor({ text: 'Zażółć gęślą jaźń — wynik próby.', exact: true }, 15_000);
});

test('a continuation is joined by the rules of the note: "Replace" writes the text and the fragment with no blank before a comma', async () => {
  await (await session.app()).writeNote('Pomoc w pisaniu.md', `- ${BLOCK}\n`);
  const app = await session.restart(['--size', '1200x800']);
  await app.idle();
  await setLanguage(app, 'pl');
  await openWritingDialog(app);
  await app.click({ objectName: 'writing-action-continue' });
  const before = requests.length;
  await app.click({ objectName: 'writing-generate' });
  await waitForRequests(before + 1, 'Continue asks the model');
  assert.match(requests.at(-1).prompt, /Continue the text below/);
  await waitForSuggestion(app);
  await app.click({ objectName: 'writing-replace' });
  await app.waitFor({ objectName: 'writing-dialog', gone: true }, 15_000);
  // The block holds the text, a comma and the fragment — not "jeziorem , który".
  await app.waitFor({ text: `${BLOCK}, który śpi.`, exact: true }, 15_000);
  const vault = await app.vault();
  const note = path.join(vault, 'Pomoc w pisaniu.md');
  await until(
    () => (fs.readFileSync(note, 'utf8').includes(`${BLOCK}, który śpi.`) ? true : null),
    'the note on the disk holds the joined text',
    15_000,
  );
});

/** The window is shorter than the dialog: its footer stays on screen and its body scrolls. */
for (const size of ['844x390', '412x500']) {
  test(`on a short window (${size}) the footer and the question stay on screen and the body scrolls`, async () => {
    // The test before used "Replace": the note holds the model's text now. Written back while
    // that app still runs, so the next one starts with it.
    await (await session.app()).writeNote('Pomoc w pisaniu.md', `- ${BLOCK}\n`);
    const app = await session.restart(['--size', size]);
    await app.idle();
    await setLanguage(app, 'de');
    // The window as the app reports it (a window manager may not give exactly what was asked).
    const { window: win } = await app.state();
    const height = win.height;
    assert.ok(height > 0, `${size}: the window is ${win.width}×${win.height}`);
    await openWritingDialog(app);
    await fill(app, 'writing-instruction', OWN);
    const before = requests.length;
    await app.click({ objectName: 'writing-generate' });
    await waitForRequests(before + 1, `${size}: Generate asks the model`);
    await waitForSuggestion(app);

    const onScreen = async (objectName) => {
      const item = await itemOf(app, objectName);
      assert.ok(item.onScreen, `${size}: ${objectName} is on the screen`);
      assert.ok(
        item.geometry.y >= 0 && item.geometry.y + item.geometry.height <= height + 1,
        `${size}: ${objectName} lies inside the window (${JSON.stringify(item.geometry)})`,
      );
      assert.notEqual(item.obscured, true, `${size}: ${objectName} is not covered`);
    };
    for (const name of ['writing-replace', 'writing-insert-below', 'writing-cancel', 'writing-close']) {
      await onScreen(name);
    }

    // The body takes what is left and scrolls: it can be moved, and the footer does not move.
    const body = await itemOf(app, 'writing-body');
    const footerBefore = (await itemOf(app, 'writing-replace')).geometry.y;
    const moved = await app.control.call('setProperty', {
      handle: body.handle,
      name: 'scrollTop',
      value: 100000,
    });
    assert.ok(Number(moved.after) > 0, `${size}: the body scrolls (scrollTop ${moved.before} → ${moved.after})`);
    assert.equal((await itemOf(app, 'writing-replace')).geometry.y, footerBefore, `${size}: the footer stays`);
    await app.control.call('setProperty', { handle: body.handle, name: 'scrollTop', value: 0 });

    // The question lies in the footer: on screen too.
    await app.key('Escape');
    await app.waitFor({ objectName: 'writing-discard-confirm' }, 15_000);
    await onScreen('writing-discard');
    await onScreen('writing-keep-editing');
    if (process.env.BRULION_E2E_SHOTS) {
      await app.screenshot(path.join(process.env.BRULION_E2E_SHOTS, `writing-help-short-${size}.png`));
    }
    await app.click({ objectName: 'writing-discard' });
    await app.waitFor({ objectName: 'writing-dialog', gone: true }, 15_000);
  });
}
