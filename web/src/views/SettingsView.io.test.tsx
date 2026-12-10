import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type IoFormatEntry,
  type IoFormatsResult,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const RUST_EXPORT_FORMATS: IoFormatEntry[] = [
  {
    id: 'markdown-zip',
    name: 'Markdown (ZIP)',
    extensions: ['*.zip'],
    description: 'Export notebook to Markdown (ZIP)',
  },
  {
    id: 'obsidian-zip',
    name: 'Obsidian (ZIP)',
    extensions: ['*.zip'],
    description: 'Export notebook to Obsidian (ZIP)',
  },
  {
    id: 'logseq-zip',
    name: 'Logseq (ZIP)',
    extensions: ['*.zip'],
    description: 'Export notebook to Logseq (ZIP)',
  },
  {
    id: 'pdf',
    name: 'PDF',
    extensions: ['*.pdf'],
    description: 'Export notebook to PDF',
  },
  {
    id: 'docx',
    name: 'Word (DOCX)',
    extensions: ['*.docx'],
    description: 'Export notebook to Word (DOCX)',
  },
  {
    id: 'pandoc',
    name: 'Pandoc Markdown',
    extensions: ['*.md'],
    description: 'Export notebook to Pandoc Markdown',
  },
];

const RUST_IMPORT_FORMATS: IoFormatEntry[] = [
  {
    id: 'obsidian',
    name: 'Obsidian',
    extensions: ['*.md', '*.zip'],
    description: 'Import notes from Obsidian',
  },
  {
    id: 'logseq',
    name: 'Logseq',
    extensions: ['*.md'],
    description: 'Import notes from Logseq',
  },
  {
    id: 'csv',
    name: 'CSV',
    extensions: ['*.csv', '*.tsv'],
    description: 'Import notes from CSV',
  },
];

function rustFormatsPayload(): IoFormatsResult {
  return {
    importFormats: RUST_IMPORT_FORMATS.map((f) => ({ ...f, extensions: [...f.extensions] })),
    exportFormats: RUST_EXPORT_FORMATS.map((f) => ({ ...f, extensions: [...f.extensions] })),
  };
}

function createRustIoTransport(options: {
  exportPlanCalls: Array<RpcParams<'io.exportPlan'>>;
  failExportPlan?: boolean;
  onIoFormatsCall?: () => Promise<IoFormatsResult>;
}): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'io.formats') {
        if (options.onIoFormatsCall) {
          return (await options.onIoFormatsCall()) as RpcResult<M>;
        }
        return rustFormatsPayload() as RpcResult<M>;
      }
      if (method === 'io.exportPlan') {
        const p = params as RpcParams<'io.exportPlan'>;
        options.exportPlanCalls.push(p);
        if (options.failExportPlan) {
          throw new RpcCallError('Simulated export plan failure', 'internal_error');
        }
        const match = RUST_EXPORT_FORMATS.find((f) => f.id === p.format);
        if (!match) {
          // Mirrors rust/crates/brulion-app-shell/src/views.rs:1268
          throw new RpcCallError(`Unknown export format: ${p.format}`, 'invalid_params');
        }
        const ext = match.extensions[0]?.replace(/^\*/, '') ?? '.zip';
        return {
          fileCount: p.scope === 'page' ? 1 : 4,
          previewPath: `Brulion-2026-12-10${ext}`,
          summary: `${match.name} (${p.scope ?? 'vault'})`,
        } as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

async function openSettingsIoSection() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Settings' }),
  );
  const settings = await screen.findByTestId('settings-view');
  fireEvent.click(within(settings).getByRole('button', { name: 'Import / Export' }));
  return within(settings).findByTestId('settings-io-section');
}

