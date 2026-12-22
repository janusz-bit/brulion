// Zero-dependency X11 client for desktop first-frame E2E tests on Linux/Xvfb.
// Connects to the Xvfb Unix socket, watches for top-level MapNotify events, and reads
// the mapped window's pixels directly via X11 GetImage (ZPixmap) so tests can inspect
// the very first frame shown on screen before remote-control IPC is even ready.
import net from 'node:net';
import zlib from 'node:zlib';

const OPCODE_CHANGE_WINDOW_ATTRIBUTES = 2;
const OPCODE_GET_GEOMETRY = 14;
const OPCODE_QUERY_TREE = 15;
const OPCODE_SET_INPUT_FOCUS = 42;
const OPCODE_QUERY_POINTER = 38;
const OPCODE_WARP_POINTER = 41;
const OPCODE_GET_IMAGE = 73;
const OPCODE_QUERY_EXTENSION = 98;
const OPCODE_GET_KEYBOARD_MAPPING = 101;

const EVENT_MAP_NOTIFY = 19;
const CW_EVENT_MASK = 0x00000800;
const SUBSTRUCTURE_NOTIFY_MASK = 0x00080000;
const Z_PIXMAP = 2;
const XTEST_FAKE_INPUT = 2;
const EVENT_KEY_PRESS = 2;
const EVENT_KEY_RELEASE = 3;
/** Names of the keys that are no character (X11 keysyms; a character's keysym is its code). */
const KEYSYMS = { Ctrl: 0xffe3, Shift: 0xffe1, Return: 0xff0d, Escape: 0xff1b, F9: 0xffc6 };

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

  /**
   * Gives the keyboard to the app's window. There is no window manager on Xvfb to do it: keys
   * would go to the window under the pointer.
   */
  async focusLargestWindow() {
    const tree = Buffer.alloc(8);
    tree[0] = OPCODE_QUERY_TREE;
    tree.writeUInt16LE(2, 2);
    tree.writeUInt32LE(this.root, 4);
    const reply = await this.#send(tree, true);
    let largest = { area: 0, id: 0 };
    for (let i = 0; i < reply.readUInt16LE(16); i += 1) {
      const id = reply.readUInt32LE(32 + i * 4);
      const { width, height } = await this.getGeometry(id);
      if (width * height > largest.area) largest = { area: width * height, id };
    }
    const focus = Buffer.alloc(12);
    focus[0] = OPCODE_SET_INPUT_FOCUS;
    focus[1] = 2; // back to the parent when the window goes
    focus.writeUInt16LE(3, 2);
    focus.writeUInt32LE(largest.id, 4);
    await this.#send(focus);
    await this.queryPointer();
  }

  /** The keycodes of the keyboard's plain characters and of `KEYSYMS`, and XTEST's opcode. */
  async #keyboard() {
    if (this.keyboard) return this.keyboard;
    const query = Buffer.alloc(16);
    query[0] = OPCODE_QUERY_EXTENSION;
    query.writeUInt16LE(4, 2);
    query.writeUInt16LE(5, 4);
    query.write('XTEST', 8, 'ascii');
    const extension = await this.#send(query, true);
    if (extension[8] !== 1) throw new Error('the display has no XTEST extension');
    const first = 8;
    const count = 248;
    const mapping = Buffer.alloc(8);
    mapping[0] = OPCODE_GET_KEYBOARD_MAPPING;
    mapping.writeUInt16LE(2, 2);
    mapping[4] = first;
    mapping[5] = count;
    const reply = await this.#send(mapping, true);
    const perKey = reply[1];
    const codes = new Map();
    for (let i = count - 1; i >= 0; i -= 1) {
      codes.set(reply.readUInt32LE(32 + i * perKey * 4), first + i);
    }
    this.keyboard = { opcode: extension[9], codes };
    return this.keyboard;
  }

  /**
   * Presses real keys, as a keyboard does (XTEST): `['Ctrl+j', '7', 'Return']`. They go to
   * whatever has the keyboard, with nothing of the app's asked — also while it is locked.
   */
  async pressKeys(keys) {
    const { opcode, codes } = await this.#keyboard();
    const press = (name, type) => {
      const code = codes.get(KEYSYMS[name] ?? name.codePointAt(0));
      if (!code) throw new Error(`no key for ${JSON.stringify(name)}`);
      const req = Buffer.alloc(36);
      req[0] = opcode;
      req[1] = XTEST_FAKE_INPUT;
      req.writeUInt16LE(9, 2);
      req[4] = type;
      req[5] = code;
      return this.#send(req);
    };
    for (const chord of keys) {
      const parts = chord.split('+');
      for (const part of parts) await press(part, EVENT_KEY_PRESS);
      for (const part of parts.reverse()) await press(part, EVENT_KEY_RELEASE);
    }
    await this.queryPointer();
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
