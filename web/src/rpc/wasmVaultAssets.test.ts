import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AttachmentItem, AttachmentsListResult } from './protocol';
import { createWasmTransport, type WasmBridge } from './transports/wasm';
import {
  createVaultAssetUrls,
  getActiveVaultAssetUrls,
  resolveWasmVaultAssetUrl,
  vaultAssetMimeType,
  type ObjectUrlApi,
} from './wasmVaultAssets';

const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);
const JPG = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 9, 9]);
const PDF = new Uint8Array([0x25, 0x50, 0x44, 0x46, 0x2d]);
const SVG = new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg"><text>żółw</text></svg>');

/** A notebook of the WASM shell in memory: files by path, each with its own mtime. */
class FakeVault {
  files = new Map<string, { bytes: Uint8Array; mtime: number }>();
  clock = 1_000;
  reads: string[] = [];
  lists = 0;

  put(path: string, bytes: Uint8Array) {
    this.clock += 1;
    this.files.set(path, { bytes, mtime: this.clock });
  }

  bridge(extra: Partial<WasmBridge> = {}): WasmBridge {
    return {
      rpc: (method) => {
        if (method === 'attachments.list') return JSON.stringify(this.list());
        return JSON.stringify({});
      },
      subscribe: () => () => {},
      listVaultFiles: () => {
        this.lists += 1;
        return JSON.stringify(
          Array.from(this.files, ([path, f]) => ({ path, size: f.bytes.length, mtime: f.mtime })),
        );
      },
      readVaultFile: (relPath) => {
        this.reads.push(relPath);
        if (relPath.split('/').some((s) => s === '..' || s === '')) {
          throw new Error(`Unsafe relative snapshot path: '${relPath}'`);
        }
        return this.files.get(relPath)?.bytes.slice() ?? null;
      },
      ...extra,
    };
  }

  list(): AttachmentsListResult {
    const items: AttachmentItem[] = [];
    for (const [path, f] of this.files) {
      if (path.endsWith('.md')) continue;
      const name = path.split('/').pop()!;
      items.push({
        id: `att-${path}`,
        path,
        name,
        kind: /\.(png|jpe?g|svg|gif|webp)$/i.test(path)
          ? 'image'
          : path.endsWith('.pdf')
            ? 'pdf'
            : /\.(mp3|ogg|wav|m4a)$/i.test(path)
              ? 'audio'
              : 'other',
        sizeBytes: f.bytes.length,
        updatedAt: 'dziś',
        referencedBy: [],
      });
    }
    return { items, totalBytes: 0 };
  }
}

/** `URL.createObjectURL` that remembers each blob and which URLs were revoked. */
function fakeObjectUrls() {
  let next = 0;
  const blobs = new Map<string, Blob>();
  const revoked: string[] = [];
  const api: ObjectUrlApi = {
    createObjectURL: vi.fn((blob: Blob) => {
      next += 1;
      const url = `blob:http://localhost/obj-${next}`;
      blobs.set(url, blob);
      return url;
    }),
    revokeObjectURL: vi.fn((url: string) => {
      revoked.push(url);
      blobs.delete(url);
    }),
  };
  return {
    api,
    blobs,
    revoked,
    live: () => Array.from(blobs.keys()),
  };
}

async function blobBytes(blob: Blob | undefined): Promise<number[]> {
  expect(blob).toBeDefined();
  const buffer = await new Promise<ArrayBuffer>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as ArrayBuffer);
    reader.onerror = () => reject(reader.error);
    reader.readAsArrayBuffer(blob!);
  });
  return Array.from(new Uint8Array(buffer));
}

const transports: Array<{ dispose?(): void }> = [];
afterEach(() => {
  for (const t of transports.splice(0)) t.dispose?.();
});

