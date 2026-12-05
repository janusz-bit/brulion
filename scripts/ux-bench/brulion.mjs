#!/usr/bin/env node
// brulion.mjs — the Brulion half of the UX benchmark (docs/UX-BENCHMARK.md): every scenario of
// lib/scenarios.mjs played on the real app, offscreen, driven through its remote control with real
// input, each in a fresh private home with a fresh copy of the sample notebook (and the sample
// repository for the agent scenarios). Run by run-round.sh inside `nix develop`:
//
//   node scripts/ux-bench/brulion.mjs --work <work> --out <round>/runs --variant desktop-dark-new \
//     [--only id,id] --bin build-clang/src/app/brulion --cli build-clang/src/cli/brulion-cli \
//     --node <node> [--keep]
//
// Variants: desktop-{dark,light}-{new,old} (1440×900) and phone-{dark,light}-{new,old} (412×915,
// touch). Writes <out>/brulion/<variant>/<scenario>/{NN-*.png,result.json}. --keep leaves the app of
// the last scenario running (for exploring; its environment is printed).
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, renameSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { BrulionApp, writeSettings } from './lib/brulion-app.mjs';
import { Recorder } from './lib/record.mjs';
import { NOW, PROMPT, PROMPT2, SCENARIOS } from './lib/scenarios.mjs';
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
const phone = form === 'phone';
const size = phone ? '412x915' : '1440x900';
const work = resolve(args.work);

// ---- One run --------------------------------------------------------------------------------------

async function withApp(scenario, { firstRun = false, route = 'journals', agents = false, extra = [] } = {}, body) {
  const home = join(work, 'homes', `brulion-${args.variant}-${scenario.id}`);
  rmSync(home, { recursive: true, force: true });
  mkdirSync(home, { recursive: true });
  const vault = join(home, 'Sample');
  if (!firstRun) cpSync(join(work, 'notebook-pristine', 'Sample'), vault, { recursive: true });
  const repo = join(home, 'pantry');
  // The theme as the user's setting (ui/themeMode), not --theme: that pins the run's theme, so the
  // theme scenario's toggle would change nothing (round 1's artefact).
  const ini = { updates: { check: false }, ui: { themeMode: theme } };
  if (agents) {
    cpSync(join(work, 'repo-pristine', 'pantry'), repo, { recursive: true });
    ini.ai = { agents: JSON.stringify([{ id: 'bench', name: 'Bench Agent', command: `"${args.node}" "${join(here, 'fake-agent.mjs')}"`, tools: false }]) };
    ini.code = { projects: JSON.stringify({ projects: [{ id: 'pantry', name: 'pantry', path: repo }] }) };
  }
  writeSettings(home, ini);
  const app = new BrulionApp({ bin: args.bin, cli: args.cli, home, extraPath: process.env.UXB_TOOL_PATH ?? '',
    agentEnv: { UXB_AGENT_DELAY_MS: process.env.UXB_AGENT_DELAY_MS ?? '220', SHELL: join(work, 'bench-shell') } });
  const appArgs = ['--size', size, '--locale', 'en', '--now', NOW, ...(phone ? ['--touch'] : []),
    ...(look === 'new' ? ['--new-look'] : []), ...extra];
  if (!firstRun) appArgs.push('--vault', vault, '--route', route);
  const rec = new Recorder({ out: args.out, app: 'brulion', variant: args.variant, scenario: scenario.id, title: scenario.title });
  let status = 'ok', error = null;
  try {
    const t = await app.start(appArgs, { ready: !firstRun });
    rec.timing('controlMs', t.controlMs);
    rec.timing('firstReadyMs', t.readyMs);
    rec.timing('idleMs', t.idleMs);
    // The app's start-up is over before the user's first key: after the notebook opens, the shell
    // builds its other views one after another in the background (ShellRouteView's preloading), and
    // a view built while a palette or dialog is open takes the keyboard focus from it (a Brulion
    // bug, docs/UX-BENCHMARK.md "Round 1"). The scenarios start once that is over, so they measure
    // the settled app; the time it takes is recorded.
    if (!firstRun) {
      const routeView = app.find({ type: 'ShellRouteView' }, { includeHidden: true })[0];
      const t1 = Date.now();
      while (routeView && Date.now() - t1 < 40000) {
        const r = app.run(['inspect', routeView.handle, '--depth', '0', '--properties'], { allowFail: true });
        const props = r.result?.root?.properties ?? {};
        if (props._preloaded || props.preloadAllowed === false) break;
        await sleep(250);
      }
      rec.timing('viewsBuiltMs', t.idleMs + (Date.now() - t1));
    }
    await sleep(800);
    app.idle();
    await body(app, rec, { vault, repo, home });
  } catch (e) {
    status = 'failed';
    error = e;
    try { app.screenshot(rec.shotFile('error')); } catch { /* the app is gone */ }
    console.error(`brulion ${args.variant} ${scenario.id}: ${e.message}`);
  } finally {
    rec.finish(status, error);
    if (args.keep && scenario.id === lastId) {
      console.log(`kept: XDG_RUNTIME_DIR=${app.runtime} HOME=${home} (pid ${app.child?.pid})`);
    } else {
      await app.stop();
    }
  }
}

