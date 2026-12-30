// SPDX-License-Identifier: MIT
//
// End-to-end desktop test for all 10 `brulion.app` operations in the running Tauri app:
//   state, commands, settings, get, set, navigate, open, back, run, toast.
//
// Verifies:
//   1. `state()` returns live window/view/theme/dimension values (not placeholder constants);
//   2. `commands()` returns real palette commands;
//   3. `settings()` and `get()` expose both safe device settings (`theme`, …) and notebook
//      settings (`weekStartsOn`, `journalsFolder`, …), while refusing App Lock / encryption /
//      sync / AI-key / remote-control settings;
//   4. An approved extension command with `permissions: [write, app]` changes the theme
//      (`set("theme", "light")`), updates a notebook setting (`set("weekStartsOn", "sunday")`),
//      opens a Polish note (`open("Żółw", { line = 2 })`), opens the calendar
//      (`navigate("calendar")`), runs a palette command (`run("go.tasks")`), goes back
//      (`back()`), and shows a styled toast with a working command button (`toast(...)`) —
//      each verified via `app state`, `app settings`, and `.brulion/config.json` on disk;
//   5. An extension without the `app` permission is refused on mutating `brulion.app` calls.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const EXT_PAGE = 'Rozszerzenia/Sterowanie aplikacją.md';
const EXT_ID = `page:${EXT_PAGE}`;
const NO_PERM_PAGE = 'Rozszerzenia/Bez uprawnień app.md';
const NO_PERM_ID = `page:${NO_PERM_PAGE}`;

const EXT_SOURCE = `---
tags: [extension]
permissions: [write, app]
---

Test wszystkich operacji brulion.app w uruchomionej aplikacji.

\`\`\`luau
local function assertOk(cond, label)
    if not cond then
        error("brulion.app check failed: " .. label)
    end
end

brulion.command("inspect", function()
    local st = brulion.app.state()
    assertOk(type(st) == "table", "state table")
    assertOk(st.view == "page", "expected view=page, got " .. tostring(st.view))
    assertOk(st.path == "Żółw.md", "expected path=Żółw.md, got " .. tostring(st.path))
    assertOk(st.page == "Żółw", "expected page=Żółw, got " .. tostring(st.page))
    assertOk(st.width > 0 and st.height > 0, "positive window size")
    assertOk(type(st.dark) == "boolean", "dark bool")
    assertOk(#tostring(st.version) > 0, "version non-empty")

    local cmds = brulion.app.commands()
    assertOk(#cmds > 0, "commands non-empty")
    local hasTasks = false
    for _, c in cmds do
        if c.id == "go-tasks" then
            hasTasks = true
            break
        end
    end
    assertOk(hasTasks, "commands includes go-tasks")

    local allSettings = brulion.app.settings()
    local hasTheme, hasWeek = false, false
    local forbiddenFound = nil
    for _, s in allSettings do
        if s.key == "theme" and s.scope == "device" then hasTheme = true end
        if s.key == "weekStartsOn" and s.scope == "notebook" then hasWeek = true end
        if s.key == "biometricUnlock" or s.key == "screenSecurity"
            or s.key == "backgroundLockMinutes" or s.key == "encryptionKeyTimeoutMinutes"
            or s.key == "webPicturesShown" or s.key == "followsOutsideLinks" then
            forbiddenFound = s.key
        end
    end
    assertOk(hasTheme, "settings includes device theme")
    assertOk(hasWeek, "settings includes notebook weekStartsOn")
    assertOk(forbiddenFound == nil, "forbidden setting leaked: " .. tostring(forbiddenFound))

    local themeBefore = brulion.app.get("theme")
    local weekBefore = brulion.app.get("weekStartsOn")
    assertOk(themeBefore == "system" or themeBefore == "dark" or themeBefore == "light", "get theme")
    assertOk(type(weekBefore) == "string" and #weekBefore > 0, "get weekStartsOn")

    local okBio = pcall(brulion.app.get, "biometricUnlock")
    assertOk(not okBio, "get(biometricUnlock) must fail")
    local okKey = pcall(brulion.app.set, "encryptionKeyTimeoutMinutes", 99)
    assertOk(not okKey, "set(encryptionKeyTimeoutMinutes) must fail")
    local okBadRun = pcall(brulion.app.run, "go.task")
    assertOk(not okBadRun, "run(go.task) unknown command must fail")

    brulion.write("RaportApp", table.concat({
        "view=" .. tostring(st.view),
        "path=" .. tostring(st.path),
        "page=" .. tostring(st.page),
        "width=" .. tostring(st.width),
        "height=" .. tostring(st.height),
        "dark=" .. tostring(st.dark),
        "commands=" .. tostring(#cmds),
        "themeBefore=" .. tostring(themeBefore),
        "weekBefore=" .. tostring(weekBefore),
    }, "\\n") .. "\\n")
    return "Inspekcja gotowa"
end, { label = "Sprawdź stan i ustawienia aplikacji" })

brulion.command("set-theme-and-week", function()
    brulion.app.set("theme", "light")
    brulion.app.set("weekStartsOn", "sunday")
    assertOk(brulion.app.get("theme") == "light", "theme updated immediately")
    assertOk(brulion.app.state().dark == false, "state.dark false after light")
    assertOk(brulion.app.get("weekStartsOn") == "sunday", "weekStartsOn updated")
    return "Ustawienia zmienione"
end, { label = "Zmień motyw i początek tygodnia" })

brulion.command("open-turtle", function()
    brulion.app.open("Żółw", { line = 2 })
end, { label = "Otwórz stronę Żółw" })

brulion.command("go-calendar", function()
    brulion.app.navigate("calendar")
end, { label = "Przejdź do kalendarza" })

brulion.command("run-tasks", function()
    brulion.app.run("go.tasks")
end, { label = "Uruchom polecenie zadań" })

brulion.command("go-back", function()
    brulion.app.back()
end, { label = "Wróć do poprzedniego widoku" })

brulion.command("clicked", function()
    brulion.write("PrzyciskToast", "kliknięto żółw\\n")
    return "Przycisk zadziałał"
end, { label = "Akcja przycisku toasta", palette = false })

brulion.command("show-toast", function()
    brulion.app.toast("Wiadomość żółw", {
        tone = "success",
        button = { label = "Zapisz żółw", command = "clicked" },
    })
end, { label = "Pokaż toast z przyciskiem" })
\`\`\`
`;

