#!/usr/bin/env node
// obsidian.mjs — the Obsidian half of the UX benchmark (docs/UX-BENCHMARK.md): the notes scenarios of
// lib/scenarios.mjs on the real Obsidian (nixpkgs' build, its core plugins only — no community
// plugin), each in a fresh private profile with a fresh copy of the sample notebook as plain
// Markdown, on its own Xvfb display, driven with real input over the DevTools protocol. Run by
// run-round.sh:
//
//   node scripts/ux-bench/obsidian.mjs --work <work> --out <round>/runs --variant desktop-dark \
//     --obsidian <bin/obsidian> --xvfb-run <bin/xvfb-run> [--only id,id]
//
// Variants: desktop-{dark,light} (1440×900), phone-{dark,light} (412×915, touch, Obsidian's own
// mobile layout through its EmulateMobile switch). Writes <out>/obsidian/<variant>/<scenario>/.
import { cpSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { ObsidianApp } from './lib/obsidian-app.mjs';
import { Recorder } from './lib/record.mjs';
import { NOW, SCENARIOS } from './lib/scenarios.mjs';
import { sleep } from './lib/cdp.mjs';

function parseArgs(argv) {
  const a = { variant: 'desktop-dark', only: null };
  for (let i = 0; i < argv.length; ++i) {
    const k = argv[i].replace(/^--/, '');
    if (k === 'only') a.only = argv[++i].split(',').filter(Boolean);
    else a[k.replace(/-(\w)/g, (_, c) => c.toUpperCase())] = argv[++i];
  }
  for (const k of ['work', 'out', 'obsidian', 'xvfbRun']) if (!a[k]) throw new Error(`--${k} is required`);
  return a;
}

const args = parseArgs(process.argv.slice(2));
const [form, theme] = args.variant.split('-');
const phone = form === 'phone';
const work = resolve(args.work);
const [W, H] = phone ? [412, 915] : [1440, 900];

async function withApp(sc, { firstRun = false, open = 'daily' } = {}, body) {
  const base = join(work, 'homes', `obsidian-${args.variant}-${sc.id}`);
  rmSync(base, { recursive: true, force: true });
  mkdirSync(base, { recursive: true });
  const vault = join(base, 'Sample');
  if (!firstRun) {
    cpSync(join(work, 'notebook-obsidian', 'Sample'), vault, { recursive: true });
    // The base colour scheme of the variant, read at start (Obsidian's own default: adapt to the system).
    writeFileSync(join(vault, '.obsidian', 'appearance.json'), JSON.stringify({ theme: theme === 'dark' ? 'obsidian' : 'moonstone' }));
  }
  const app = new ObsidianApp({ obsidian: args.obsidian, xvfbRun: args.xvfbRun, profile: join(base, 'profile'),
    vault: firstRun ? null : vault, now: NOW, width: W, height: H, touch: phone });
  const rec = new Recorder({ out: args.out, app: 'obsidian', variant: args.variant, scenario: sc.id, title: sc.title });
  let status = 'ok', error = null;
  try {
    const t = await app.start();
    for (const [k, v] of Object.entries(t)) rec.timing(k, v);
    if (!firstRun) {
      await app.setTheme(theme);
      // The starting point (not counted): today's daily note, as Brulion starts on today's journal,
      // or another note.
      if (open === 'daily') await app.page.evaluate("app.commands.executeCommandById('daily-notes'); await new Promise(r => setTimeout(r, 800));");
      else if (open) await app.page.evaluate(`const f = app.vault.getAbstractFileByPath(${JSON.stringify(open)});
        await app.workspace.getLeaf(false).openFile(f, {active: true}); await new Promise(r => setTimeout(r, 500));`);
      await app.page.evaluate('document.activeElement?.blur?.();');
      await app.page.parkPointer();
      await app.page.settle();
    }
    await body(app, rec, { vault, base });
  } catch (e) {
    status = 'failed';
    error = e;
    try { await app.screenshot(rec.shotFile('error')); } catch { /* gone */ }
    console.error(`obsidian ${args.variant} ${sc.id}: ${e.message}`);
  } finally {
    rec.finish(status, error);
    await app.stop();
  }
}

function user(app, rec) {
  const p = app.page;
  const pointer = phone ? 'tap' : 'click';
  return {
    async click(what, t, o) { rec?.step(pointer, what); const b = await p.click(t, o); await p.settle(200, 3000); return b; },
    // A click at the right end of an editor line: the caret lands after its last character.
    async clickLineEnd(what, text) {
      rec?.step(pointer, what);
      const b = await p.waitFor({ text, selector: '.cm-line' });
      // The right end of its last visual line (a long line wraps).
      await p.click({ x: Math.min(b.x + b.w - 6, W - 10), y: b.y + b.h - Math.min(9, b.h / 2) });
      await p.settle(200, 3000);
    },
    async key(chord, n = 1) { for (let i = 0; i < n; ++i) { rec?.step('key', chord); await p.key(chord); } await p.settle(200, 3000); },
    async type(text) { rec?.step('type', text, { chars: [...text].length }); await p.typeKeys(text); await p.settle(200, 3000); },
    async shot(name) { await p.parkPointer(); await app.screenshot(rec.shotFile(name)); },
  };
}

const S = {};

S['first-run'] = (sc) => withApp(sc, { firstRun: true }, async (app, rec, { base }) => {
  const u = user(app, rec);
  const p = app.page;
  await u.shot('vault-chooser');
  await u.click('Create (a new vault)', { text: 'Create', exact: true, selector: 'button' });
  await u.shot('create-vault');
  await u.type('My notes');
  // The location comes from the system's folder dialog, which the bench cannot drive: its steps are
  // counted as a user's least (Browse, pick the folder, confirm) and the vault is then opened as the
  // dialog would have, in a new Obsidian window.
  rec.step(phone ? 'tap' : 'click', 'Browse (the location)');
  rec.step('click', 'the folder in the system dialog (estimated)', { estimated: true });
  rec.step('click', 'Open in the system dialog (estimated)', { estimated: true });
  rec.step('click', 'Create');
  rec.note('Obsidian asks for the vault\'s location through the system folder dialog (3 steps estimated, not driven)');
  await app.stop();
  const vault = join(base, 'My notes');
  mkdirSync(join(vault, '.obsidian'), { recursive: true });
  writeFileSync(join(vault, '.obsidian', 'appearance.json'), JSON.stringify({ theme: theme === 'dark' ? 'obsidian' : 'moonstone' }));
  const second = new ObsidianApp({ obsidian: args.obsidian, xvfbRun: args.xvfbRun, profile: join(base, 'profile2'),
    vault, now: NOW, width: W, height: H, touch: phone });
  app.child = null;
  try {
    const t = await second.start();
    rec.timing('vaultReadyMs', t.readyMs);
    await second.setTheme(theme);
    const u2 = user(second, rec);
    await u2.shot('empty-vault');
    await u2.click('New note (Ctrl+N)', { text: 'New note', selector: '.empty-state-action, button, div' });
    await u2.key('Enter');
    await u2.type('My first note');
    await u2.shot('typing');
  } finally {
    await second.stop();
  }
});

S['open-edit'] = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.shot('start');
  await u.click('the folder Projects in the file explorer', { text: 'Projects', exact: true, selector: '.nav-folder-title' });
  await u.click('the note Home renovation in the file explorer', { text: 'Home renovation', exact: true, selector: '.nav-file-title' });
  await u.shot('note-open');
  await u.clickLineEnd('the end of the first item, "The total budget…"', 'The total budget');
  await u.type(' Paint is ordered.');
  await u.shot('editing');
});

