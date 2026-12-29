import { act, cleanup, fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock, TaskSection, TreeListResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { readRawStylesheet } from '@/test/stylesheets';
import { AllPagesView } from '@/views/AllPagesView';
import { TasksView } from '@/views/TasksView';
import { BlockOutliner } from './BlockOutliner';
import { GlobalReplaceModal } from './GlobalReplaceModal';

function makeScrollViewport(height = 600) {
  const scroller = document.createElement('div');
  scroller.style.overflowY = 'auto';
  Object.defineProperty(scroller, 'clientHeight', { value: height, configurable: true });
  Object.defineProperty(scroller, 'offsetHeight', { value: height, configurable: true });
  Object.defineProperty(scroller, 'scrollHeight', { value: 25000, configurable: true, writable: true });
  scroller.scrollTop = 0;
  document.body.appendChild(scroller);
  return scroller;
}

function makeBlocks(count: number, markerIdx?: number, markerText?: string): EditorBlock[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `blk-${i}`,
    indent: 0,
    text: i === markerIdx && markerText ? markerText : `Block ${i} — ąćęłńóśźż`,
    hasChildren: false,
  }));
}

function makeTaskSections(count: number): TaskSection[] {
  return [
    {
      key: 'today',
      items: Array.from({ length: count }, (_, i) => ({
        id: `task-${i}`,
        pageId: `page-${i % 10}`,
        pageTitle: `Strona ${i % 10}`,
        blockId: `tb-${i}`,
        text: `Zadanie ${i} — Zażółć gęślą jaźń`,
        done: false,
        status: 'todo',
        overdue: false,
        section: 'today',
        tags: [],
      })),
    },
  ];
}

function makeTree(pageCount: number): TreeListResult {
  return {
    favorites: [],
    recent: [],
    openTasks: 0,
    overdueTasks: 0,
    totalPages: pageCount,
    folders: [
      {
        id: 'folder-notes',
        name: 'Notatki',
        pageCount,
        pages: Array.from({ length: pageCount }, (_, i) => ({
          id: `p-${i}`,
          title: `Strona ${String(i).padStart(4, '0')} — źdźbło`,
          path: `pages/p-${i}.md`,
          folderId: 'folder-notes',
          folderName: 'Notatki',
          updatedAt: '2026-12-29 10:00',
          openTasks: 0,
          overdueTasks: 0,
        })),
      },
    ],
  };
}

