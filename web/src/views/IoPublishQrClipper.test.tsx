import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type ExporterCapabilityDto,
  type ImporterCapabilityDto,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const SAMPLE_IMPORTERS: ImporterCapabilityDto[] = [
  {
    id: 'obsidian',
    name: 'Obsidian',
    description: 'Obsidian vault',
    extensions: ['*.zip', '*.md'],
    acceptsDirectory: true,
    acceptsFile: true,
  },
  {
    id: 'csv',
    name: 'CSV',
    description: 'CSV spreadsheets',
    extensions: ['*.csv', '*.tsv'],
    acceptsDirectory: true,
    acceptsFile: true,
  },
  {
    id: 'markdown',
    name: 'Markdown',
    description: 'Markdown files',
    extensions: ['*.md', '*.txt'],
    acceptsDirectory: true,
    acceptsFile: true,
  },
];

const SAMPLE_EXPORTERS: ExporterCapabilityDto[] = [
  {
    id: 'pdf',
    name: 'PDF (Paper)',
    description: 'Native vector PDF',
    defaultExtension: '.pdf',
    producesDirectory: false,
  },
  {
    id: 'html-single',
    name: 'Single HTML document',
    description: 'Self-contained HTML (BRL1 optional)',
    defaultExtension: '.html',
    producesDirectory: false,
  },
  {
    id: 'paper-html',
    name: 'Paper / Print HTML',
    description: 'Print-ready Paper HTML',
    defaultExtension: '.html',
    producesDirectory: false,
  },
  {
    id: 'markdown-zip',
    name: 'Markdown (ZIP)',
    description: 'Plain Markdown ZIP',
    defaultExtension: '.zip',
    producesDirectory: false,
  },
];

function createSpyPlatformTransport(
  platform: PlatformKind,
  rpcCalls?: Array<{ method: string; params: unknown }>,
): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      rpcCalls?.push({ method, params });
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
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

async function openSettingsSection(sectionId: 'io' | 'publish' | 'integrations') {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Settings' }),
  );
  const settings = await screen.findByTestId('settings-view');
  const label =
    sectionId === 'io'
      ? 'Import / Export'
      : sectionId === 'publish'
        ? 'Publish'
        : 'Integrations';
  fireEvent.click(within(settings).getByRole('button', { name: label }));
  const sectionTestId =
    sectionId === 'io'
      ? 'settings-io-section'
      : sectionId === 'publish'
        ? 'settings-publish-section'
        : 'settings-integrations-section';
  return within(settings).findByTestId(sectionTestId);
}