S.outline = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  const p = app.page;
  await u.shot('journal');
  await u.clickLineEnd('the end of the sub-item "or tomato soup…"', 'or tomato soup');
  await u.key('Enter');
  await u.type('or a salad');
  await u.shot('new-sub-item');
  // "Move line up" has no default key in Obsidian: the palette.
  const swap = await app.hotkey('editor:swap-line-up');
  if (swap) await u.key(swap);
  else {
    rec.note('Obsidian has no default key for "Move line up": through the palette');
    await u.key('Ctrl+P');
    await u.type('move line up');
    await u.key('Enter');
  }
  await u.shot('moved-up');
  // Collapsing "Dinner idea": its fold arrow, shown on hover in the gutter beside the line.
  const line = await p.waitFor({ text: 'Dinner idea', selector: '.cm-line' });
  await p.hover({ x: line.x + 20, y: line.y + line.h / 2 });
  const arrow = await p.evaluate(`const line = [...document.querySelectorAll('.cm-line')].find(l => l.innerText.includes('Dinner idea'));
    const r = line.getBoundingClientRect();
    const a = [...document.querySelectorAll('.cm-fold-indicator, .collapse-indicator')].map(e => e.getBoundingClientRect())
      .find(b => b.width > 0 && Math.abs((b.top + b.bottom) / 2 - (r.top + r.bottom) / 2) < r.height / 2 + 2);
    return a ? {x: a.left + a.width / 2, y: a.top + a.height / 2} : null;`);
  if (arrow) await u.click('the fold arrow of "Dinner idea" (on hover)', arrow);
  else {
    await u.clickLineEnd('the line "Dinner idea"', 'Dinner idea');
    await u.key('Ctrl+P');
    await u.type('toggle fold');
    await u.key('Enter');
  }
  await u.shot('collapsed');
});

