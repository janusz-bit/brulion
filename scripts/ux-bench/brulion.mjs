#!/usr/bin/env node
// brulion.mjs — the Brulion half of the UX benchmark (docs/UX-BENCHMARK.md): every scenario of
// lib/scenarios.mjs played on the real desktop app (Tauri v2), started aside by
// scripts/app-control.sh (its own profile, notebook, Xvfb display and session bus) and driven
// through its remote control (`brulion-cli app …`) with real input, each run from a fresh profile
// with a fresh copy of the sample notebook. (The agent scenarios are not ported yet: "Main" below.)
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
import { existsSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { BrulionApp } from './lib/brulion-app.mjs';
import { Recorder } from './lib/record.mjs';
import { SCENARIOS } from './lib/scenarios.mjs';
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

async function withApp(scenario, { firstRun = false } = {}, body) {
  const extraPath = process.env.UXB_TOOL_PATH ?? '';
  const app = new BrulionApp({ bin: args.bin, cli: args.cli, name: instanceName, size, lang: 'en', touch: phone, extraPath,
    // The machine's language and time zone stay out of the run: English and Warsaw everywhere.
    agentEnv: { SHELL: join(work, 'bench-shell'), TZ: 'Europe/Warsaw', LANG: 'en_US.UTF-8', LC_ALL: 'en_US.UTF-8', LANGUAGE: 'en' } });
  const rec = new Recorder({ out: args.out, app: 'brulion', variant: args.variant, scenario: scenario.id, title: scenario.title });
  let status = 'ok', error = null;
  try {
    const t = await app.start({
      setup: !firstRun,
      // Before the measured start: no update check (no network) and — after the setup's start —
      // the sample notebook instead of the setup's empty one.
      prepare: async (a) => {
        if (!firstRun) a.useNotebook(join(work, 'notebook-pristine', 'Sample'));
        a.editShellState((s) => {
          s.desktop = { ...(s.desktop ?? {}), checkUpdates: false };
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
    await body(app, rec);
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
    // brackets were lost. One step all the same.)
    type(text) {
      rec?.step('type', text, { chars: [...text].length });
      if (!/[[({]/.test(text)) return app.type(text);
      for (const ch of text) app.type(ch);
    },
    shot(name) { app.screenshot(rec.shotFile(name)); },
    // A screenshot of a moment that moves (an answer being written): not waiting for the app to settle.
    shotNow(name) { app.screenshot(rec.shotFile(name), { settle: false }); },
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

// ---- Main -----------------------------------------------------------------------------------------

// The six agent scenarios are not ported to the Tauri app yet (docs/UX-BENCHMARK.md "Agent
// scenarios"): its Agents view starts a project's thread and answers approvals differently from
// the Code mode the earlier rounds drove, and `brulion-cli app chat start --project` makes
// no thread there. They are left out — "–" in the results, never a run that failed.
const notPorted = (s) => s.group === 'agents';
const wanted = SCENARIOS.filter((s) => s.apps.includes('brulion') && (!args.only || args.only.includes(s.id)))
  // (The phone: its own scenario and the first run; the others are judged on the desktop.)
  .filter((s) => phone ? s.id === 'phone' || s.id === 'first-run' || s.group === 'agents' : s.id !== 'phone');
const skipped = wanted.filter(notPorted).map((s) => s.id);
if (skipped.length) console.log(`brulion ${args.variant}: not ported to the Tauri app yet, left out: ${skipped.join(', ')}`);
const runs = wanted.filter((s) => !notPorted(s));
const lastId = runs.at(-1)?.id;
for (const sc of runs) {
  if (!S[sc.id]) continue;
  const t = Date.now();
  await S[sc.id](sc);
  console.log(`brulion ${args.variant} ${sc.id}: ${Math.round((Date.now() - t) / 1000)} s`);
}
if (!existsSync(args.out)) mkdirSync(args.out, { recursive: true });
