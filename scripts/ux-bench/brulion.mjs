#!/usr/bin/env node
// brulion.mjs — the Brulion half of the UX benchmark (docs/UX-BENCHMARK.md): every scenario of
// lib/scenarios.mjs played on the real desktop app (Tauri v2), started aside by
// scripts/app-control.sh (its own profile, notebook, Xvfb display and session bus) and driven
// through its remote control (`brulion-cli app …`) with real input, each run from a fresh profile
// with a fresh copy of the sample notebook — and, for the six agent scenarios (one session), a
// fresh copy of the sample repository as the Code project "pantry" and the scripted agent
// (fake-agent.mjs) as the AI agent "Bench Agent", both in the app's profile.
// Run by run-round.sh inside `nix develop`:
//
//   node scripts/ux-bench/brulion.mjs --work <work> --out <round>/runs --variant desktop-dark-new \
//     [--only id,id] --bin src-tauri/target/debug/brulion --cli rust/target/debug/brulion-cli-rs \
//     --node <node> [--keep]
//
// Variants: desktop-{dark,light}-new (1440×900) and phone-{dark,light}-new (412×915, touch); the
// app has one look ("Nocny 2"), the `-new` keeps the names of the earlier rounds. Writes
// <out>/brulion/<variant>/<scenario>/{NN-*.png,result.json}. --keep leaves the app of the last
// scenario running (for exploring; `scripts/app-control.sh … --name <the printed name>`).
import { cpSync, existsSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { BrulionApp } from './lib/brulion-app.mjs';
import { Recorder } from './lib/record.mjs';
import { PROMPT, PROMPT2, SCENARIOS } from './lib/scenarios.mjs';
import { sleep } from './lib/cdp.mjs';

const here = new URL('.', import.meta.url).pathname;

function parseArgs(argv) {
  const a = { variant: 'desktop-dark-new', only: null, keep: false };
  for (let i = 0; i < argv.length; ++i) {
    const k = argv[i].replace(/^--/, '');
    if (k === 'keep') a.keep = true;
    else if (k === 'only') a.only = argv[++i].split(',').filter(Boolean);
    else a[k] = argv[++i];
  }
  for (const k of ['work', 'out', 'bin', 'cli', 'node']) if (!a[k]) throw new Error(`--${k} is required`);
  return a;
}

const args = parseArgs(process.argv.slice(2));
const [form, theme, look] = args.variant.split('-');
if (look !== 'new') throw new Error(`brulion: no variant ${args.variant} (the app has one look: desktop|phone-dark|light-new)`);
const phone = form === 'phone';
const size = phone ? '412x915' : '1440x900';
const work = resolve(args.work);
// One app-control instance per variant (its scenarios run one after another).
const instanceName = `uxb-${form[0]}${theme[0]}`;

// ---- One run --------------------------------------------------------------------------------------

// `agents`: the Code project "pantry" (a fresh copy of the sample repository in the instance's
// home) and the scripted agent "Bench Agent" are put into the profile before the measured start;
// the body gets the repository's folder.
async function withApp(scenario, { firstRun = false, agents = false } = {}, body) {
  const extraPath = process.env.UXB_TOOL_PATH ?? '';
  const app = new BrulionApp({ bin: args.bin, cli: args.cli, name: instanceName, size, lang: 'en', touch: phone, extraPath,
    // The machine's language and time zone stay out of the run: English and Warsaw everywhere.
    // (The scripted agent is the app's child: it paces its answer by UXB_AGENT_DELAY_MS.)
    agentEnv: { SHELL: join(work, 'bench-shell'), TZ: 'Europe/Warsaw', LANG: 'en_US.UTF-8', LC_ALL: 'en_US.UTF-8', LANGUAGE: 'en',
      UXB_AGENT_DELAY_MS: process.env.UXB_AGENT_DELAY_MS ?? '220' } });
  const repo = agents ? join(app.home, 'pantry') : null;
  const rec = new Recorder({ out: args.out, app: 'brulion', variant: args.variant, scenario: scenario.id, title: scenario.title });
  let status = 'ok', error = null;
  try {
    const t = await app.start({
      setup: !firstRun,
      // Before the measured start: no update check (no network) and — after the setup's start —
      // the sample notebook instead of the setup's empty one.
      prepare: async (a) => {
        if (!firstRun) a.useNotebook(join(work, 'notebook-pristine', 'Sample'));
        if (agents) cpSync(join(work, 'repo-pristine', 'pantry'), repo, { recursive: true });
        a.editShellState((s) => {
          s.desktop = { ...(s.desktop ?? {}), checkUpdates: false };
          if (!agents) return;
          // What a user sets up once, in Agents: the project's folder and the agent's command.
          s.codeProjects = [{ id: 'pantry', name: 'pantry', rootPath: repo, addedAt: '2026-12-01 09:00' }];
          s.acpAgents = [{ id: 'bench', name: 'Bench Agent', command: `"${args.node}" "${join(here, 'fake-agent.mjs')}"`, args: [] }];
        });
      },
    });
    rec.timing('controlMs', t.controlMs);
    rec.timing('firstReadyMs', t.readyMs);
    rec.timing('idleMs', t.idleMs);
    // The theme as the user's setting (not counted).
    app.set('themeMode', theme);
    await sleep(500);
    app.idle();
    await body(app, rec, { repo });
  } catch (e) {
    status = 'failed';
    error = e;
    try { app.screenshot(rec.shotFile('error'), { settle: false }); } catch { /* the app is gone */ }
    console.error(`brulion ${args.variant} ${scenario.id}: ${e.message}`);
  } finally {
    rec.finish(status, error);
    const keep = args.keep && scenario.id === lastId;
    if (keep) console.log(`kept running: scripts/app-control.sh status --name ${instanceName} (then down)`);
    else await app.stop();
  }
}

// The pointer off what it rests on (a hover style or a tooltip under a resting mouse): a click on
// the status bar's empty middle. Not a user step.
function park(app) {
  if (phone) return;
  app.click({ x: 620, y: 887 });
  app.idle();
}

// Recorded user actions on an app.
function user(app, rec) {
  const pointer = phone ? 'tap' : 'click';
  return {
    click(what, t, o) { rec?.step(pointer, what); return app.click(t, o); },
    // A click on a block's text opens it for editing; the caret then stands at the start of its
    // text (the app places no caret at the click: noted, the user goes to the end with Ctrl+End,
    // counted), and a block with a block id (` ^id`) ends with it: Left past it, counted.
    clickEnd(what, t) {
      rec?.step(pointer, what);
      const item = app.find(t).find((i) => i.onScreen) ?? app.find(t)[0];
      if (!item) throw new Error(`no item ${JSON.stringify(t)}`);
      const g = item.geometry;
      app.click({ x: g.x + g.width - 2, y: g.y + g.height - 9 });
      const f = app.state().focusedItem;
      if (f?.type !== 'textbox') throw new Error(`the click at the end of ${what} opened no block (focus: ${JSON.stringify(f).slice(0, 300)})`);
      rec?.note(`the click at ${what} leaves the caret at the start of the block: Ctrl+End`);
      rec?.step('key', 'Ctrl+End');
      app.key('Ctrl+End');
      const id = / \^[A-Za-z0-9-]+\s*$/.exec(f.text ?? '');
      if (id) {
        rec?.step('key', `Left ×${id[0].trimEnd().length} (before the block id "${id[0].trim()}")`);
        app.key('Left', id[0].trimEnd().length);
      }
    },
    longPress(what, t, ms) { rec?.step('tap', `${what} (long press)`); return app.longPress(t, ms); },
    key(seq, n = 1) { for (let i = 0; i < n; ++i) { rec?.step('key', seq); app.key(seq); } },
    // (A text with an opening bracket goes in one key at a time: the editor pairs a typed `[` with
    // its `]` and moves the caret between them, which keys sent in one burst overtake — the
    // brackets were lost. One step all the same. `keyByKey`: the same for a text typed into the
    // terminal, which sends each key to the shell by itself — a burst reached it out of order
    // ("igt status").)
    type(text, { keyByKey = false } = {}) {
      rec?.step('type', text, { chars: [...text].length });
      if (!keyByKey && !/[[({]/.test(text)) return app.type(text);
      for (const ch of text) app.type(ch);
    },
    // (No recorder: a scenario of the agents' session that this run was not asked for.)
    shot(name) { if (rec) app.screenshot(rec.shotFile(name)); },
    // A screenshot of a moment that moves (an answer being written): not waiting for the app to settle.
    shotNow(name) { if (rec) app.screenshot(rec.shotFile(name), { settle: false }); },
    // The wheel (or a swipe) over `t`: recorded, not counted as an action.
    scroll(what, t, dy) { rec?.step('scroll', what); app.run(['scroll', ...app.targetArgs(t), '--dy', String(dy), ...(phone ? ['--device', 'touch'] : [])]); },
    idle(ms) { app.idle(ms); },
  };
}

const editing = (app) => app.state().focusedItem?.type === 'textbox' && app.state().focusedItem?.tag === 'textarea';
// (A pause inside a synchronous step.)
const sleepSync = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

// ---- Scenarios ------------------------------------------------------------------------------------

const S = {};

S['first-run'] = (sc) => withApp(sc, { firstRun: true }, async (app, rec) => {
  const u = user(app, rec);
  app.waitFor({ objectName: 'intro-view' }, 20000);
  u.shot('intro-language');
  u.click('English', { objectName: 'intro-lang-en' });
  // The setup's steps: Continue until it is gone, a picture of each.
  for (let i = 0; i < 8 && app.shown({ objectName: 'intro-view' }); ++i) {
    u.click('Continue', { objectName: 'intro-next-btn' });
    app.idle();
    if (app.shown({ objectName: 'intro-view' })) u.shot(`intro-step-${i + 2}`);
  }
  if (app.shown({ objectName: 'intro-view' })) throw new Error('the setup did not end after 8 steps');
  await app.waitRoute('journal', 20000);
  u.shot('empty-journal');
  startWriting(app, rec, u, "today's journal", () => {}, { text: 'Add a block' });
  u.type('My first note');
  u.shot('typing');
});

S['open-edit'] = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.shot('start');
  // (The page tree shows its folders open: the note is one click away.)
  if (!app.shown({ text: 'Home renovation', exact: true, type: 'button' })) {
    u.click('the folder Projects in the sidebar', { text: 'Projects', exact: true, type: 'button' });
  }
  u.click('the note Home renovation in the sidebar', { text: 'Home renovation', exact: true, type: 'button' });
  await app.waitRoute({ view: 'page', path: 'Projects/Home renovation.md' });
  u.shot('note-open');
  u.clickEnd('the end of the first item, "The total budget…"', { text: 'The total budget' });
  u.type(' Paint is ordered.');
  u.shot('editing');
});

S.outline = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.shot('journal');
  u.clickEnd('the end of the sub-item "or tomato soup…"', { text: 'or tomato soup' });
  u.key('Return');
  u.type('or a salad');
  u.shot('new-sub-item');
  u.key('Alt+Up');
  u.shot('moved-up');
  u.key('Escape');
  // Collapsing: the fold arrow ("Collapse") beside "Dinner idea", else the block's fold key.
  const dinner = app.find({ text: 'Dinner idea' }).find((i) => i.onScreen);
  const arrow = dinner && app.find({ text: 'Collapse', exact: true, type: 'button' }, { limit: 200 })
    .find((a) => Math.abs((a.geometry.y + a.geometry.height / 2) - (dinner.geometry.y + dinner.geometry.height / 2)) < 14
      && a.geometry.x < dinner.geometry.x);
  if (arrow) {
    u.click('the fold arrow of "Dinner idea"', { handle: arrow.handle });
    app.idle();
  }
  if (!arrow || app.find({ text: 'or a salad' }).some((i) => i.onScreen)) {
    if (arrow) rec.note('the fold arrow did not fold the block; the fold key instead');
    u.click('the item "Dinner idea"', { text: 'Dinner idea' });
    u.key('Ctrl+.');
    u.key('Escape');
  }
  park(app);
  u.shot('collapsed');
});

