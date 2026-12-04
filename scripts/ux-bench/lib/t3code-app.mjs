// t3code-app.mjs — T3 Code for the UX benchmark (docs/UX-BENCHMARK.md): the installed T3 Code's server
// (`t3 serve`, its web client included) on a free loopback port with a base folder and a home of its
// own — never the user's running T3 Code or its state (~/.t3, ~/.config/t3code*) —, and a headless
// Chromium with a fresh profile showing its web client, driven with real input over the DevTools
// protocol. Its one agent is the benchmark's scripted ACP agent (fake-agent.mjs), set up as an "ACP
// Registry" provider instance with a local command, so nothing reaches a model or the network; its
// PATH holds only the tools the scenarios use (git, Python, the shell), so no other agent is found.
import { createServer } from 'node:net';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { Cdp, Page, isolatedEnv, killTree, sleep, spawnLogged, waitForPage } from './cdp.mjs';

export function freePort() {
  return new Promise((resolve, reject) => {
    const s = createServer();
    s.once('error', reject);
    s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => resolve(port)); });
  });
}

export class T3CodeApp {
  constructor({ t3, chromium, base, node, agent, toolPath, shell, cwd, width, height, touch = false, theme = 'dark', agentDelayMs = '220' }) {
    Object.assign(this, { t3, chromium, base, node, agent, toolPath, shell, cwd, width, height, touch, theme, agentDelayMs });
  }

  // settings: false for the first run (T3 Code's own defaults), else the benchmark agent.
  // serve: `t3 serve` (a first run: T3 Code's onboarding, no project), else `t3 start` with the
  // sample repository as its project.
  async startServer({ settings = true, bootstrapProject = true, serve = false } = {}) {
    rmSync(this.base, { recursive: true, force: true });
    mkdirSync(join(this.base, 't3', 'userdata'), { recursive: true });
    mkdirSync(join(this.base, 'home'), { recursive: true });
    if (settings) {
      writeFileSync(join(this.base, 't3', 'userdata', 'settings.json'), JSON.stringify({
        providerInstances: {
          // T3 Code's own agents off: they would be installed from npm and ask for their sign-ins.
          codex: { driver: 'codex', enabled: false },
          claudeAgent: { driver: 'claudeAgent', enabled: false },
          bench: {
            driver: 'acpRegistry', displayName: 'Bench Agent', enabled: true,
            config: { source: 'local', commandPath: this.node, commandArgs: [this.agent] },
          },
        },
      }, null, 2));
    }
    this.port = await freePort();
    const env = isolatedEnv(join(this.base, 'home'), {
      minimal: true,
      PATH: this.toolPath, SHELL: this.shell, T3CODE_TELEMETRY_ENABLED: 'false', NO_COLOR: '1',
      UXB_AGENT_DELAY_MS: this.agentDelayMs, LANG: 'en_US.UTF-8',
    });
    const t0 = Date.now();
    // `t3 start` (not `serve`, which never adds a project): the sample repository as its project.
    this.server = spawnLogged(this.t3, [serve ? 'serve' : 'start', '--base-dir', join(this.base, 't3'), '--host', '127.0.0.1',
      '--port', String(this.port), ...(serve ? [] : ['--no-browser']), ...(bootstrapProject && !serve ? ['--auto-bootstrap-project-from-cwd'] : [])],
    { env, cwd: this.cwd });
    for (;;) {
      const m = this.server.log().match(/pairing ?URL:? (\S+)/i);
      if (m) { this.pairingUrl = m[1]; break; }
      if (this.server.exitCode !== null) throw new Error(`t3 serve exited with ${this.server.exitCode}:\n${this.server.log().slice(-3000)}`);
      if (Date.now() - t0 > 60000) throw new Error(`t3 serve: no pairing URL in 60 s:\n${this.server.log().slice(-3000)}`);
      await sleep(200);
    }
    return { serverMs: Date.now() - t0 };
  }

  async startBrowser() {
    const udd = join(this.base, 'chromium');
    rmSync(udd, { recursive: true, force: true });
    mkdirSync(udd, { recursive: true });
    // Chrome's headless shell (Playwright's build from nixpkgs): no extensions — the machine's policy
    // force-installs some into a full Chromium, which would fetch them and restyle the pages.
    const shell = /headless[-_]shell/.test(this.chromium);
    this.browser = spawnLogged(this.chromium, [...(shell ? [] : ['--headless=new']), `--user-data-dir=${udd}`,
      '--remote-debugging-port=0', '--disable-extensions', '--disable-component-update', '--no-pings',
      '--no-first-run', '--no-default-browser-check', '--disable-gpu', '--hide-scrollbars', '--force-color-profile=srgb',
      '--disable-features=Translate,MediaRouter', '--lang=en-US', `--window-size=${this.width},${this.height}`, 'about:blank'],
    { env: isolatedEnv(join(this.base, 'home'), { LANG: 'en_US.UTF-8' }) });
    const { page } = await waitForPage(udd, this.browser, (u) => u === 'about:blank');
    this.cdp = new Cdp(page.webSocketDebuggerUrl);
    await this.cdp.open();
    await this.cdp.send('Page.enable');
    await this.cdp.send('Runtime.enable');
    await this.cdp.send('Emulation.setDeviceMetricsOverride', {
      width: this.width, height: this.height, deviceScaleFactor: 1, mobile: this.touch,
      screenWidth: this.width, screenHeight: this.height,
    });
    await this.cdp.send('Emulation.setTouchEmulationEnabled', { enabled: this.touch, maxTouchPoints: this.touch ? 5 : 1 });
    await this.cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: this.theme }] });
    await this.cdp.send('Emulation.setTimezoneOverride', { timezoneId: 'Europe/Warsaw' });
    await this.cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    this.page = new Page(this.cdp, { touch: this.touch });
  }

  // Opens the pairing link (signs this browser in), then waits for the app; returns the time from
  // the navigation to the first contentful paint and to the app's shell.
  async open() {
    const t0 = Date.now();
    await this.cdp.send('Page.navigate', { url: this.pairingUrl });
    // The pairing page signs in and moves on to the app: wait through its navigations.
    const deadline = Date.now() + 40000;
    for (;;) {
      try {
        const ready = await this.page.evaluate(`return location.pathname !== '/pair' && !!document.querySelector('#root [contenteditable=true], #root nav, #root main, #root h1');`, 5000);
        if (ready) { await this.page.settle(500, 15000); break; }
      } catch { /* navigating */ }
      if (Date.now() > deadline) throw new Error('T3 Code: the app did not open after pairing');
      await sleep(200);
    }
    const fcp = await this.page.evaluate(`const e = performance.getEntriesByName('first-contentful-paint')[0];
      return e ? Math.round(e.startTime) : null;`);
    return { firstContentfulPaintMs: fcp, settledMs: Date.now() - t0 };
  }

  async screenshot(file) {
    await this.page.settle(300, 5000);
    await this.page.screenshot(file);
  }

  async stop() {
    try { this.cdp?.close(); } catch { /* gone */ }
    killTree(this.browser);
    killTree(this.server);
    for (let i = 0; i < 40 && ((this.server && this.server.exitCode === null) || (this.browser && this.browser.exitCode === null)); ++i) await sleep(100);
    for (const c of [this.server, this.browser]) if (c && c.exitCode === null) try { process.kill(-c.pid, 'SIGKILL'); } catch { /* gone */ }
  }
}
