import { describe, expect, it, vi } from 'vitest';
import { translate } from '@/i18n';
import type { BrulionClient, PageSaveAttachmentParams, PageSaveAttachmentResult } from '@/rpc';
import {
  buildVaultImageFilename,
  extensionForImageMime,
  extractDataTransferFiles,
  extractImageFilesFromDataTransfer,
  formatVaultImageEmbed,
  formatVaultImageErrorMessage,
  hasFileTransfer,
  insertEmbedIntoText,
  isSupportedImageFile,
  saveVaultImages,
  VAULT_IMAGE_MAX_BYTES,
} from './insertVaultImage';

function makeMockClient(
  impl?: (params: PageSaveAttachmentParams) => Promise<PageSaveAttachmentResult>,
): {
  client: Pick<BrulionClient, 'call'>;
  calls: PageSaveAttachmentParams[];
} {
  const calls: PageSaveAttachmentParams[] = [];
  const client: Pick<BrulionClient, 'call'> = {
    call: vi.fn(async (method: string, params: unknown) => {
      if (method !== 'page.saveAttachment') {
        throw new Error(`Unexpected RPC method: ${method}`);
      }
      const typed = params as PageSaveAttachmentParams;
      calls.push(typed);
      if (impl) return (await impl(typed)) as never;
      const path = `assets/${typed.filename}`;
      return {
        path,
        embedMarkdown: `![[${path}]]`,
        sizeBytes: Math.floor((typed.base64Data.length * 3) / 4),
      } as never;
    }),
  };
  return { client, calls };
}

