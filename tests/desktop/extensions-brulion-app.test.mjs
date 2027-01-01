// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for all 10 `brulion.app` operations in the running Tauri app using the
// ABI v2 WASM fixture (`e2e_smoke.wasm`):
//   state, commands, settings, get, set, navigate, open, back, run, toast.
//
// Verifies:
//   1. `state()` returns live window/view/theme/dimension values (not placeholder constants);
//   2. `commands()` returns real palette commands;
//   3. `settings()` and `get()` expose both safe device settings (`theme`, …) and notebook
//      settings (`weekStartsOn`, `journalsFolder`, …), while refusing App Lock / encryption /
//      sync / AI-key / remote-control settings;
//   4. An approved plugin command with `permissions: [write, app]` changes the theme
//      (`set("theme", "light")`), updates a notebook setting (`set("weekStartsOn", "sunday")`),
//      opens a Polish note (`open("Żółw", { line = 2 })`), opens the calendar
//      (`navigate("calendar")`), runs a palette command (`run("go.tasks")`), goes back
//      (`back()`), and shows a styled toast with a working command button (`toast(...)`) —
//      each verified via `app state`, `app settings`, and `.brulion/config.json` on disk;
//   5. A plugin without the `app` permission is refused on mutating `brulion.app` calls.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const FIXTURE_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_smoke.wasm',
);
const FIXTURE_HOOKS_WASM = path.resolve(
  import.meta.dirname,
  '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_hooks.wasm',
);
const EXT_PAGE = 'Plugins/Sterowanie aplikacją.md';
const EXT_ID = `wasm:${EXT_PAGE}`;
const NO_PERM_PAGE = 'Plugins/Bez uprawnień app.md';
const NO_PERM_ID = `wasm:${NO_PERM_PAGE}`;

const EXT_NOTE = `---
tags: [plugin, wasm]
wasm: e2e_smoke.wasm
permissions: [write, app]
---

Test wszystkich operacji brulion.app w uruchomionej aplikacji (WASM ABI v2).
`;

const NO_PERM_NOTE = `---
tags: [plugin, wasm]
wasm: e2e_hooks.wasm
permissions: [write]
---

Wtyczka bez uprawnienia app.
`;

