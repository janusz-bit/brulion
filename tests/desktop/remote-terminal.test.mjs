// End-to-end tests for the live remote PTY terminal inside RemoteThreadCanvas:
// 1. Cross-platform (Linux, macOS, Windows) against a loopback ACP host: opens a remote terminal
//    from RemoteThreadCanvas, sends Polish UTF-8 keystrokes in FIFO order, recovers across a
//    transient 503 output poll drop, stops and reconnects cleanly, and closes the host terminal
//    via DELETE when leaving the canvas.
// 2. Real host PTY (Linux & macOS with built `brulion-cli`): proxies `/projects/*/terminals` and
//    `/terminals/*` directly to a live `brulion-cli acp serve --projects ...` subprocess so the
//    desktop app drives a real OS shell PTY with Polish UTF-8 round-trip and verifies cleanup.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const cli = process.env.BRULION_CLI ?? '';
const skipRealPty =
  (process.platform === 'win32' && 'real POSIX PTY test uses /bin/sh on Linux and macOS') ||
  (!cli && 'no brulion-cli (BRULION_CLI, or scripts/desktop-test.sh --cli)');

const session = useApp({ after, afterEach }, { setup: true });

function writeJson(res, status, body) {
  if (status === 204) {
    res.writeHead(204);
    res.end();
    return;
  }
  const text = JSON.stringify(body);
  res.writeHead(status, {
    'Content-Type': 'application/json',
    'Content-Length': Buffer.byteLength(text),
  });
  res.end(text);
}

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });
}

function httpRequest(urlString, { method = 'GET', headers = {}, body } = {}) {
  return new Promise((resolve, reject) => {
    const req = http.request(urlString, { method, headers }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        resolve({
          status: res.statusCode ?? 0,
          headers: res.headers,
          body: Buffer.concat(chunks),
        });
      });
    });
    req.on('error', reject);
    if (body && body.length > 0) {
      req.write(body);
    }
    req.end();
  });
}

/**
 * Starts a loopback fake ACP host with `terminal` support for deterministic UI, reconnect,
 * Polish UTF-8 ordering, stop/reconnect, and leave-cleanup verification.
 */