describe('Long list virtualization & WebKitGTK perf optimizations', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute('data-mobile-shell');
    document.documentElement.removeAttribute('data-replace-modal-open');
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true, writable: true });
    window.dispatchEvent(new Event('resize'));
    useAppStore.setState({
      language: 'pl',
      spellEnabled: false,
      runEditorCommand: vi.fn(async (pageId: string) => ({
        pageId,
        mode: 'outline' as const,
        source: '',
        blocks: [],
      })),
      loadTasks: vi.fn(async () => {}),
      loadSavedTaskQueries: vi.fn(async () => {}),
      loadPagesMeta: vi.fn(async () => []),
      loadCaldavConfig: vi.fn(async () => {}),
    });
  });

  afterEach(() => {
    cleanup();
    document.body.innerHTML = '';
    document.documentElement.removeAttribute('data-replace-modal-open');
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  it('virtualizes a 500-block BlockOutliner, updates on scroll, and mounts Ctrl+F target #450 with Polish diacritics', async () => {
    const scroller = makeScrollViewport(600);
    const needle = 'Zażółć gęślą jaźń';
    const blocks = makeBlocks(500, 450, `Cel wyszukiwania: ${needle}`);

    const { rerender } = render(
      <BlockOutliner pageId="long-page" pageTitle="Długa notatka" blocks={blocks} />,
      { container: scroller },
    );

    const initialRows = scroller.querySelectorAll('.block-row');
    expect(initialRows.length).toBeGreaterThan(0);
    expect(initialRows.length).toBeLessThan(120);
    expect(scroller.querySelector('[data-block-id="blk-0"]')).not.toBeNull();
    expect(scroller.querySelector('[data-block-id="blk-450"]')).toBeNull();

    // Scroll to middle (~50%) and verify window advances
    await act(async () => {
      scroller.scrollTop = 9000;
      fireEvent.scroll(scroller);
    });
    const midRows = scroller.querySelectorAll('.block-row');
    expect(midRows.length).toBeGreaterThan(0);
    expect(midRows.length).toBeLessThan(120);
    expect(scroller.querySelector('[data-block-id="blk-0"]')).toBeNull();
    expect(scroller.querySelector('[data-block-id="blk-250"]')).not.toBeNull();

    // Ctrl+F jump to block #450 with Polish diacritics mounts it with .find-mark--active
    await act(async () => {
      rerender(
        <BlockOutliner
          pageId="long-page"
          pageTitle="Długa notatka"
          blocks={blocks}
          findQuery={needle}
          activeFindGlobalIndex={0}
        />,
      );
    });

    const targetRow = scroller.querySelector('[data-block-id="blk-450"]');
    expect(targetRow).not.toBeNull();
    expect(targetRow?.querySelector('.find-mark--active')?.textContent).toBe(needle);
    expect(scroller.querySelectorAll('.block-row').length).toBeLessThan(120);
  });

  it('keeps small BlockOutliner notes (<= 200 blocks) fully mounted without virtualization spacers', () => {
    const scroller = makeScrollViewport(600);
    const blocks = makeBlocks(50);

    render(<BlockOutliner pageId="short-page" pageTitle="Krótka" blocks={blocks} />, {
      container: scroller,
    });

    expect(scroller.querySelectorAll('.block-row').length).toBe(50);
    expect(scroller.querySelector('.virtual-spacer')).toBeNull();
  });

  it('virtualizes a 400-row TasksView on desktop and skips hidden mobile swipe action DOM and SVGs', async () => {
    const scroller = makeScrollViewport(600);
    useAppStore.setState({
      taskSections: makeTaskSections(400),
      taskCounts: { all: 400, open: 400, overdue: 0, today: 400, reminder: 0, done: 0 },
    });

    render(<TasksView />, { container: scroller });

    const rows = scroller.querySelectorAll('.task-row');
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThan(120);
    expect(scroller.querySelectorAll('.task-swipe-actions').length).toBe(0);
    expect(scroller.querySelectorAll('[data-testid^="task-swipe-tomorrow-"]').length).toBe(0);
    expect(scroller.querySelectorAll('[data-testid^="task-swipe-complete-"]').length).toBe(0);

    // Scroll down and verify mounted slice updates
    await act(async () => {
      scroller.scrollTop = 14000;
      fireEvent.scroll(scroller);
    });
    expect(scroller.querySelectorAll('.task-row').length).toBeLessThan(120);
    expect(scroller.querySelector('[data-testid="task-row-task-0"]')).toBeNull();
    expect(scroller.querySelector('[data-testid="task-row-task-200"]')).not.toBeNull();
  });

  it('virtualizes a 400-row AllPagesView and updates mounted rows on scroll', async () => {
    const scroller = makeScrollViewport(600);
    useAppStore.setState({
      tree: makeTree(400),
      pagesMeta: [],
    });

    render(<AllPagesView />, { container: scroller });

    const initialRows = scroller.querySelectorAll('.ap-row');
    expect(initialRows.length).toBeGreaterThan(0);
    expect(initialRows.length).toBeLessThan(120);
    expect(scroller.querySelector('[data-testid="allpages-row-p-0"]')).not.toBeNull();
    expect(scroller.querySelector('[data-testid="allpages-row-p-350"]')).toBeNull();

    await act(async () => {
      scroller.scrollTop = 11000;
      fireEvent.scroll(scroller);
    });
    const scrolledRows = scroller.querySelectorAll('.ap-row');
    expect(scrolledRows.length).toBeGreaterThan(0);
    expect(scrolledRows.length).toBeLessThan(120);
    expect(scroller.querySelector('[data-testid="allpages-row-p-0"]')).toBeNull();
    expect(scroller.querySelector('[data-testid="allpages-row-p-250"]')).not.toBeNull();
  });

  it('replaces targeted :has() selectors with explicit classes and data attributes', () => {
    const replaceCss = readRawStylesheet('views/GlobalReplaceModal.css');
    expect(replaceCss).not.toContain(':has(.replace-modal)');
    expect(replaceCss).toContain("[data-replace-modal-open='true']");

    const agentsCss = readRawStylesheet('agents-unified.css');
    expect(agentsCss).not.toContain('.app-shell:has(.agents-unified)');
    expect(agentsCss).toContain("[data-agents-unified='true']");

    const outlinerCss = readRawStylesheet('editor-outliner.css');
    expect(outlinerCss).not.toContain('.block-row:has(.irb)');
    expect(outlinerCss).not.toContain('.block-row:has(.b-footnote-def)');
    expect(outlinerCss).toContain('.block-row--has-rich .block-actions-btn');
    expect(outlinerCss).toContain('.block-row--footnote-def');
  });

  it('sets data-replace-modal-open on documentElement while GlobalReplaceModal is open', () => {
    useAppStore.setState({ globalReplaceOpen: true });
    const { unmount } = render(<GlobalReplaceModal />);
    expect(document.documentElement.getAttribute('data-replace-modal-open')).toBe('true');

    act(() => useAppStore.setState({ globalReplaceOpen: false }));
    expect(document.documentElement.getAttribute('data-replace-modal-open')).toBeNull();

    act(() => useAppStore.setState({ globalReplaceOpen: true }));
    expect(document.documentElement.getAttribute('data-replace-modal-open')).toBe('true');

    unmount();
    expect(document.documentElement.getAttribute('data-replace-modal-open')).toBeNull();
  });

  it('marks footnote definition rows and rich block rows with explicit classes', () => {
    const blocks: EditorBlock[] = [
      { id: 'fn-1', indent: 0, text: '[^1]: Przypis żółć ąćęłńóśźż', hasChildren: false },
      { id: 'rich-1', indent: 0, text: '> [!note] Uwaga\n> Treść', hasChildren: false },
    ];
    render(<BlockOutliner pageId="cls-page" pageTitle="Klasy" blocks={blocks} />);
    expect(document.querySelector('[data-block-id="fn-1"]')).toHaveClass('block-row--footnote-def');
    expect(document.querySelector('[data-block-id="rich-1"]')).toHaveClass('block-row--has-rich');
  });

  it('keeps off-screen dependency chips unmounted at scrollTop=0 in a 400-task list and live-updates them when scrolled into view', async () => {
    const scroller = makeScrollViewport(600);
    const makeDepsSections = (fundDone: boolean): TaskSection[] => {
      const filler = Array.from({ length: 360 }, (_, i) => ({
        id: `Dużo zadań.md#L${i + 2}`,
        pageId: 'Dużo zadań.md',
        pageTitle: 'Dużo zadań',
        blockId: `d-${i}`,
        text: `Dużo ${String(i + 1).padStart(3, '0')}`,
        done: false,
        status: 'todo' as const,
        overdue: false,
        section: 'later' as const,
        tags: [],
      }));
      const chainPrefix = 'Łańcuch zależności.md';
      const chainItems = [
        {
          id: `${chainPrefix}#L2`,
          pageId: chainPrefix,
          pageTitle: 'Łańcuch zależności',
          blockId: 'c-2',
          text: 'Wylać fundament',
          done: fundDone,
          status: (fundDone ? 'done' : 'todo') as 'done' | 'todo',
          overdue: false,
          section: 'later' as const,
          tags: [],
        },
        {
          id: `${chainPrefix}#L3`,
          pageId: chainPrefix,
          pageTitle: 'Łańcuch zależności',
          blockId: 'c-3',
          text: 'Postawić ściany',
          done: false,
          status: 'todo' as const,
          overdue: false,
          section: 'later' as const,
          tags: [],
          dependsOn: [
            {
              id: 'fund',
              taskId: `${chainPrefix}#L2`,
              text: 'Wylać fundament',
              state: (fundDone ? 'closed' : 'open') as 'closed' | 'open',
            },
          ],
        },
        {
          id: `${chainPrefix}#L4`,
          pageId: chainPrefix,
          pageTitle: 'Łańcuch zależności',
          blockId: 'c-4',
          text: 'Dach',
          done: false,
          status: 'todo' as const,
          overdue: false,
          section: 'later' as const,
          tags: [],
          dependsOn: [
            {
              id: 'fund',
              taskId: `${chainPrefix}#L2`,
              text: 'Wylać fundament',
              state: (fundDone ? 'closed' : 'open') as 'closed' | 'open',
            },
            { id: 'brak', state: 'missing' as const },
          ],
        },
        {
          id: `${chainPrefix}#L5`,
          pageId: chainPrefix,
          pageTitle: 'Łańcuch zależności',
          blockId: 'c-5',
          text: 'Kura',
          done: false,
          status: 'todo' as const,
          overdue: false,
          section: 'later' as const,
          tags: [],
          dependencyCycle: true,
        },
      ];
      return [{ key: 'later', items: [...filler, ...chainItems] }];
    };

    useAppStore.setState({
      taskSections: makeDepsSections(false),
      taskCounts: { all: 364, open: 364, overdue: 0, today: 0, reminder: 0, done: 0 },
    });
    render(<TasksView />, { container: scroller });

    // At scrollTop = 0, rows past index 359 are intentionally unmounted by virtualization.
    expect(scroller.querySelector('[data-testid="task-dep-open-Łańcuch zależności.md#L3-fund"]')).toBeNull();

    // Scroll down to bring the dependency chain into view.
    await act(async () => {
      scroller.scrollTop = 24800;
      fireEvent.scroll(scroller);
    });
    expect(scroller.querySelector('[data-testid="task-dep-open-Łańcuch zależności.md#L3-fund"]')).not.toBeNull();
    expect(scroller.querySelector('[data-testid="task-dep-open-Łańcuch zależności.md#L4-fund"]')).not.toBeNull();
    expect(scroller.querySelector('[data-testid="task-dep-missing-Łańcuch zależności.md#L4-brak"]')).not.toBeNull();
    expect(scroller.querySelector('[data-testid="task-dep-cycle-Łańcuch zależności.md#L5"]')).not.toBeNull();

    // Live update from disk marks the blocker done without reload.
    await act(async () => {
      useAppStore.setState({ taskSections: makeDepsSections(true) });
    });
    expect(scroller.querySelector('[data-testid="task-dep-closed-Łańcuch zależności.md#L3-fund"]')).not.toBeNull();
    expect(scroller.querySelector('[data-testid="task-dep-closed-Łańcuch zależności.md#L4-fund"]')).not.toBeNull();
    expect(scroller.querySelector('[data-testid="task-dep-open-Łańcuch zależności.md#L3-fund"]')).toBeNull();
  });

  it('does not yank scroll back to a selected off-screen row when taskSections refreshes in a virtualized TasksView', async () => {
    const scroller = makeScrollViewport(600);
    useAppStore.setState({
      taskSections: makeTaskSections(400),
      taskCounts: { all: 400, open: 400, overdue: 0, today: 400, reminder: 0, done: 0 },
    });
    render(<TasksView />, { container: scroller });

    // Scroll to row 300 and select it.
    await act(async () => {
      scroller.scrollTop = 20400;
      fireEvent.scroll(scroller);
    });
    const row300 = scroller.querySelector('[data-testid="task-row-task-300"]');
    expect(row300).not.toBeNull();
    await act(async () => {
      fireEvent.click(row300!);
    });

    // Scroll back to top of list.
    await act(async () => {
      scroller.scrollTop = 0;
      fireEvent.scroll(scroller);
    });
    expect(scroller.scrollTop).toBe(0);

    // Refresh taskSections (as happens when typing a filter search).
    await act(async () => {
      useAppStore.setState({ taskSections: makeTaskSections(400) });
    });
    expect(scroller.scrollTop).toBe(0);
  });
});