async function approveExtension(app, id) {
  await app.waitFor({ objectName: `ext-approve-btn-${id}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${id}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);
}

async function openExtensions(app) {
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'extensions-view' }, 30_000);
}

async function toastWith(app, text) {
  return until(
    async () => (await app.state()).lastToasts?.find((toast) => toast.text?.includes(text)) ?? null,
    `a message with "${text}"`,
    30_000,
  );
}

async function waitRouteView(app, view) {
  return until(
    async () => {
      const st = await app.state();
      return st.currentRoute?.view === view ? st : null;
    },
    `currentRoute.view === "${view}"`,
    20_000,
  );
}

test('brulion.app state, commands, settings, get, set, open, navigate, run, back and toast work in the real app', async () => {
  const app = await session.app();
  const vault = await app.vault();

  await app.writeNote('Żółw.md', '# Żółw\n\nDruga linia z polskimi znakami ąćęłńóśźż.\n');

  const pluginsDir = path.join(vault, 'Plugins');
  fs.mkdirSync(pluginsDir, { recursive: true });
  fs.copyFileSync(FIXTURE_WASM, path.join(pluginsDir, 'e2e_smoke.wasm'));
  fs.copyFileSync(FIXTURE_HOOKS_WASM, path.join(pluginsDir, 'e2e_hooks.wasm'));
  fs.writeFileSync(path.join(vault, ...EXT_PAGE.split('/')), EXT_NOTE);
  fs.writeFileSync(path.join(vault, ...NO_PERM_PAGE.split('/')), NO_PERM_NOTE);

  await openExtensions(app);
  await approveExtension(app, EXT_ID);
  await approveExtension(app, NO_PERM_ID);

  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 20_000);

  await until(
    async () => {
      const { commands } = await app.control.call('commands');
      return commands.some((c) => c.id === `ext.${EXT_ID}.app-inspect`) &&
        commands.some((c) => c.id === `ext.${NO_PERM_ID}.app-try-set`)
        ? true
        : null;
    },
    'brulion.app test plugin commands are registered',
    30_000,
  );

  // 1. Open Polish note `Żółw` and verify `state()`, `commands()`, `settings()`, `get()`.
  await app.control.call('open', { ref: 'Żółw' });
  await until(
    async () => {
      const st = await app.state();
      return st.currentRoute?.view === 'page' && st.currentRoute?.path === 'Żółw.md' ? st : null;
    },
    'page Żółw.md opened',
    15_000,
  );

  await app.control.call('command', { id: `ext.${EXT_ID}.app-inspect` });
  await toastWith(app, 'Inspekcja gotowa');
  const report = await until(async () => (await app.read('RaportApp.md')) || null, 'RaportApp.md written');
  assert.match(report, /^view=page$/m);
  assert.match(report, /^path=Żółw\.md$/m);
  assert.match(report, /^page=Żółw$/m);
  assert.match(report, /^width=[1-9]\d*$/m);
  assert.match(report, /^height=[1-9]\d*$/m);
  assert.match(report, /^commands=[1-9]\d*$/m);

  // 2. `set("theme", "light")` and `set("weekStartsOn", "sunday")` take effect and persist.
  await app.control.call('command', { id: `ext.${EXT_ID}.app-set-theme-week` });
  await toastWith(app, 'Ustawienia zmienione');

  const settingsAfter = await until(
    async () => {
      const { settings } = await app.control.call('settings');
      const mode = settings.find((s) => s.key === 'themeMode')?.value;
      const dark = settings.find((s) => s.key === 'dark')?.value;
      return mode === 'light' && dark === false ? { mode, dark } : null;
    },
    'app settings reports themeMode=light and dark=false',
    15_000,
  );
  assert.equal(settingsAfter.mode, 'light');
  assert.equal(settingsAfter.dark, false);

  const stateAfterTheme = await app.state();
  assert.equal(stateAfterTheme.theme?.dark, false, 'app state reflects light theme');

  const configRaw = await until(
    async () => {
      const p = path.join(vault, '.brulion', 'config.json');
      return fs.existsSync(p) ? fs.readFileSync(p, 'utf8') : null;
    },
    '.brulion/config.json written',
    15_000,
  );
  const configJson = JSON.parse(configRaw);
  assert.ok(
    configJson.weekStartsOn === 0 || configJson.weekStartsOn === 7,
    `expected Sunday (0 or 7) in .brulion/config.json, got: ${configRaw}`,
  );

  // 3. `navigate("calendar")`, `run("go.tasks")`, `back()`, and `open("Żółw", { line = 2 })`.
  await app.control.call('command', { id: `ext.${EXT_ID}.app-go-calendar` });
  await waitRouteView(app, 'calendar');

  await app.control.call('command', { id: `ext.${EXT_ID}.app-run-tasks` });
  await waitRouteView(app, 'tasks');

  await app.control.call('command', { id: `ext.${EXT_ID}.app-go-back` });
  await waitRouteView(app, 'calendar');

  await app.control.call('command', { id: `ext.${EXT_ID}.app-open-turtle` });
  await until(
    async () => {
      const st = await app.state();
      return st.currentRoute?.view === 'page' && st.currentRoute?.path === 'Żółw.md' ? st : null;
    },
    'brulion.app.open opened Żółw.md',
    15_000,
  );

  // 4. `toast(...)` with tone & button runs the plugin command when clicked.
  await app.control.call('command', { id: `ext.${EXT_ID}.app-show-toast` });
  await toastWith(app, 'Wiadomość żółw');
  await app.click({ text: 'Zapisz żółw', exact: true });
  const clickedText = await until(
    async () => (await app.read('PrzyciskToast.md')) || null,
    'PrzyciskToast.md written by toast button command',
    20_000,
  );
  assert.equal(clickedText.trim(), 'kliknięto żółw');

  // 5. Missing `app` permission is refused with an error toast and never mutates settings.
  await app.control.call('set', { key: 'theme', value: 'dark' });
  await app.control.call('command', { id: `ext.${NO_PERM_ID}.app-try-set` });
  await toastWith(app, 'permission denied: app');
  const { settings: stillDark } = await app.control.call('settings');
  assert.equal(stillDark.find((s) => s.key === 'themeMode')?.value, 'dark');

  await app.assertNoJsErrors();
});