// The pointer off the rail (a pointer resting on it expands it over the sidebar, as a real user's
// mouse would move on): a click on the status bar's empty middle. Not a user step.
function park(app) {
  if (phone) return;
  app.click({ x: 720, y: 886 });
  app.idle();
}

// The point at the end of an item's text (its last line's right end): a click there puts the caret
// after the last character, as Obsidian's click at a line's end does. A block's text item is as
// wide as the column, so its last line's right end is empty space or the right half of the last
// glyph when the line is full: 2 px inside the edge (6 px could land on a final "." and put the
// caret before it — round 1's artefact; a click right of the item starts no editing at all).
function endOf(app, t) {
  const item = app.find(t).find((i) => i.onScreen) ?? app.find(t)[0];
  if (!item) throw new Error(`no item ${JSON.stringify(t)}`);
  const g = item.geometry;
  return { x: g.x + g.width - 2, y: g.y + g.height - 9 };
}

// A screenshot with the caret shown when a block is being edited: the caret blinks (about half a
// second on, half off), and a shot in its off phase looked like an edit without a caret (round 6's
// first phone run; judges marked "no visible caret"). A second shot half a blink later; when the two
// differ, the one whose differing area holds more contrast (the drawn caret) is kept. Needs
// ImageMagick (UXB_MAGICK, set by run-round.sh); without it a plain shot.
function caretShot(app, file) {
  app.screenshot(file);
  const magick = process.env.UXB_MAGICK;
  if (!magick || !app.state().editing) return;
  const other = file.replace(/\.png$/, '.other.png');
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 530);
  app.screenshot(other, { settle: false });
  const mk = (a) => spawnSync(magick, a, { encoding: 'utf8' });
  const box = mk([file, other, '-compose', 'difference', '-composite', '-trim', '-format', '%@', 'info:']).stdout.trim();
  if (/^\d+x\d+\+\d+\+\d+$/.test(box) && !/^1x1\+0\+0$/.test(box)) {
    const sd = (f) => Number(mk([f, '-crop', box, '+repage', '-format', '%[fx:standard_deviation]', 'info:']).stdout);
    if (sd(other) > sd(file)) { renameSync(other, file); return; }
  }
  rmSync(other, { force: true });
}

// Recorded user actions on an app.
function user(app, rec) {
  const pointer = phone ? 'tap' : 'click';
  return {
    click(what, t, o) { rec?.step(pointer, what); return app.click(t, o); },
    clickEnd(what, t) {
      rec?.step(pointer, what);
      const r = app.click(endOf(app, t));
      // The caret must be at the end: a scenario that would type into the middle of a text stops.
      // (Since round 2 the end of a block with a block id is before its ` ^id`.)
      const e = app.state().editing;
      const end = e ? e.text.replace(/\s+\^[A-Za-z0-9-]+\s*$/, '').length : 0;
      if (e && e.cursorPosition !== e.text.length && e.cursorPosition !== end) throw new Error(`the click at the end of ${what} put the caret at ${e.cursorPosition} of ${e.text.length}`);
      return r;
    },
    longPress(what, t, ms) { rec?.step('tap', `${what} (long press)`); return app.longPress(t, ms); },
    key(seq, n = 1) { for (let i = 0; i < n; ++i) { rec?.step('key', seq); app.key(seq); } },
    type(text) { rec?.step('type', text, { chars: [...text].length }); return app.type(text); },
    shot(name) { caretShot(app, rec.shotFile(name)); },
    // A screenshot of a moment that moves (an answer being written): not waiting for the app to settle.
    shotNow(name) { app.screenshot(rec.shotFile(name), { settle: false }); },
    idle(ms) { app.idle(ms); },
  };
}

