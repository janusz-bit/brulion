// SPDX-License-Identifier: MIT
//
// Drives the real Brulion Android app (Tauri v2: Rust library + system WebView + the
// brulion-android Kotlin plugin) through adb and the WebView's Chrome DevTools Protocol.
// Input goes through CDP's Input domain (trusted touch, key and IME text events, as a finger
// and a keyboard give them), never through synthetic DOM events. State is read from the DOM
// (`data-testid` attributes and visible text) and from the app's own RPC.

import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { Adb, PACKAGE, sleep } from './adb.mjs';
import { PageSession } from './cdp.mjs';

/** CSS selector of a `data-testid`. */
export const tid = (id) => `[data-testid="${id}"]`;

const KEYS = {
  Enter: { key: 'Enter', code: 'Enter', keyCode: 13, text: '\r' },
  Backspace: { key: 'Backspace', code: 'Backspace', keyCode: 8 },
  Escape: { key: 'Escape', code: 'Escape', keyCode: 27 },
  Tab: { key: 'Tab', code: 'Tab', keyCode: 9 },
};

/**
 * Where to tap a slider (`<input type="range">`) for `value`: `box` as `locate` gives it. The thumb
 * stays within the track, so its middle goes from half a thumb's width to that much before the end.
 */
export function sliderPoint(box, { min, max, value, thumb = 16 }) {
  const part = (value - min) / (max - min);
  return { x: box.x - box.w / 2 + thumb / 2 + part * (box.w - thumb), y: box.y };
}

export class BrulionApp {
  /**
   * @param {object} options
   * @param {Adb} options.adb
   * @param {string} options.artifactsDir  screenshots and logs go here
   * @param {number} [options.port]  local TCP port for the forwarded DevTools socket
   */
  constructor({ adb, artifactsDir, port }) {
    this.adb = adb;
    this.artifactsDir = artifactsDir;
    this.port = port ?? 9300 + Math.floor(Math.random() * 500);
    this.cdp = null;
    this.shotIndex = 0;
  }

  // --- app lifecycle -------------------------------------------------------------------------

  async install(apkPath) {
    await this.adb.run(['install', '-r', '-t', apkPath], { timeoutMs: 300_000 });
  }

  /** Wipes the app's data (notebook, settings): the next launch is a first run. */
  async clearData() {
    await this.disconnect();
    await this.adb.shell(`pm clear ${PACKAGE}`);
  }

  async launcherActivity() {
    if (!this.component) {
      const out = await this.adb.shell(`cmd package resolve-activity --brief ${PACKAGE}`);
      const line = out
        .trim()
        .split('\n')
        .map((l) => l.trim())
        .findLast((l) => l.startsWith(`${PACKAGE}/`));
      this.component = line ?? `${PACKAGE}/.MainActivity`;
    }
    return this.component;
  }

  /** Starts (or brings to front) the app and connects to its WebView. */
  async launch() {
    const component = await this.launcherActivity();
    await this.adb.shell(`am start -W -n ${component}`);
    // After Back finishes MainActivity, tao calls exit(0); on API 34 emulators libEGL_emulation
    // can spend ~1s in crash_dump64 before ActivityManager reaps the dying PID. If `am start`
    // raced with that teardown and delivered into the dying process, retry once after it exits.
    try {
      await this.connect({ timeoutMs: 25_000 });
    } catch (err) {
      if ((await this.adb.pidOf()) === null) {
        await this.adb.shell(`am start -W -n ${component}`);
        await this.connect({ timeoutMs: 45_000 });
      } else {
        throw err;
      }
    }
  }

  /**
   * Ends the app's process. Android starts another one when it was just binding the service of a
   * job of the app (`BackgroundCheckJob`, scheduled anew at each start, because a force-stop
   * cancels it), and that one stays: it is stopped as well.
   */
  async forceStop() {
    await this.disconnect();
    const stop = () => this.adb.shell(`am force-stop ${PACKAGE}`);
    let stopped = await this.adb.pidOf();
    await stop();
    await waitUntil(
      async () => {
        const pid = await this.adb.pidOf();
        if (pid !== null && pid !== stopped) {
          stopped = pid;
          await stop();
        }
        return pid === null;
      },
      { timeoutMs: 15_000, message: 'the app process to end after am force-stop' },
    );
  }

  /**
   * Removes a `localStorage` entry and leaves the app started without it. Chromium writes a
   * process's first change to the disk 5 s later, but the next ones a minute apart: the removal is
   * therefore made at the beginning of a new process, and the start after it has to confirm it.
   */
  async removeStored(key) {
    await waitUntil(
      async () => {
        await this.forceStop();
        await this.launch();
        // (`waitFor`: a page that has only begun to load has no storage yet.)
        const { stored } = await this.waitFor(
          (k) => {
            const value = window.localStorage.getItem(k);
            window.localStorage.removeItem(k);
            return { stored: value };
          },
          { args: [key], message: `the stored ${key}` },
        );
        if (stored !== null) await sleep(6_000);
        return stored === null;
      },
      { timeoutMs: 120_000, message: `a start without the stored ${key}` },
    );
  }

