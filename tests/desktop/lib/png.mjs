// Reads and writes PNGs: the header and the pixels of 8-bit RGB or RGBA pictures (what the app's
// screenshots are), and encodes such pictures again (the comparison of two sets of screenshots,
// scripts/app-control.sh diff). No dependencies beyond Node's zlib.
import zlib from 'node:zlib';

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

function paeth(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) {
    return a;
  }
  return pb <= pc ? b : c;
}

/** The CRC-32 of the PNG chunks (a 256-entry table: independent of the Node release's zlib). */
const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc = CRC_TABLE[(crc ^ byte) & 0xff] ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** The rows of a PNG with the filters undone, plus its size: shared by `readPng` and `decodePng`. */
function unfilteredRows(bytes) {
  if (!bytes.subarray(0, 8).equals(SIGNATURE)) {
    throw new Error('not a PNG file');
  }
  let width = 0;
  let height = 0;
  let channels = 0;
  const data = [];
  for (let at = 8; at + 8 <= bytes.length; ) {
    const length = bytes.readUInt32BE(at);
    const type = bytes.toString('latin1', at + 4, at + 8);
    const body = bytes.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') {
      width = body.readUInt32BE(0);
      height = body.readUInt32BE(4);
      const depth = body[8];
      const colorType = body[9];
      if (depth !== 8 || (colorType !== 2 && colorType !== 6) || body[12] !== 0) {
        throw new Error(`a PNG of a kind this reader does not read (depth ${depth}, type ${colorType})`);
      }
      channels = colorType === 6 ? 4 : 3;
    } else if (type === 'IDAT') {
      data.push(body);
    } else if (type === 'IEND') {
      break;
    }
    at += 12 + length;
  }
  const raw = zlib.inflateSync(Buffer.concat(data));
  const stride = width * channels;
  const rows = [];
  let previous = Buffer.alloc(stride);
  for (let y = 0; y < height; y += 1) {
    const start = y * (stride + 1);
    const filter = raw[start];
    const row = Buffer.from(raw.subarray(start + 1, start + 1 + stride));
    for (let x = 0; x < stride; x += 1) {
      const left = x >= channels ? row[x - channels] : 0;
      const up = previous[x];
      const upLeft = x >= channels ? previous[x - channels] : 0;
      let add = 0;
      if (filter === 1) {
        add = left;
      } else if (filter === 2) {
        add = up;
      } else if (filter === 3) {
        add = (left + up) >> 1;
      } else if (filter === 4) {
        add = paeth(left, up, upLeft);
      }
      row[x] = (row[x] + add) & 0xff;
    }
    rows.push(row);
    previous = row;
  }
  return { width, height, channels, rows };
}

/**
 * `{ width, height, colors }` of a PNG file's bytes: `colors` is how many different colours a
 * grid of sample points holds (1 for a blank picture).
 */
export function readPng(bytes) {
  const { width, height, channels, rows } = unfilteredRows(bytes);
  const seen = new Set();
  for (let y = 0; y < height; y += Math.max(1, Math.floor(height / 60))) {
    for (let x = 0; x < width; x += Math.max(1, Math.floor(width / 80))) {
      const at = x * channels;
      seen.add((rows[y][at] << 16) | (rows[y][at + 1] << 8) | rows[y][at + 2]);
    }
  }
  return { width, height, colors: seen.size };
}

/**
 * Every pixel of an 8-bit RGB or RGBA PNG: `{ width, height, channels, data }`, `data` a Buffer
 * of `width * height * channels` bytes, row after row. Interlaced, palette and 16-bit PNGs throw,
 * as in `readPng`.
 */
export function decodePng(bytes) {
  const { width, height, channels, rows } = unfilteredRows(bytes);
  return { width, height, channels, data: rows.length > 0 ? Buffer.concat(rows) : Buffer.alloc(0) };
}

function chunk(type, body) {
  const out = Buffer.alloc(12 + body.length);
  out.writeUInt32BE(body.length, 0);
  out.write(type, 4, 'latin1');
  body.copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, 8 + body.length)), 8 + body.length);
  return out;
}

/** The bytes of an 8-bit RGB (3 channels) or RGBA (4) PNG with `decodePng`'s fields. */
export function encodePng({ width, height, channels, data }) {
  if (channels !== 3 && channels !== 4) {
    throw new Error(`a PNG of ${channels} channels cannot be written (3 or 4)`);
  }
  if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1) {
    throw new Error(`a PNG of ${width}x${height} cannot be written`);
  }
  const stride = width * channels;
  if (data.length !== stride * height) {
    throw new Error(`${data.length} bytes of pixels for a ${width}x${height} PNG of ${channels} channels`);
  }
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y += 1) {
    // Filter 0 (none): the pictures are small tooling output, the size is not what matters.
    raw[y * (stride + 1)] = 0;
    Buffer.from(data.buffer, data.byteOffset + y * stride, stride).copy(raw, y * (stride + 1) + 1);
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = channels === 4 ? 6 : 2;
  return Buffer.concat([
    SIGNATURE,
    chunk('IHDR', header),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}