// ---- Scenarios ------------------------------------------------------------------------------------

const S = {};

S['first-run'] = (sc) => withApp(sc, { firstRun: true }, async (app, rec) => {
  const u = user(app, rec);
  u.shot('intro-language');
  u.click('Continue (language)', { text: 'Continue', type: 'BButton' });
  u.shot('intro-look');
  u.click('Continue (look)', { text: 'Continue', type: 'BButton' });
  u.click('Continue (permissions)', { text: 'Continue', type: 'BButton' });
  u.shot('intro-notes');
  // Since round 3 the intro's last step opens the suggested folder itself ("Start writing", the
  // desktop): no second welcome screen; round 2's "Choose a notebook" led to the start screen.
  if (app.find({ text: 'Start writing', type: 'BButton' }).some((i) => i.onScreen)) {
    u.click('Start writing (the suggested folder)', { text: 'Start writing', type: 'BButton' });
  } else {
    u.click('Choose a notebook', { text: 'Choose a notebook', type: 'BButton' });
    u.shot('start-screen');
    u.click('Open notebook (the suggested folder)', { text: 'Open notebook', exact: true, type: 'BButton' });
  }
  // (The notebook opens on its journals, or — "Start writing" — on today's journal.)
  for (let t = Date.now(); Date.now() - t < 20000;) {
    const st = app.state();
    if (st.ready && ['journals', 'journal'].includes(st.currentRoute?.view)) break;
    app.idle(500);
  }
  u.shot('empty-journal');
  startWriting(app, rec, u, "today's journal", () => {}, { text: "What's on today" });
  u.type('My first note');
  u.shot('typing');
});

S['open-edit'] = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.shot('start');
  u.click('the folder Projects in the sidebar', { text: 'Projects', exact: true, type: 'BListItem' });
  u.click('the note Home renovation in the sidebar', { text: 'Home renovation', exact: true, type: 'BListItem' });
  app.waitRoute({ view: 'page', path: 'Projects/Home renovation.md' });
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
  // Collapsing: the fold arrow beside "Dinner idea" (shown while the pointer is over the block: the
  // click's move shows it), else the block's fold key.
  const dinner = app.find({ text: 'Dinner idea' }).find((i) => i.onScreen);
  const arrow = dinner && app.find({ type: 'BlockPartFoldArrow' }, { includeHidden: true, limit: 200 })
    .find((a) => Math.abs((a.geometry.y + a.geometry.height / 2) - (dinner.geometry.y + Math.min(dinner.geometry.height, 30) / 2)) < 14
      && a.geometry.x < dinner.geometry.x);
  const collapsedBefore = app.find({ text: 'or a salad' }).some((i) => i.onScreen);
  if (arrow) {
    u.click('the fold arrow of "Dinner idea" (on hover)', { x: arrow.geometry.x + arrow.geometry.width / 2, y: arrow.geometry.y + arrow.geometry.height / 2 });
    app.idle();
  }
  if (!arrow || (collapsedBefore && app.find({ text: 'or a salad' }).some((i) => i.onScreen))) {
    if (arrow) rec.note('the fold arrow did not fold the block; the fold key instead');
    u.click('the item "Dinner idea"', { text: 'Dinner idea' });
    u.key('Ctrl+.');
    u.key('Escape');
  }
  // The pointer off the arrow before the shot (not counted): since round 6 the arrow names itself
  // and its key in a tooltip while the mouse rests on it, which covered the line above (round 6's
  // first run) — a user moves on after the click.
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
  // Following the link: the caret into it, then the editor's "follow the link at the caret" key
  // (the same keys in Obsidian: Alt+Enter).
  u.key('Left');
  u.key('Alt+Return');
  app.idle();
  u.shot('after-click');
  if (app.state().currentRoute?.path !== 'Recipes.md') throw new Error('the link did not open Recipes');
  u.key('Ctrl+\\'); // the side panel: outline, links, …
  // The pointer off the panel before the shot (not counted): step 1's click at the end of "Quick
  // notes…" rests where the Context panel opens, over its last backlink, whose hover fill a judge
  // read as a stray selection (round 6; the same in round 5).
  park(app);
  u.shot('backlinks');
});

