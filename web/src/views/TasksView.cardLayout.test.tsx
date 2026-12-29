import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TaskItem, TaskSection } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { TasksView } from './TasksView';

function box(top: number, height: number): DOMRect {
  return {
    top,
    bottom: top + height,
    left: 0,
    right: 600,
    width: 600,
    height,
    x: 0,
    y: top,
    toJSON: () => ({}),
  } as DOMRect;
}

const SAMPLE_TASK: TaskItem = {
  id: 'Projekty/Lista.md#L2',
  pageId: 'Projekty/Lista.md',
  pageTitle: 'Lista zadań',
  text: 'Sprawdzić układ karty — zażółć gęślą jaźń',
  done: false,
  status: 'todo',
  section: 'today',
  tags: [],
};

const SAMPLE_SECTIONS: TaskSection[] = [
  {
    key: 'today',
    items: [SAMPLE_TASK],
  },
];

describe('TasksView card layout', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    window.localStorage.clear();
    useAppStore.setState({
      language: 'pl',
      taskFilter: 'all',
      taskListParams: { filter: 'all', query: '' },
      taskSections: SAMPLE_SECTIONS,
      taskCounts: { all: 1, done: 0, open: 1, overdue: 0, reminder: 0, today: 1 },
      taskAvailableTags: [],
      taskAvailablePages: [{ id: 'Projekty/Lista.md', title: 'Lista zadań', count: 1 }],
      taskQueryText: '',
      savedTaskQueries: [],
      loadTasks: vi.fn(async () => {}),
      toggleTask: vi.fn(async () => {}),
      updateTask: vi.fn(async () => null),
      getTasksTimeSummary: vi.fn(async () => ({
        rows: [],
        tasks: 0,
        totalLabel: '0m',
        totalSeconds: 0,
      })),
      loadSavedTaskQueries: vi.fn(async () => {}),
      saveTaskQuery: vi.fn(async () => []),
      deleteTaskQuery: vi.fn(async () => {}),
      addTask: vi.fn(async () => {}),
      openPage: vi.fn(async () => {}),
      navigate: vi.fn(async () => {}),
      followLink: vi.fn(async () => {}),
      loadCaldavConfig: vi.fn(async () => {}),
      syncCaldavNow: vi.fn(async () => ({
        ok: true,
        eventsSynced: 0,
        tasksPulled: 0,
        tasksPushed: 0,
        tasksSynced: false,
        failedSources: 0,
        message: '',
      })),
      pushToast: vi.fn(),
    });
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    useAppStore.setState(initialState);
    window.localStorage.clear();
  });

  describe('a change above the list or of the pane', () => {
    /** The pane's top edge in the window, as at 1200×800. */
    const PANE_TOP = 36;
    const GAP = 8;
    const FAR = 20;
    const taskAt = (index: number): TaskItem => ({
      ...SAMPLE_TASK,
      id: `Projekty/Lista.md#L${index + 2}`,
      text: `Zadanie numer ${index + 1} — zażółć gęślą jaźń`,
    });
    const idAt = (index: number) => taskAt(index).id;

    let paneHeight = 732;
    let paneScroll = 0;
    let resizePane: () => void = () => {};
    let style: HTMLStyleElement;

    /** The view laid out by hand (jsdom has no layout), with the sizes measured at 1200×800. */
    function layOut(el: HTMLElement): DOMRect | null {
      const shown = (testId: string) => document.querySelector(`[data-testid="${testId}"]`) !== null;
      const picker = shown('tasks-reminder-presets') ? 44 : 0;
      const list =
        195 + picker + (shown('tasks-filter-panel') ? 290 : 0) + (shown('tasks-active-filters') ? 28 : 0);
      const at = (y: number, height: number) => box(PANE_TOP + y - paneScroll, height);
      const testId = el.getAttribute('data-testid') ?? '';
      if (el.classList.contains('shell-sheet')) return box(PANE_TOP, paneHeight);
      if (testId === 'tasks-view') return at(0, 5000);
      if (testId === 'tasks-quick-reminder-btn') return at(80, 28);
      if (testId === 'tasks-filter-toggle') return at(144 + picker, 28);
      if (testId === 'tasks-filter-search') return at(207 + picker, 34);
      if (testId === 'task-detail-card') {
        // Sticky at the pane's lower edge, but never above the list's own top.
        const height = Math.min(337, Math.round(paneHeight * 0.46));
        return box(Math.max(PANE_TOP + list + 12 - paneScroll, PANE_TOP + paneHeight - GAP - height), height);
      }
      const row = /^task-row-Projekty\/Lista\.md#L(\d+)$/.exec(testId);
      if (row) return at(list + 33 + (Number(row[1]) - 2) * 62, 61);
      return null;
    }

    const rect = (testId: string) => screen.getByTestId(testId).getBoundingClientRect();
    const paneBottom = () => PANE_TOP + paneHeight;
    const inPane = (testId: string) =>
      rect(testId).top >= PANE_TOP && rect(testId).bottom <= paneBottom();
    const cardIsWhole = () => rect('task-detail-card').bottom + GAP <= paneBottom();

    function scrollTo(y: number) {
      const pane = document.querySelector('.shell-sheet')!;
      pane.scrollTop = y;
      fireEvent.scroll(pane);
    }

    function renderTasks({ filters = false }: { filters?: boolean } = {}) {
      window.localStorage.setItem('brulion:tasks:filterPanelOpen', String(filters));
      const { container } = render(
        <main className="shell-sheet" style={{ overflowY: 'auto' }}>
          <TasksView />
        </main>,
      );
      expect(container.querySelector('[data-testid="tasks-filter-panel"]') !== null).toBe(filters);
    }

    const pick = (index: number) => fireEvent.click(screen.getByTestId(`task-row-text-${idAt(index)}`));

    beforeEach(() => {
      paneHeight = 732;
      paneScroll = 0;
      vi.stubGlobal(
        'ResizeObserver',
        class {
          constructor(callback: () => void) {
            resizePane = callback;
          }
          observe() {}
          unobserve() {}
          disconnect() {}
        },
      );
      // The card docked at the bottom of a narrow column (views-polish.css).
      style = document.createElement('style');
      style.textContent = '.task-detail-card { top: auto; bottom: 8px; }';
      document.head.append(style);
      const protoRect = HTMLElement.prototype.getBoundingClientRect;
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
        this: HTMLElement,
      ) {
        return layOut(this) ?? protoRect.call(this);
      });
      const isPane = (el: Element) => el.classList.contains('shell-sheet');
      vi.spyOn(Element.prototype, 'clientHeight', 'get').mockImplementation(function (this: Element) {
        return isPane(this) ? paneHeight : 0;
      });
      vi.spyOn(Element.prototype, 'scrollHeight', 'get').mockImplementation(function (this: Element) {
        return isPane(this) ? 5000 : 0;
      });
      vi.spyOn(Element.prototype, 'scrollTop', 'get').mockImplementation(() => paneScroll);
      vi.spyOn(Element.prototype, 'scrollTop', 'set').mockImplementation((value: number) => {
        paneScroll = value;
      });
      useAppStore.setState({
        taskSections: [{ key: 'today', items: Array.from({ length: 24 }, (_, i) => taskAt(i)) }],
        loadTasks: vi.fn(async (_filter, query) => {
          useAppStore.setState({ taskListParams: { filter: 'all', query: query ?? '' } });
        }),
      });
    });

    afterEach(() => {
      vi.restoreAllMocks();
      style.remove();
    });

    it('opening the filters brings the card up beside the first row, as far as "Filters" stays in the pane', () => {
      renderTasks();
      pick(0);
      expect(paneScroll).toBe(0);
      fireEvent.click(screen.getByTestId('tasks-filter-toggle'));
      expect(cardIsWhole()).toBe(true);
      // The row lacks more than that; the button is at the pane's top by then.
      expect(rect('tasks-filter-toggle').top).toBe(PANE_TOP + GAP);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it('the filters win where they and the card do not both fit', () => {
      paneHeight = 560;
      renderTasks();
      pick(0);
      fireEvent.click(screen.getByTestId('tasks-filter-toggle'));
      expect(cardIsWhole()).toBe(false);
      expect(rect('tasks-filter-toggle').top).toBe(PANE_TOP + GAP);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it('filters opened with a key stay in the pane, although no control of theirs was used', () => {
      renderTasks();
      pick(0);
      fireEvent.keyDown(document.body, { key: 'f' });
      expect(cardIsWhole()).toBe(true);
      expect(inPane('tasks-filter-toggle')).toBe(true);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it('filters opened with a key keep their search in the pane when "Filters" has just left it', () => {
      renderTasks();
      scrollTo(175);
      expect(rect('tasks-filter-toggle').bottom).toBeLessThan(PANE_TOP);
      pick(2);
      expect(paneScroll).toBe(175);
      fireEvent.keyDown(document.body, { key: 'f' });
      expect(rect('tasks-filter-search').top).toBe(PANE_TOP + GAP);
    });

    it('a click on an empty place of the view does not hold the card back', () => {
      renderTasks();
      pick(0);
      fireEvent.click(screen.getByTestId('tasks-view'));
      fireEvent.keyDown(document.body, { key: 'f' });
      expect(cardIsWhole()).toBe(true);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it('the control just used stays in the pane where it stands above "Filters"', () => {
      // Tall enough for a part of the row above the card, until the reminder's times push it down.
      paneHeight = 880;
      renderTasks({ filters: true });
      pick(0);
      scrollTo(0);
      fireEvent.click(screen.getByTestId('tasks-quick-reminder-btn'));
      expect(screen.getByTestId('tasks-reminder-presets')).toBeInTheDocument();
      expect(rect('tasks-quick-reminder-btn').top).toBe(PANE_TOP + GAP);
    });

    it('opening the filters does not go to a picked row far from what the user looks at', () => {
      renderTasks();
      pick(FAR);
      // The pick itself does: the row was wholly below the card.
      expect(rect(`task-row-${idAt(FAR)}`).bottom + GAP).toBe(rect('task-detail-card').top);
      scrollTo(0);
      fireEvent.click(screen.getByTestId('tasks-filter-toggle'));
      expect(paneScroll).toBe(0);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it('a row that only the card covers counts as out of sight', () => {
      renderTasks();
      pick(6);
      scrollTo(0);
      expect(rect(`task-row-${idAt(6)}`).top).toBeGreaterThan(rect('task-detail-card').top);
      expect(rect(`task-row-${idAt(6)}`).bottom).toBeLessThan(paneBottom());
      fireEvent.click(screen.getByTestId('tasks-filter-toggle'));
      expect(paneScroll).toBe(0);
    });

    it('typing a search does not go to a picked row far below', async () => {
      renderTasks({ filters: true });
      pick(FAR);
      scrollTo(0);
      const search = screen.getByTestId('tasks-filter-search');
      search.focus();
      fireEvent.change(search, { target: { value: 'zadanie' } });
      expect(await screen.findByTestId('tasks-active-filter-search')).toBeInTheDocument();
      expect(paneScroll).toBe(0);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it('typing a search that refreshes taskSections does not yank scroll back to a picked row far below', async () => {
      useAppStore.setState({
        loadTasks: vi.fn(async (_filter, query) => {
          // Real tasks.list returns a fresh taskSections array reference on every search.
          useAppStore.setState({
            taskListParams: { filter: 'all', query: query ?? '' },
            taskSections: [{ key: 'today', items: Array.from({ length: 24 }, (_, i) => taskAt(i)) }],
          });
        }),
      });
      renderTasks({ filters: true });
      pick(FAR);
      scrollTo(0);
      const search = screen.getByTestId('tasks-filter-search');
      search.focus();
      fireEvent.change(search, { target: { value: 'zadanie' } });
      expect(await screen.findByTestId('tasks-active-filter-search')).toBeInTheDocument();
      expect(paneScroll).toBe(0);
      expect(inPane('tasks-filter-toggle')).toBe(true);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it('typing a search beside the picked row moves nothing, though its pill pushes the row down', async () => {
      // Tall enough for a part of the row above the card.
      paneHeight = 880;
      renderTasks({ filters: true });
      pick(0);
      scrollTo(0);
      expect(rect(`task-row-${idAt(0)}`).top).toBeLessThan(rect('task-detail-card').top);
      const search = screen.getByTestId('tasks-filter-search');
      search.focus();
      fireEvent.change(search, { target: { value: 'zadanie' } });
      expect(await screen.findByTestId('tasks-active-filter-search')).toBeInTheDocument();
      expect(paneScroll).toBe(0);
    });

    it('a pane made lower while the search has the focus does not go to a picked row far below', () => {
      renderTasks({ filters: true });
      pick(FAR);
      scrollTo(0);
      screen.getByTestId('tasks-filter-search').focus();
      paneHeight = Math.round(paneHeight * 0.6);
      act(() => resizePane());
      expect(paneScroll).toBe(0);
      expect(inPane('tasks-filter-search')).toBe(true);
      expect(
        screen.getByTestId('tasks-workspace-host').style.getPropertyValue('--tasks-pane-height'),
      ).toBe(`${paneHeight}px`);
    });

    it('a pane made lower beside the picked row gives the card what the filters leave', () => {
      paneHeight = 1000;
      renderTasks({ filters: true });
      pick(0);
      expect(paneScroll).toBe(0);
      paneHeight = 600;
      act(() => resizePane());
      expect(rect('tasks-filter-toggle').top).toBe(PANE_TOP + GAP);
      expect(inPane('tasks-filter-search')).toBe(true);
    });

    it("a pane made lower by a phone's keyboard moves nothing under who types above the list", () => {
      paneHeight = 1000;
      renderTasks({ filters: true });
      pick(0);
      screen.getByTestId('tasks-filter-search').focus();
      paneHeight = 600;
      act(() => resizePane());
      expect(paneScroll).toBe(0);
      expect(inPane('tasks-filter-search')).toBe(true);
    });
  });

  it('tracks pane height on --tasks-pane-height including short non-scrolling lists and ResizeObserver shrinks', () => {
    let resizeCallback: ResizeObserverCallback | null = null;
    const observe = vi.fn();
    const disconnect = vi.fn();
    vi.stubGlobal(
      'ResizeObserver',
      class FakeResizeObserver {
        constructor(cb: ResizeObserverCallback) {
          resizeCallback = cb;
        }
        observe = observe;
        unobserve = vi.fn();
        disconnect = disconnect;
      },
    );

    let paneHeight = 365;
    let paneScroll = 0;

    // Pre-create wrapper element so pane.clientHeight is already 365 during initial mount layout effect.
    const pane = document.createElement('main');
    pane.className = 'shell-sheet';
    pane.style.overflowY = 'auto';
    Object.defineProperty(pane, 'scrollHeight', { value: 365, configurable: true });
    Object.defineProperty(pane, 'clientHeight', {
      get: () => paneHeight,
      configurable: true,
    });
    Object.defineProperty(pane, 'clientWidth', { value: 600, configurable: true });
    Object.defineProperty(pane, 'scrollTop', {
      get: () => paneScroll,
      set: (value: number) => {
        paneScroll = value;
      },
      configurable: true,
    });
    document.body.appendChild(pane);

    const protoRect = HTMLElement.prototype.getBoundingClientRect;
    const rectSpy = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const testId = this.getAttribute('data-testid');
      if (this === pane) {
        return box(100, paneHeight);
      }
      if (testId === `task-row-${SAMPLE_TASK.id}`) {
        return box(220 - paneScroll, 40);
      }
      if (testId === 'task-detail-card') {
        const lacks = paneHeight < 365 ? Math.max(0, 80 - paneScroll) : 0;
        return box(100 + paneHeight - 8 - 100 + lacks, 100);
      }
      return protoRect.call(this);
    });

    try {
      const { unmount } = render(<TasksView />, { container: pane });

      const host = within(pane).getByTestId('tasks-workspace-host');
      expect(host.style.getPropertyValue('--tasks-pane-height')).toBe('365px');
      expect(observe).toHaveBeenCalledWith(pane);

      fireEvent.click(within(pane).getByTestId(`task-row-text-${SAMPLE_TASK.id}`));
      const card = within(pane).getByTestId('task-detail-card');
      card.style.top = 'auto';
      card.style.bottom = '8px';

      // Shrink pane (e.g. top-and-bottom split opened or resized) and allow scrolling.
      paneHeight = 240;
      Object.defineProperty(pane, 'scrollHeight', { value: 900, configurable: true });
      act(() => {
        resizeCallback?.([], {} as ResizeObserver);
      });

      expect(host.style.getPropertyValue('--tasks-pane-height')).toBe('240px');
      expect(paneScroll).toBeGreaterThan(0);
      expect(card.getBoundingClientRect().bottom + 8).toBeLessThanOrEqual(100 + paneHeight);

      unmount();
      expect(disconnect).toHaveBeenCalled();

      // Unlaid-out DOM (clientHeight === 0) must not write --tasks-pane-height: 0px.
      const zeroPane = document.createElement('main');
      zeroPane.className = 'shell-sheet';
      zeroPane.style.overflowY = 'auto';
      Object.defineProperty(zeroPane, 'clientHeight', { value: 0, configurable: true });
      Object.defineProperty(zeroPane, 'clientWidth', { value: 0, configurable: true });
      document.body.appendChild(zeroPane);
      try {
        render(<TasksView />, { container: zeroPane });
        expect(
          within(zeroPane).getByTestId('tasks-workspace-host').style.getPropertyValue('--tasks-pane-height'),
        ).toBe('');
      } finally {
        zeroPane.remove();
      }
    } finally {
      rectSpy.mockRestore();
      pane.remove();
    }
  });
});
