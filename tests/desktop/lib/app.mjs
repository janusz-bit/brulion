// Starts the real Brulion desktop app for a test: its own profile and notebook in a temporary
// folder, the remote control on, and a connection to it. Run through scripts/desktop-test.sh,
// which gives the app a display nobody sees and a session bus of its own on Linux.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { Control, ControlError } from './control.mjs';
import { assertJsErrorsShape, formatJsErrors, freshJsErrors } from './js-errors.mjs';
import { AppPool, MANAGED_ENV, poolEnabled } from './pool.mjs';

const root = path.resolve(fileURLToPath(new URL('.', import.meta.url)), '../../..');
const isWindows = process.platform === 'win32';
const IDENTIFIER = 'io.github.januszbit.brulion';

/**
 * What a pooled app is started with: it then takes `command test-pool-reset` (the app refuses it
 * otherwise; src-tauri/src/ipc_server.rs). Only the process that starts the app can set it.
 */
export const POOL_APP_ENV = 'BRULION_E2E_POOL';

/** The test build's loopback port instead of the app's socket: Windows has no socket. */
export const usesPort = isWindows || process.env.BRULION_E2E_TRANSPORT === 'tcp';

/** Where the app writes its own screenshots: Linux only for now (src-tauri/src/webview_capture.rs). */
export const canScreenshot = process.platform === 'linux';

export function appBinary() {
  return (
    process.env.BRULION_APP ??
    path.join(root, 'src-tauri', 'target', 'debug', isWindows ? 'brulion.exe' : 'brulion')
  );
}

export function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/** A deadline for a race: unlike `sleep`, its timer alone does not keep the test process alive
 * (a file's tests would otherwise end only when the last such timer has run out). */
function deadline(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms).unref());
}

/**
 * The app's arguments on the screen `scripts/desktop-test.sh --screen` gave: a window no larger
 * than macOS leaves it there. Xvfb has no window manager to see to that; on GitHub's Macs a window
 * on the 768 px of the screen, less the menu bar, its title bar and the Dock, has 656.
 */
function fittedToScreen(args) {
  if (!process.env.BRULION_E2E_SCREEN) {
    return args;
  }
  const [width, height] = process.env.BRULION_E2E_SCREEN.split('x').map(Number);
  const at = args.indexOf('--size');
  // (1200x800: the size of a window that is not asked for one, src-tauri/tauri.conf.json.)
  const wanted = (at < 0 ? '1200x800' : args[at + 1]).split('x').map(Number);
  const size = `${Math.min(wanted[0], width)}x${Math.min(wanted[1], height - 112)}`;
  return at < 0 ? [...args, '--size', size] : args.with(at + 1, size);
}

/** What `until` does not wait out: after this error the thing waited for cannot come any more. */
class Gone extends Error {}

/**
 * Calls `check` until it gives something truthy; that value. Fails with `what` after `ms`, or at
 * once when `check` throws `Gone`.
 */
export async function until(check, what, ms = 15_000) {
  const deadline = Date.now() + ms;
  let last;
  for (;;) {
    try {
      const value = await check();
      if (value) {
        return value;
      }
    } catch (err) {
      if (err instanceof Gone) {
        throw new Error(`${what}: ${err.message}`);
      }
      last = err;
    }
    if (Date.now() >= deadline) {
      throw new Error(`${what}: not within ${ms} ms${last ? ` (${last.message})` : ''}`);
    }
    await sleep(100);
  }
}

/** What names an item by what it is, not by a handle or a place (docs/CLI.md "Remote control"). */
const SELECTOR_KEYS = ['text', 'objectName', 'type', 'exact'];

/**
 * Clicks `target`: an item (`{ text | objectName | type, exact }` or `{ handle }`) or a point of the
 * window (`{ x, y }`).
 *
 * An item named by what it is, is waited for while the window shows none, `ms` at most: a view is
 * drawn in steps, and a button that needs an answer of the backend comes after the toolbar it
 * stands in. The rest is the app's part (web/src/shell/ipcDomBridge.ts): it plays the click once
 * the page has settled, on the item where that is then, and says so when it cannot reach it.
 *
 * A handle and a point are clicked at once. An item that is gone does not come back under its
 * handle; and a point is always there, whatever is under it by now: see `restingBox`. A test of the
 * app's refusal asks for the click itself: `app.control.call('click', …)`.
 */
