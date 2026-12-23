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

let anyFailed = false;

// `agents`: the Code project "pantry" (a fresh copy of the sample repository in the instance's
// home) and the scripted agent "Bench Agent" are put into the profile before the measured start;
// the body gets the repository's folder.
async function withApp(scenario, { firstRun = false, agents = false, finishRecorder = true } = {}, body) {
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
    anyFailed = true;
    error = e;
    if (finishRecorder) {
      try { app.screenshot(rec.shotFile('error'), { settle: false }); } catch { /* the app is gone */ }
    }
    console.error(`brulion ${args.variant} ${scenario.id}: ${e.message}`);
  } finally {
    if (finishRecorder && rec.data.status === 'running') rec.finish(status, error);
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
    // A click at the right end of a block's text opens it for editing; if the caret is not at
    // the end yet, the user goes to the end with Ctrl+End (counted, noted), and a block with a
    // block id (` ^id`) ends with it: Left past it, counted.
    clickEnd(what, t) {
      rec?.step(pointer, what);
      const item = app.find(t).find((i) => i.onScreen) ?? app.find(t)[0];
      if (!item) throw new Error(`no item ${JSON.stringify(t)}`);
      const g = item.geometry;
      app.click({ x: g.x + g.width - 2, y: g.y + g.height - 9 });
      const f = app.state().focusedItem;
      if (f?.type !== 'textbox') throw new Error(`the click at the end of ${what} opened no block (focus: ${JSON.stringify(f).slice(0, 300)})`);
      const text = f.text ?? '';
      const id = / \^[A-Za-z0-9-]+\s*$/.exec(text);
      const want = id ? text.length - id[0].trimEnd().length : text.length;
      if (f.selection?.start !== want) {
        if (f.selection?.start !== text.length) {
          rec?.note(`the click at ${what} leaves the caret before the end of the block: Ctrl+End`);
          rec?.step('key', 'Ctrl+End');
          app.key('Ctrl+End');
        }
        if (id) {
          rec?.step('key', `Left ×${id[0].trimEnd().length} (before the block id "${id[0].trim()}")`);
          app.key('Left', id[0].trimEnd().length);
        }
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
    // In the add-a-block field what is typed is a new block already: no Return for a new line.
    if (newLine && app.state().focusedItem?.objectName !== 'outliner-append-input') u.key('Return');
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
  app.waitFor({ objectName: 'mobile-drawer' });
  app.idle();
  u.shot('drawer');
  const drawer = () => app.find({ objectName: 'mobile-drawer' })[0]?.handle;
  // Scroll an item inside the mobile drawer clear of the drawer's pinned footer before tapping it.
  const reachInDrawer = (label, findFn) => {
    for (let i = 0; i < 6; ++i) {
      const target = findFn();
      if (!target) return null;
      if (target.onScreen && !target.obscured && target.geometry.y + target.geometry.height < 830) return target;
      if (i === 0) rec.step('scroll', `the drawer down to ${label}`);
      app.run(['scroll', '--object-name', 'mobile-drawer-tree', '--dy', '260', '--device', 'touch']);
      app.idle();
    }
    return findFn();
  };
  const findNote = () => app.find({ text: 'Home renovation', exact: true, type: 'button', withinHandle: drawer() })[0];
  if (!findNote()) {
    // On a phone, folders in the drawer start collapsed: open Projects first.
    const findFolder = () => app.find({ text: 'Projects', type: 'button', withinHandle: drawer() })
      .find((i) => /^Projects(\s+\d+)?$/.test((i.text ?? '').trim()));
    const folder = reachInDrawer('the pages', findFolder);
    if (!folder) throw new Error('no folder Projects in the mobile drawer');
    u.click('the folder Projects in the drawer', { handle: folder.handle });
    app.idle();
  }
  const item = reachInDrawer('Home renovation', findNote);
  if (!item) throw new Error('no note Home renovation in the mobile drawer');
  u.click('Home renovation', { handle: item.handle });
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

// The six agent scenarios are one session in the unified Agents view (docs/UX-BENCHMARK.md "Agent
// scenarios"): each scenario's recorder takes its part of the flow. Project threads run live ACP
// sessions directly in the unified thread canvas (with Changes and Terminal docks in the header on
// both desktop and phone, and every project thread listed in the sidebar / mobile threads sheet).
// The project's other thread, made first with `brulion-cli app chat start --project`, is in the
// project's thread list from the start.
async function agents(scenarios) {
  const sc = scenarios[0];
  const agentDelay = Number(process.env.UXB_AGENT_DELAY_MS ?? 220);
  const recs = {};
  for (let i = 1; i < scenarios.length; ++i) {
    const other = scenarios[i];
    recs[other.id] = new Recorder({ out: args.out, app: 'brulion', variant: args.variant, scenario: other.id, title: other.title });
  }
  await withApp(sc, { agents: true, finishRecorder: false }, async (app, rec0) => {
    recs[sc.id] = rec0;
    const R = (id) => recs[id] ?? null;
    const onScreen = (t) => app.find(t).some((i) => i.onScreen);
    let currentId = sc.id;
    let r = null;
    let u = null;
    const scene = (id) => { currentId = id; r = R(id); u = user(app, r); };

    const waitUnobscured = async (t, timeoutMs = 10000) => {
      for (let t0 = Date.now(); ; await sleep(150)) {
        const item = app.find(t)[0];
        if (item?.onScreen && !item.obscured) return item;
        if (Date.now() - t0 > timeoutMs) return item;
      }
    };

    // Whether the composer's model picker shows Bench Agent as the active agent.
    const benchChosen = () => (app.find({ objectName: 'agents-model-picker-btn' })[0]?.text ?? '').includes('Bench Agent');
    // Setup (not counted): choose "Bench Agent" in the model picker when other agents installed on
    // the machine were picked ahead of it; never start a session of another agent.
    const ensureBenchAgent = () => {
      if (benchChosen()) return false;
      for (let i = 0; i < 3 && !benchChosen(); ++i) {
        if (!app.find({ objectName: 'agents-model-picker' })[0]?.onScreen) {
          app.click({ objectName: 'agents-model-picker-btn' });
          try {
            app.waitFor({ objectName: 'agents-model-picker' }, 4000);
          } catch {
            app.idle();
            continue;
          }
          app.idle();
        }
        // Filter via the search box first so Bench Agent moves to the top of the sheet (never
        // scrolled under the footer when several agents are installed on the host).
        app.click({ objectName: 'agents-model-search' });
        app.key('Ctrl+A');
        app.type('Bench Agent');
        app.idle();
        const picker = app.find({ objectName: 'agents-model-picker' })[0]?.handle;
        const opt = picker && app.find({ objectName: 'agents-model-option', text: 'Bench Agent', withinHandle: picker })[0];
        if (opt) {
          app.click({ handle: opt.handle });
        } else {
          app.key('Return');
        }
        app.idle();
      }
      if (!benchChosen()) throw new Error('Bench Agent could not be chosen in the model picker: no session is started');
      return true;
    };

    try {
      // Setup (not counted): a second thread to switch to, answered already.
      const second = app.chat(['start', PROMPT2, '--project', 'pantry', '--partner', 'acp:bench', '--wait', '--timeout', '60000']);
      if (!second.ok || second.result?.state !== 'idle') throw new Error(`the second thread: ${JSON.stringify(second).slice(0, 600)}`);
      const secondPath = second.result?.path;
      for (let t0 = Date.now(); ; await sleep(150)) {
        const page = secondPath ? app.chat(['read', secondPath]) : null;
        if (page?.ok && /rounds to two decimals/.test(page.result?.text ?? '')) break;
        if (Date.now() - t0 > 15000) throw new Error(`the second thread has no answer: ${JSON.stringify(page).slice(0, 600)}`);
      }

      scene('agent-start');
      u.shot('start');
      u.click(`Agents in the ${phone ? 'bottom bar' : 'rail'}`, { text: 'Agents', exact: true, type: 'button' });
      await app.waitRoute('agents');
      app.waitFor({ objectName: phone ? 'agents-mobile-bar' : 'agents-unified-sidebar' }, 20000);
      app.idle();
      park(app);
      u.shot('agents');

      u.click(
        phone ? '"New project thread" in the header' : '"+ New project thread" under pantry',
        { objectName: phone ? 'agents-mobile-new-thread-btn' : 'agents-new-project-thread-btn' },
      );
      app.waitFor({ objectName: 'agents-draft-hero' }, 15000);
      app.waitFor({ objectName: 'chat-composer-input' }, 15000);
      app.idle();
      const composerFocused = app.state().focusedItem?.objectName === 'chat-composer-input';
      const switchedModel = ensureBenchAgent();
      await waitUnobscured({ objectName: 'chat-composer-input' });
      if (!composerFocused) {
        r?.note('the new thread opens without the keyboard in its field: one more click');
        u.click('the message field', { objectName: 'chat-composer-input' });
      } else if (switchedModel && app.state().focusedItem?.objectName !== 'chat-composer-input') {
        app.click({ objectName: 'chat-composer-input' });
      }
      u.type(PROMPT);
      u.shot('composer');
      if (phone) {
        await waitUnobscured({ objectName: 'chat-send' });
        u.click('"Send"', { objectName: 'chat-send' });
      } else {
        u.key('Return');
      }
      await sleep(Math.min(900, Math.max(150, agentDelay * 4)));

      scene('agent-stream');
      u.shotNow('working');
      app.waitFor({ objectName: 'acp-approval-card' }, 30000);

      scene('agent-approve');
      u.shot('approval');
      if (!onScreen({ objectName: 'acp-approval-approve-btn' })) {
        r?.step('scroll', 'to the approval card (scrolled by the remote control)');
      }
      u.click('"Allow once"', { objectName: 'acp-approval-approve-btn' });
      await sleep(Math.min(1600, Math.max(250, agentDelay * 7)));

      scene('agent-stream');
      u.shotNow('answer-streaming');
      // (Parked after the streaming shot: a gesture waits for a still window, which would let the
      // stream end first — round 7's artefact.)
      park(app);
      app.waitFor({ text: 'All tests pass' }, 60000);
      await sleep(800);
      u.shot('answer-done');
      if (!onScreen({ text: 'All tests pass' })) {
        r?.step('scroll', 'down to the end of the answer');
        app.run(['scroll', '--dy', '4000', ...(phone ? ['--device', 'touch'] : [])]);
        app.idle();
        u.shot('answer-end');
      }

      scene('agent-diff');
      await sleep(400);
      app.idle();
      if (onScreen({ objectName: 'agents-diff-panel' })) {
        r?.note('the turn edited a file: the Changes panel opens by itself');
      } else {
        u.click('"Changes" in the header', { objectName: phone ? 'agents-mobile-diff-btn' : 'agents-toggle-diff' });
        app.waitFor({ objectName: 'agents-diff-panel' }, 15000);
        app.idle();
      }
      const hasDiffShown = () => {
        const viewer = app.find({ objectName: 'code-diff-viewer' })[0]?.handle;
        return Boolean(viewer && app.find({ text: '14.79', withinHandle: viewer }).length);
      };
      const changedRow = { objectName: 'code-diff-open-unstaged-pantry/units.py' };
      for (let t0 = Date.now(); !hasDiffShown() && !app.find(changedRow).length; await sleep(200)) {
        if (Date.now() - t0 > 15000) break;
      }
      park(app);
      if (hasDiffShown()) {
        r?.note('the turn changed one file: the panel shows its diff at once');
        u.shot('changes-panel');
      } else {
        u.shot('changes-panel');
        app.waitFor(changedRow, 15000);
        if (!onScreen(changedRow)) r?.step('scroll', 'to pantry/units.py in Changes (scrolled by the remote control)');
        u.click('the changed file pantry/units.py in the Changes panel', changedRow);
        for (let t0 = Date.now(); !hasDiffShown(); await sleep(150)) {
          if (Date.now() - t0 > 15000) throw new Error('the Changes diff viewer did not show the added tablespoon entry (14.79)');
        }
        app.idle();
        park(app);
        u.shot('diff');
      }

      scene('agent-terminal');
      if (phone && onScreen({ objectName: 'agents-diff-panel' })) {
        u.click('"Changes" again (closes it)', { objectName: 'agents-mobile-diff-btn' });
        app.waitGone({ objectName: 'agents-diff-panel' });
        app.idle();
      }
      u.click('"Terminal" in the header', { objectName: phone ? 'agents-mobile-terminal-btn' : 'agents-toggle-terminal' });
      app.waitFor({ objectName: 'agents-terminal-dock' }, 15000);
      app.waitFor({ objectName: 'code-terminal-output' }, 20000);
      await sleep(1500);
      u.shot('terminal');
      if (app.state().focusedItem?.objectName !== 'code-terminal-output') {
        r?.note('the terminal opens without the keyboard in it: one more click');
        const g = app.find({ objectName: 'code-terminal-output' })[0].geometry;
        u.click('the terminal', phone ? { x: g.x + 80, y: Math.max(g.y, 120) + 40 } : { objectName: 'code-terminal-output' });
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
      u.click('"Terminal" again (closes it)', { objectName: phone ? 'agents-mobile-terminal-btn' : 'agents-toggle-terminal' });
      app.waitGone({ objectName: 'agents-terminal-dock' });
      app.idle();

      scene('agent-switch');
      if (phone) {
        u.click("the thread's name at the top (opens the threads)", { objectName: 'agents-mobile-threads-btn' });
        app.waitFor({ objectName: 'agents-mobile-threads-sheet' });
        app.idle();
        u.shot('threads');
      }
      const list = app.find({ objectName: phone ? 'agents-mobile-threads-sheet' : 'agents-unified-sidebar' })[0]?.handle;
      const threadRows = app.find({ type: 'button', withinHandle: list }, { limit: 100 })
        .filter((i) => (i.objectName ?? '').startsWith('agents-thread-row-'));
      const codingThread = threadRows.find((i) => !(i.text ?? '').includes(PROMPT2));
      const codingTitle = (codingThread?.text ?? '').includes('Add tablespoons') ? PROMPT : 'New thread';
      const row = threadRows.find((i) => (i.text ?? '').includes(PROMPT2))
        ?? app.find({ text: PROMPT2, withinHandle: list }).find((i) => i.onScreen)
        ?? app.find({ text: PROMPT2, withinHandle: list })[0];
      if (!row) throw new Error(`no thread "${PROMPT2}" in the ${phone ? 'list' : 'sidebar'}`);
      u.click(`the thread "${PROMPT2}" ${phone ? 'in the list' : 'in the sidebar'}`, { handle: row.handle });
      app.waitFor({ text: 'rounds to two decimals' }, 15000);
      park(app);
      u.shot('other-thread');

      if (phone) {
        u.click("the thread's name at the top (opens the threads)", { objectName: 'agents-mobile-threads-btn' });
        app.waitFor({ objectName: 'agents-mobile-threads-sheet' });
        app.idle();
      }
      const listBack = app.find({ objectName: phone ? 'agents-mobile-threads-sheet' : 'agents-unified-sidebar' })[0]?.handle;
      const backRow = (codingThread?.objectName && app.find({ objectName: codingThread.objectName, withinHandle: listBack })[0])
        ?? app.find({ text: codingTitle, withinHandle: listBack }).find((i) => i.onScreen)
        ?? app.find({ text: codingTitle, withinHandle: listBack })[0];
      if (!backRow) throw new Error(`no thread "${codingTitle}" in the ${phone ? 'list' : 'sidebar'}`);
      u.click(`the thread "${codingTitle}" ${phone ? 'in the list' : 'in the sidebar'}`, { handle: backRow.handle });
      app.waitFor({ text: 'Tablespoons added' }, 15000);
      park(app);
      u.shot('back');

      for (const s of scenarios) {
        const rec = recs[s.id];
        if (rec?.data.status === 'running') rec.finish('ok');
      }
    } catch (e) {
      anyFailed = true;
      const failedRec = recs[currentId] ?? rec0;
      try { app.screenshot(failedRec.shotFile('error'), { settle: false }); } catch { /* the app is gone */ }
      failedRec.finish('failed', e);
      let passedFailed = false;
      for (const s of scenarios) {
        if (s.id === currentId) { passedFailed = true; continue; }
        const rec = recs[s.id];
        if (rec?.data.status === 'running') {
          rec.finish(!passedFailed && (rec.data.steps.length || rec.data.shots.length) ? 'ok' : 'failed');
        }
      }
      throw e;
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
if (anyFailed) process.exitCode = 1;