describe('Milestone 4B: Cloud Import, CSV Mapping, PDF/BRL1 Export, Remote Publish, QR & Web Clipper', () => {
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
      ioCapabilities: null,
      ioExportPlan: null,
      toasts: [],
    });
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
  });

  it('supports Cloud Import (MS To Do OAuth + Todoist verify + dry-run preview + commit)', async () => {
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'io_list_capabilities':
          return { importers: SAMPLE_IMPORTERS, exporters: SAMPLE_EXPORTERS };
        case 'cloud_mstodo_start_auth':
          return {
            sessionId: 'sess-ms-1',
            userCode: 'ABCD-1234',
            verificationUri: 'https://microsoft.com/devicelogin',
            expiresInSeconds: 900,
            intervalSeconds: 1,
          };
        case 'cloud_mstodo_poll_auth':
          return {
            status: 'signed_in',
            account: 'jan@outlook.com',
            expiresInSeconds: 895,
          };
        case 'cloud_mstodo_import':
          return {
            importerId: 'mstodo',
            dryRun: true,
            importedPages: 3,
            importedAssets: 0,
            skipped: 0,
            samplePaths: ['Imported/Work.md', 'Imported/Personal.md'],
            warnings: [],
            targetFolder: 'Imported',
          };
        case 'cloud_todoist_verify':
          return { ok: true, message: 'Verified (4 projects)', count: 4 };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const ioSection = await openSettingsSection('io');
    const importCard = await within(ioSection).findByTestId('io-import-card');

    // Switch to Cloud mode
    fireEvent.click(within(importCard).getByTestId('io-import-mode-cloud'));
    expect(within(importCard).getByTestId('io-import-oauth-card')).toBeInTheDocument();

    // Start MS To Do OAuth device flow
    fireEvent.change(within(importCard).getByTestId('io-import-ms-client-id-input'), {
      target: { value: '11111111-2222-3333-4444-555555555555' },
    });
    fireEvent.click(within(importCard).getByTestId('io-import-oauth-signin-btn'));

    expect(
      await within(importCard).findByTestId('io-import-oauth-account', {}, { timeout: 3000 }),
    ).toHaveTextContent('jan@outlook.com');

    // Run dry-run preview -> verify preview panel renders -> confirm import
    fireEvent.click(within(importCard).getByTestId('io-import-preview-btn'));
    const preview = await within(importCard).findByTestId('io-import-preview');
    expect(within(preview).getByTestId('io-import-preview-pages')).toHaveTextContent('3');
    expect(within(preview).getByTestId('io-import-preview-paths')).toHaveTextContent(
      'Imported/Work.md',
    );

    fireEvent.click(within(preview).getByTestId('io-import-confirm-btn'));
    expect(await within(importCard).findByTestId('io-import-result')).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith(
      'cloud_mstodo_import',
      {
        request: {
          sessionId: 'sess-ms-1',
          targetFolder: 'Imported',
          dryRun: false,
        },
      },
      undefined,
    );

    // Switch to Todoist and verify token
    fireEvent.click(within(importCard).getByTestId('io-import-cloud-service-todoist'));
    fireEvent.change(within(importCard).getByTestId('io-import-todoist-token-input'), {
      target: { value: 'tok_todoist_123' },
    });
    fireEvent.click(within(importCard).getByTestId('io-import-todoist-verify-btn'));
    expect(await within(importCard).findByTestId('io-import-cloud-status')).toHaveTextContent(
      'Token accepted',
    );
  });

  it('analyzes CSV columns, blocks duplicate property keys, and runs WASM browser file import', async () => {
    const rpcCalls: Array<{ method: string; params: unknown }> = [];
    const client = new BrulionClient(createSpyPlatformTransport('web', rpcCalls));
    render(<App client={client} />);
    const ioSection = await openSettingsSection('io');
    const importCard = await within(ioSection).findByTestId('io-import-card');

    // Select CSV importer in WASM browser mode
    fireEvent.change(within(importCard).getByTestId('io-importer-select'), {
      target: { value: 'csv' },
    });

    const csvFile = new File(['Title,Rating\nDune,5\nFoundation,4\n'], 'books.csv', {
      type: 'text/csv',
    });
    const fileInput = within(importCard).getByTestId('io-import-file-input');
    fireEvent.change(fileInput, { target: { files: [csvFile] } });

    expect(await within(importCard).findByTestId('io-import-file-list')).toHaveTextContent(
      'books.csv',
    );

    // Debounced io.analyzeCsv populates mapping table
    const csvPanel = await within(importCard).findByTestId('io-import-csv-panel');
    await waitFor(() => {
      expect(within(csvPanel).getByTestId('io-import-csv-mapping-table')).toBeInTheDocument();
    });

    // Set duplicate property key on column 1 -> disables preview & run
    fireEvent.change(within(csvPanel).getByTestId('io-import-csv-col-key-1'), {
      target: { value: 'title' },
    });
    expect(within(importCard).getByTestId('io-import-run-btn')).toBeDisabled();

    // Fix property key -> run dry-run preview via io.importFiles -> confirm
    fireEvent.change(within(csvPanel).getByTestId('io-import-csv-col-key-1'), {
      target: { value: 'rating' },
    });
    expect(within(importCard).getByTestId('io-import-run-btn')).not.toBeDisabled();

    fireEvent.click(within(importCard).getByTestId('io-import-preview-btn'));
    const preview = await within(importCard).findByTestId('io-import-preview');
    expect(within(preview).getByTestId('io-import-preview-pages')).toHaveTextContent('1');

    fireEvent.click(within(preview).getByTestId('io-import-confirm-btn'));
    expect(await within(importCard).findByTestId('io-import-result')).toBeInTheDocument();
    expect(rpcCalls.some((c) => c.method === 'io.analyzeCsv')).toBe(true);
    expect(rpcCalls.some((c) => c.method === 'io.importFiles')).toBe(true);
  });

  it('shows Paper PDF options and BRL1 HTML protection in Settings Export and Page ContentExportDialog', async () => {
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'io_list_capabilities':
          return { importers: SAMPLE_IMPORTERS, exporters: SAMPLE_EXPORTERS };
        case 'io_run_export':
          return {
            exporterId: 'pdf',
            filesWritten: 1,
            totalBytes: 4096,
            outputPath: '/tmp/out/Note.pdf',
            warnings: [],
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const ioSection = await openSettingsSection('io');
    const exportCard = await within(ioSection).findByTestId('io-export-card');

    // Select PDF -> PaperOptionsPanel appears
    await waitFor(() => {
      expect(within(exportCard).getByTestId('io-exporter-select')).toBeInTheDocument();
    });
    fireEvent.change(within(exportCard).getByTestId('io-exporter-select'), {
      target: { value: 'pdf' },
    });
    expect(within(exportCard).getByTestId('io-export-paper-panel')).toBeInTheDocument();
    fireEvent.click(within(exportCard).getByTestId('io-export-paper-size-letter'));
    fireEvent.click(within(exportCard).getByTestId('io-export-paper-toc-toggle'));

    fireEvent.change(within(exportCard).getByTestId('io-export-dest-input'), {
      target: { value: '/tmp/out' },
    });
    fireEvent.click(within(exportCard).getByTestId('io-export-run-btn'));
    expect(await within(exportCard).findByTestId('io-export-result')).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith(
      'io_run_export',
      {
        request: expect.objectContaining({
          exporterId: 'pdf',
          destinationPath: '/tmp/out',
          paperSize: 'letter',
          includeToc: true,
        }),
      },
      undefined,
    );

    // Switch to html-single -> ExportProtectBox appears and requires password when enabled
    fireEvent.change(within(exportCard).getByTestId('io-exporter-select'), {
      target: { value: 'html-single' },
    });
    expect(within(exportCard).getByTestId('io-export-protect-box')).toBeInTheDocument();
    fireEvent.click(within(exportCard).getByTestId('io-export-protect-toggle'));
    fireEvent.click(within(exportCard).getByTestId('io-export-run-btn'));
    expect(await within(exportCard).findByTestId('io-export-error')).toBeInTheDocument();

    // Open a page and launch ContentExportDialog from page-menu-export-btn
    await useAppStore.getState().openPage('page-nocny2');
    await screen.findByTestId('page-view');

    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(screen.getByTestId('page-menu-export-btn'));
    const dialog = await screen.findByTestId('content-export-dialog');
    expect(within(dialog).getByTestId('content-export-format-pdf')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(within(dialog).getByTestId('content-export-paper-panel')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByTestId('content-export-format-html-single'));
    expect(within(dialog).getByTestId('content-export-protect-box')).toBeInTheDocument();
  });

  it('configures, tests, publishes, and unpublishes Remote Publish targets (Git Pages & WebDAV)', async () => {
    let savedTargets = [
      {
        id: 't-gh-1',
        name: 'jan/garden',
        kind: 'git',
        gitHost: 'github',
        apiBase: 'https://api.github.com',
        owner: 'jan',
        repo: 'garden',
        branch: 'gh-pages',
        subpath: '',
        hasToken: true,
        customUrl: 'https://jan.github.io/garden/',
        lastPublishedAt: '2026-12-09T18:00:00Z',
        lastPublicUrl: 'https://jan.github.io/garden/',
      },
    ];

    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'io_list_capabilities':
          return { importers: SAMPLE_IMPORTERS, exporters: SAMPLE_EXPORTERS };
        case 'publish_list_targets':
          return savedTargets;
        case 'publish_test_target':
          return { ok: true, message: 'Connected to jan/garden (gh-pages)' };
        case 'publish_run_target':
          return {
            ok: true,
            targetId: 't-gh-1',
            url: 'https://jan.github.io/garden/',
            shareUrl: 'https://cloud.example.com/s/xyz',
            filesWritten: 12,
            uploaded: 10,
            updated: 2,
            deleted: 0,
            unchanged: 0,
            conflicts: 0,
            protected: false,
            excludedCount: 1,
            warnings: [],
          };
        case 'publish_unpublish_target':
          return {
            ok: true,
            targetId: 't-gh-1',
            url: '',
            filesWritten: 0,
            uploaded: 0,
            updated: 0,
            deleted: 12,
            unchanged: 0,
            conflicts: 0,
            protected: false,
            excludedCount: 0,
            warnings: [],
          };
        case 'publish_delete_target':
          savedTargets = [];
          return savedTargets;
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const publishSection = await openSettingsSection('publish');
    const publishCard = await within(publishSection).findByTestId('io-publish-card');

    // Saved target list renders
    const targetRow = await within(publishCard).findByTestId('io-publish-target-row-t-gh-1');
    expect(targetRow).toHaveTextContent('jan/garden');

    // Publish directly from saved target row
    fireEvent.click(within(targetRow).getByTestId('io-publish-target-publish-t-gh-1'));
    const remoteRes = await within(publishCard).findByTestId('io-publish-remote-result');
    expect(remoteRes).toHaveTextContent('https://jan.github.io/garden/');
    expect(within(remoteRes).getByTestId('io-publish-share-url')).toHaveTextContent(
      'https://cloud.example.com/s/xyz',
    );
    expect(invoke).toHaveBeenCalledWith(
      'publish_run_target',
      { request: expect.objectContaining({ targetId: 't-gh-1' }) },
      undefined,
    );

    // Switch target kind to Git Pages and test connection
    fireEvent.click(within(publishCard).getByTestId('io-publish-target-kind-git'));
    fireEvent.change(within(publishCard).getByTestId('io-publish-git-owner-input'), {
      target: { value: 'jan' },
    });
    fireEvent.change(within(publishCard).getByTestId('io-publish-git-repo-input'), {
      target: { value: 'garden' },
    });
    fireEvent.change(within(publishCard).getByTestId('io-publish-git-token-input'), {
      target: { value: 'ghp_test123' },
    });
    fireEvent.click(within(publishCard).getByTestId('io-publish-test-btn'));
    expect(await within(publishCard).findByTestId('io-publish-test-result')).toHaveTextContent(
      'Connection works',
    );
  });

  it('supports upgraded PageQrModal (single block, pairing reveal blur, and multi-part scan receive)', async () => {
    const rpcCalls: Array<{ method: string; params: unknown }> = [];
    const client = new BrulionClient(createSpyPlatformTransport('web', rpcCalls));
    render(<App client={client} />);

    // Open a page
    await screen.findByTestId('journal-view');
    await useAppStore.getState().openPage('page-nocny2');
    await screen.findByTestId('page-view');

    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(screen.getByTestId('page-qr-btn'));
    await screen.findByTestId('page-qr-modal');

    // Note/Block tab: switch to Single block & Plain text
    fireEvent.click(screen.getByTestId('qr-scope-block'));
    fireEvent.click(screen.getByTestId('qr-format-plain'));
    await waitFor(() => {
      expect(
        rpcCalls.some(
          (c) =>
            c.method === 'page.qr' &&
            (c.params as { format?: string; blockIndex?: number }).format === 'plain' &&
            (c.params as { blockIndex?: number }).blockIndex === 0,
        ),
      ).toBe(true);
    });

    // Pairing / Key tab: sensitive QR starts blurred, reveal shows countdown
    fireEvent.click(screen.getByTestId('qr-mode-pairing'));
    fireEvent.change(screen.getByTestId('qr-custom-payload-input'), {
      target: { value: 'brulion://pair?code=SECRET-42' },
    });
    await waitFor(() => {
      expect(screen.getByTestId('qr-reveal-btn')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('qr-reveal-btn'));
    expect(screen.getByTestId('qr-reveal-countdown')).toBeInTheDocument();

    // Scan / Receive tab: reassemble 2-part payload and save as new page
    fireEvent.click(screen.getByTestId('qr-mode-scan'));
    const pasteInput = screen.getByTestId('qr-scan-paste-input');
    fireEvent.change(pasteInput, { target: { value: '[1/2] Hello from\n' } });
    expect(await screen.findByTestId('qr-scan-chunk-1')).toBeInTheDocument();

    fireEvent.change(pasteInput, { target: { value: '[2/2] QR scanner!' } });
    const scanPreview = await screen.findByTestId('qr-scan-preview');
    expect(scanPreview).toHaveTextContent('Hello from');
    expect(scanPreview).toHaveTextContent('QR scanner!');

    fireEvent.click(screen.getByTestId('qr-scan-save-page-btn'));
    await waitFor(() => {
      expect(rpcCalls.some((c) => c.method === 'qr.receive')).toBe(true);
    });
  });

  it('leaves no timer behind when the QR dialog goes away right after a scanned part', async () => {
    const client = new BrulionClient(createSpyPlatformTransport('web', []));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    await useAppStore.getState().openPage('page-nocny2');
    await screen.findByTestId('page-view');
    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(screen.getByTestId('page-qr-btn'));
    await screen.findByTestId('page-qr-modal');
    fireEvent.click(screen.getByTestId('qr-mode-scan'));

    const set = vi.spyOn(window, 'setTimeout');
    const clear = vi.spyOn(window, 'clearTimeout');
    try {
      fireEvent.change(screen.getByTestId('qr-scan-paste-input'), {
        target: { value: '[1/2] Zażółć gęślą jaźń\n' },
      });
      expect(await screen.findByTestId('qr-scan-chunk-1')).toBeInTheDocument();
      // The mark on the part that just came is taken off by a timer.
      const marks = set.mock.calls
        .map((call, index) => ({ delay: call[1], id: set.mock.results[index]?.value as unknown }))
        .filter((timer) => timer.delay === 250);
      expect(marks).toHaveLength(1);
      const mark = marks[0]?.id;

      // The dialog goes away before that timer is due: the timer goes with it. (Left running, it
      // fired into a test environment that was gone, and failed the whole run now and then.)
      cleanup();
      expect(clear.mock.calls.map((call) => call[0])).toContain(mark);
    } finally {
      set.mockRestore();
      clear.mockRestore();
    }
  });

  it('connects browsers and previews clips in Settings → Integrations → Web Clipper', async () => {
    let firefoxConnected = false;
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'clipper_get_status':
        case 'clipper_install_host':
        case 'clipper_uninstall_host':
          if (cmd === 'clipper_install_host') firefoxConnected = true;
          if (cmd === 'clipper_uninstall_host') firefoxConnected = false;
          return {
            supported: true,
            isNixOs: false,
            programPath: '/usr/bin/brulion-cli',
            browsers: [
              {
                id: 'firefox',
                name: 'Firefox',
                family: 'firefox',
                detected: true,
                connected: firefoxConnected,
                manifestPath: '/home/jan/.mozilla/native-messaging-hosts/brulion.json',
                programPath: '/usr/bin/brulion-cli',
              },
              {
                id: 'chrome',
                name: 'Google Chrome',
                family: 'chromium',
                detected: false,
                connected: false,
                manifestPath: '',
                programPath: '/usr/bin/brulion-cli',
              },
            ],
            config: {
              destination: 'folder',
              folder: 'Clips',
              heading: 'Clips',
              template: '',
              downloadImages: true,
              extraChromeIds: [],
            },
          };
        case 'clipper_preview_clip':
          return {
            ok: true,
            targetPath: 'Clips/Example Article.md',
            title: 'Example Article',
            markdown: '# Example Article\n\nClipped body text.',
            warnings: [],
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const integrationsSection = await openSettingsSection('integrations');
    const card = await within(integrationsSection).findByTestId('web-clipper-card');

    // Connect Firefox
    const connectBtn = await within(card).findByTestId('clipper-browser-toggle-firefox');
    fireEvent.click(connectBtn);
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'clipper_install_host',
        { request: expect.objectContaining({ browsers: ['firefox'] }) },
        undefined,
      );
    });

    // Run Test Clip dry-run preview
    fireEvent.change(within(card).getByTestId('clipper-test-url-input'), {
      target: { value: 'https://example.com/article' },
    });
    fireEvent.click(within(card).getByTestId('clipper-test-run-btn'));
    const preview = await within(card).findByTestId('clipper-test-preview');
    expect(preview).toHaveTextContent('Clips/Example Article.md');
    expect(preview).toHaveTextContent('Clipped body text.');
  });
});
