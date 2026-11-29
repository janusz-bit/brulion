// The AI chat in the web build, in Chromium and Firefox (docs/WEB.md "Browser tests (Playwright)"):
// the assistant on an OpenAI-compatible server of the test's own (lib/servers.mjs `ai`: another
// site, with CORS). A new conversation's route with its prompt (`?route=` in a tab marked for tests,
// with `?selftest=chat`: the chat's report, window.brulionChatSelfTest — src/app/diag/webselftest.h)
// sends it once the notebook is ready; it reaches the server as the browser sends it — the model,
// the words, from the site's origin — and, with another tab in front, the answer comes as the
// browser's notification: the chat asks for it (the report's `notified`) and WasmNotifier makes it.
// The notifications are recorded around the browser's own by an init script (Firefox under
// Playwright has no permission to grant); the browser's notification itself is
// scripts/wasm-smoke.mjs --notify's.
import { expect, test } from './lib/fixtures.mjs';
import { openApp, requireWebGl2, TODAY, waitGlobal } from './lib/brulion.mjs';
import { seed, settingsIni } from './lib/idbfs.mjs';

const ANSWER = 'Odpowiedź z serwera testowego.';
const PROMPT = 'Powiedz coś dobrego o żółwiach';

/** Every notification the page makes, in window.__brulionNotes ({title, body, tag}). */
async function recordNotifications(page) {
  await page.addInitScript(() => {
    const Real = window.Notification;
    window.__brulionNotes = [];
    function Recorded(title, options) {
      window.__brulionNotes.push({ title, body: options && options.body, tag: options && options.tag });
      try {
        return new Real(title, options);
      } catch {
        return { close() {}, set onclick(_) {}, set onclose(_) {} };
      }
    }
    Object.defineProperty(Recorded, 'permission', { get: () => 'granted' });
    Recorded.requestPermission = () => Promise.resolve('granted');
    window.Notification = Recorded;
  });
}

test.describe('Czat AI w przeglądarce', () => {
  test('wiadomość do serwera AI, odpowiedź jako powiadomienie, gdy z przodu jest inna karta',
    async ({ page, context, servers, watched, browserName }) => { // eslint-disable-line no-unused-vars
      const { page: site, ai } = servers;
      await requireWebGl2(page, site.origin, browserName);
      servers.reset();
      if (browserName === 'chromium') await context.grantPermissions(['notifications'], { origin: site.origin });
      await recordNotifications(page);
      await seed(page, site.origin, {
        files: { [`journals/${TODAY}.md`]: '- Zażółć gęślą jaźń\n' },
        settings: settingsIni(`\n[extensions]\nasystent=true\n\n[ai]\nprovider=openai\nbaseUrl=${ai.origin}/v1\nmodel=fake\n`),
      });
      await openApp(page, site.origin, { selftest: 'chat', route: { view: 'chat', new: true, prompt: PROMPT } });

      // Sent: a conversation written, no failure shown.
      const sent = await waitGlobal(page, 'brulionChatSelfTest', '(v) => v.sent.length > 0 || v.failures.length > 0');
      expect(sent.failures, 'what the chat said went wrong').toEqual([]);
      expect(sent.sent).toHaveLength(1);
      expect(sent.sent[0]).toMatch(/^AI\/.+\.md$/);
      await expect.poll(() => ai.state.bodies.length, { timeout: 60_000, message: 'the message reached the AI server' })
        .toBeGreaterThan(0);
      const body = ai.state.bodies[0];
      expect(body.model).toBe('fake');
      expect(JSON.stringify(body.messages)).toContain(PROMPT);
      const posts = ai.requests.filter((r) => r.method === 'POST');
      expect(posts.map((r) => r.path)).toEqual(['/v1/chat/completions']);
      expect(posts[0].headers.origin).toBe(site.origin);

      // Another tab in front while the server is still writing (it answers after ai.state.delayMs).
      const other = await context.newPage();
      await other.goto(`${site.origin}/__blank.html`);
      await other.bringToFront();
      // (Headless browsers keep both tabs shown and focused: the page is told it is hidden, as the
      // browser says when another tab is in front — the app's state follows it, followPageActivity.)
      await page.evaluate(() => {
        Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' });
        Object.defineProperty(document, 'hidden', { configurable: true, get: () => true });
        document.dispatchEvent(new Event('visibilitychange'));
      });
      const notified = await waitGlobal(page, 'brulionChatSelfTest', '(v) => v.notified.length > 0 || v.failures.length > 0');
      expect(notified.failures, 'what the chat said went wrong').toEqual([]);
      expect(notified.notified[0].path).toBe(sent.sent[0]);
      expect(notified.notified[0].text).toContain(ANSWER);
      await expect.poll(() => page.evaluate(() => window.__brulionNotes), {
        timeout: 30_000, message: 'the browser\'s notification of the answer',
      }).toContainEqual(expect.objectContaining({ body: expect.stringContaining(ANSWER) }));
      const notes = await page.evaluate(() => window.__brulionNotes);
      expect(notes.filter((n) => (n.body || '').includes(ANSWER)), 'one notification of the answer').toHaveLength(1);
      await other.close();
    });
});
