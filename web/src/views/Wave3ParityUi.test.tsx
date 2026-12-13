import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type PageDetail,
  type PageStatsDto,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { countFullDocumentWords, StatusBar } from '@/shell/StatusBar';
import { useAppStore } from '@/store/appStore';
import { BaseBlockRenderer, BasesView, extractBaseFilterTags } from './BasesView';
import { formatPdfJournalCitation, PdfTabView } from './PdfTabView';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

function makeSampleBaseBlock(): RichBaseBlock {
  return {
    index: 0,
    startLine: 0,
    title: 'Projekty',
    kind: 'table',
    activeView: 0,
    views: [
      { index: 0, name: 'Table', kind: 'table' },
      { index: 1, name: 'Board', kind: 'board' },
    ],
    columns: [
      { id: 'file.name', label: 'Projekt', property: 'file.name', typeName: 'text', editable: false },
      { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
      { id: 'note.priority', label: 'Priorytet', property: 'priority', typeName: 'text', editable: true },
      { id: 'note.budget', label: 'Budżet', property: 'budget', typeName: 'number', editable: true },
    ],
    rows: [
      {
        path: 'Projekty/Remont łazienki.md',
        title: 'Remont łazienki',
        cells: [
          { text: 'Remont łazienki', pageId: 'Projekty/Remont łazienki.md', empty: false, markdown: '[[Remont łazienki]]', error: false },
          { text: 'W trakcie', empty: false, markdown: 'W trakcie', error: false },
          { text: 'Wysoki', empty: false, markdown: 'Wysoki', error: false },
          { text: '12000', empty: false, markdown: '12000', error: false },
        ],
      },
      {
        path: 'Projekty/Zażółć gęślą.md',
        title: 'Zażółć gęślą',
        cells: [
          { text: 'Zażółć gęślą', pageId: 'Projekty/Zażółć gęślą.md', empty: false, markdown: '[[Zażółć gęślą]]', error: false },
          { text: 'Gotowe', empty: false, markdown: 'Gotowe', error: false },
          { text: 'Niski', empty: false, markdown: 'Niski', error: false },
          { text: '400', empty: false, markdown: '400', error: false },
        ],
      },
      {
        path: 'Projekty/Ogród.md',
        title: 'Ogród',
        cells: [
          { text: 'Ogród', pageId: 'Projekty/Ogród.md', empty: false, markdown: '[[Ogród]]', error: false },
          { text: 'W trakcie', empty: false, markdown: 'W trakcie', error: false },
          { text: 'Średni', empty: false, markdown: 'Średni', error: false },
          { text: '3500', empty: false, markdown: '3500', error: false },
        ],
      },
    ],
    groups: [],
    total: 3,
    limited: false,
  };
}

function makePage(id: string, content: string): PageDetail {
  return {
    id,
    title: 'Sample',
    folderId: 'root',
    folderName: 'Notes',
    mode: 'document',
    favorite: false,
    updatedAt: '12:00',
    tags: [],
    properties: [],
    blocks: [],
    content,
  };
}

function makeStats(
  pageId: string,
  words: number,
  characters: number,
  charactersNoSpaces: number,
): PageStatsDto {
  return {
    pageId,
    title: 'Sample',
    words,
    characters,
    charactersNoSpaces,
    readingMinutes: 1,
    lines: 6,
    openTasks: 0,
    doneTasks: 0,
    outgoingLinks: 0,
    backlinks: 0,
  };
}

describe('Wave 3 Parity UI — Bases Power Toolbar, Split Workspace, Stats Breakdown & PDF Citations', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    window.localStorage.clear();
    vi.restoreAllMocks();
  });

  it('BasesView supports diacritic-insensitive live quick search, synced Sort controls, and collapsible Table Group-By', () => {
    useAppStore.setState({ language: 'pl' });
    const block = makeSampleBaseBlock();

    render(<BaseBlockRenderer block={block} />);

    // 1. Live quick search handles Polish diacritics (ł/Ł, ż, ó, ć, ę, ś, ą) and updates row count pill
    const searchInput = screen.getByTestId('base-quick-search');
    fireEvent.change(searchInput, { target: { value: 'lazienk' } });
    expect(screen.getByTestId('base-row-count')).toHaveTextContent('1 / 3');
    expect(screen.getByTestId('base-table-row-Projekty/Remont łazienki.md')).toBeInTheDocument();
    expect(screen.queryByTestId('base-table-row-Projekty/Ogród.md')).toBeNull();

    fireEvent.change(searchInput, { target: { value: 'ZAZOLC' } });
    expect(screen.getByTestId('base-row-count')).toHaveTextContent('1 / 3');
    expect(screen.getByTestId('base-table-row-Projekty/Zażółć gęślą.md')).toBeInTheDocument();

    // Clearing search restores all rows and standard count pill
    fireEvent.change(searchInput, { target: { value: '' } });
    expect(screen.getByTestId('base-row-count')).toHaveTextContent('3');

    // 2. Inline Sort selector + ASC/DESC toggle stay synced with column headers
    const sortSelect = screen.getByTestId('base-sort-select') as HTMLSelectElement;
    const sortDirBtn = screen.getByTestId('base-sort-dir');

    // Sort by numeric column Budżet (index 3) ascending -> 400, 3500, 12000
    fireEvent.change(sortSelect, { target: { value: '3' } });
    const rowOrderAsc = Array.from(document.querySelectorAll('.base-table tbody tr')).map((tr) =>
      tr.getAttribute('data-testid'),
    );
    expect(rowOrderAsc).toEqual([
      'base-table-row-Projekty/Zażółć gęślą.md',
      'base-table-row-Projekty/Ogród.md',
      'base-table-row-Projekty/Remont łazienki.md',
    ]);

    // Toggle DESC -> 12000, 3500, 400
    fireEvent.click(sortDirBtn);
    expect(sortDirBtn).toHaveAttribute('data-sort-dir', 'desc');
    const rowOrderDesc = Array.from(document.querySelectorAll('.base-table tbody tr')).map((tr) =>
      tr.getAttribute('data-testid'),
    );
    expect(rowOrderDesc).toEqual([
      'base-table-row-Projekty/Remont łazienki.md',
      'base-table-row-Projekty/Ogród.md',
      'base-table-row-Projekty/Zażółć gęślą.md',
    ]);

    // Clicking column header syncs select and direction
    const firstColHeaderBtn = document.querySelectorAll('.base-table thead th button')[0]!;
    fireEvent.click(firstColHeaderBtn);
    expect(sortSelect.value).toBe('0');
    expect(sortDirBtn).toHaveAttribute('data-sort-dir', 'asc');

    // 3. Inline Table Group-By renders collapsible group header rows with counts
    const groupSelect = screen.getByTestId('base-group-select') as HTMLSelectElement;
    fireEvent.change(groupSelect, { target: { value: 'note.status' } });

    const inProgressHeader = screen.getByTestId('base-group-row-W trakcie');
    const doneHeader = screen.getByTestId('base-group-row-Gotowe');
    expect(inProgressHeader).toHaveClass('base-table__group-row');
    expect(inProgressHeader).toHaveTextContent('W trakcie');
    expect(inProgressHeader).toHaveTextContent('2');
    expect(doneHeader).toHaveTextContent('Gotowe');
    expect(doneHeader).toHaveTextContent('1');

    // Collapse "W trakcie" group -> hides its 2 rows while keeping "Gotowe" visible
    fireEvent.click(screen.getByTestId('base-group-toggle-W trakcie'));
    expect(inProgressHeader).toHaveAttribute('data-collapsed', 'true');
    expect(screen.queryByTestId('base-table-row-Projekty/Remont łazienki.md')).toBeNull();
    expect(screen.queryByTestId('base-table-row-Projekty/Ogród.md')).toBeNull();
    expect(screen.getByTestId('base-table-row-Projekty/Zażółć gęślą.md')).toBeInTheDocument();

    // Expand again -> rows reappear
    fireEvent.click(screen.getByTestId('base-group-toggle-W trakcie'));
    expect(inProgressHeader).toHaveAttribute('data-collapsed', 'false');
    expect(screen.getByTestId('base-table-row-Projekty/Remont łazienki.md')).toBeInTheDocument();
  });

  it('BasesView "+ New" creates a note inheriting #projekt from file.hasTag("projekt") and re-evaluates immediately', async () => {
    const filterYaml = [
      'filters:',
      '  and:',
      '    - file.hasTag("projekt")',
      '    - !file.hasTag("archiwum")',
      '    - not:',
      '        - file.hasTag("szkic")',
      'views:',
      '  - type: table',
      '    name: Tabela',
    ].join('\n');

    expect(extractBaseFilterTags(filterYaml)).toEqual(['projekt']);
    expect(extractBaseFilterTags('filters:\n  and:\n    - file.hasTag("#dom", "pilne")')).toEqual([
      'dom',
      'pilne',
    ]);

    const baseTransport = createMockTransport({ language: 'pl' });
    const rpcCalls: Array<{ method: string; params: unknown }> = [];
    const createdRows: Array<{ id: string; title: string; tags: string[] }> = [];

    const transport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        rpcCalls.push({ method, params });
        if (method === 'bases.list') {
          return {
            bases: [{ path: 'Projekty.base', name: 'Projekty', viewCount: 1 }],
          } as unknown as RpcResult<M>;
        }
        if (method === 'page.create') {
          const p = params as { title?: string };
          const id = `Projekty/${p.title ?? 'Nowa'}.md`;
          createdRows.push({ id, title: p.title ?? 'Nowa', tags: [] });
          return {
            id,
            title: p.title ?? 'Nowa',
            folderId: 'folder-notes',
            folderName: 'Notatki',
            mode: 'document',
            favorite: false,
            updatedAt: 'teraz',
            properties: [],
            tags: [],
            blocks: [{ id: `${id}-b1`, indent: 0, text: '' }],
            content: '',
          } as unknown as RpcResult<M>;
        }
        if (method === 'page.setProperty') {
          const p = params as { pageId: string; key: string; value: string };
          const row = createdRows.find((r) => r.id === p.pageId);
          if (row && p.key === 'tags') {
            row.tags = p.value
              .split(',')
              .map((s) => s.trim())
              .filter(Boolean);
          }
          return {
            properties: [{ key: p.key, value: p.value }],
          } as unknown as RpcResult<M>;
        }
        if (method === 'bases.evaluate') {
          const baseBlock = makeSampleBaseBlock();
          for (const extra of createdRows) {
            baseBlock.rows.push({
              path: extra.id,
              title: extra.title,
              cells: [
                { text: extra.title, pageId: extra.id, empty: false, markdown: `[[${extra.title}]]`, error: false },
                { text: '', empty: true, markdown: '', error: false },
                { text: '', empty: true, markdown: '', error: false },
                { text: '', empty: true, markdown: '', error: false },
              ],
            });
          }
          baseBlock.total = baseBlock.rows.length;
          return {
            path: 'Projekty.base',
            yaml: filterYaml,
            result: baseBlock,
          } as unknown as RpcResult<M>;
        }
        return baseTransport.call(method, params);
      },
      subscribe: (l) => baseTransport.subscribe(l),
    };

    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(<BasesView />);

    await screen.findByTestId('base-power-bar');
    fireEvent.click(screen.getByTestId('base-new-row-btn'));
    expect(screen.getByTestId('base-new-row-tags')).toHaveTextContent('#projekt');

    const input = screen.getByTestId('base-new-row-input');
    fireEvent.change(input, { target: { value: 'Nowy taras' } });
    fireEvent.submit(screen.getByTestId('base-new-row-form'));

    await waitFor(() => {
      expect(screen.getByTestId('base-table-row-Projekty/Nowy taras.md')).toBeInTheDocument();
    });

    expect(rpcCalls).toContainEqual({
      method: 'page.create',
      params: { title: 'Nowy taras' },
    });
    expect(rpcCalls).toContainEqual({
      method: 'page.setProperty',
      params: {
        pageId: 'Projekty/Nowy taras.md',
        key: 'tags',
        value: 'projekt',
        valueType: 'tags',
      },
    });
    expect(createdRows[0]?.tags).toEqual(['projekt']);
  });

  it('PageView supports split orientation toggle, swap panes, resize divider drag + double-click reset, and desktop properties localStorage persistence', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const pageView = await screen.findByTestId('page-view');

    // Desktop properties start collapsed when localStorage is unset
    const propsToggle = within(pageView).getByTestId('page-properties-toggle');
    expect(propsToggle).toHaveAttribute('aria-expanded', 'false');
    expect(window.localStorage.getItem('brulion.desktopPropsOpen')).toBeNull();

    // Open properties -> persisted to localStorage and stays open across page switch!
    fireEvent.click(propsToggle);
    expect(propsToggle).toHaveAttribute('aria-expanded', 'true');
    expect(window.localStorage.getItem('brulion.desktopPropsOpen')).toBe('true');
    expect(within(pageView).getByTestId('page-properties')).toBeInTheDocument();

    await act(async () => {
      await useAppStore.getState().openPage('page-tauri');
    });
    const switchedView = await screen.findByTestId('page-view');
    expect(within(switchedView).getByTestId('page-properties-toggle')).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    expect(within(switchedView).getByTestId('page-properties')).toBeInTheDocument();

    // Open split pane with page-nocny2
    await act(async () => {
      await useAppStore.getState().openInSplitPane('page-nocny2');
    });
    const splitPane = await screen.findByTestId('split-view-pane');

    // 1. Split orientation toggle (horizontal <-> vertical)
    const orientBtn = within(splitPane).getByTestId('split-orientation-btn');
    expect(orientBtn).toHaveAttribute('data-split-orientation', 'horizontal');
    expect(splitPane).toHaveAttribute('data-split-orientation', 'horizontal');

    fireEvent.click(orientBtn);
    await waitFor(() => {
      expect(orientBtn).toHaveAttribute('data-split-orientation', 'vertical');
      expect(splitPane).toHaveAttribute('data-split-orientation', 'vertical');
      expect(document.querySelector('.shell-sheet-wrap--split-horizontal')).not.toBeNull();
    });

    fireEvent.click(orientBtn);
    await waitFor(() => {
      expect(orientBtn).toHaveAttribute('data-split-orientation', 'horizontal');
      expect(document.querySelector('.shell-sheet-wrap--split-horizontal')).toBeNull();
    });

    // 2. Draggable resize handle (25%..75%) and double-click resets to 50%
    const handle = within(splitPane).getByTestId('split-resize-handle');
    expect(handle).toHaveAttribute('role', 'separator');
    expect(handle).toHaveAttribute('aria-valuenow', '50');

    const wrap = document.querySelector<HTMLElement>('.shell-sheet-wrap--split')!;
    vi.spyOn(wrap, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      right: 1000,
      bottom: 800,
      width: 1000,
      height: 800,
      toJSON: () => ({}),
    });

    const dispatchPointer = (
      target: Window | Document | Node | Element,
      type: string,
      clientX: number,
      clientY: number,
    ) => {
      fireEvent(target, new MouseEvent(type, { bubbles: true, cancelable: true, clientX, clientY }));
    };

    dispatchPointer(handle, 'pointerdown', 500, 200);
    dispatchPointer(window, 'pointermove', 680, 200);
    dispatchPointer(window, 'pointerup', 680, 200);

    expect(handle).toHaveAttribute('aria-valuenow', '68');
    expect(wrap.style.getPropertyValue('--split-primary-pct')).toBe('68%');

    // Clamps to 75% max
    dispatchPointer(handle, 'pointerdown', 680, 200);
    dispatchPointer(window, 'pointermove', 980, 200);
    dispatchPointer(window, 'pointerup', 980, 200);
    expect(handle).toHaveAttribute('aria-valuenow', '75');

    // Double-click resets back to 50%
    fireEvent.doubleClick(handle);
    expect(handle).toHaveAttribute('aria-valuenow', '50');
    expect(wrap.style.getPropertyValue('--split-primary-pct')).toBe('50%');

    // PageView stats pill also carries the localized breakdown tooltip
    const statsPill = await within(switchedView).findByTestId('page-stats-pill');
    expect(statsPill.getAttribute('title')).toMatch(
      /Readable prose: \d+ words · Full document: \d+ words · Without spaces: \d+ chars/,
    );

    // 3. Swap panes button swaps primary and split pages
    expect(useAppStore.getState().activePageId).toBe('page-tauri');
    expect(useAppStore.getState().splitPageId).toBe('page-nocny2');
    fireEvent.click(within(splitPane).getByTestId('split-swap-btn'));
    await waitFor(() => {
      expect(useAppStore.getState().activePageId).toBe('page-nocny2');
      expect(useAppStore.getState().splitPageId).toBe('page-tauri');
    });
  });

  it('countFullDocumentWords & StatusBar breakdown tooltip expose prose, full-document words, and chars without spaces', () => {
    const markdown = [
      '---',
      'title: Architecture',
      'tags: [spec, design]',
      '---',
      '# Hello world',
      '',
      'Readable prose sentence.',
      '',
      '```mermaid',
      'graph TD',
      '  Alpha --> Beta',
      '```',
    ].join('\n');

    // Full document skips YAML frontmatter, counts: Hello, world, Readable, prose, sentence., mermaid, graph, TD, Alpha, Beta = 10
    // (note ```mermaid has letters -> 1 token, "-->" has no letters/digits -> skipped, "```" has no letters/digits -> skipped)
    expect(countFullDocumentWords(markdown)).toBe(10);

    useAppStore.setState({
      language: 'en',
      activeDestination: 'page',
      activePageId: 'Arch.md',
      activePage: makePage('Arch.md', markdown),
      activePageStats: makeStats('Arch.md', 5, 35, 31),
    });

    const { rerender } = render(<StatusBar />);
    const metric = screen.getByTestId('statusbar-word-count');
    // Displayed prose count remains untouched
    expect(metric).toHaveTextContent('5 words · 35 chars');
    // Rich localized tooltip shows full breakdown
    expect(metric).toHaveAttribute(
      'title',
      'Readable prose: 5 words · Full document: 10 words · Without spaces: 31 chars',
    );

    useAppStore.setState({ language: 'pl' });
    rerender(<StatusBar />);
    expect(screen.getByTestId('statusbar-word-count')).toHaveAttribute(
      'title',
      'Tekst czytelny: 5 słów · Cały dokument: 10 słów · Bez spacji: 31 znaków',
    );
  });

  it('PdfTabView "Cite to journal" appends formatted Markdown citation with ![[file.pdf#page=N]] to today’s journal and pushes toast', async () => {
    expect(formatPdfJournalCitation('docs/spec.pdf', 4, '')).toBe('![[docs/spec.pdf#page=4]]');
    expect(formatPdfJournalCitation('docs/spec.pdf', 4, 'Key finding')).toBe(
      '> Key finding — ![[docs/spec.pdf#page=4]]',
    );

    const baseTransport = createMockTransport({ language: 'en' });
    const appendCommands: Array<{ pageId: string; text: string }> = [];

    const transport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'editor.command') {
          const p = params as { pageId: string; command: { type: string; text?: string } };
          if (p.command.type === 'appendBlock' && p.command.text) {
            appendCommands.push({ pageId: p.pageId, text: p.command.text });
          }
        }
        return baseTransport.call(method, params);
      },
      subscribe: (l) => baseTransport.subscribe(l),
    };

    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    // Open PDF tab at page 3
    useAppStore.setState({
      activeTabId: 'tab-pdf-test',
      tabs: [
        {
          id: 'tab-pdf-test',
          title: 'Spec.pdf',
          pinned: false,
          target: { destination: 'pdf', filePath: 'assets/spec.pdf#page=3' },
        },
      ],
    });

    render(<PdfTabView />);

    const input = await screen.findByTestId('pdf-cite-input');
    const citeBtn = screen.getByTestId('pdf-cite-to-journal-btn');

    // 1. Cite with excerpt
    fireEvent.change(input, { target: { value: 'Important theorem' } });
    fireEvent.click(citeBtn);

    await waitFor(() => {
      expect(appendCommands.length).toBe(1);
    });
    expect(appendCommands[0]!.text).toBe('> Important theorem — ![[assets/spec.pdf#page=3]]');
    expect((input as HTMLInputElement).value).toBe('');
    expect(
      useAppStore
        .getState()
        .toasts.some((toast) => toast.message === 'Citation added to today\u2019s journal'),
    ).toBe(true);

    // 2. Cite without excerpt
    fireEvent.click(citeBtn);
    await waitFor(() => {
      expect(appendCommands.length).toBe(2);
    });
    expect(appendCommands[1]!.text).toBe('![[assets/spec.pdf#page=3]]');
  });
});
