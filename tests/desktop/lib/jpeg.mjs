// SPDX-License-Identifier: MIT
//
// The JPEGs inside a scan's PDF, and what a gray one shows: enough of a baseline decoder to read the
// mean of each block of 8x8 pixels (its DC coefficient). No dependency, as the rest of these tests.

const EOI = Buffer.from([0xff, 0xd9]);

/** Every JPEG in `pdf`, in order: a PDF keeps its pages' pictures as they are. */
export function jpegsInPdf(pdf) {
  const jpegs = [];
  const text = pdf.toString('latin1');
  for (const found of text.matchAll(/\/Filter \/DCTDecode[^>]*>>\s*stream\r?\n/g)) {
    const start = found.index + found[0].length;
    const end = text.indexOf('endstream', start);
    const jpeg = pdf.subarray(start, end);
    jpegs.push(jpeg.subarray(0, jpeg.lastIndexOf(EOI) + 2));
  }
  return jpegs;
}

function segmentsOf(jpeg) {
  const segments = [];
  let at = 2;
  while (at + 4 <= jpeg.length) {
    if (jpeg[at] !== 0xff) throw new Error(`no marker at ${at}`);
    const length = jpeg.readUInt16BE(at + 2);
    segments.push({ marker: jpeg[at + 1], body: jpeg.subarray(at + 4, at + 2 + length) });
    at += 2 + length;
    if (segments.at(-1).marker === 0xda) return { segments, scan: jpeg.subarray(at) };
  }
  throw new Error('the JPEG has no picture');
}

/** The picture's size and the number of its colour components (1 is gray only). */
export function jpegFrame(jpeg) {
  const { body } = segmentsOf(jpeg).segments.find(({ marker }) => marker >= 0xc0 && marker <= 0xc2);
  return { height: body.readUInt16BE(1), width: body.readUInt16BE(3), components: body[5] };
}

/** Code → symbol, by the code's length and value. */
function huffmanTables(segments) {
  const tables = new Map();
  for (const { marker, body } of segments) {
    if (marker !== 0xc4) continue;
    let at = 0;
    while (at < body.length) {
      const id = body[at];
      const codes = new Map();
      let symbol = at + 17;
      let code = 0;
      for (let length = 1; length <= 16; length += 1) {
        for (let i = 0; i < body[at + length]; i += 1) {
          codes.set((length << 16) | code, body[symbol]);
          symbol += 1;
          code += 1;
        }
        code <<= 1;
      }
      tables.set(id, codes);
      at = symbol;
    }
  }
  return tables;
}

/** The mean lightness (0 … 255) of the block of 8x8 pixels at shares of a gray baseline JPEG. */
export function grayBlocks(jpeg) {
  const { segments, scan } = segmentsOf(jpeg);
  const { width, height, components } = jpegFrame(jpeg);
  if (components !== 1 || !segments.some(({ marker }) => marker === 0xc0)) {
    throw new Error(`not a gray baseline JPEG: ${components} components`);
  }
  const quantizer = segments.find(({ marker }) => marker === 0xdb).body[1];
  const tables = huffmanTables(segments);
  const { body: header } = segments.at(-1);
  const [dc, ac] = [tables.get(header[2] >> 4), tables.get(0x10 | (header[2] & 15))];

  let at = 0;
  let bits = 0;
  let left = 0;
  const bit = () => {
    if (left === 0) {
      bits = scan[at];
      at += bits === 0xff ? 2 : 1; // (a zero is stuffed after 0xff)
      left = 8;
    }
    left -= 1;
    return (bits >> left) & 1;
  };
  const symbolOf = (codes) => {
    let code = 0;
    for (let length = 1; length <= 16; length += 1) {
      code = (code << 1) | bit();
      const symbol = codes.get((length << 16) | code);
      if (symbol !== undefined) return symbol;
    }
    throw new Error('a code that is in no table');
  };
  const value = (size) => {
    let v = 0;
    for (let i = 0; i < size; i += 1) v = (v << 1) | bit();
    return size > 0 && v < 1 << (size - 1) ? v - (1 << size) + 1 : v;
  };

  const columns = Math.ceil(width / 8);
  const rows = Math.ceil(height / 8);
  const means = [];
  let level = 0;
  for (let i = 0; i < columns * rows; i += 1) {
    level += value(symbolOf(dc));
    means.push(Math.min(255, Math.max(0, (level * quantizer) / 8 + 128)));
    for (let k = 1; k < 64; k += 1) {
      const symbol = symbolOf(ac);
      if (symbol === 0) break;
      k += symbol >> 4;
      value(symbol & 15);
    }
  }
  return {
    width,
    height,
    means,
    at: (x, y) =>
      means[Math.min(rows - 1, Math.floor((y * height) / 8)) * columns + Math.min(columns - 1, Math.floor((x * width) / 8))],
  };
}