  async isForeground() {
    return (await this.adb.resumedActivity()).startsWith(`${PACKAGE}/`);
  }

  // --- DevTools connection -------------------------------------------------------------------

  /**
   * Forwards `webview_devtools_remote_<pid>` to a local port and opens a CDP session with the app's
   * page on the screen, which follows the app to a new page when Android makes its window anew.
   */
  async connect({ timeoutMs = 60_000 } = {}) {
    await this.disconnect();
    const pid = await waitUntil(() => this.adb.pidOf(), {
      timeoutMs,
      message: `the ${PACKAGE} process`,
    });
    this.pid = pid;
    await this.adb.forward(this.port, `localabstract:webview_devtools_remote_${pid}`);
    const session = new PageSession(this.port);
    await waitUntil(() => session.follow(), {
      timeoutMs,
      message: `the app's WebView page on DevTools port ${this.port} (pid ${pid})`,
    });
    this.cdp = session;
  }

  async disconnect() {
    if (this.cdp) {
      this.cdp.close();
      this.cdp = null;
    }
    await this.adb.removeForward(this.port);
  }

  // --- reading the page ----------------------------------------------------------------------

  /**
   * Evaluates a function (or expression string) in the page and returns its JSON value.
   * A function is called with `args` serialised as JSON.
   */
  async evaluate(fnOrExpr, ...args) {
    if (!this.cdp) throw new Error('not connected to the app (call launch() or connect())');
    const expression =
      typeof fnOrExpr === 'function'
        ? `(${fnOrExpr.toString()})(...${JSON.stringify(args)})`
        : fnOrExpr;
    const { result, exceptionDetails } = await this.cdp.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
      userGesture: false,
    });
    if (exceptionDetails) {
      const text = exceptionDetails.exception?.description ?? exceptionDetails.text;
      throw new Error(`page evaluation failed: ${text}`);
    }
    return result.value;
  }

  /** Waits until `fn` evaluated in the page returns a truthy value and returns that value. */
  waitFor(fn, { timeoutMs = 20_000, message, args = [] } = {}) {
    return waitUntil(() => this.evaluate(fn, ...args).catch(() => undefined), {
      timeoutMs,
      message: message ?? `page condition ${String(fn).slice(0, 120)}`,
    });
  }

  waitForSelector(selector, options = {}) {
    return this.waitFor(
      (sel) => {
        const el = document.querySelector(sel);
        if (!el) return false;
        const r = el.getBoundingClientRect();
        return r.width > 0 && r.height > 0;
      },
      { message: `${selector} to be visible`, ...options, args: [selector] },
    );
  }

  waitForGone(selector, options = {}) {
    return this.waitFor((sel) => !document.querySelector(sel), {
      message: `${selector} to go away`,
      ...options,
      args: [selector],
    });
  }

  exists(selector) {
    return this.evaluate((sel) => !!document.querySelector(sel), selector);
  }

  /** Visible text of the whole document (what a user could read). */
  bodyText() {
    return this.evaluate(() => document.body.innerText);
  }

  /** Calls the app's typed RPC (`web/src/rpc/protocol.ts`) the way its own frontend does. */
  rpc(method, params = {}) {
    return this.evaluate(
      (m, p) => window.__TAURI_INTERNALS__.invoke('rpc', { method: m, params: p }),
      method,
      params,
    );
  }

  // --- input ---------------------------------------------------------------------------------

  /**
   * Scrolls the element into view and returns the centre of its box in CSS pixels, or null when
   * it is missing or has no box. `selector` may also be `{ text, within }`: the innermost
   * element under `within` whose own visible text equals `text`.
   */
  locate(selector) {
    return this.evaluate((sel) => {
      let el = null;
      if (typeof sel === 'string') {
        el = document.querySelector(sel);
      } else {
        const root = sel.within ? document.querySelector(sel.within) : document.body;
        const all = root ? [...root.querySelectorAll('*')] : [];
        el =
          all.findLast((e) => e.innerText?.trim() === sel.text && e.getBoundingClientRect().width > 0) ??
          null;
      }
      if (!el) return null;
      el.scrollIntoView({ block: 'center', inline: 'center' });
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) return null;
      return { x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height };
    }, selector);
  }

  /** `locate`, once the element stands still: a list being filtered moves its rows. */
  locateStill(selector, { timeoutMs = 20_000 } = {}) {
    let last = null;
    return waitUntil(
      async () => {
        const now = await this.locate(selector);
        const still = now && last && now.x === last.x && now.y === last.y;
        last = now;
        return still ? now : null;
      },
      { timeoutMs, intervalMs: 100, message: `${JSON.stringify(selector)} to tap` },
    );
  }

  /**
   * A finger tap at the element's centre (CDP touch events: a trusted pointer/touch/click), once
   * the element stands still.
   */
  async tap(selector, options = {}) {
    const box = await this.locateStill(selector, options);
    await this.tapAt(box.x, box.y);
    return box;
  }

  /** Sets a slider with a tap on its track. */
  async tapSlider(selector, value) {
    const box = await this.locateStill(selector);
    const range = await this.evaluate((sel) => {
      const { min, max } = document.querySelector(sel);
      return { min: Number(min), max: Number(max) };
    }, selector);
    const { x, y } = sliderPoint(box, { ...range, value });
    await this.tapAt(x, y);
    await this.waitFor((sel, wanted) => Number(document.querySelector(sel).value) === wanted, {
      args: [selector, value],
      message: `${selector} to be ${value}`,
    });
  }

  async tapAt(x, y) {
    const point = { x, y, radiusX: 4, radiusY: 4, force: 1, id: 0 };
    await this.cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [point] });
    await sleep(60);
    await this.cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await sleep(150);
  }

  /** A mouse click at the element's centre (for desktop-only affordances). */
  async click(selector) {
    const box = await waitUntil(() => this.locate(selector), { message: `${selector} to click` });
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
      await this.cdp.send('Input.dispatchMouseEvent', {
        type,
        x: box.x,
        y: box.y,
        button: type === 'mouseMoved' ? 'none' : 'left',
        clickCount: type === 'mouseMoved' ? 0 : 1,
      });
    }
  }

  /** Commits text as the keyboard's IME does (`Input.insertText`: beforeinput/input events). */
  async insertText(text) {
    await this.cdp.send('Input.insertText', { text });
    await sleep(100);
  }

  /** Presses one key (Enter, Backspace, Escape, Tab) with keydown/keypress/keyup. */
  async press(name) {
    const key = KEYS[name];
    if (!key) throw new Error(`unknown key ${name}`);
    const base = {
      key: key.key,
      code: key.code,
      windowsVirtualKeyCode: key.keyCode,
      nativeVirtualKeyCode: key.keyCode,
    };
    await this.cdp.send('Input.dispatchKeyEvent', {
      type: key.text ? 'keyDown' : 'rawKeyDown',
      ...base,
      ...(key.text ? { text: key.text, unmodifiedText: key.text } : {}),
    });
    await this.cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
    await sleep(100);
  }

  /** Presses Android's system Back button. */
  async systemBack() {
    await this.adb.shell('input keyevent KEYCODE_BACK');
    await sleep(500);
  }

  // --- artifacts -----------------------------------------------------------------------------

  /**
   * Saves a PNG of the current step to the artifacts folder: the WebView's own rendering over
   * CDP when connected, else (or with `device: true`) the device screen with its system bars.
   */
  async screenshot(name, { device = false } = {}) {
    await mkdir(this.artifactsDir, { recursive: true });
    const file = path.join(
      this.artifactsDir,
      `${String(++this.shotIndex).padStart(2, '0')}-${name.replace(/[^\w.-]+/g, '-')}.png`,
    );
    let png = null;
    if (!device && this.cdp && !this.cdp.closed) {
      const res = await this.cdp
        .send('Page.captureScreenshot', { format: 'png' }, 20_000)
        .catch(() => null);
      if (res?.data) png = Buffer.from(res.data, 'base64');
    }
    png ??= await this.adb.screencap();
    await writeFile(file, png);
    return file;
  }

  /** Writes the device log (and a device screenshot) for a failed step. */
  async saveFailureArtifacts(name) {
    await mkdir(this.artifactsDir, { recursive: true });
    const safe = name.replace(/[^\w.-]+/g, '-');
    const log = await this.adb.logcat().catch((e) => `logcat failed: ${e.message}`);
    await writeFile(path.join(this.artifactsDir, `FAILED-${safe}.logcat.txt`), log);
    await this.screenshot(`FAILED-${safe}`, { device: true }).catch(() => {});
  }
}

/** Polls `fn` until it returns a truthy value; throws with `message` after `timeoutMs`. */
export async function waitUntil(fn, { timeoutMs = 20_000, intervalMs = 250, message = 'condition' } = {}) {
  const deadline = Date.now() + timeoutMs;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const value = await fn();
      if (value) return value;
    } catch (err) {
      lastError = err;
    }
    await sleep(intervalMs);
  }
  throw new Error(
    `timed out after ${timeoutMs} ms waiting for ${message}${lastError ? ` (last error: ${lastError.message})` : ''}`,
  );
}

export { Adb, PACKAGE, sleep };
