// Reads a PNG far enough to tell its size and whether it shows anything: the header, and the
// pixels of 8-bit RGB or RGBA pictures (what the app's screenshots are).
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

/**
 * `{ width, height, colors }` of a PNG file's bytes: `colors` is how many different colours a
 * grid of sample points holds (1 for a blank picture).
 */
export function readPng(bytes) {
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
  const seen = new Set();
  for (let y = 0; y < height; y += Math.max(1, Math.floor(height / 60))) {
    for (let x = 0; x < width; x += Math.max(1, Math.floor(width / 80))) {
      const at = x * channels;
      seen.add((rows[y][at] << 16) | (rows[y][at + 1] << 8) | rows[y][at + 2]);
    }
  }
  return { width, height, colors: seen.size };
}