S.daily = (sc) => withApp(sc, { route: JSON.stringify({ view: 'page', path: 'Recipes.md' }) }, async (app, rec) => {
  const u = user(app, rec);
  u.shot('start-recipes');
  u.key('Ctrl+J');
  app.waitRoute('journal');
  u.shot('journal');
  // Since round 2 Ctrl+J puts the caret at the end of today's last item: a user presses Enter at
  // once (clicking the end again would count a step nobody needs — round 2's artefact).
  const e = app.state().editing;
  if (e && /^Quick notes/.test(e.text) && e.cursorPosition === e.text.length) rec.note("Ctrl+J puts the caret at the end of today's last item");
  else u.clickEnd('the end of the last item of today', { text: 'Quick notes (Ctrl+Shift+N' });
  u.key('Return');
  u.type('Call the plumber at 5 pm');
  u.shot('typed');
});

S.switcher = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+O');
  u.type('span');
  u.shot('switcher');
  app.idle();
  u.key('Return');
  app.waitRoute({ view: 'page', path: 'Learning/Spanish.md' });
  u.shot('spanish');
});

S.search = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+Shift+F');
  u.type('paint');
  app.idle();
  u.shot('results');
  u.click('the first result (Home renovation)', { text: 'Paint (gallon)' });
  app.idle();
  u.shot('opened');
});

S.palette = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+K');
  u.shot('palette');
  // Since round 3 the palette takes the name with the command ("new page Ideas": one Enter makes
  // and opens the page, the caret in it); the round-2 flow (the name typed after) was 5 steps.
  u.type('new page Ideas');
  u.shot('filtered');
  u.key('Return');
  app.idle();
  u.shot('created');
});

S.tasks = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.click('Tasks in the rail', { objectName: 'sidebarNav_tasks' });
  app.waitRoute('tasks');
  park(app);
  u.shot('tasks');
  u.click('Calendar in the rail', { objectName: 'sidebarNav_calendar' });
  app.waitRoute('calendar');
  park(app);
  u.shot('calendar');
});

S.settings = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.key('Ctrl+,');
  app.waitRoute('settings');
  u.shot('settings');
  // Since round 4 Settings open on Appearance (the section shown last, at first Appearance): no
  // click, and no second shot of the same screen (round 4's first run shot it twice).
  if (app.find({ text: 'Text size' }).some((i) => i.onScreen)) {
    rec.note('Settings open on Appearance: no click needed');
  } else {
    u.click('Appearance', { text: 'Appearance', exact: true });
    u.shot('appearance');
  }
  u.click('Text size: Large', { text: 'Large', exact: true });
  u.shot('larger');
});

S.theme = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.shot('dark');
  u.key('Ctrl+K');
  u.type('theme');
  u.shot('palette-theme');
  // A user who finds no theme command under "theme" tries "dark" (round 1's "Toggle dark mode";
  // since round 2 "Switch to light theme").
  if (![{ text: 'dark mode' }, { text: 'light theme' }, { text: 'dark theme' }].some((q) => app.find(q).some((i) => i.onScreen))) {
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
  startWriting(app, rec, u, 'the new page', () => u.key('Return'), { text: 'Start writing', exact: true });
  u.type('Milk');
  u.key('Return');
  u.type('Bread');
  u.shot('groceries');
  u.key('Ctrl+J');
  app.waitRoute('journal');
  u.shot('journal-focus');
  startWriting(app, rec, u, "today's journal", () => u.key('Return'), { text: 'Quick notes (Ctrl+Shift+N' }, true);
  u.type('See [[Groc');
  u.key('Return');
  u.shot('linked');
  u.key('Left');
  u.key('Alt+Return');
  app.idle();
  u.shot('followed');
});

// Starts typing with the keyboard (`tryKeys`), else — a keyboard dead end, noted — with the one click
// a user would need on `fallback` (then End and Return when `newLine`: a new block after it).
function startWriting(app, rec, u, where, tryKeys, fallback, newLine = false) {
  // The caret already there (since round 2): a user types at once — after Return for a new line.
  app.idle();
  if (app.state().editing) {
    rec.note(`the caret is ready in ${where}`);
    if (newLine) u.key('Return');
    return;
  }
  tryKeys();
  app.idle();
  if (app.state().editing) return;
  rec.note(`keyboard dead end: no key starts writing in ${where}; one click instead`);
  if (newLine) { u.clickEnd(`the end of ${fallback.text} (mouse: no keyboard way)`, fallback); u.key('Return'); }
  else u.click(`${fallback.text} (mouse: no keyboard way)`, fallback);
}

