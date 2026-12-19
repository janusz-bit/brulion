import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  copyNotebookImage,
  getImageActionCapabilities,
  resolveImageFileName,
  revealNotebookImage,
  saveNotebookImageCopy,
  shareNotebookImage,
} from '@/shell/imageActions';
import { useAppStore } from '@/store/appStore';

const PNG_HEADER = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const JPEG_BYTES = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10]);

function setTauriInvoke(invoke: ReturnType<typeof vi.fn> | null) {
  const holder = window as unknown as { __TAURI_INTERNALS__?: { invoke: unknown } };
  if (invoke) {
    holder.__TAURI_INTERNALS__ = { invoke };
  } else {
    delete holder.__TAURI_INTERNALS__;
  }
}

function setWasmBridge(readVaultFile: ((path: string) => Uint8Array | null) | null) {
  const holder = window as unknown as {
    __BRULION_WASM__?: { readVaultFile?: (path: string) => Uint8Array | null };
  };
  if (readVaultFile) {
    holder.__BRULION_WASM__ = { readVaultFile };
  } else {
    delete holder.__BRULION_WASM__;
  }
}

function mockCanvasToPng(pngBytes: Uint8Array = PNG_HEADER) {
  const drawImage = vi.fn();
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
    drawImage,
  } as unknown as CanvasRenderingContext2D);
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((cb) => {
    cb(new Blob([pngBytes as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
  });
  return { drawImage };
}

function makeLoadedImg(width = 64, height = 48): HTMLImageElement {
  const img = document.createElement('img');
  Object.defineProperty(img, 'complete', { value: true, configurable: true });
  Object.defineProperty(img, 'naturalWidth', { value: width, configurable: true });
  Object.defineProperty(img, 'naturalHeight', { value: height, configurable: true });
  return img;
}

describe('imageActions', () => {
  const origClipboard = navigator.clipboard;
  const origShare = navigator.share;
  const origCanShare = navigator.canShare;
  const origClipboardItem = globalThis.ClipboardItem;
  const origCreateObjectURL = URL.createObjectURL;
  const origRevokeObjectURL = URL.revokeObjectURL;

  beforeEach(() => {
    setTauriInvoke(null);
    setWasmBridge(null);
    useAppStore.setState({ platform: 'web' });
    Object.defineProperty(navigator, 'share', { value: undefined, configurable: true });
    Object.defineProperty(navigator, 'canShare', { value: undefined, configurable: true });
  });

  afterEach(() => {
    setTauriInvoke(null);
    setWasmBridge(null);
    vi.restoreAllMocks();
    Object.defineProperty(navigator, 'clipboard', { value: origClipboard, configurable: true });
    Object.defineProperty(navigator, 'share', { value: origShare, configurable: true });
    Object.defineProperty(navigator, 'canShare', { value: origCanShare, configurable: true });
    globalThis.ClipboardItem = origClipboardItem;
    URL.createObjectURL = origCreateObjectURL;
    URL.revokeObjectURL = origRevokeObjectURL;
  });

  describe('getImageActionCapabilities', () => {
    it('enables Copy + Save copy + Show in folder on desktop Tauri for vault images', () => {
      setTauriInvoke(vi.fn());
      expect(getImageActionCapabilities('linux', true)).toEqual({
        canCopy: true,
        canShare: false,
        canSaveCopy: true,
        canReveal: true,
        isAndroid: false,
        isDesktopNative: true,
      });
      // External images without vaultPath can still be copied, but have no local file to reveal.
      expect(getImageActionCapabilities('macos', false)).toEqual({
        canCopy: true,
        canShare: false,
        canSaveCopy: false,
        canReveal: false,
        isAndroid: false,
        isDesktopNative: true,
      });
    });

    it('enables Copy + Share on Android Tauri for vault images', () => {
      setTauriInvoke(vi.fn());
      expect(getImageActionCapabilities('android', true)).toEqual({
        canCopy: true,
        canShare: true,
        canSaveCopy: false,
        canReveal: false,
        isAndroid: true,
        isDesktopNative: false,
      });
    });

    it('enables Web Share when navigator.canShare supports files, else Save copy', () => {
      expect(getImageActionCapabilities('web', true)).toMatchObject({
        canCopy: true,
        canShare: false,
        canSaveCopy: true,
        canReveal: false,
      });

      Object.defineProperty(navigator, 'share', { value: vi.fn(), configurable: true });
      Object.defineProperty(navigator, 'canShare', {
        value: vi.fn(() => true),
        configurable: true,
      });
      expect(getImageActionCapabilities('web', true)).toMatchObject({
        canCopy: true,
        canShare: true,
        canSaveCopy: false,
        canReveal: false,
      });
    });
  });

  describe('resolveImageFileName', () => {
    it('preserves Polish diacritics, strips unsafe chars, and infers extension from MIME', () => {
      expect(resolveImageFileName({ src: 'blob:1', vaultPath: 'assets/zdjęcie-żółw.jpg' })).toBe(
        'zdjęcie-żółw.jpg',
      );
      expect(resolveImageFileName({ src: 'blob:1', alt: 'Wykres: Q1/Q2' }, 'image/webp')).toBe(
        'Q2.webp',
      );
      expect(resolveImageFileName({ src: 'blob:1', alt: '..hidden' }, 'image/png')).toBe(
        'hidden.png',
      );
    });
  });

  describe('copyNotebookImage', () => {
    it('invokes vault_copy_image on Linux Tauri and retries with PNG base64 if backend requests fallback', async () => {
      mockCanvasToPng();
      const invoke = vi
        .fn()
        .mockResolvedValueOnce({
          ok: false,
          status: 'needs_fallback_png',
          needsFallbackPng: true,
        })
        .mockResolvedValueOnce({ ok: true, status: 'copied' });
      setTauriInvoke(invoke);

      const res = await copyNotebookImage(
        {
          src: 'asset://localhost/photo.webp',
          vaultPath: 'assets/zdjęcie.webp',
          alt: 'zdjęcie.webp',
          imgElement: makeLoadedImg(),
        },
        'linux',
      );

      expect(res).toEqual({ ok: true });
      expect(invoke).toHaveBeenNthCalledWith(
        1,
        'vault_copy_image',
        { relPath: 'assets/zdjęcie.webp' },
        undefined,
      );
      expect(invoke).toHaveBeenNthCalledWith(
        2,
        'vault_copy_image',
        {
          relPath: 'assets/zdjęcie.webp',
          fallbackPngBase64: expect.stringMatching(/^[A-Za-z0-9+/=]+$/),
        },
        undefined,
      );
    });

    it('pre-rasterizes non-PNG images to PNG base64 on macOS/Windows Tauri', async () => {
      mockCanvasToPng();
      const invoke = vi.fn().mockResolvedValue({ ok: true, status: 'copied' });
      setTauriInvoke(invoke);

      const res = await copyNotebookImage(
        {
          src: 'asset://localhost/foto.jpg',
          vaultPath: 'assets/foto.jpg',
          imgElement: makeLoadedImg(),
        },
        'windows',
      );

      expect(res).toEqual({ ok: true });
      expect(invoke).toHaveBeenCalledTimes(1);
      expect(invoke).toHaveBeenCalledWith(
        'vault_copy_image',
        {
          relPath: 'assets/foto.jpg',
          fallbackPngBase64: expect.stringMatching(/^[A-Za-z0-9+/=]+$/),
        },
        undefined,
      );
    });

    it('invokes vault_copy_image directly on Android without canvas rasterization', async () => {
      const invoke = vi.fn().mockResolvedValue({ ok: true, status: 'copied' });
      setTauriInvoke(invoke);

      const res = await copyNotebookImage(
        {
          src: 'asset://localhost/foto.jpg',
          vaultPath: 'assets/foto.jpg',
        },
        'android',
      );

      expect(res).toEqual({ ok: true });
      expect(invoke).toHaveBeenCalledWith(
        'vault_copy_image',
        { relPath: 'assets/foto.jpg' },
        undefined,
      );
    });

    it('uses WASM readVaultFile bytes and passes Promise<Blob> to ClipboardItem in browser mode', async () => {
      const readVaultFile = vi.fn(() => PNG_HEADER);
      setWasmBridge(readVaultFile);

      const createdItems: Array<Record<string, unknown>> = [];
      class FakeClipboardItem {
        items: Record<string, unknown>;
        constructor(items: Record<string, unknown>) {
          this.items = items;
          createdItems.push(items);
        }
      }
      globalThis.ClipboardItem = FakeClipboardItem as unknown as typeof ClipboardItem;
      const write = vi.fn().mockResolvedValue(undefined);
      Object.defineProperty(navigator, 'clipboard', {
        value: { write },
        configurable: true,
      });

      const res = await copyNotebookImage(
        {
          src: 'blob:demo',
          vaultPath: 'assets/wykres-żółw.png',
        },
        'web',
      );

      expect(res).toEqual({ ok: true });
      expect(readVaultFile).toHaveBeenCalledWith('assets/wykres-żółw.png');
      expect(write).toHaveBeenCalledTimes(1);
      const itemPayload = createdItems[0]?.['image/png'];
      expect(itemPayload).toBeInstanceOf(Promise);
      const resolvedBlob = await (itemPayload as Promise<Blob>);
      expect(resolvedBlob.type).toBe('image/png');
      expect(resolvedBlob.size).toBe(PNG_HEADER.byteLength);
    });

    it('falls back to awaited Blob when ClipboardItem rejects a Promise<Blob>', async () => {
      setWasmBridge(() => PNG_HEADER);

      class FakeClipboardItem {
        items: Record<string, unknown>;
        constructor(items: Record<string, unknown>) {
          this.items = items;
        }
      }
      globalThis.ClipboardItem = FakeClipboardItem as unknown as typeof ClipboardItem;
      const write = vi
        .fn()
        .mockRejectedValueOnce(new TypeError('Promise<Blob> unsupported'))
        .mockResolvedValueOnce(undefined);
      Object.defineProperty(navigator, 'clipboard', {
        value: { write },
        configurable: true,
      });

      const res = await copyNotebookImage(
        { src: 'blob:demo', vaultPath: 'assets/diagram.png' },
        'web',
      );

      expect(res).toEqual({ ok: true });
      expect(write).toHaveBeenCalledTimes(2);
      const secondCallArg = write.mock.calls[1]?.[0]?.[0] as FakeClipboardItem;
      expect(secondCallArg.items['image/png']).toBeInstanceOf(Blob);
    });
  });

  describe('shareNotebookImage', () => {
    it('invokes vault_share_image on Android Tauri', async () => {
      const invoke = vi.fn().mockResolvedValue({ ok: true, status: 'shared' });
      setTauriInvoke(invoke);

      const res = await shareNotebookImage(
        { src: 'asset://localhost/zdj.jpg', vaultPath: 'assets/zdjęcie.jpg' },
        { chooserTitle: 'Udostępnij', platform: 'android' },
      );

      expect(res).toEqual({ ok: true });
      expect(invoke).toHaveBeenCalledWith(
        'vault_share_image',
        {
          relPath: 'assets/zdjęcie.jpg',
          title: 'zdjęcie.jpg',
          chooserTitle: 'Udostępnij',
        },
        undefined,
      );
    });

    it('shares original lossless bytes via Web Share API Level 2 and treats AbortError as cancelled', async () => {
      setWasmBridge(() => JPEG_BYTES);
      const canShare = vi.fn(() => true);
      const share = vi.fn().mockResolvedValueOnce(undefined);
      Object.defineProperty(navigator, 'canShare', { value: canShare, configurable: true });
      Object.defineProperty(navigator, 'share', { value: share, configurable: true });

      const okRes = await shareNotebookImage(
        { src: 'blob:1', vaultPath: 'assets/widok-góry.jpg' },
        { platform: 'web' },
      );
      expect(okRes).toEqual({ ok: true });
      const sharedArg = share.mock.calls[0]?.[0] as { files: File[]; title: string };
      expect(sharedArg.title).toBe('widok-góry.jpg');
      expect(sharedArg.files[0]?.name).toBe('widok-góry.jpg');
      expect(sharedArg.files[0]?.type).toBe('image/jpeg');

      // Cancelling the share sheet must not be reported as an error.
      share.mockRejectedValueOnce(new DOMException('User cancelled', 'AbortError'));
      const cancelRes = await shareNotebookImage(
        { src: 'blob:1', vaultPath: 'assets/widok-góry.jpg' },
        { platform: 'web' },
      );
      expect(cancelRes).toEqual({ ok: true, cancelled: true });
    });

    it('falls back to browser download when Web Share API is unavailable', async () => {
      setWasmBridge(() => JPEG_BYTES);
      URL.createObjectURL = vi.fn(() => 'blob:download-1');
      URL.revokeObjectURL = vi.fn();
      const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});

      const res = await shareNotebookImage(
        { src: 'blob:1', vaultPath: 'assets/widok-góry.jpg' },
        { platform: 'web' },
      );

      expect(res).toEqual({ ok: true });
      expect(clickSpy).toHaveBeenCalledTimes(1);
    });
  });

  describe('saveNotebookImageCopy & revealNotebookImage', () => {
    it('invokes native Save As dialog and handles cancellation on desktop Tauri', async () => {
      const invoke = vi
        .fn()
        .mockResolvedValueOnce({ ok: true, cancelled: false, savedPath: '/tmp/kopia.jpg' })
        .mockResolvedValueOnce({ ok: false, cancelled: true });
      setTauriInvoke(invoke);

      const saved = await saveNotebookImageCopy(
        { src: 'asset://localhost/a.jpg', vaultPath: 'assets/a.jpg' },
        { dialogTitle: 'Zapisz kopię…', platform: 'linux' },
      );
      expect(saved).toEqual({ ok: true, savedPath: '/tmp/kopia.jpg' });

      const cancelled = await saveNotebookImageCopy(
        { src: 'asset://localhost/a.jpg', vaultPath: 'assets/a.jpg' },
        { platform: 'linux' },
      );
      expect(cancelled).toEqual({ ok: false, cancelled: true });
    });

    it('invokes vault_reveal_image only on desktop Tauri with a vaultPath', async () => {
      const invoke = vi.fn().mockResolvedValue(true);
      setTauriInvoke(invoke);

      expect(
        await revealNotebookImage({ src: 'asset://1', vaultPath: 'assets/a.png' }, 'linux'),
      ).toBe(true);
      expect(invoke).toHaveBeenCalledWith(
        'vault_reveal_image',
        { relPath: 'assets/a.png' },
        undefined,
      );

      invoke.mockClear();
      expect(
        await revealNotebookImage({ src: 'asset://1', vaultPath: 'assets/a.png' }, 'android'),
      ).toBe(false);
      expect(invoke).not.toHaveBeenCalled();
    });
  });
});
