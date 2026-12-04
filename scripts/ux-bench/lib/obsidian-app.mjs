// obsidian-app.mjs — one Obsidian process for the UX benchmark (docs/UX-BENCHMARK.md): the nixpkgs
// build on its own Xvfb display (xvfb-run -a), a private profile (HOME, XDG_*, --user-data-dir) with
// one vault registered, its DevTools port read back from that profile, driven with real input over
// the Chrome DevTools Protocol (lib/cdp.mjs). The clock is shifted to the round's instant inside the
// page (as tests/app/uibench/obsidian-shots.mjs does), so "today" matches Brulion's --now.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { Cdp, J, Page, isolatedEnv, killTree, sleep, spawnLogged, waitForPage } from './cdp.mjs';

const VAULT_ID = 'a1b2c3d4e5f60718';

function dateShim(now) {
  const iso = now.replace(' ', 'T') + ':00';
  return `(() => { const RealDate = Date; const offset = new RealDate(${J(iso)}).getTime() - RealDate.now();
  function FakeDate(...a) { if (!new.target) return new FakeDate().toString();
    return a.length ? new RealDate(...a) : new RealDate(RealDate.now() + offset); }
  FakeDate.prototype = RealDate.prototype; Object.setPrototypeOf(FakeDate, RealDate);
  FakeDate.now = () => RealDate.now() + offset; FakeDate.parse = RealDate.parse; FakeDate.UTC = RealDate.UTC;
  globalThis.Date = FakeDate; })();`;
}

export class ObsidianApp {
  // `vault`: the folder to register and open (none: the first run's vault chooser).
  constructor({ obsidian, xvfbRun, profile, vault = null, now, width, height, touch = false }) {
    Object.assign(this, { obsidian, xvfbRun, profile, vault, now, width, height, touch });
  }

  async start() {
    rmSync(this.profile, { recursive: true, force: true });
    for (const d of ['userdata', 'home']) mkdirSync(join(this.profile, d), { recursive: true });
    const registry = { updateDisabled: true, vaults: {} };
    if (this.vault) registry.vaults[VAULT_ID] = { path: resolve(this.vault), ts: Date.now(), open: true };
    writeFileSync(join(this.profile, 'userdata', 'obsidian.json'), J(registry));
    const t0 = Date.now();
    this.child = spawnLogged(this.xvfbRun, ['-a', '-s', '-screen 0 1920x1200x24 -dpi 96', this.obsidian,
      `--user-data-dir=${join(this.profile, 'userdata')}`, '--remote-debugging-port=0', '--ozone-platform=x11',
      '--password-store=basic', '--no-sandbox', '--disable-gpu', '--force-device-scale-factor=1',
      '--force-color-profile=srgb', '--lang=en-US', '--proxy-server=http://127.0.0.1:9', '--proxy-bypass-list=<-loopback>',
    ], { env: isolatedEnv(join(this.profile, 'home'), { LANG: 'en_US.UTF-8', LANGUAGE: 'en' }) });
    const starter = !this.vault;
    const { page } = await waitForPage(join(this.profile, 'userdata'), this.child,
      (u) => u.startsWith('app://obsidian.md') && (starter ? /starter/.test(u) : !/starter/.test(u)), 90000);
    this.cdp = new Cdp(page.webSocketDebuggerUrl);
    await this.cdp.open();
    // Obsidian's phone layout on the desktop app (EmulateMobile) answers the pointer as a mouse: its
    // taps are mouse clicks (a synthesized tap gesture opens no drawer there).
    this.page = new Page(this.cdp, { touch: false });
    await this.cdp.send('Page.enable');
    await this.cdp.send('Runtime.enable');
    const timings = { windowMs: Date.now() - t0 };
    if (starter) {
      await this.metrics();
      await this.page.settle();
      timings.readyMs = Date.now() - t0;
      return timings;
    }
    await this.waitLayout({ indexed: false });
    timings.firstReadyMs = Date.now() - t0;
    // The bench's conditions: the clock, the size, the mobile layout on phones (decided at load).
    await this.cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: dateShim(this.now) });
    await this.cdp.send('Emulation.setTimezoneOverride', { timezoneId: 'Europe/Warsaw' });
    await this.cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await this.metrics();
    await this.page.evaluate(`localStorage.setItem('language', 'en');
      ${this.touch ? "localStorage.setItem('EmulateMobile', '1');" : "localStorage.removeItem('EmulateMobile');"}`);
    await this.cdp.send('Page.reload', { ignoreCache: true });
    await sleep(800);
    await this.waitLayout();
    await this.page.settle();
    timings.readyMs = Date.now() - t0;
    return timings;
  }

  async metrics() {
    await this.cdp.send('Emulation.setTouchEmulationEnabled', { enabled: this.touch, maxTouchPoints: this.touch ? 5 : 1 });
    await this.cdp.send('Emulation.setDeviceMetricsOverride', {
      width: this.width, height: this.height, deviceScaleFactor: 1, mobile: false,
      screenWidth: this.width, screenHeight: this.height,
    });
  }

  async waitLayout({ indexed = true, timeoutMs = 60000 } = {}) {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      try {
        if (await this.page.evaluate('return !!(window.app?.workspace?.layoutReady);', 5000)) break;
      } catch { /* still loading */ }
      if (Date.now() > deadline) throw new Error('Obsidian: the workspace never became ready');
      await sleep(100);
    }
    if (!indexed) return;
    // The notes indexed: the metadata cache has no pending files (its "resolved" event may have
    // fired before this listens, so it is not waited for).
    await this.page.evaluate(`await new Promise(r => app.workspace.onLayoutReady(r));
      for (let i = 0; i < 100 && (app.metadataCache.inProgressTaskCount ?? 0) > 0; ++i) await new Promise(r => setTimeout(r, 100));
      await document.fonts.ready;`);
  }

  // The base colour scheme (the vault's appearance.json sets it before the start; this checks it and
  // sets it again when Obsidian has not applied it).
  async setTheme(theme) {
    for (let i = 0; i < 5; ++i) {
      const ok = await this.page.evaluate(`if (!document.body.classList.contains('theme-' + ${J(theme)})) {
          app.vault.setConfig?.('theme', ${J(theme === 'dark' ? 'obsidian' : 'moonstone')});
          app.updateTheme?.();
        }
        await new Promise(r => setTimeout(r, 400));
        return document.body.classList.contains('theme-' + ${J(theme)});`);
      if (ok) return;
    }
    throw new Error(`Obsidian: theme ${theme} not applied`);
  }

  // A command's default hotkey as the user would press it ("Ctrl+Shift+ArrowUp"), or null.
  async hotkey(id) {
    return this.page.evaluate(`const keys = app.hotkeyManager.getHotkeys(${J(id)}) ?? app.hotkeyManager.getDefaultHotkeys(${J(id)}) ?? [];
      const k = keys[0]; if (!k) return null;
      const mods = (k.modifiers ?? []).map(m => m === 'Mod' ? 'Ctrl' : m);
      return [...mods, k.key.length === 1 ? k.key.toUpperCase() : k.key].join('+');`);
  }

  async screenshot(file) {
    await this.page.settle(300, 4000);
    await this.page.screenshot(file);
  }

  async stop() {
    try { this.cdp?.close(); } catch { /* gone */ }
    killTree(this.child);
    for (let i = 0; i < 30 && this.child && this.child.exitCode === null; ++i) await sleep(100);
    if (this.child && this.child.exitCode === null) try { process.kill(-this.child.pid, 'SIGKILL'); } catch { /* gone */ }
  }
}