S['link-backlinks'] = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.clickEnd('the end of the last item, "Quick notes…"', { text: 'Quick notes (Ctrl+Shift+N' });
  u.key('Return');
  u.type('Shopping for [[Rec');
  u.shot('link-suggestions');
  u.key('Return');
  u.shot('link-inserted');
  followLink(app, rec, u, 'Shopping for', 'Recipes');
  u.shot('after-click');
  if (app.state().currentRoute?.path !== 'Recipes.md') throw new Error(`the link did not open Recipes (${JSON.stringify(app.state().currentRoute)})`);
  // The side panel (open by default) lists the links of the page on its "Links" tab.
  u.click('Links in the side panel', { text: 'Links', exact: true });
  park(app);
  u.shot('backlinks');
});

S.daily = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  // Setup (not counted): another note shown.
  app.run(['open', 'Recipes']);
  await app.waitRoute({ view: 'page', path: 'Recipes.md' });
  u.shot('start-recipes');
  u.key('Ctrl+J');
  await app.waitRoute('journal');
  u.shot('journal');
  if (editing(app)) rec.note("Ctrl+J puts the caret into today's journal");
  else u.clickEnd('the end of the last item of today', { text: 'Quick notes (Ctrl+Shift+N' });
  u.key('Return');
  u.type('Call the plumber at 5 pm');
  u.shot('typed');
});

