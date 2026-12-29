// SPDX-License-Identifier: MIT
// Browser WASM E2E tests for rich-text paste, pointer-selection stability, mobile event log,
// narrow inspector stack, window.__BRULION_JS_ERRORS__, and browser AI writing help.
import { test, expect } from '@playwright/test';
import { resolve } from 'node:path';
import {
  CORE_DESTINATIONS,
  attachErrorCollectors,
  navigateViaChrome,
  openPageFromAllPages,
  startWasmSiteServer,
  waitForWasmAppBoot,
  wasmRpc,
} from './lib/wasm-app-helpers.mjs';

let siteServer;
let baseUrl;

test.beforeAll(async () => {
  siteServer = await startWasmSiteServer();
  baseUrl = siteServer.baseUrl;
});

test.afterAll(async () => {
  await siteServer?.close();
});

test('rich-text paste: HTML from the clipboard becomes Markdown blocks, a javascript: link keeps only its label, Ctrl+Shift+V pastes plain text', async ({
  page,
  context,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the clipboard is driven with a hardware keyboard');
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const errors = attachErrorCollectors(page);

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  const created = await wasmRpc(page, 'page.create', { title: 'Wklejanie' });
  await wasmRpc(page, 'page.write', { pageId: created.id, content: '- Początek\n' });
  const source = async () => (await wasmRpc(page, 'page.read', { pageId: created.id })).content;
  const writeClipboard = (html, text) =>
    page.evaluate(
      async ({ h, t }) => {
        await navigator.clipboard.write([
          new ClipboardItem({
            'text/html': new Blob([h], { type: 'text/html' }),
            'text/plain': new Blob([t], { type: 'text/plain' }),
          }),
        ]);
      },
      { h: html, t: text },
    );

  const pageView = await openPageFromAllPages(page, false, 'Wklejanie');
  await pageView.getByText('Początek').first().click();
  const editor = pageView.locator('textarea.block-input').first();
  await expect(editor).toBeVisible();
  await editor.press('End');
  await editor.press('Enter');

  // A real, trusted paste of a web list with a link: two blocks, no "- - ".
  await writeClipboard(
    '<ul><li><a href="https://example.pl/zolw">Zażółć</a></li><li>gęślą <b>jaźń</b></li></ul>',
    'Zażółć\ngęślą jaźń',
  );
  await page.keyboard.press('Control+v');
  await expect
    .poll(source)
    .toBe('- Początek\n- [Zażółć](https://example.pl/zolw)\n- gęślą **jaźń**\n');

  // A paste event with a javascript: link (what a hostile page could put on the clipboard): the
  // label stays, the address does not.
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.setData('text/html', ' <a href="javascript:alert(1)">kliknij</a> <b>tu</b>');
    data.setData('text/plain', ' kliknij tu');
    document.activeElement.dispatchEvent(
      new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }),
    );
  });
  const active = pageView.locator('textarea.block-input').first();
  await expect(active).toHaveValue('gęślą **jaźń** kliknij **tu**');
  await page.keyboard.press('Escape');
  await expect.poll(source).toContain('- gęślą **jaźń** kliknij **tu**\n');
  expect(await source()).not.toContain('javascript');

  // Ctrl+Shift+V: plain text, never converted.
  await pageView.getByText('Początek').first().click();
  await expect(editor).toBeVisible();
  await editor.press('End');
  await writeClipboard(' <b>gruby</b> <i>pochyły</i>', ' gruby pochyły');
  await page.keyboard.press('Control+Shift+v');
  await expect(pageView.locator('textarea.block-input').first()).toHaveValue(
    'Początek gruby pochyły',
  );
  await page.keyboard.press('Escape');
  await expect.poll(source).toContain('- Początek gruby pochyły\n');
  expect(await source()).not.toContain('**gruby**');

  errors.assertClean();
});