describe('vaultAssetMimeType', () => {
  it('names the type of each picture, PDF, sound and film by its extension, in any case', () => {
    expect(vaultAssetMimeType('Załączniki/zdjęcie ż.png')).toBe('image/png');
    expect(vaultAssetMimeType('a/B.JPG')).toBe('image/jpeg');
    expect(vaultAssetMimeType('b.jpeg')).toBe('image/jpeg');
    expect(vaultAssetMimeType('c.gif')).toBe('image/gif');
    expect(vaultAssetMimeType('d.webp')).toBe('image/webp');
    expect(vaultAssetMimeType('Rysunek 2026-11-21 17.58.svg')).toBe('image/svg+xml');
    expect(vaultAssetMimeType('e.avif')).toBe('image/avif');
    expect(vaultAssetMimeType('f.bmp')).toBe('image/bmp');
    expect(vaultAssetMimeType('favicon.ico')).toBe('image/x-icon');
    expect(vaultAssetMimeType('podręcznik.PDF')).toBe('application/pdf');
    expect(vaultAssetMimeType('nagranie.mp3')).toBe('audio/mpeg');
    expect(vaultAssetMimeType('nagranie.m4a')).toBe('audio/mp4');
    expect(vaultAssetMimeType('nagranie.ogg')).toBe('audio/ogg');
    expect(vaultAssetMimeType('nagranie.wav')).toBe('audio/wav');
    expect(vaultAssetMimeType('film.mp4')).toBe('video/mp4');
    expect(vaultAssetMimeType('film.webm')).toBe('video/webm');
  });

  it('makes no URL of a note, an archive, a page or a name with no extension', () => {
    expect(vaultAssetMimeType('Notatki/Żółw — łąka.md')).toBeNull();
    expect(vaultAssetMimeType('archiwum.zip')).toBeNull();
    expect(vaultAssetMimeType('strona.html')).toBeNull();
    expect(vaultAssetMimeType('Załączniki/bez rozszerzenia')).toBeNull();
    expect(vaultAssetMimeType('folder.png/plik')).toBeNull();
    expect(vaultAssetMimeType('')).toBeNull();
  });
});

