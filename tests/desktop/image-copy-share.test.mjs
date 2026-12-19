// Copying a notebook image to the system clipboard from the fullscreen lightbox (`ImageLightbox`)
// and from the Attachments preview drawer (`AttachmentsView`) puts real image pixel data on the OS
// clipboard across Linux (GTK3), macOS (`arboard` / NSPasteboard), and Windows (`arboard` / CF_DIB).
// Also checks that Polish filenames (`zdjęcie-żółw.png`, `wykres-łąka.png`) resolve cleanly and
// that the Variant A desktop lightbox toolbar renders Copy, Save copy, and Show in folder actions.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { deflateSync } from 'node:zlib';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

// ---- Pure-Node PNG builder (zero external deps) ------------------------------------------------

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
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([len, typeBuf, data, crcBuf]);
}

/** Builds a valid solid-colour RGBA8 PNG of the requested dimensions. */
function makePng(width, height, rgba) {
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = 1 + width * 4;
  const raw = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * stride;
    raw[rowStart] = 0; // filter None
    for (let x = 0; x < width; x += 1) {
      const px = rowStart + 1 + x * 4;
      raw[px] = rgba[0];
      raw[px + 1] = rgba[1];
      raw[px + 2] = rgba[2];
      raw[px + 3] = rgba[3];
    }
  }
  return Buffer.concat([
    signature,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', deflateSync(raw)),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

// ---- Cross-platform OS clipboard image inspection ----------------------------------------------

function noClipboardReader() {
  if (process.platform === 'linux') {
    const found = spawnSync('xclip', ['-version'], { encoding: 'utf8' });
    if (found.error) {
      return process.env.CI ? false : 'no xclip on PATH (nix develop has it)';
    }
  }
  return false;
}

/** Returns `{ width, height }` of the image currently on the OS clipboard, or `null` if none. */
function readClipboardImageSize() {
  if (process.platform === 'linux') {
    const targetsRes = spawnSync('xclip', ['-o', '-selection', 'clipboard', '-t', 'TARGETS'], {
      encoding: 'utf8',
      timeout: 15_000,
    });
    if (targetsRes.status !== 0) return null;
    const targets = targetsRes.stdout.split(/\r?\n/);
    if (!targets.includes('image/png')) return null;

    const pngRes = spawnSync('xclip', ['-o', '-selection', 'clipboard', '-t', 'image/png'], {
      encoding: null,
      timeout: 15_000,
      maxBuffer: 16 * 1024 * 1024,
    });
    if (pngRes.status !== 0 || !Buffer.isBuffer(pngRes.stdout) || pngRes.stdout.length < 24) {
      return null;
    }
    const pngSig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    if (!pngRes.stdout.subarray(0, 8).equals(pngSig)) return null;
    return {
      width: pngRes.stdout.readUInt32BE(16),
      height: pngRes.stdout.readUInt32BE(20),
    };
  }

  if (process.platform === 'darwin') {
    const res = spawnSync(
      'osascript',
      [
        '-l',
        'JavaScript',
        '-e',
        'ObjC.import("AppKit"); ' +
          'const img = $.NSImage.alloc.initWithPasteboard($.NSPasteboard.generalPasteboard); ' +
          'if (img.isNil()) { ""; } else { ' +
          'const rep = img.representations.objectAtIndex(0); ' +
          'rep.pixelsWide + "x" + rep.pixelsHigh; }',
      ],
      { encoding: 'utf8', timeout: 15_000 },
    );
    if (res.status !== 0) return null;
    const m = /^(\d+)x(\d+)$/.exec(res.stdout.trim());
    return m ? { width: Number(m[1]), height: Number(m[2]) } : null;
  }

  const res = spawnSync(
    'powershell',
    [
      '-NoProfile',
      '-NonInteractive',
      '-STA',
      '-Command',
      'Add-Type -AssemblyName System.Windows.Forms; ' +
        'if ([System.Windows.Forms.Clipboard]::ContainsImage()) { ' +
        '$img = [System.Windows.Forms.Clipboard]::GetImage(); ' +
        '"$($img.Width)x$($img.Height)" }',
    ],
    { encoding: 'utf8', timeout: 15_000 },
  );
  if (res.status !== 0) return null;
  const m = /^(\d+)x(\d+)$/.exec(res.stdout.trim());
  return m ? { width: Number(m[1]), height: Number(m[2]) } : null;
}

const skip = noClipboardReader();

test(
  'notebook images copy real image bytes to the OS clipboard from ImageLightbox and AttachmentsView',
  { skip },
  async () => {
    const app = await session.app();
    const vault = await app.vault();
    const assetsDir = path.join(vault, 'assets');
    fs.mkdirSync(assetsDir, { recursive: true });

    const firstFile = 'zdjęcie-żółw.png';
    const secondFile = 'wykres-łąka.png';
    fs.writeFileSync(path.join(assetsDir, firstFile), makePng(240, 160, [255, 122, 102, 255]));
    fs.writeFileSync(path.join(assetsDir, secondFile), makePng(180, 120, [127, 209, 168, 255]));

    await app.writeNote(
      'Galeria obrazów.md',
      `# Galeria obrazów\n\n- Pierwszy: ![[assets/${firstFile}]]\n- Drugi: ![[assets/${secondFile}]]\n`,
    );
    await app.control.call('open', { ref: 'Galeria obrazów' });
    await app.waitFor({ objectName: 'image-embed-0' }, 20_000);

    // 1. Open first image in fullscreen ImageLightbox and copy it to the OS clipboard.
    const embedHandle = await app.handleOf('image-embed-0');
    const [imgItem] = await until(async () => {
      const found = await app.find({ type: 'img', within: embedHandle });
      return found.length > 0 ? found : null;
    }, 'embedded image rendered');
    await app.click({ handle: imgItem.handle });

    await app.waitFor({ objectName: 'ofm-image-lightbox' }, 15_000);
    // Desktop Variant A: Copy + Save copy + Reveal in top toolbar; no phone footer bar.
    assert.equal(await app.exists({ objectName: 'ofm-lightbox-copy' }), true);
    assert.equal(await app.exists({ objectName: 'ofm-lightbox-save' }), true);
    assert.equal(await app.exists({ objectName: 'ofm-lightbox-reveal' }), true);
    assert.equal(await app.exists({ objectName: 'ofm-lightbox-footer' }), false);

    await app.click({ objectName: 'ofm-lightbox-copy' });
    await app.waitFor({ objectName: 'ofm-lightbox-status' }, 15_000);

    const firstCopied = await until(() => {
      const size = readClipboardImageSize();
      return size && size.width === 240 && size.height === 160 ? size : null;
    }, 'OS clipboard holds the 240x160 image copied from ImageLightbox');
    assert.deepEqual(firstCopied, { width: 240, height: 160 });

    // Close lightbox before navigating to AttachmentsView.
    await app.key('Escape');
    await app.waitFor({ objectName: 'ofm-image-lightbox', gone: true }, 15_000);

    // 2. Open AttachmentsView, select the second image (180x120), and copy from the preview drawer.
    await app.control.call('navigate', { route: 'attachments' });
    await app.waitFor({ objectName: 'attachments-view' }, 15_000);
    await until(async () => {
      const found = await app.find({ text: secondFile, exact: true });
      return found.length > 0 ? found : null;
    }, 'second image appears in AttachmentsView', 20_000);
    await app.click({ text: secondFile, exact: true });

    await app.waitFor({ objectName: 'attachment-preview-drawer' }, 15_000);
    await app.waitFor({ objectName: 'attachment-image-actions' }, 15_000);
    assert.equal(await app.exists({ objectName: 'attachment-image-save' }), true);
    assert.equal(await app.exists({ objectName: 'attachment-image-reveal' }), true);

    await app.click({ objectName: 'attachment-image-copy' });
    const secondCopied = await until(() => {
      const size = readClipboardImageSize();
      return size && size.width === 180 && size.height === 120 ? size : null;
    }, 'OS clipboard replaced with the 180x120 image copied from AttachmentsView');
    assert.deepEqual(secondCopied, { width: 180, height: 120 });

    await app.key('Escape');
    await app.waitFor({ objectName: 'attachment-preview-drawer', gone: true }, 15_000);
  },
);
