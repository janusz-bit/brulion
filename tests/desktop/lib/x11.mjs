// Zero-dependency X11 client for desktop first-frame E2E tests on Linux/Xvfb.
// Connects to the Xvfb Unix socket, watches for top-level MapNotify events, and reads
// the mapped window's pixels directly via X11 GetImage (ZPixmap) so tests can inspect
// the very first frame shown on screen before remote-control IPC is even ready.
import net from 'node:net';
import zlib from 'node:zlib';

const OPCODE_CHANGE_WINDOW_ATTRIBUTES = 2;
const OPCODE_GET_WINDOW_ATTRIBUTES = 3;
const OPCODE_GET_GEOMETRY = 14;
const OPCODE_QUERY_TREE = 15;
const OPCODE_INTERN_ATOM = 16;
const OPCODE_SEND_EVENT = 25;
const OPCODE_QUERY_POINTER = 38;
const OPCODE_WARP_POINTER = 41;
const OPCODE_SET_INPUT_FOCUS = 42;
const OPCODE_GET_IMAGE = 73;
const OPCODE_QUERY_EXTENSION = 98;
const XTEST_FAKE_INPUT = 2;
const REVERT_TO_POINTER_ROOT = 1;

const EVENT_KEY_PRESS = 2;
const EVENT_KEY_RELEASE = 3;
const EVENT_BUTTON_PRESS = 4;
const EVENT_BUTTON_RELEASE = 5;
const BUTTON_LEFT = 1;
const BUTTON_WHEEL_DOWN = 5;

const EVENT_MAP_NOTIFY = 19;
const EVENT_CLIENT_MESSAGE = 33;
const CW_EVENT_MASK = 0x00000800;
const SUBSTRUCTURE_NOTIFY_MASK = 0x00080000;
const Z_PIXMAP = 2;

function pad4(n) {
  return (n + 3) & ~3;
}