export async function clickWhenShown(control, target, options = {}, ms = 15_000) {
  const params = { ...target, ...options };
  const named = params.handle === undefined && params.x === undefined && params.y === undefined;
  const end = Date.now() + ms;
  for (;;) {
    try {
      return await control.call('click', params);
    } catch (err) {
      if (!named || !(err instanceof ControlError) || err.code !== 'not_found') {
        throw err;
      }
      const selector = Object.fromEntries(
        SELECTOR_KEYS.filter((key) => params[key] !== undefined).map((key) => [key, params[key]]),
      );
      const left = end - Date.now();
      let shown = false;
      if (left > 0) {
        try {
          await control.call('waitFor', { ...selector, ms: left }, left + 10_000);
          shown = true;
        } catch (late) {
          if (!(late instanceof ControlError) || late.code !== 'timeout') {
            throw late;
          }
        }
      }
      if (!shown) {
        // (Thrown here and not by the socket, it names the test's line.)
        throw new ControlError('click', {
          code: err.code,
          message: `${JSON.stringify(selector)} was not shown within ${ms} ms`,
          details: err.details,
        });
      }
    }
  }
}

/**
 * Ends a process that does not go by itself, by force after 5 s, and lets go of its output once
 * what it wrote last has been read.
 */
export async function endProcess(child) {
  const read = Promise.all(
    [child.stdout, child.stderr].map(
      (stream) =>
        stream.destroyed || stream.readableEnded || new Promise((resolve) => stream.once('close', resolve)),
    ),
  );
  if (child.exitCode === null && child.signalCode === null) {
    const gone = new Promise((resolve) => child.once('exit', resolve));
    child.kill();
    const left = await Promise.race([gone.then(() => true), deadline(5_000).then(() => false)]);
    if (!left) {
      child.kill('SIGKILL');
      await Promise.race([gone, deadline(5_000)]);
    }
  }
  // A process of its own that outlives it (the WebView's) would hold the pipes open.
  await Promise.race([read, deadline(500)]);
  child.stdout.destroy();
  child.stderr.destroy();
}

function removeFolder(folder) {
  for (let attempt = 0; attempt < 5; attempt += 1) {
    try {
      fs.rmSync(folder, { recursive: true, force: true });
      return;
    } catch {
      // A WebView that has not let go of its files yet (Windows).
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 400);
    }
  }
}

/** The programs of the agents the app knows by itself (`BUILTIN_AGENTS`, src-tauri/src/acp_agents.rs). */
const AGENT_PROGRAM =
  /^(agy|antigravity|claude|claude-agent-acp|claude-code-acp|codex|codex-acp|gemini|opencode)(\.(exe|cmd|bat))?$/;
/** Where the app looks for them whatever its PATH says. */
const SEARCHED_ANYWAY = ['/usr/local/bin', '/opt/homebrew/bin', '/run/current-system/sw/bin'];

/**
 * The PATH without the folders that hold a real agent: the app takes one before the scripted agent of
 * a test, and each message then costs its user a real turn.
 */
export function pathWithoutAgents(searchedAnyway = SEARCHED_ANYWAY) {
  const agentIn = (folder) => {
    try {
      return fs.readdirSync(folder).find((name) => AGENT_PROGRAM.test(name));
    } catch {
      return undefined; // (No such folder.)
    }
  };
  for (const folder of searchedAnyway) {
    const agent = agentIn(folder);
    if (agent) {
      throw new Error(
        `This test would send its messages to the real agent ${path.join(folder, agent)}, ` +
          'which the app finds without the PATH. Run it where that is not installed.',
      );
    }
  }
  const folders = (process.env.PATH ?? '').split(path.delimiter);
  return folders.filter((folder) => !agentIn(folder)).join(path.delimiter);
}

