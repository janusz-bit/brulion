#!/usr/bin/env node
// t3code.mjs — the T3 Code half of the UX benchmark (docs/UX-BENCHMARK.md): the agent scenarios (and
// the first run, the palette, the settings, the theme and the phone) of lib/scenarios.mjs on the
// installed T3 Code's web client, its server in a private base folder and home, its one agent the
// benchmark's scripted ACP agent on a fresh copy of the sample repository, a headless Chrome with a
// fresh profile, real input over the DevTools protocol. Run by run-round.sh:
//
//   node scripts/ux-bench/t3code.mjs --work <work> --out <round>/runs --variant desktop-dark \
//     --t3 <t3code>/bin/t3 --chromium <chrome-headless-shell> --node <node> --tool-path <PATH> [--only …]
//
// Writes <out>/t3code/<variant>/<scenario>/.
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { T3CodeApp } from './lib/t3code-app.mjs';
import { Recorder } from './lib/record.mjs';
import { PROMPT, PROMPT2, SCENARIOS } from './lib/scenarios.mjs';
import { sleep } from './lib/cdp.mjs';

const here = new URL('.', import.meta.url).pathname;

function parseArgs(argv) {
  const a = { variant: 'desktop-dark', only: null };
  for (let i = 0; i < argv.length; ++i) {
    const k = argv[i].replace(/^--/, '');
    if (k === 'only') a.only = argv[++i].split(',').filter(Boolean);
    else a[k.replace(/-(\w)/g, (_, c) => c.toUpperCase())] = argv[++i];
  }
  for (const k of ['work', 'out', 't3', 'chromium', 'node', 'toolPath']) if (!a[k]) throw new Error(`--${k} is required`);
  return a;
}

const args = parseArgs(process.argv.slice(2));
const [form, theme] = args.variant.split('-');
const phone = form === 'phone';
const work = resolve(args.work);
const [W, H] = phone ? [412, 915] : [1440, 900];

async function withApp(sc, { settings = true, project = true, serve = false } = {}, body) {
  const base = join(work, 'homes', `t3code-${args.variant}-${sc.id}`);
  rmSync(base, { recursive: true, force: true });
  mkdirSync(base, { recursive: true });
  const repo = join(base, 'pantry');
  cpSync(join(work, 'repo-pristine', 'pantry'), repo, { recursive: true });
  const app = new T3CodeApp({ t3: args.t3, chromium: args.chromium, base: join(base, 'state'), node: args.node,
    agent: join(here, 'fake-agent.mjs'), toolPath: args.toolPath, shell: join(work, 'bench-shell'),
    cwd: project ? repo : base, width: W, height: H, touch: phone, theme,
    agentDelayMs: process.env.UXB_AGENT_DELAY_MS ?? '220' });
  const rec = new Recorder({ out: args.out, app: 't3code', variant: args.variant, scenario: sc.id, title: sc.title });
  let status = 'ok', error = null;
  try {
    const s = await app.startServer({ settings, bootstrapProject: project, serve });
    rec.timing('serverMs', s.serverMs);
    await app.startBrowser();
    const o = await app.open();
    rec.timing('firstContentfulPaintMs', o.firstContentfulPaintMs);
    rec.timing('settledMs', o.settledMs);
    await app.page.parkPointer();
    await body(app, rec, { repo, base });
  } catch (e) {
    status = 'failed';
    error = e;
    try { await app.screenshot(rec.shotFile('error')); } catch { /* gone */ }
    console.error(`t3code ${args.variant} ${sc.id}: ${e.message}`);
  } finally {
    rec.finish(status, error);
    await app.stop();
  }
}

function user(app, rec) {
  const p = app.page;
  const pointer = phone ? 'tap' : 'click';
  return {
    async click(what, t, o) { rec?.step(pointer, what); const b = await p.click(t, o); await p.settle(200, 4000); return b; },
    async key(chord, n = 1) { for (let i = 0; i < n; ++i) { rec?.step('key', chord); await p.key(chord); } await p.settle(200, 4000); },
    async type(text) { rec?.step('type', text, { chars: [...text].length }); await p.typeKeys(text); await p.settle(200, 4000); },
    async shot(name) { await p.parkPointer(); await app.screenshot(rec.shotFile(name)); },
  };
}