S.switcher = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+O');
  u.type('span');
  app.idle();
  u.shot('switcher');
  u.key('Return');
  await app.waitRoute({ view: 'page', path: 'Learning/Spanish.md' });
  u.shot('spanish');
});

S.search = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+Shift+F');
  u.type('paint');
  app.idle();
  u.shot('results');
  u.click('the first result (Home renovation)', { text: 'Home renovation Projects', type: 'button' });
  app.idle();
  u.shot('opened');
});

S.palette = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+K');
  u.shot('palette');
  // The palette takes the name with the command ("new page Ideas": one Enter makes and opens it).
  u.type('new page Ideas');
  app.idle();
  u.shot('filtered');
  u.key('Return');
  app.idle();
  u.shot('created');
});

S.tasks = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.click('Tasks in the rail', { text: 'Tasks', exact: true, type: 'button' });
  await app.waitRoute('tasks');
  park(app);
  u.shot('tasks');
  u.click('Calendar in the rail', { text: 'Calendar', exact: true, type: 'button' });
  await app.waitRoute('calendar');
  park(app);
  u.shot('calendar');
});

S.settings = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+,');
  await app.waitRoute('settings');
  u.shot('settings');
  if (app.shown({ objectName: 'settings-interface-scale-inc' })) {
    rec.note('Settings open on Appearance: no click needed');
  } else {
    u.click('Appearance', { objectName: 'settings-nav-appearance' });
    u.shot('appearance');
  }
  u.click('Interface scale: Larger (+)', { objectName: 'settings-interface-scale-inc' });
  app.idle();
  u.shot('larger');
});