/**
 * A user's files as the app sees them: settings, state and the default notebook (`~/Brulion`).
 * On Linux and macOS all of it is a temporary folder the app is pointed at through its
 * environment. Windows resolves its folders without the environment, so there the real profile
 * of the account is used and emptied — which is why Windows runs need `CI` (or
 * `BRULION_E2E_REAL_PROFILE=1`) to say that this is wanted.
 */
export class Profile {
  /** `env`: more of the app's environment (e.g. `TZ`), on top of what the profile sets. */
  constructor({ env = {} } = {}) {
    this.extraEnv = env;
    this.base = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-'));
    if (isWindows) {
      if (!process.env.CI && process.env.BRULION_E2E_REAL_PROFILE !== '1') {
        throw new Error(
          "On Windows the app's profile cannot be put elsewhere: these tests empty the real " +
            'one (settings and ~/Brulion). Set BRULION_E2E_REAL_PROFILE=1 if that is wanted.',
        );
      }
      this.home = os.homedir();
      this.folders = [
        path.join(process.env.APPDATA ?? '', IDENTIFIER),
        path.join(process.env.LOCALAPPDATA ?? '', IDENTIFIER),
        path.join(this.home, 'Brulion'),
      ];
      // The device state of the notebooks (their history, App Lock and index cache): the data
      // folder the app shares with brulion-cli (docs/TAURI.md "Device state").
      if (process.env.LOCALAPPDATA) {
        this.folders.push(path.join(process.env.LOCALAPPDATA, 'Brulion'));
      }
      this.folders.forEach(removeFolder);
    } else {
      this.home = path.join(this.base, 'home');
      this.folders = [this.home];
    }
    this.run = path.join(this.base, 'run');
    fs.mkdirSync(this.home, { recursive: true });
    fs.mkdirSync(this.run, { recursive: true, mode: 0o700 });
  }

  /** The default notebook's folder. */
  get vault() {
    return path.join(this.home, 'Brulion');
  }

  environment() {
    const env = { ...process.env };
    if (!isWindows) {
      Object.assign(env, {
        HOME: this.home,
        XDG_CONFIG_HOME: path.join(this.home, '.config'),
        XDG_DATA_HOME: path.join(this.home, '.local', 'share'),
        XDG_CACHE_HOME: path.join(this.home, '.cache'),
        XDG_STATE_HOME: path.join(this.home, '.local', 'state'),
        XDG_RUNTIME_DIR: this.run,
        // The socket's name, so the test need not work out the hash the app would give it.
        BRULION_APP_INSTANCE: path.join(this.run, 'brulion-e2e'),
      });
    }
    if (process.platform === 'darwin') {
      // WebKit keeps the page's own storage in ~/Library/WebKit and asks the system, not HOME, where
      // that is. Without this every profile has one `localStorage`: a panel one file left open is
      // open in all that follow (profile-web-storage.test.mjs).
      env.CFFIXED_USER_HOME = this.home;
    }
    if (process.platform === 'linux') {
      delete env.WAYLAND_DISPLAY;
      Object.assign(env, {
        GDK_BACKEND: 'x11',
        // No GPU on the test display: WebKitGTK's own renderer, drawn by the CPU.
        WEBKIT_DISABLE_DMABUF_RENDERER: '1',
        LIBGL_ALWAYS_SOFTWARE: '1',
        NO_AT_BRIDGE: '1',
      });
    }
    if (usesPort) {
      env.BRULION_E2E_CONTROL = this.portFile;
    }
    // Keep desktop E2E secrets inside the temporary profile (owner-only 0600) instead of
    // touching or hanging on the host OS keychain (e.g. macOS `security` on headless CI).
    if (!env.BRULION_KEYCHAIN_BACKEND) {
      env.BRULION_KEYCHAIN_BACKEND = 'file';
    }
    return Object.assign(env, this.extraEnv);
  }

  get socket() {
    return path.join(this.run, 'brulion-e2e-control');
  }

  get portFile() {
    return path.join(this.run, 'control.json');
  }

  remove() {
    this.folders.forEach(removeFolder);
    removeFolder(this.base);
  }
}

export class App {
  /** @type {Control} */
  control;