const composer = { css: '[contenteditable=true]' };
const button = (label) => ({ css: `button[aria-label="${label}"]` });
const textButton = (text) => ({ text, exact: true, selector: 'button' });

// The draft thread T3 Code opens on: the second thread, answered (setup, not counted).
async function secondThread(app) {
  const p = app.page;
  await p.click(composer);
  await p.typeKeys(PROMPT2);
  await p.key('Enter');
  await p.waitFor({ text: 'caught at once' }, 40000);
  await p.waitFor(button('Submit message'), 20000).catch(() => {});
  await p.settle();
}

async function supervised(app, rec) {
  // T3 Code starts a thread with full access (no approvals): Supervised chosen for it (setup).
  rec?.note('T3 Code starts each thread with "Full access"; "Supervised" was chosen for it before sending (2 clicks, not counted)');
  await app.page.click({ css: 'button[aria-label^="Permissions"]' });
  await app.page.click({ css: '[role=menuitemradio][aria-label="Supervised"]' });
  await app.page.key('Escape');
  await app.page.settle();
}

const S = {};

S['first-run'] = (sc) => withApp(sc, { settings: false, project: false, serve: true }, async (app, rec, { base }) => {
  const u = user(app, rec);
  const p = app.page;
  await u.shot('onboarding');
  rec.note('the agents T3 Code offers (Claude, Codex) need an account and a sign-in; the run starts without one, as Brulion\'s first run sets up no AI');
  await u.click('Start without an agent', { text: 'Start without an agent', exact: true });
  await u.shot('after-onboarding');
  await u.click('Add project', textButton('Add project'));
  await u.shot('add-project');
  await u.type(join(base, 'pantry'));
  await u.key('Enter');
  await sleep(1000);
  await u.shot('project-added');
  await p.waitFor(composer);
  await u.click('the message field', composer);
  await u.type('My first thread');
  await u.shot('typing');
});

S.palette = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.key('Ctrl+K');
  await u.shot('palette');
  await u.type('new thread');
  await u.shot('filtered');
  await u.key('Enter');
  await u.shot('created');
});

async function openAppearance(u, app) {
  await u.click('Settings (the gear)', button('Settings'));
  await u.shot('settings');
  await u.click('Appearance', { text: 'Appearance', exact: true });
  await u.shot('appearance');
}

S.settings = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await openAppearance(u, app);
  // The interface's text size: Typography → "Interface font" size menu (16 px), one size larger.
  rec.step('scroll', 'down to Typography');
  await u.click('the interface font size menu (16 px)', button('Interface font size'));
  await u.shot('size-menu');
  const bigger = await app.page.box({ text: '18 px', exact: true, selector: '[role=option]' });
  if (bigger) await u.click('18 px', { text: '18 px', exact: true, selector: '[role=option]' });
  else { await u.key('ArrowDown'); await u.key('Enter'); }
  await u.shot('larger');
});

S.theme = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  const p = app.page;
  await u.shot('dark');
  await u.key('Ctrl+K');
  await u.type('theme');
  await u.shot('palette-theme');
  const found = await p.evaluate("return [...document.querySelectorAll('[role=dialog] [role=option], [role=dialog] [cmdk-item], [role=dialog] li')].slice(0, 4).some(e => /dark|light/i.test(e.innerText));");
  if (!found) {
    rec.note('the palette shows no light/dark command for "theme"; the user goes to Settings → Appearance');
    await u.key('Escape');
    await openAppearance(u, app);
    await u.click('Light', { text: 'Light', exact: true });
  } else {
    await u.key('Enter');
  }
  await sleep(500);
  await u.shot('light');
});