describe('SettingsView Import / Export format initialization (regression B2)', () => {
  beforeEach(() => {
    localStorage.clear();
    Object.defineProperty(window, 'innerWidth', {
      writable: true,
      configurable: true,
      value: 1280,
    });
    window.dispatchEvent(new Event('resize'));
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.setState({
      client: null,
      ready: false,
      ioFormats: null,
      ioCapabilities: null,
      ioExportPlan: null,
      toasts: [],
    });
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('uses the first real Rust exporter ID (markdown-zip) and never sends unknown "markdown" to io.exportPlan', async () => {
    const unhandledRejections: unknown[] = [];
    const onUnhandledRejection = (reason: unknown) => {
      unhandledRejections.push(reason);
    };
    process.on('unhandledRejection', onUnhandledRejection);

    try {
      const exportPlanCalls: Array<RpcParams<'io.exportPlan'>> = [];
      const client = new BrulionClient(createRustIoTransport({ exportPlanCalls }));
      render(<App client={client} />);

      const ioSection = await openSettingsIoSection();
      const preview = await within(ioSection).findByTestId('io-export-plan-preview');

      expect(preview).toHaveTextContent('Markdown (ZIP)');
      expect(preview).toHaveTextContent('Brulion-2026-12-10.zip');
      expect(exportPlanCalls.length).toBeGreaterThan(0);
      expect(exportPlanCalls.every((c) => c.format !== 'markdown')).toBe(true);
      expect(exportPlanCalls[0]?.format).toBe('markdown-zip');
      expect(within(ioSection).queryByTestId('io-export-plan-error')).not.toBeInTheDocument();

      // Switching to another real backend exporter updates the preview cleanly
      fireEvent.click(within(ioSection).getByRole('button', { name: 'PDF' }));
      await waitFor(() => {
        expect(within(ioSection).getByTestId('io-export-plan-preview')).toHaveTextContent(
          'Brulion-2026-12-10.pdf',
        );
      });
      expect(exportPlanCalls.some((c) => c.format === 'pdf')).toBe(true);
      expect(unhandledRejections).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandledRejection);
    }
  });

  it('waits until ioFormats loads before calling io.exportPlan and syncs to the first backend format', async () => {
    const exportPlanCalls: Array<RpcParams<'io.exportPlan'>> = [];
    let formatsCallCount = 0;
    let resolveDeferredFormats: ((res: IoFormatsResult) => void) | null = null;

    const client = new BrulionClient(
      createRustIoTransport({
        exportPlanCalls,
        onIoFormatsCall: () => {
          formatsCallCount += 1;
          if (formatsCallCount === 1) {
            return Promise.resolve(rustFormatsPayload());
          }
          return new Promise<IoFormatsResult>((resolve) => {
            resolveDeferredFormats = resolve;
          });
        },
      }),
    );
    render(<App client={client} />);

    // Wait for bootstrap, then clear ioFormats before opening Settings -> Import / Export
    await screen.findByTestId('journal-view');
    act(() => {
      useAppStore.setState({ ioFormats: null, ioExportPlan: null });
    });

    const ioSection = await openSettingsIoSection();
    expect(exportPlanCalls).toHaveLength(0);
    expect(within(ioSection).queryByTestId('io-export-plan-preview')).not.toBeInTheDocument();

    // Once ioFormats finishes loading, exportFormat syncs to 'markdown-zip' and loads the preview
    act(() => {
      resolveDeferredFormats?.(rustFormatsPayload());
    });

    const preview = await within(ioSection).findByTestId('io-export-plan-preview');
    expect(preview).toHaveTextContent('Markdown (ZIP)');
    expect(exportPlanCalls.map((c) => c.format)).toEqual(['markdown-zip']);
  });

  it('catches unexpected io.exportPlan rejections instead of leaking an unhandled rejection', async () => {
    const unhandledRejections: unknown[] = [];
    const onUnhandledRejection = (reason: unknown) => {
      unhandledRejections.push(reason);
    };
    process.on('unhandledRejection', onUnhandledRejection);

    try {
      const exportPlanCalls: Array<RpcParams<'io.exportPlan'>> = [];
      const client = new BrulionClient(
        createRustIoTransport({ exportPlanCalls, failExportPlan: true }),
      );
      render(<App client={client} />);

      const ioSection = await openSettingsIoSection();
      const errBanner = await within(ioSection).findByTestId('io-export-plan-error');
      expect(errBanner).toHaveTextContent('Simulated export plan failure');
      expect(exportPlanCalls[0]?.format).toBe('markdown-zip');
      expect(unhandledRejections).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandledRejection);
    }
  });
});