S.theme = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.shot('dark');
  u.key('Ctrl+K');
  u.type('theme');
  app.idle();
  u.shot('palette-theme');
  // A user who finds no theme command under "theme" tries "dark".
  if (!app.shown({ text: 'light theme' }) && !app.shown({ text: 'dark theme' })) {
    rec.note('the palette shows no theme command for "theme"; the user tries "dark"');
    u.key('Ctrl+A');
    u.type('dark');
    u.shot('palette-dark');
  }
  u.key('Return');
  app.idle();
  u.shot('light');
});

S.keyboard = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  // Where Tab goes first, and whether its focus ring shows.
  u.key('Tab');
  u.key('Tab');
  u.key('Tab');
  u.shot('focus-ring');
  u.key('Escape');
  u.key('Ctrl+N');
  u.shot('new-page');
  u.type('Groceries');
  u.key('Return');
  app.idle();
  startWriting(app, rec, u, 'the new page', () => u.key('Return'), { text: 'Add a block' });
  u.type('Milk');
  u.key('Return');
  u.type('Bread');
  u.shot('groceries');
  u.key('Ctrl+J');
  await app.waitRoute('journal');
  u.shot('journal-focus');
  startWriting(app, rec, u, "today's journal", () => u.key('Return'), { text: 'Quick notes (Ctrl+Shift+N' }, true);
  u.type('See [[Groc');
  u.key('Return');
  u.shot('linked');
  followLink(app, rec, u, 'See', 'Groceries');
  u.shot('followed');
});

// Follows the link just inserted into the block that starts with `blockText`. The editor has no key
// that follows the link at the caret (Obsidian's Alt+Enter, the earlier rounds' key, splits the block here),
// so — noted — the user leaves the block (Escape; a second one first when the link suggestions are
// still open after the pick) and clicks the link.
function followLink(app, rec, u, blockText, linkText) {
  if (app.state().openPopups?.some((p) => p.type === 'listbox')) {
    rec.note('the link suggestions stay open after the link is inserted: Escape');
    u.key('Escape');
  }
  rec.note('no key follows the link at the caret: Escape, then a click on the link');
  u.key('Escape');
  app.idle();
  const block = app.find({ text: blockText }).find((i) => i.onScreen);
  if (!block) throw new Error(`no block "${blockText}…" on screen`);
  const y = block.geometry.y + block.geometry.height / 2;
  const link = app.find({ text: linkText, exact: true }).find((i) => i.onScreen
    && Math.abs(i.geometry.y + i.geometry.height / 2 - y) < 20 && i.geometry.x >= block.geometry.x);
  if (!link) throw new Error(`no link "${linkText}" in the block "${blockText}…"`);
  u.click(`the link "${linkText}"`, { handle: link.handle });
  app.idle();
}

// Starts typing with the keyboard (`tryKeys`), else — a keyboard dead end, noted — with the one click
// a user would need on `fallback` (then the end of it and Return when `newLine`: a new block after it).
function startWriting(app, rec, u, where, tryKeys, fallback, newLine = false) {
  app.idle();
  if (editing(app)) {
    rec.note(`the caret is ready in ${where}`);
    if (newLine) u.key('Return');
    return;
  }
  tryKeys();
  app.idle();
  if (editing(app)) return;
  rec.note(`keyboard dead end: no key starts writing in ${where}; one click instead`);
  if (newLine) { u.clickEnd(`the end of ${fallback.text} (mouse: no keyboard way)`, fallback); u.key('Return'); }
  else u.click(`${fallback.text} (mouse: no keyboard way)`, fallback);
}

