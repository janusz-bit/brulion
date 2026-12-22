import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RichBaseBlock,
  type RichTableBlock,
  type RpcTransport,
} from '@/rpc';
import { InlineRichBlock, detectInlineRichBlock } from '@/shell/InlineRichBlock';
import { InteractiveTableBlock } from '@/shell/InteractiveTableBlock';
import { ImageEmbed, MediaEmbedTile, PdfEmbedTile } from '@/shell/MediaEmbedTiles';
import { MobileKeyboardBar } from '@/shell/MobileKeyboardBar';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { App } from '../App';
import { AllPagesView } from './AllPagesView';
import { BaseBlockRenderer } from './BasesView';
import { JournalView } from './JournalView';
import { SearchView } from './SearchView';
import { TagsView } from './TagsView';

async function bootApp(lang: 'en' | 'pl' | 'de' = 'en') {
  const client = new BrulionClient(createMockTransport({ language: lang }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return client;
}

describe('Milestone 6B — Rich Inline Blocks, Tables, Bases, Properties, Media, MobileBar & Views Parity', () => {
  beforeEach(() => {
    window.localStorage.clear();
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 900, configurable: true });
  });

  it('renders InlineRichBlock for code, math, and foldable callout and opens Edit source', () => {
    const onEdit = vi.fn();
    const calloutText = '> [!warning]- Watch out\n> Keep backups fresh';
    const detected = detectInlineRichBlock(calloutText);
    expect(detected?.kind).toBe('callout');

    render(
      <InlineRichBlock
        block={{
          id: 'blk-callout',
          text: calloutText,
          indent: 0,
          isTask: false,
          done: false,
          tags: [],
          hasChildren: false,
        }}
        detected={detected!}
        onEditSource={onEdit}
      />,
    );

    const card = screen.getByTestId('inline-rich-block-blk-callout');
    expect(card).toHaveAttribute('data-kind', 'callout');
    expect(card).toHaveAttribute('data-collapsed', 'true');

    fireEvent.click(screen.getByTestId('inline-rich-fold-blk-callout'));
    expect(card).toHaveAttribute('data-collapsed', 'false');

    fireEvent.click(screen.getByTestId('inline-rich-edit-blk-callout'));
    expect(onEdit).toHaveBeenCalledTimes(1);
  });

  it('supports InteractiveTableBlock cell editing, formula bar, alignment, sort/filter popover & CSV export', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const table: RichTableBlock = {
      index: 0,
      startLine: 0,
      headers: ['Item', 'Cost'],
      alignments: ['left', 'right'],
      rows: [
        ['Server', '100'],
        ['Storage', '250'],
        ['Total', '=SUM(B1:B2)'],
      ],
      evaluatedCells: [
        [
          { value: 'Server', isFormula: false },
          { value: '100', isFormula: false },
        ],
        [
          { value: 'Storage', isFormula: false },
          { value: '250', isFormula: false },
        ],
        [
          { value: 'Total', isFormula: false },
          { value: '350', isFormula: true },
        ],
      ],
      hasFormulas: true,
    };

    render(<InteractiveTableBlock table={table} pageId="page-nocny2" />);

    expect(screen.getByTestId('rich-table-block-0')).toBeInTheDocument();
    const formulaCell = screen.getByTestId('itable-cell-2-1');
    fireEvent.click(formulaCell);

    expect(screen.getByTestId('itable-formula-bar')).toBeInTheDocument();
    expect(screen.getByTestId('itable-cellref')).toHaveTextContent('B3');
    expect(screen.getByTestId('itable-formula-preview')).toHaveTextContent('= 350');

    // Open column menu and filter rows
    fireEvent.click(screen.getByTestId('itable-col-menu-0'));
    const popover = screen.getByTestId('itable-sort-filter-popover');
    fireEvent.change(within(popover).getByTestId('itable-filter-input'), {
      target: { value: 'Storage' },
    });
    expect(screen.queryByTestId('itable-cell-0-0')).toBeNull();
    expect(screen.getByTestId('itable-cell-1-0')).toHaveTextContent('Storage');

    fireEvent.click(within(popover).getByTestId('itable-filter-clear'));
    expect(screen.getByTestId('itable-cell-0-0')).toHaveTextContent('Server');

    // Export CSV triggers toast
    fireEvent.click(screen.getByTestId('itable-export-csv'));
    await waitFor(() => {
      expect(useAppStore.getState().toasts.length).toBeGreaterThan(0);
    });
  });

  it('portals InteractiveTableBlock column popover above the fixed status bar when near the bottom edge', () => {
    const prevHeight = window.innerHeight;
    const prevWidth = window.innerWidth;
    Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: 600 });
    Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1000 });

    const statusBar = document.createElement('div');
    statusBar.dataset.testid = 'status-bar';
    vi.spyOn(statusBar, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 572,
      left: 0,
      top: 572,
      right: 1000,
      bottom: 600,
      width: 1000,
      height: 28,
      toJSON: () => ({}),
    });
    document.body.appendChild(statusBar);

    const table: RichTableBlock = {
      index: 0,
      startLine: 0,
      headers: ['Item', 'Cost'],
      alignments: ['left', 'right'],
      rows: [['Server', '100']],
      evaluatedCells: [
        [
          { value: 'Server', isFormula: false },
          { value: '100', isFormula: false },
        ],
      ],
      hasFormulas: false,
    };

    try {
      const { container } = render(<InteractiveTableBlock table={table} pageId="page-nocny2" />);
      const trigger = screen.getByTestId('itable-col-menu-0');
      vi.spyOn(trigger, 'getBoundingClientRect').mockReturnValue({
        x: 420,
        y: 500,
        left: 420,
        top: 500,
        right: 444,
        bottom: 524,
        width: 24,
        height: 24,
        toJSON: () => ({}),
      });

      fireEvent.click(trigger);
      const popover = screen.getByTestId('itable-sort-filter-popover');
      // Must portal to document.body so scrolling ancestors and lower stacking contexts never clip it
      expect(popover.parentElement).toBe(document.body);
      expect(container.contains(popover)).toBe(false);
      // Opening a portaled dialog must move keyboard focus inside the popover immediately
      expect(popover.contains(document.activeElement)).toBe(true);
      // Shared <Popover> flips above the anchor and stays clear of the status bar at y=572
      expect(popover).toHaveAttribute('data-placement', 'bottom-end');
      expect(popover.style.position).toBe('fixed');
      const topPx = Number.parseFloat(popover.style.top);
      expect(Number.isFinite(topPx)).toBe(true);
      expect(topPx).toBeGreaterThanOrEqual(8);
      // In jsdom layout is 0×0, so <Popover> positions with its 340 px estimated height:
      // top (156) + height (340) = 496 <= anchor.top (500) and strictly above status bar (572).
      const effectiveHeight = popover.style.maxHeight
        ? Number.parseFloat(popover.style.maxHeight)
        : 340;
      const popoverBottom = topPx + effectiveHeight;
      expect(popoverBottom).toBeLessThanOrEqual(500);
      expect(popoverBottom).toBeLessThanOrEqual(572);

      // Clicking inside the portaled popover keeps it open; Escape closes it and restores focus to trigger
      fireEvent.mouseDown(within(popover).getByTestId('itable-filter-input'));
      expect(screen.getByTestId('itable-sort-filter-popover')).toBeInTheDocument();

      fireEvent.keyDown(window, { key: 'Escape' });
      expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
      expect(document.activeElement).toBe(trigger);
    } finally {
      statusBar.remove();
      Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: prevHeight });
      Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: prevWidth });
    }
  });

  it('supports BaseBlockRenderer view switcher, columns picker, query editor & Kanban Add Card', async () => {
    const onCellSave = vi.fn().mockResolvedValue(undefined);
    const onCreateCard = vi.fn().mockResolvedValue(undefined);
    const block: RichBaseBlock = {
      index: 0,
      startLine: 0,
      title: 'Roadmap',
      kind: 'table',
      activeView: 0,
      views: [
        { index: 0, name: 'Table', kind: 'table' },
        { index: 1, name: 'Board', kind: 'board' },
      ],
      columns: [
        { id: 'title', label: 'Note', property: 'title', typeName: 'text', editable: false },
        { id: 'status', label: 'Status', property: 'status', typeName: 'text', editable: true },
        { id: 'priority', label: 'Priority', property: 'priority', typeName: 'text', editable: true },
      ],
      rows: [
        {
          path: 'p1.md',
          title: 'Design system',
          date: '2026-12-09',
          cells: [
            { text: 'Design system', pageId: 'p1.md', empty: false, markdown: '[[Design system]]', error: false },
            { text: 'In progress', empty: false, markdown: 'In progress', error: false },
            { text: 'High', empty: false, markdown: 'High', error: false },
          ],
        },
      ],
      groups: [
        { key: 'todo', label: 'Todo', value: 'Todo', droppable: true, rows: [] },
        { key: 'doing', label: 'In progress', value: 'In progress', droppable: true, rows: [0] },
      ],
      groupProperty: 'status',
      total: 1,
      limited: false,
    };

    const { rerender } = render(
      <BaseBlockRenderer
        block={block}
        querySource={'WHERE status != "done"'}
        onCellSave={onCellSave}
        onCreateCard={onCreateCard}
      />,
    );

    // Column visibility toggle
    fireEvent.click(screen.getByTestId('base-columns-btn'));
    expect(screen.getByTestId('base-columns-popover')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('base-column-toggle-priority'));
    expect(screen.queryByTestId('base-cell-p1.md-priority')).toBeNull();
    fireEvent.click(screen.getByTestId('base-columns-show-all'));
    expect(screen.getByTestId('base-cell-p1.md-priority')).toBeInTheDocument();

    // Query editor strip
    fireEvent.click(screen.getByTestId('base-query-toggle'));
    expect(screen.getByTestId('base-query-strip')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('base-query-run'));
    await waitFor(() => {
      expect(screen.getByTestId('base-query-status')).toBeInTheDocument();
    });

    // Switch to Board and add a card
    rerender(
      <BaseBlockRenderer
        block={{ ...block, kind: 'board', activeView: 1 }}
        onCellSave={onCellSave}
        onCreateCard={onCreateCard}
      />,
    );
    expect(screen.getByTestId('base-board-view')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('base-board-add-Todo'));
    fireEvent.change(screen.getByTestId('base-board-add-input'), {
      target: { value: 'Ship M6B' },
    });
    fireEvent.click(screen.getByTestId('base-board-add-confirm'));
    await waitFor(() => {
      expect(onCreateCard).toHaveBeenCalledWith('Ship M6B', 'status', 'Todo');
    });
  });

  it('renders ImageEmbed, PdfEmbedTile & MediaEmbedTile with resize, frame/backing & transcript seek', () => {
    const onResize = vi.fn();
    const onOpenPdf = vi.fn();

    render(
      <div>
        <ImageEmbed
          index={0}
          src="https://example.com/diagram.png"
          alt="Diagram"
          width={320}
          isWebImage
          onResizeWidth={onResize}
        />
        <PdfEmbedTile
          index={0}
          name="Spec.pdf"
          initialPage={2}
          totalPages={10}
          onOpenPdf={onOpenPdf}
        />
        <MediaEmbedTile
          index={0}
          kind="audio"
          src="/vault/memo.mp3"
          name="Voice memo"
          transcript={[
            { timeLabel: '00:12', seconds: 12, text: 'First takeaway' },
            { timeLabel: '01:05', seconds: 65, text: 'Action items' },
          ]}
        />
      </div>,
    );

    const imgFig = screen.getByTestId('image-embed-0');
    fireEvent.click(screen.getByTestId('image-frame-toggle-0'));
    expect(imgFig).toHaveAttribute('data-framed', 'true');
    fireEvent.click(screen.getByTestId('image-backing-toggle-0'));
    expect(imgFig).toHaveAttribute('data-backing', 'light');
    fireEvent.keyDown(screen.getByTestId('image-resize-handle-e-0'), { key: 'ArrowRight' });
    expect(onResize).toHaveBeenCalledWith(328);

    expect(screen.getByTestId('pdf-embed-page-badge-0')).toHaveTextContent('2 / 10');
    fireEvent.click(screen.getByTestId('pdf-embed-next-0'));
    expect(screen.getByTestId('pdf-embed-page-badge-0')).toHaveTextContent('3 / 10');
    fireEvent.click(screen.getByTestId('pdf-embed-open-0'));
    expect(onOpenPdf).toHaveBeenCalledWith(3);

    expect(screen.getByTestId('media-transcript-0')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('media-timestamp-0-1'));
    expect(screen.getByTestId('media-timestamp-0-1')).toHaveTextContent('01:05');
  });

  it('shows MobileKeyboardBar new M6B tools including mkb-ai, mkb-highlight, mkb-bullet, mkb-select & mkb-next-cell', () => {
    Object.defineProperty(window, 'innerWidth', { value: 390, configurable: true });
    render(
      <div>
        <textarea className="block-input" defaultValue="| A | B |" />
        <MobileKeyboardBar />
      </div>,
    );

    const ta = document.querySelector('textarea.block-input') as HTMLTextAreaElement;
    fireEvent.focusIn(ta);
    fireEvent.focus(ta);

    expect(screen.getByTestId('mobile-keyboard-bar')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-next-cell')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-ai')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-highlight')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-image')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-drawing')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-voice')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-bullet')).toBeInTheDocument();
    expect(screen.getByTestId('mkb-select')).toBeInTheDocument();
  });

  it('supports Typed Properties, Frontmatter toggle & Vault image cover tab in PageView', async () => {
    await bootApp('en');
    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const pageView = await screen.findByTestId('page-view');

    fireEvent.click(within(pageView).getByTestId('page-properties-toggle'));
    // Properties / Frontmatter segmented toggle
    expect(within(pageView).getByTestId('properties-frontmatter-toggle')).toBeInTheDocument();
    fireEvent.click(within(pageView).getByTestId('properties-view-tab-frontmatter'));
    const fmEditor = within(pageView).getByTestId('properties-frontmatter-editor');
    expect(fmEditor).toBeInTheDocument();
    fireEvent.change(fmEditor, { target: { value: 'status: active' } });
    fireEvent.click(within(pageView).getByTestId('properties-frontmatter-apply'));
    await waitFor(() => {
      expect(within(pageView).getByTestId('properties-frontmatter-status')).toBeInTheDocument();
    });

    // Cover picker -> Vault images tab
    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(within(pageView).getByTestId('page-icon-cover-btn'));
    const popover = await within(pageView).findByTestId('page-icon-cover-popover');
    fireEvent.click(within(popover).getByTestId('page-cover-tab-vault'));
    expect(within(popover).getByTestId('page-cover-vault-panel')).toBeInTheDocument();
    expect(within(popover).getByTestId('page-cover-vault-search')).toBeInTheDocument();
  });

  it('renders the JournalView stream without day sections, and its Date Jump dialog', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<JournalView />);

    await waitFor(() => {
      expect(screen.getByTestId('journal-stream-meta')).toHaveTextContent(/days? with notes/);
    });
    expect(screen.queryByTestId('journal-day-plan')).not.toBeInTheDocument();
    expect(screen.queryByTestId('journal-day-tasks')).not.toBeInTheDocument();
    expect(screen.queryByTestId('journal-year-ago')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('journal-jump-btn'));
    const dialog = await screen.findByTestId('journal-jump-dialog');
    expect(dialog).toBeInTheDocument();
    fireEvent.click(within(dialog).getByTestId('journal-jump-shortcut-yesterday'));
    expect(within(dialog).getByTestId('journal-jump-preview')).toBeInTheDocument();
  });

  it('supports AllPagesView search, sort, filters & bulk bar', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<AllPagesView />);

    await waitFor(() => {
      expect(screen.getByTestId('allpages-search-input')).toBeInTheDocument();
    });

    fireEvent.change(screen.getByTestId('allpages-sort-select'), { target: { value: 'words' } });
    fireEvent.click(screen.getByTestId('allpages-sort-direction'));
    fireEvent.click(screen.getByTestId('allpages-filter-orphans'));
    fireEvent.click(screen.getByTestId('allpages-filter-all'));

    const checkboxes = screen.getAllByRole('checkbox');
    expect(checkboxes.length).toBeGreaterThan(0);
    fireEvent.click(checkboxes[0]!);
    expect(screen.getByTestId('allpages-bulk-bar')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('allpages-bulk-clear'));
    expect(screen.queryByTestId('allpages-bulk-bar')).toBeNull();
  });

  it('supports TagsView hierarchical tree, bulk rename dialog & block snippets', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<TagsView />);

    await waitFor(() => {
      expect(screen.getByTestId('tags-tree')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('tags-rename-btn'));
    const dialog = await screen.findByTestId('tags-rename-dialog');
    expect(dialog).toBeInTheDocument();
    fireEvent.change(within(dialog).getByTestId('tags-rename-input'), {
      target: { value: 'work/renamed' },
    });
    fireEvent.click(within(dialog).getByTestId('tags-rename-confirm'));
    await waitFor(() => {
      expect(screen.queryByTestId('tags-rename-dialog')).toBeNull();
    });
  });

  it('supports SearchView visual query builder chips & saved searches strip', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<SearchView />);

    expect(screen.getByTestId('search-query-builder')).toBeInTheDocument();
    expect(screen.getByTestId('search-saved-strip')).toBeInTheDocument();

    // Add a visual filter chip: status:todo
    fireEvent.click(screen.getByTestId('search-add-filter-btn'));
    fireEvent.click(screen.getByTestId('search-filter-kind-status'));
    fireEvent.click(screen.getByTestId('search-filter-value-option-todo'));

    await waitFor(() => {
      expect(screen.getByTestId('search-filter-chip-0')).toHaveAttribute('data-filter-key', 'status');
    });

    // Save the search
    fireEvent.click(screen.getByTestId('search-saved-save-btn'));
    fireEvent.change(screen.getByTestId('search-saved-name-input'), {
      target: { value: 'Open work' },
    });
    fireEvent.click(screen.getByTestId('search-saved-save-confirm'));

    await waitFor(() => {
      expect(screen.getByTestId('search-saved-strip')).toHaveTextContent('Open work');
    });
  });
});

