import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RichBaseBlock, type RichTableBlock } from '@/rpc';
import { InlineRichBlock, detectInlineRichBlock } from '@/shell/InlineRichBlock';
import { InteractiveTableBlock } from '@/shell/InteractiveTableBlock';
import { ImageEmbed, MediaEmbedTile, PdfEmbedTile } from '@/shell/MediaEmbedTiles';
import { MobileKeyboardBar } from '@/shell/MobileKeyboardBar';
import { useAppStore } from '@/store/appStore';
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
