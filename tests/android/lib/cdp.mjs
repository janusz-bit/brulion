// SPDX-License-Identifier: AGPL-3.0-or-later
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
    return () => this.#listeners.set(method, list.filter((l) => l !== listener));
  }

  close() {
    if (!this.closed) this.#ws.close();
    this.closed = true;
  }
}
