import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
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

const ALL_19_IMPORTERS: ImporterCapabilityDto[] = [
  { id: 'obsidian', name: 'Obsidian', description: 'Obsidian vault', extensions: ['*.zip', '*.md'], acceptsDirectory: true, acceptsFile: true },
  { id: 'logseq', name: 'Logseq', description: 'Logseq graph', extensions: ['*.zip', '*.md'], acceptsDirectory: true, acceptsFile: true },
  { id: 'notion', name: 'Notion', description: 'Notion ZIP', extensions: ['*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'evernote', name: 'Evernote', description: 'Evernote ENEX', extensions: ['*.enex'], acceptsDirectory: false, acceptsFile: true },
  { id: 'keep', name: 'Google Keep', description: 'Google Keep Takeout', extensions: ['*.zip', '*.json'], acceptsDirectory: true, acceptsFile: true },
  { id: 'onenote', name: 'OneNote', description: 'Microsoft OneNote', extensions: ['*.json', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'applenotes', name: 'Apple Notes', description: 'Apple Notes SQLite', extensions: ['NoteStore.sqlite', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'mstodo', name: 'Microsoft To Do', description: 'MS To Do JSON', extensions: ['*.json', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'todoist', name: 'Todoist', description: 'Todoist CSV/JSON', extensions: ['*.csv', '*.json', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'joplin', name: 'Joplin', description: 'Joplin JEX/Markdown', extensions: ['*.jex', '*.zip', '*.md'], acceptsDirectory: true, acceptsFile: true },
  { id: 'simplenote', name: 'Simplenote', description: 'Simplenote JSON', extensions: ['*.zip', 'notes.json'], acceptsDirectory: false, acceptsFile: true },
  { id: 'roam', name: 'Roam Research', description: 'Roam JSON', extensions: ['*.json', '*.zip'], acceptsDirectory: false, acceptsFile: true },
  { id: 'trilium', name: 'Trilium Notes', description: 'Trilium ZIP', extensions: ['*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'bear', name: 'Bear', description: 'Bear archive', extensions: ['*.bear2bk', '*.textpack', '*.zip', '*.md'], acceptsDirectory: true, acceptsFile: true },
  { id: 'airtable', name: 'Airtable', description: 'Airtable CSV/JSON', extensions: ['*.csv', '*.json', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'markdown', name: 'Markdown', description: 'Markdown files/folders', extensions: ['*.md', '*.markdown', '*.txt', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'html', name: 'HTML', description: 'HTML documents', extensions: ['*.html', '*.htm', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'csv', name: 'CSV', description: 'CSV spreadsheets', extensions: ['*.csv', '*.tsv', '*.zip'], acceptsDirectory: true, acceptsFile: true },
  { id: 'ics', name: 'iCalendar', description: 'ICS calendar', extensions: ['*.ics', '*.ical'], acceptsDirectory: false, acceptsFile: true },
];

const ALL_12_EXPORTERS: ExporterCapabilityDto[] = [
  { id: 'markdown-zip', name: 'Markdown (ZIP)', description: 'Plain Markdown ZIP', defaultExtension: '.zip', producesDirectory: false },
  { id: 'obsidian-zip', name: 'Obsidian (ZIP)', description: 'Obsidian vault ZIP', defaultExtension: '.zip', producesDirectory: false },
  { id: 'logseq-zip', name: 'Logseq (ZIP)', description: 'Logseq graph ZIP', defaultExtension: '.zip', producesDirectory: false },
  { id: 'html-site', name: 'HTML site (ZIP)', description: 'Static HTML site ZIP', defaultExtension: '.zip', producesDirectory: false },
  { id: 'html-single', name: 'Single HTML document', description: 'Self-contained HTML', defaultExtension: '.html', producesDirectory: false },
  { id: 'paper-html', name: 'Paper / Print HTML', description: 'Print-ready Paper HTML', defaultExtension: '.html', producesDirectory: false },
  { id: 'docx', name: 'Word document (DOCX)', description: 'Word DOCX', defaultExtension: '.docx', producesDirectory: false },
  { id: 'pandoc', name: 'Pandoc Markdown (ZIP)', description: 'Pandoc ZIP', defaultExtension: '.zip', producesDirectory: false },
  { id: 'json', name: 'JSON', description: 'JSON export', defaultExtension: '.json', producesDirectory: false },
  { id: 'ics', name: 'iCalendar', description: 'ICS export', defaultExtension: '.ics', producesDirectory: false },
  { id: 'opml', name: 'OPML', description: 'OPML outline', defaultExtension: '.opml', producesDirectory: false },
  { id: 'tasks-csv', name: 'Tasks (CSV)', description: 'Tasks CSV', defaultExtension: '.csv', producesDirectory: false },
];

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createSpyPlatformTransport(
  platform: PlatformKind,
  rpcCalls?: string[],
): RpcTransport {
  const base = createMockTransport();
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      rpcCalls?.push(method);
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

async function openSettingsIoSection() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
  );
  const settings = await screen.findByTestId('settings-view');
  fireEvent.click(within(settings).getByRole('button', { name: 'Import i eksport' }));
  return within(settings).findByTestId('settings-io-section');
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
});

describe('Wave 7B: Real Native Import, Export & Static Site Publishing UI', () => {
  it('loads all 19 importers, runs native import with file/folder picker, displays result & warnings, and refreshes vault', async () => {
    const rpcCalls: string[] = [];
    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'io_list_capabilities':
          return { importers: ALL_19_IMPORTERS, exporters: ALL_12_EXPORTERS };
        case 'plugin:dialog|open': {
          const opts = args.options as { directory?: boolean } | undefined;
          return opts?.directory ? '/home/jan/NotesFolder' : '/home/jan/books.csv';
        }
        case 'io_run_import':
          return {
            importerId: 'csv',
            importedPages: 5,
            importedAssets: 1,
            skipped: 0,
            warnings: ['“Books/Dune.md” already exists; saved as “Books/Dune 2.md”.'],
            targetFolder: 'Books',
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux', rpcCalls));
    render(<App client={client} />);
    const ioSection = await openSettingsIoSection();

    const importCard = await within(ioSection).findByTestId('io-import-card');
    const importerSelect = within(importCard).getByTestId('io-importer-select');

    await waitFor(() => {
      expect(within(importerSelect).getAllByRole('option')).toHaveLength(19);
    });

    // Evernote is file-only -> folder browse button hidden
    fireEvent.change(importerSelect, { target: { value: 'evernote' } });
    expect(within(importCard).getByTestId('io-import-browse-file-btn')).toBeInTheDocument();
    expect(
      within(importCard).queryByTestId('io-import-browse-folder-btn'),
    ).not.toBeInTheDocument();

    // Switch to CSV -> pick file via native dialog, customize target folder, run import
    fireEvent.change(importerSelect, { target: { value: 'csv' } });
    expect(within(importCard).getByTestId('io-import-browse-folder-btn')).toBeInTheDocument();

    fireEvent.click(within(importCard).getByTestId('io-import-browse-file-btn'));
    await waitFor(() => {
      expect(within(importCard).getByTestId('io-import-source-input')).toHaveValue(
        '/home/jan/books.csv',
      );
    });

    fireEvent.change(within(importCard).getByTestId('io-import-target-input'), {
      target: { value: 'Books' },
    });

    const treeCallsBefore = rpcCalls.filter((m) => m === 'tree.list').length;
    fireEvent.click(within(importCard).getByTestId('io-import-run-btn'));

    const resultBanner = await within(importCard).findByTestId('io-import-result');
    expect(resultBanner).toHaveTextContent('Zaimportowano: 5 stron i 1 załącznik');
    expect(resultBanner).toHaveTextContent('Folder: Books');
    expect(within(importCard).getByTestId('io-import-warnings')).toHaveTextContent('Dune 2.md');

    expect(invoke).toHaveBeenCalledWith(
      'io_run_import',
      {
        request: {
          importerId: 'csv',
          sourcePath: '/home/jan/books.csv',
          targetFolder: 'Books',
        },
      },
      undefined,
    );

    await waitFor(() => {
      expect(rpcCalls.filter((m) => m === 'tree.list').length).toBeGreaterThan(treeCallsBefore);
    });
  });

  it('lists all 12 real exporters, runs native export to chosen folder, and opens output folder', async () => {
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'io_list_capabilities':
          return { importers: ALL_19_IMPORTERS, exporters: ALL_12_EXPORTERS };
        case 'plugin:dialog|open':
          return '/home/jan/Exports';
        case 'io_run_export':
          return {
            exporterId: 'paper-html',
            filesWritten: 1,
            totalBytes: 18_432,
            outputPath: '/home/jan/Exports/Brulion-2026-12-07-paper.html',
            warnings: [],
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const ioSection = await openSettingsIoSection();

    const exportCard = await within(ioSection).findByTestId('io-export-card');
    const exporterSelect = within(exportCard).getByTestId('io-exporter-select');

    await waitFor(() => {
      expect(within(exporterSelect).getAllByRole('option')).toHaveLength(12);
    });

    fireEvent.change(exporterSelect, { target: { value: 'paper-html' } });
    fireEvent.click(within(exportCard).getByRole('tab', { name: 'Jedna strona' }));
    fireEvent.click(within(exportCard).getByTestId('io-export-browse-btn'));

    await waitFor(() => {
      expect(within(exportCard).getByTestId('io-export-dest-input')).toHaveValue(
        '/home/jan/Exports',
      );
    });

    fireEvent.click(within(exportCard).getByTestId('io-export-run-btn'));

    const exportResult = await within(exportCard).findByTestId('io-export-result');
    expect(exportResult).toHaveTextContent('Zapisano 1 plik (18.0 KB)');
    expect(exportResult).toHaveTextContent('/home/jan/Exports/Brulion-2026-12-07-paper.html');

    expect(invoke).toHaveBeenCalledWith(
      'io_run_export',
      {
        request: expect.objectContaining({
          exporterId: 'paper-html',
          destinationPath: '/home/jan/Exports',
          pageIds: [expect.any(String)],
        }),
      },
      undefined,
    );

    fireEvent.click(within(exportCard).getByTestId('io-export-open-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'plugin:opener|reveal_item_in_dir',
        { paths: ['/home/jan/Exports/Brulion-2026-12-07-paper.html'] },
        undefined,
      );
    });
  });

  it('keeps the platform from rewriting a typed path: no autocorrect, capitals or spell check on the path fields', async () => {
    // macOS WebKit autocorrected `brl-io-x` into `brlio-x` in the desktop end-to-end test: a field
    // that holds a path must reach the backend as typed.
    installMockTauriInvoke((cmd) =>
      cmd === 'io_list_capabilities'
        ? { importers: ALL_19_IMPORTERS, exporters: ALL_12_EXPORTERS }
        : undefined,
    );

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const ioSection = await openSettingsIoSection();

    const expectLiteralText = (field: HTMLElement) => {
      expect(field).toHaveAttribute('autocorrect', 'off');
      expect(field).toHaveAttribute('autocapitalize', 'off');
      expect(field).toHaveAttribute('autocomplete', 'off');
      expect(field).toHaveAttribute('spellcheck', 'false');
    };

    const importCard = await within(ioSection).findByTestId('io-import-card');
    expectLiteralText(within(importCard).getByTestId('io-import-source-input'));
    expectLiteralText(within(importCard).getByTestId('io-import-target-input'));

    const exportCard = await within(ioSection).findByTestId('io-export-card');
    const exporterSelect = within(exportCard).getByTestId('io-exporter-select');
    await waitFor(() => {
      expect(within(exporterSelect).getAllByRole('option')).toHaveLength(12);
    });
    fireEvent.change(exporterSelect, { target: { value: 'paper-html' } });
    fireEvent.click(within(exportCard).getByRole('tab', { name: 'Jedna strona' }));
    expectLiteralText(within(exportCard).getByTestId('io-export-dest-input'));
  });

  it('previews and publishes a password-protected static site (PBKDF2 + AES-256-GCM) and opens index.html', async () => {
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'io_list_capabilities':
          return { importers: ALL_19_IMPORTERS, exporters: ALL_12_EXPORTERS };
        case 'plugin:dialog|open':
          return '/home/jan/PublicGarden';
        case 'publish_preview':
          return {
            pageCount: 6,
            assetCount: 2,
            totalBytes: 98_304,
            excludedCount: 3,
            samplePaths: ['index.html', 'style.css', 'Blog/Post.html'],
          };
        case 'publish_to_folder':
          return {
            filesWritten: 9,
            totalBytes: 112_640,
            protected: true,
            outputPath: '/home/jan/PublicGarden',
            indexPath: '/home/jan/PublicGarden/index.html',
            excludedCount: 3,
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const ioSection = await openSettingsIoSection();

    const publishCard = await within(ioSection).findByTestId('io-publish-card');

    // Switch scope to Tag and fill tag + site title
    fireEvent.change(within(publishCard).getByTestId('io-publish-scope-select'), {
      target: { value: 'tag' },
    });
    fireEvent.change(within(publishCard).getByTestId('io-publish-tag-input'), {
      target: { value: 'blog' },
    });
    fireEvent.change(within(publishCard).getByTestId('io-publish-title-input'), {
      target: { value: 'My Garden' },
    });

    // Run Preview
    fireEvent.click(within(publishCard).getByTestId('io-publish-preview-btn'));
    const previewBox = await within(publishCard).findByTestId('io-publish-preview-result');
    expect(previewBox).toHaveTextContent('6 stron · 2 załączniki · 96.0 KB');
    expect(previewBox).toHaveTextContent('Wykluczono prywatnych/zaszyfrowanych: 3');
    expect(previewBox).toHaveTextContent('index.html');

    expect(invoke).toHaveBeenCalledWith(
      'publish_preview',
      {
        request: {
          scope: 'tag',
          pageId: undefined,
          tag: 'blog',
          siteTitle: 'My Garden',
          includeAttachments: true,
        },
      },
      undefined,
    );

    // Enable password protection and verify empty password is caught client-side
    fireEvent.click(within(publishCard).getByTestId('io-publish-browse-btn'));
    await waitFor(() => {
      expect(within(publishCard).getByTestId('io-publish-dest-input')).toHaveValue(
        '/home/jan/PublicGarden',
      );
    });
    fireEvent.click(within(publishCard).getByTestId('io-publish-protect-toggle'));
    fireEvent.click(within(publishCard).getByTestId('io-publish-run-btn'));
    expect(await within(publishCard).findByTestId('io-publish-error')).toHaveTextContent(
      'Podaj hasło',
    );

    // Enter password & hint and publish
    fireEvent.change(within(publishCard).getByTestId('io-publish-password-input'), {
      target: { value: 'correct-horse-battery-staple' },
    });
    fireEvent.change(within(publishCard).getByTestId('io-publish-hint-input'), {
      target: { value: 'Ask the author' },
    });
    fireEvent.click(within(publishCard).getByTestId('io-publish-run-btn'));

    const pubResult = await within(publishCard).findByTestId('io-publish-result');
    expect(pubResult).toHaveTextContent('Opublikowano 9 plików (110.0 KB)');
    expect(pubResult).toHaveTextContent('Chroniona hasłem (AES-256-GCM)');
    expect(pubResult).toHaveTextContent('Wykluczono prywatnych/zaszyfrowanych: 3');

    expect(invoke).toHaveBeenCalledWith(
      'publish_to_folder',
      {
        request: {
          destinationDir: '/home/jan/PublicGarden',
          scope: 'tag',
          pageId: undefined,
          tag: 'blog',
          siteTitle: 'My Garden',
          includeAttachments: true,
          password: 'correct-horse-battery-staple',
          passwordHint: 'Ask the author',
        },
      },
      undefined,
    );

    fireEvent.click(within(publishCard).getByTestId('io-publish-open-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'plugin:opener|reveal_item_in_dir',
        { paths: ['/home/jan/PublicGarden/index.html'] },
        undefined,
      );
    });
  });

  it('shows graceful web/WASM notices with in-browser import dropzone and export plan preview outside Tauri', async () => {
    const client = new BrulionClient(createSpyPlatformTransport('web'));
    render(<App client={client} />);
    const ioSection = await openSettingsIoSection();

    expect(within(ioSection).getByTestId('io-web-only-notice')).toBeInTheDocument();
    expect(within(ioSection).getByTestId('io-publish-web-notice')).toBeInTheDocument();
    expect(within(ioSection).getByTestId('io-import-card')).toBeInTheDocument();
    expect(within(ioSection).getByTestId('io-import-dropzone')).toBeInTheDocument();
    expect(await within(ioSection).findByTestId('io-export-plan-preview')).toBeInTheDocument();
  });

  it('typing a long macOS path character-by-character into io-import-source-input does not hit React nested update limit (#185)', async () => {
    installMockTauriInvoke((cmd) => {
      if (cmd === 'io_list_capabilities') {
        return { importers: ALL_19_IMPORTERS, exporters: ALL_12_EXPORTERS };
      }
      return undefined;
    });

    const client = new BrulionClient(createSpyPlatformTransport('macos'));
    render(<App client={client} />);
    const ioSection = await openSettingsIoSection();
    const importCard = await within(ioSection).findByTestId('io-import-card');
    const sourceInput = within(importCard).getByTestId(
      'io-import-source-input',
    ) as HTMLInputElement;

    const errors: string[] = [];
    const onError = (ev: ErrorEvent) => {
      ev.preventDefault();
      errors.push(ev.error instanceof Error ? ev.error.message : ev.message);
    };
    window.addEventListener('error', onError);
    const consoleSpy = vi.spyOn(console, 'error').mockImplementation(() => {});

    // 79-character macOS path with Polish diacritics, typed character-by-character without act()
    // flushing passive effects in between (matching WKWebView rapid discrete input events).
    const longPath =
      '/var/folders/q5/xlpmsm3s0x30clpb_kxky0lr0000gn/T/brl-io-GQ2Oqu/Skarbiec żółwia';
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    expect(setValue).toBeTypeOf('function');

    try {
      let current = '';
      for (const ch of Array.from(longPath)) {
        current += ch;
        setValue!.call(sourceInput, current);
        sourceInput.dispatchEvent(new Event('input', { bubbles: true }));
      }
    } finally {
      window.removeEventListener('error', onError);
    }

    const consoleErrors = consoleSpy.mock.calls.map((args) => args.map(String).join(' '));
    expect(errors).toEqual([]);
    expect(
      consoleErrors.filter((msg) => /Maximum update depth|Minified React error #185/i.test(msg)),
    ).toEqual([]);
    expect(sourceInput.value).toBe(longPath);
  });
});