S['link-backlinks'] = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.clickLineEnd('the end of the last item, "Quick notes…"', 'Quick notes (Ctrl+Shift+N');
  await u.key('Enter');
  await u.type('Shopping for [[Rec');
  await u.shot('link-suggestions');
  await u.key('Enter');
  await u.shot('link-inserted');
  await u.key('ArrowLeft');
  await u.key('Alt+Enter');
  await sleep(500);
  await u.shot('after-follow');
  const title = await app.page.evaluate('return app.workspace.getActiveFile()?.basename ?? null;');
  if (title !== 'Recipes') throw new Error(`the link opened ${title}, not Recipes`);
  await u.click('Expand the right sidebar', { css: '.sidebar-toggle-button.mod-right' });
  const backlinksShown = await app.page.evaluate("return !!app.workspace.getLeavesOfType('backlink').find(l => l.view.containerEl.isShown?.());");
  if (!backlinksShown) await u.click('the Backlinks tab', { css: '.workspace-tab-header[aria-label="Backlinks"], .workspace-tab-header[data-type="backlink"]' });
  await u.shot('backlinks');
});

S.daily = (sc) => withApp(sc, { open: 'Recipes.md' }, async (app, rec) => {
  const u = user(app, rec);
  await u.shot('start-recipes');
  await u.click('"Open today\'s daily note" in the ribbon', { css: '.side-dock-ribbon-action[aria-label="Open today\'s daily note"]' });
  await u.shot('journal');
  await u.clickLineEnd('the end of the last item of today', 'Quick notes (Ctrl+Shift+N');
  await u.key('Enter');
  await u.type('Call the plumber at 5 pm');
  await u.shot('typed');
});

S.switcher = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.key('Ctrl+O');
  await u.type('span');
  await u.shot('switcher');
  await u.key('Enter');
  await sleep(400);
  const title = await app.page.evaluate('return app.workspace.getActiveFile()?.basename ?? null;');
  if (title !== 'Spanish') throw new Error(`the switcher opened ${title}`);
  await u.shot('spanish');
});

S.search = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.key('Ctrl+Shift+F');
  await u.type('paint');
  await sleep(800);
  await u.shot('results');
  await u.click('the result in Home renovation', { text: 'Paint (gallon)', selector: '.search-result-file-match' });
  await sleep(400);
  await u.shot('opened');
});

S.palette = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.key('Ctrl+P');
  await u.shot('palette');
  await u.type('new note');
  await u.shot('filtered');
  await u.key('Enter');
  await u.shot('new-note');
  await u.type('Ideas');
  await u.key('Enter');
  await u.shot('created');
});

S.tasks = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  // Obsidian's core has no task list nor calendar: the closest core way to see open tasks is the
  // search operator task-todo.
  rec.note('Obsidian\'s core has no task view and no calendar: open tasks through search (task-todo:), no calendar');
  await u.key('Ctrl+Shift+F');
  await u.type('task-todo:""');
  await u.key('Enter');
  await sleep(800);
  await u.shot('open-tasks');
});