describe('createVaultAssetUrls', () => {
  it('gives each listed picture a blob: URL of its own bytes and MIME type, Polish names untouched', async () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    vault.put('assets/schemat-łódź.JPG', JPG);
    vault.put('Trilium/podręcznik.pdf', PDF);
    vault.put('archiwum żółwia.zip', new Uint8Array([1]));
    const urls = fakeObjectUrls();
    const cache = createVaultAssetUrls(vault.bridge(), urls.api);

    const res = cache.enrichAttachments(vault.list(), { kind: 'all' });
    const byPath = new Map(res.items.map((i) => [i.path, i.previewUrl]));

    // The bridge is asked for the path as the notebook names it: no %-escapes, no mangling.
    expect(vault.reads.sort()).toEqual(
      ['Trilium/podręcznik.pdf', 'Załączniki/zdjęcie ż.png', 'assets/schemat-łódź.JPG'].sort(),
    );
    const png = byPath.get('Załączniki/zdjęcie ż.png')!;
    expect(png).toMatch(/^blob:/);
    expect(urls.blobs.get(png)?.type).toBe('image/png');
    expect(await blobBytes(urls.blobs.get(png))).toEqual(Array.from(PNG));
    expect(urls.blobs.get(byPath.get('assets/schemat-łódź.JPG')!)?.type).toBe('image/jpeg');
    expect(urls.blobs.get(byPath.get('Trilium/podręcznik.pdf')!)?.type).toBe('application/pdf');
    // A file the app does not show gets no URL and is not even read.
    expect(byPath.get('archiwum żółwia.zip')).toBeUndefined();
    expect(cache.urlFor('Załączniki/zdjęcie ż.png')).toBe(png);
  });

  it('keeps an unchanged file its URL across lists, replaces and revokes it when the file changes or goes', () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    vault.put('assets/b.jpg', JPG);
    const urls = fakeObjectUrls();
    const cache = createVaultAssetUrls(vault.bridge(), urls.api);

    const first = cache.enrichAttachments(vault.list(), {});
    const firstUrl = first.items.find((i) => i.path === 'Załączniki/zdjęcie ż.png')!.previewUrl!;
    const reads = vault.reads.length;

    // Again, nothing changed: the same URLs, nothing read, nothing revoked.
    const second = cache.enrichAttachments(vault.list(), {});
    expect(second.items.find((i) => i.path === 'Załączniki/zdjęcie ż.png')!.previewUrl).toBe(firstUrl);
    expect(vault.reads.length).toBe(reads);
    expect(urls.revoked).toEqual([]);

    // The picture is written anew: a new URL of the new bytes, the old one revoked.
    vault.put('Załączniki/zdjęcie ż.png', new Uint8Array([...PNG, 7]));
    const third = cache.enrichAttachments(vault.list(), {});
    const thirdUrl = third.items.find((i) => i.path === 'Załączniki/zdjęcie ż.png')!.previewUrl!;
    expect(thirdUrl).not.toBe(firstUrl);
    expect(urls.revoked).toEqual([firstUrl]);

    // A file deleted: its URL is revoked; the one still listed is kept.
    const jpgUrl = cache.urlFor('assets/b.jpg')!;
    vault.files.delete('assets/b.jpg');
    cache.enrichAttachments(vault.list(), {});
    expect(urls.revoked).toEqual([firstUrl, jpgUrl]);
    expect(urls.live()).toEqual([thirdUrl]);
    expect(cache.liveUrls()).toEqual(new Map([['Załączniki/zdjęcie ż.png', thirdUrl]]));
  });

  it('does not revoke a picture still in the notebook when a filtered list leaves it out', () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    vault.put('Trilium/podręcznik.pdf', PDF);
    const urls = fakeObjectUrls();
    const cache = createVaultAssetUrls(vault.bridge(), urls.api);
    cache.enrichAttachments(vault.list(), { kind: 'all' });
    const png = cache.urlFor('Załączniki/zdjęcie ż.png');

    // Only the PDFs, as the PDF tab asks: the picture keeps its URL.
    const onlyPdf = vault.list();
    onlyPdf.items = onlyPdf.items.filter((i) => i.kind === 'pdf');
    cache.enrichAttachments(onlyPdf, { kind: 'pdf' });
    expect(urls.revoked).toEqual([]);
    expect(cache.urlFor('Załączniki/zdjęcie ż.png')).toBe(png);
  });

  it('reads a path the list does not have yet (a picture just pasted) once, and gives null for a missing or unsafe one', () => {
    const vault = new FakeVault();
    const urls = fakeObjectUrls();
    const cache = createVaultAssetUrls(vault.bridge(), urls.api);
    cache.enrichAttachments(vault.list(), {});

    vault.put('assets/Wklejony obraz 2026-12-18 ż.png', PNG);
    const url = cache.urlFor('./assets/Wklejony obraz 2026-12-18 ż.png');
    expect(url).toMatch(/^blob:/);
    expect(cache.urlFor('/assets/Wklejony obraz 2026-12-18 ż.png')).toBe(url);
    expect(vault.reads.filter((p) => p === 'assets/Wklejony obraz 2026-12-18 ż.png')).toHaveLength(1);
    // The next list knows it unchanged: the same URL, not read again.
    const listed = cache.enrichAttachments(vault.list(), {});
    expect(listed.items[0]!.previewUrl).toBe(url);
    expect(vault.reads.filter((p) => p === 'assets/Wklejony obraz 2026-12-18 ż.png')).toHaveLength(1);

    expect(cache.urlFor('brak — żółw.png')).toBeNull();
    expect(cache.urlFor('../poza notatnikiem.png')).toBeNull();
    expect(cache.urlFor('Notatki/Żółw — łąka.md')).toBeNull();
    expect(cache.urlFor('')).toBeNull();
    expect(urls.revoked).toEqual([]);
  });

  it('finds the file of a %-escaped Markdown link without escaping a name twice', () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    vault.put('dziwne%20nazwy/100% żółwia.png', JPG);
    const cache = createVaultAssetUrls(vault.bridge(), fakeObjectUrls().api);
    const plain = cache.urlFor('Załączniki/zdjęcie ż.png');
    expect(cache.urlFor(encodeURI('Załączniki/zdjęcie ż.png'))).toBe(plain);
    // A real `%` in a file's name is read as it is first.
    expect(cache.urlFor('dziwne%20nazwy/100% żółwia.png')).toMatch(/^blob:/);
  });

  it('a file that cannot be read gets no URL and drops the old one', () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    const urls = fakeObjectUrls();
    let broken = false;
    const base = vault.bridge();
    const cache = createVaultAssetUrls(
      {
        ...base,
        readVaultFile: (p) => {
          if (broken) throw new Error('brulion-wasm bridge is busy');
          return base.readVaultFile!(p);
        },
      },
      urls.api,
    );
    const url = cache.enrichAttachments(vault.list(), {}).items[0]!.previewUrl;
    expect(url).toMatch(/^blob:/);
    broken = true;
    vault.put('Załączniki/zdjęcie ż.png', new Uint8Array([...PNG, 1]));
    const res = cache.enrichAttachments(vault.list(), {});
    expect(res.items[0]!.previewUrl).toBeUndefined();
    expect(urls.revoked).toEqual([url]);
  });

  it('gives an SVG a data: URL (an opaque origin: no script of it can run as the app)', () => {
    const vault = new FakeVault();
    vault.put('Rysunek 2026-11-21 17.58.svg', SVG);
    const urls = fakeObjectUrls();
    const cache = createVaultAssetUrls(vault.bridge(), urls.api);
    const url = cache.enrichAttachments(vault.list(), {}).items[0]!.previewUrl!;
    expect(url.startsWith('data:image/svg+xml;base64,')).toBe(true);
    const decoded = new TextDecoder().decode(
      Uint8Array.from(atob(url.slice('data:image/svg+xml;base64,'.length)), (c) => c.charCodeAt(0)),
    );
    expect(decoded).toContain('żółw');
    expect(urls.api.createObjectURL).not.toHaveBeenCalled();
    cache.clear();
    expect(urls.api.revokeObjectURL).not.toHaveBeenCalled();
  });

  it('without URL.createObjectURL makes data: URLs instead', () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    const cache = createVaultAssetUrls(vault.bridge(), null);
    expect(cache.urlFor('Załączniki/zdjęcie ż.png')).toBe(
      `data:image/png;base64,${btoa(String.fromCharCode(...PNG))}`,
    );
  });

  it('without listVaultFiles keys by size and lets go only on a list of everything', () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    vault.put('Trilium/podręcznik.pdf', PDF);
    const urls = fakeObjectUrls();
    const cache = createVaultAssetUrls(vault.bridge({ listVaultFiles: undefined }), urls.api);
    cache.enrichAttachments(vault.list(), {});
    const reads = vault.reads.length;
    cache.enrichAttachments(vault.list(), {});
    expect(vault.reads.length).toBe(reads);

    const png = cache.urlFor('Załączniki/zdjęcie ż.png')!;
    const onlyPdf = vault.list();
    onlyPdf.items = onlyPdf.items.filter((i) => i.kind === 'pdf');
    cache.enrichAttachments(onlyPdf, { kind: 'pdf' });
    cache.enrichAttachments(vault.list(), { query: 'podręcznik' });
    expect(urls.revoked).toEqual([]);

    vault.files.delete('Załączniki/zdjęcie ż.png');
    cache.enrichAttachments(vault.list(), { kind: 'all', query: '  ' });
    expect(urls.revoked).toEqual([png]);
  });

  it('clear() revokes every blob URL', () => {
    const vault = new FakeVault();
    vault.put('a.png', PNG);
    vault.put('b.pdf', PDF);
    const urls = fakeObjectUrls();
    const cache = createVaultAssetUrls(vault.bridge(), urls.api);
    cache.enrichAttachments(vault.list(), {});
    expect(urls.live()).toHaveLength(2);
    cache.clear();
    expect(urls.live()).toEqual([]);
    expect(cache.liveUrls().size).toBe(0);
  });
});

