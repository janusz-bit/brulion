import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { mockAppSettings } from '@/rpc/transports/mock/theme';
import { parseStandaloneWebBookmark } from './webLinkPreview';
import { WebLinkPreviewCard } from './WebLinkPreviewCard';

const invokeMock = vi.fn();
const convertFileSrcMock = vi.fn((path: string) => `asset://localhost/${encodeURIComponent(path)}`);

vi.mock('@tauri-apps/api/core', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@tauri-apps/api/core')>();
  return {
    ...actual,
    invoke: (...args: unknown[]) => invokeMock(...args),
    convertFileSrc: (path: string) => convertFileSrcMock(path),
  };
});

class MockIntersectionObserver {
  private readonly cb: IntersectionObserverCallback;
  static instances: MockIntersectionObserver[] = [];

  constructor(cb: IntersectionObserverCallback) {
    this.cb = cb;
    MockIntersectionObserver.instances.push(this);
  }

  observe = vi.fn();
  unobserve = vi.fn();
  disconnect = vi.fn();
  takeRecords = vi.fn(() => []);
  root = null;
  rootMargin = '';
  thresholds = [];

  trigger(isIntersecting: boolean) {
    this.cb([{ isIntersecting } as IntersectionObserverEntry], this as unknown as IntersectionObserver);
  }
}

const initialState = useAppStore.getState();

function setTauriWindow(enabled: boolean) {
  const win = window as unknown as Record<string, unknown>;
  if (enabled) {
    win.__TAURI_INTERNALS__ = {
      invoke: invokeMock,
      convertFileSrc: convertFileSrcMock,
    };
  } else {
    delete win.__TAURI_INTERNALS__;
  }
}