S.phone = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.shot('home');
  // The phone layout: the notebook's mark at the top opens the drawer with the pages.
  u.click("the notebook's mark (opens the drawer)", { objectName: 'mobile-avatar-btn' });
  app.idle();
  u.shot('drawer');
  const note = { text: 'Home renovation', exact: true, type: 'button' };
  const item = app.find(note)[0];
  if (item && !item.onScreen) rec.step('scroll', 'the drawer down to the pages (scrolled by the remote control)');
  u.click('Home renovation', note);
  await app.waitRoute({ view: 'page', path: 'Projects/Home renovation.md' });
  app.idle();
  u.shot('note');
  u.clickEnd('the end of the first item', { text: 'The total budget' });
  u.type(' Paint is ordered.');
  u.shot('editing');
  // A phone has no Escape key. While a block is edited the editing toolbar takes the bottom bar's
  // place: its "hide keyboard" first (counted, noted), then Search in the bottom bar; a second tap
  // on Search is counted only when the first just ends editing.
  if (!app.shown({ text: 'Search', exact: true, type: 'button' }) && app.shown({ objectName: 'mkb-done' })) {
    rec.note('the editing toolbar covers the bottom bar: "hide keyboard" first');
    u.click('"hide keyboard" in the editing toolbar', { objectName: 'mkb-done' });
    app.idle();
  }
  u.click('Search in the bottom bar', { text: 'Search', exact: true, type: 'button' });
  app.idle();
  if (app.state().currentRoute?.view !== 'search') {
    rec.note('the first tap on Search only ends editing: a second tap');
    u.click('Search in the bottom bar again', { text: 'Search', exact: true, type: 'button' });
    app.idle();
  }
  if (!/^(searchbox|textbox)$/.test(app.state().focusedItem?.type ?? '')) {
    rec.note('Search opens without the keyboard in its field: one more tap');
    u.click('the search field', { type: 'searchbox' });
  }
  u.type('paint');
  app.idle();
  u.shot('search');
});

// ---- The agent scenarios --------------------------------------------------------------------------