async function startFakeTerminalHost() {
  const token = 'bat_remote_pty_e2e_1';
  const deviceId = 'dev_remote_pty_fake';
  const threadPath = 'AI/acp--remote_pty_e2e.md';
  let nextTid = 1;
  const terminals = new Map();
  const state = {
    paired: null,
    opens: [],
    inputs: new Map(),
    resizes: [],
    deletes: [],
    failNextOutputOnce: false,
    outputErrorsInjected: 0,
  };

  const flushWaiters = (term) => {
    for (const waiter of term.waiters.splice(0)) {
      clearTimeout(waiter.timer);
      if (term.closed) {
        writeJson(waiter.res, 404, { error: { code: 'no_terminal', message: 'No such terminal' } });
        continue;
      }
      const slice = term.buf.subarray(waiter.from);
      writeJson(waiter.res, 200, {
        from: waiter.from,
        data: slice.toString('base64'),
        next: term.buf.length,
        exited: term.exited,
        ...(term.exited ? { exitCode: 0 } : {}),
      });
    }
  };

  const appendOutput = (tid, text) => {
    const term = terminals.get(tid);
    if (!term || term.closed) return;
    term.buf = Buffer.concat([term.buf, Buffer.from(text, 'utf8')]);
    flushWaiters(term);
  };

  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    const ep = url.pathname.replace(/^\/acp\/v1\//, '');
    const rawBuf = await readBody(req);
    const raw = rawBuf.toString('utf8');
    let body = {};
    if (raw) {
      try {
        body = JSON.parse(raw);
      } catch {
        return writeJson(res, 400, { error: { code: 'bad_json', message: 'Invalid JSON' } });
      }
    }

    if (req.method === 'POST' && ep === 'pair') {
      state.paired = body;
      return writeJson(res, 200, {
        token,
        device: { id: deviceId, name: body.device || 'e2e-client' },
      });
    }
    if (req.headers.authorization !== `Bearer ${token}`) {
      return writeJson(res, 401, { error: { code: 'unauthorized', message: 'Unauthorized' } });
    }

    if (req.method === 'GET' && ep === 'info') {
      return writeJson(res, 200, {
        protocol: 1,
        version: '0.49.0',
        host: 'nixos-fake-pty',
        features: ['chats', 'code', 'devices', 'terminal'],
        agents: [{ id: 'claude', name: 'Claude Code', command: 'claude' }],
      });
    }
    if (req.method === 'GET' && ep === 'devices') {
      return writeJson(res, 200, {
        you: deviceId,
        devices: [
          { id: 'host', name: 'nixos-fake-pty', kind: 'computer', scopes: ['see', 'steer', 'start'] },
        ],
      });
    }
    if (req.method === 'GET' && ep === 'projects') {
      return writeJson(res, 200, {
        projects: [{ id: 'brulion', name: 'brulion', path: '/tmp/brulion' }],
      });
    }
    if (req.method === 'GET' && ep === 'chats') {
      const watched = url.searchParams.get('path') || '';
      const wait = Number(url.searchParams.get('wait') || '0');
      const since = Number(url.searchParams.get('since') || '-1');
      const payload = {
        revision: 4,
        chats: [
          {
            path: threadPath,
            name: 'Remote PTY E2E thread',
            partner: 'acp:claude',
            partnerName: 'Claude Code',
            state: 'idle',
            status: 'Ready',
            project: 'brulion',
            worktree: '/tmp/brulion',
            branch: 'main',
            messages: 2,
          },
        ],
        agents: [{ id: 'acp:claude', name: 'Claude Code', running: 0 }],
      };
      if (watched === threadPath) {
        payload.detail = { path: threadPath, state: 'idle', status: 'Ready', messages: 2 };
      }
      if (wait > 0 && since >= 4) {
        setTimeout(() => writeJson(res, 200, payload), 400);
        return undefined;
      }
      return writeJson(res, 200, payload);
    }
    if (req.method === 'GET' && ep === 'chats/page') {
      return writeJson(res, 200, {
        path: threadPath,
        text: '- 🧑 Otwórz zdalny terminal.\n  czas:: 2026-12-15 14:00\n- 🤖 Gotowe do testu.\n  czas:: 2026-12-15 14:01\n',
      });
    }
    if (req.method === 'GET' && ep === 'projects/brulion/changes') {
      return writeJson(res, 200, { changes: [], truncated: false });
    }
    if (req.method === 'POST' && ep === 'projects/brulion/terminals') {
      const tid = `t_${nextTid++}`;
      const banner = `\x1b[32mjan@workstation\x1b[0m:~$ [session:${tid}]\r\n`;
      terminals.set(tid, {
        buf: Buffer.from(banner, 'utf8'),
        lineBuf: '',
        exited: false,
        closed: false,
        waiters: [],
      });
      state.opens.push({ tid, body });
      state.inputs.set(tid, '');
      return writeJson(res, 201, { terminal: tid });
    }

    const match = /^terminals\/([^/]+)(?:\/(output|input|resize))?$/.exec(ep);
    if (match) {
      const [, tid, action] = match;
      const term = terminals.get(tid);
      if (!term || term.closed) {
        return writeJson(res, 404, { error: { code: 'no_terminal', message: 'No such terminal' } });
      }
      if (req.method === 'DELETE' && !action) {
        term.closed = true;
        state.deletes.push(tid);
        flushWaiters(term);
        return writeJson(res, 204);
      }
      if (req.method === 'POST' && action === 'resize') {
        state.resizes.push({ tid, columns: body.columns, rows: body.rows });
        return writeJson(res, 204);
      }
      if (req.method === 'POST' && action === 'input') {
        const chunk = Buffer.from(body.data || '', 'base64').toString('utf8');
        state.inputs.set(tid, `${state.inputs.get(tid) ?? ''}${chunk}`);
        for (const ch of chunk) {
          if (ch === '\r' || ch === '\n') {
            const line = term.lineBuf;
            term.lineBuf = '';
            appendOutput(tid, `\r\nOUT:${line}\r\n`);
          } else {
            term.lineBuf += ch;
          }
        }
        return writeJson(res, 204);
      }
      if (req.method === 'GET' && action === 'output') {
        if (state.failNextOutputOnce) {
          state.failNextOutputOnce = false;
          state.outputErrorsInjected += 1;
          return writeJson(res, 503, { error: { code: 'unavailable', message: 'Transient outage' } });
        }
        const from = Math.max(0, Number(url.searchParams.get('from') || '0'));
        const wait = Math.max(0, Number(url.searchParams.get('wait') || '0'));
        if (term.buf.length > from || wait === 0) {
          const slice = term.buf.subarray(from);
          return writeJson(res, 200, {
            from,
            data: slice.toString('base64'),
            next: term.buf.length,
            exited: term.exited,
          });
        }
        const waiter = { from, res };
        waiter.timer = setTimeout(() => {
          term.waiters = term.waiters.filter((w) => w !== waiter);
          writeJson(res, 200, {
            from,
            data: '',
            next: term.buf.length,
            exited: term.exited,
          });
        }, Math.min(wait, 2) * 1000);
        term.waiters.push(waiter);
        return undefined;
      }
    }

    return writeJson(res, 404, { error: { code: 'not_found', message: 'Not found' } });
  });

  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  return {
    deviceId,
    port: server.address().port,
    state,
    appendOutput,
    close() {
      for (const term of terminals.values()) {
        term.closed = true;
        flushWaiters(term);
      }
      server.closeAllConnections();
      server.close();
    },
  };
}

