// SPDX-License-Identifier: MIT
//
// Focus management & Intro polish E2E checks in the real Tauri desktop app:
//  1. Light-theme Intro `.intro-primary-kbd` contrast (`>= 4.5:1`) & `"Start writing"` journal focus
//  2. `Ctrl+J` journal focus from another view
//  3. `useFocusReturn` `autoFocus` race on `<Modal>` (`journal-jump-dialog` & `tags-rename-dialog`)
//     and `.tg-rename__pages` unclipped bullet list geometry
//  4. `BlockMenu` `Escape` focus return to `block-actions-*` (`0` `focus-lost`)
//  5. `ShellExtensionQuestion` (`brulion.choose`) immediate digit/arrow/Enter handling without `Tab`

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { App, Profile, until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

const TAG_PAGE =
  '# Zażółć gęślą jaźń\r\n\r\n- Pierwszy blok testowy z tagiem #notatki/żółw oraz ąćęłńóśźż\r\n- Drugi blok do menu kontekstowego\r\n';

async function waitForFocusReturnSettle(app, prevCloses, matchFocus) {
  return until(
    async () => {
      const state = await app.state();
      if (state.layoutHealth.checks.focusReturn.closes <= prevCloses) return null;
      if (matchFocus && !matchFocus(state.focusedItem)) return null;
      return state;
    },
    'focusReturn settles after closing overlay',
    6_000,
  );
}

test('Intro light-theme Ctrl+Enter kbd meets >= 4.5:1 contrast and "Start writing" focuses today’s journal', async () => {
  const profile = new Profile();
  let app;
  try {
    app = await App.start(profile);
    await app.waitFor({ objectName: 'intro-view' }, 30_000);

    // Step 2 ("look"): switch to Light theme + Reduce motion and check layoutHealth contrast
    await app.click({ objectName: 'intro-next-btn' });
    await app.waitFor({ objectName: 'intro-theme-light' });
    await app.click({ objectName: 'intro-theme-light' });
    await app.click({ objectName: 'intro-reduce-motion' });
    await app.idle();

    const introState = await app.state();
    const introContrastFindings = introState.layoutHealth.findings.filter(
      (f) =>
        f.kind === 'contrast' &&
        (f.objectName.includes('intro-next-btn') || f.objectName.includes('intro-primary-kbd')),
    );
    assert.deepEqual(
      introContrastFindings,
      [],
      `light-theme Intro primary CTA kbd failed contrast check: ${JSON.stringify(introContrastFindings)}`,
    );

    // Advance through Step 3 ("permissions") and Step 4 ("notes" -> "Start writing")
    await app.click({ objectName: 'intro-next-btn' });
    await app.waitFor({ objectName: 'intro-reminders-switch' });
    await app.click({ objectName: 'intro-next-btn' });
    await app.waitFor({ objectName: 'intro-notebook-folder' });
    await app.click({ objectName: 'intro-next-btn' });
    await app.waitFor({ objectName: 'intro-view', gone: true });
    await app.idle();

    const focused = await until(
      async () => (await app.state()).focusedItem,
      'Intro "Start writing" leaves keyboard focus inside today’s journal',
    );
    // A field with a caret, not the add-a-block button (it takes no letters).
    assert.equal(focused.objectName, 'outliner-append-input');
    await app.assertNoJsErrors();
  } finally {
    await app?.stop();
    profile.remove();
  }
});

test('Ctrl+J navigates to journal and puts the caret in today’s add-a-block field', async () => {
  const app = await session.app();
  await app.control.call('navigate', { route: 'tasks' });
  await app.waitFor({ objectName: 'tasks-view' });
  await app.idle();

  await app.key('Ctrl+J');
  await app.waitFor({ route: 'journal' });
  await app.idle();

  const focused = await until(async () => {
    const item = (await app.state()).focusedItem;
    return item?.objectName === 'outliner-append-input' ? item : null;
  }, 'Ctrl+J focuses outliner-append-input in today’s journal');
  assert.equal(focused.objectName, 'outliner-append-input');
  assert.equal(focused.type, 'textbox');
  await app.assertNoJsErrors();
});

test('Modals with autoFocus inputs (Go to day & Rename tag) return focus to their opener and keep tag page bullets unclipped', async () => {
  const app = await session.app();
  await app.writeNote('Zażółć gęślą jaźń.md', TAG_PAGE);
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  await app.idle();
  await app.state(); // Ensure focus-return tracker is active

  // 1. Journal "Go to day" modal (`<input type="date" autoFocus />`)
  const beforeJumpCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: 'journal-jump-btn' });
  await app.waitFor({ objectName: 'journal-jump-dialog' });
  await app.key('Escape');
  await app.waitFor({ objectName: 'journal-jump-dialog', gone: true });

  const afterJump = await waitForFocusReturnSettle(
    app,
    beforeJumpCloses,
    (f) => f?.objectName === 'journal-jump-btn',
  );
  assert.equal(afterJump.focusedItem?.objectName, 'journal-jump-btn');
  assert.deepEqual(
    afterJump.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
  );

  // 2. Tags "Rename tag" modal (`<input type="text" autoFocus />` + `.tg-rename__pages` bullets)
  await app.control.call('navigate', { route: 'tags' });
  await app.waitFor({ objectName: 'tags-view' });
  await app.waitFor({ text: 'notatki' }, 20_000);
  await app.click({ text: 'notatki' });
  await app.waitFor({ objectName: 'tags-rename-btn' });
  const beforeRenameCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.click({ objectName: 'tags-rename-btn' });
  await app.waitFor({ objectName: 'tags-rename-dialog' });
  await app.idle();

  const [dialog] = await app.find({ objectName: 'tags-rename-dialog' });
  const [pagesList] = await app.find({ objectName: 'tags-rename-pages' });
  assert.ok(dialog && pagesList, 'tags-rename-dialog and tags-rename-pages are rendered');
  assert.ok(
    pagesList.geometry.x >= dialog.geometry.x + 12,
    `expected padded .tg-rename__pages inside modal: list=${JSON.stringify(pagesList.geometry)}, dialog=${JSON.stringify(dialog.geometry)}`,
  );

  await app.key('Escape');
  await app.waitFor({ objectName: 'tags-rename-dialog', gone: true });

  const afterRename = await waitForFocusReturnSettle(app, beforeRenameCloses, (f) =>
    Boolean(f?.objectName.startsWith('tags-rename-btn')),
  );
  assert.ok(
    afterRename.focusedItem?.objectName.startsWith('tags-rename-btn'),
    `expected focus back on tags-rename-btn*, got ${JSON.stringify(afterRename.focusedItem)}`,
  );
  assert.deepEqual(
    afterRename.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
  );
  await app.assertNoJsErrors();
});