// The six agent scenarios are one session in the Agents view (docs/UX-BENCHMARK.md "Agent
// scenarios"): each scenario's recorder takes its part of the flow. The agent is the scripted
// one, "Bench Agent" — an AI agent of the app, run in the project's folder —, and a conversation
// with an AI agent is led on the view's tab "ACP Agents": the task, the plan and the tool calls,
// the approval and the answer are all there. The project's other thread, made first with
// `brulion-cli app chat start --project`, is a thread of the sidebar.
async function agents(scenarios) {
  const sc = scenarios[0];
  await withApp(sc, { agents: true }, async (app, rec0, { repo }) => {
    // Setup (not counted): a second thread to switch to, answered already.
    const second = app.chat(['start', PROMPT2, '--project', 'pantry', '--partner', 'acp:bench', '--wait', '--timeout', '60000']);
    if (!second.ok || second.result?.state !== 'idle') throw new Error(`the second thread: ${JSON.stringify(second).slice(0, 600)}`);
    // (Its answer is in the thread the sidebar lists, not only in the agent's session.)
    for (let t0 = Date.now(); ; await sleep(150)) {
      const thread = app.chat(['list']).result?.threads?.find((t) => t.title === PROMPT2);
      if (thread?.messages?.length >= 2) break;
      if (Date.now() - t0 > 15000) throw new Error(`the second thread has no answer: ${JSON.stringify(thread).slice(0, 600)}`);
    }
    const recs = { [sc.id]: rec0 };
    for (const other of scenarios.slice(1))
      recs[other.id] = new Recorder({ out: args.out, app: 'brulion', variant: args.variant, scenario: other.id, title: other.title });
    const R = (id) => recs[id] ?? null;
    const onScreen = (t) => app.find(t).some((i) => i.onScreen);
    const acpTab = { text: 'ACP Agents', exact: true };
    // The scenario being played: its recorder and the user's actions recorded in it.
    let r = null;
    let u = null;
    const scene = (id) => { r = R(id); u = user(app, r); };
    // The item `t` of the tab "ACP Agents", in reach of a click: on the phone the bottom bar lies
    // over the end of the tab, and what is under it is scrolled up first, as a user does
    // (recorded, not counted); a toast over it is waited out. (On the desktop the remote control
    // brings an item into view by itself.)
    const reach = (what, t, rec = r) => {
      for (let i = 0; ; ++i) {
        const item = app.find(t)[0];
        if (!item) throw new Error(`no ${what}`);
        if (!phone || (item.onScreen && !item.obscured)) return item;
        if (i >= 8) throw new Error(`${what} stays out of reach (${JSON.stringify(item.geometry)})`);
        const g = item.geometry;
        if (item.onScreen && g.y + g.height < 780) { sleepSync(700); continue; }
        if (i === 0) rec?.step('scroll', `to ${what}`);
        app.run(['scroll', '--object-name', 'acp-agents-panel', '--dy', g.y < 200 ? '-300' : '300', '--device', 'touch']);
      }
    };
    const press = (what, t) => u.click(what, { handle: reach(what, t).handle });
    // Whether the tile of the scripted agent is the chosen one (its class says so).
    const benchChosen = () => {
      const tile = app.find({ objectName: 'acp-agent-tile-bench' })[0];
      const attrs = tile && app.run(['inspect', tile.handle, '--depth', '0', '--properties']).result.root?.properties?.attributes;
      return /(^| )acp-agent-tile--selected( |$)/.test(attrs?.class ?? '');
    };
    try {
      scene('agent-start');
      u.shot('start');
      u.click(`Agents in the ${phone ? 'bottom bar' : 'rail'}`, { text: 'Agents', exact: true, type: 'button' });
      await app.waitRoute('agents');
      park(app);
      u.shot('agents');
      // Agents opens on the project's newest thread, in "AI Chat": its field asks "What should the
      // agent do?", but what is typed there goes to the built-in assistant (none is set up: the
      // app only records the message), not to the project's agent. A conversation with an AI
      // agent is started on the tab "ACP Agents".
      r?.note('the project\'s threads open in "AI Chat", whose field does not reach an AI agent: a thread with one starts on the tab "ACP Agents"');
      u.click('the tab "ACP Agents"', acpTab);
      app.waitFor({ objectName: 'acp-agents-panel' });
      app.idle();
      u.shot('acp-agents');
      // The tab holds one agent session at a time, and shows the other thread's: a new thread
      // starts once that one is stopped (its conversation stays in the sidebar).
      if (onScreen({ objectName: 'acp-stop-session-btn' })) {
        r?.note('the tab "ACP Agents" shows one agent session, the other thread\'s: "Stop Session" before a new thread can start');
        press('"Stop Session" (the other thread\'s agent)', { objectName: 'acp-stop-session-btn' });
        app.waitFor({ objectName: 'acp-start-session-btn' });
        app.idle();
      }
      // Setup (not counted): "Bench Agent" among the agents installed on this machine — with the
      // scripted agent as the only one installed (a clean machine) it is chosen already. Never a
      // session of another agent: "Start Session" is pressed only once its tile is the chosen one.
      for (let i = 0; !benchChosen(); ++i) {
        if (i >= 3) throw new Error('the tile of Bench Agent cannot be chosen: no session is started');
        app.click({ handle: reach('the tile of Bench Agent', { objectName: 'acp-agent-tile-bench' }, null).handle });
        app.idle();
      }
      // The working directory is the last session's — the project's folder, since the other
      // thread ran there; otherwise the notebook's, and the user types the project's.
      const dir = app.find({ objectName: 'acp-working-dir-input' })[0]?.text ?? '';
      if (dir !== repo) {
        r?.note('the working directory is not the project\'s folder: typed (a user would pick it with "Browse folder")');
        press('the field "Working directory"', { objectName: 'acp-working-dir-input' });
        u.key('Ctrl+A');
        u.type(repo);
      }
      const start = reach('"Start Session"', { objectName: 'acp-start-session-btn' });
      park(app);
      u.shot('new-session');
      u.click('"Start Session"', { handle: start.handle });
      app.waitFor({ objectName: 'acp-prompt-input' }, 30000);
      app.idle();
      // (Checked again in what started: the session is the scripted agent's, in the project's folder.)
      const bar = app.find({ objectName: 'acp-active-session-bar' })[0]?.handle;
      for (const text of ['Bench Agent', repo])
        if (!bar || !app.find({ text, exact: true, withinHandle: bar }).length) throw new Error(`the session is not Bench Agent's in ${repo} (no "${text}" in its bar)`);
      if (app.state().focusedItem?.objectName !== 'acp-prompt-input') {
        r?.note('the new session opens without the keyboard in its field: one more click');
        press('the message field', { objectName: 'acp-prompt-input' });
      }
      u.type(PROMPT);
      u.shot('composer');
      if (phone) press('"Send"', { objectName: 'acp-send-prompt-btn' });
      else u.key('Return');
      await sleep(900);

      scene('agent-stream');
      u.shotNow('working');
      app.waitFor({ objectName: 'acp-approval-card' }, 30000);

      scene('agent-approve');
      u.shot('approval');
      if (!phone && !onScreen({ objectName: 'acp-approval-approve-btn' })) r?.step('scroll', 'to the approval card (scrolled by the remote control)');
      press('"Approve" (allow once)', { objectName: 'acp-approval-approve-btn' });
      await sleep(1600);

      scene('agent-stream');
      u.shotNow('answer-streaming');
      // (Parked after the streaming shot: a gesture waits for a still window, which would let the
      // stream end first — round 7's artefact.)
      park(app);
      app.waitFor({ text: 'All tests pass' }, 60000);
      await sleep(800);
      u.shot('answer-done');
      // The answer is below the plan and the tool calls, in a box that scrolls by itself inside
      // the tab: the user scrolls the box, then the tab, to the answer's end.
      if (!onScreen({ text: 'All tests pass' })) {
        u.scroll('down to the end of the answer', { objectName: 'acp-session-transcript' }, 4000);
        if (!onScreen({ text: 'All tests pass' })) app.run(['scroll', '--object-name', 'acp-agents-panel', '--dy', '4000', ...(phone ? ['--device', 'touch'] : [])]);
        app.idle();
        u.shot('answer-end');
      }

      scene('agent-diff');
      // The header's "Changes" is where a user looks first (the phone has no such button).
      let shown = false;
      if (!phone) {
        u.click('"Changes" in the header', { objectName: 'agents-toggle-diff' });
        app.waitFor({ objectName: 'agents-diff-panel' });
        app.idle();
        park(app);
        u.shot('changes-panel');
        const file = app.find({ text: 'units.py', withinHandle: app.find({ objectName: 'agents-diff-panel' })[0]?.handle })
          .find((i) => i.onScreen && i.type === 'button');
        if (file) {
          u.click('the changed file units.py in the Changes panel', { handle: file.handle });
          app.idle();
          park(app);
          u.shot('diff');
          shown = true;
        } else {
          r?.note('the Changes panel says the working tree is clean although the turn edited pantry/units.py (it read git when the project was picked): the edit\'s own tool call instead');
        }
      }
      if (!shown) {
        // The turn's edit carries its diff: the tool call "Edit pantry/units.py", closed once done.
        if (phone) r?.note('the phone\'s thread has no "Changes": the edit\'s own tool call');
        const edit = { text: 'Edit pantry/units.py', type: 'button' };
        if (!phone && !onScreen(edit)) r?.step('scroll', 'up to the tool calls (scrolled by the remote control)');
        press('the tool call "Edit pantry/units.py"', edit);
        app.idle();
        park(app);
        if (!app.find({ text: '"tbsp": 14.79' }).length) throw new Error('the tool call shows no diff with the new unit');
        u.shot('diff');
      }

      scene('agent-terminal');
      if (phone) {
        // The phone: the project's terminal is a tab of its workspace, behind "Projects".
        u.click('"Projects" (the project\'s workspace)', { objectName: 'agents-mobile-projects-btn' });
        app.waitFor({ objectName: 'agents-code-workspace' });
        app.idle();
        const tab = app.find({ text: 'Terminal', exact: true, type: 'radio' })[0] ?? app.find({ text: 'Terminal', exact: true, type: 'tab' })[0];
        if (!tab) throw new Error('no Terminal tab in the project\'s workspace');
        if (!tab.onScreen) r?.step('scroll', 'the tabs to "Terminal" (scrolled by the remote control)');
        u.click('the tab "Terminal"', { handle: tab.handle });
      } else {
        u.click('"Terminal" in the header', { objectName: 'agents-toggle-terminal' });
        app.waitFor({ objectName: 'agents-terminal-dock' });
      }
      app.waitFor({ objectName: 'code-terminal-output' }, 20000);
      await sleep(1500);
      const terminal = () => app.find({ objectName: 'code-terminal-output' })[0].geometry;
      if (phone) {
        // The phone's workspace is longer and wider than the screen, the terminal at its end
        // (and the tabs' row moved the page sideways): the user scrolls to it.
        r?.step('scroll', 'down to the terminal (and the page back to the left)');
        for (let i = 0, g = terminal(); i < 6 && (g.y > 300 || g.x < 0); ++i, g = terminal())
          app.run(['scroll', '--object-name', 'agents-code-workspace', '--dy', g.y > 300 ? '300' : '0', '--dx', g.x < 0 ? '-400' : '0', '--device', 'touch']);
        app.idle();
      }
      u.shot('terminal');
      if (app.state().focusedItem?.objectName !== 'code-terminal-output') {
        r?.note('the terminal opens without the keyboard in it: one more click');
        // (A point of its first lines: the phone's bottom bar lies over its end.)
        const g = terminal();
        u.click('the terminal', phone ? { x: g.x + 80, y: Math.max(g.y, 120) + 60 } : { objectName: 'code-terminal-output' });
      }
      if (app.state().focusedItem?.objectName !== 'code-terminal-output') throw new Error('the terminal did not take the keyboard');
      u.type('git status', { keyByKey: true });
      u.key('Return');
      let modified = [];
      for (let t0 = Date.now(); !modified.length && Date.now() - t0 < 15000; await sleep(300)) modified = app.find({ text: 'modified:' });
      if (!modified.length) throw new Error('git status printed no "modified:" in the terminal');
      await sleep(500);
      if (!modified.some((i) => i.onScreen)) r?.note('the output of git status is below the visible part of the terminal');
      u.shot('git-status');
      if (phone) {
        // (Back from the project's workspace to the thread: "Notes" of the switch at the top.)
        const back = app.find({ text: 'Notes', exact: true }).find((i) => i.onScreen && !i.obscured && i.geometry.y < 140);
        if (!back) throw new Error('no "Notes" at the top of the project\'s workspace');
        u.click('"Notes" at the top (back to the thread)', { handle: back.handle });
        app.waitFor({ objectName: 'agents-tabs-bar' });
      } else {
        u.click('"Terminal" again (closes it)', { objectName: 'agents-toggle-terminal' });
      }
      app.idle();

      scene('agent-switch');
      if (phone) {
        // (The phone: its threads are a sheet behind the thread's name at the top.)
        u.click('the thread\'s name at the top (opens the threads)', { objectName: 'agents-mobile-threads-btn' });
        app.waitFor({ objectName: 'agents-mobile-threads-sheet' });
        app.idle();
        u.shot('threads');
      }
      const list = app.find({ objectName: phone ? 'agents-mobile-threads-sheet' : 'agents-unified-sidebar' })[0]?.handle;
      const row = app.find({ text: PROMPT2, exact: true, withinHandle: list }).find((i) => i.onScreen) ?? app.find({ text: PROMPT2, withinHandle: list })[0];
      if (!row) throw new Error(`no thread "${PROMPT2}" in the ${phone ? 'list' : 'sidebar'}`);
      u.click(`the thread "${PROMPT2}" ${phone ? 'in the list' : 'in the sidebar'}`, { handle: row.handle });
      app.waitFor({ text: 'rounds to two decimals' }, 15000);
      park(app);
      u.shot('other-thread');
      // The agent's thread is not in the sidebar: it is the session of the tab "ACP Agents".
      r?.note(`the thread started on "ACP Agents" is no thread of the ${phone ? 'list' : 'sidebar'}: back to it through the tab`);
      u.click('the tab "ACP Agents" (back to the agent\'s thread)', acpTab);
      app.waitFor({ objectName: 'acp-session-transcript' });
      park(app);
      u.shot('back');
    } finally {
      for (const other of scenarios.slice(1)) {
        const r = recs[other.id];
        if (r.data.status === 'running') r.finish(r.data.steps.length || r.data.shots.length ? 'ok' : 'failed');
      }
    }
  });
}

