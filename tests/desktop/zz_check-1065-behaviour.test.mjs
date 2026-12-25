// Scratch of the checker: an agent that needs a few seconds to start, and what the real app shows meanwhile.
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { App, appAfterEach, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';
const AGENT = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../../scripts/ux-bench/fake-agent.mjs');
let profile;
let app;
afterEach(appAfterEach(() => app));
after(async () => {
  try {
    await app?.stop();
  } finally {
    profile?.remove();
  }
});

const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const text = async (objectName) => (await app.find({ objectName }))[0]?.text ?? null;

async function openAgents() {
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
}

async function openThread(title) {
  const within = await app.handleOf('agents-unified-sidebar');
  const row = await until(async () => (await app.find({ text: title, exact: true, within }))[0], `the thread ${title}`);
  await app.control.call('click', { handle: row.handle });
  await app.waitFor({ objectName: 'chat-composer-input' });
}

test('a thread opened while another one’s agent starts', async () => {
  profile = new Profile({ env: { UXB_AGENT_DELAY_MS: '20' } });
  const log = path.join(profile.base, 'agent.log');
  const slow = path.join(profile.base, 'slow');
  const wrapper = path.join(profile.base, 'agent.sh');
  fs.writeFileSync(
    wrapper,
    `#!/bin/sh\n[ -e "${slow}" ] && sleep 4\nUXB_AGENT_LOG="${log}" exec "${process.execPath}" "${AGENT}"\n`,
    { mode: 0o755 },
  );
  const config = path.join(profile.home, '.config', IDENTIFIER);
  fs.mkdirSync(config, { recursive: true });
  fs.writeFileSync(
    path.join(config, 'shell-state.json'),
    JSON.stringify({ acpAgents: [{ id: 'bench', name: 'Bench Agent', command: `"${wrapper}"`, args: [] }] }),
  );
  app = await App.start(profile);
  await app.finishSetup();
  for (const name of ['Ogród', 'Dom']) {
    await app.control.call('chatStart', { text: name, partner: 'acp:bench' }, 30_000);
    const { path: at } = await until(async () => {
      const { conversations } = await app.control.call('chats', {});
      return conversations.find((c) => c.name.endsWith(name));
    }, `the conversation ${name}`);
    await app.control.call('chatWait', { path: at }, 30_000);
  }
  // The next day: the agents are not running, and need their time to start.
  await app.stop();
  fs.writeFileSync(slow, '');
  fs.rmSync(log, { force: true });
  app = await App.start(profile);
  await openAgents();
  await openThread('Ogród');
  await app.click({ objectName: 'chat-composer-input' });
  await app.type('Zażółć gęślą jaźń: przejrzyj ogród');
  await app.click({ objectName: 'chat-send' });
  const t0 = Date.now();
  await openThread('Dom');
  await app.click({ objectName: 'chat-composer-input' });
  await app.type('Nie ruszaj notatek z ogro');
  const seen = [];
  const look = async () => {
    const field = await text('chat-composer-input');
    const messages = (await app.find({ text: 'przejrzyj ogród' })).length;
    const now = JSON.stringify({ field, gardenMessageOnScreen: messages > 0 });
    if (seen.at(-1)?.[1] !== now) seen.push([Date.now() - t0, now]);
  };
  while (Date.now() - t0 < 9000) {
    await look();
    await pause(100);
  }
  console.log('TIMELINE', JSON.stringify(seen, null, 1));
  await app.type('du');
  await look();
  console.log('AFTER du', JSON.stringify(seen.at(-1)));
  await app.click({ objectName: 'chat-send' });
  await pause(7000);
  const prompts = fs.existsSync(log)
    ? fs.readFileSync(log, 'utf8').split('\n').filter((l) => l.includes('session/prompt')).map((l) => {
        const at = l.indexOf('{');
        try {
          const m = JSON.parse(l.slice(at));
          return [m.params.sessionId, m.params.prompt.map((p) => p.text).join('').slice(-60)];
        } catch {
          return l.slice(-200);
        }
      })
    : 'no log';
  console.log('PROMPTS', JSON.stringify(prompts));
  const { conversations } = await app.control.call('chats', {});
  console.log('CONVERSATIONS', JSON.stringify(conversations).slice(0, 1500));
  await app.screenshot('/tmp/claude-0/s/869174020435/scratchpad/rv-check-1065-behaviour/after.png');
});
