// A thread here whose agent runs on a paired computer (docs/CODE.md "On another computer"), in the
// real app against the real `brulion-cli acp serve` and no app there: a message reaches the agent
// once, or it comes back into its own field with the reason; the thread never waits for ever.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';
import { PairedComputer } from './lib/paired-computer.mjs';

const cli = process.env.BRULION_CLI ?? '';
const skip = !cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)';

const session = useApp({ after, afterEach }, { setup: true });

let computer;
after(() => computer?.stop());

async function clear(app, objectName) {
  await until(async () => {
    const [item] = await app.find({ objectName });
    return item?.visible && item.enabled && !item.obscured;
  }, `${objectName} is ready`);
}

/** What stands in the composer, its lines on one ('' where it shows only what it is for). */
async function composerText(app) {
  const text = (await app.find({ objectName: 'chat-composer-input' }))[0]?.text;
  return text === 'Napisz, co agent ma zrobić…' ? '' : text;
}

async function write(app, text) {
  await clear(app, 'chat-composer-input');
  await app.click({ objectName: 'chat-composer-input' });
  await app.type(text);
  await app.key('Return');
}

async function saved(app) {
  const folder = path.join(await app.vault(), '.brulion', 'chats');
  const threads = fs.existsSync(folder)
    ? fs.readdirSync(folder).map((file) => JSON.parse(fs.readFileSync(path.join(folder, file), 'utf8')))
    : [];
  return threads.map(({ title, messages }) => ({
    title,
    messages: messages.map((message) => [message.role, message.text]),
  }));
}

async function chooseAgent(app, name) {
  await clear(app, 'agents-model-picker-btn');
  await app.click({ objectName: 'agents-model-picker-btn' });
  await until(async () => {
    const [option] = await app.find({ objectName: 'agents-model-option', text: name });
    return option && !option.obscured;
  }, `${name} is offered`);
  await app.click({ objectName: 'agents-model-option', text: name });
}

test('a message to an agent of a paired computer without the app is answered, each once', { skip }, async () => {
  computer = await PairedComputer.start(cli, {
    agents: [
      { id: 'probny', name: 'Próbny' },
      { id: 'brak', name: 'Nieobecny', command: path.join(os.tmpdir(), 'nie-ma-takiego-agenta') },
    ],
  });
  const app = await session.app();
  await computer.pairWith(app);
  await app.click({ objectName: 'agents-new-note-thread-btn' });
  await chooseAgent(app, 'Próbny');
  await write(app, 'Zażółć gęślą jaźń');
  await app.waitFor({ text: 'Odpowiedź: Zażółć gęślą jaźń' }, 30_000);
  assert.equal(await composerText(app), '');

  // The computer took the message, its answer got lost on the way.
  computer.loseSendAnswers = 2;
  await write(app, 'raz, a dobrze');
  await app.waitFor({ text: 'Odpowiedź: raz, a dobrze' }, 30_000);
  await until(() => computer.loseSendAnswers === 0, 'two answers were lost');
  assert.deepEqual(computer.prompts(), ['Zażółć gęślą jaźń', 'raz, a dobrze']);
});

test('a message that does not reach the computer comes back into its field with the reason', { skip }, async () => {
  const app = await session.app();
  await computer.goAway();
  await write(app, 'napisane w tunelu — żółć');
  await until(async () => (await composerText(app)) === '', 'the message has left the field');
  // A quit now would lose it: it is in no file yet.
  await app.control.call('quit');
  await app.waitFor({ objectName: 'unsaved-source' }, 20_000);
  const asked = await app.find({ objectName: 'unsaved-draft' });
  assert.deepEqual(asked.map(({ text }) => text), [
    'Twoja wiadomość w wątku „Nowy wątek” nie jest wysłana.',
  ]);
  await until(
    async () => (await app.state()).focusedItem?.objectName === 'unsaved-source-keep',
    'the safe answer has the focus',
  );
  await app.key('Return');
  await app.waitFor({ objectName: 'unsaved-source', gone: true });
  await until(
    async () => (await composerText(app)) === 'napisane w tunelu — żółć',
    'the message is back in its field',
    90_000,
  );
  await app.waitFor({ text: 'Nie udało się połączyć z „Laptop Żanety”' }, 5_000);
  const [thread] = await saved(app);
  assert.deepEqual(thread.messages.at(-1), ['assistant', 'Odpowiedź: raz, a dobrze']);

  // The network is back: sent again it arrives, once.
  await computer.listen();
  await app.click({ objectName: 'chat-composer-input' });
  await app.key('Return');
  await app.waitFor({ text: 'Odpowiedź: napisane w tunelu — żółć' }, 30_000);
  assert.deepEqual(computer.prompts().slice(2), ['napisane w tunelu — żółć']);
});

test('a computer that was started again goes on; one that dies gives back what waited', { skip }, async () => {
  const app = await session.app();
  await computer.restart();
  await write(app, 'po ponownym starcie');
  await app.waitFor({ text: 'Odpowiedź: po ponownym starcie' }, 30_000);

  await write(app, 'czekaj na mnie');
  await until(() => computer.prompts().at(-1) === 'czekaj na mnie', 'the agent has begun');
  for (const text of ['w kolejce — pierwsza', 'w kolejce — druga']) {
    await write(app, text);
    await until(async () => (await composerText(app)) === '', `“${text}” has left the field`);
  }
  await app.waitFor({ objectName: 'agents-queue-bar' });
  await computer.restart();
  await until(
    async () => (await composerText(app)) === 'w kolejce — pierwsza w kolejce — druga',
    'both are back in their field, in their order',
    30_000,
  );
  assert.equal(computer.prompts().filter((text) => text.startsWith('w kolejce')).length, 0);
  await app.click({ objectName: 'chat-composer-input' });
  await app.key('Ctrl+A');
  await app.key('Backspace');
});

test('an agent that is not installed there, and a pairing taken back, are said in words', { skip }, async () => {
  const app = await session.app();
  await app.click({ objectName: 'agents-new-note-thread-btn' });
  await chooseAgent(app, 'Nieobecny');
  await write(app, 'jesteś tam?');
  await app.waitFor({ text: 'Agent na „Laptop Żanety” zakończył działanie' }, 30_000);
  await until(async () => (await composerText(app)) === 'jesteś tam?', 'the message is back');

  // (Chosen first: within seconds the app hears that this computer takes it no more, and offers its
  // agents no longer.)
  await chooseAgent(app, 'Próbny');
  computer.acp('revoke', '--all');
  const before = computer.prompts().length;
  await app.click({ objectName: 'chat-composer-input' });
  await app.key('Return');
  await app.waitFor({ text: '„Laptop Żanety” nie przyjmuje już tego urządzenia' }, 30_000);
  await until(async () => (await composerText(app)) === 'jesteś tam?', 'the message is back again');
  assert.equal(computer.prompts().length, before);
});