test('a list that opens under a resting pointer keeps its first row selected for Enter', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'a phone has no resting pointer');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const rows = page.locator('.palette-list [role="option"]');
  const underPointer = page.locator('.palette-row:hover');
  for (const shortcut of ['Control+k', 'Control+o']) {
    // Find where the third row is drawn, close the list and let the pointer rest there.
    await page.keyboard.press(shortcut);
    const box = await rows.nth(2).boundingBox();
    await page.keyboard.press('Escape');
    await expect(rows).toHaveCount(0);
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);

    await page.keyboard.press(shortcut);
    // The browser has told the row under the pointer about it, and the first one stays selected.
    await expect(underPointer).toHaveCount(1);
    await expect(rows.first()).toHaveAttribute('aria-selected', 'true');

    await page.mouse.move(box.x + box.width / 2 + 12, box.y + box.height / 2, { steps: 4 });
    await expect(rows.nth(2)).toHaveAttribute('aria-selected', 'true');
    await page.keyboard.press('Escape');
    await expect(rows).toHaveCount(0);
  }
  errors.assertClean();
});

test("the event log's search keeps its field when the phone's keyboard makes the window low", async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'mobile', 'only a phone has an on-screen keyboard');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  await page.keyboard.press('Control+k');
  const palette = page.locator('input.palette-input');
  await palette.fill('Otwórz dziennik zdarzeń');
  await palette.press('Enter');
  const search = page.getByTestId('logs-modal').locator('.logs-filters__search input');
  await search.tap();
  await expect(search).toBeFocused();

  // `interactive-widget=resizes-content`: the keyboard takes its height from the page.
  const { width } = page.viewportSize();
  await page.setViewportSize({ width, height: 500 });
  await expect(page.getByTestId('logs-filters-toggle')).toBeVisible();
  await expect(search).toBeVisible();
  await expect(search).toBeFocused();
  await page.keyboard.type('zolw');
  await expect(search).toHaveValue('zolw');
  errors.assertClean();
});

// A phone has no way to put a page on the inspector's stack (a Shift+click follows the link there),
// but a window that gets narrow — a foldable closed, a desktop window made small — brings its stack.
test("a window made narrow keeps the inspector's stack, and a finger can use every button on it", async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the pages are stacked in a wide window');
  const errors = attachErrorCollectors(page);
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  for (const [title, content] of [
    ['Żaby', '---\ntags: [a, staw]\n---\n- Pierwsza żaba\n'],
    ['Gady', '- Sąsiedzi: [[Żaby]]\n'],
  ]) {
    const created = await wasmRpc(page, 'page.create', { title });
    await wasmRpc(page, 'page.write', { pageId: created.id, content });
  }
  await openPageFromAllPages(page, false, 'Gady');
  await page
    .getByTestId('page-view')
    .getByRole('button', { name: 'Żaby', exact: true })
    .click({ modifiers: ['Shift'] });
  const stack = page.getByTestId('inspector-stack-panel');
  await expect(stack).toContainText('Pierwsza żaba');

  await page.setViewportSize({ width: 412, height: 915 });
  await expect(stack).toHaveCount(0);
  await page.getByTestId('mobile-inspector-btn').click();
  await expect(stack).toContainText('Pierwsza żaba');

  // A button is 44 px large, or the whole 44 px square around its middle is its own.
  const missed = () =>
    stack.evaluate((panel) =>
      Array.from(panel.querySelectorAll('button'))
        .filter((button) => {
          button.scrollIntoView({ block: 'nearest' });
          const box = button.getBoundingClientRect();
          if (box.width >= 44 && box.height >= 44) return false;
          const x = box.left + box.width / 2;
          const y = box.top + box.height / 2;
          return [
            [x - 21, y - 21],
            [x + 21, y - 21],
            [x - 21, y + 21],
            [x + 21, y + 21],
          ].some(([left, top]) => !button.contains(document.elementFromPoint(left, top)));
        })
        .map((button) => button.getAttribute('aria-label') ?? button.textContent),
    );
  // (The drawer slides in: polled until it stands.)
  await expect.poll(missed).toEqual([]);

  await page.getByTestId('inspector-stack-clear').click();
  await expect(stack).not.toContainText('Pierwsza żaba');
  errors.assertClean();
});

