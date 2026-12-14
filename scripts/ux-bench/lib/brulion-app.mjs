// brulion-app.mjs — one Brulion desktop app (Tauri v2) for the UX benchmark, started aside by
// `scripts/app-control.sh` (its own profile, notebook, Xvfb display and session bus; never the
// user's screen or data) and driven like a user through its remote control (`brulion-cli app …`,
// docs/CLI.md "Remote control"): real clicks, taps, keys and typing as the page's DOM events.
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep } from './cdp.mjs';

const here = new URL('.', import.meta.url).pathname;
export const APP_CONTROL = join(here, '../../app-control.sh');

// The variables of `app-control.sh env` (`export K='V'` lines).
function parseEnv(text) {
  const env = {};
  for (const line of text.split('\n')) {
    const m = /^export ([A-Z_]+)='(.*)'$/.exec(line);
    if (m) env[m[1]] = m[2].replace(/'\\''/g, "'");
  }
  return env;
}

export class BrulionApp {
  // `name`: the app-control instance (one per variant: scenarios run one after another);
  // `extraPath` / `agentEnv`: what the app's own children (agents, terminals) see.
  constructor({ bin, cli, name, size, lang = 'en', extraPath = '', agentEnv = {}, touch = false }) {
    Object.assign(this, { bin, cli, name, size, lang, touch });
    this.env = { ...process.env, ...agentEnv };
    if (extraPath) this.env.PATH = `${extraPath}:${process.env.PATH}`;
    this.instanceEnv = null;
    this.log = '';
  }

  control(args, { allowFail = false } = {}) {
    const p = spawnSync(APP_CONTROL, [args[0], '--name', this.name, ...args.slice(1)],
      { env: this.env, encoding: 'utf8', timeout: 180000 });
    if (p.status !== 0 && !allowFail) throw new Error(`app-control.sh ${args.join(' ')}: ${(p.stderr || p.stdout).slice(-3000)}`);
    return p;
  }

  // The instance's folders (they exist before the first start: `env` only computes them).
  get home() { return this.instance().HOME; }
  get vault() { return join(this.home, 'Brulion'); }
  get runtime() { return this.instance().XDG_RUNTIME_DIR; }
  instance() {
    this.instanceEnv ??= parseEnv(this.control(['env']).stdout);
    return this.instanceEnv;
  }

  // Starts the app. `setup: false` leaves the first-run setup on screen (the first-run scenario);
  // `prepare(app)` runs between a first start that goes through the setup and the measured start —
  // the moment to put the notebook's files and the profile's settings in place while the app is
  // not running (and, with no setup start, `prepare` runs before the only one, on a profile that
  // has nothing else yet). Returns the measured start's timings: `controlMs` (the remote control answers
  // with a window), `readyMs` (the notebook is open), `idleMs` (nothing moving, nothing loading).
  async start({ setup = true, prepare = null, extra = [] } = {}) {
    this.control(['down'], { allowFail: true });
    if (setup && prepare) {
      this.control(['up', '--size', this.size, '--lang', this.lang, '--app', this.bin, '--cli', this.cli]);
      this.control(['down', '--keep']);
    }
    if (prepare) await prepare(this);
    const t0 = Date.now();
    this.control(['up', '--size', this.size, '--lang', this.lang, '--app', this.bin, '--cli', this.cli,
      ...(setup ? [] : ['--no-setup']), ...(extra.length ? ['--', ...extra] : [])]);
    const timings = { controlMs: Date.now() - t0 };
    for (;;) {
      const r = this.run(['state'], { allowFail: true });
      if (r.ok && (r.result.ready || !setup)) break;
      if (Date.now() - t0 > 60000) throw new Error(`brulion: no notebook after 60 s:\n${this.appLog()}`);
      await sleep(100);
    }
    timings.readyMs = Date.now() - t0;
    this.idle(20000);
    timings.idleMs = Date.now() - t0;
    return timings;
  }

  appLog() {
    const f = join(this.runtime, '..', 'app.log');
    return existsSync(f) ? readFileSync(f, 'utf8').slice(-3000) : '';
  }

  // The profile's `shell-state.json` changed while the app is not running (e.g. no update check).
  editShellState(change) {
    const dir = join(this.home, '.config', 'io.github.januszbit.brulion');
    mkdirSync(dir, { recursive: true });
    const f = join(dir, 'shell-state.json');
    const state = existsSync(f) ? JSON.parse(readFileSync(f, 'utf8')) : {};
    change(state);
    writeFileSync(f, JSON.stringify(state, null, 2) + '\n');
  }

  // Replaces the notebook with a copy of `folder`.
  useNotebook(folder) {
    rmSync(this.vault, { recursive: true, force: true });
    cpSync(folder, this.vault, { recursive: true });
  }

  // One `brulion-cli app …` command with the instance's environment; its JSON answer, or an
  // exception with its error.
  run(args, { allowFail = false } = {}) {
    const p = spawnSync(this.cli, ['app', ...args], { env: { ...this.env, ...this.instance() }, encoding: 'utf8', timeout: 150000 });
    let out = null;
    try { out = JSON.parse(p.stdout); } catch { /* not JSON */ }
    if (!out || !out.ok) {
      if (allowFail) return { ok: false, error: out?.error, stderr: p.stderr };
      throw new Error(`brulion-cli app ${args.join(' ')}: ${JSON.stringify(out?.error ?? p.stderr ?? p.stdout).slice(0, 1500)}`);
    }
    return out;
  }

  // A target: {handle} | {x, y} | {text, exact, type, objectName}.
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

  shown(t) { return this.find(t).some((i) => i.onScreen && !i.obscured); }

  click(t, { button, modifiers } = {}) {
    const a = ['click', ...this.targetArgs(t)];
    if (this.touch) a.push('--device', 'touch');
    if (button) a.push('--button', button);
    if (modifiers) a.push('--modifiers', modifiers);
    return this.run(a).result;
  }

  longPress(t, ms = 900) {
    return this.run(['long-press', ...this.targetArgs(t), '--ms', String(ms), ...(this.touch ? ['--device', 'touch'] : [])]).result;
  }
  key(seq, count = 1) { return this.run(['key', seq, ...(count > 1 ? ['--count', String(count)] : [])]).result; }
  type(text) { return this.run(['type', text]).result; }
  command(id) { return this.run(['command', id]).result; }
  set(key, value) { return this.run(['set', key, typeof value === 'string' ? value : JSON.stringify(value)]).result; }
  state() { return this.run(['state']).result; }
  idle(timeoutMs = 15000) { return this.run(['wait', '--idle', '--timeout', String(timeoutMs)], { allowFail: true }); }
  waitFor(t, timeoutMs = 10000) { return this.run(['wait', ...this.targetArgs(t), '--timeout', String(timeoutMs)]).result; }
  waitGone(t, timeoutMs = 10000) { return this.run(['wait', ...this.targetArgs(t), '--gone', '--timeout', String(timeoutMs)]).result; }
  // `route`: a view name, or {view, path}: waits until the current route has those fields.
  async waitRoute(route, timeoutMs = 10000) {
    const want = typeof route === 'string' ? { view: route } : route;
    const t0 = Date.now();
    for (;;) {
      const cur = this.state().currentRoute ?? {};
      if (Object.entries(want).every(([k, v]) => cur[k] === v)) return cur;
      if (Date.now() - t0 > timeoutMs) throw new Error(`no route ${JSON.stringify(want)} after ${timeoutMs} ms (${JSON.stringify(cur)})`);
      await sleep(150);
    }
  }
  chat(args) {
    const p = spawnSync(this.cli, ['app', 'chat', ...args], { env: { ...this.env, ...this.instance() }, encoding: 'utf8', timeout: 150000 });
    try { return JSON.parse(p.stdout); } catch { return { ok: false, stdout: p.stdout, stderr: p.stderr }; }
  }

  // `settle`: first wait until nothing moves (at most 8 s); off for a moment that moves by nature
  // (an answer being streamed), which waiting would let pass.
  screenshot(file, { settle = true } = {}) {
    if (settle) this.idle(8000);
    return this.run(['screenshot', file]).result;
  }

  // Stops the instance and removes its folder.
  async stop() {
    this.control(['down'], { allowFail: true });
    this.instanceEnv = null;
  }
}