// ---------------------------------------------------------------------------------------------
// The Bases destination: a Kanban card added from the board stays on the board (it used to go
// through `appStore.createPage`, which navigates to the new page and unmounts BasesView), and the
// six view-kind tabs of a one-view base all stay visible and reachable.

interface KanbanCard {
  id: string;
  title: string;
  status: string;
}

const KANBAN_COLUMNS = ['Do zrobienia', 'W toku'];

function kanbanBlock(cards: KanbanCard[]): RichBaseBlock {
  const rows = cards.map((c) => ({
    path: c.id,
    title: c.title,
    cells: [
      { text: c.title, pageId: c.id, empty: false, markdown: `[[${c.title}]]`, error: false },
      { text: c.status, empty: !c.status, markdown: c.status, error: false },
    ],
  }));
  return {
    index: 0,
    startLine: 0,
    title: 'Zadania',
    path: 'Zadania.base',
    kind: 'board',
    activeView: 0,
    // One view: the header offers the six view kinds (Tabela … Mapa) as local tabs.
    views: [{ index: 0, name: 'Tablica', kind: 'board' }],
    columns: [
      { id: 'file.name', label: 'Strona', property: 'file.name', typeName: '', editable: false },
      { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
    ],
    rows,
    groups: KANBAN_COLUMNS.map((value) => ({
      key: value.toLowerCase(),
      label: value,
      value,
      droppable: true,
      rows: cards.flatMap((c, idx) => (c.status === value ? [idx] : [])),
    })),
    groupProperty: 'status',
    total: rows.length,
    limited: false,
  };
}

/** The mock backend with one base, `Zadania.base`, whose board is built from `cards`. */
function kanbanTransport(state: {
  cards: KanbanCard[];
  calls: Array<{ method: string; params: unknown }>;
  failCreate?: string;
}): RpcTransport {
  const inner = createMockTransport({ language: 'pl' });
  return {
    kind: inner.kind,
    subscribe: (listener) => inner.subscribe(listener),
    async call(method, params) {
      state.calls.push({ method, params });
      if (method === 'bases.list') {
        return {
          bases: [{ path: 'Zadania.base', name: 'Zadania', viewCount: 1, updatedAt: 'teraz' }],
        } as never;
      }
      if (method === 'bases.evaluate') {
        return {
          path: 'Zadania.base',
          yaml: 'filters:\n  and:\n    - file.hasTag("zadanie")\nviews:\n  - type: kanban\n    name: Tablica\n    groupBy: status\n',
          result: kanbanBlock(state.cards),
        } as never;
      }
      if (method === 'page.create' && state.failCreate) {
        throw new Error(state.failCreate);
      }
      const result = await inner.call(method, params);
      if (method === 'page.create') {
        const created = result as unknown as { id: string; title: string };
        state.cards.push({ id: created.id, title: created.title, status: '' });
      }
      if (method === 'page.setProperty') {
        const p = params as { pageId: string; key: string; value: string };
        const card = state.cards.find((c) => c.id === p.pageId);
        if (card && p.key === 'status') card.status = p.value;
      }
      return result;
    },
  } as RpcTransport;
}

describe('BasesView — Kanban card creation stays on the board, view-kind tabs never clip', () => {
  const originalCreatePage = useAppStore.getState().createPage;

  beforeEach(() => {
    window.localStorage.clear();
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 900, configurable: true });
  });

  afterEach(() => {
    useAppStore.setState({ createPage: originalCreatePage });
  });

  async function openKanbanBase(state: Parameters<typeof kanbanTransport>[0]) {
    const createPageSpy = vi.fn(originalCreatePage);
    useAppStore.setState({ createPage: createPageSpy });
    render(<App client={new BrulionClient(kanbanTransport(state))} />);
    await screen.findByTestId('journal-view');
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'bases' });
    });
    await screen.findByTestId('base-board-view');
    return createPageSpy;
  }

  async function addCard(column: string, title: string) {
    const col = screen.getByTestId(`base-board-col-${column}`);
    fireEvent.click(within(col).getByTestId(`base-board-add-${column}`));
    fireEvent.change(screen.getByTestId('base-board-add-input'), { target: { value: title } });
    await act(async () => {
      fireEvent.click(screen.getByTestId('base-board-add-confirm'));
    });
  }

  it('creates "Zadanie żółć" in "W toku" through page.create without leaving the board', async () => {
    const state = { cards: [] as KanbanCard[], calls: [] as Array<{ method: string; params: unknown }> };
    const createPageSpy = await openKanbanBase(state);
    const evaluatesBefore = state.calls.filter((c) => c.method === 'bases.evaluate').length;

    await addCard('W toku', 'Zadanie żółć');

    await waitFor(() => {
      expect(
        within(screen.getByTestId('base-board-col-W toku')).getByText('Zadanie żółć'),
      ).toBeInTheDocument();
    }, { timeout: 2000 });
    expect(within(screen.getByTestId('base-board-col-Do zrobienia')).queryByText('Zadanie żółć')).toBeNull();

    // The page was made with page.create, not appStore.createPage (which navigates away).
    expect(createPageSpy).not.toHaveBeenCalled();
    const create = state.calls.find((c) => c.method === 'page.create');
    expect(create?.params).toEqual({ title: 'Zadanie żółć' });
    const created = state.cards.find((c) => c.title === 'Zadanie żółć');
    expect(created).toBeDefined();
    // It gets the tag the base's filter asks for and the column's value.
    expect(state.calls.filter((c) => c.method === 'page.setProperty').map((c) => c.params)).toEqual([
      { pageId: created!.id, key: 'tags', value: 'zadanie', valueType: 'tags' },
      { pageId: created!.id, key: 'status', value: 'W toku' },
    ]);
    // The board was evaluated again after the card was added.
    const createIdx = state.calls.indexOf(create!);
    expect(state.calls.slice(createIdx).some((c) => c.method === 'bases.evaluate')).toBe(true);
    expect(state.calls.filter((c) => c.method === 'bases.evaluate').length).toBeGreaterThan(evaluatesBefore);

    // Still on Bases: no page was opened, the board is still mounted.
    expect(useAppStore.getState().activeDestination).toBe('bases');
    expect(useAppStore.getState().activePage?.id).not.toBe(created!.id);
    expect(screen.getByTestId('bases-view')).toBeInTheDocument();
    expect(screen.queryByTestId('page-view')).toBeNull();
  });

  it('ignores a blank card title and stays on the board when page.create fails', async () => {
    const state = {
      cards: [] as KanbanCard[],
      calls: [] as Array<{ method: string; params: unknown }>,
      failCreate: 'Brak miejsca na dysku — ąćęłńóśźż',
    };
    const createPageSpy = await openKanbanBase(state);

    await addCard('W toku', '   ');
    expect(state.calls.some((c) => c.method === 'page.create')).toBe(false);

    // The form stays open after a blank title; type a real one into it.
    fireEvent.change(screen.getByTestId('base-board-add-input'), {
      target: { value: 'Zadanie żółć' },
    });
    await act(async () => {
      fireEvent.click(screen.getByTestId('base-board-add-confirm'));
    });
    await waitFor(() => {
      expect(
        useAppStore.getState().toasts.some((t) => t.tone === 'danger' && t.message.includes('ąćęłńóśźż')),
      ).toBe(true);
    });
    expect(createPageSpy).not.toHaveBeenCalled();
    expect(state.calls.some((c) => c.method === 'page.setProperty')).toBe(false);
    expect(useAppStore.getState().activeDestination).toBe('bases');
    expect(screen.getByTestId('base-board-view')).toBeInTheDocument();
    expect(screen.queryByTestId('page-view')).toBeNull();
  });

  it('shows all six view-kind tabs (Tabela … Mapa) and switches between them', async () => {
    const state = {
      cards: [{ id: 'kanban-1', title: 'Zadanie żółć', status: 'W toku' }],
      calls: [] as Array<{ method: string; params: unknown }>,
    };
    await openKanbanBase(state);

    const tablist = screen.getByRole('tablist', { name: /widok|view/i });
    const tabs = within(tablist).getAllByRole('tab');
    expect(tabs.map((t) => t.textContent)).toEqual([
      'Tabela',
      'Tablica',
      'Galeria',
      'Kalendarz',
      'Lista',
      'Mapa',
    ]);

    const views: Array<[string, string]> = [
      ['table', 'base-table-view'],
      ['gallery', 'base-gallery-view'],
      ['calendar', 'base-calendar-view'],
      ['list', 'base-list-view'],
      ['map', 'base-map-view'],
      ['board', 'base-board-view'],
    ];
    for (const [kind, testId] of views) {
      fireEvent.click(screen.getByTestId(`base-view-tab-${kind}`));
      expect(screen.getByTestId(`base-view-tab-${kind}`)).toHaveAttribute('aria-selected', 'true');
      expect(within(tablist).getAllByRole('tab', { selected: true })).toHaveLength(1);
      expect(screen.getByTestId(testId)).toBeInTheDocument();
    }
    expect(useAppStore.getState().activeDestination).toBe('bases');
  });

  it('lets the view-kind tabs wrap instead of clipping them in a hidden scroller', async () => {
    const state = { cards: [] as KanbanCard[], calls: [] as Array<{ method: string; params: unknown }> };
    await openKanbanBase(state);
    const tablist = screen.getByRole('tablist', { name: /widok|view/i });

    // jsdom lays nothing out, so apply the sheets the tabs get their layout from (in the order
    // the app loads them) and read the cascaded values — on a desktop width and a phone width.
    const sheets = ['app.css', 'views-polish.css', 'rich-blocks-views.css'].map(readStylesheet);
    // BasesView's own sheet (imported by the view).
    const basesSheet = resolve(dirname(fileURLToPath(import.meta.url)), '../styles/views/BasesView.css');
    sheets.push(existsSync(basesSheet) ? readFileSync(basesSheet, 'utf8') : '');
    const style = document.createElement('style');
    document.head.appendChild(style);
    try {
      for (const width of [1200, 412]) {
        style.textContent = sheets
          .join('\n')
          // jsdom applies only `@media screen` blocks (and cascades by source order): keep the
          // max-width blocks that hold at this width as `screen`, turn the others off.
          .replace(/@media\s*\(max-width:\s*(\d+)px\)\s*\{/g, (_m, px: string) =>
            width <= Number(px) ? '@media screen {' : '@media print {',
          );
        const css = getComputedStyle(tablist);
        // A wrapping row of tabs, or (on a phone) a grid of cells: never one clipped row.
        if (css.display === 'grid') {
          expect(css.gridTemplateColumns, `grid at ${width}px`).toMatch(/repeat\(auto-fit/);
        } else {
          expect(css.flexWrap, `flex-wrap at ${width}px`).toBe('wrap');
        }
        expect(css.overflowX, `overflow-x at ${width}px`).not.toMatch(/auto|scroll|hidden/);
        expect(css.minWidth, `min-width at ${width}px`).toMatch(/^0(px)?$/);
        for (const tab of within(tablist).getAllByRole('tab')) {
          const tabCss = getComputedStyle(tab);
          expect(tabCss.whiteSpace).toBe('nowrap');
          expect(tabCss.minWidth, `tab min-width at ${width}px`).toMatch(/^0(px)?$/);
        }
      }
    } finally {
      style.remove();
    }
  });
});
