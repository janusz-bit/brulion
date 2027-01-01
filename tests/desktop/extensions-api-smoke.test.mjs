// SPDX-License-Identifier: MIT
//
// Smoke test of the working `brulion`, `brulion.ui` and `brulion.app` WASM Plugin Kernel APIs
// (ABI v2) in the real desktop app (paired with `tests/scripts/extensions-api-manifest.json` and
// `tests/scripts/tst_extensions_manifest.py`):
//   1. Approves the ABI v2 WASM plugin fixture (`Plugins/Dymny.md` + `e2e_smoke.wasm`) from the
//      real Extensions view, disables Restricted Mode, runs `smoke` to exercise every read, write,
//      block, line, helper, settings, and app-registry call, and verifies `Raport.md` and the
//      mutated notes on disk;
//   2. Exercises `brulion.ask`, `brulion.choose` and `brulion.form` through the real dialog;
//   3. Opens a WASM `dymny` view using all 30 `brulion.ui.*` components, runs a button action
//      that writes `Akcja.md`, and checks all 7 replaceable built-in views.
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
const SMOKE_PAGE = 'Plugins/Dymny.md';
const SMOKE_ID = `wasm:${SMOKE_PAGE}`;

const SMOKE_NOTE = `---
tags: [plugin, wasm]
wasm: e2e_smoke.wasm
permissions: [write, app, ai]
---

Test dymny działającego API wtyczek WebAssembly (ABI v2).
`;

// Valid 1x1 transparent PNG for `brulion.attachments()` and `brulion.ui.pictures`.
const TINY_PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
  'base64',
);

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

test('working brulion and brulion.app registry APIs execute in the running app', async () => {
  const app = await session.app();
  const vault = await app.vault();

  await app.writeNote('Dom.md', '# Dom\n\n- [ ] Zapłacić czynsz #smoke 📅 2026-11-13\n- [[Zakupy]]\n');
  await app.writeNote('Zakupy.md', '- [ ] mleko\n');
  await app.writeNote('journals/2026-11-10.md', '- Początek dnia\n');
  fs.mkdirSync(path.join(vault, 'assets'), { recursive: true });
  fs.writeFileSync(path.join(vault, 'assets', 'kropla.png'), TINY_PNG);

  const pluginsDir = path.join(vault, 'Plugins');
  fs.mkdirSync(pluginsDir, { recursive: true });
  fs.copyFileSync(FIXTURE_WASM, path.join(pluginsDir, 'e2e_smoke.wasm'));
  fs.writeFileSync(path.join(vault, ...SMOKE_PAGE.split('/')), SMOKE_NOTE);

  await openExtensions(app);
  await approveExtension(app, SMOKE_ID);

  // `extensions-restricted-hint` only renders once a notebook plugin is enabled.
  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 20_000);

  await until(
    async () => {
      const { commands } = await app.control.call('commands');
      return commands.some((c) => c.id === `ext.${SMOKE_ID}.smoke`) ? true : null;
    },
    'the smoke command is registered',
    30_000,
  );

  // Verify rendered UI contribution slot items appear in status bar and sidebar rail.
  await app.waitFor({ objectName: 'ext-contrib-statusbar-smoke-status' }, 20_000);
  await app.waitFor({ objectName: 'ext-contrib-sidebar-smoke-side' }, 20_000);

  await app.control.call('open', { ref: 'Dom' });
  await app.waitFor({ route: 'page' }, 15_000);

  // Verify pageMenu slot renders when the desktop page menu opens.
  await app.waitFor({ objectName: 'page-desktop-more-btn' }, 20_000);
  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.waitFor({ objectName: 'ext-contrib-pageMenu-smoke-page' }, 20_000);
  await app.key('Escape');
  await app.waitFor({ objectName: 'ext-contrib-pageMenu-smoke-page', gone: true }, 10_000);

  // Verify blockMenu slot renders when a block's context menu opens.
  await app.waitFor({ text: 'Zapłacić czynsz' }, 20_000);
  await app.click({ text: 'Zapłacić czynsz', exact: false });
  const [pageView] = await app.find({ objectName: 'page-view' });
  const actionBtn = await until(async () => {
    const btns = await app.find({ type: 'button', within: pageView?.handle, limit: 200 });
    return btns.find((b) => b.objectName.startsWith('block-actions-')) ?? null;
  }, 'block-actions-* trigger on focused block');
  await app.click({ handle: actionBtn.handle });
  await app.waitFor({ objectName: 'ext-contrib-blockMenu-smoke-block' }, 20_000);
  await app.key('Escape');
  await app.waitFor({ objectName: 'ext-contrib-blockMenu-smoke-block', gone: true }, 10_000);

  await app.control.call('command', { id: `ext.${SMOKE_ID}.smoke` });
  await toastWith(app, 'Raport zapisany');

  const report = await until(async () => (await app.read('Raport.md')) || null, 'Raport.md written');
  assert.match(report, /^setting_init=żółw:2$/m);
  assert.match(report, /^setting_after=lis$/m);
  assert.match(report, /^daysBetween=9$/m);
  assert.match(report, /^addDays=2026-11-15$/m);
  assert.match(report, /^addMonths=2026-12-10$/m);
  assert.match(report, /^fold=zolw$/m);
  assert.match(report, /^lower=żółw$/m);
  assert.match(report, /^data_nil=true$/m);
  assert.match(report, /^aiModel_checked=true$/m);
  assert.match(report, /^app_contributions=1$/m);
  assert.match(report, /^app_inputRules=1$/m);
  assert.match(report, /^app_tagStyles=1$/m);
  assert.match(report, /^app_replacedViews=7$/m);
  assert.match(report, /^ctx_page=Dom$/m);

  assert.match(await app.read('Dopisana.md'), /- pierwszy\n- drugi/);
  assert.match(await app.read('journals/2026-11-10.md'), /wpis z testu dymnego żółw/);
  const blocks = await app.read('Bloki.md');
  assert.match(blocks, /\[x\] zadanie zmienione/);
  assert.match(blocks, /stan:: ok/);
  assert.match(blocks, /a:: 1/);
  assert.match(blocks, /b:: 2/);
  assert.doesNotMatch(blocks, /wstawiony/);
  assert.equal(await app.read('Linie.md'), 'alfa\nBETA\ngamma\n');

  await app.assertNoJsErrors();
});