function parseDisplayNumber(display = process.env.DISPLAY ?? '') {
  const match = /^:(\d+)(?:\.\d+)?$/.exec(display.trim());
  if (!match) {
    throw new Error(`Unsupported X11 DISPLAY value: ${JSON.stringify(display)}`);
  }
  return Number.parseInt(match[1], 10);
}

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i += 1) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcInput = Buffer.concat([typeBuf, data]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

/** Encodes an RGBA8 pixel buffer into a PNG file buffer. */
export function encodePng(width, height, rgba) {
  const stride = width * 4;
  const raw = Buffer.alloc(height * (stride + 1));
  for (let y = 0; y < height; y += 1) {
    raw[y * (stride + 1)] = 0; // filter: None
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(raw, { level: 6 })),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

/** The codes of the keys the tests press, as every PC keyboard of the X server has them. */
const KEY_CODES = {
  ...Object.fromEntries([...'1234567890'].map((key, i) => [key, 10 + i])),
  ...Object.fromEntries([...'qwertyuiop'].map((key, i) => [key, 24 + i])),
  ...Object.fromEntries([...'asdfghjkl'].map((key, i) => [key, 38 + i])),
  ...Object.fromEntries([...'zxcvbnm'].map((key, i) => [key, 52 + i])),
  Tab: 23,
  Enter: 36,
  Control: 37,
  Shift: 50,
  '-': 20,
  '.': 60,
  '/': 61,
};

/** The chord that types `character` on the US keyboard of Xvfb. */
function chordOf(character) {
  if (/[A-Z]/.test(character)) {
    return `Shift+${character.toLowerCase()}`;
  }
  return character === '_' ? 'Shift+-' : character;
}

/** Formats an RGB tuple as `#rrggbb`. */
export function rgbToHex(r, g, b) {
  return `#${((r << 16) | (g << 8) | b).toString(16).padStart(6, '0')}`;
}

/**
 * Samples an interior grid of an RGBA8 frame and summarizes its colour distribution.
 * Used to detect unpainted white/black/wrong-theme frames on desktop startup.
 */
export function analyzeRgbaFrame(width, height, rgba) {
  const insetX = Math.min(24, Math.floor(width / 10));
  const insetY = Math.min(24, Math.floor(height / 10));
  const x0 = insetX;
  const y0 = insetY;
  const x1 = Math.max(x0 + 1, width - insetX);
  const y1 = Math.max(y0 + 1, height - insetY);
  const stepX = Math.max(1, Math.floor((x1 - x0) / 40));
  const stepY = Math.max(1, Math.floor((y1 - y0) / 30));

  const counts = new Map();
  let sampleCount = 0;
  let lumaSum = 0;
  let whiteCount = 0;
  let darkCount = 0;
  let lightCount = 0;
  const samples = [];

  for (let y = y0; y < y1; y += stepY) {
    for (let x = x0; x < x1; x += stepX) {
      const idx = (y * width + x) * 4;
      const r = rgba[idx];
      const g = rgba[idx + 1];
      const b = rgba[idx + 2];
      const luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
      const key = (r << 16) | (g << 8) | b;
      counts.set(key, (counts.get(key) ?? 0) + 1);
      samples.push([r, g, b]);
      sampleCount += 1;
      lumaSum += luma;
      if (r >= 248 && g >= 248 && b >= 248) {
        whiteCount += 1;
      }
      if (luma <= 48) {
        darkCount += 1;
      }
      if (luma >= 205) {
        lightCount += 1;
      }
    }
  }

  let dominantKey = 0;
  let dominantRawCount = 0;
  for (const [key, count] of counts.entries()) {
    if (count > dominantRawCount) {
      dominantRawCount = count;
      dominantKey = key;
    }
  }
  const dr = (dominantKey >> 16) & 0xff;
  const dg = (dominantKey >> 8) & 0xff;
  const db = dominantKey & 0xff;

  let dominantNearCount = 0;
  for (const [r, g, b] of samples) {
    if (Math.abs(r - dr) + Math.abs(g - dg) + Math.abs(b - db) <= 9) {
      dominantNearCount += 1;
    }
  }

  return {
    width,
    height,
    sampleCount,
    uniqueColors: counts.size,
    meanLuma: sampleCount > 0 ? lumaSum / sampleCount : 0,
    dominantRgb: [dr, dg, db],
    dominantHex: rgbToHex(dr, dg, db),
    dominantFraction: sampleCount > 0 ? dominantNearCount / sampleCount : 0,
    whiteFraction: sampleCount > 0 ? whiteCount / sampleCount : 0,
    darkFraction: sampleCount > 0 ? darkCount / sampleCount : 0,
    lightFraction: sampleCount > 0 ? lightCount / sampleCount : 0,
    matchesPaletteFraction(paletteRgbs, maxChannelDelta = 8) {
      if (sampleCount === 0) return 0;
      let matched = 0;
      for (const [r, g, b] of samples) {
        if (
          paletteRgbs.some(
            ([pr, pg, pb]) =>
              Math.abs(r - pr) <= maxChannelDelta &&
              Math.abs(g - pg) <= maxChannelDelta &&
              Math.abs(b - pb) <= maxChannelDelta,
          )
        ) {
          matched += 1;
        }
      }
      return matched / sampleCount;
    },
  };
}

export class X11Client {
  constructor(socket, info) {
    this.socket = socket;
    this.root = info.root;
    this.width = info.width;
    this.height = info.height;
    this.depth = info.depth;
    this.seq = 0;
    this.chunks = [];
    this.bufferedBytes = 0;
    this.pendingReplies = new Map();
    this.mapListeners = [];
    this.closed = false;

    this.socket.on('data', (chunk) => {
      if (chunk.length > 0) {
        this.chunks.push(chunk);
        this.bufferedBytes += chunk.length;
        this.#drain();
      }
    });
    this.socket.on('close', () => {
      this.closed = true;
      for (const { reject } of this.pendingReplies.values()) {
        reject(new Error('X11 connection closed'));
      }
      this.pendingReplies.clear();
    });
    this.socket.on('error', (err) => {
      for (const { reject } of this.pendingReplies.values()) {
        reject(err);
      }
      this.pendingReplies.clear();
    });
  }

  static connect(display = process.env.DISPLAY) {
    const num = parseDisplayNumber(display);
    const socketPath = `/tmp/.X11-unix/X${num}`;
    return new Promise((resolve, reject) => {
      const socket = net.createConnection(socketPath);
      const initChunks = [];
      let initLen = 0;
      let expectedInitLen = 0;

      const onError = (err) => {
        socket.destroy();
        reject(err);
      };
      socket.once('error', onError);

      socket.once('connect', () => {
        const setup = Buffer.alloc(12);
        setup[0] = 0x6c; // LSBFirst ('l')
        setup.writeUInt16LE(11, 2); // major 11
        setup.writeUInt16LE(0, 4); // minor 0
        socket.write(setup);
      });

      const onData = (chunk) => {
        if (chunk.length === 0) {
          return;
        }
        initChunks.push(chunk);
        initLen += chunk.length;
        if (initLen < 8) {
          return;
        }
        if (expectedInitLen === 0) {
          const header =
            initChunks.length === 1 ? initChunks[0] : Buffer.concat(initChunks, initLen);
          const extraWords = header.readUInt16LE(6);
          expectedInitLen = 8 + extraWords * 4;
          if (initChunks.length > 1) {
            initChunks.length = 0;
            initChunks.push(header);
          }
        }
        if (initLen < expectedInitLen) {
          return;
        }
        const initBuf =
          initChunks.length === 1 ? initChunks[0] : Buffer.concat(initChunks, initLen);
        const totalLen = expectedInitLen;
        socket.removeListener('data', onData);
        socket.removeListener('error', onError);
        if (initBuf[0] !== 1) {
          const status = initBuf[0];
          const reasonLen = initBuf[1];
          const reason = initBuf.subarray(8, 8 + reasonLen).toString('utf8');
          socket.destroy();
          reject(new Error(`X11 connection refused (status=${status}): ${reason}`));
          return;
        }
        const vendorLen = initBuf.readUInt16LE(24);
        const numFormats = initBuf[29];
        const screenOffset = 40 + pad4(vendorLen) + numFormats * 8;
        const root = initBuf.readUInt32LE(screenOffset);
        const width = initBuf.readUInt16LE(screenOffset + 20);
        const height = initBuf.readUInt16LE(screenOffset + 22);
        const depth = initBuf[screenOffset + 38];

        const client = new X11Client(socket, { root, width, height, depth });
        if (initBuf.length > totalLen) {
          const rest = initBuf.subarray(totalLen);
          client.chunks.push(rest);
          client.bufferedBytes = rest.length;
          client.#drain();
        }
        resolve(client);
      };
      socket.on('data', onData);
    });
  }

  #peekHeader() {
    if (this.chunks.length === 1) {
      return this.chunks[0];
    }
    const header = Buffer.allocUnsafe(32);
    let copied = 0;
    for (const chunk of this.chunks) {
      const take = Math.min(chunk.length, 32 - copied);
      chunk.copy(header, copied, 0, take);
      copied += take;
      if (copied === 32) break;
    }
    return header;
  }

  #consume(length) {
    this.bufferedBytes -= length;
    if (this.chunks.length === 1) {
      const only = this.chunks[0];
      if (only.length === length) {
        this.chunks.length = 0;
        return only;
      }
      const packet = only.subarray(0, length);
      this.chunks[0] = only.subarray(length);
      return packet;
    }
    const taken = [];
    let remaining = length;
    while (remaining > 0) {
      const head = this.chunks[0];
      if (head.length <= remaining) {
        taken.push(head);
        this.chunks.shift();
        remaining -= head.length;
      } else {
        taken.push(head.subarray(0, remaining));
        this.chunks[0] = head.subarray(remaining);
        remaining = 0;
      }
    }
    return taken.length === 1 ? taken[0] : Buffer.concat(taken, length);
  }

  #drain() {
    while (this.bufferedBytes >= 32) {
      const head = this.#peekHeader();
      const code = head[0] & 0x7f;
      if (code === 1) {
        // Reply
        const extraWords = head.readUInt32LE(4);
        const totalLen = 32 + extraWords * 4;
        if (this.bufferedBytes < totalLen) {
          return;
        }
        const packet = this.#consume(totalLen);
        const seq = packet.readUInt16LE(2);
        const pending = this.pendingReplies.get(seq);
        if (pending) {
          this.pendingReplies.delete(seq);
          pending.resolve(packet);
        }
      } else if (code === 0) {
        // Error (always 32 bytes)
        const packet = this.#consume(32);
        const errCode = packet[1];
        const seq = packet.readUInt16LE(2);
        const majorOp = packet[10];
        const pending = this.pendingReplies.get(seq);
        if (pending) {
          this.pendingReplies.delete(seq);
          pending.reject(new Error(`X11 error code=${errCode} opcode=${majorOp} seq=${seq}`));
        }
      } else {
        // Event (always 32 bytes)
        const packet = this.#consume(32);
        if (code === EVENT_MAP_NOTIFY) {
          const windowId = packet.readUInt32LE(8);
          const overrideRedirect = packet[12] !== 0;
          const event = { windowId, overrideRedirect, timestampMs: Date.now() };
          for (const listener of this.mapListeners) {
            listener(event);
          }
        }
      }
    }
  }

  #send(req, expectReply = false) {
    this.seq = (this.seq + 1) & 0xffff;
    const seq = this.seq;
    this.socket.write(req);
    if (!expectReply) {
      return Promise.resolve(null);
    }
    return new Promise((resolve, reject) => {
      this.pendingReplies.set(seq, { resolve, reject });
    });
  }

  /** Subscribes to SubstructureNotify on the root window to receive MapNotify events. */
  watchSubstructure() {
    const req = Buffer.alloc(16);
    req[0] = OPCODE_CHANGE_WINDOW_ATTRIBUTES;
    req.writeUInt16LE(4, 2);
    req.writeUInt32LE(this.root, 4);
    req.writeUInt32LE(CW_EVENT_MASK, 8);
    req.writeUInt32LE(SUBSTRUCTURE_NOTIFY_MASK, 12);
    return this.#send(req, false);
  }

  async getGeometry(drawable) {
    const req = Buffer.alloc(8);
    req[0] = OPCODE_GET_GEOMETRY;
    req.writeUInt16LE(2, 2);
    req.writeUInt32LE(drawable, 4);
    const reply = await this.#send(req, true);
    return {
      depth: reply[1],
      root: reply.readUInt32LE(8),
      x: reply.readInt16LE(12),
      y: reply.readInt16LE(14),
      width: reply.readUInt16LE(16),
      height: reply.readUInt16LE(18),
    };
  }

  /** Whether the window is still on the screen: not hidden, and not destroyed. */
  async isShown(windowId) {
    const req = Buffer.alloc(8);
    req[0] = OPCODE_GET_WINDOW_ATTRIBUTES;
    req.writeUInt16LE(2, 2);
    req.writeUInt32LE(windowId, 4);
    try {
      const viewable = 2;
      return (await this.#send(req, true))[26] === viewable;
    } catch (err) {
      // BadWindow: it is gone.
      if (/^X11 error code=3 /.test(err.message)) {
        return false;
      }
      throw err;
    }
  }

  async #atom(text) {
    const name = Buffer.from(text, 'ascii');
    const req = Buffer.alloc(8 + pad4(name.length));
    req[0] = OPCODE_INTERN_ATOM;
    req.writeUInt16LE(req.length / 4, 2);
    req.writeUInt16LE(name.length, 4);
    name.copy(req, 8);
    return (await this.#send(req, true)).readUInt32LE(8);
  }

  /**
   * Gives the window the keyboard, as a window manager does on a click: a window that the app itself
   * brought to the front has it, wherever the pointer is.
   */
  async focusWindow(windowId) {
    const req = Buffer.alloc(12);
    req[0] = OPCODE_SET_INPUT_FOCUS;
    req[1] = REVERT_TO_POINTER_ROOT;
    req.writeUInt16LE(3, 2);
    req.writeUInt32LE(windowId, 4);
    await this.#send(req, false);
    await this.queryPointer();
  }

  /** Asks the window to close, as the close button a window manager draws does. */
  async askToClose(windowId) {
    const req = Buffer.alloc(44);
    req[0] = OPCODE_SEND_EVENT;
    req.writeUInt16LE(11, 2);
    req.writeUInt32LE(windowId, 4);
    const event = req.subarray(12);
    event[0] = EVENT_CLIENT_MESSAGE;
    event[1] = 32;
    event.writeUInt32LE(windowId, 4);
    event.writeUInt32LE(await this.#atom('WM_PROTOCOLS'), 8);
    event.writeUInt32LE(await this.#atom('WM_DELETE_WINDOW'), 12);
    await this.#send(req, false);
    await this.queryPointer();
  }

  /**
   * Where a window of this size stands on the display. Xvfb has no window manager to put a frame
   * around the app's window: it is one of the root's own children.
   */
  async positionOfWindow(width, height) {
    const req = Buffer.alloc(8);
    req[0] = OPCODE_QUERY_TREE;
    req.writeUInt16LE(2, 2);
    req.writeUInt32LE(this.root, 4);
    const reply = await this.#send(req, true);
    const found = [];
    for (let i = 0; i < reply.readUInt16LE(16); i += 1) {
      const at = await this.getGeometry(reply.readUInt32LE(32 + i * 4));
      if (at.width === width && at.height === height) {
        found.push({ x: at.x, y: at.y });
      }
    }
    if (found.length !== 1) {
      throw new Error(`${found.length} windows of ${width}x${height} on the display, not one`);
    }
    return found[0];
  }

  /** Queries the current root pointer position `(x, y)`. */
  async queryPointer() {
    const req = Buffer.alloc(8);
    req[0] = OPCODE_QUERY_POINTER;
    req.writeUInt16LE(2, 2);
    req.writeUInt32LE(this.root, 4);
    const reply = await this.#send(req, true);
    return {
      sameScreen: reply[1] !== 0,
      rootX: reply.readInt16LE(20),
      rootY: reply.readInt16LE(22),
    };
  }

  /** Warps the X11 pointer to `(x, y)` on the root window and synchronizes with the server. */
  async warpPointer(x, y) {
    const req = Buffer.alloc(24);
    req[0] = OPCODE_WARP_POINTER;
    req.writeUInt16LE(6, 2);
    req.writeUInt32LE(0, 4);
    req.writeUInt32LE(this.root, 8);
    req.writeInt16LE(0, 12);
    req.writeInt16LE(0, 14);
    req.writeUInt16LE(0, 16);
    req.writeUInt16LE(0, 18);
    req.writeInt16LE(x, 20);
    req.writeInt16LE(y, 22);
    await this.#send(req, false);
    await this.queryPointer();
  }

  /** Plays input as the devices of a person would give it: `[event, detail]` pairs. */
  async #fakeInput(events) {
    const name = Buffer.from('XTEST', 'ascii');
    const query = Buffer.alloc(8 + pad4(name.length));
    query[0] = OPCODE_QUERY_EXTENSION;
    query.writeUInt16LE(query.length / 4, 2);
    query.writeUInt16LE(name.length, 4);
    name.copy(query, 8);
    const reply = await this.#send(query, true);
    if (reply[8] !== 1) {
      throw new Error('The display has no XTEST extension');
    }
    for (const [event, detail] of events) {
      const req = Buffer.alloc(36);
      req[0] = reply[9];
      req[1] = XTEST_FAKE_INPUT;
      req.writeUInt16LE(9, 2);
      req[4] = event;
      req[5] = detail;
      await this.#send(req, false);
    }
    await this.queryPointer();
  }

  /**
   * Turns the mouse wheel down `clicks` notches where the pointer is, as a person's mouse would (the
   * remote control's scrolling moves the content without it, and shows no overlay scrollbar).
   */
  wheelDown(clicks) {
    const notch = [
      [EVENT_BUTTON_PRESS, BUTTON_WHEEL_DOWN],
      [EVENT_BUTTON_RELEASE, BUTTON_WHEEL_DOWN],
    ];
    return this.#fakeInput(Array.from({ length: clicks }, () => notch).flat());
  }

  /** Clicks where the pointer is. */
  click() {
    return this.#fakeInput([
      [EVENT_BUTTON_PRESS, BUTTON_LEFT],
      [EVENT_BUTTON_RELEASE, BUTTON_LEFT],
    ]);
  }

  /** Drags from one place of the display to another as a hand does, in `steps` moves. */
  async drag(from, to, steps = 12) {
    await this.warpPointer(from.x, from.y);
    await this.#fakeInput([[EVENT_BUTTON_PRESS, BUTTON_LEFT]]);
    for (let step = 1; step <= steps; step += 1) {
      const part = (a, b) => Math.round(a + ((b - a) * step) / steps);
      await this.warpPointer(part(from.x, to.x), part(from.y, to.y));
      await new Promise((resolve) => setTimeout(resolve, 16));
    }
    await this.#fakeInput([[EVENT_BUTTON_RELEASE, BUTTON_LEFT]]);
  }

  /**
   * Presses `keys` (`KEY_CODES`) one after another, or a chord like `Control+Enter`, in the window
   * under the pointer: the display has no window manager to give the keyboard to another. (The
   * remote control types in the main window alone, and not while the app is locked.)
   */
  pressKeys(...keys) {
    return this.#fakeInput(
      keys.flatMap((key) => {
        const codes = key.split('+').map((part) => KEY_CODES[part]);
        if (codes.includes(undefined)) {
          throw new Error(`no code for the key ${key}`);
        }
        return [
          ...codes.map((code) => [EVENT_KEY_PRESS, code]),
          ...codes.toReversed().map((code) => [EVENT_KEY_RELEASE, code]),
        ];
      }),
    );
  }

  /** Types `text` (letters without accents, digits, `/ . - _`) as `pressKeys` does: a path. */
  typeText(text) {
    return this.pressKeys(...[...text].map(chordOf));
  }

  /** Captures a rectangle from the root framebuffer (what is actually visible on screen). */
  async captureRootRect(x, y, width, height) {
    const rx = Math.max(0, x);
    const ry = Math.max(0, y);
    const rw = Math.min(width - Math.max(0, -x), this.width - rx);
    const rh = Math.min(height - Math.max(0, -y), this.height - ry);
    if (rw <= 0 || rh <= 0) {
      throw new Error(`Empty capture rect (${x},${y},${width}x${height}) on ${this.width}x${this.height}`);
    }
    const req = Buffer.alloc(20);
    req[0] = OPCODE_GET_IMAGE;
    req[1] = Z_PIXMAP;
    req.writeUInt16LE(5, 2);
    req.writeUInt32LE(this.root, 4);
    req.writeInt16LE(rx, 8);
    req.writeInt16LE(ry, 10);
    req.writeUInt16LE(rw, 12);
    req.writeUInt16LE(rh, 14);
    req.writeUInt32LE(0xffffffff, 16);
    const reply = await this.#send(req, true);
    const pixelBytes = reply.subarray(32, 32 + rw * rh * 4);
    const rgba = Buffer.allocUnsafe(rw * rh * 4);
    // Xvfb 24-bit ZPixmap LSBFirst layout is B, G, R, X.
    for (let i = 0; i < rw * rh * 4; i += 4) {
      rgba[i] = pixelBytes[i + 2];
      rgba[i + 1] = pixelBytes[i + 1];
      rgba[i + 2] = pixelBytes[i];
      rgba[i + 3] = 255;
    }
    return { width: rw, height: rh, rgba };
  }

  /**
   * Waits for the first non-override-redirect top-level window meeting minimum dimensions
   * to map on X11, and immediately captures its on-screen pixels.
   */
  waitForMappedWindow({ minWidth = 360, minHeight = 480, timeoutMs = 30_000 } = {}) {
    return new Promise((resolve, reject) => {
      let settled = false;
      const timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        this.mapListeners = this.mapListeners.filter((fn) => fn !== onMap);
        reject(new Error(`Timed out waiting for top-level window to map (${timeoutMs} ms)`));
      }, timeoutMs);
      timer.unref();

      const onMap = (event) => {
        if (settled || event.overrideRedirect) {
          return;
        }
        void this.getGeometry(event.windowId)
          .then((geom) => {
            if (settled) return;
            if (geom.width < minWidth || geom.height < minHeight) {
              return;
            }
            settled = true;
            clearTimeout(timer);
            this.mapListeners = this.mapListeners.filter((fn) => fn !== onMap);
            resolve({ ...event, ...geom });
          })
          .catch(() => {
            // Transient helper window may have already been destroyed.
          });
      };

      this.mapListeners.push(onMap);
    });
  }

  close() {
    if (!this.closed) {
      this.closed = true;
      this.socket.destroy();
    }
  }
}