/**
 * Spawns a real `brulion-cli acp serve --projects ...` daemon with a real OS shell PTY and wraps
 * it in a thin loopback proxy that supplies the remote thread listing while forwarding all
 * `/projects/demo/terminals` and `/terminals/*` calls verbatim to the live daemon.
 */
async function startRealCliPtyProxy() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'brulion-pty-e2e-'));
  const vaultDir = path.join(tmpDir, 'vault');
  const stateDir = path.join(tmpDir, 'state');
  const stateFile = path.join(tmpDir, 'acp-state.json');
  const projectDir = path.join(tmpDir, 'demo-project');
  const projectsFile = path.join(tmpDir, 'projects.json');
  fs.mkdirSync(vaultDir, { recursive: true });
  fs.mkdirSync(stateDir, { recursive: true });
  fs.mkdirSync(projectDir, { recursive: true });
  fs.writeFileSync(
    projectsFile,
    `${JSON.stringify([{ id: 'demo', name: 'demo', path: projectDir }], null, 2)}\n`,
    'utf8',
  );

  const utf8 = process.platform === 'darwin' ? 'en_US.UTF-8' : 'C.UTF-8';
  const childEnv = { ...process.env, SHELL: '/bin/sh', LANG: utf8, LC_ALL: utf8 };

  const pairJson = execFileSync(cli, ['acp', 'pair', '--state-file', stateFile], {
    env: childEnv,
    encoding: 'utf8',
  });
  const pairCode = JSON.parse(pairJson).result.code;
  assert.ok(typeof pairCode === 'string' && pairCode.length > 0, pairJson);

  const child = spawn(
    cli,
    [
      'acp',
      'serve',
      '--vault',
      vaultDir,
      '--state-dir',
      stateDir,
      '--state-file',
      stateFile,
      '--projects',
      projectsFile,
      '--agent',
      'claude',
      '--port',
      '0',
      '--stop-on-eof',
    ],
    { env: childEnv, stdio: ['pipe', 'pipe', 'pipe'] },
  );

  let stderrBuf = '';
  child.stderr.setEncoding('utf8');
  child.stderr.on('data', (chunk) => {
    stderrBuf += chunk;
  });

  const cliPort = await new Promise((resolve, reject) => {
    let stdoutBuf = '';
    const timer = setTimeout(() => {
      reject(new Error(`brulion-cli acp serve did not start: ${stderrBuf}`));
    }, 15_000);
    child.once('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`brulion-cli acp serve exited early (${code}): ${stderrBuf}`));
    });
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk) => {
      stdoutBuf += chunk;
      const nl = stdoutBuf.indexOf('\n');
      if (nl !== -1) {
        clearTimeout(timer);
        try {
          const envelope = JSON.parse(stdoutBuf.slice(0, nl));
          resolve(Number(envelope.result.port));
        } catch (err) {
          reject(err);
        }
      }
    });
  });

  // Pair directly with the real `acp serve` instance to obtain its real Bearer token.
  const pairResp = await httpRequest(`http://127.0.0.1:${cliPort}/acp/v1/pair`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: Buffer.from(JSON.stringify({ code: pairCode, device: 'e2e-proxy' }), 'utf8'),
  });
  assert.equal(pairResp.status, 200, pairResp.body.toString('utf8'));
  const realToken = JSON.parse(pairResp.body.toString('utf8')).token;
  assert.ok(realToken, 'missing token from real acp serve');

  const proxyToken = 'bat_remote_pty_proxy_2';
  const deviceId = 'dev_remote_pty_real';
  const threadPath = 'AI/acp--real_pty_e2e.md';
  const state = {
    paired: null,
    openedTerminals: [],
    deletedTerminals: [],
  };

  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    const ep = url.pathname.replace(/^\/acp\/v1\//, '');
    const rawBuf = await readBody(req);

    if (req.method === 'POST' && ep === 'pair') {
      state.paired = JSON.parse(rawBuf.toString('utf8') || '{}');
      return writeJson(res, 200, {
        token: proxyToken,
        device: { id: deviceId, name: state.paired.device || 'e2e-client' },
      });
    }
    if (req.headers.authorization !== `Bearer ${proxyToken}`) {
      return writeJson(res, 401, { error: { code: 'unauthorized', message: 'Unauthorized' } });
    }

    // Forward info, projects, and all terminal routes straight to real `brulion-cli acp serve`.
    if (
      ep === 'info' ||
      ep === 'projects' ||
      ep === 'projects/demo/terminals' ||
      ep.startsWith('terminals/')
    ) {
      const upstream = await httpRequest(`http://127.0.0.1:${cliPort}${url.pathname}${url.search}`, {
        method: req.method,
        headers: {
          Authorization: `Bearer ${realToken}`,
          ...(req.headers['content-type'] ? { 'Content-Type': req.headers['content-type'] } : {}),
        },
        body: rawBuf,
      });
      if (req.method === 'POST' && ep === 'projects/demo/terminals' && upstream.status === 201) {
        const parsed = JSON.parse(upstream.body.toString('utf8'));
        if (parsed.terminal) state.openedTerminals.push(parsed.terminal);
      }
      if (req.method === 'DELETE' && /^terminals\/[^/]+$/.test(ep) && upstream.status === 204) {
        state.deletedTerminals.push(ep.slice('terminals/'.length));
      }
      const outHeaders = {};
      if (upstream.headers['content-type']) {
        outHeaders['Content-Type'] = upstream.headers['content-type'];
      }
      if (upstream.status !== 204) {
        outHeaders['Content-Length'] = upstream.body.length;
      }
      res.writeHead(upstream.status, outHeaders);
      res.end(upstream.status === 204 ? undefined : upstream.body);
      return undefined;
    }

    if (req.method === 'GET' && ep === 'devices') {
      return writeJson(res, 200, {
        you: deviceId,
        devices: [{ id: 'host', name: 'live-cli-host', kind: 'computer', scopes: ['see', 'steer', 'start'] }],
      });
    }
    if (req.method === 'GET' && ep === 'chats') {
      const watched = url.searchParams.get('path') || '';
      const wait = Number(url.searchParams.get('wait') || '0');
      const since = Number(url.searchParams.get('since') || '-1');
      const payload = {
        revision: 2,
        chats: [
          {
            path: threadPath,
            name: 'Live CLI PTY E2E thread',
            partner: 'acp:claude',
            partnerName: 'Claude Code',
            state: 'idle',
            status: 'Ready',
            project: 'demo',
            worktree: projectDir,
            branch: 'main',
            messages: 1,
          },
        ],
        agents: [{ id: 'acp:claude', name: 'Claude Code', running: 0 }],
      };
      if (watched === threadPath) {
        payload.detail = { path: threadPath, state: 'idle', status: 'Ready', messages: 1 };
      }
      if (wait > 0 && since >= 2) {
        setTimeout(() => writeJson(res, 200, payload), 400);
        return undefined;
      }
      return writeJson(res, 200, payload);
    }
    if (req.method === 'GET' && ep === 'chats/page') {
      return writeJson(res, 200, {
        path: threadPath,
        text: '- 🧑 Uruchom prawdziwy PTY przez brulion-cli.\n  czas:: 2026-12-15 14:05\n',
      });
    }
    if (req.method === 'GET' && ep === 'projects/demo/changes') {
      return writeJson(res, 200, { changes: [], truncated: false });
    }
    return writeJson(res, 404, { error: { code: 'not_found', message: 'Not found' } });
  });

  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  return {
    deviceId,
    cliPort,
    realToken,
    port: server.address().port,
    state,
    async probeTerminalOutput(tid) {
      return httpRequest(
        `http://127.0.0.1:${cliPort}/acp/v1/terminals/${encodeURIComponent(tid)}/output?from=0&wait=0`,
        { headers: { Authorization: `Bearer ${realToken}` } },
      );
    },
    close() {
      server.closeAllConnections();
      server.close();
      try {
        child.stdin.end();
      } catch {
        // ignore
      }
      child.kill('SIGTERM');
      fs.rmSync(tmpDir, { recursive: true, force: true });
    },
  };
}

