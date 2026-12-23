// SPDX-License-Identifier: MIT
//
// Minimal Chrome DevTools Protocol client over Node 22's built-in `fetch` and `WebSocket` (no npm
// packages). Android's WebView serves CDP on the abstract socket
// `webview_devtools_remote_<pid>` once the app enabled `WebView.setWebContentsDebuggingEnabled`
// (the BRULION_ANDROID_E2E=1 build does); `adb forward` makes it a local TCP port.
//
// Node's WebSocket sends no `Origin` header, which is what DevTools wants: Chromium refuses a
// handshake carrying an origin it does not know.

/** Lists the inspectable targets behind a forwarded DevTools port (`/json`). */
export async function listTargets(port) {
  const res = await fetch(`http://127.0.0.1:${port}/json`, { signal: AbortSignal.timeout(5000) });
  if (!res.ok) throw new Error(`DevTools /json answered HTTP ${res.status}`);
  return res.json();
}

/**
 * The app's page on the screen among DevTools targets, or undefined while there is none.
 *
 * Android's WebView describes each target as JSON: `{"attached":true,"visible":true,…}`. When
 * Android makes the activity anew (font size, display size, an overlay change), the app loads its
 * page in a new WebView and the old one stays listed until the garbage collector takes it: with
 * `attached: false`, but still `visible: true`.
 */
export function pickPage(targets) {
  return targets.find((t) => {
    if (t.type !== 'page' || !t.webSocketDebuggerUrl) return false;
    if (!/^https?:\/\/tauri\.localhost/.test(t.url)) return false;
    const { attached, visible } = describePage(t);
    return attached === true && visible === true;
  });
}

function describePage(target) {
  try {
    return JSON.parse(target.description) ?? {};
  } catch {
    return {}; // no description (yet): not known to be on the screen
  }
}

export class CdpSession {
  #ws;
  #nextId = 1;
  #pending = new Map();
  #listeners = new Map();
  closed = false;

  constructor(ws) {
    this.#ws = ws;
    ws.addEventListener('message', (ev) => this.#onMessage(ev.data));
    ws.addEventListener('close', () => {
      this.closed = true;
      for (const { reject, method } of this.#pending.values()) {
        reject(new Error(`CDP connection closed during ${method}`));
      }
      this.#pending.clear();
    });
  }

  static connect(webSocketDebuggerUrl, timeoutMs = 10_000) {
    return new Promise((resolve, reject) => {
      const ws = new WebSocket(webSocketDebuggerUrl);
      const timer = setTimeout(() => {
        ws.close();
        reject(new Error(`CDP WebSocket ${webSocketDebuggerUrl} did not open in ${timeoutMs} ms`));
      }, timeoutMs);
      ws.addEventListener('open', () => {
        clearTimeout(timer);
        resolve(new CdpSession(ws));
      });
      ws.addEventListener('error', (ev) => {
        clearTimeout(timer);
        reject(new Error(`CDP WebSocket error: ${ev.message ?? ev.error?.message ?? 'refused'}`));
      });
    });
  }

  #onMessage(data) {
    const msg = JSON.parse(typeof data === 'string' ? data : Buffer.from(data).toString('utf8'));
    if (msg.id !== undefined) {
      const entry = this.#pending.get(msg.id);
      if (!entry) return;
      this.#pending.delete(msg.id);
      clearTimeout(entry.timer);
      if (msg.error) {
        entry.reject(new Error(`${entry.method}: ${msg.error.message} ${msg.error.data ?? ''}`));
      } else {
        entry.resolve(msg.result);
      }
      return;
    }
    for (const listener of this.#listeners.get(msg.method) ?? []) {
      listener(msg.params);
    }
  }

  /** Sends one CDP command and resolves with its result. */
  send(method, params = {}, timeoutMs = 30_000) {
    if (this.closed) return Promise.reject(new Error(`CDP connection is closed (${method})`));
    const id = this.#nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        reject(new Error(`CDP ${method} timed out after ${timeoutMs} ms`));
      }, timeoutMs);
      this.#pending.set(id, { resolve, reject, method, timer });
      this.#ws.send(JSON.stringify({ id, method, params }));
    });
  }

  on(method, listener) {
    const list = this.#listeners.get(method) ?? [];
    list.push(listener);
    this.#listeners.set(method, list);
  }

  off(method, listener) {
    const list = this.#listeners.get(method) ?? [];
    this.#listeners.set(method, list.filter((l) => l !== listener));
  }

  close() {
    if (!this.closed) this.#ws.close();
    this.closed = true;
  }
}

/**
 * A session with the app's page on the screen. Before each command it looks which page that is, and
 * when Android made the window anew it connects to the new page; listeners move along. While no page
 * is on the screen (the app is in the background) it stays with the last one.
 */
export class PageSession {
  #port;
  #io;
  #session = null;
  #targetId = null;
  #ended = false;
  #following = null;
  #listeners = [];

  /** `io` stands in for DevTools in the unit tests. */
  constructor(port, io = { listTargets, connect: (url) => CdpSession.connect(url) }) {
    this.#port = port;
    this.#io = io;
  }

  get closed() {
    return this.#session === null || this.#session.closed;
  }

  /** Connects to the page on the screen; false while there is none. */
  async follow() {
    this.#following ??= this.#connectToCurrent().finally(() => {
      this.#following = null;
    });
    return this.#following;
  }

  async #connectToCurrent() {
    if (this.#ended) return false;
    const page = pickPage(await this.#io.listTargets(this.#port).catch(() => []));
    if (!page) return false;
    if (page.id === this.#targetId && !this.closed) return true;
    const session = await this.#io.connect(page.webSocketDebuggerUrl);
    try {
      for (const { method, listener } of this.#listeners) session.on(method, listener);
      await session.send('Runtime.enable');
      await session.send('Page.enable');
      await waitForDocument(session);
    } catch (err) {
      session.close();
      throw err;
    }
    // Ended while the page was being connected to: nobody would close this one.
    if (this.#ended) {
      session.close();
      return false;
    }
    this.#session?.close();
    this.#session = session;
    this.#targetId = page.id;
    return true;
  }

  async send(method, params, timeoutMs) {
    await this.follow();
    if (this.#ended) throw new Error(`the session was ended (${method})`);
    if (!this.#session) throw new Error(`no page of the app is on the screen (${method})`);
    return this.#session.send(method, params, timeoutMs);
  }

  on(method, listener) {
    const entry = { method, listener };
    this.#listeners.push(entry);
    this.#session?.on(method, listener);
    return () => {
      this.#listeners = this.#listeners.filter((l) => l !== entry);
      this.#session?.off(method, listener);
    };
  }

  close() {
    this.#ended = true;
    this.#session?.close();
  }
}

async function waitForDocument(session, timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    // Rejected while the page navigates away from its first empty document: ask again.
    const answer = await session
      .send('Runtime.evaluate', {
        expression: "document.readyState === 'complete' && !!document.body",
        returnByValue: true,
      })
      .catch((err) => {
        if (session.closed) throw err;
        return null;
      });
    if (answer?.result?.value === true) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`the page did not load in ${timeoutMs} ms`);
}