// The agent scenarios are one session: each scenario's recorder takes its part of the flow.
async function agents(scenarios) {
  const sc = scenarios[0];
  await withApp(sc, { agents: true }, async (app, rec0, { repo }) => {
    // Setup (not counted): a second thread to switch to, answered already.
    const second = app.chat(['start', PROMPT2, '--project', 'pantry', '--partner', 'acp:bench', '--wait', '--timeout', '60000']);
    if (!second.ok) throw new Error(`the second thread: ${JSON.stringify(second).slice(0, 600)}`);
    const recs = { [sc.id]: rec0 };
    for (const other of scenarios.slice(1))
      recs[other.id] = new Recorder({ out: args.out, app: 'brulion', variant: args.variant, scenario: other.id, title: other.title });
    const R = (id) => recs[id] ?? null;
    try {
      let u = user(app, R('agent-start'));
      u.shot('start');
      // The phone has no rail: its bottom bar's Agents (the new look's pill). The new look's rail has
      // Agenci; the old look switches to Code mode with the rail's top button.
      if (phone) u.click('Agents in the bottom bar', { objectName: 'bottomNav_code' });
      else if (app.find({ objectName: 'railAgents' }).some((i) => i.onScreen)) u.click('Agents in the rail', { objectName: 'railAgents' });
      else u.click('the Code mode switch at the top of the rail', { objectName: 'modeSwitch' });
      park(app);
      u.shot('agents');
      // Since round 2 Agents opens the last project's new thread (the field taking the keyboard): a
      // user already there types at once (a "+" click would count a step nobody needs — round 2's
      // artefact).
      // (Its route is plain {view: "code"}: the view picks the thread; what shows is a new thread's
      // empty state under the project's breadcrumb.)
      const onScreen = (t) => app.find(t).some((i) => i.onScreen);
      const chip = app.find({ objectName: 'codeProjectChip' }).find((i) => i.onScreen);
      if (chip?.text === 'pantry' && onScreen({ text: 'What should the agent do?' })) {
        rec0.note('Agents opens a new thread in pantry');
      } else {
        if (phone) {
          // The phone opens a new conversation; where it goes is the chip at its top (Notes, a project).
          u.click('the "Notes" chip (where the conversation goes)', { objectName: 'codeProjectChip' });
          u.click('pantry in its menu', { text: 'pantry', exact: true, type: 'BMenuItem' });
        } else {
          u.click('"+" (new thread) of the project pantry', { objectName: 'codeNewThread_pantry' });
        }
        park(app);
        u.shot('new-thread');
      }
      const focusedNow = app.state().focusedItem;
      if (!/TextEdit|TextArea|TextField/.test(focusedNow?.type ?? '')) {
        rec0.note(`the ${phone ? 'phone' : 'app'} opens the new thread without the keyboard in its field (the focus: ${focusedNow?.type ?? 'none'} ${focusedNow?.objectName ?? ''}): one more tap`);
        u.click('the message field', { objectName: 'chatInput' });
      }
      u.type(PROMPT);
      u.shot('composer');
      if (phone) u.click('Send', { objectName: 'chatSend' });
      else u.key('Return');
      await sleep(900);
      u = user(app, R('agent-stream'));
      u.shotNow('working');
      app.waitFor({ text: 'Allow once', exact: true, type: 'BButton' }, 30000);
      u = user(app, R('agent-approve'));
      u.shot('approval');
      u.click('Allow once', { text: 'Allow once', exact: true, type: 'BButton' });
      await sleep(1600);
      u = user(app, R('agent-stream'));
      u.shotNow('answer-streaming');
      app.waitFor({ text: 'All tests pass' }, 40000);
      await sleep(800);
      u.shot('answer-done');
      u = user(app, R('agent-diff'));
      // (The phone: the changes behind the header's toggle, in the thread's place.)
      if (phone) u.click('the Changes toggle in the header', { objectName: 'codeChangesToggle' });
      u.shot('changes-panel');
      // (Since round 4 a turn that changed one file shows its diff at once: no click — round 3's gap 1.)
      if (app.find({ objectName: 'gitDiffPath' }).some((i) => i.onScreen && /units\.py$/.test(i.text ?? ''))) {
        R('agent-diff')?.note('the turn changed one file: the panel shows its diff at once');
      } else {
        u.click('the changed file units.py in the Changes panel', { text: 'units.py', exact: true });
        park(app);
        u.shot('diff');
      }
      if (phone) { u.click('the Changes toggle again (back to the thread)', { objectName: 'codeChangesToggle' }); app.idle(); }
      u = user(app, R('agent-terminal'));
      if (phone) u.click('the terminal toggle in the header', { objectName: 'codeTerminalToggle' });
      else u.key('Ctrl+J');
      await sleep(1500);
      u.shot('terminal');
      if (phone && !/Terminal/.test(app.state().focusedItem?.type ?? '')) {
        R('agent-terminal')?.note('the phone opens the terminal without the keyboard in it: one more tap');
        u.click('the terminal', { objectName: 'terminalPanes' });
      }
      u.type('git status');
      u.key('Return');
      await sleep(1500);
      u.shot('git-status');
      if (phone) u.click('the terminal toggle (closes it)', { objectName: 'codeTerminalToggle' });
      else u.key('Ctrl+J');
      u = user(app, R('agent-switch'));
      if (phone) {
        // (The phone: its threads are in the drawer, under the notebook's mark.)
        u.click('the notebook\'s mark (opens the drawer with the threads)', { objectName: 'topBarMenu' });
        app.idle();
        u.shot('threads');
      }
      u.click(`the thread "Explain the converter" ${phone ? 'in the list' : 'in the sidebar'}`, { text: 'Explain the converter' });
      park(app);
      u.shot('other-thread');
      if (phone) { u.click('the notebook\'s mark (the drawer)', { objectName: 'topBarMenu' }); app.idle(); }
      u.click(`the thread "Add tablespoons…" ${phone ? 'in the list' : 'in the sidebar'}`, { text: 'Add tablespoons' });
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

S.phone = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  u.shot('home');
  u.click('the notebook\'s mark (opens the drawer)', { objectName: 'topBarMenu' });
  u.shot('drawer');
  u.click('Projects', { text: 'Projects', exact: true, type: 'BListItem' });
  u.click('Home renovation', { text: 'Home renovation', exact: true, type: 'BListItem' });
  app.idle();
  u.shot('note');
  u.clickEnd('the end of the first item', { text: 'The total budget' });
  u.type(' Paint is ordered.');
  u.shot('editing');
  // A phone has no Escape key (rounds 1–5 pressed it, counted, and a judge marked "leaving editing
  // needs Escape, which a phone keyboard lacks"): the bottom bar stays under the editing toolbar,
  // so the user taps Search at once; a second tap is counted only when the first just ends editing.
  u.click('Search in the bottom bar', { text: 'Search', exact: true });
  app.idle();
  if (app.state().currentRoute?.view !== 'search') {
    rec.note('the first tap on Search only ends editing: a second tap');
    u.click('Search in the bottom bar again', { text: 'Search', exact: true });
    app.idle();
  }
  // (The field is a BSearchField holding a BTextField: either may report the focus.)
  if (!/^B(Text|Search)Field$/.test(app.state().focusedItem?.type ?? '')) {
    rec.note('Search opens without the keyboard in its field: one more tap');
    u.click('the search field', { type: 'BTextField' });
  }
  u.type('paint');
  app.idle();
  u.shot('search');
});

// ---- Main -----------------------------------------------------------------------------------------

const wanted = SCENARIOS.filter((s) => s.apps.includes('brulion') && (!args.only || args.only.includes(s.id)))
  // (The phone: its own scenario, the first run and the agents' thread — shot for comparison, the
  // agent scenarios are judged on the desktop.)
  .filter((s) => phone ? s.id === 'phone' || s.id === 'first-run' || s.group === 'agents' : s.id !== 'phone');
const lastId = wanted.at(-1)?.id;
const agentScenarios = wanted.filter((s) => s.group === 'agents');
for (const sc of wanted) {
  if (sc.group === 'agents') {
    if (sc === agentScenarios[0]) await agents(agentScenarios);
    continue;
  }
  if (!S[sc.id]) continue;
  const t = Date.now();
  await S[sc.id](sc);
  console.log(`brulion ${args.variant} ${sc.id}: ${Math.round((Date.now() - t) / 1000)} s`);
}
if (!existsSync(args.out)) mkdirSync(args.out, { recursive: true });