test('BlockMenu returns focus to block-actions-* on Escape with zero focus-lost findings', async () => {
  const app = await session.app();
  await app.writeNote('Zażółć gęślą jaźń.md', TAG_PAGE);
  await until(async () => {
    try {
      await app.control.call('open', { ref: 'Zażółć gęślą jaźń' });
      return true;
    } catch {
      return false;
    }
  }, 'watcher indexes Zażółć gęślą jaźń.md');
  await app.waitFor({ text: 'Drugi blok do menu kontekstowego' }, 20_000);
  await app.idle();
  await app.state();

  await app.click({ text: 'Drugi blok do menu kontekstowego', exact: false });
  const [pageView] = await app.find({ objectName: 'page-view' });
  const actionBtn = await until(async () => {
    const btns = await app.find({ type: 'button', within: pageView?.handle, limit: 200 });
    return btns.find((b) => b.objectName.startsWith('block-actions-')) ?? null;
  }, 'block-actions-* trigger on focused block');

  const beforeMenuCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.click({ handle: actionBtn.handle });
  await app.waitFor({ objectName: 'block-menu' });
  await app.key('Escape');
  await app.waitFor({ objectName: 'block-menu', gone: true });

  const afterMenu = await waitForFocusReturnSettle(
    app,
    beforeMenuCloses,
    (f) => f?.objectName === actionBtn.objectName,
  );
  assert.equal(afterMenu.focusedItem?.objectName, actionBtn.objectName);
  assert.deepEqual(
    afterMenu.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
  );
  await app.assertNoJsErrors();
});

test('brulion.choose accepts digit shortcuts immediately on open without prior Tab and returns focus to opener', async () => {
  const app = await session.app();
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  const smokeWasm = path.resolve(
    import.meta.dirname,
    '../../rust/crates/brulion-wasm-plugins/tests/fixtures/e2e_smoke.wasm',
  );
  await app.control.call('load', {
    id: 'qa-choose-focus',
    permissions: ['write', 'app'],
    wasmBase64: fs.readFileSync(smokeWasm).toString('base64'),
  });
  await app.waitFor({ objectName: 'ext-approval-run' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval-run', gone: true }, 20_000);

  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ text: 'Wybierz ćwiczenie QA', exact: true }, 30_000);
  await app.idle();
  await app.state();

  await app.click({ text: 'Wybierz ćwiczenie QA', exact: true, type: 'button' });

  await app.waitFor({ objectName: 'ext-question' });
  const duringChoose = await until(async () => {
    const f = (await app.state()).focusedItem;
    return f?.objectName === 'ext-question-option-0' ? f : null;
  }, 'brulion.choose focuses ext-question-option-0 immediately');
  assert.equal(duringChoose.objectName, 'ext-question-option-0');

  // Press '2' directly without pressing Tab first
  const beforeChooseCloses = (await app.state()).layoutHealth.checks.focusReturn.closes;
  await app.key('2');
  await app.waitFor({ objectName: 'ext-question', gone: true });

  const afterChoose = await waitForFocusReturnSettle(
    app,
    beforeChooseCloses,
    (f) => f?.text === 'Wybierz ćwiczenie QA',
  );
  assert.equal(afterChoose.focusedItem?.text, 'Wybierz ćwiczenie QA');
  assert.deepEqual(
    afterChoose.layoutHealth.findings.filter((f) => f.kind === 'focus-lost'),
    [],
  );

  const toast = await until(async () => {
    const toasts = (await app.state()).lastToasts ?? [];
    return (
      toasts.find((item) =>
        String(item.text ?? item.message ?? '').includes('Wybrano: Ćwiczenie siłowe'),
      ) ?? null
    );
  }, 'brulion.choose resolved option 2 and emitted toast');
  assert.ok(toast);
  await app.assertNoJsErrors();
});