// ---- Main -----------------------------------------------------------------------------------------

const wanted = SCENARIOS.filter((s) => s.apps.includes('brulion') && (!args.only || args.only.includes(s.id)))
  // (The phone: its own scenario, the first run and the agents' thread — shot for comparison, the
  // agent scenarios are judged on the desktop.)
  .filter((s) => phone ? s.id === 'phone' || s.id === 'first-run' || s.group === 'agents' : s.id !== 'phone');
const agentScenarios = wanted.filter((s) => s.group === 'agents');
// (--keep: the app of the last run stays; the agents' session is one run, named by its first.)
const lastId = wanted.at(-1)?.group === 'agents' ? agentScenarios[0].id : wanted.at(-1)?.id;
for (const sc of wanted) {
  const t = Date.now();
  if (sc.group === 'agents') {
    // (One session plays them all: started with the first of them.)
    if (sc !== agentScenarios[0]) continue;
    await agents(agentScenarios);
    console.log(`brulion ${args.variant} ${agentScenarios.map((s) => s.id).join(', ')}: ${Math.round((Date.now() - t) / 1000)} s`);
    continue;
  }
  if (!S[sc.id]) continue;
  await S[sc.id](sc);
  console.log(`brulion ${args.variant} ${sc.id}: ${Math.round((Date.now() - t) / 1000)} s`);
}
if (!existsSync(args.out)) mkdirSync(args.out, { recursive: true });
