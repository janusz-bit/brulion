// cdp.mjs — a minimal Chrome DevTools Protocol client and real-input helpers for the UX benchmark's
// Obsidian and T3 Code drivers (docs/UX-BENCHMARK.md). Node ≥ 22 (built-in WebSocket and fetch), no
// npm packages: the same approach as tests/app/uibench/obsidian-shots.mjs, whose Cdp class this is.
//
// Every input goes through Input.dispatch* (a real click, key or text), never a DOM .click(), so the
// apps see what a user's device sends; the helpers find the target's box in the page first.
import { spawn } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export const J = (v) => JSON.stringify(v);

export class Cdp {
  constructor(url) {
    this.ws = new WebSocket(url);
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = [];
    this.ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject, timer } = this.pending.get(msg.id);
        clearTimeout(timer);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(`${msg.error.message} (${msg.error.code})`));
        else resolve(msg.result);
      } else if (msg.method) {
        for (const l of this.listeners) l(msg);
      }
    });
    this.ws.addEventListener('close', () => {
      for (const { reject, timer } of this.pending.values()) {
        clearTimeout(timer);
        reject(new Error('DevTools connection closed'));
      }
      this.pending.clear();
    });
  }
  open() {
    return new Promise((resolve, reject) => {
      this.ws.addEventListener('open', resolve, { once: true });
      this.ws.addEventListener('error', () => reject(new Error('DevTools connection failed')), { once: true });
    });
  }
  send(method, params = {}, timeoutMs = 60000) {
    const id = this.nextId++;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`${method}: no answer in ${timeoutMs} ms`));
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
    });
  }
  on(fn) {
    this.listeners.push(fn);
  }
  close() {
    try { this.ws.close(); } catch { /* gone */ }
  }
}

// The DevTools port a Chromium-based program just started on writes into its user data folder
// (DevToolsActivePort, removed before the launch): another browser or Obsidian on the machine is
// never driven by mistake.
export async function waitForPage(userDataDir, child, match, timeoutMs = 60000) {
  const deadline = Date.now() + timeoutMs;
  const portFile = join(userDataDir, 'DevToolsActivePort');
  let last = '';
  let port = 0;
  while (Date.now() < deadline) {
    if (child && child.exitCode !== null) throw new Error(`the program exited with ${child.exitCode}: ${child.log?.() ?? ''}`);
    try {
      if (!port) port = Number(readFileSync(portFile, 'utf8').split('\n')[0]) || 0;
      if (port) {
        const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
        const page = list.find((t) => t.type === 'page' && match(t.url));
        if (page) return { page, port };
        last = list.map((t) => `${t.type} ${t.url}`).join(', ');
      } else {
        last = `no ${portFile} yet`;
      }
    } catch (e) {
      last = e.message;
    }
    await sleep(300);
  }
  throw new Error(`no page in ${timeoutMs} ms (${last})`);
}

// The caller's desktop session and Electron host hooks stay out of every child: no Wayland or X
// display of the user's (the programs run headless or on Xvfb), no session bus or keyring, and no
// host Electron/browser hooks (ELECTRON_RUN_AS_NODE=1 would launch Obsidian's Electron binary in
// plain Node mode; CHROME_DEVEL_SANDBOX, T3_ACP_MCP_NODE and BROWSER come from the caller's shell).
export const SESSION_VARS = ['WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DISPLAY', 'DBUS_SESSION_BUS_ADDRESS',
  'XDG_SESSION_TYPE', 'XDG_CURRENT_DESKTOP', 'DESKTOP_SESSION', 'GNOME_KEYRING_CONTROL', 'SSH_AUTH_SOCK',
  'XDG_RUNTIME_DIR', 'ELECTRON_RUN_AS_NODE', 'CHROME_DEVEL_SANDBOX', 'T3_ACP_MCP_NODE', 'BROWSER'];

// `minimal` keeps nothing of the caller's environment but what is given (and the locale): for
// programs that would otherwise find the caller's agents, credentials or settings through it.
export function isolatedEnv(home, { minimal = false, ...extra } = {}) {
  const env = minimal ? { LANG: process.env.LANG ?? 'C.UTF-8' } : { ...process.env };
  for (const v of SESSION_VARS) delete env[v];
  return {
    ...env,
    HOME: home,
    XDG_CONFIG_HOME: join(home, '.config'),
    XDG_DATA_HOME: join(home, '.local/share'),
    XDG_CACHE_HOME: join(home, '.cache'),
    XDG_STATE_HOME: join(home, '.local/state'),
    TZ: 'Europe/Warsaw',
    ...extra,
  };
}

