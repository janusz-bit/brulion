// Another computer of the user, for the tests of its AI agents: the real `brulion-cli acp serve` with
// a scripted agent, behind a loopback port of its own that the test can take away (no network), make
// lose the answers to what is sent, or leave without its server.
//
// The agent (`tests/desktop/fixtures/echo-agent.mjs`) answers a message with "Odpowiedź: <message>"
// and writes every message it hears to a file: what arrived, and how often.
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { until } from './app.mjs';

const AGENT = fileURLToPath(new URL('../fixtures/echo-agent.mjs', import.meta.url));

export class PairedComputer {
  /** `agents`: the ids and names it shares, each of them the echo agent. */
  static async start(cli, { agents = [{ id: 'probny', name: 'Próbny' }] } = {}) {
    const computer = new PairedComputer();
    computer.cli = cli;
    computer.folder = fs.mkdtempSync(path.join(os.tmpdir(), 'brl-pc-'));
    computer.heardFile = path.join(computer.folder, 'heard.jsonl');
    computer.stateFile = path.join(computer.folder, 'acp-remote.json');
    computer.agentsFile = path.join(computer.folder, 'agents.json');
    fs.writeFileSync(computer.heardFile, '');
    fs.mkdirSync(path.join(computer.folder, 'vault'));
    computer.share(agents);
    await computer.listen();
    await computer.startServer();
    return computer;
  }

  connections = new Set();
  loseSendAnswers = 0;

  /** `acp serve --agents`' file. */
  share(agents) {
    const quoted = (word) => `"${word}"`;
    const command = [process.execPath, AGENT, this.heardFile].map(quoted).join(' ');
    fs.writeFileSync(
      this.agentsFile,
      JSON.stringify(agents.map((agent) => ({ command, ...agent }))),
    );
  }

  async startServer() {
    const child = spawn(
      this.cli,
      [
        'acp', 'serve',
        '--vault', path.join(this.folder, 'vault'),
        '--state-dir', path.join(this.folder, 'state'),
        '--state-file', this.stateFile,
        '--agents', this.agentsFile,
        '--port', '0',
        '--public-url', `http://127.0.0.1:${this.port}`,
        '--no-tools',
        '--stop-on-eof',
      ],
      { stdio: ['pipe', 'pipe', 'pipe'] },
    );
    this.server = child;
    let log = '';
    child.stderr.setEncoding('utf8').on('data', (text) => {
      log += text;
    });
    let out = '';
    child.stdout.setEncoding('utf8').on('data', (text) => {
      out += text;
    });
    await until(() => {
      if (child.exitCode !== null) throw new Error(`acp serve ended (${child.exitCode}): ${log}`);
      return out.includes('\n');
    }, 'acp serve says its port');
    this.serverPort = Number(JSON.parse(out.slice(0, out.indexOf('\n'))).result.port);
  }

  /** The address the app knows: every connection to it goes on to the server. */
  async listen() {
    const socket = net.createServer((client) => {
      const server = net.connect(this.serverPort, '127.0.0.1');
      this.connections.add(client);
      let isSend = false;
      const end = () => {
        this.connections.delete(client);
        client.destroy();
        server.destroy();
      };
      client.on('data', (bytes) => {
        const head = bytes.toString('latin1').split('\r\n', 1)[0];
        if (/^[A-Z]+ \S+ HTTP\/1/.test(head)) isSend = /^POST \S+\/send /.test(head);
        server.write(bytes);
      });
      server.on('data', (bytes) => {
        if (isSend && this.loseSendAnswers > 0) {
          this.loseSendAnswers -= 1;
          end();
          return;
        }
        client.write(bytes);
      });
      for (const side of [client, server]) side.on('close', end).on('error', end);
    });
    await new Promise((resolve, reject) => {
      socket.once('error', reject);
      socket.listen(this.port ?? 0, '127.0.0.1', resolve);
    });
    this.port = socket.address().port;
    this.socket = socket;
  }

  /** The network is gone: nobody answers at its address. */
  async goAway() {
    const closed = new Promise((resolve) => this.socket.close(resolve));
    for (const client of this.connections) client.destroy();
    await closed;
  }

  /** `acp serve` started again: it knows its devices, and none of their streams. */
  async restart() {
    await this.stopServer();
    await this.startServer();
  }

  async stopServer() {
    if (this.server.exitCode !== null || this.server.signalCode !== null) return;
    const gone = new Promise((resolve) => this.server.once('exit', resolve));
    this.server.kill('SIGKILL');
    await gone;
  }

  acp(...args) {
    const out = execFileSync(this.cli, ['acp', ...args, '--state-file', this.stateFile], {
      encoding: 'utf8',
      stdio: 'pipe',
    });
    return JSON.parse(out).result;
  }

  /** Pairs the app with this computer as a user does, in the window. */
  async pairWith(app, name = 'Laptop Żanety') {
    const { code } = this.acp('pair');
    await app.control.call('navigate', { route: 'agents' });
    await app.waitFor({ objectName: 'agents-view' });
    await app.click({ objectName: 'agents-manage-devices-btn' });
    await app.waitFor({ objectName: 'acp-offer-input' });
    await app.click({ objectName: 'acp-offer-input' });
    const address = encodeURIComponent(`http://127.0.0.1:${this.port}`);
    await app.type(`brulion://pair?url=${address}&code=${code}&name=${encodeURIComponent(name)}`);
    await until(async () => {
      const [button] = await app.find({ objectName: 'acp-pair-device-btn' });
      return button?.enabled && !button.obscured;
    }, 'the Pair button is ready');
    await app.click({ objectName: 'acp-pair-device-btn' });
    await until(() => this.acp('clients').devices.length === 1, 'the app is paired', 20_000);
  }

  /** What the agents heard, in order: `{method, params}`. */
  heard() {
    return fs
      .readFileSync(this.heardFile, 'utf8')
      .split('\n')
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  }

  /** The messages of the user among it. (What goes before the text is the thread so far.) */
  prompts() {
    return this.heard()
      .filter((message) => message.method === 'session/prompt')
      .map((message) => message.params.prompt.at(-1).text);
  }

  async stop() {
    await this.goAway().catch(() => {});
    await this.stopServer();
    // (Windows: the folder is busy until the agents, told by the end of their input, have ended.)
    fs.rmSync(this.folder, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
  }
}