test('brulion.ask, brulion.choose and brulion.form run through the real question dialog', async () => {
  const app = await session.app();
  await app.control.call('command', { id: `ext.${SMOKE_ID}.ask-flow` });

  await app.waitFor({ objectName: 'ext-question' }, 20_000);
  await app.waitFor({ objectName: 'ext-question-input' }, 10_000);
  await app.click({ objectName: 'ext-question-input' });
  await app.type('zażółć');
  await app.click({ objectName: 'ext-question-ok' });

  await app.waitFor({ objectName: 'ext-question-option-0' }, 20_000);
  await app.click({ objectName: 'ext-question-option-0' });

  await app.waitFor({ objectName: 'ext-question-field-imie' }, 20_000);
  await app.click({ objectName: 'ext-question-ok' });

  await toastWith(app, 'Pytania zapisane');
  const answers = await until(async () => (await app.read('Pytania.md')) || null, 'Pytania.md written');
  assert.equal(answers.trim(), 'zażółć|żółw|Ala');
  await app.assertNoJsErrors();
});

test('plugin view renders every working brulion.ui component and runs its action', async () => {
  const app = await session.app();
  await app.control.call('command', { id: `extview.${SMOKE_ID}.dymny` });
  await app.waitFor({ objectName: 'extension-host-view' }, 20_000);
  await app.waitFor({ objectName: 'extension-view-renderer' }, 20_000);
  const [renderer] = await app.find({ objectName: 'extension-view-renderer' });
  assert.ok(renderer?.handle, 'extension-view-renderer handle exists');

  // One explicit rendered assertion per working `brulion.ui.*` builder so removing any
  // `case` in ExtensionViewRenderer.tsx fails this test instead of silently drawing nothing.
  const uiChecks = [
    ['brulion.ui.column', { text: 'Wszystkie elementy', within: renderer.handle }],
    ['brulion.ui.header', { text: 'Sprawdzenie komponentów brulion.ui', within: renderer.handle }],
    ['brulion.ui.run', { type: 'button', text: 'Uruchom dymny', within: renderer.handle }],
    ['brulion.ui.tabs', { type: 'tab', text: 'Główna karta', within: renderer.handle }],
    ['brulion.ui.pager', { text: 'Listopad 2026', within: renderer.handle }],
    ['brulion.ui.card', { text: 'Tekst testowy żółw', within: renderer.handle }],
    ['brulion.ui.heading', { type: 'h3', text: 'Wszystkie elementy', within: renderer.handle }],
    ['brulion.ui.text', { text: 'Tekst testowy żółw', within: renderer.handle }],
    ['brulion.ui.markdown', { type: 'strong', text: 'pogrubiony dymny', within: renderer.handle }],
    ['brulion.ui.link', { text: 'Otwórz Dom', within: renderer.handle }],
    ['brulion.ui.stats', { text: 'Wynik dymny', within: renderer.handle }],
    ['brulion.ui.progress', { type: 'progressbar', within: renderer.handle }],
    ['brulion.ui.divider', { type: 'hr', within: renderer.handle }],
    ['brulion.ui.row', { text: 'Zapisz akcję', within: renderer.handle }],
    ['brulion.ui.button', { type: 'button', text: 'Zapisz akcję', within: renderer.handle }],
    ['brulion.ui.open', { type: 'button', text: 'Otwórz widok', within: renderer.handle }],
    ['brulion.ui.check', { type: 'checkbox', text: 'Gotowe czek', within: renderer.handle }],
    ['brulion.ui.toggle', { type: 'switch', text: 'Przełącznik dymny', within: renderer.handle }],
    ['brulion.ui.stepper', { text: '2 kg', within: renderer.handle }],
    ['brulion.ui.menu', { type: 'button', text: 'Więcej opcji', within: renderer.handle }],
    ['brulion.ui.input', { text: 'Pole tekstowe', within: renderer.handle }],
    ['brulion.ui.select', { text: 'Jednostka wyboru', within: renderer.handle }],
    ['brulion.ui.slider', { text: 'Poziom suwaka', within: renderer.handle }],
    ['brulion.ui.date', { text: 'Data dymna', within: renderer.handle }],
    ['brulion.ui.table', { type: 'td', text: 'komórka żółw', within: renderer.handle }],
    ['brulion.ui.chart', { text: 'Wykres dymny', within: renderer.handle }],
    ['brulion.ui.month', { text: 'Miesiąc dymny', within: renderer.handle }],
    ['brulion.ui.heatmap', { text: 'Mapa ciepła', within: renderer.handle }],
    ['brulion.ui.pictures', { type: 'img', text: 'Kropla dymna', within: renderer.handle }],
    ['brulion.ui.empty', { text: 'Przykład komponentu empty.', within: renderer.handle }],
  ];
  for (const [label, selector] of uiChecks) {
    assert.ok(
      await app.exists(selector),
      `${label} did not render (selector: ${JSON.stringify(selector)})`,
    );
  }

  await app.click({ text: 'Zapisz akcję', exact: true });
  await toastWith(app, 'Akcja zapisana');
  const actionOut = await until(async () => (await app.read('Akcja.md')) || null, 'Akcja.md written');
  assert.equal(actionOut.trim(), 'ok:ok');

  // Verify each of the 7 supported replaceable built-in views opens the plugin view.
  for (const route of ['graph', 'tasks', 'calendar', 'habits', 'allPages', 'tags', 'search']) {
    await app.control.call('navigate', { route });
    await app.waitFor({ route }, 20_000);
    await app.waitFor({ objectName: 'ext-replace-use-builtin' }, 20_000);
    await app.waitFor({ text: 'Widok dymny' }, 20_000);
  }
  await app.assertNoJsErrors();
});