export function spawnLogged(cmd, args, options) {
  const child = spawn(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'], detached: true, ...options });
  let log = '';
  const keep = (b) => { log = (log + b.toString()).slice(-40000); };
  child.stdout?.on('data', keep);
  child.stderr?.on('data', keep);
  child.log = () => log;
  return child;
}

export function killTree(child) {
  if (!child || child.exitCode !== null) return;
  try { process.kill(-child.pid, 'SIGTERM'); } catch { /* gone */ }
}

export function freshDir(dir) {
  rmSync(dir, { recursive: true, force: true });
}

// A page driven by real input. `cdp` is connected to one page target.
export class Page {
  constructor(cdp, { touch = false } = {}) {
    this.cdp = cdp;
    this.touch = touch;
  }

  async evaluate(expr, timeoutMs = 60000) {
    const r = await this.cdp.send('Runtime.evaluate', {
      expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true,
    }, timeoutMs);
    if (r.exceptionDetails) {
      const d = r.exceptionDetails;
      throw new Error(d.exception?.description ?? d.text ?? 'exception');
    }
    return r.result?.value;
  }

  // The box of the first visible element matching a CSS selector, or (with text) the innermost visible
  // element whose text is `text` (exact: the whole trimmed text; else contains), optionally inside
  // `within` (a selector). Returns {x, y, w, h, tag, text} in CSS pixels or null.
  async box(target) {
    const t = typeof target === 'string' ? { css: target } : target;
    return this.evaluate(`
      const t = ${J(t)};
      // Shown on screen; or, when nothing on screen matches, shown further down a scrolled area (the
      // user scrolls to it: scrollIntoView below).
      let onScreenOnly = true;
      const visible = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e);
        return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none' && Number(s.opacity) > 0.05
          && (!onScreenOnly || (r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth)); };
      const roots = t.within ? [...document.querySelectorAll(t.within)].filter(visible) : [document];
      let found = null;
      for (const pass of [true, false]) {
      onScreenOnly = pass;
      for (const root of roots) {
        if (t.css) {
          found = [...root.querySelectorAll(t.css)].filter(visible)[t.nth ?? 0] ?? null;
        } else if (t.text != null) {
          const want = t.text.toLowerCase();
          const all = [...root.querySelectorAll(t.selector ?? '*')].filter((e) => {
            if (!visible(e)) return false;
            const own = (e.innerText ?? e.textContent ?? '').trim().toLowerCase();
            const label = (e.getAttribute('aria-label') ?? e.getAttribute('title') ?? '').trim().toLowerCase();
            return t.exact ? own === want || label === want : own.includes(want) || label.includes(want);
          });
          // The innermost: no other match inside it.
          const inner = all.filter((e) => !all.some((o) => o !== e && e.contains(o)));
          found = inner[t.nth ?? 0] ?? null;
        }
        if (found) break;
      }
      if (found) break;
      }
      if (!found) return null;
      found.scrollIntoView?.({block: 'nearest', inline: 'nearest'});
      const r = found.getBoundingClientRect();
      return {x: r.left, y: r.top, w: r.width, h: r.height, tag: found.tagName, text: (found.innerText ?? '').slice(0, 80)};`);
  }

  async waitFor(target, timeoutMs = 15000) {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const b = await this.box(target);
      if (b) return b;
      if (Date.now() > deadline) throw new Error(`waitFor: ${J(target)} not found in ${timeoutMs} ms`);
      await sleep(150);
    }
  }

  async waitGone(target, timeoutMs = 15000) {
    const deadline = Date.now() + timeoutMs;
    while (await this.box(target)) {
      if (Date.now() > deadline) throw new Error(`waitGone: ${J(target)} still there after ${timeoutMs} ms`);
      await sleep(150);
    }
  }

  // A real click (or tap) at the middle of the target (or at {x, y}); `offset` moves the point.
  async click(target, { button = 'left', clickCount = 1, offset = null, timeoutMs = 15000, modifiers = 0 } = {}) {
    let x, y, b = null;
    if (target && typeof target === 'object' && 'x' in target && 'y' in target && !('css' in target) && !('text' in target)) {
      ({ x, y } = target);
    } else {
      b = await this.waitFor(target, timeoutMs);
      x = b.x + (offset?.x ?? b.w / 2);
      y = b.y + (offset?.y ?? b.h / 2);
    }
    if (this.touch) {
      // A tap as a touch screen sends it: a finger down and up (the browser then fires pointer and
      // touch events and the compatibility mouse events and click). Not Input.synthesizeTapGesture:
      // in the headless shell its tap fires pointer and touch events but no click, so a button that
      // acts on click did nothing (T3 Code's phone sidebar in rounds 1–3; round 4's fix).
      await this.cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
      await sleep(60);
      await this.cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    } else {
      await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, modifiers });
      for (let i = 1; i <= clickCount; ++i) {
        await this.cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button, clickCount: i, modifiers });
        await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button, clickCount: i, modifiers });
      }
    }
    await sleep(120);
    return b ?? { x, y };
  }

  async hover(target) {
    const point = target && 'x' in target && 'y' in target && !('css' in target) && !('text' in target);
    const b = point ? { x: target.x, y: target.y, w: 0, h: 0 } : await this.waitFor(target);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: b.x + b.w / 2, y: b.y + b.h / 2 });
    await sleep(150);
    return b;
  }

  async parkPointer() {
    if (!this.touch) await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: -40, y: -40 });
  }

  async type(text) {
    await this.cdp.send('Input.insertText', { text });
    await sleep(80);
  }

  // Types like a keyboard, one key event per character (for editors that ignore insertText's
  // composition, and for autocomplete popups that open on keys).
  async typeKeys(text) {
    for (const ch of text) {
      await this.cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: ch, text: ch, unmodifiedText: ch });
      await this.cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: ch });
    }
    await sleep(80);
  }

  // A key or a chord: "Enter", "Ctrl+O", "Ctrl+Shift+P", "Alt+ArrowUp", "Escape", "Tab", "Shift+Tab".
  async key(chord, { count = 1 } = {}) {
    const parts = chord.split('+');
    const name = parts.pop();
    let modifiers = 0;
    for (const m of parts) modifiers |= { Alt: 1, Ctrl: 2, Control: 2, Meta: 4, Shift: 8 }[m] ?? 0;
    const k = keyInfo(name, modifiers);
    for (let i = 0; i < count; ++i) {
      await this.cdp.send('Input.dispatchKeyEvent', { type: k.text ? 'keyDown' : 'rawKeyDown', modifiers, ...k });
      await this.cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', modifiers, ...k, text: undefined });
    }
    await sleep(120);
  }

  async screenshot(file, { clip = null } = {}) {
    const r = await this.cdp.send('Page.captureScreenshot', { format: 'png', ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
    writeFileSync(file, Buffer.from(r.data, 'base64'));
  }

  // Waits until the DOM has not changed for `quietMs` (at most `limitMs`) and two frames passed.
  async settle(quietMs = 400, limitMs = 6000) {
    await this.evaluate(`await document.fonts.ready;
      await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      await new Promise((resolve) => {
        let timer = setTimeout(done, ${quietMs});
        const limit = setTimeout(done, ${limitMs});
        const mo = new MutationObserver(() => { clearTimeout(timer); timer = setTimeout(done, ${quietMs}); });
        mo.observe(document.body, {subtree: true, childList: true, attributes: true, characterData: true});
        function done() { mo.disconnect(); clearTimeout(timer); clearTimeout(limit); resolve(); }
      });`, limitMs + 5000);
  }
}

const NAMED_KEYS = {
  Enter: { key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' },
  Escape: { key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 },
  Tab: { key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 },
  Backspace: { key: 'Backspace', code: 'Backspace', windowsVirtualKeyCode: 8 },
  Delete: { key: 'Delete', code: 'Delete', windowsVirtualKeyCode: 46 },
  ArrowDown: { key: 'ArrowDown', code: 'ArrowDown', windowsVirtualKeyCode: 40 },
  ArrowUp: { key: 'ArrowUp', code: 'ArrowUp', windowsVirtualKeyCode: 38 },
  ArrowLeft: { key: 'ArrowLeft', code: 'ArrowLeft', windowsVirtualKeyCode: 37 },
  ArrowRight: { key: 'ArrowRight', code: 'ArrowRight', windowsVirtualKeyCode: 39 },
  Home: { key: 'Home', code: 'Home', windowsVirtualKeyCode: 36 },
  End: { key: 'End', code: 'End', windowsVirtualKeyCode: 35 },
  PageDown: { key: 'PageDown', code: 'PageDown', windowsVirtualKeyCode: 34 },
  Space: { key: ' ', code: 'Space', windowsVirtualKeyCode: 32, text: ' ' },
  Comma: { key: ',', code: 'Comma', windowsVirtualKeyCode: 188, text: ',' },
  Backslash: { key: '\\', code: 'Backslash', windowsVirtualKeyCode: 220, text: '\\' },
  Slash: { key: '/', code: 'Slash', windowsVirtualKeyCode: 191, text: '/' },
  BracketLeft: { key: '[', code: 'BracketLeft', windowsVirtualKeyCode: 219, text: '[' },
  F1: { key: 'F1', code: 'F1', windowsVirtualKeyCode: 112 },
  Period: { key: '.', code: 'Period', windowsVirtualKeyCode: 190, text: '.' },
};

const PUNCTUATION = { '.': 'Period', ',': 'Comma', '\\': 'Backslash', '/': 'Slash', '[': 'BracketLeft' };

function keyInfo(name, modifiers) {
  if (PUNCTUATION[name]) name = PUNCTUATION[name];
  if (NAMED_KEYS[name]) {
    const k = { ...NAMED_KEYS[name] };
    if (modifiers & (1 | 2 | 4)) delete k.text; // a chord types nothing
    return k;
  }
  if (name.length === 1) {
    const upper = name.toUpperCase();
    const isLetter = /[A-Z]/.test(upper);
    const isDigit = /[0-9]/.test(name);
    const k = {
      key: (modifiers & 8) ? upper : name.toLowerCase(),
      code: isLetter ? `Key${upper}` : isDigit ? `Digit${name}` : undefined,
      windowsVirtualKeyCode: name.toUpperCase().charCodeAt(0),
    };
    if (!(modifiers & (1 | 2 | 4))) k.text = k.key;
    return k;
  }
  throw new Error(`unknown key ${name}`);
}
