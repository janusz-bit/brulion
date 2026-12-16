import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type AttachmentItem } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { findVaultAttachment, resolveNoteAssetUrl } from './assetUrls';

const SAMPLE_ATTACHMENTS: AttachmentItem[] = [
  {
    id: 'att-img',
    path: 'assets/IMG-20261120-WA0001.jpg',
    name: 'IMG-20261120-WA0001.jpg',
    kind: 'image',
    sizeBytes: 120_000,
    updatedAt: '2026-11-20',
    referencedBy: [],
  },
  {
    id: 'att-pdf',
    path: 'assets/Trilium/podrecznik.pdf',
    name: 'podrecznik.pdf',
    kind: 'pdf',
    sizeBytes: 420_000,
    updatedAt: '2026-10-01',
    referencedBy: [],
  },
  {
    id: 'att-svg',
    path: 'assets/Rysunek 2026-11-21 17.58.svg',
    name: 'Rysunek 2026-11-21 17.58.svg',
    kind: 'image',
    sizeBytes: 9_800,
    updatedAt: '2026-11-21',
    referencedBy: [],
  },
  {
    id: 'att-preview',
    path: 'assets/preview.png',
    name: 'preview.png',
    kind: 'image',
    sizeBytes: 512,
    updatedAt: '2026-11-22',
    referencedBy: [],
    previewUrl: 'data:image/png;base64,iVBORw0KGgo=',
  },
];

afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  useAppStore.getState().dispose();
});