describe('WebLinkPreviewCard', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    convertFileSrcMock.mockClear();
    MockIntersectionObserver.instances = [];
    vi.stubGlobal('IntersectionObserver', MockIntersectionObserver);
    setTauriWindow(true);
    useAppStore.setState({
      ...initialState,
      language: 'en',
      settings: mockAppSettings({ language: 'en', autoLoadLinkPreviews: false }),
      lockStatus: { ...initialState.lockStatus, locked: false },
      activeDestination: 'page',
      activePage: {
        id: 'notes/Links.md',
        title: 'Links',
        content: '',
        blocks: [],
        tags: [],
        properties: [],
        favorite: false,
        folderId: 'notes',
        folderName: 'notes',
        mode: 'outline',
        updatedAt: '2026-12-30T18:00:00Z',
        encrypted: false,
        unlocked: true,
      },
    });
  });

  afterEach(() => {
    cleanup();
    setTauriWindow(false);
    vi.unstubAllGlobals();
    useAppStore.setState(initialState, true);
  });

  it('defaults off with zero automatic network fetches and loads only when clicked', async () => {
    const bookmark = parseStandaloneWebBookmark('https://example.org/artykul')!;
    invokeMock.mockResolvedValue({
      ok: true,
      fromCache: true,
      url: 'https://example.org/artykul',
      title: 'Artykuł — ąćęłńóśźż',
      description: 'Opis z polskimi znakami.',
      siteName: 'Przykład',
      imageUrl: 'https://example.org/remote-untrusted.jpg',
      thumbnailPath: '/cache/link-previews/thumbs/abc.jpg',
    });

    render(<WebLinkPreviewCard bookmark={bookmark} />);
    const card = screen.getByTestId('web-link-preview-card');
    expect(card).toHaveAttribute('data-status', 'idle');
    expect(invokeMock).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('web-link-preview-load-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-status', 'loaded');
    });
    expect(invokeMock).toHaveBeenCalledWith(
      'link_preview_fetch',
      expect.objectContaining({
        url: 'https://example.org/artykul',
        allowNetwork: true,
        isAuto: false,
        pagePath: 'notes/Links.md',
      }),
      undefined,
    );
    expect(screen.getByTestId('web-link-preview-title')).toHaveTextContent('Artykuł — ąćęłńóśźż');
    expect(screen.getByTestId('web-link-preview-desc')).toHaveTextContent(
      'Opis z polskimi znakami.',
    );
    // Uses convertFileSrc local cached thumbnail, NEVER the raw remote imageUrl.
    const thumb = screen.getByTestId('web-link-preview-thumb');
    expect(thumb.getAttribute('src')).toContain('asset://localhost/');
    expect(thumb.getAttribute('src')).not.toContain('remote-untrusted.jpg');

    // Collapses cleanly back to offline card.
    fireEvent.click(screen.getByTestId('web-link-preview-hide-btn'));
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-status', 'idle');
  });

  it('auto-loads lazily via IntersectionObserver when autoLoadLinkPreviews is enabled', async () => {
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadLinkPreviews: true }),
    });
    const bookmark = parseStandaloneWebBookmark('https://example.org/lazy')!;
    invokeMock.mockResolvedValue({
      ok: true,
      fromCache: false,
      url: 'https://example.org/lazy',
      title: 'Lazy Page',
      siteName: 'Example Org',
    });

    render(<WebLinkPreviewCard bookmark={bookmark} />);
    expect(invokeMock).not.toHaveBeenCalled();
    expect(MockIntersectionObserver.instances.length).toBeGreaterThan(0);

    await act(async () => {
      MockIntersectionObserver.instances[0]!.trigger(true);
    });

    await waitFor(() => {
      expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-status', 'loaded');
    });
    expect(invokeMock).toHaveBeenCalledWith(
      'link_preview_fetch',
      expect.objectContaining({
        url: 'https://example.org/lazy',
        isAuto: true,
      }),
      undefined,
    );
  });

  it('refuses private/loopback URLs even when autoLoadLinkPreviews is enabled', () => {
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadLinkPreviews: true }),
    });
    const bookmark = parseStandaloneWebBookmark('http://127.0.0.1:9999/secret')!;

    render(<WebLinkPreviewCard bookmark={bookmark} />);
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-status', 'blocked');
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-error', 'private_host');
    expect(screen.getByTestId('web-link-preview-blocked')).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('refuses auto-loading while App Lock is active or inside locked .mdenc notes', () => {
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadLinkPreviews: true }),
      lockStatus: { ...initialState.lockStatus, locked: true },
    });
    const bookmark = parseStandaloneWebBookmark('https://example.org/secret-note-link')!;

    render(<WebLinkPreviewCard bookmark={bookmark} />);
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-status', 'blocked');
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-error', 'locked');
    expect(invokeMock).not.toHaveBeenCalled();

    cleanup();
    useAppStore.setState({
      lockStatus: { ...initialState.lockStatus, locked: false },
      activeDestination: 'page',
      activePage: {
        id: 'Secret.mdenc',
        title: 'Secret',
        content: '',
        blocks: [],
        tags: [],
        properties: [],
        favorite: false,
        folderId: '',
        folderName: '',
        mode: 'outline',
        updatedAt: '2026-12-30T18:00:00Z',
        encrypted: true,
        unlocked: false,
      },
    });
    render(<WebLinkPreviewCard bookmark={bookmark} />);
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-status', 'blocked');
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute('data-error', 'note_locked');
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('reports an honest unsupported fallback in the browser WASM edition', async () => {
    setTauriWindow(false);
    const bookmark = parseStandaloneWebBookmark('https://example.org/browser')!;

    render(<WebLinkPreviewCard bookmark={bookmark} />);
    fireEvent.click(screen.getByTestId('web-link-preview-load-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute(
        'data-status',
        'unsupported',
      );
    });
    expect(screen.getByTestId('web-link-preview-card')).toHaveAttribute(
      'data-error',
      'browser_unsupported',
    );
    expect(screen.getByTestId('web-link-preview-unsupported')).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('renders Save offline button on public unblocked links and invokes onSaveOffline', () => {
    const onSaveOffline = vi.fn();
    const bookmark = parseStandaloneWebBookmark('https://example.org/article')!;

    render(<WebLinkPreviewCard bookmark={bookmark} onSaveOffline={onSaveOffline} />);
    const btn = screen.getByTestId('web-link-preview-save-offline');
    fireEvent.click(btn);
    expect(onSaveOffline).toHaveBeenCalledTimes(1);
  });

  it('hides Save offline button for private hosts and while App Lock is active', () => {
    const onSaveOffline = vi.fn();
    const privateBookmark = parseStandaloneWebBookmark('http://127.0.0.1:8080/internal')!;
    render(<WebLinkPreviewCard bookmark={privateBookmark} onSaveOffline={onSaveOffline} />);
    expect(screen.queryByTestId('web-link-preview-save-offline')).not.toBeInTheDocument();

    cleanup();
    useAppStore.setState({
      lockStatus: { ...initialState.lockStatus, locked: true },
    });
    const publicBookmark = parseStandaloneWebBookmark('https://example.org/locked-note')!;
    render(<WebLinkPreviewCard bookmark={publicBookmark} onSaveOffline={onSaveOffline} />);
    expect(screen.queryByTestId('web-link-preview-save-offline')).not.toBeInTheDocument();
  });
});