describe('the WASM transport and the notebook files', () => {
  it('fills attachments.list previewUrls, serves resolveWasmVaultAssetUrl, and lets everything go on dispose', async () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    const urls = fakeObjectUrls();
    expect(resolveWasmVaultAssetUrl('Załączniki/zdjęcie ż.png')).toBeUndefined();

    const transport = createWasmTransport(vault.bridge(), { objectUrls: urls.api });
    transports.push(transport);
    const res = await transport.call('attachments.list', { kind: 'all' });
    const url = res.items[0]!.previewUrl!;
    expect(url).toMatch(/^blob:/);
    expect(resolveWasmVaultAssetUrl('Załączniki/zdjęcie ż.png')).toBe(url);
    expect(resolveWasmVaultAssetUrl('Załączniki/brak.png')).toBeNull();

    transport.dispose?.();
    expect(urls.live()).toEqual([]);
    expect(urls.revoked).toEqual([url]);
    expect(getActiveVaultAssetUrls()).toBeNull();
    expect(resolveWasmVaultAssetUrl('Załączniki/zdjęcie ż.png')).toBeUndefined();
  });

  it('lets the old notebook’s URLs go when another notebook is opened', async () => {
    const vault = new FakeVault();
    vault.put('Załączniki/zdjęcie ż.png', PNG);
    const urls = fakeObjectUrls();
    const transport = createWasmTransport(vault.bridge(), { objectUrls: urls.api });
    transports.push(transport);
    const res = await transport.call('attachments.list', {});
    const url = res.items[0]!.previewUrl!;

    await transport.call('pages.listMeta', {} as never);
    expect(urls.revoked).toEqual([]);
    await transport.call('vault.open', { path: '/inny notatnik' });
    expect(urls.revoked).toEqual([url]);
    expect(urls.live()).toEqual([]);
  });
});