S.settings = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  const p = app.page;
  // Obsidian 1.15 opens its settings in a window of their own on desktops: in the main window
  // (its settings modal) for one picture of the same size as the others.
  await p.evaluate('if (typeof app.setting.shouldUsePopout === "function") app.setting.shouldUsePopout = () => false;');
  await u.key('Ctrl+,');
  await u.shot('settings');
  await u.click('Appearance', { text: 'Appearance', exact: true, selector: '.vertical-tab-nav-item' });
  await u.shot('appearance');
  const slider = await p.waitFor({ css: '.setting-item input[type=range]' });
  await u.click('the font size slider, two steps right', { x: slider.x + slider.w * 0.62, y: slider.y + slider.h / 2 });
  await u.shot('larger');
});

S.theme = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.shot('dark');
  await u.key('Ctrl+P');
  await u.type('theme');
  await u.shot('palette-theme');
  // A command that switches light and dark among the first results (a community-theme picker does not).
  const found = await app.page.evaluate("return [...document.querySelectorAll('.suggestion-item')].slice(0, 3).some(e => /dark|light/i.test(e.innerText));");
  if (!found) {
    rec.note('the palette shows no theme command for "theme"; the user tries "dark"');
    await u.key('Ctrl+A');
    await u.type('dark');
    await u.shot('palette-dark');
  }
  await u.key('Enter');
  await sleep(400);
  await u.shot('light');
});

S.keyboard = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.key('Tab');
  await u.key('Tab');
  await u.key('Tab');
  await u.shot('focus-ring');
  await u.key('Escape');
  await u.key('Ctrl+N');
  await u.shot('new-note');
  await u.type('Groceries');
  await u.key('Enter');
  await u.type('- Milk');
  await u.key('Enter');
  await u.type('Bread');
  await u.shot('groceries');
  // Today's daily note has no default key: the palette.
  await u.key('Ctrl+P');
  await u.type('daily');
  await u.key('Enter');
  await u.shot('journal-focus');
  await u.key('Ctrl+End');
  await u.key('Enter');
  await u.type('See [[Groc');
  await u.key('Enter');
  await u.shot('linked');
  await u.key('ArrowLeft');
  await u.key('Alt+Enter');
  await sleep(400);
  await u.shot('followed');
});

S.phone = (sc) => withApp(sc, {}, async (app, rec) => {
  const u = user(app, rec);
  await u.shot('home');
  await u.click('the sidebar (files) button', { css: '.mod-left-split-toggle' });
  await u.shot('drawer');
  await u.click('Projects', { text: 'Projects', exact: true, selector: '.nav-folder-title' });
  await u.click('Home renovation', { text: 'Home renovation', exact: true, selector: '.nav-file-title' });
  await u.shot('note');
  await u.clickLineEnd('the end of the first item', 'The total budget');
  await u.type(' Paint is ordered.');
  await u.shot('editing');
  // Search: the bottom toolbar's magnifier (Obsidian's phone layout puts its quick switcher there),
  // hidden while a note is edited (the editing toolbar takes its place): a tap outside the text first.
  if (!(await app.page.box({ css: '.mobile-navbar-action-quick-switcher' }))) {
    await u.click('outside the text (ends editing)', { x: W / 2, y: 60 });
  }
  await u.click('the magnifier in the bottom bar', { css: '.mobile-navbar-action-quick-switcher' });
  await u.type('paint');
  await sleep(800);
  await u.shot('search');
});

const wanted = SCENARIOS.filter((s) => s.apps.includes('obsidian') && (!args.only || args.only.includes(s.id)))
  .filter((s) => phone ? s.id === 'phone' : s.id !== 'phone');
for (const sc of wanted) {
  if (!S[sc.id]) continue;
  const t = Date.now();
  await S[sc.id](sc);
  console.log(`obsidian ${args.variant} ${sc.id}: ${Math.round((Date.now() - t) / 1000)} s`);
}