async function pairHostInUi(app, hostPort, hostName) {
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ objectName: 'agents-view' }, 15_000);
  await app.click({ objectName: 'agents-manage-devices-btn' });
  await app.waitFor({ objectName: 'acp-offer-input' }, 15_000);
  await app.click({ objectName: 'acp-offer-input' });
  const address = encodeURIComponent(`http://127.0.0.1:${hostPort}`);
  await app.type(`brulion://pair?url=${address}&code=ABCD-EFGH&name=${encodeURIComponent(hostName)}`);
  await until(
    async () => {
      const [button] = await app.find({ objectName: 'acp-pair-device-btn' });
      return button?.enabled && !button.obscured ? button : null;
    },
    'the Pair button is enabled and clear',
  );
  await app.click({ objectName: 'acp-pair-device-btn' });
}

test('RemoteThreadCanvas opens a remote PTY, keeps Polish UTF-8 input order, reconnects after drop, stops/reconnects, and cleans up on leave', async (t) => {
  const host = await startFakeTerminalHost();
  t.after(() => host.close());
  const app = await session.app();

  await pairHostInUi(app, host.port, 'nixos-fake-pty');
  await until(() => host.state.paired, 'app paired with fake terminal host', 20_000);

  const threadBtn = `agents-remote-thread-${host.deviceId}-0`;
  await app.waitFor({ objectName: threadBtn }, 20_000);
  await app.click({ objectName: threadBtn });
  await app.waitFor({ objectName: 'remote-thread-canvas' }, 15_000);

  // Open the live remote terminal dock.
  await app.waitFor({ objectName: 'remote-toggle-terminal-btn' }, 15_000);
  await app.click({ objectName: 'remote-toggle-terminal-btn' });
  await app.waitFor({ objectName: 'remote-terminal-dock' }, 15_000);
  await app.waitFor({ objectName: 'remote-terminal-output' }, 15_000);

  const firstTid = await until(() => host.state.opens[0]?.tid, 'host opened remote terminal', 15_000);
  await until(
    async () =>
      (await app.find({ text: `[session:${firstTid}]`, within: await app.handleOf('remote-terminal-output') }))
        .length > 0,
    'initial prompt rendered in remote terminal',
    15_000,
  );

  // Type a Polish UTF-8 command directly into the terminal screen and verify exact FIFO arrival.
  await app.click({ objectName: 'remote-terminal-output' });
  const commandText = 'zażółć gęślą jaźń: 1+2=3';
  await app.type(commandText);
  await app.key('Return');

  await until(
    () => (host.state.inputs.get(firstTid) ?? '').includes(`${commandText}\r`),
    'host received exact Polish UTF-8 command in FIFO order',
    15_000,
  );
  await until(
    async () =>
      (await app.find({ text: `OUT:${commandText}`, within: await app.handleOf('remote-terminal-output') }))
        .length > 0,
    'remote terminal rendered echoed Polish output',
    15_000,
  );

  // Inject a transient 503 poll failure, then emit post-drop output and confirm auto-reconnect.
  host.state.failNextOutputOnce = true;
  await until(() => host.state.outputErrorsInjected >= 1, 'transient 503 injected on output poll', 15_000);
  host.appendOutput(firstTid, 'RECONNECTED-OK-42\r\n');
  await until(
    async () =>
      (await app.find({ text: 'RECONNECTED-OK-42', within: await app.handleOf('remote-terminal-output') }))
        .length > 0,
    'remote terminal recovered after 503 and displayed subsequent output',
    15_000,
  );

  // Stop the remote terminal and verify host receives DELETE.
  await app.click({ objectName: 'remote-terminal-stop-btn' });
  await until(() => host.state.deletes.includes(firstTid), 'host closed terminal on Stop', 15_000);
  await app.waitFor({ objectName: 'remote-terminal-exit-row' }, 15_000);

  // Reconnect from the exit row and verify a fresh host session opens.
  await app.click({ objectName: 'remote-terminal-reconnect-btn' });
  const secondTid = await until(() => host.state.opens[1]?.tid, 'host opened second remote terminal', 15_000);
  await until(
    async () =>
      (await app.find({ text: `[session:${secondTid}]`, within: await app.handleOf('remote-terminal-output') }))
        .length > 0,
    'reconnected session rendered fresh prompt',
    15_000,
  );

  // Leave RemoteThreadCanvas and verify the host terminal is automatically closed via DELETE.
  await app.click({ objectName: 'remote-thread-back-btn' });
  await until(() => host.state.deletes.includes(secondTid), 'host closed terminal on leave', 15_000);
});