// Intentionally omits attachErrorCollectors: this test raises a real uncaught error and unhandled
// rejection in Chromium to verify window.__BRULION_JS_ERRORS__.snapshot() captures both.
test('window.__BRULION_JS_ERRORS__ captures real uncaught errors and unhandled rejections', async ({
  page,
}) => {
  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  const before = await page.evaluate(() => window.__BRULION_JS_ERRORS__?.snapshot() ?? null);
  expect(before).not.toBeNull();
  expect(typeof before.since).toBe('string');
  expect(before.count, JSON.stringify(before.entries)).toBe(0);

  await page.evaluate(() => {
    setTimeout(() => {
      throw new TypeError('Zażółć gęślą jaźń');
    }, 0);
    void Promise.reject(new RangeError('odrzucona obietnica: żółw'));
  });

  await expect
    .poll(() => page.evaluate(() => window.__BRULION_JS_ERRORS__.snapshot().count), {
      timeout: 5_000,
    })
    .toBe(2);

  const after = await page.evaluate(() => window.__BRULION_JS_ERRORS__.snapshot());
  expect(after.entries).toHaveLength(2);
  const errEntry = after.entries.find((e) => e.kind === 'error');
  const rejEntry = after.entries.find((e) => e.kind === 'unhandledrejection');
  expect(errEntry).toBeDefined();
  expect(rejEntry).toBeDefined();
  expect(errEntry.message).toBe('TypeError: Zażółć gęślą jaźń');
  expect(rejEntry.message).toBe('RangeError: odrzucona obietnica: żółw');
  for (const entry of after.entries) {
    expect(entry.source).not.toMatch(/[/\\]/);
    expect(Number.isNaN(Date.parse(entry.at))).toBe(false);
  }
});

/** Settings → AI: an OpenAI-compatible provider on a host that exists only for `page.route`. */
async function configureWritingProvider(page) {
  await page.keyboard.press('Escape');
  const settingsDest = CORE_DESTINATIONS.find((d) => d.id === 'settings');
  await navigateViaChrome(page, false, settingsDest);
  const settingsView = page.getByTestId('settings-view');
  await settingsView.getByTestId('settings-nav-ai').click();
  await page.getByTestId('settings-ai-provider-openai').click();
  await page.getByTestId('ai-base-url-input').fill('https://writer.e2e.test/v1');
  await page.getByTestId('ai-model-input').fill('writer-e2e');
  await page.getByTestId('ai-api-key-input').fill('sk-e2e-not-a-real-key');
  await page.getByTestId('ai-save-btn').click();
  await expect(page.getByTestId('ai-clear-api-key-btn')).toBeVisible();
}

/** A block of the seeded journal → its menu → the writing assistant. */
async function openWritingDialogOnJournalBlock(page) {
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+k');
  const palette = page.locator('input.palette-input');
  await palette.fill('Dziennik');
  await page.locator('.palette-list [role="option"]').filter({ hasText: 'Dziennik' }).first().click();
  const journal = page.getByTestId('journal-view');
  await expect(journal).toBeVisible();
  // The start of the block, away from the link at its end.
  await journal
    .getByText('Poranny przegląd notatnika w przeglądarce')
    .first()
    .click({ button: 'right', position: { x: 24, y: 8 } });
  await page.getByTestId('block-menu-ai-writing').click();
  await expect(page.getByTestId('writing-dialog')).toBeVisible();
  return journal;
}