  constructor(profile, child, control, output) {
    this.profile = profile;
    this.child = child;
    this.control = control;
    this.output = output;
    this.seenJsErrors = null;
  }

  /**
   * Starts the app with `profile` and waits until its window answers and is idle — its notebook
   * loaded: the page drops the shell's `open` and `navigate` before that. On Linux this refuses
   * to run outside scripts/desktop-test.sh: the window would open on the user's own screen and
   * the app would talk to their session. `locked`: the app starts at its lock screen (App Lock).
   * `env`: more of the environment, for this start alone.
   */
  static async start(profile, args = [], { answersWithin = 60_000, locked = false, env = {} } = {}) {
    if (process.platform === 'linux' && process.env.BRULION_E2E_DISPLAY !== process.env.DISPLAY) {
      throw new Error('Run these tests through scripts/desktop-test.sh (a display of their own)');
    }
    const binary = appBinary();
    if (!fs.existsSync(binary)) {
      throw new Error(`No app at ${binary} (build it, or set BRULION_APP)`);
    }
    const output = [];
    const child = spawn(binary, ['--remote-control', ...fittedToScreen(args)], {
      env: { ...profile.environment(), ...env },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    // A test process that ends without stopping the app must not leave it running.
    const endWithTests = () => child.kill();
    process.once('exit', endWithTests);
    child.once('exit', () => process.removeListener('exit', endWithTests));
    child.stdout.on('data', (chunk) => output.push(chunk.toString()));
    child.stderr.on('data', (chunk) => output.push(chunk.toString()));
    let exited = null;
    const exit = new Promise((resolve) => {
      child.once('exit', (code, signal) => {
        exited = { code, signal };
        resolve();
      });
    });
    const checkRuns = () => {
      if (exited) {
        throw new Gone(`the app exited (${JSON.stringify(exited)})`);
      }
    };

    let control;
    let app;
    try {
      control = await until(
        async () => {
          checkRuns();
          if (usesPort) {
            if (!fs.existsSync(profile.portFile)) {
              return null;
            }
            const { port, token } = JSON.parse(fs.readFileSync(profile.portFile, 'utf8'));
            return Control.connect({ port, token });
          }
          return fs.existsSync(profile.socket) ? Control.connect({ path: profile.socket }) : null;
        },
        'the app listens for control requests',
        90_000,
      );
      app = new App(profile, child, control, output);
      // The page is up once `state` holds what the window shows …
      await until(
        async () => {
          if (control.closed) {
            // An app that ends lets go of its connection a moment before its exit code is known.
            await Promise.race([exit, deadline(2_000)]);
            checkRuns();
            throw new Gone('the app closed the connection and still runs');
          }
          return (await app.state()).window;
        },
        'the window answers',
        answersWithin,
      );
      if (locked) {
        // A locked app tells its `state` and takes `quit`, nothing else.
        return app;
      }
      // … and acts on what it is told once it has loaded its notebook, which `idle` waits for: an
      // `open` sent before that is answered by the shell but dropped by the page, which stays on
      // the journal (on Windows the window can answer before the page is ready).
      await app.idle(answersWithin);
      return app;
    } catch (err) {
      // Nobody else can stop this app, and with it running the test process would never end.
      control?.close();
      await endProcess(child);
      throw new Error(`${err.message}\n--- the app's output ---\n${output.join('')}`);
    }
  }

  state() {
    return this.control.call('state');
  }

  /** The items matching a selector (`{ text | objectName | type, exact, … }`). */
  async find(selector) {
    return (await this.control.call('find', selector)).items;
  }

  async exists(selector) {
    return (await this.find(selector)).length > 0;
  }

  /** A click on an item, waited for when it is named by a selector, or on a point (`clickWhenShown`). */
  click(target, options = {}) {
    return clickWhenShown(this.control, target, options);
  }

  /**
   * Opens a block for typing: clicks what it shows (`target`, a selector) and waits until its
   * editor has the keyboard; the editor. `source`: the block's Markdown, where it is not the text
   * looked for (`blockEditor`).
   *
   * The click falls on the middle of the item. A line whose middle is a link is opened by a click
   * at a place without one (`restingBox`, then `blockEditor`).
   */
  async openBlock(target, source = target.text) {
    await this.click(target);
    return this.blockEditor(source);
  }

  /**
   * The editor of the block whose Markdown is `source` (as the app tells an item's text: no space
   * at its ends), once it has the keyboard. Keys that come when no block is open are typed into
   * nothing, and the test would fail much later, over what they should have brought up.
   */
  blockEditor(source, ms = 15_000) {
    return until(
      async () => {
        const item = (await this.state()).focusedItem;
        // (The row that adds a block is a field of its own.)
        if (item?.tag === 'textarea' && item.objectName !== 'outliner-append-input' && item.text === source) {
          return item;
        }
        const { type, objectName, text } = item ?? {};
        throw new Error(`the keyboard is ${item ? `in ${JSON.stringify({ type, objectName, text })}` : 'in no item'}`);
      },
      `the block ${JSON.stringify(source)} is open for typing`,
      ms,
    );
  }

  /**
   * The rectangle of the one shown item that matches `selector`, for a click beside it or on a part
   * of it (an item as a whole is clicked by its selector). Read once the page is idle: a page goes
   * on moving after its text is drawn — a note's word count comes with an answer of its own, takes
   * a line of the toolbar and moves the blocks down —, and a click at the place an item had a
   * moment ago falls on something else.
   */
  async restingBox(selector) {
    await this.waitFor(selector);
    await this.idle();
    const items = await this.find(selector);
    if (items.length !== 1) {
      throw new Error(`${items.length} shown items match ${JSON.stringify(selector)}, not one`);
    }
    return items[0].geometry;
  }

  type(text) {
    return this.control.call('type', { text }, 60_000);
  }

  key(sequence, count = 1) {
    return this.control.call('key', { sequence, count });
  }

  /**
   * Waits for a condition of `waitFor` (`{ text | objectName | route | idle, gone }`). A wait that
   * fails names its condition, with `what` before it if given, and, being thrown here and not by
   * the socket, the test's line.
   */
  async waitFor(condition, ms = 15_000, what = '') {
    const named = `${what ? `${what}: ` : ''}${JSON.stringify(condition)}`;
    try {
      return await this.control.call('waitFor', { ...condition, ms }, ms + 10_000);
    } catch (err) {
      if (!(err instanceof ControlError) || err.code !== 'timeout') {
        err.message = `${named}: ${err.message}`;
        throw err;
      }
      const message = `${named} did not hold within ${ms} ms`;
      throw new ControlError('waitFor', { code: err.code, message, details: err.details });
    }
  }

  idle(ms = 15_000) {
    return this.waitFor({ idle: true }, ms);
  }

  /** The notebook's folder the app shows. */
  async vault() {
    return (await this.state()).vault.path;
  }

  /** The text of a file of the notebook ("" while it is not there). */
  async read(relative) {
    const file = path.join(await this.vault(), relative);
    return fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
  }

  /**
   * Writes a note into the notebook as another program would (`relative` with `/`) and waits
   * until the page tree shows it; its full path.
   */
  async writeNote(relative, text) {
    const file = path.join(await this.vault(), ...relative.split('/'));
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text);
    const normalized = relative.replace(/\\/g, '/').replace(/^\.\//, '').replace(/^\/+/, '');
    const title = path.posix.basename(normalized, '.md');
    const isCollapsedSystem = /^(journals|templates)\//i.test(normalized);
    if (isCollapsedSystem && (await this.exists({ objectName: 'pagetree-tab-recent' }))) {
      await this.click({ objectName: 'pagetree-tab-recent' });
      try {
        await this.waitFor({ text: title, exact: true }, 20_000);
      } finally {
        if (await this.exists({ objectName: 'pagetree-tab-files' })) {
          await this.click({ objectName: 'pagetree-tab-files' });
        }
      }
      return file;
    }
    await this.waitFor({ text: title, exact: true }, 20_000);
    return file;
  }

  /** The handle of the first shown item named `objectName`, for `find`'s `within`. */
  async handleOf(objectName) {
    const [item] = await this.find({ objectName });
    if (!item) {
      throw new Error(`no item named ${objectName}`);
    }
    return item.handle;
  }

  /** Today as the app counts it (`YYYY-MM-DD`): the date of its journal file. */
  async today() {
    return path.basename(await this.journalFile(), '.md');
  }

  /** Today's journal file (with `/`, as `writeNote` takes it): the only one a new notebook has. */
  async journalFile() {
    const folder = path.join(await this.vault(), 'journals');
    const files = fs.existsSync(folder) ? fs.readdirSync(folder).filter((f) => f.endsWith('.md')) : [];
    if (files.length !== 1) {
      throw new Error(`expected one journal file, found ${JSON.stringify(files)}`);
    }
    return `journals/${files[0]}`;
  }

  /**
   * Goes through the first-run setup choosing Polish, so that every test reads the same texts
   * whatever the machine's language is.
   */
  async finishSetup() {
    await this.waitFor({ objectName: 'intro-view' }, 30_000);
    await this.click({ objectName: 'intro-lang-pl' });
    await this.waitFor({ text: 'Witaj w Brulionie', exact: true });
    for (let step = 0; step < 4; step += 1) {
      await this.click({ objectName: 'intro-next-btn' });
    }
    await this.waitFor({ objectName: 'intro-view', gone: true });
    await this.idle();
    // The setup ends with the caret in today's add-a-block field. The tests that follow start
    // from the row as it is when nothing is being written: its button, `outliner-append-trigger`.
    if ((await this.state()).focusedItem?.objectName === 'outliner-append-input') {
      await this.key('Escape');
      await this.idle();
    }
  }

  /**
   * Gives an app that is already running to the next suite as one that has just started
   * (`command test-pool-reset`, which needs the app to have been started with `POOL_APP_ENV`):
   * the app leaves its notebook for the new, empty folder `vaultDir`, gets back the settings it
   * had, forgets what the last suite left in its window and reloads the page, and this waits until
   * the page shows the new notebook. A pooled suite's `finishSetup` follows, as after a start.
   */
  async resetForPool(vaultDir) {
    fs.mkdirSync(vaultDir, { recursive: true });
    await this.control.call('command', { id: 'test-pool-reset', arg: vaultDir }, 120_000);
    // The page that was there has gone with its errors: a new one counts from its first.
    this.seenJsErrors = null;
    await until(async () => (await this.state()).window, 'the window answers after a reset', 60_000);
    await this.idle(60_000);
    const shown = await this.vault();
    if (fs.realpathSync(shown) !== fs.realpathSync(vaultDir)) {
      throw new Error(`the app shows ${shown} after a reset, not ${vaultDir}`);
    }
  }

  /** A PNG of the window where the app can take one; "" elsewhere. */
  async screenshot(file) {
    if (!canScreenshot) {
      return '';
    }
    return (await this.control.call('screenshot', { path: file })).path;
  }

  /** What the app wrote to its output so far. */
  log() {
    return this.output.join('');
  }

  get running() {
    return this.child.exitCode === null && this.child.signalCode === null;
  }

  /**
   * Checks `state.jsErrors` for any new uncaught errors in the WebView since the last check.
   * An error that arrives after a test's last request is reported by the next check (the next
   * test's `afterEach`, or `stop()`).
   */
  async assertNoJsErrors() {
    if (!this.running) {
      return;
    }
    let state;
    try {
      state = await this.control.call('state', {}, 5_000);
    } catch {
      // The app is going down or stuck: the test itself reports that.
      return;
    }
    if (!state || typeof state !== 'object' || !('openPopups' in state)) {
      // The page did not answer (still loading, or gone): what only it knows is missing. (The shell
      // gives `currentRoute` and the rest of its own in any case.)
      return;
    }
    assertJsErrorsShape(state.jsErrors);
    const { fresh, missed, seen } = freshJsErrors(state.jsErrors, this.seenJsErrors);
    this.seenJsErrors = seen;
    if (fresh.length > 0 || missed > 0) {
      assert.fail(formatJsErrors(fresh, missed));
    }
  }

  /**
   * Ends the app at once, as a crash or the system would (SIGKILL; Windows: TerminateProcess):
   * no quit, nothing done on the way out. Then lets go of what it leaves behind — its output, the
   * control connection, and the socket or port file a new start must not try first.
   */
  async kill() {
    if (this.running) {
      const gone = new Promise((resolve) => this.child.once('exit', resolve));
      this.child.kill('SIGKILL');
      await gone;
    }
    await endProcess(this.child);
    this.control.close();
    for (const file of [this.profile.socket, this.profile.portFile]) {
      fs.rmSync(file, { force: true });
    }
  }

  /** Asks the app to quit and waits until its process is gone (ending it if it stays). */
  async stop() {
    let jsError = null;
    try {
      await this.assertNoJsErrors();
    } catch (err) {
      jsError = err;
    }
    if (this.running) {
      const gone = new Promise((resolve) => this.child.once('exit', resolve));
      try {
        await this.control.call('quit', {}, 5_000);
      } catch {
        // Already going, or not answering: it is ended below.
      }
      const left = await Promise.race([gone.then(() => true), deadline(10_000).then(() => false)]);
      if (!left) {
        await endProcess(this.child);
      }
    }
    this.control.close();
    if (jsError) {
      throw jsError;
    }
  }
}

/**
 * Shared `afterEach` hook for desktop E2E tests: checks `state.jsErrors` first, saves diagnostic
 * artifacts on failure (or on new uncaught JS errors), and fails a passed test when its page
 * logged uncaught errors while preserving an already-failed test's original error.
 * An error that arrives after a test's last request is reported by the next check.
 */
export function appAfterEach(getApp, { extraArtifacts } = {}) {
  return async (t) => {
    const app = getApp();
    if (!app) {
      return;
    }
    let jsError = null;
    try {
      await app.assertNoJsErrors();
    } catch (err) {
      jsError = err;
    }
    const bodyFailed = t.passed === false;
    if (bodyFailed && jsError) {
      t.diagnostic?.(jsError.message);
    }
    const folder = process.env.BRULION_E2E_ARTIFACTS;
    if (folder && (bodyFailed || jsError)) {
      fs.mkdirSync(folder, { recursive: true });
      const name = `${path.basename(t.filePath ?? 'test', '.test.mjs')}-${t.name}`.replace(
        /[^\p{L}\p{N}]+/gu,
        '-',
      );
      fs.writeFileSync(path.join(folder, `${name}.log`), app.log());
      try {
        fs.writeFileSync(
          path.join(folder, `${name}.state.json`),
          JSON.stringify(await app.state(), null, 2),
        );
        if (extraArtifacts) {
          await extraArtifacts(app, folder, name);
        }
        await app.screenshot(path.join(path.resolve(folder), `${name}.png`));
      } catch {
        // The app is gone or stuck: its output is what there is.
      }
    }
    if (!bodyFailed && jsError) {
      throw jsError;
    }
  };
}

/** The one pool of a process that runs pooled suites (`pool()`). */
let sharedPool = null;

/**
 * The pool of this process: its app is started with a profile of its own, and each lease gives it
 * a new notebook folder inside that profile (the app deletes the last one; a folder it leaves,
 * Windows' real `~/Brulion`, is removed here).
 */
export function pool() {
  sharedPool ??= new AppPool({
    start: async (key) => {
      const profile = new Profile({ env: JSON.parse(key) });
      try {
        const app = await App.start(profile, [], { env: { [POOL_APP_ENV]: '1' } });
        app.poolVault = profile.vault;
        app.poolResets = 0;
        return app;
      } catch (err) {
        profile.remove();
        throw err;
      }
    },
    reset: async (app) => {
      app.poolResets += 1;
      const next = path.join(app.profile.base, 'pool', `notebook-${app.poolResets}`);
      const previous = app.poolVault;
      await app.resetForPool(next);
      app.poolVault = next;
      removeFolder(previous);
    },
    stop: async (app) => {
      try {
        await app.stop();
      } finally {
        app.profile.remove();
      }
    },
  });
  return sharedPool;
}

/** Ends the pool's app, if a pooled suite started one. */
export async function shutdownPool() {
  const ended = sharedPool?.shutdown();
  sharedPool = null;
  await ended;
}

/** The profile a pooled suite sees: the app's, with the notebook of the lease as its `vault`. */
function pooledProfile(app) {
  return Object.create(app.profile, { vault: { get: () => app.poolVault, enumerable: true } });
}

/**
 * The pooled app for a suite — the pool's one app, moved to a new empty notebook and, with
 * `setup`, taken through the first-run setup — as `{ app, profile, release() }`. `env`: more of
 * the app's environment, which an app of the pool shares only with the suites that ask for the
 * same.
 */
export async function acquirePooledApp({ env = {}, setup = false } = {}) {
  const lease = await pool().acquire(JSON.stringify(env));
  let released = false;
  const release = async () => {
    if (released) {
      return;
    }
    released = true;
    try {
      await lease.app.assertNoJsErrors();
    } finally {
      lease.release();
    }
  };
  try {
    if (setup) {
      await lease.app.finishSetup();
    }
  } catch (err) {
    lease.release();
    throw err;
  }
  return { app: lease.app, profile: pooledProfile(lease.app), release };
}

/** `useApp` for a suite that shares the pool's app (see `useApp`'s `pooled`). */
function usePooledApp({ after, afterEach }, { setup, env }) {
  let lease;
  let starting;
  const start = () => {
    starting ??= (async () => {
      lease = await acquirePooledApp({ env, setup });
      return lease.app;
    })();
    return starting;
  };
  afterEach(appAfterEach(() => lease?.app));
  after(async () => {
    try {
      await lease?.release();
    } finally {
      // Run alone (not through the pool's runner, which ends the app when it is done), a suite
      // ends the app it started itself.
      if (process.env[MANAGED_ENV] !== '1') {
        await shutdownPool();
      }
    }
  });
  return {
    app: start,
    profile: () => lease?.profile,
    async restart() {
      throw new Error(
        'a pooled suite cannot restart the app: a test of a restart needs an app of its own ' +
          '(drop `pooled: true`)',
      );
    },
  };
}

/**
 * For a test file: `await app()` gives the running app — started with a new profile the first
 * time a test asks for it (and, with `setup`, taken through the first-run setup) —, `restart()`
 * starts it again with the same profile. After a failed test the window's picture, the app's
 * state and its output go into `BRULION_E2E_ARTIFACTS`; at the end the app is stopped and the
 * profile removed.
 *
 * (Started on demand, not in a `before` hook: a run that filters this file's tests out by name
 * then starts nothing, and the test runner does not wait for one `before` of a file before it
 * runs the next.)
 *
 * `pooled: true` is the file's own word that it is *stateless*: that it needs nothing of a start
 * of the app — no restart, no App Lock, no profile of its own, no quit — and leaves nothing a
 * later file must not find. With `BRULION_DESKTOP_POOL=1` (`scripts/desktop-test.sh --pool`) such
 * a file gets the running app of the pool, moved to a new empty notebook with the settings of
 * a start (`pool()`); otherwise, and for every file that does not say so, the app is started
 * for the file alone. `tests/desktop/lib/pool.mjs` names what may never be pooled.
 */
export function useApp({ after, afterEach }, { setup = false, env = {}, pooled = false } = {}) {
  if (pooled && poolEnabled()) {
    return usePooledApp({ after, afterEach }, { setup, env });
  }
  let profile;
  let app;
  let starting;
  const start = () => {
    starting ??= (async () => {
      profile = new Profile({ env });
      app = await App.start(profile);
      if (setup) {
        await app.finishSetup();
      }
      return app;
    })();
    return starting;
  };
  afterEach(appAfterEach(() => app));
  after(async () => {
    try {
      await app?.stop();
    } finally {
      profile?.remove();
    }
  });
  return {
    app: start,
    profile: () => profile,
    async restart(args = [], options = {}) {
      const before = await start();
      let stopErr = null;
      try {
        await before.stop();
      } catch (err) {
        stopErr = err;
      }
      // Until the new one is up there is none: a start that fails is what the next test gets too.
      app = undefined;
      starting = App.start(profile, args, options);
      app = await starting;
      if (stopErr) {
        throw stopErr;
      }
      return app;
    },
  };
}