const NO_PERM_SOURCE = `---
tags: [extension]
permissions: [write]
---

Rozszerzenie bez uprawnienia app.

\`\`\`luau
brulion.command("try-set", function()
    brulion.app.set("theme", "light")
end, { label = "Próba bez uprawnień app" })
\`\`\`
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

  const extPath = path.join(vault, ...EXT_PAGE.split('/'));
  const noPermPath = path.join(vault, ...NO_PERM_PAGE.split('/'));
  fs.mkdirSync(path.dirname(extPath), { recursive: true });
  fs.writeFileSync(extPath, EXT_SOURCE);
  fs.writeFileSync(noPermPath, NO_PERM_SOURCE);

  await openExtensions(app);
  await approveExtension(app, EXT_ID);
  await approveExtension(app, NO_PERM_ID);

  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 20_000);

  await until(
    async () => {
      const { commands } = await app.control.call('commands');
      return commands.some((c) => c.id === `ext.${EXT_ID}.inspect`) ? true : null;
    },
    'brulion.app test extension commands are registered',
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

  await app.control.call('command', { id: `ext.${EXT_ID}.inspect` });
  await toastWith(app, 'Inspekcja gotowa');
  const report = await until(async () => (await app.read('RaportApp.md')) || null, 'RaportApp.md written');
  assert.match(report, /^view=page$/m);
  assert.match(report, /^path=Żółw\.md$/m);
  assert.match(report, /^page=Żółw$/m);
  assert.match(report, /^width=[1-9]\d*$/m);
  assert.match(report, /^height=[1-9]\d*$/m);
  assert.match(report, /^commands=[1-9]\d*$/m);

  // 2. `set("theme", "light")` and `set("weekStartsOn", "sunday")` take effect and persist.
  await app.control.call('command', { id: `ext.${EXT_ID}.set-theme-and-week` });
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
  await app.control.call('command', { id: `ext.${EXT_ID}.go-calendar` });
  await waitRouteView(app, 'calendar');

  await app.control.call('command', { id: `ext.${EXT_ID}.run-tasks` });
  await waitRouteView(app, 'tasks');

  await app.control.call('command', { id: `ext.${EXT_ID}.go-back` });
  await waitRouteView(app, 'calendar');

  await app.control.call('command', { id: `ext.${EXT_ID}.open-turtle` });
  await until(
    async () => {
      const st = await app.state();
      return st.currentRoute?.view === 'page' && st.currentRoute?.path === 'Żółw.md' ? st : null;
    },
    'brulion.app.open opened Żółw.md',
    15_000,
  );

  // 4. `toast(...)` with tone & button runs the extension command when clicked.
  await app.control.call('command', { id: `ext.${EXT_ID}.show-toast` });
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
  await app.control.call('command', { id: `ext.${NO_PERM_ID}.try-set` });
  await toastWith(app, 'permission denied: app');
  const { settings: stillDark } = await app.control.call('settings');
  assert.equal(stillDark.find((s) => s.key === 'themeMode')?.value, 'dark');

  await app.assertNoJsErrors();
});