test('writing help in the browser edition asks the AI provider with the prompt Rust builds, and shows its errors instead of making an answer up', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the block menu is opened by right click');
  const errors = attachErrorCollectors(page);
  const OWN = 'Użyj oficjalnego rejestru, zażółć';

  // A provider on a host that does not exist: the page's own `fetch` reaches this route alone.
  const requests = [];
  let failing = false;
  const cors = {
    'access-control-allow-origin': '*',
    'access-control-allow-headers': '*',
    'access-control-allow-methods': 'POST, OPTIONS',
  };
  await page.route('https://writer.e2e.test/**', async (route) => {
    const request = route.request();
    if (request.method() === 'OPTIONS') {
      await route.fulfill({ status: 204, headers: cors });
      return;
    }
    requests.push(JSON.parse(request.postData() ?? '{}'));
    if (failing) {
      await route.fulfill({
        status: 500,
        headers: { ...cors, 'content-type': 'application/json' },
        body: JSON.stringify({ error: { message: 'simulated outage' } }),
      });
      return;
    }
    await route.fulfill({
      status: 200,
      headers: { ...cors, 'content-type': 'application/json' },
      body: JSON.stringify({
        model: 'writer-e2e',
        choices: [{ message: { role: 'assistant', content: 'Willkommen bei Brulion — Zażółć gęślą jaźń.' } }],
        usage: { prompt_tokens: 10, completion_tokens: 8 },
      }),
    });
  });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);

  await configureWritingProvider(page);
  const journal = await openWritingDialogOnJournalBlock(page);
  const dialog = page.getByTestId('writing-dialog');

  // Translate into German, with the user's own words: the request holds both.
  await page.getByTestId('writing-preset-translate').click();
  await page.getByTestId('writing-translate-lang').selectOption('German');
  await page.getByTestId('writing-instruction').fill(OWN);
  await page.getByTestId('writing-generate').click();
  await expect(page.getByTestId('writing-replace')).toBeEnabled();
  expect(requests).toHaveLength(1);
  const sent = requests[0];
  expect(sent.model).toBe('writer-e2e');
  expect(sent.max_tokens).toBeGreaterThanOrEqual(1000);
  expect(sent.messages[0]).toMatchObject({ role: 'system' });
  expect(sent.messages[0].content).toContain('writing assistant of the notes app Brulion');
  const prompt = sent.messages[1].content;
  expect(prompt).toContain('Translate it into German.');
  expect(prompt).toContain(OWN);
  expect(prompt).toContain('<text>\nPoranny przegląd notatnika w przeglądarce');
  expect(prompt.indexOf(OWN)).toBeLessThan(prompt.indexOf('<text>'));
  await expect(dialog).toContainText('Willkommen bei Brulion');

  // The provider fails: an error, and no suggestion is made up beside the earlier one's place.
  failing = true;
  await page.getByTestId('writing-retry').click();
  await expect(page.getByTestId('writing-error')).toContainText('500');
  expect(requests).toHaveLength(2);
  await expect(page.getByTestId('writing-retry')).toBeFocused();
  failing = false;
  await page.keyboard.press('Enter');
  await expect.poll(() => requests.length).toBe(3);
  await expect(page.getByTestId('writing-error')).toHaveCount(0);
  await expect(page.getByTestId('writing-replace')).toBeEnabled();

  // Used: Replace writes it into the note and closes the dialog without a question.
  await page.getByTestId('writing-replace').click();
  await expect(dialog).toHaveCount(0);
  await expect(journal).toContainText('Willkommen bei Brulion');
  // The provider's 500 is logged by the browser as a failed resource: caused on purpose.
  errors.assertClean([/Failed to load resource.*500/]);
});

test('writing help in the browser edition: Esc stops the request at the provider, and the answer that comes later is dropped', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name === 'mobile', 'the block menu is opened by right click');
  const errors = attachErrorCollectors(page);
  const cors = {
    'access-control-allow-origin': '*',
    'access-control-allow-headers': '*',
    'access-control-allow-methods': 'POST, OPTIONS',
  };
  let release;
  const held = new Promise((resolve) => {
    release = resolve;
  });
  let started = 0;
  await page.route('https://writer.e2e.test/**', async (route) => {
    if (route.request().method() === 'OPTIONS') {
      await route.fulfill({ status: 204, headers: cors });
      return;
    }
    started += 1;
    await held;
    await route.fulfill({
      status: 200,
      headers: { ...cors, 'content-type': 'application/json' },
      body: JSON.stringify({ model: 'writer-e2e', choices: [{ message: { content: 'Spóźniona odpowiedź.' } }] }),
    }).catch(() => {});
  });
  // The page's own fetch ends when the request is aborted: the browser reports it as failed.
  const failed = [];
  page.on('requestfailed', (request) => {
    if (request.url().startsWith('https://writer.e2e.test/')) failed.push(request.failure()?.errorText ?? '');
  });

  await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
  await waitForWasmAppBoot(page);
  await configureWritingProvider(page);
  await openWritingDialogOnJournalBlock(page);

  try {
    await page.getByTestId('writing-preset-shorter').click();
    await expect.poll(() => started).toBe(1);
    await expect(page.getByTestId('writing-cancel')).toHaveText('Zatrzymaj');
    // Esc stops the answer that is coming and ends its request.
    await page.keyboard.press('Escape');
    await expect.poll(() => failed.length).toBeGreaterThan(0);
    expect(failed[0]).toMatch(/ABORTED/i);
    await expect(page.getByTestId('writing-cancel')).toHaveText('Anuluj');
    release();
    await page.waitForTimeout(300);
    await expect(page.getByTestId('writing-replace')).toBeDisabled();
    await expect(page.getByTestId('writing-dialog')).not.toContainText('Spóźniona odpowiedź.');
    errors.assertClean([/Failed to load resource|ERR_ABORTED/]);
  } finally {
    // The held route is let go whatever happened above, so the page can end.
    release();
  }
});
