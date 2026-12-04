// brulion-app.mjs — one Brulion process for the UX benchmark, driven like a user through its remote
// control (`brulion-cli app …`, docs/CLI.md "Remote control"): real clicks, taps, keys and typing,
// in a private home (HOME, XDG_* and a short private XDG_RUNTIME_DIR shared by the app and the CLI —
// the control socket's name derives from them), offscreen, never on the user's screen.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep } from './cdp.mjs';

const SESSION_VARS = ['WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DISPLAY', 'DBUS_SESSION_BUS_ADDRESS',
  'XDG_SESSION_TYPE', 'XDG_CURRENT_DESKTOP', 'DESKTOP_SESSION', 'SSH_AUTH_SOCK'];

// QSettings' INI: every value quoted (a comma would make a list), backslashes and quotes escaped.
const iniValue = (v) => '"' + String(v).replace(/\\/g, '\\\\').replace(/"/g, '\\"') + '"';

export function writeSettings(home, groups) {
  const dir = join(home, 'config', 'Brulion');
  mkdirSync(dir, { recursive: true });
  let text = '';
  for (const [group, keys] of Object.entries(groups)) {
    text += `[${group}]\n`;
    for (const [k, v] of Object.entries(keys)) text += `${k}=${typeof v === 'boolean' ? v : iniValue(v)}\n`;
    text += '\n';
  }
  writeFileSync(join(dir, 'Brulion.ini'), text);
}

export class BrulionApp {
  constructor({ bin, cli, home, extraPath = '', agentEnv = {} }) {
    this.bin = bin;
    this.cli = cli;
    this.home = home;
    // The socket path must stay under 108 characters: a short private runtime folder.
    this.runtime = mkdtempSync(join(process.env.UXB_RUNTIME_PARENT ?? '/tmp', 'uxb-'));
    const env = { ...process.env };
    for (const v of SESSION_VARS) delete env[v];
    this.env = {
      ...env, ...agentEnv,
      HOME: home, XDG_CONFIG_HOME: join(home, 'config'), XDG_DATA_HOME: join(home, 'data'),
      XDG_CACHE_HOME: join(home, 'cache'), XDG_STATE_HOME: join(home, 'state'), XDG_RUNTIME_DIR: this.runtime,
      TZ: 'Europe/Warsaw', LC_ALL: 'C.UTF-8', LANGUAGE: 'en',
      QT_QPA_PLATFORM: 'offscreen', QT_QUICK_BACKEND: 'software', QT_FORCE_STDERR_LOGGING: '1',
      PATH: extraPath ? `${extraPath}:${env.PATH}` : env.PATH,
    };
    this.child = null;
    this.log = '';
  }

  // Starts the app; resolves once its remote control answers `state` with a notebook ready (or, with
  // `ready: false`, once it answers at all — the first run has no notebook). Returns the timings:
  // `controlMs` (the socket answers), `readyMs` (the notebook is open and indexed) and `idleMs` (no
  // frame for 300 ms, nothing saving or indexing).
  async start(args, { ready = true, timeoutMs = 60000 } = {}) {
    const t0 = Date.now();
    this.child = spawn(this.bin, [...args, '--no-single-instance', '--remote-control'], {
      env: this.env, stdio: ['ignore', 'pipe', 'pipe'], detached: true,
    });
    const keep = (b) => { this.log = (this.log + b.toString()).slice(-60000); };
    this.child.stdout.on('data', keep);
    this.child.stderr.on('data', keep);
    const timings = {};
    for (;;) {
      if (this.child.exitCode !== null) throw new Error(`brulion exited with ${this.child.exitCode}:\n${this.log.slice(-3000)}`);
      if (Date.now() - t0 > timeoutMs) throw new Error(`brulion: no remote control after ${timeoutMs} ms:\n${this.log.slice(-3000)}`);
      const r = this.run(['state'], { allowFail: true });
      if (r.ok) {
        timings.controlMs ??= Date.now() - t0;
        if (!ready || r.result.ready) { timings.readyMs = Date.now() - t0; break; }
      }
      await sleep(100);
    }
    this.run(['wait', '--idle', '--timeout', '20000'], { allowFail: true });
    timings.idleMs = Date.now() - t0;
    return timings;
  }

  // One `brulion-cli app …` command; its JSON answer (`result`), or an exception with its error.
  run(args, { allowFail = false } = {}) {
    const p = spawnSync(this.cli, ['app', ...args], { env: this.env, encoding: 'utf8', timeout: 150000 });
    let out = null;
    try { out = JSON.parse(p.stdout); } catch { /* not JSON */ }
    if (!out || !out.ok) {
      if (allowFail) return { ok: false, error: out?.error, stderr: p.stderr };
      throw new Error(`brulion-cli app ${args.join(' ')}: ${JSON.stringify(out?.error ?? p.stderr ?? p.stdout).slice(0, 1500)}`);
    }
    return out;
  }

  // A target: {handle} | {x, y} | {text, exact, type, objectName}; with {within: target} the first
  // matching item inside the first item matching `within`.
  targetArgs(t) {
    if (t.handle) return [t.handle];
    if (t.x !== undefined) return [`${Math.round(t.x)},${Math.round(t.y)}`];
    const a = [];
    if (t.text !== undefined) a.push('--text', t.text);
    if (t.objectName) a.push('--object-name', t.objectName);
    if (t.type) a.push('--type', t.type);
    if (t.exact) a.push('--exact');
    return a;
  }

  find(t, { limit = 50, includeHidden = false } = {}) {
    const a = ['find'];
    if (t.text !== undefined) a.push(t.text);
    if (t.objectName) a.push('--object-name', t.objectName);
    if (t.type) a.push('--type', t.type);
    if (t.exact) a.push('--exact');
    if (t.withinHandle) a.push('--within', t.withinHandle);
    if (includeHidden) a.push('--include-hidden');
    a.push('--limit', String(limit));
    return this.run(a).result.items;
  }

  resolve(t) {
    if (!t.within) return t;
    const outer = this.find(t.within)[0];
    if (!outer) throw new Error(`no item ${JSON.stringify(t.within)}`);
    const { within, ...inner } = t;
    const item = this.find({ ...inner, withinHandle: outer.handle })[0];
    if (!item) throw new Error(`no item ${JSON.stringify(inner)} inside ${JSON.stringify(t.within)}`);
    return { handle: item.handle };
  }

  click(t, { device, button, modifiers } = {}) {
    const a = ['click', ...this.targetArgs(this.resolve(t))];
    if (device) a.push('--device', device);
    if (button) a.push('--button', button);
    if (modifiers) a.push('--modifiers', modifiers);
    return this.run(a).result;
  }

  doubleClick(t) { return this.run(['double-click', ...this.targetArgs(this.resolve(t))]).result; }
  longPress(t, ms = 900) { return this.run(['long-press', ...this.targetArgs(this.resolve(t)), '--ms', String(ms)]).result; }
  key(seq, count = 1) { return this.run(['key', seq, ...(count > 1 ? ['--count', String(count)] : [])]).result; }
  type(text) { return this.run(['type', text]).result; }
  command(id) { return this.run(['command', id]).result; }
  navigate(route) { return this.run(['navigate', typeof route === 'string' ? route : JSON.stringify(route)]).result; }
  scroll(t, dy, device) {
    return this.run(['scroll', ...(t ? this.targetArgs(this.resolve(t)) : []), '--dy', String(dy), ...(device ? ['--device', device] : [])]).result;
  }
  state() { return this.run(['state']).result; }
  idle(timeoutMs = 15000) { return this.run(['wait', '--idle', '--timeout', String(timeoutMs)], { allowFail: true }); }
  waitFor(t, timeoutMs = 10000) { return this.run(['wait', ...this.targetArgs(t), '--timeout', String(timeoutMs)]).result; }
  waitGone(t, timeoutMs = 10000) { return this.run(['wait', ...this.targetArgs(t), '--gone', '--timeout', String(timeoutMs)]).result; }
  waitRoute(route, timeoutMs = 10000) {
    return this.run(['wait', '--route', typeof route === 'string' ? route : JSON.stringify(route), '--timeout', String(timeoutMs)]).result;
  }
  chat(args) {
    const p = spawnSync(this.cli, ['app', 'chat', ...args], { env: this.env, encoding: 'utf8', timeout: 150000 });
    try { return JSON.parse(p.stdout); } catch { return { ok: false, stdout: p.stdout, stderr: p.stderr }; }
  }

  // `settle`: first wait until nothing moves (at most 8 s); off for a moment that moves by nature
  // (an answer being streamed), which waiting would let pass.
  screenshot(file, { settle = true } = {}) {
    if (settle) this.idle(8000);
    return this.run(['screenshot', file]).result;
  }

  async stop() {
    if (this.child && this.child.exitCode === null) {
      this.run(['quit'], { allowFail: true });
      for (let i = 0; i < 50 && this.child.exitCode === null; ++i) await sleep(100);
      if (this.child.exitCode === null) {
        try { process.kill(-this.child.pid, 'SIGTERM'); } catch { /* gone */ }
        for (let i = 0; i < 30 && this.child.exitCode === null; ++i) await sleep(100);
        if (this.child.exitCode === null) try { process.kill(-this.child.pid, 'SIGKILL'); } catch { /* gone */ }
      }
    }
    rmSync(this.runtime, { recursive: true, force: true });
  }
}
