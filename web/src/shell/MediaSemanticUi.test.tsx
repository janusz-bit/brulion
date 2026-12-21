import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { resetEmbeddedMediaSupport } from '@/shell/MediaEmbedTiles';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createTauriMockTransport(platform: PlatformKind = 'linux'): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
          vaultPath: '/home/jan/Brulion',
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function installMockTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      return cbId++;
    }
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return invoke;
}

async function openAttachmentsView() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
  );
  return screen.findByTestId('attachments-view');
}

async function openSearchView() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Szukaj' }),
  );
  return screen.findByTestId('search-view');
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
  resetEmbeddedMediaSupport();
});

describe('Wave 12C: PDF Inspector, Media #t=, Web Picture, DocScan & Hybrid Semantic Search UI', () => {
  it('inspects PDF outline & annotations, jumps to outline pages, and appends a new annotation', async () => {
    const annotations = [
      {
        page: 1,
        index: 0,
        kind: 'Text',
        text: 'Sprawdzić kontrast tła',
        author: 'Anna',
        left: 0.1,
        top: 0.1,
        width: 0.1,
        height: 0.04,
      },
    ];

    const invoke = installMockTauriInvoke((cmd, args) => {
      if (cmd === 'pdf_inspect') {
        return {
          path: String(args.relativePath ?? 'assets/brulion-nocny2-spec.pdf'),
          sizeBytes: 245760,
          outline: [
            { title: 'Wprowadzenie', level: 0, page: 1, top: 0.0 },
            { title: 'Paleta Nocny 2', level: 1, page: 5, top: 0.25 },
          ],
          annotations: [...annotations],
        };
      }
      if (cmd === 'pdf_add_annotation') {
        annotations.push({
          page: Number(args.page ?? 1),
          index: annotations.length,
          kind: 'Text',
          text: String(args.text ?? ''),
          author: String(args.author ?? ''),
          left: 0.08,
          top: 0.08,
          width: 0.04,
          height: 0.04,
        });
        return { ok: true, annotationsCount: annotations.length };
      }
      return undefined;
    });

    const client = new BrulionClient(createTauriMockTransport());
    render(<App client={client} />);
    const view = await openAttachmentsView();

    const pdfCard = within(view).getByTestId('attachment-card-att-redesign-spec-pdf');
    fireEvent.click(within(pdfCard).getByRole('button', { name: 'brulion-nocny2-spec.pdf' }));

    const drawer = await within(view).findByTestId('attachment-preview-drawer');
    const inspector = await within(drawer).findByTestId('pdf-inspector-panel');

    const outlineList = await within(inspector).findByTestId('pdf-outline-list');
    expect(within(outlineList).getByText('Wprowadzenie')).toBeInTheDocument();
    expect(within(outlineList).getByText('Paleta Nocny 2')).toBeInTheDocument();

    // Clicking an outline item jumps the PDF page indicator to page 5
    fireEvent.click(within(outlineList).getByRole('button', { name: /Paleta Nocny 2/ }));
    expect(within(drawer).getByTestId('attachment-pdf-page-indicator')).toHaveTextContent(
      'Strona 5 z 12',
    );

    // Existing annotation is displayed
    expect(within(inspector).getByText('Sprawdzić kontrast tła')).toBeInTheDocument();

    // Add a new PDF annotation on page 5
    fireEvent.change(within(inspector).getByTestId('pdf-ann-text-input'), {
      target: { value: 'Zatwierdzone na stronie 5' },
    });
    fireEvent.click(within(inspector).getByTestId('pdf-ann-submit-btn'));

    await within(inspector).findByText('Zatwierdzone na stronie 5');
    expect(within(inspector).getByTestId('pdf-ann-feedback')).toHaveTextContent('łącznie: 2');
    expect(invoke).toHaveBeenCalledWith(
      'pdf_add_annotation',
      expect.objectContaining({
        page: 5,
        text: 'Zatwierdzone na stronie 5',
      }),
      undefined,
    );
  });

  it('captures #t= timestamps and saves transcripts from the Audio Media Player bar', async () => {
    const invoke = installMockTauriInvoke((cmd, args) => {
      if (cmd === 'media_inspect') {
        const frag = String(args.fragment ?? '');
        if (frag.includes('1:23')) {
          return {
            path: String(args.relativePath ?? ''),
            kind: 'audio',
            startSeconds: 83,
            formattedTime: '1:23',
            markdownSnippet: `![[${String(args.relativePath ?? '')}#t=83]]`,
          };
        }
        return {
          path: String(args.relativePath ?? ''),
          kind: 'audio',
          formattedTime: '0:00',
          markdownSnippet: `![[${String(args.relativePath ?? '')}]]`,
        };
      }
      if (cmd === 'media_save_transcript') {
        return { ok: true, pageId: String(args.pageId ?? 'journals/2026-12-07.md') };
      }
      return undefined;
    });
    // The app's WebView has a media backend: it plays PCM in a WAV file (jsdom's own answer is
    // "" to everything, which is a WebView that gets no player — MediaPlayersGuard.test.tsx).
    resetEmbeddedMediaSupport();
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((type: string) =>
      type === 'audio/wav' ? 'maybe' : '',
    );

    const client = new BrulionClient(createTauriMockTransport());
    render(<App client={client} />);
    const view = await openAttachmentsView();

    const audioCard = within(view).getByTestId('attachment-card-att-voice-standup');
    fireEvent.click(within(audioCard).getByRole('button', { name: 'notatka-glosowa-2026-12-07.m4a' }));

    const drawer = await within(view).findByTestId('attachment-preview-drawer');
    const mediaPanel = await within(drawer).findByTestId('media-player-panel');
    expect(within(mediaPanel).getByTestId('media-audio-player')).toBeInTheDocument();

    // Enter a #t=1:23 fragment and capture timestamp
    fireEvent.change(within(mediaPanel).getByTestId('media-fragment-input'), {
      target: { value: '#t=1:23' },
    });
    await waitFor(() => {
      expect(within(mediaPanel).getByTestId('media-markdown-snippet')).toHaveTextContent('#t=83');
    });
    expect(within(mediaPanel).getByTestId('media-formatted-time')).toHaveTextContent('1:23');

    fireEvent.click(within(mediaPanel).getByTestId('media-capture-time-btn'));
    await within(mediaPanel).findByTestId('media-copied-feedback');

    // Save a formatted transcript block into the target note
    fireEvent.change(within(mediaPanel).getByTestId('media-transcript-text-input'), {
      target: { value: 'Podsumowanie spotkania o wyszukiwaniu semantycznym.' },
    });
    fireEvent.click(within(mediaPanel).getByTestId('media-transcript-submit-btn'));

    const feedback = await within(mediaPanel).findByTestId('media-transcript-feedback');
    expect(feedback).toHaveTextContent('Zapisano transkrypcję');
    expect(invoke).toHaveBeenCalledWith(
      'media_save_transcript',
      expect.objectContaining({
        transcriptText: 'Podsumowanie spotkania o wyszukiwaniu semantycznym.',
        timestampSeconds: 83,
      }),
      undefined,
    );
  });

  it('downloads a Web Picture to assets/ and scans JPEG pages to a multi-page PDF', async () => {
    const invoke = installMockTauriInvoke((cmd, args) => {
      if (cmd === 'webpicture_download') {
        return {
          ok: true,
          savedPath: 'assets/architecture.png',
          sizeBytes: 18432,
          mimeType: 'image/png',
          markdownEmbed: '![[assets/architecture.png]]',
        };
      }
      if (cmd === 'plugin:dialog|open') {
        return ['/tmp/scan-p1.jpg', '/tmp/scan-p2.jpg'];
      }
      if (cmd === 'docscan_to_pdf') {
        const pages = Array.isArray(args.sourceImagePaths) ? args.sourceImagePaths.length : 0;
        return {
          ok: true,
          savedPath: 'assets/Faktura.pdf',
          pageCount: pages,
          sizeBytes: 94200,
          markdownEmbed: '![[assets/Faktura.pdf]]',
        };
      }
      return undefined;
    });

    const client = new BrulionClient(createTauriMockTransport());
    render(<App client={client} />);
    const view = await openAttachmentsView();

    // 1. Download Web Picture panel
    fireEvent.click(within(view).getByTestId('attachments-webpicture-btn'));
    const webPanel = await within(view).findByTestId('attachments-webpicture-panel');
    fireEvent.change(within(webPanel).getByTestId('attachments-webpicture-url-input'), {
      target: { value: 'https://example.com/architecture.png' },
    });
    fireEvent.click(within(webPanel).getByTestId('attachments-webpicture-submit'));

    const webFeedback = await within(webPanel).findByTestId('attachments-webpicture-feedback');
    expect(webFeedback).toHaveTextContent('![[assets/architecture.png]]');
    expect(invoke).toHaveBeenCalledWith(
      'webpicture_download',
      { url: 'https://example.com/architecture.png' },
      undefined,
    );

    // 2. Scan Document to PDF panel
    fireEvent.click(within(view).getByTestId('attachments-docscan-btn'));
    const scanPanel = await within(view).findByTestId('attachments-docscan-panel');
    fireEvent.click(within(scanPanel).getByTestId('attachments-docscan-pick-btn'));

    await waitFor(() => {
      expect(within(scanPanel).getByTestId('attachments-docscan-paths-input')).toHaveValue(
        '/tmp/scan-p1.jpg\n/tmp/scan-p2.jpg',
      );
    });

    fireEvent.change(within(scanPanel).getByTestId('attachments-docscan-output-input'), {
      target: { value: 'Faktura' },
    });
    fireEvent.click(within(scanPanel).getByTestId('attachments-docscan-submit'));

    const scanFeedback = await within(scanPanel).findByTestId('attachments-docscan-feedback');
    expect(scanFeedback).toHaveTextContent('2 str.');
    expect(scanFeedback).toHaveTextContent('![[assets/Faktura.pdf]]');
    expect(invoke).toHaveBeenCalledWith(
      'docscan_to_pdf',
      {
        sourceImagePaths: ['/tmp/scan-p1.jpg', '/tmp/scan-p2.jpg'],
        outputName: 'Faktura',
      },
      undefined,
    );
  });

  it('switches SearchView to Hybrid Semantic mode, reindexes the vault, and opens a semantic hit', async () => {
    let indexedNotes = 3;
    let indexedChunks = 8;

    const invoke = installMockTauriInvoke((cmd, args) => {
      if (cmd === 'semantic_status') {
        return {
          indexedNotes,
          indexedChunks,
          lastIndexedAt: '2026-12-08 02:30:00',
          vectorDim: 256,
          available: true,
        };
      }
      if (cmd === 'semantic_reindex') {
        indexedNotes = 5;
        indexedChunks = 16;
        return {
          ok: true,
          indexedNotes,
          indexedChunks,
          elapsedMs: 19,
        };
      }
      if (cmd === 'semantic_search') {
        return {
          query: String(args.query ?? ''),
          indexedChunks,
          hits: [
            {
              pageId: 'page-tauri',
              path: 'pages/Architektura Tauri.md',
              title: 'Architektura Tauri',
              snippet: 'Lokalny indeks wektorowy i hybrydowe wyszukiwanie w Rust.',
              score: 0.92,
              semanticScore: 0.88,
              lexicalScore: 0.96,
            },
          ],
        };
      }
      return undefined;
    });

    const client = new BrulionClient(createTauriMockTransport());
    render(<App client={client} />);
    const searchView = await openSearchView();

    // Semantic index badge shows initial status once async semantic_status resolves
    await waitFor(() => {
      expect(within(searchView).getByTestId('search-semantic-status-badge')).toHaveTextContent(
        'Indeks: 8 fragmentów (3 notatki)',
      );
    });

    // Trigger reindex and verify badge updates
    fireEvent.click(within(searchView).getByTestId('search-semantic-reindex-btn'));
    const reindexFeedback = await within(searchView).findByTestId('search-semantic-reindex-feedback');
    expect(reindexFeedback).toHaveTextContent('Zaindeksowano: 5 notatek (16 fragmentów) w 19 ms.');
    await waitFor(() => {
      expect(within(searchView).getByTestId('search-semantic-status-badge')).toHaveTextContent(
        'Indeks: 16 fragmentów (5 notatek)',
      );
    });

    // Switch mode toggle to Hybrid Semantic
    const toggle = within(searchView).getByTestId('search-mode-toggle');
    fireEvent.click(within(toggle).getByRole('tab', { name: 'Hybrydowe semantyczne' }));

    // Type a semantic query and verify hybrid hit with score renders
    const searchInput = within(searchView).getByLabelText('Szukaj w notatkach, zadaniach i tagach…');
    fireEvent.change(searchInput, { target: { value: 'indeks wektorowy rust' } });

    const hybridList = await within(searchView).findByTestId('search-hybrid-results');
    const hitBtn = within(hybridList).getByTestId('semantic-hit-page-tauri');
    expect(hitBtn).toHaveTextContent('Architektura Tauri');
    expect(hitBtn).toHaveTextContent('Wynik 92%');
    expect(hitBtn).toHaveTextContent('Semant.: 88% · Leksyk.: 96%');
    expect(invoke).toHaveBeenCalledWith(
      'semantic_search',
      { query: 'indeks wektorowy rust', limit: 20 },
      undefined,
    );

    // Clicking the semantic hit opens the target note in PageView
    fireEvent.click(hitBtn);
    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByLabelText('Tytuł strony')).toHaveValue('Architektura Tauri');
  });
});