test(
  'RemoteThreadCanvas drives a real brulion-cli acp serve OS PTY with Polish UTF-8 and cleans up on leave',
  { skip: skipRealPty },
  async (t) => {
    const proxy = await startRealCliPtyProxy();
    t.after(() => proxy.close());
    const app = await session.app();

    await pairHostInUi(app, proxy.port, 'live-cli-host');
    await until(() => proxy.state.paired, 'app paired with real CLI PTY proxy', 20_000);

    const threadBtn = `agents-remote-thread-${proxy.deviceId}-0`;
    await app.waitFor({ objectName: threadBtn }, 20_000);
    await app.click({ objectName: threadBtn });
    await app.waitFor({ objectName: 'remote-thread-canvas' }, 15_000);

    await app.waitFor({ objectName: 'remote-toggle-terminal-btn' }, 15_000);
    await app.click({ objectName: 'remote-toggle-terminal-btn' });
    await app.waitFor({ objectName: 'remote-terminal-dock' }, 15_000);

    const realTid = await until(
      () => proxy.state.openedTerminals[0],
      'real brulion-cli acp serve opened an OS PTY',
      20_000,
    );

    // Send a shell command via the inline command bar to verify both the real shell PTY and mobile input bar.
    // Wait until the input is enabled (session live) and clear of the bottom-right pairing toast.
    await until(
      async () => {
        const [input] = await app.find({ objectName: 'remote-terminal-input' });
        return input?.enabled && !input.obscured ? input : null;
      },
      'remote terminal input is enabled and clear',
      15_000,
    );
    await app.click({ objectName: 'remote-terminal-input' });
    await app.type("printf 'zażółć-%s\\n' livepty");
    await app.key('Return');

    await until(
      async () =>
        (await app.find({ text: 'zażółć-livepty', within: await app.handleOf('remote-terminal-output') }))
          .length > 0,
      'real brulion-cli OS PTY printed Polish UTF-8 output into RemoteThreadCanvas',
      20_000,
    );

    // Leave the remote thread and verify the real brulion-cli daemon closed and removed the PTY.
    await app.click({ objectName: 'remote-thread-back-btn' });
    await until(
      () => proxy.state.deletedTerminals.includes(realTid),
      'real brulion-cli received DELETE for the PTY on canvas leave',
      15_000,
    );
    const probe = await proxy.probeTerminalOutput(realTid);
    assert.equal(probe.status, 404, `expected 404 after DELETE, got ${probe.status}: ${probe.body}`);
  },
);
