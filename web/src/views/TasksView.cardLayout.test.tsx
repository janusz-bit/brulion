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

  it('keeps the open detail card and selected row inside the pane when filters open', () => {
    let paneScroll = 0;
    const paneHeight = 700;
    const paneTop = 100;
    const paneBottom = paneTop + paneHeight;

    const protoRect = HTMLElement.prototype.getBoundingClientRect;
    const rectSpy = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const testId = this.getAttribute('data-testid');
      const filterOpen = document.querySelector('[data-testid="tasks-filter-panel"]') !== null;
      const shift = filterOpen ? 220 : 0;
      if (this.classList.contains('shell-sheet')) {
        return box(paneTop, paneHeight);
      }
      if (testId === `task-row-${SAMPLE_TASK.id}`) {
        return box(400 + shift - paneScroll, 50);
      }
      if (testId === 'task-detail-card') {
        // When filters open, the workspace starts 220 px lower so the docked card overflows below the pane.
        const lacks = Math.max(0, shift - paneScroll);
        return box(440 + lacks, 352);
      }
      return protoRect.call(this);
    });

    try {
      const { container } = render(
        <main className="shell-sheet" style={{ overflowY: 'auto' }}>
          <TasksView />
        </main>,
      );

      const pane = container.querySelector<HTMLElement>('.shell-sheet')!;
      Object.defineProperty(pane, 'scrollHeight', { value: 2000, configurable: true });
      Object.defineProperty(pane, 'clientHeight', { value: paneHeight, configurable: true });
      Object.defineProperty(pane, 'clientWidth', { value: 600, configurable: true });
      Object.defineProperty(pane, 'scrollTop', {
        get: () => paneScroll,
        set: (value: number) => {
          paneScroll = value;
        },
        configurable: true,
      });

      const rowText = screen.getByTestId(`task-row-text-${SAMPLE_TASK.id}`);
      fireEvent.click(rowText);

      const card = screen.getByTestId('task-detail-card');
      card.style.top = 'auto';
      card.style.bottom = '8px';
      expect(card.getBoundingClientRect().bottom).toBeLessThanOrEqual(paneBottom);
      expect(paneScroll).toBe(0);

      fireEvent.click(screen.getByTestId('tasks-filter-toggle'));
      expect(screen.getByTestId('tasks-filter-panel')).toBeInTheDocument();

      const row = screen.getByTestId(`task-row-${SAMPLE_TASK.id}`);
      expect(paneScroll).toBeGreaterThan(0);
      expect(card.getBoundingClientRect().bottom + 8).toBeLessThanOrEqual(paneBottom);
      expect(row.getBoundingClientRect().bottom + 8).toBeLessThanOrEqual(
        card.getBoundingClientRect().top,
      );
    } finally {
      rectSpy.mockRestore();
    }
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