describe('assetUrls & non-note followLink routing', () => {
  it('matches bare filenames, vault-relative paths, nested assets, and case-insensitive names', () => {
    expect(findVaultAttachment('IMG-20261120-WA0001.jpg', SAMPLE_ATTACHMENTS)?.path).toBe(
      'assets/IMG-20261120-WA0001.jpg',
    );
    expect(findVaultAttachment('./assets/Trilium/podrecznik.pdf', SAMPLE_ATTACHMENTS)?.path).toBe(
      'assets/Trilium/podrecznik.pdf',
    );
    expect(findVaultAttachment('PODRECZNIK.PDF', SAMPLE_ATTACHMENTS)?.path).toBe(
      'assets/Trilium/podrecznik.pdf',
    );
    expect(findVaultAttachment('nonexistent.png', SAMPLE_ATTACHMENTS)).toBeNull();
  });

  it('resolves Tauri asset:// URLs via convertFileSrc and preserves external/data URLs', () => {
    expect(resolveNoteAssetUrl('https://example.com/a.png', '/vault', SAMPLE_ATTACHMENTS)).toBe(
      'https://example.com/a.png',
    );
    expect(resolveNoteAssetUrl('preview.png', '/vault', SAMPLE_ATTACHMENTS)).toBe(
      'data:image/png;base64,iVBORw0KGgo=',
    );

    // Non-Tauri web fallback
    expect(resolveNoteAssetUrl('IMG-20261120-WA0001.jpg', '/vault', SAMPLE_ATTACHMENTS)).toBe(
      '/assets/IMG-20261120-WA0001.jpg',
    );

    // Tauri runtime converts vault path + relative asset path via convertFileSrc
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(),
      transformCallback: vi.fn(() => 0),
      convertFileSrc: (filePath: string, protocol = 'asset') =>
        `${protocol}://localhost/${encodeURIComponent(filePath)}`,
    };
    const resolved = resolveNoteAssetUrl(
      'IMG-20261120-WA0001.jpg',
      '/home/demo/Nextcloud/Notatki',
      SAMPLE_ATTACHMENTS,
    );
    expect(resolved).toBe(
      `asset://localhost/${encodeURIComponent('/home/demo/Nextcloud/Notatki/assets/IMG-20261120-WA0001.jpg')}`,
    );
  });

  it('waits for the attachment index before guessing where a bare file name lives', () => {
    const turtle: AttachmentItem = {
      id: 'att-zolw',
      path: 'assets/zdjęcie-żółw.png',
      name: 'zdjęcie-żółw.png',
      kind: 'image',
      sizeBytes: 2048,
      updatedAt: '2026-12-16',
      referencedBy: [],
    };
    const notYet = { attachmentsHydrated: false };
    // Browser (WASM / mock): nothing is known before `attachments.list` has answered.
    expect(resolveNoteAssetUrl('zdjęcie-żółw.png', '/vault', [], notYet)).toBeNull();
    expect(resolveNoteAssetUrl('assets/zdjęcie-żółw.png', '/vault', [], notYet)).toBeNull();
    // Without the option (every other caller) nothing changes.
    expect(resolveNoteAssetUrl('zdjęcie-żółw.png', '/vault', [])).toBe('/zdjęcie-żółw.png');
    expect(resolveNoteAssetUrl('https://example.com/ż.png', '/vault', [], notYet)).toBe(
      'https://example.com/ż.png',
    );
    // Once the index is in, the bare name resolves cleanly.
    expect(resolveNoteAssetUrl('zdjęcie-żółw.png', '/vault', [turtle], notYet)).toBe(
      '/assets/zdjęcie-żółw.png',
    );
    expect(
      resolveNoteAssetUrl('zdjęcie-żółw.png', '/vault', [], { attachmentsHydrated: true }),
    ).toBe('/zdjęcie-żółw.png');

    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(),
      transformCallback: vi.fn(() => 0),
      convertFileSrc: (filePath: string, protocol = 'asset') =>
        `${protocol}://localhost/${encodeURIComponent(filePath)}`,
    };
    const tauriUrl = `asset://localhost/${encodeURIComponent('/vault/assets/zdjęcie-żółw.png')}`;
    // Tauri: a bare name waits too, a path inside the notebook is read from disk right away.
    expect(resolveNoteAssetUrl('zdjęcie-żółw.png', '/vault', [], notYet)).toBeNull();
    expect(resolveNoteAssetUrl('assets/zdjęcie-żółw.png', '/vault', [], notYet)).toBe(tauriUrl);
    expect(resolveNoteAssetUrl('zdjęcie-żółw.png', '/vault', [turtle], notYet)).toBe(tauriUrl);
    expect(
      resolveNoteAssetUrl('zdjęcie-żółw.png', '/vault', [], { attachmentsHydrated: true }),
    ).toBe(`asset://localhost/${encodeURIComponent('/vault/zdjęcie-żółw.png')}`);
  });

  it('routes followLink for .pdf (#page=N), .canvas, and .svg drawings instead of ignoring them', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ attachments: SAMPLE_ATTACHMENTS });

    // 1. PDF wikilink with #page=N opens PDF viewer on the matched attachment and page fragment
    await useAppStore.getState().followLink('podrecznik.pdf#page=4');
    const pdfState = useAppStore.getState();
    expect(pdfState.activeDestination).toBe('pdf');
    const activePdfTab = pdfState.tabs.find((tab) => tab.id === pdfState.activeTabId);
    expect(activePdfTab?.target.filePath).toBe('assets/Trilium/podrecznik.pdf#page=4');

    // 2. Canvas link navigates to canvas view with canvasId
    await useAppStore.getState().followLink('Tablica bez tytułu.canvas');
    const canvasState = useAppStore.getState();
    expect(canvasState.activeDestination).toBe('canvas');
    const activeCanvasTab = canvasState.tabs.find((tab) => tab.id === canvasState.activeTabId);
    expect(activeCanvasTab?.target.canvasId).toBe('Tablica bez tytułu.canvas');

    // 3. Excalidraw SVG drawing opens DrawingBoardModal
    await useAppStore.getState().followLink('Rysunek 2026-11-21 17.58.svg');
    expect(useAppStore.getState().drawingBoardOpen).toBe(true);
    expect(useAppStore.getState().activeDrawingPath).toBe(
      'assets/Rysunek 2026-11-21 17.58.svg',
    );
  });
});