async function agents(scenarios) {
  const sc = scenarios[0];
  await withApp(sc, {}, async (app, rec0) => {
    const p = app.page;
    await secondThread(app);
    const recs = { [sc.id]: rec0 };
    for (const other of scenarios.slice(1))
      recs[other.id] = new Recorder({ out: args.out, app: 't3code', variant: args.variant, scenario: other.id, title: other.title });
    const R = (id) => recs[id] ?? null;
    try {
      let u = user(app, R('agent-start'));
      await u.shot('start');
      await u.click('"New thread in pantry"', button('New thread in pantry'));
      await u.shot('new-thread');
      await supervised(app, R('agent-start'));
      const focused = await p.evaluate("return !!document.activeElement?.closest?.('[contenteditable=true]');");
      if (!focused) await u.click('the message field', composer);
      await u.type(PROMPT);
      await u.shot('composer');
      await u.key('Enter');
      await sleep(900);
      u = user(app, R('agent-stream'));
      await u.shot('working');
      await p.waitFor(textButton('Approve'), 30000);
      u = user(app, R('agent-approve'));
      await u.shot('approval');
      await u.click('Approve', textButton('Approve'));
      await sleep(1600);
      u = user(app, R('agent-stream'));
      await u.shot('answer-streaming');
      await p.waitFor({ text: 'All tests pass' }, 40000);
      await sleep(800);
      await u.shot('answer-done');
      u = user(app, R('agent-diff'));
      await u.shot('changes-panel');
      await u.click('Changes (the right panel\'s summary)', { text: 'Changes', selector: 'button' });
      await u.shot('diff-panel');
      await u.click('the file pantry/units.py (expand)', button('Expand pantry/units.py'));
      await u.shot('diff');
      u = user(app, R('agent-terminal'));
      await u.key('Ctrl+J');
      await sleep(1500);
      await u.shot('terminal');
      const inTerminal = await p.evaluate("return !!document.activeElement?.className?.toString().includes('ghostty');");
      if (!inTerminal) {
        const t = await p.waitFor({ css: 'textarea.t3-ghostty-input' });
        await u.click('the terminal', { x: t.x + 200, y: t.y + 60 });
      }
      await u.type('git status');
      await u.key('Enter');
      await sleep(1500);
      await u.shot('git-status');
      await u.key('Ctrl+J');
      u = user(app, R('agent-switch'));
      await u.click('the thread "Explain the converter" in the sidebar', { text: 'Explain the converter', selector: '*' });
      await u.shot('other-thread');
      await u.click('the thread "Add tablespoons…" in the sidebar', { text: 'Add tablespoons', selector: '*' });
      await u.shot('back');
    } finally {
      for (const other of scenarios.slice(1)) {
        const r = recs[other.id];
        if (r.data.status === 'running') r.finish(r.data.steps.length || r.data.shots.length ? 'ok' : 'failed');
      }
    }
  });
}

S.phone = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  const p = app.page;
  await secondThread(app);
  await u.shot('home');
  await u.click('the sidebar (menu)', button('Toggle main sidebar'));
  await u.shot('drawer');
  await u.click('the thread "Explain the converter"', { text: 'Explain the converter', selector: '*' });
  // (Since round 4 the tap opens the sidebar — rounds 1–3 tapped nothing, cdp.mjs. A tap on the
  // thread closes the sheet; should it stay open, a user closes it with its toggle.)
  if (await p.box({ text: 'Settled', exact: true })) {
    rec.note('the thread\'s row left the sidebar open; its toggle closes it');
    await u.click('the sidebar toggle (closes the list)', button('Toggle main sidebar'));
  }
  await u.shot('thread');
  // (After the sidebar the thread shows a compact composer, "Ask anything…": the tap opens it.)
  if (await p.box(composer)) await u.click('the message field', composer);
  else { await u.click('the message field', { text: 'Ask anything', selector: '*' }); await p.waitFor(composer); }
  await u.type('Add tablespoons');
  await u.shot('typing');
});

const wanted = SCENARIOS.filter((s) => s.apps.includes('t3code') && (!args.only || args.only.includes(s.id)))
  .filter((s) => phone ? s.id === 'phone' : s.id !== 'phone');
const agentScenarios = wanted.filter((s) => s.group === 'agents');
for (const sc of wanted) {
  const t = Date.now();
  if (sc.group === 'agents') {
    if (sc !== agentScenarios[0]) continue;
    await agents(agentScenarios);
  } else if (S[sc.id]) {
    await S[sc.id](sc);
  } else continue;
  console.log(`t3code ${args.variant} ${sc.id}: ${Math.round((Date.now() - t) / 1000)} s`);
}