describe('insertVaultImage helper', () => {
  describe('isSupportedImageFile & extensionForImageMime', () => {
    it('accepts standard image MIME types and extensions (PNG/JPEG/WebP/GIF/SVG/AVIF/BMP)', () => {
      expect(isSupportedImageFile({ name: 'zdjęcie-żółć.png', type: 'image/png' })).toBe(true);
      expect(isSupportedImageFile({ name: 'foto.jpg', type: 'image/jpeg' })).toBe(true);
      expect(isSupportedImageFile({ name: 'anim.gif', type: 'image/gif' })).toBe(true);
      expect(isSupportedImageFile({ name: 'hero.webp', type: 'image/webp' })).toBe(true);
      expect(isSupportedImageFile({ name: 'ikona.svg', type: 'image/svg+xml' })).toBe(true);
      expect(isSupportedImageFile({ name: 'nowy.avif', type: 'image/avif' })).toBe(true);
      expect(isSupportedImageFile({ name: 'stary.bmp', type: 'image/bmp' })).toBe(true);
      // OS drag-and-drop sometimes omits MIME type or uses application/octet-stream
      expect(isSupportedImageFile({ name: 'zdjęcie-żółć.webp', type: '' })).toBe(true);
      expect(
        isSupportedImageFile({ name: 'wykres.AVIF', type: 'application/octet-stream' }),
      ).toBe(true);
    });

    it('rejects non-image files', () => {
      expect(isSupportedImageFile({ name: 'raport.pdf', type: 'application/pdf' })).toBe(false);
      expect(isSupportedImageFile({ name: 'notatka.txt', type: 'text/plain' })).toBe(false);
      expect(isSupportedImageFile({ name: 'skrypt.sh', type: '' })).toBe(false);
      expect(isSupportedImageFile({ name: 'fake.png', type: 'text/plain' })).toBe(false);
    });

    it('maps image MIME types to canonical extensions', () => {
      expect(extensionForImageMime('image/png')).toBe('png');
      expect(extensionForImageMime('image/jpeg')).toBe('jpg');
      expect(extensionForImageMime('image/webp')).toBe('webp');
      expect(extensionForImageMime('image/gif')).toBe('gif');
      expect(extensionForImageMime('image/svg+xml')).toBe('svg');
      expect(extensionForImageMime('image/avif')).toBe('avif');
      expect(extensionForImageMime('image/bmp')).toBe('bmp');
      expect(extensionForImageMime('')).toBe('png');
    });
  });

  describe('buildVaultImageFilename', () => {
    const fixedNow = new Date(2026, 11, 19, 9, 5, 7);

    it('preserves Polish diacritics and spaces while stripping dangerous path/wikilink chars', () => {
      expect(
        buildVaultImageFilename({ name: 'zdjęcie-żółć.png', type: 'image/png' }, fixedNow),
      ).toBe('zdjęcie-żółć.png');
      expect(
        buildVaultImageFilename(
          { name: 'folder/podfolder/Zażółć [gęślą]|jaźń.jpg', type: 'image/jpeg' },
          fixedNow,
        ),
      ).toBe('Zażółć gęśląjaźń.jpg');
    });

    it('generates deterministic timestamped name for nameless clipboard images based on MIME', () => {
      expect(buildVaultImageFilename({ name: '', type: 'image/png' }, fixedNow)).toBe(
        'pasted-image-20261219-090507.png',
      );
      expect(buildVaultImageFilename({ name: '   ', type: 'image/webp' }, fixedNow)).toBe(
        'pasted-image-20261219-090507.webp',
      );
      expect(buildVaultImageFilename({ name: 'blob', type: 'image/jpeg' }, fixedNow)).toBe(
        'pasted-image-20261219-090507.jpg',
      );
      expect(buildVaultImageFilename({ name: '..', type: 'image/gif' }, fixedNow)).toBe(
        'pasted-image-20261219-090507.gif',
      );
    });

    it('appends MIME-derived extension when file name has no image extension', () => {
      expect(
        buildVaultImageFilename({ name: 'zrzut-ekranu-żółć', type: 'image/jpeg' }, fixedNow),
      ).toBe('zrzut-ekranu-żółć.jpg');
    });
  });

  describe('formatVaultImageEmbed & insertEmbedIntoText', () => {
    it('prefers embedMarkdown, falls back to ![[path]], and throws on empty response', () => {
      expect(
        formatVaultImageEmbed({
          path: 'assets/zdjęcie-żółć.png',
          embedMarkdown: '![[assets/zdjęcie-żółć.png]]',
        }),
      ).toBe('![[assets/zdjęcie-żółć.png]]');
      expect(
        formatVaultImageEmbed({
          path: 'Załączniki/zdjęcie-żółć.png',
          embedMarkdown: '',
        }),
      ).toBe('![[Załączniki/zdjęcie-żółć.png]]');
      expect(() => formatVaultImageEmbed({ path: '', embedMarkdown: '' })).toThrow();
    });

    it('inserts embed at caret with clean spacing and returns exact post-embed caret', () => {
      expect(insertEmbedIntoText('', 0, 0, '![[assets/a.png]]')).toEqual({
        text: '![[assets/a.png]]',
        caret: '![[assets/a.png]]'.length,
      });
      expect(insertEmbedIntoText('Ala ma kota', 4, 4, '![[assets/a.png]]')).toEqual({
        text: 'Ala ![[assets/a.png]] ma kota',
        caret: 'Ala ![[assets/a.png]]'.length,
      });
      expect(insertEmbedIntoText('Początek', 8, 8, '![[assets/a.png]]')).toEqual({
        text: 'Początek ![[assets/a.png]]',
        caret: 'Początek ![[assets/a.png]]'.length,
      });
      expect(insertEmbedIntoText('A B C', 2, 3, '![[assets/a.png]]')).toEqual({
        text: 'A ![[assets/a.png]] C',
        caret: 'A ![[assets/a.png]]'.length,
      });
    });
  });

  describe('DataTransfer extraction', () => {
    it('detects file transfers and extracts images from files or items without duplicates', () => {
      const img = new File(['png'], 'zdjęcie.png', { type: 'image/png' });
      const txt = new File(['txt'], 'readme.txt', { type: 'text/plain' });

      const fromFiles = {
        types: ['Files'],
        files: [img, txt],
        items: [{ kind: 'file', type: 'image/png', getAsFile: () => img }],
      } as unknown as DataTransfer;

      expect(hasFileTransfer(fromFiles)).toBe(true);
      expect(extractDataTransferFiles(fromFiles)).toEqual([img, txt]);
      expect(extractImageFilesFromDataTransfer(fromFiles)).toEqual([img]);

      const fromItemsOnly = {
        types: ['Files'],
        files: [],
        items: [
          { kind: 'string', type: 'text/plain', getAsFile: () => null },
          { kind: 'file', type: 'image/png', getAsFile: () => img },
        ],
      } as unknown as DataTransfer;

      expect(hasFileTransfer(fromItemsOnly)).toBe(true);
      expect(extractImageFilesFromDataTransfer(fromItemsOnly)).toEqual([img]);

      const textOnly = {
        types: ['text/plain'],
        files: [],
        items: [{ kind: 'string', type: 'text/plain', getAsFile: () => null }],
      } as unknown as DataTransfer;
      expect(hasFileTransfer(textOnly)).toBe(false);
      expect(extractImageFilesFromDataTransfer(textOnly)).toEqual([]);
    });
  });

  describe('saveVaultImages', () => {
    const fixedNow = new Date(2026, 11, 19, 14, 22, 33);

    it('saves multiple valid images (Polish filename + nameless paste), encodes base64, and calls onSaved', async () => {
      const { client, calls } = makeMockClient();
      const onSaved = vi.fn();
      const polishFile = new File(['żółć-1'], 'zdjęcie-żółć.png', { type: 'image/png' });
      const namelessPaste = new File(['webp-2'], '', { type: 'image/webp' });

      const result = await saveVaultImages({
        client,
        files: [polishFile, namelessPaste],
        now: fixedNow,
        onSaved,
      });

      expect(result.errors).toEqual([]);
      expect(result.saved).toHaveLength(2);
      expect(result.saved[0]?.embedMarkdown).toBe('![[assets/zdjęcie-żółć.png]]');
      expect(result.saved[1]?.embedMarkdown).toBe('![[assets/pasted-image-20261219-142233.webp]]');

      expect(calls).toHaveLength(2);
      expect(calls[0]).toEqual({
        filename: 'zdjęcie-żółć.png',
        base64Data: Buffer.from('żółć-1').toString('base64'),
      });
      expect(calls[1]).toEqual({
        filename: 'pasted-image-20261219-142233.webp',
        base64Data: Buffer.from('webp-2').toString('base64'),
      });
      expect(onSaved).toHaveBeenCalledTimes(1);
    });

    it('rejects unsupported non-image files and oversized images without calling RPC', async () => {
      const { client, calls } = makeMockClient();
      const onSaved = vi.fn();
      const pdf = new File(['%PDF'], 'umowa.pdf', { type: 'application/pdf' });
      const huge = new File(['x'], 'panorama-żółć.png', { type: 'image/png' });
      Object.defineProperty(huge, 'size', { value: VAULT_IMAGE_MAX_BYTES + 1 });

      const result = await saveVaultImages({
        client,
        files: [pdf, huge],
        now: fixedNow,
        onSaved,
      });

      expect(result.saved).toEqual([]);
      expect(calls).toHaveLength(0);
      expect(onSaved).not.toHaveBeenCalled();
      expect(result.errors).toEqual([
        { kind: 'unsupported-type', filename: 'umowa.pdf' },
        { kind: 'too-large', filename: 'panorama-żółć.png' },
      ]);

      const tPl = (k: Parameters<typeof translate>[1], v?: Record<string, string | number>) =>
        translate('pl', k, v);
      expect(formatVaultImageErrorMessage(result.errors[0]!, tPl)).toBe(
        'Plik „umowa.pdf” nie jest obsługiwanym obrazem',
      );
      expect(formatVaultImageErrorMessage(result.errors[1]!, tPl)).toBe(
        'Obraz „panorama-żółć.png” przekracza limit 32 MiB',
      );
    });

    it('reports RPC failure cleanly without fabricating ![[image.png]]', async () => {
      const { client } = makeMockClient(async () => {
        throw new Error('Permission denied');
      });
      const file = new File(['bytes'], 'zdjęcie-żółć.png', { type: 'image/png' });

      const result = await saveVaultImages({ client, files: [file], now: fixedNow });
      expect(result.saved).toEqual([]);
      expect(result.errors).toEqual([
        { kind: 'rpc-failed', filename: 'zdjęcie-żółć.png', message: 'Permission denied' },
      ]);

      const tEn = (k: Parameters<typeof translate>[1], v?: Record<string, string | number>) =>
        translate('en', k, v);
      expect(formatVaultImageErrorMessage(result.errors[0]!, tEn)).toBe(
        'Could not save image "zdjęcie-żółć.png": Permission denied',
      );
    });
  });
});
