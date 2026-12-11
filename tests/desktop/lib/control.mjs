// A client of the app's remote control (docs/CLI.md "Remote control", "Protocol"): JSON lines
// over the app's socket (Linux, macOS) or — where the app has none, on Windows — over the
// loopback port a build with the `e2e` feature opens for the holder of its token
// (src-tauri/src/e2e_control.rs). The same protocol `brulion-cli app …` speaks.
import net from 'node:net';

/** An error answer of the app: its `code` (`not_found`, `timeout`, …) and `details`. */
export class ControlError extends Error {
  constructor(method, error) {
    super(`${method}: ${error?.code ?? 'failed'}: ${error?.message ?? ''}`);
    this.name = 'ControlError';
    this.method = method;
    this.code = error?.code ?? 'failed';
    this.details = error?.details ?? {};
  }
}

export class Control {
  #socket;
  #buffer = '';
  #nextId = 1;
  #waiting = new Map();
  #closed = false;

  constructor(socket) {
    this.#socket = socket;
    socket.setEncoding('utf8');
    socket.on('data', (chunk) => this.#read(chunk));
    const gone = (why) => {
      this.#closed = true;
      for (const { reject, method } of this.#waiting.values()) {
        reject(new Error(`${method}: the app closed the connection${why ? ` (${why})` : ''}`));
      }
      this.#waiting.clear();
    };
    socket.on('close', () => gone(''));
    socket.on('error', (err) => gone(err.message));
  }

  /**
   * Connects to `endpoint`: `{ path }` (a socket) or `{ port, token }` (the test build's port,
   * which lets nobody in before `hello` shows the token).
   */
  static async connect(endpoint, client = 'desktop-tests') {
    const socket = await new Promise((resolve, reject) => {
      const s = endpoint.path
        ? net.connect({ path: endpoint.path })
        : net.connect({ host: '127.0.0.1', port: endpoint.port });
      s.once('connect', () => resolve(s));
      s.once('error', reject);
    });
    const control = new Control(socket);
    await control.call('hello', endpoint.token ? { token: endpoint.token, client } : { client });
    return control;
  }

  get closed() {
    return this.#closed;
  }

  #read(chunk) {
    this.#buffer += chunk;
    for (;;) {
      const end = this.#buffer.indexOf('\n');
      if (end === -1) {
        return;
      }
      const line = this.#buffer.slice(0, end).trim();
      this.#buffer = this.#buffer.slice(end + 1);
      if (line === '') {
        continue;
      }
      const message = JSON.parse(line);
      const waiting = this.#waiting.get(message.id);
      if (!waiting) {
        continue;
      }
      this.#waiting.delete(message.id);
      clearTimeout(waiting.timer);
      if (message.ok) {
        waiting.resolve(message.result);
      } else {
        waiting.reject(new ControlError(waiting.method, message.error));
      }
    }
  }

  /**
   * One request; its result, or a `ControlError`. `timeoutMs` is how long this client waits (a
   * `waitFor` should allow its own time and a margin).
   */
  call(method, params = {}, timeoutMs = 30_000) {
    if (this.#closed) {
      return Promise.reject(new Error(`${method}: not connected to the app`));
    }
    const id = this.#nextId;
    this.#nextId += 1;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#waiting.delete(id);
        reject(new Error(`${method}: the app did not answer within ${timeoutMs} ms`));
      }, timeoutMs);
      this.#waiting.set(id, { resolve, reject, method, timer });
      this.#socket.write(`${JSON.stringify({ id, method, params })}\n`);
    });
  }

  close() {
    this.#closed = true;
    this.#socket.destroy();
  }
}
